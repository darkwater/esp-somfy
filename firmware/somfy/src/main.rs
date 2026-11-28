//! Acts as an extra 1W remote per Somfy io blind. Commands come from the serial console (see `console.rs`);
//! while idle, received frames are logged like the sniffer does.

#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

extern crate alloc;

use alloc::string::String;
use core::fmt::Write;

use embassy_executor::Spawner;
use embassy_futures::select::{Either, select};
use esp_backtrace as _;
use log::info;
use screen::Screen;
use t3::{board::Board, display::Display};

use crate::{
    console::Console,
    remote::{Remotes, Request},
    storage::Storage,
};

mod console;
mod remote;
mod storage;

esp_bootloader_esp_idf::esp_app_desc!();

#[allow(clippy::large_stack_frames, reason = "flash access needs a sector-sized buffer")]
#[esp_rtos::main]
async fn main(_spawner: Spawner) -> ! {
    let board = Board::init().await;
    let mut display = board.display;
    let mut radio = board.radio;

    let storage = Storage::new(board.flash);
    let mut remotes = Remotes::load_or_create(storage, board.rng, board.adc1);
    let mut console = Console::new(board.uart0, board.uart0_rx);

    for (i, remote) in remotes.iter().enumerate() {
        info!(
            "Blind {}: remote {}, next seq {:04x}",
            i + 1,
            remote.address(),
            remote.next_sequence()
        );
    }
    info!("{}", console::HELP);
    show_status(&mut display, &remotes, None).await;

    radio.listen();
    loop {
        let mut buf = [0u8; 64];
        let event = select(console.next_request(), radio.receive(&mut buf)).await;

        match event {
            Either::First(request) => {
                info!("Blind {}: sending {:?}", request.blind + 1, request.action);
                remotes.send(&mut radio, request).await;
                radio.listen();
                show_status(&mut display, &remotes, Some(request)).await;
            }
            Either::Second(len) => {
                info!("RX {:02x?}", &buf[..len]);
            }
        }
    }
}

#[allow(clippy::large_stack_frames, reason = "the display driver's futures are large")]
async fn show_status(display: &mut Display, remotes: &Remotes, last: Option<Request>) {
    let mut text = String::new();
    for (i, remote) in remotes.iter().enumerate() {
        let _ = writeln!(text, "{} {} seq {:04x}", i + 1, remote.address(), remote.next_sequence());
    }
    if let Some(Request { blind, action }) = last {
        let _ = write!(text, "\nsent {}:\n{action:?}", blind + 1);
    }

    display
        .show(&Screen::Blinds { positions: remotes.positions() })
        .await;
}
