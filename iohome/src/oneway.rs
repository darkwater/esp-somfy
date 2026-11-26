//! 1W (one-way) commands: what a Situo remote sends, and how a remote pairs itself.
//!
//! Every 1W frame carries a rolling 16-bit sequence number and a MAC over (part of) the frame.
//! Motors remember the last sequence per paired remote and ignore anything not newer, so the
//! caller must never reuse a sequence number, also not across reboots.

use crate::{
    crypto::{self, Key},
    frame::{Address, Frame},
};

/// Manufacturer byte sent when pairing.
pub const MANUFACTURER_SOMFY: u8 = 0x02;

const CMD_EXECUTE: u8 = 0x00;
const CMD_ADD_CONTROLLER: u8 = 0x30;
const CMD_REMOVE_CONTROLLER: u8 = 0x39;

/// "The user pressed a button on a remote".
const ORIGINATOR_USER: u8 = 0x01;
/// Priority level 2 + flags, as sent by Situo and Smoove remotes.
const ACEI: u8 = 0x43;

/// What to tell the blinds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Open,
    Close,
    /// Stop moving. The "my" button sends this too.
    Stop,
    /// Move to a position, in percent: 0 is open, 100 is closed.
    Position(u8),
}

impl Command {
    /// The "main parameter" of an execute command.
    fn main_param(self) -> [u8; 2] {
        match self {
            Command::Open => Command::Position(0).main_param(),
            Command::Close => Command::Position(100).main_param(),
            Command::Stop => [0xD2, 0x00],
            Command::Position(percent) => [percent.min(100) * 2, 0x00],
        }
    }
}

/// Our identity as a 1W remote: what the motors learn when pairing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Controller {
    pub address: Address,
    pub key: Key,
    pub manufacturer: u8,
}

impl Controller {
    /// `cmd 00`: execute a command on every motor this remote is paired with.
    ///
    /// Data: originator, ACEI, main parameter (2), functional parameters (2), seq, MAC.
    /// The MAC covers cmd up to and including the functional parameters.
    pub fn execute(&self, command: Command, sequence: u16) -> Frame {
        let [main0, main1] = command.main_param();
        let params = [ORIGINATOR_USER, ACEI, main0, main1, 0x00, 0x00];
        self.signed_frame(CMD_EXECUTE, &params, sequence)
    }

    /// `cmd 39`: removes us from every motor that is in pairing mode. Remotes send this right
    /// before [`Controller::add_controller`].
    ///
    /// Data: `00`, seq, MAC. The MAC covers cmd + `00`.
    pub fn remove_controller(&self, sequence: u16) -> Frame {
        self.signed_frame(CMD_REMOVE_CONTROLLER, &[0x00], sequence)
    }

    /// `cmd 30`: pairs us with every motor that is in pairing mode (PROG held on a paired remote).
    ///
    /// Data: our key wrapped with the transfer key (16), manufacturer, `01`, seq. Real remotes
    /// send no MAC on this one.
    pub fn add_controller(&self, sequence: u16) -> Frame {
        let wrapped = crypto::wrap_key_1w(self.address, &self.key);

        let mut data = [0; 20];
        data[..16].copy_from_slice(&wrapped.0);
        data[16] = self.manufacturer;
        data[17] = 0x01;
        data[18..].copy_from_slice(&sequence.to_be_bytes());

        Frame::one_way(Address::BROADCAST, self.address, CMD_ADD_CONTROLLER, &data)
    }

    /// Broadcast frame with data `params | seq | MAC(cmd + params)`.
    fn signed_frame(&self, cmd: u8, params: &[u8], sequence: u16) -> Frame {
        let mut signed = heapless::Vec::<u8, 16>::new();
        let _ = signed.push(cmd);
        let _ = signed.extend_from_slice(params);
        let mac = crypto::mac_1w(&self.key, &signed, sequence);

        let mut data = heapless::Vec::<u8, 16>::new();
        let _ = data.extend_from_slice(params);
        let _ = data.extend_from_slice(&sequence.to_be_bytes());
        let _ = data.extend_from_slice(&mac);

        Frame::one_way(Address::BROADCAST, self.address, cmd, &data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real Smoove remote 9D6085, re-keyed by home_io_control to this key
    /// (`tests/corpus/captures/enrollment/somfy_smoove_enrollment_add_and_remove_controller_sx1276.yaml`).
    const SMOOVE: Controller = Controller {
        address: Address([0x9D, 0x60, 0x85]),
        key: Key([
            0xDE, 0xCA, 0xFC, 0x0F, 0xFE, 0xE0, 0xFF, 0x1C, 0xEB, 0xAD, 0xBE, 0xEF, 0xF0, 0x0D,
            0xBA, 0x11,
        ]),
        manufacturer: MANUFACTURER_SOMFY,
    };

    #[test]
    fn remove_controller_matches_capture() {
        assert_eq!(SMOOVE.remove_controller(0x5E0F).encode().as_slice(), [
            0xF1, 0x00, 0x00, 0x00, 0x3F, 0x9D, 0x60, 0x85, 0x39, 0x00, 0x5E, 0x0F, 0xA3, 0x3C,
            0xBD, 0xC1, 0x70, 0x0A
        ]);
    }

    #[test]
    fn add_controller_matches_capture() {
        assert_eq!(SMOOVE.add_controller(0x5E18).encode().as_slice(), [
            0xFC, 0x00, 0x00, 0x00, 0x3F, 0x9D, 0x60, 0x85, 0x30, 0x6E, 0x31, 0xFA, 0x3C, 0x53,
            0x52, 0x84, 0xFF, 0x08, 0x20, 0x67, 0xCA, 0x24, 0x74, 0xD9, 0x3D, 0x02, 0x01, 0x5E,
            0x18
        ]);
    }

    /// Layout matches a Situo "down" from `captures/`, up to the MAC (whose key we don't know).
    #[test]
    fn execute_layout_matches_situo() {
        let situo = [
            0xf6, 0x00, 0x00, 0x00, 0x3f, 0x7a, 0x57, 0x10, 0x00, 0x01, 0x43, 0xc8, 0x00, 0x00,
            0x00, 0x0e, 0xf5,
        ];
        let controller = Controller {
            address: Address([0x7a, 0x57, 0x10]),
            ..SMOOVE
        };
        let frame = controller.execute(Command::Close, 0x0ef5).encode();
        assert_eq!(frame.len(), 23);
        assert_eq!(frame[..17], situo);
    }

    #[test]
    fn main_params() {
        assert_eq!(Command::Open.main_param(), [0x00, 0x00]);
        assert_eq!(Command::Close.main_param(), [0xC8, 0x00]);
        assert_eq!(Command::Stop.main_param(), [0xD2, 0x00]);
        assert_eq!(Command::Position(50).main_param(), [100, 0x00]);
    }
}
