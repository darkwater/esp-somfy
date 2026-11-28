# esp-somfy

Controls Somfy io-homecontrol blinds (paired with Situo io remotes) from a LilyGO T3 LoRa32 V1.6.1, by acting as an extra one-way (1W) remote per blind.

## Layout

| Path | Contents |
| --- | --- |
| `iohome/` | io-homecontrol protocol, no hardware dependencies: `frame` (1W + 2W link layer), `crypto` (MAC, key wrap), `oneway` (commands, pairing) |
| `screen/` | what the OLED shows: `Screen` (the whole display state) and how it's drawn; previews in the terminal (kitty graphics) |
| `firmware/` | ESP32 firmware workspace |
| `firmware/t3/` | shared T3 board support: `board`, `sx1276` (radio, FSK/OOK, io-homecontrol or continuous mode), `display`, `console` (serial line input), `wifi`, `nvs` (raw flash partition) |
| `firmware/somfy/` | the remote: serial commands → radio, logs received frames; `remote` (one identity per blind), `storage` (identities in flash), `console` (serial commands) |
| `firmware/sniffer/` | general 868 MHz receiver, modes picked on the serial console: `sweep` (RSSI across a range, peak hold on the OLED), `raw` (demodulated pulse timings on an RSSI trigger, symbol rate guess), `iohome` (1W frames) |
| `captures/` | raw serial logs of Situo presses (`captures/buva/` holds local, uncommitted sniffer logs) |
| `tools/buva/` | host-side decoding of `raw` captures: `frames.py` (pulses → bits), `decode.py` (frames + CRC check), `crcsearch.py` |

There are two workspaces: the host one at the root (`iohome`, `screen`) and `firmware/`, whose `.cargo/config.toml` forces xtensa + `build-std`, which would break host tests.

## Development

- Toolchain: `espup install`, then `. ~/export-esp.sh` before building.
- Protocol tests (host): `cd iohome && cargo +nightly test`
- Display preview (host): `cargo +nightly run -p screen [-- 'some\ntext']` (kitty graphics protocol)
- Flash + monitor: `cd firmware && ESPFLASH_PORT=/dev/serial/by-id/usb-1a86_… cargo run --release -p somfy` (or `-p sniffer`)
- The boards are ESP32 rev v1.1; `firmware/.cargo/config.toml` sets `ESP_HAL_CONFIG_MIN_CHIP_REVISION="100"`.
- rust-analyzer: the `esp` toolchain ships none; use nightly's (`rustup which --toolchain nightly rust-analyzer`).
- Opening the serial port resets the board (auto-reset circuit), which skips the rest of each identity's reserved block of 32 sequence numbers.

## Using the remote

Commands on the serial console: `<blind> up | down | stop | my | <0-100> | pair | unpair`, blinds numbered from 1 (`2 down`, `1 80`). Positions are percent closed.

To pair blind *n*: hold PROG on that blind's Situo until the blind jogs (release right away), then send `n pair`.

## Protocol notes

- 1W frame: `CTRL0 CTRL1 | dst(3) | src(3) | cmd | data | seq(2) | MAC(6)`; the SX1276 (IoHomeOn mode) adds and strips the CRC.
- Execute (`cmd 00`): `01 43 <main param (2)> 00 00`, main param = percent × 2 (`c8 00` closed), `d2 00` stop/my. MAC covers cmd + those 6 bytes.
- Each command goes out as 4 copies with the same seq, back to back.
- Motors accept any seq higher than the last one from that remote and ignore equal, lower and wrapped (65535 → 0) ones. The firmware stops sending commands from `0xFF00`.
- Pairing: remote sends `39` (remove controller) then `30` (add controller, key wrapped with the public transfer key, no MAC). Only motors in pairing mode react.
- Holding PROG on a Situo sends: `39` + `30` (itself), then Somfy-private `20 02 03 05 NN` frames (NN counting up, then `ff`) and `2e` around 2 s, which opens the pairing window.
- Each blind has its own motor/receiver; commands are broadcast (`00 00 3f`), so each blind needs its own remote identity.

## Buva RF (BoxStream ventilation)

Worked out from sniffer `raw` mode captures (kept local, in `captures/buva/`); `python3 tools/buva/decode.py <log>` decodes them.

