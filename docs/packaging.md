# Build local packages

1. On each x64 target, run `cargo build --release --locked -p lolymc-desktop` and test `--demo`. If the logo changed, run `cargo run --locked -p lolymc-desktop --example export_brand`.
2. On the Linux packaging host, install NSIS 3, squashfs-tools with Zstandard and desktop-file-utils. Copy the Windows executable into `staging/`.
3. Place [runtime-x86_64](https://github.com/AppImage/type2-runtime/releases/tag/20251108) and its [license](https://github.com/AppImage/type2-runtime/blob/20251108/LICENSE) in `staging/`. Name the license `type2-runtime.LICENSE`. The packager verifies both SHA-256 hashes.
4. Add [third-party notices](dependencies.md) for each platform. Use a fresh output directory for each run.

~~~sh
cargo run --locked -p lolymc-runtime --example package -- \
  --windows staging/lolymc-desktop.exe \
  --linux target/release/lolymc-desktop \
  --runtime staging/runtime-x86_64 \
  --windows-notices staging/THIRD-PARTY-NOTICES-Windows.txt \
  --linux-notices staging/THIRD-PARTY-NOTICES-Linux.txt \
  --out-dir target/dist/candidate
(cd target/dist/candidate && sha256sum -c SHA256SUMS)
~~~

## Test before release

- **Windows ZIP** — Extract to a writable folder and run `LolyMC/lolymc-desktop.exe`. Preserve `LolyMC-data` during upgrades.
- **Windows installer** — Test installation, upgrade, rollback and removal with an isolated library. Compare world files after each step.
- **AppImage** — Run `chmod +x LolyMC-*.AppImage` and launch with `--demo`. Without FUSE, use `--appimage-extract-and-run --demo`. Use persistent `XDG_CONFIG_HOME` and `XDG_DATA_HOME` directories. AppImage disables `--portable`.

Verify artifact provenance and signatures separately. Current builds are unsigned and for local testing.
