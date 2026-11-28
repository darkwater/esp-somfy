//! Line-based commands over the USB serial port (type them in `espflash monitor`).
//!
//! ```text
//! <blind> up | down | stop | my | <0-100> | pair | unpair
//! ```
//!
//! Blinds are numbered from 1, e.g. `2 down` or `1 50`.

use esp_hal::peripherals::{GPIO3, UART0};
use esp_println::print;
use iohome::oneway::Command;
use t3::console::LineReader;

use crate::remote::{Action, BLINDS, Request};

pub const HELP: &str =
    "commands: <blind> up | down | stop | my | <0-100> (% closed) | pair | unpair";

pub struct Console {
    lines: LineReader,
}

impl Console {
    pub fn new(uart: UART0<'static>, rx_pin: GPIO3<'static>) -> Self {
        Self { lines: LineReader::new(uart, rx_pin) }
    }

    /// Waits until a valid command is typed. Cancel-safe.
    pub async fn next_request(&mut self) -> Request {
        loop {
            let line = self.lines.next_line().await;
            match parse(&line) {
                Some(request) => return request,
                None => print!("{HELP}\r\n"),
            }
        }
    }
}

/// Parses one command line (`<blind> <action>`), as typed on the console.
pub fn parse(line: &str) -> Option<Request> {
    let mut words = line.split_whitespace();
    let blind = words.next()?.parse::<usize>().ok()?;
    let action = parse_action(words.next()?)?;
    if words.next().is_some() || !(1..=BLINDS).contains(&blind) {
        return None;
    }
    Some(Request { blind: blind - 1, action })
}

fn parse_action(word: &str) -> Option<Action> {
    let action = match word {
        "up" | "open" => Action::Command(Command::Open),
        "down" | "close" => Action::Command(Command::Close),
        "stop" | "my" => Action::Command(Command::Stop),
        "pair" => Action::Pair,
        "unpair" => Action::Unpair,
        _ => match word.parse::<u8>() {
            Ok(percent) if percent <= 100 => Action::Command(Command::Position(percent)),
            _ => return None,
        },
    };
    Some(action)
}
