#!/bin/bash
# Combine only the exact outputs of the two platform jobs for this version.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["version"])')
if [[ "${1:-}" != "v$version" ]]; then
    echo "Expected tag v$version for this checkout." >&2
    exit 1
fi

base="LolyMC-$version"
out=target/release-assets
windows=target/artifacts/LolyMC-Windows-x64
linux=target/artifacts/LolyMC-Linux-x64
setup="$base-windows-x86_64-setup.exe"
portable="$base-windows-x86_64-portable.zip"
appimage="$base-linux-x86_64.AppImage"

verify() {
    cd "$1"
    shift
    sha256sum "$@" | cmp - SHA256SUMS
}
(verify "$windows" "$portable" "$setup")
(verify "$linux" "$appimage")
mkdir "$out"
cp "$windows/$setup" "$windows/$portable" "$linux/$appimage" "$out/"
chmod +x "$out/$appimage"
git archive --format=tar.gz --prefix="$base/" -o "$out/$base-source.tar.gz" HEAD
cd "$out"
sha256sum LolyMC-* > SHA256SUMS
sha256sum --check SHA256SUMS
