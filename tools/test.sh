#!/bin/sh
# Every test. None of them touches a real device.
# XF1_TEST_FIRMWARE=<folder of official and patched images> adds the byte-for-byte patch tests.
set -eu
cd "$(dirname "$0")/.."
[ -f .toolchain/env.sh ] && . .toolchain/env.sh
export CARGO_TARGET_DIR="$PWD/.toolchain/native-target"
(cd native
  cargo build -q -p firmob-flash --features demo
  scratch=$(mktemp -d)
  FIRMOB_FLASH="$CARGO_TARGET_DIR/debug/firmob-flash" HOME=$scratch cargo test --workspace --features firmob-core/demo,firmob-flash/demo)
cd app && bun exact.mjs test macos
