#!/bin/sh
# Builds the Rust half: libfirmob_core.a, which the app links, and firmob-flash, which it runs.
# --demo adds a pretend device (plugins/demo). Never ship that.
set -eu
cd "$(dirname "$0")/.."
features=; [ "${1:-}" = --demo ] && features="--features firmob-core/demo,firmob-flash/demo"
[ -f .toolchain/env.sh ] && . .toolchain/env.sh
export MACOSX_DEPLOYMENT_TARGET=14.0 CARGO_TARGET_DIR="$PWD/.toolchain/native-target"
(cd native && cargo build --locked --release -p firmob-core -p firmob-flash $features)
