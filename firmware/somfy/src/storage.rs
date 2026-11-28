//! Persists our remote identities and their sequence counters in flash.
//!
//! Uses the start of the `nvs` data partition directly (see [`t3::nvs`]).
//! One slot per identity, [`SLOT_SIZE`] bytes apart, each:
//! magic(4) | address(3) | key(16) | sequence(2, BE).

use esp_hal::peripherals::FLASH;
use iohome::{crypto::Key, frame::Address};
use t3::nvs::Nvs;

/// Bump the last byte when the layout changes.
const MAGIC: [u8; 4] = *b"SMF1";
const LEN: usize = 4 + 3 + 16 + 2;
const SLOT_SIZE: u32 = 32;

#[derive(Clone, Copy, Debug)]
pub struct Saved {
    pub address: Address,
    pub key: Key,
    /// The first sequence number that may be used after a reboot.
    pub sequence: u16,
}

pub struct Storage {
    nvs: Nvs,
}

impl Storage {
    pub fn new(flash: FLASH<'static>) -> Self {
        Self { nvs: Nvs::new(flash) }
    }

    pub fn load(&mut self, slot: usize) -> Option<Saved> {
        let mut buf = [0; LEN];
        self.nvs.read(slot_offset(slot), &mut buf);

        if buf[..4] != MAGIC {
            return None;
        }
        Some(Saved {
            address: Address(buf[4..7].try_into().unwrap()),
            key: Key(buf[7..23].try_into().unwrap()),
            sequence: u16::from_be_bytes(buf[23..25].try_into().unwrap()),
        })
    }

    /// Known weakness: this erases and rewrites the sector in place. Losing power in between
    /// loses all identities, and the next boot creates new ones (so: pair again). Fix if it
    /// matters: alternate between two sectors with a counter, load the newest valid one.
    pub fn save(&mut self, slot: usize, saved: &Saved) {
        let mut buf = [0; LEN];
        buf[..4].copy_from_slice(&MAGIC);
        buf[4..7].copy_from_slice(&saved.address.0);
        buf[7..23].copy_from_slice(&saved.key.0);
        buf[23..25].copy_from_slice(&saved.sequence.to_be_bytes());

        self.nvs.write(slot_offset(slot), &buf);
    }
}

fn slot_offset(slot: usize) -> u32 {
    slot as u32 * SLOT_SIZE
}
