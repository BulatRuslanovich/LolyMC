# Build and release LolyMC

## GitHub Actions

[Check](../.github/workflows/check.yml) tests pull requests and pushes on Windows and Linux. Every push also builds two downloadable artifacts. Under **Actions → Check**, open the run for your commit and scroll to **Artifacts**.

| Artifact | Contents |
|---|---|
| `LolyMC-Windows-x64` | MSVC installer, portable ZIP with `lolymc-desktop.exe`, SHA-256 manifest |
| `LolyMC-Linux-x64` | AppImage built on Debian 12, SHA-256 manifest |

Set the version once in `[workspace.package]` in the root Cargo manifest and update the lockfile. Add release notes under `docs/releases/v<version>.md` or use generated notes. Push a matching `v<version>` tag on the tested commit. The release job waits for the checks and both builds, verifies their manifests and adds a source archive from the checked-out commit. Only the release job has write permission.

The approved `v1.0.0` tag publishes after the assets have been uploaded. Later tags create drafts for review. Download the assets and verify `sha256sum --check SHA256SUMS` before promoting a draft.

## Local packages

The current builds are unsigned. Use an isolated library for testing. Keep credentials, settings, worlds, game files and caches outside the distribution.

## Build the executables

On an x64 Linux host, install stable Rust, Docker, MinGW-w64, Python 3, NSIS 3, squashfs-tools with Zstandard and desktop-file-utils. Run from the repository root. If the logo changed, regenerate the assets with `cargo run --locked -p lolymc-desktop --example export_brand` first.

~~~sh
rustup target add x86_64-pc-windows-gnu
bash packaging/build-linux.sh
bash packaging/build-windows-gnu.sh
~~~

The Linux build uses Debian 12 for its system libraries. Cargo fetches locked dependencies on the host. The container compiles with networking disabled and mounts the checkout and registry read-only. Check the ELF library requirements with `readelf --version-info target/bookworm/release/lolymc-desktop` before testing on older distributions.

The Windows script remaps local source paths. For native Windows builds, run `cargo build --release --locked -p lolymc-desktop` on Windows and copy the executable to the packaging host. For MSVC, substitute `x86_64-pc-windows-msvc` in the notices command and use the matching executable. Test both targets with `--demo`.

## Assemble and verify

Place [runtime-x86_64](https://github.com/AppImage/type2-runtime/releases/tag/20251108) and its [license](https://github.com/AppImage/type2-runtime/blob/20251108/LICENSE) in `target/staging/`. Name the license `type2-runtime.LICENSE`. The packager verifies both SHA-256 hashes. Generate [third-party notices](dependencies.md) for each build and use a fresh output directory.

~~~sh
mkdir -p target/staging
python3 packaging/notices.py x86_64-pc-windows-gnu target/staging/windows.txt
python3 packaging/notices.py x86_64-unknown-linux-gnu target/staging/linux.txt
cargo run --locked -p lolymc-runtime --example package -- \
  --windows target/x86_64-pc-windows-gnu/release/lolymc-desktop.exe \
  --linux target/bookworm/release/lolymc-desktop \
  --runtime target/staging/runtime-x86_64 \
  --windows-notices target/staging/windows.txt \
  --linux-notices target/staging/linux.txt \
  --out-dir target/dist/candidate
(cd target/dist/candidate && sha256sum -c SHA256SUMS)
~~~

For a release, prepare the matching source archive from the same clean revision used for both builds. Include the lockfile, licenses, assets and packaging scripts. Replace the example version with the desktop version.

~~~sh
version=1.0.0
git archive --format=tar.gz --prefix="LolyMC-$version/" \
  -o "target/dist/candidate/LolyMC-$version-source.tar.gz" HEAD
(cd target/dist/candidate && sha256sum LolyMC-* > SHA256SUMS && sha256sum -c SHA256SUMS)
~~~

Review the archive and notices. If signing is added, sign the executables before packaging, sign the final installers and regenerate the checksums after signing. Checksums alone cannot identify the publisher.

## Test before release

- **Windows ZIP** — Extract to a writable folder and run `LolyMC/lolymc-desktop.exe`. Preserve the entire `LolyMC-data` folder during upgrades.
- **Windows installer** — Test installation, upgrade, rollback and removal with an isolated library. Compare world files after each step.
- **AppImage** — Run `chmod +x LolyMC-*.AppImage` and launch with `--demo`. Without FUSE, use `--appimage-extract-and-run --demo`. Use persistent `XDG_CONFIG_HOME` and `XDG_DATA_HOME` directories. AppImage disables `--portable`.

### Local checks on 31 December 2026

**Linux** — A host build requested glibc 2.43. Rebuilding on Debian 12 lowered the highest required GLIBC symbol version to 2.35. The AppImage opened under Debian 12 and 13 Xvfb with extraction enabled. On the host, a FUSE launch under Weston reused the existing English XDG library. The mounted executable matched the Debian build. Physical displays, fractional Wayland scaling and cold starts still need testing.

**Windows** — The x64 GNU build ran under Wine 10. Tests covered installation, replacement with an earlier development build, another upgrade, removal, reinstall and a portable library moved to a Cyrillic directory. Both builds had the same development version. A separate fault injection after replacing two files restored all four previous hashes. Synthetic saves and an unrelated file survived. Repeat on clean native Windows, including ACLs and a removable drive.
