//! Raw access to the `nvs` data partition, addressed from its start.
//!
//! Nothing on these firmwares uses ESP-IDF's NVS format, so each binary lays out the partition
//! however it likes.

use esp_bootloader_esp_idf::partitions::{
    self, DataPartitionSubType, PARTITION_TABLE_MAX_LEN, PartitionType,
};
use esp_hal::peripherals::FLASH;
use esp_storage::FlashStorage;

pub struct Nvs {
    flash: FlashStorage<'static>,
    /// Offset of the `nvs` partition in flash.
    offset: u32,
}

impl Nvs {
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

    /// `offset` is relative to the start of the partition.
    pub fn read(&mut self, offset: u32, buf: &mut [u8]) {
        self.flash
            .read(self.offset + offset, buf)
            .expect("flash read");
    }

    /// `offset` is relative to the start of the partition. Erases and rewrites the containing
    /// sector in place, so losing power in between loses that whole sector.
    pub fn write(&mut self, offset: u32, buf: &[u8]) {
        self.flash
            .write(self.offset + offset, buf)
            .expect("flash write");
    }
}
