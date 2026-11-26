# Handoff

State of the project as of 2026-11-26, for continuing on another host.

## Goal

Control Somfy io-homecontrol blinds (paired with Situo 1 io Pure II remotes) from Home Assistant with own Rust firmware on 2× LilyGO T3 LoRa32 V1.6.1. Existing Situo remotes must keep working.

Constraints:

- Rust no_std, esp-hal 1.x + Embassy (via esp-rtos)
- protocol/application code written in this repo; existing driver crates where they exist (no SX127x FSK crate → own thin driver)
- later: Wi-Fi (esp-radio + embassy-net), MQTT with HA discovery (cover entity)
- scope: one-way (1W) first, i.e. act as an extra remote; two-way undecided

## Working style

- user writes most code themselves, uses Claude as a documentation lookup: short reference-style answers, no long plans
- check in briefly before dumping a full analysis of captured data

## Host setup

| Item | Notes |
|---|---|
| Toolchain | `espup install` (or `update`), then `. ~/export-esp.sh` before building (puts `xtensa-esp32-elf-gcc` on PATH) |
| Template | generated with `esp-generate` 2.0 (`-o esp32 -o unstable-hal -o embassy -o log -o esp-backtrace`) |
| Flash/monitor | `cargo run --release` (runner: `espflash flash --monitor --chip esp32`) |
| Serial | CH9102 `1a86:55d4` → `/dev/ttyACM*`; user must be in `uucp` (Arch) / `dialout` group. Use a data cable (a charge-only cable cost us time) |
| Chip revision | boards are ESP32 **rev v1.1**; esp-hal defaults to requiring v3.0. Fixed in `.cargo/esp-config.toml`: `ESP_HAL_CONFIG_MIN_CHIP_REVISION="100"` |
| rust-analyzer | `esp` toolchain ships none; use nightly's: `rustup which --toolchain nightly rust-analyzer` |

Hardware details (pins, register map) are in [README.md](README.md).

## Code

| File | Contents |
|---|---|
| `src/bin/main.rs` | sniffer: init, SX1276 reset (GPIO23), RX on 868.95 MHz, wait DIO0 (GPIO26), log frame + show on OLED |
| `src/sx1276.rs` | minimal SX1276 FSK RX driver over `embedded_hal::spi::SpiDevice` (register values from laberning) |
| `src/display.rs` | SSD1306 async wrapper: `show_text`, `show_frame` (fields layout, 21 cols × 6 lines, FONT_6X10) |
| `captures/` | raw serial logs of the two sniff sessions |

Sniffer works: RegVersion reads `0x12`, all Situo frames received with no gaps in sequence numbers. Known cosmetic bug: the serial log line of the first frame in a burst is sometimes garbled (the retransmit right after it is clean; no data lost).

## Radio config (RX, working)

FSK, 868.95 MHz, 38.4 kbps, Fdev 19.2 kHz, RxBw/AfcBw `0x13`, LNA `0x23`, RxConfig `0x9E`, PreambleDetect `0xAA`, SyncConfig `0x52` (sync `55 FF`), PacketConfig1 `0x90`, PacketConfig2 `0x70` (IoHomeOn + PowerFrame), PayloadLength `0xFF`, DioMapping1 `0x00`. Image calibration (`0x3B` = `0x40`, wait bit 5) after setting frequency.

In IoHomeOn mode the chip checks and strips the CRC itself and silently drops bad frames. FIFO contents = CTRL0 … MAC.

## Findings from captures

Remotes: **A** = `7a 57 10`, **B** = `1d e7 fe`.

1W frame (CRC stripped):

```
CTRL0 CTRL1 | dst(3) | src(3) | cmd | data | seq(2) | MAC(6)
```

- CTRL0: `f8`/`f6` = order 3, 1W, length of the rest (24/22)
- CTRL1: `00`, or `20` (low-power flag) on the first copy of one frame per burst
- dst: `00 00 3f` (broadcast) or `00 01 bf` (undocumented, likely a group)
- seq: +1 per distinct frame, retransmits repeat seq + MAC

One press = a burst of 5–7 frames, ~118 ms apart:

| Button | Main param in cmd `00` | Button code in cmd `20` (Somfy private) | Frames / seqs used |
|---|---|---|---|
| Up | `00 00` | `00` | 7 / 5 |
| Down | `c8 00` | `01` | 7 / 5 |
| My | `d2 00` | `02` | 5 / 3 (no `00 01 bf` frames) |

Burst for up/down (MP = main param, B = button code):

```
dst 0001bf  00  01 43 [MP] 80 d3 00 00     ×2
dst 00003f  00  01 43 [MP] 00 00           ×2 (first with CTRL1 0x20)
dst 00003f  20  02 ff 01 43 [B] 0c 00 00
dst 00003f  20  02 ff 01 43 [B] 05 ff 00
dst 0001bf  00  01 43 [MP] 80 c8 00 00
```

cmd `00` data = originator `01` (user remote), ACEI `43`, main param (2), functional params. Both remotes send identical payloads; receivers act based on the source address being paired.

## MAC (1W)

Per iown-homecontrol `docs/linklayer.md`:

```
IV  = payload[0..8] (cmd+data, padded 0x55) | checksum(2) | seq(2) | 55 55 55 55
MAC = AES-128(key, IV)[0..6]
```

Checksum algorithm is in the same doc. Pairing (`0x30`) sends our key encrypted with the published global transfer key `34C3466ED88F4E8E16AA473949884373` (IV = our address repeated). Not verifiable against Situo captures (their keys are unknown); verify against the doc's worked example for `0x30` instead.

## Next task: transmit firmware

Goal: pair as a new 1W remote, then send "down" on boot. Hardcoded, no HA yet. Second board is available (one can keep sniffing to check our own transmissions).

Decisions still open:

- how to trigger pairing vs. command (separate binary, const, button, serial input)
- sequence number persistence: must never reuse a seq after reboot, or the motor rejects frames → store in flash (e.g. `esp-storage`), or reserve blocks of seqs
- our node address + key: generate once, hardcode or persist

Pairing procedure on the motor side: hold PROG on an already-paired Situo ~2 s until the blind jogs, then send our enrollment within the window. Never transmit without the antenna attached.

Reference: `laberning/home_io_control`, `components/home_io_control/`:

| File | What to take from it |
|---|---|
| `oneway_transmitter.cpp` | Somfy enrollment = `0x39` (remove self) then `0x30` (add), both to `00 00 3f`; burst of 4 copies (`ONEWAY_BURST_REPEATS`, `proto_timing.h`), same seq for all copies |
| `oneway_controller.h` | low-power class: copy 0 gets CTRL1 `0x20` + long wake preamble (515 ms), other copies normal (10 ms) |
| `proto_timing.h` | preamble durations; SX1276 sends 10 bit periods per preamble byte in IoHomeOn mode |
| `proto_commands.cpp` | `create_1w_execute_command`, `create_1w_add_controller`, `create_1w_remove_controller` (exact frame bytes) |
| `proto_crypto.cpp` | IV, checksum, MAC, key encryption |
| `radio_sx1276.cpp` | `send_packet` / TX path (FIFO write, preamble regs, PA config, PA_BOOST) |
| `oneway_sequence_store.cpp` | sequence persistence approach |

Also `Velocet/iown-homecontrol`: `docs/linklayer.md`, `docs/commands.md`, `scripts/Iown-ioCrypto.py`.
