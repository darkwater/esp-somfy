use core::fmt::Write;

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

    /// Shows a received 1W frame split into its fields (21 columns × 6 lines):
    ///
    /// ```text
    /// #12 ctl f800 seq 10d8
    /// src 1de7fe dst 0001bf
    /// cmd 00 0143c80080d300
    /// <data, continued>
    /// <data, continued>
    /// mac 606f8d763238
    /// ```
    ///
    /// Frames too short for that layout are shown as plain hex.
    pub async fn show_frame(&mut self, count: u32, frame: &[u8]) {
        let mut text = heapless::String::<160>::new();

        // ctrl(2) dst(3) src(3) cmd(1) seq(2) mac(6)
        if frame.len() < 17 {
            let _ = write!(text, "#{count} len={}", frame.len());
            write_hex_lines(&mut text, frame, 0, 10);
        } else {
            let (data, tail) = frame[9..].split_at(frame.len() - 17);
            let (seq, mac) = tail.split_at(2);
            let _ = write!(text, "#{count} ctl ");
            write_hex(&mut text, &frame[0..2]);
            let _ = write!(text, " seq ");
            write_hex(&mut text, seq);
            let _ = write!(text, "\nsrc ");
            write_hex(&mut text, &frame[5..8]);
            let _ = write!(text, " dst ");
            write_hex(&mut text, &frame[2..5]);
            let _ = write!(text, "\ncmd {:02x} ", frame[8]);
            write_hex_lines(&mut text, data, 7, 10);
            // Pad to line 6 so the MAC always sits at the bottom.
            let lines = text.matches('\n').count();
            for _ in lines..4 {
                let _ = text.push('\n');
            }
            let _ = write!(text, "\nmac ");
            write_hex(&mut text, mac);
        }

        self.show_text(&text).await;
    }
}

fn write_hex(out: &mut impl Write, bytes: &[u8]) {
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
}

/// Writes `bytes` as hex: `first` bytes on the current line, then `per_line` bytes per new line.
fn write_hex_lines(out: &mut impl Write, bytes: &[u8], first: usize, per_line: usize) {
    let (head, rest) = bytes.split_at(first.min(bytes.len()));
    write_hex(out, head);
    for chunk in rest.chunks(per_line) {
        let _ = out.write_char('\n');
        write_hex(out, chunk);
    }
}
