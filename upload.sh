#!/bin/bash

set -euo pipefail

source ~/export-esp.sh

cd firmware
cargo build --release -p somfy

scp target/xtensa-esp32-none-elf/release/somfy \
    sinon-satellite.local:/tmp/somfy.elf

exec \
    ssh -t sinon-satellite.local \
        ESPFLASH_PORT=/dev/serial/by-id/usb-1a86_USB_Single_Serial_5968018703-if00 \
        espflash flash --monitor /tmp/somfy.elf
