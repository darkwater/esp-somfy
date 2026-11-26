# esp-somfy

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