- 868.455 MHz, FSK, 100 kchip/s Manchester (50 kbit/s); ~5 ms per frame. Captured with 100 kHz RX bandwidth; deviation not measured yet.
- Preamble `1010…` chips, then (Manchester, chip pair `10` = 0, `01` = 1) zeros, then `1011`, then 15 bytes MSB first: 13 data + CRC.
- CRC-16, poly `0x1021`, MSB first, over the 13 data bytes, no final XOR, but the initial value is different per sender (ours: panel `0x2c81`, BoxStream `0x8028`). Where it comes from is unknown; frames from one sender always check out with the same one.
- Byte 0 identifies the sender; byte 1 is `fa` in the first frame of a burst and random in the repeat ~180 ms later.
- Panel → unit, setting (1–4): `24 xx 02 01 <setting> 00 …`
- Unit → panel, ~350 ms later: `3b xx 07 04 <setting> <level> 02 06 00 …`, level `0a` / `18` / `22` / `4b` for settings 1–4.
- No counter or rolling code seen: the panel sends byte-identical frames for the same setting minutes apart.
- The panel re-sends its current setting every 60 s on its own (same `set` frame, new byte 1); the unit answers those too. The unit was never seen transmitting unprompted.
- Other senders on the same channel (`ac`→`15`, `d6`→`3c`, `61`, `0e`, `c3`, `77`, `8f`, …) are ~30 dB weaker: probably neighbours' systems. Many of them transmit on a ~1 s grid.

Open questions: FSK deviation (needed to transmit); the exact sync word (captures start at the RSSI trigger, mid-preamble); where the per-sender CRC seeds come from; what `02 06` and the level byte mean; whether the panel would adopt a setting sent by someone else, given its 60 s refresh. Ideas: send `set 4` as the panel and watch the next refresh and the unit's reply, or send a status frame as the unit and see if the panel follows.

Workflow: flash the sniffer to the board, then `python3 -u tools/console.py <port> <seconds> "raw 868.455 fsk 100 -65" > captures/buva/<name>.log` (`-65` dBm only catches our own pair; leave it out for the neighbours too), then `python3 tools/buva/decode.py captures/buva/<name>.log`.

## Hardware Overview

(summarized by AI)

| Part       | Chip                      | Notes                                  |
| ---        | ---                       | ---                                    |
| MCU        | ESP32 (Xtensa, dual core) | `esp` toolchain via espup              |
| Radio      | SX1276                    | 868 MHz matching, PA_BOOST output      |
| Display    | SSD1306 128×64            | I2C `0x3C`                             |
| USB-serial | CH9102 (`1a86:55d4`)      | `/dev/ttyACM0`, no native USB on ESP32 |

### Pins

| Function    | GPIO |
| ---         | ---  |
| SX1276 SCK  | 5    |
| SX1276 MISO | 19   |
| SX1276 MOSI | 27   |
| SX1276 CS   | 18   |
| SX1276 RST  | 23   |
| SX1276 DIO0 | 26   |
| SX1276 DIO1 | 33   |
| SX1276 DIO2 | 32   |
| OLED SDA    | 21   |
| OLED SCL    | 22   |
| LED         | 25   |

### io-homecontrol PHY

| Parameter  | Value                                          |
| ---        | ---                                            |
| Modulation | FSK, NRZ, UART 8N1 framing                     |
| Bitrate    | 38.4 kbps                                      |
| Deviation  | 19.2 kHz                                       |
| Channels   | 868.25 / 868.95 / 869.85 MHz (1W: 868.95 only) |
| CRC        | CRC-16/KERMIT                                  |

### SX1276 FSK registers

F<sub>step</sub> = 32 MHz / 2¹⁹ ≈ 61.035 Hz. SPI write: `addr | 0x80`.

| Register          | Addr            | Value                                                                        |
| ---               | ---             | ---                                                                          |
| RegFifo           | `0x00`          |                                                                              |
| RegOpMode         | `0x01`          | bit 7 = 0 (FSK), bit 3 = 0 (HF); mode bits 2–0: 0 sleep, 1 stdby, 3 TX, 5 RX |
| RegBitrate        | `0x02–0x03`     | `03 41`                                                                      |
| RegFdev           | `0x04–0x05`     | `01 3B`                                                                      |
| RegFrf            | `0x06–0x08`     | 868.25 `D9 10 00` · 868.95 `D9 3C CD` · 869.85 `D9 76 66`                    |
| RegPaConfig       | `0x09`          | bit 7 = 1 (PA_BOOST)                                                         |
| RegRssiValue      | `0x11`          |                                                                              |
| RegRxBw           | `0x12`          |                                                                              |
| RegPreambleDetect | `0x1F`          |                                                                              |
| RegSyncConfig     | `0x27`          |                                                                              |
| RegSyncValue1…    | `0x28…`         |                                                                              |
| RegPacketConfig1  | `0x30`          |                                                                              |
| RegPacketConfig2  | `0x31`          | bit 5 IoHomeOn, bit 4 IoHomePowerFrame                                       |
| RegPayloadLength  | `0x32`          |                                                                              |
| RegFifoThresh     | `0x35`          |                                                                              |
| RegIrqFlags1 / 2  | `0x3E` / `0x3F` |                                                                              |
| RegDioMapping1    | `0x40`          |                                                                              |
| RegVersion        | `0x42`          | reads `0x12`                                                                 |

### References

- Semtech SX1276/77/78/79 datasheet (FSK: §4.2, registers: §6.2)
- https://github.com/laberning/home_io_control
- https://github.com/Velocet/iown-homecontrol
