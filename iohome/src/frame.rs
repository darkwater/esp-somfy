//! Link-layer frame, the same for 1W and 2W:
//!
//! ```text
//! CTRL0 CTRL1 | dst(3) | src(3) | cmd | data…
//! ```
//!
//! The trailing CRC is not part of [`Frame`]: the SX1276 adds and checks it itself in IoHomeOn
//! mode. See `docs/linklayer.md` in Velocet/iown-homecontrol for the bit layout of the control
//! bytes.

use core::fmt;

use heapless::Vec;

/// Longest frame on air, without CRC: the size field in CTRL0 is 5 bits, plus CTRL0 itself.
pub const MAX_LEN: usize = 32;
const HEADER_LEN: usize = 9;
/// Longest `data` that fits in a frame.
pub const MAX_DATA_LEN: usize = MAX_LEN - HEADER_LEN;

// CTRL0
const CTRL0_LAST: u8 = 0x80;
const CTRL0_FIRST: u8 = 0x40;
const CTRL0_ONE_WAY: u8 = 0x20;
const CTRL0_SIZE_MASK: u8 = 0x1F;

// CTRL1
const CTRL1_LOW_POWER: u8 = 0x20;
const CTRL1_ACK: u8 = 0x10;

/// 3-byte node address.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Address(pub [u8; 3]);

impl Address {
    /// Broadcast to every device type. This is what handheld remotes send to.
    pub const BROADCAST: Self = Self([0x00, 0x00, 0x3F]);
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a:02x}{b:02x}{c:02x}")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    OneWay,
    TwoWay,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Frame {
    pub mode: Mode,
    /// First frame of a session. Always set for 1W.
    pub first: bool,
    /// Last frame of a session. Always set for 1W.
    pub last: bool,
    /// The receiver is battery-powered and needs a long wake-up preamble.
    pub low_power: bool,
    /// The sender can handle a reply (2W only).
    pub ack: bool,
    pub dst: Address,
    pub src: Address,
    pub cmd: u8,
    pub data: Vec<u8, MAX_DATA_LEN>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DecodeError {
    /// Shorter than the fixed header.
    TooShort,
    /// The size in CTRL0 doesn't match the number of bytes received.
    SizeMismatch,
}

impl Frame {
    /// A single 1W frame (first + last of its session), as remotes send them.
    pub fn one_way(dst: Address, src: Address, cmd: u8, data: &[u8]) -> Self {
        Self {
            mode: Mode::OneWay,
            first: true,
            last: true,
            low_power: false,
            ack: false,
            dst,
            src,
            cmd,
            data: Vec::from_slice(data).expect("1W payload fits in a frame"),
        }
    }

    /// Bytes as written to the radio FIFO (CTRL0 up to the end of `data`, no CRC).
    pub fn encode(&self) -> Vec<u8, MAX_LEN> {
        let size = (HEADER_LEN - 1 + self.data.len()) as u8;

        let mut ctrl0 = size;
        ctrl0 |= if self.last { CTRL0_LAST } else { 0 };
        ctrl0 |= if self.first { CTRL0_FIRST } else { 0 };
        ctrl0 |= if self.mode == Mode::OneWay {
            CTRL0_ONE_WAY
        } else {
            0
        };

        let mut ctrl1 = 0;
        ctrl1 |= if self.low_power { CTRL1_LOW_POWER } else { 0 };
        ctrl1 |= if self.ack { CTRL1_ACK } else { 0 };

        let mut out = Vec::new();
        // Can't overflow: HEADER_LEN + MAX_DATA_LEN == MAX_LEN.
        let _ = out.extend_from_slice(&[ctrl0, ctrl1]);
        let _ = out.extend_from_slice(&self.dst.0);
        let _ = out.extend_from_slice(&self.src.0);
        let _ = out.push(self.cmd);
        let _ = out.extend_from_slice(&self.data);
        out
    }

    /// Parses bytes as read from the radio FIFO (CRC already stripped by the radio).
    ///
    /// CTRL1 bits other than low-power and ack (beacon, routed, protocol version) are dropped.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        if bytes.len() < HEADER_LEN {
            return Err(DecodeError::TooShort);
        }
        let ctrl0 = bytes[0];
        let ctrl1 = bytes[1];
        if (ctrl0 & CTRL0_SIZE_MASK) as usize + 1 != bytes.len() {
            return Err(DecodeError::SizeMismatch);
        }

        Ok(Self {
            mode: if ctrl0 & CTRL0_ONE_WAY != 0 {
                Mode::OneWay
            } else {
                Mode::TwoWay
            },
            first: ctrl0 & CTRL0_FIRST != 0,
            last: ctrl0 & CTRL0_LAST != 0,
            low_power: ctrl1 & CTRL1_LOW_POWER != 0,
            ack: ctrl1 & CTRL1_ACK != 0,
            dst: Address([bytes[2], bytes[3], bytes[4]]),
            src: Address([bytes[5], bytes[6], bytes[7]]),
            cmd: bytes[8],
            // Can't overflow: the 5-bit size field limits the frame to MAX_LEN.
            data: Vec::from_slice(&bytes[HEADER_LEN..]).unwrap(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Situo "down" frame from `captures/02-both-remotes-up-my-down.log`.
    const SITUO_DOWN: [u8; 23] = [
        0xf6, 0x20, 0x00, 0x00, 0x3f, 0x7a, 0x57, 0x10, 0x00, 0x01, 0x43, 0xc8, 0x00, 0x00, 0x00,
        0x0e, 0xf5, 0xeb, 0xe3, 0xa5, 0x4d, 0xb1, 0xbd,
    ];

    #[test]
    fn decodes_situo_frame() {
        let frame = Frame::decode(&SITUO_DOWN).unwrap();
        assert_eq!(frame.mode, Mode::OneWay);
        assert!(frame.first && frame.last && frame.low_power && !frame.ack);
        assert_eq!(frame.dst, Address::BROADCAST);
        assert_eq!(frame.src, Address([0x7a, 0x57, 0x10]));
        assert_eq!(frame.cmd, 0x00);
        assert_eq!(frame.data.len(), 14);
    }

    #[test]
    fn round_trips() {
        let frame = Frame::decode(&SITUO_DOWN).unwrap();
        assert_eq!(frame.encode().as_slice(), SITUO_DOWN);
    }

    #[test]
    fn rejects_wrong_size() {
        assert_eq!(Frame::decode(&SITUO_DOWN[..20]), Err(DecodeError::SizeMismatch));
        assert_eq!(Frame::decode(&SITUO_DOWN[..5]), Err(DecodeError::TooShort));
    }
}
