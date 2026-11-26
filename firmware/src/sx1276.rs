//! Minimal SX1276 FSK driver, configured for io-homecontrol.
//!
//! Register values taken from laberning/home_io_control (`radio_sx1276.cpp`). In IoHomeOn
//! mode the chip handles the io-homecontrol framing (UART-style bytes, CRC) itself, so the FIFO
//! contains a bare frame from CTRL0 up to the end of the data.

use embassy_time::{Duration, with_timeout};
use embedded_hal::spi::SpiDevice;
use embedded_hal_async::digital::Wait;

const FXOSC: u64 = 32_000_000;
const BITRATE: u64 = 38_400;
/// The IoHomeOn coder sends each preamble byte as 10 bit periods (UART framing).
const BITS_PER_PREAMBLE_BYTE: u64 = 10;

const REG_FIFO: u8 = 0x00;
const REG_OP_MODE: u8 = 0x01;
const REG_BITRATE_MSB: u8 = 0x02;
const REG_FDEV_MSB: u8 = 0x04;
const REG_FRF_MSB: u8 = 0x06;
const REG_PA_CONFIG: u8 = 0x09;
const REG_PA_RAMP: u8 = 0x0A;
const REG_OCP: u8 = 0x0B;
const REG_LNA: u8 = 0x0C;
const REG_RX_CONFIG: u8 = 0x0D;
const REG_RX_BW: u8 = 0x12;
const REG_AFC_BW: u8 = 0x13;
const REG_PREAMBLE_DETECT: u8 = 0x1F;
const REG_PREAMBLE_MSB: u8 = 0x25;
const REG_SYNC_CONFIG: u8 = 0x27;
const REG_SYNC_VALUE1: u8 = 0x28;
const REG_PACKET_CONFIG1: u8 = 0x30;
const REG_PACKET_CONFIG2: u8 = 0x31;
const REG_PAYLOAD_LENGTH: u8 = 0x32;
const REG_FIFO_THRESH: u8 = 0x35;
const REG_IMAGE_CAL: u8 = 0x3B;
const REG_IRQ_FLAGS2: u8 = 0x3F;
const REG_DIO_MAPPING1: u8 = 0x40;
const REG_VERSION: u8 = 0x42;

const MODE_SLEEP: u8 = 0x00;
const MODE_STDBY: u8 = 0x01;
const MODE_TX: u8 = 0x03;
const MODE_RX: u8 = 0x05;

const IRQ2_FIFO_EMPTY: u8 = 0x40;
const IRQ2_FIFO_OVERRUN: u8 = 0x10;

/// PA_BOOST at 14 dBm, the limit for the 868.7–869.2 MHz sub-band (25 mW ERP).
const PA_CONFIG: u8 = 0x80 | (14 - 2);

pub struct Sx1276<SPI, DIO0> {
    spi: SPI,
    /// PayloadReady in RX, PacketSent in TX (DioMapping1 = 0x00).
    dio0: DIO0,
}

impl<SPI: SpiDevice, DIO0: Wait> Sx1276<SPI, DIO0> {
    /// The caller must have pulsed RST before this.
    pub fn new(spi: SPI, dio0: DIO0) -> Self {
        Self { spi, dio0 }
    }

    /// Should be 0x12.
    pub fn version(&mut self) -> u8 {
        self.read(REG_VERSION)
    }

