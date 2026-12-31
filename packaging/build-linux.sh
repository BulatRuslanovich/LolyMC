#!/bin/bash
# Build against the Debian 12 C library, even on a newer Linux host.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fetch --locked --target x86_64-unknown-linux-gnu
toolchain="$(rustc --print sysroot)"
registry="${CARGO_HOME:-$HOME/.cargo}/registry"
image=lolymc-build-linux:local
docker build --tag "$image" - < packaging/linux.Dockerfile
mkdir -p target/bookworm
docker run --rm --network none --user "$(id -u):$(id -g)" \
    -v "$toolchain:/rust:ro" -v "$registry:/cargo/registry:ro" \
    -v "$PWD:/src:ro" -v "$PWD/target/bookworm:/build" \
    -e CARGO_HOME=/cargo -e HOME=/tmp -e CARGO_TARGET_DIR=/build \
    -e CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}" \
    -w /src "$image" \
    sh -c 'PATH=/rust/bin:$PATH exec cargo build --frozen --release -p lolymc-desktop'
