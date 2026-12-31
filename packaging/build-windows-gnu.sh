#!/bin/bash
# Cross-build on x64 Linux with the Rust Windows GNU target and MinGW-w64.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
# Keep local workspace and Cargo registry paths out of Rust panic messages.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$PWD=/src"$'\x1f'"--remap-path-prefix=$cargo_home=/cargo"
cargo build --locked --target x86_64-pc-windows-gnu --release -p lolymc-desktop