    /// FSK, 38.4 kbps, 19.2 kHz deviation, IoHomeOn framing, sync `55 FF`. Leaves the chip in
    /// standby; call [`Self::listen`] or [`Self::transmit`] next.
    pub fn init(&mut self, freq_hz: u32) {
        self.write(REG_OP_MODE, MODE_SLEEP); // FSK mode can only be selected in sleep
        self.write(REG_OP_MODE, MODE_STDBY);

        self.set_frequency(freq_hz);

        // Recalibrate the receiver for this band; power-on calibration is done at 434 MHz.
        self.write(REG_IMAGE_CAL, 0x40);
        while self.read(REG_IMAGE_CAL) & 0x20 != 0 {}

        let br = FXOSC / BITRATE;
        self.write(REG_BITRATE_MSB, (br >> 8) as u8);
        self.write(REG_BITRATE_MSB + 1, br as u8);

        let fdev = (19_200u64 << 19) / FXOSC;
        self.write(REG_FDEV_MSB, (fdev >> 8) as u8);
        self.write(REG_FDEV_MSB + 1, fdev as u8);

        // RX
        self.write(REG_RX_BW, 0x13); // 41.7 kHz single-sideband
        self.write(REG_AFC_BW, 0x13);
        self.write(REG_LNA, 0x23); // max gain, LNA boost
        self.write(REG_RX_CONFIG, 0x9E); // restart on collision, AFC + AGC auto, trigger on preamble
        self.write(REG_PREAMBLE_DETECT, 0xAA); // on, 2 bytes, tolerance 10

        // TX
        self.write(REG_PA_CONFIG, PA_CONFIG);
        self.write(REG_PA_RAMP, 0x2D); // Gaussian BT=1.0, 15 µs ramp
        self.write(REG_OCP, 0x3B); // over-current protection on, 240 mA
        self.write(REG_FIFO_THRESH, 0x80); // start TX as soon as the FIFO isn't empty

        // Packet format (both directions)
        self.write(REG_SYNC_CONFIG, 0x52); // auto restart RX, sync on
        self.write(REG_SYNC_VALUE1, 0x55);
        self.write(REG_SYNC_VALUE1 + 1, 0xFF);
        self.write(REG_SYNC_VALUE1 + 2, 0x33);
        self.write(REG_PACKET_CONFIG1, 0x90); // variable length, CRC on (CCITT)
        self.write(REG_PACKET_CONFIG2, 0x70); // packet mode, IoHomeOn, IoHomePowerFrame
        self.write(REG_PAYLOAD_LENGTH, 0xFF);

        self.write(REG_DIO_MAPPING1, 0x00);
    }

    pub fn listen(&mut self) {
        self.write(REG_OP_MODE, MODE_RX);
    }

    /// Waits for a frame and copies it into `buf`. Must be listening. Cancel-safe.
    pub async fn receive(&mut self, buf: &mut [u8]) -> usize {
        self.dio0.wait_for_high().await.expect("dio0");

        let mut len = 0;
        while len < buf.len() && self.read(REG_IRQ_FLAGS2) & IRQ2_FIFO_EMPTY == 0 {
            buf[len] = self.read(REG_FIFO);
            len += 1;
        }
        len
    }

    /// Sends one frame (CTRL0 up to the end of the data) after `preamble`, then goes to standby.
    pub async fn transmit(&mut self, frame: &[u8], preamble: Duration) {
        self.write(REG_OP_MODE, MODE_STDBY);
        self.write(REG_IRQ_FLAGS2, IRQ2_FIFO_OVERRUN); // also clears the FIFO

        let preamble_bytes = preamble.as_micros() * BITRATE / BITS_PER_PREAMBLE_BYTE / 1_000_000;
        let preamble_bytes = preamble_bytes.min(u16::MAX as u64) as u16;
        self.write(REG_PREAMBLE_MSB, (preamble_bytes >> 8) as u8);
        self.write(REG_PREAMBLE_MSB + 1, preamble_bytes as u8);

        for &byte in frame {
            self.write(REG_FIFO, byte);
        }

        self.write(REG_OP_MODE, MODE_TX);

        // Air time is preamble + ~10 ms; the timeout only guards against a wiring problem.
        let timeout = preamble + Duration::from_millis(100);
        if with_timeout(timeout, self.dio0.wait_for_high())
            .await
            .is_err()
        {
            log::warn!("SX1276: TX timed out");
        }

        self.write(REG_OP_MODE, MODE_STDBY);
    }

    fn set_frequency(&mut self, hz: u32) {
        let frf = ((hz as u64) << 19) / FXOSC;
        self.write(REG_FRF_MSB, (frf >> 16) as u8);
        self.write(REG_FRF_MSB + 1, (frf >> 8) as u8);
        self.write(REG_FRF_MSB + 2, frf as u8);
    }

    fn read(&mut self, reg: u8) -> u8 {
        let mut buf = [reg & 0x7F, 0];
        self.spi.transfer_in_place(&mut buf).expect("spi read");
        buf[1]
    }

    fn write(&mut self, reg: u8, value: u8) {
        self.spi.write(&[reg | 0x80, value]).expect("spi write");
    }
}
