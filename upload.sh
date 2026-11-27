#!/bin/bash

set -euo pipefail

source ~/export-esp.sh

cd firmware
cargo build --release --bin remote

scp target/xtensa-esp32-none-elf/release/remote \
    sinon-satellite.local:/tmp/remote.elf

exec \
    ssh -t sinon-satellite.local \
        ESPFLASH_PORT=/dev/serial/by-id/usb-1a86_USB_Single_Serial_5968018703-if00 \
        espflash flash --monitor /tmp/remote.elf
