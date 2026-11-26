//! Minimal SX1276 FSK driver, receive-only, configured for io-homecontrol.
//!
//! Register values taken from laberning/home_io_control (`radio_sx1276.cpp`).

use embedded_hal::spi::SpiDevice;

const FXOSC: u64 = 32_000_000;

const REG_FIFO: u8 = 0x00;
const REG_OP_MODE: u8 = 0x01;
const REG_BITRATE_MSB: u8 = 0x02;
const REG_FDEV_MSB: u8 = 0x04;
const REG_FRF_MSB: u8 = 0x06;
const REG_LNA: u8 = 0x0C;
const REG_IMAGE_CAL: u8 = 0x3B;
const REG_RX_CONFIG: u8 = 0x0D;
const REG_RX_BW: u8 = 0x12;
const REG_AFC_BW: u8 = 0x13;
const REG_PREAMBLE_DETECT: u8 = 0x1F;
const REG_SYNC_CONFIG: u8 = 0x27;
const REG_SYNC_VALUE1: u8 = 0x28;
const REG_PACKET_CONFIG1: u8 = 0x30;
const REG_PACKET_CONFIG2: u8 = 0x31;
const REG_PAYLOAD_LENGTH: u8 = 0x32;
const REG_IRQ_FLAGS2: u8 = 0x3F;
const REG_DIO_MAPPING1: u8 = 0x40;
const REG_VERSION: u8 = 0x42;

const MODE_SLEEP: u8 = 0x00;
const MODE_STDBY: u8 = 0x01;
const MODE_RX: u8 = 0x05;

const IRQ2_FIFO_EMPTY: u8 = 0x40;

pub struct Sx1276<SPI> {
    spi: SPI,
}

impl<SPI: SpiDevice> Sx1276<SPI> {
    pub fn new(spi: SPI) -> Self {
        Self { spi }
    }

    pub fn read(&mut self, reg: u8) -> u8 {
        let mut buf = [reg & 0x7F, 0];
        self.spi.transfer_in_place(&mut buf).expect("spi read");
        buf[1]
    }

    pub fn write(&mut self, reg: u8, value: u8) {
        self.spi.write(&[reg | 0x80, value]).expect("spi write");
    }

    /// Should be 0x12.
    pub fn version(&mut self) -> u8 {
        self.read(REG_VERSION)
    }

    pub fn set_frequency(&mut self, hz: u32) {
        let frf = ((hz as u64) << 19) / FXOSC;
        self.write(REG_FRF_MSB, (frf >> 16) as u8);
        self.write(REG_FRF_MSB + 1, (frf >> 8) as u8);
        self.write(REG_FRF_MSB + 2, frf as u8);
    }

    /// FSK, 38.4 kbps, 19.2 kHz deviation, IoHomeOn framing, sync `55 FF`, then RX.
    pub fn start_rx(&mut self, freq_hz: u32) {
        self.write(REG_OP_MODE, MODE_SLEEP); // FSK mode can only be selected in sleep
        self.write(REG_OP_MODE, MODE_STDBY);

        self.set_frequency(freq_hz);

        // Recalibrate the receiver for this band; power-on calibration is done at 434 MHz.
        self.write(REG_IMAGE_CAL, 0x40);
        while self.read(REG_IMAGE_CAL) & 0x20 != 0 {}

        let br = FXOSC / 38_400;
        self.write(REG_BITRATE_MSB, (br >> 8) as u8);
        self.write(REG_BITRATE_MSB + 1, br as u8);

        let fdev = (19_200u64 << 19) / FXOSC;
        self.write(REG_FDEV_MSB, (fdev >> 8) as u8);
        self.write(REG_FDEV_MSB + 1, fdev as u8);

        self.write(REG_RX_BW, 0x13); // 41.7 kHz single-sideband
        self.write(REG_AFC_BW, 0x13);
        self.write(REG_LNA, 0x23); // max gain, LNA boost
        self.write(REG_RX_CONFIG, 0x9E); // restart on collision, AFC + AGC auto, trigger on preamble
        self.write(REG_PREAMBLE_DETECT, 0xAA); // on, 2 bytes, tolerance 10

        self.write(REG_SYNC_CONFIG, 0x52); // auto restart RX, sync on, 2 sync bytes
        self.write(REG_SYNC_VALUE1, 0x55);
        self.write(REG_SYNC_VALUE1 + 1, 0xFF);

        self.write(REG_PACKET_CONFIG1, 0x90); // variable length, CRC on (CCITT)
        self.write(REG_PACKET_CONFIG2, 0x70); // packet mode, IoHomeOn, IoHomePowerFrame
        self.write(REG_PAYLOAD_LENGTH, 0xFF);

        self.write(REG_DIO_MAPPING1, 0x00); // DIO0 = PayloadReady in RX

        self.write(REG_OP_MODE, MODE_RX);
    }

    /// Drains the FIFO into `buf`. Call after DIO0 (PayloadReady) goes high.
    pub fn read_packet(&mut self, buf: &mut [u8]) -> usize {
        let mut len = 0;
        while len < buf.len() && self.read(REG_IRQ_FLAGS2) & IRQ2_FIFO_EMPTY == 0 {
            buf[len] = self.read(REG_FIFO);
            len += 1;
        }
        len
    }
}
