# LolyMC

A native Rust launcher for Minecraft Java Edition on Windows and Linux (x64). Manage separate instances, install mods and back up worlds. LolyMC is in development. Choose Russian or English in Settings.

Use [profile skins](docs/guide.md#profile-skins) to preview a character and share it on Chank 4 or another compatible SkinsRestorer server.

## Try it

With Rust installed, run this from the repository root to preview a sample library.

~~~sh
cargo run --locked -p lolymc-desktop -- --demo
~~~

Remove `-- --demo` to use your own library. The first install requires internet access. Local profiles work offline once the game files are ready.

![LolyMC instance library](docs/library.png)

[Getting started](docs/guide.md) · [Interface preview](docs/redesign.md) · [Backup and recovery](docs/recovery.md) · [Development and checks](CONTRIBUTING.md) · [Security](SECURITY.md)

NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.

## License

LolyMC is licensed under the [GNU General Public License, version 3 only](LICENSE) (GPL-3.0-only). Bundled dependencies and fonts retain their own licenses. See [dependency notices](docs/dependencies.md).
