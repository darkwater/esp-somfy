use embedded_graphics::{
    mono_font::{MonoTextStyle, ascii::FONT_6X10},
    pixelcolor::BinaryColor,
    prelude::*,
    text::{Baseline, Text},
};
use esp_hal::{Async, i2c::master::I2c};
use ssd1306::{I2CDisplayInterface, Ssd1306Async, mode::BufferedGraphicsModeAsync, prelude::*};

type Driver = Ssd1306Async<
    I2CInterface<I2c<'static, Async>>,
    DisplaySize128x64,
    BufferedGraphicsModeAsync<DisplaySize128x64>,
>;

pub struct Display {
    driver: Driver,
}

impl Display {
    pub async fn new(i2c: I2c<'static, Async>) -> Self {
        let interface = I2CDisplayInterface::new(i2c);
        let mut driver = Ssd1306Async::new(interface, DisplaySize128x64, DisplayRotation::Rotate0)
            .into_buffered_graphics_mode();
        driver.init().await.expect("display init");

        Self { driver }
    }

    pub async fn show_text(&mut self, text: &str) {
        let style = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);

        self.driver.clear_buffer();
        Text::with_baseline(text, Point::zero(), style, Baseline::Top)
            .draw(&mut self.driver)
            .expect("draw to buffer");
        self.driver.flush().await.expect("display flush");
    }
}
