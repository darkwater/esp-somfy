//! Our virtual 1W remotes, one per blind: identities, sequence counters, and sending commands.
//!
//! Commands go to the broadcast address, and a motor acts on every frame from a remote it's
//! paired with. So each blind needs its own identity, paired only with that blind's motor.

use embassy_time::Duration;
use esp_hal::{
    peripherals::{ADC1, RNG},
    rng::{Trng, TrngSource},
};
use heapless::Vec;
use iohome::{
    crypto::Key,
    frame::{Address, Frame},
    oneway::{Command, Controller, MANUFACTURER_SOMFY},
};
use t3::board::Radio;

use crate::storage::{Saved, Storage};

/// Number of blinds, i.e. remote identities. Raising it creates new identities on next boot.
pub const BLINDS: usize = 2;

/// Copies of each frame per button press, all with the same sequence number.
const BURST_COPIES: usize = 4;
/// Enough for mains-powered motors, which are always listening.
const PREAMBLE: Duration = Duration::from_millis(10);
/// Sequence numbers reserved per flash write. After a reboot we skip whatever was left of the
/// block, so a sequence number is never reused.
const SEQUENCE_BLOCK: u16 = 32;
/// Motors ignore a sequence number that wraps from 65535 to 0, so we stop well before that.
/// Above this only `unpair` is still sent, so the identity can be removed cleanly; the margin
/// leaves room for that plus the numbers skipped on reboots.
const SEQUENCE_LIMIT: u16 = 0xFF00;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Command(Command),
    /// Pair with every motor in pairing mode (PROG held on a paired remote until it jogs).
    Pair,
    /// Unpair from every motor in pairing mode.
    Unpair,
}

/// An [`Action`] for one blind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Request {
    /// Index into the remotes, `0..BLINDS`.
    pub blind: usize,
    pub action: Action,
}

/// All our remotes, plus the flash they're saved in.
pub struct Remotes {
    remotes: [Remote; BLINDS],
    storage: Storage,
}

impl Remotes {
    /// Loads the identities from flash, creating and saving random ones for empty slots.
    pub fn load_or_create(mut storage: Storage, rng: RNG<'static>, adc1: ADC1<'static>) -> Self {
        let _source = TrngSource::new(rng, adc1);
        let trng = Trng::try_new().expect("TRNG source is enabled");

        let remotes = core::array::from_fn(|slot| {
            let saved = storage.load(slot).unwrap_or_else(|| {
                let saved = random_identity(&trng);
                log::info!("Blind {}: no saved identity, created {}", slot + 1, saved.address);
                storage.save(slot, &saved);
                saved
            });
            Remote::new(slot, saved)
        });

        Self { remotes, storage }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Remote> {
        self.remotes.iter()
    }

    #[allow(clippy::large_stack_frames, reason = "holds the frames, flash and radio futures")]
    pub async fn send(&mut self, radio: &mut Radio, request: Request) {
        let remote = &mut self.remotes[request.blind];
        remote.send(radio, &mut self.storage, request.action).await;

        if let Request {
            action: Action::Command(Command::Position(percent)),
            ..
        } = request
        {
            remote.position = Some(percent);
        }
    }

    pub fn positions(&self) -> alloc::vec::Vec<u8> {
        self.remotes
            .iter()
            .map(|r| r.position.unwrap_or(100))
            .collect()
    }
}

/// One remote identity, paired with one blind.
pub struct Remote {
    slot: usize,
    controller: Controller,
    next_sequence: u16,
    /// `next_sequence` may go up to (not including) this without saving first.
    reserved_until: u16,
    pub position: Option<u8>,
}

impl Remote {
    fn new(slot: usize, saved: Saved) -> Self {
        Self {
            slot,
            controller: Controller {
                address: saved.address,
                key: saved.key,
                manufacturer: MANUFACTURER_SOMFY,
            },
            next_sequence: saved.sequence,
            reserved_until: saved.sequence,
            position: None,
        }
    }

    pub fn address(&self) -> Address {
        self.controller.address
    }

    pub fn next_sequence(&self) -> u16 {
        self.next_sequence
    }

    #[allow(clippy::large_stack_frames, reason = "holds the frames, flash and radio futures")]
    async fn send(&mut self, radio: &mut Radio, storage: &mut Storage, action: Action) {
        let exhausted = match action {
            Action::Unpair => self.next_sequence == u16::MAX,
            _ => self.next_sequence >= SEQUENCE_LIMIT,
        };
        if exhausted {
            log::error!(
                "Sequence numbers of {} used up ({:04x}): unpair it and pair a new identity",
                self.address(),
                self.next_sequence
            );
            return;
        }

        for frame in self.frames(storage, action) {
            transmit(radio, &frame).await;
        }
    }

    /// The frames for `action`, each with its own sequence number.
    fn frames(&mut self, storage: &mut Storage, action: Action) -> Vec<Frame, 2> {
        let mut frames = Vec::new();
        match action {
            Action::Command(command) => {
                let sequence = self.take_sequence(storage);
                let _ = frames.push(self.controller.execute(command, sequence));
            }
            Action::Pair => {
                // What a Smoove remote does: forget us first, then learn us again.
                let sequence = self.take_sequence(storage);
                let _ = frames.push(self.controller.remove_controller(sequence));
                let sequence = self.take_sequence(storage);
                let _ = frames.push(self.controller.add_controller(sequence));
            }
            Action::Unpair => {
                let sequence = self.take_sequence(storage);
                let _ = frames.push(self.controller.remove_controller(sequence));
            }
        }
        frames
    }

    fn take_sequence(&mut self, storage: &mut Storage) -> u16 {
        if self.next_sequence == self.reserved_until {
            self.reserved_until = self.next_sequence.saturating_add(SEQUENCE_BLOCK);
            storage.save(self.slot, &Saved {
                address: self.controller.address,
                key: self.controller.key,
                sequence: self.reserved_until,
            });
        }

        let sequence = self.next_sequence;
        self.next_sequence = sequence.saturating_add(1);
        sequence
    }
}

async fn transmit(radio: &mut Radio, frame: &Frame) {
    let bytes = frame.encode();
    log::info!("TX {:02x?}", bytes.as_slice());
    for _ in 0..BURST_COPIES {
        radio.transmit(&bytes, PREAMBLE).await;
    }
}

/// A random address and key, starting at sequence 0.
fn random_identity(trng: &Trng) -> Saved {
    let mut address = [0; 3];
    let mut key = [0; 16];
    trng.read(&mut address);
    trng.read(&mut key);
    Saved {
        address: Address(address),
        key: Key(key),
        sequence: 0,
    }
}
