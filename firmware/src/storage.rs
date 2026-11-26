//! Persists our remote identities and their sequence counters in flash.
//!
//! Uses the start of the `nvs` data partition directly (nothing else on this firmware uses NVS).
//! One slot per identity, [`SLOT_SIZE`] bytes apart, each:
//! magic(4) | address(3) | key(16) | sequence(2, BE).

use esp_bootloader_esp_idf::partitions::{
    self, DataPartitionSubType, PARTITION_TABLE_MAX_LEN, PartitionType,
};
use esp_hal::peripherals::FLASH;
use esp_storage::FlashStorage;
use iohome::{crypto::Key, frame::Address};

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
    flash: FlashStorage<'static>,
    /// Offset of the `nvs` partition in flash.
    offset: u32,
}

impl Storage {
    pub fn new(flash: FLASH<'static>) -> Self {
        let mut flash = FlashStorage::new(flash);

        let mut table = [0; PARTITION_TABLE_MAX_LEN];
        let nvs = partitions::read_partition_table(&mut flash, &mut table)
            .expect("read partition table")
            .find_partition(PartitionType::Data(DataPartitionSubType::Nvs))
            .expect("parse partition table")
            .expect("no nvs partition");
        let offset = nvs.offset();

        Self { flash, offset }
    }

    pub fn load(&mut self, slot: usize) -> Option<Saved> {
        let mut buf = [0; LEN];
        self.flash
            .read(self.slot_offset(slot), &mut buf)
            .expect("flash read");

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

        self.flash
            .write(self.slot_offset(slot), &buf)
            .expect("flash write");
    }

    fn slot_offset(&self, slot: usize) -> u32 {
        self.offset + slot as u32 * SLOT_SIZE
    }
}
