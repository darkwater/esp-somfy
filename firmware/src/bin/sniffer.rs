//! Logs every 1W frame it hears and shows the latest on the display.

#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use embassy_executor::Spawner;
use embassy_time::Instant;
use esp_backtrace as _;
use esp_somfy::board::Board;
use log::info;
use screen::Screen;

esp_bootloader_esp_idf::esp_app_desc!();

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[esp_rtos::main]
async fn main(_spawner: Spawner) -> ! {
    let board = Board::init().await;
    let mut display = board.display;
    let mut radio = board.radio;

    radio.listen();
    display
        .show(&Screen::text("Listening on\n868.95 MHz"))
        .await;

    let mut count: u32 = 0;
    loop {
        let mut buf = [0u8; 64];
        let len = radio.receive(&mut buf).await;
        let time = Instant::now().as_millis();
        let frame = &buf[..len];
        count += 1;
        info!("{time:8}ms #{count} len={len} {frame:02x?}");

        display.show(&Screen::frame(count, frame)).await;
    }
}
