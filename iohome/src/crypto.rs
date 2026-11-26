//! io-homecontrol crypto: MACs and key wrapping, both built on AES-128 of a 16-byte "IV".
//!
//! See `docs/linklayer.md` in Velocet/iown-homecontrol. The test vectors below come from there.

use aes::{
    Aes128,
    cipher::{BlockEncrypt, KeyInit},
};

use crate::frame::Address;

/// Public key every io-homecontrol device knows. Only used to obscure keys sent while pairing.
pub const TRANSFER_KEY: Key = Key([
    0x34, 0xC3, 0x46, 0x6E, 0xD8, 0x8F, 0x4E, 0x8E, 0x16, 0xAA, 0x47, 0x39, 0x49, 0x88, 0x43, 0x73,
]);

/// AES-128 key: our own 1W controller key, a 2W system key, or [`TRANSFER_KEY`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key(pub [u8; 16]);

/// Truncated AES output that authenticates a frame.
pub type Mac = [u8; 6];

const PADDING: u8 = 0x55;

/// MAC of a 1W frame. `data` is the command-specific part of the frame that gets
/// authenticated (see [`crate::oneway`]); `sequence` is the remote's rolling counter.
pub fn mac_1w(key: &Key, data: &[u8], sequence: u16) -> Mac {
    let encrypted = encrypt(key, iv_1w(data, sequence));
    let mut mac = [0; 6];
    mac.copy_from_slice(&encrypted[..6]);
    mac
}

/// Wraps (or unwraps, it's its own inverse) a 1W controller key for the add-controller command.
pub fn wrap_key_1w(sender: Address, key: &Key) -> Key {
    let mut iv = [0; 16];
    for (i, byte) in iv.iter_mut().enumerate() {
        *byte = sender.0[i % 3];
    }
    Key(xor(key.0, encrypt(&TRANSFER_KEY, iv)))
}

/// `data[..8]` (padded) | checksum(data) | sequence | padding.
fn iv_1w(data: &[u8], sequence: u16) -> [u8; 16] {
    let mut iv = [PADDING; 16];
    let head = &data[..data.len().min(8)];
    iv[..head.len()].copy_from_slice(head);
    iv[8..10].copy_from_slice(&checksum(data));
    iv[10..12].copy_from_slice(&sequence.to_be_bytes());
    iv
}

/// Proprietary two-byte checksum over all of `data` (not just the 8 bytes that fit in the IV).
fn checksum(data: &[u8]) -> [u8; 2] {
    let (mut c1, mut c2) = (0u8, 0u8);
    for &byte in data {
        let tmp = byte ^ c2;
        let carry = tmp >> 7;
        if c1 & 0x80 == 0 {
            (c1, c2) = ((c1 << 1) | carry, tmp << 1);
        } else {
            (c1, c2) = (((c1 << 1) | carry) ^ 0x55, (tmp << 1) ^ 0x5B);
        }
    }
    [c1, c2]
}

fn encrypt(key: &Key, block: [u8; 16]) -> [u8; 16] {
    let mut block = block.into();
    Aes128::new(&key.0.into()).encrypt_block(&mut block);
    block.into()
}

fn xor(a: [u8; 16], b: [u8; 16]) -> [u8; 16] {
    core::array::from_fn(|i| a[i] ^ b[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// linklayer.md, "Initial Value generation" example.
    #[test]
    fn iv_1w_matches_doc() {
        let iv = iv_1w(&[0x00, 0x01, 0x43, 0xD2, 0x00, 0x00, 0x00], 0x0599);
        assert_eq!(iv, [
            0x00, 0x01, 0x43, 0xD2, 0x00, 0x00, 0x00, 0x55, 0x05, 0x00, 0x05, 0x99, 0x55, 0x55,
            0x55, 0x55
        ]);
    }

    const DOC_SENDER: Address = Address([0xAB, 0xCD, 0xEF]);
    const DOC_KEY: Key = Key([
        0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15,
        0x16,
    ]);
    const DOC_WRAPPED: [u8; 16] = [
        0x7E, 0x60, 0x49, 0x1F, 0x97, 0x6A, 0xDF, 0x65, 0x3D, 0xB0, 0xED, 0x78, 0x5E, 0x49, 0xA2,
        0x01,
    ];

    /// linklayer.md, 1W key transfer example.
    #[test]
    fn wrap_key_1w_matches_doc() {
        assert_eq!(wrap_key_1w(DOC_SENDER, &DOC_KEY).0, DOC_WRAPPED);
        assert_eq!(wrap_key_1w(DOC_SENDER, &Key(DOC_WRAPPED)), DOC_KEY);
    }

    /// linklayer.md, 1W key transfer example: MAC over cmd 0x30 + wrapped key.
    #[test]
    fn mac_1w_matches_doc() {
        let mut data = [0; 17];
        data[0] = 0x30;
        data[1..].copy_from_slice(&DOC_WRAPPED);
        assert_eq!(mac_1w(&DOC_KEY, &data, 0x1234), [0x19, 0xE8, 0x1E, 0xC4, 0x3D, 0x5E]);
    }
}
