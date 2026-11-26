//! Line-based commands over the USB serial port (type them in `espflash monitor`).
//!
//! ```text
//! <blind> up | down | stop | my | <0-100> | pair | unpair
//! ```
//!
//! Blinds are numbered from 1, e.g. `2 down` or `1 50`.

use esp_hal::{
    Async,
    peripherals::{GPIO3, UART0},
    uart::{Config, UartRx},
};
use esp_println::print;
use heapless::String;
use iohome::oneway::Command;

use crate::remote::{Action, BLINDS, Request};

pub const HELP: &str =
    "commands: <blind> up | down | stop | my | <0-100> (% closed) | pair | unpair";

pub struct Console {
    rx: UartRx<'static, Async>,
    line: String<32>,
}

impl Console {
    /// Takes over receiving on UART0. Logging keeps working: esp-println writes to the TX side.
    pub fn new(uart: UART0<'static>, rx_pin: GPIO3<'static>) -> Self {
        let rx = UartRx::new(uart, Config::default())
            .expect("uart config")
            .with_rx(rx_pin);
        Self {
            rx: rx.into_async(),
            line: String::new(),
        }
    }

    /// Waits until a valid command is typed. Cancel-safe.
    pub async fn next_request(&mut self) -> Request {
        loop {
            let mut buf = [0; 16];
            let Ok(len) = self.rx.read_async(&mut buf).await else {
                continue;
            };

            for &byte in &buf[..len] {
                match byte {
                    b'\r' | b'\n' => {
                        print!("\r\n");
                        let parsed = parse(self.line.trim());
                        self.line.clear();
                        match parsed {
                            Some(request) => return request,
                            None => print!("{HELP}\r\n"),
                        }
                    }
                    // Backspace / delete
                    0x08 | 0x7F => {
                        if self.line.pop().is_some() {
                            print!("\x08 \x08");
                        }
                    }
                    _ => {
                        if self.line.push(byte as char).is_ok() {
                            print!("{}", byte as char);
                        }
                    }
                }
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
