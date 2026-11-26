#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use embassy_executor::Spawner;
use embassy_time::{Duration, Instant, Timer};
use embedded_hal_bus::spi::ExclusiveDevice;
use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    gpio::{Input, InputConfig, Level, Output, OutputConfig},
    i2c::master::{Config as I2cConfig, I2c},
    spi::master::{Config as SpiConfig, Spi},
    time::Rate,
    timer::timg::TimerGroup,
};
use esp_somfy::{display::Display, sx1276::Sx1276};
use log::info;

esp_bootloader_esp_idf::esp_app_desc!();

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[esp_rtos::main]
async fn main(_spawner: Spawner) -> ! {
    esp_println::logger::init_logger_from_env();

    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0, peripherals.FROM_CPU_INTR0);

    info!("Embassy initialized!");

    let i2c = I2c::new(peripherals.I2C0, I2cConfig::default())
        .expect("i2c config")
        .with_sda(peripherals.GPIO21)
        .with_scl(peripherals.GPIO22)
        .into_async();
    let mut display = Display::new(i2c).await;

    let spi = Spi::new(peripherals.SPI2, SpiConfig::default().with_frequency(Rate::from_mhz(4)))
        .expect("spi config")
        .with_sck(peripherals.GPIO5)
        .with_mosi(peripherals.GPIO27)
        .with_miso(peripherals.GPIO19);
    let cs = Output::new(peripherals.GPIO18, Level::High, OutputConfig::default());
    let spi = ExclusiveDevice::new_no_delay(spi, cs).expect("spi device");
    let mut dio0 = Input::new(peripherals.GPIO26, InputConfig::default());

    let mut rst = Output::new(peripherals.GPIO23, Level::Low, OutputConfig::default());
    Timer::after(Duration::from_millis(1)).await;
    rst.set_high();
    Timer::after(Duration::from_millis(10)).await;

    let mut radio = Sx1276::new(spi);
    info!("SX1276 version: {:#04x}", radio.version());
    radio.start_rx(868_950_000);
    display.show_text("Listening on\n868.95 MHz").await;

    let mut count: u32 = 0;
    loop {
        dio0.wait_for_high().await;
        let time = Instant::now().as_millis();

        let mut buf = [0u8; 64];
        let len = radio.read_packet(&mut buf);
        let frame = &buf[..len];
        count += 1;
        info!("{time:8}ms #{count} len={len} {frame:02x?}");

        display.show_frame(count, frame).await;
    }
}
