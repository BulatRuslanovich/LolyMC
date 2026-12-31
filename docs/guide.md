# Getting started

## Play your first instance

1. Start LolyMC without `--demo`. Pick a writable data folder and a local nickname (1–16 letters A–Z, digits or underscores).
2. Press `Ctrl+N`. Name the instance and choose a version such as 1.21.1. Use Vanilla or select a specific Fabric, Quilt, Forge or NeoForge version.
3. Select compatible 64-bit Java or accept the offered Temurin download. Review the destination, size and any loader tools before installing.
4. Launch the instance. You can override Java, memory, JVM arguments and profile for each instance.

Changing your nickname changes your player ID and can affect inventory and permissions. Local profiles cannot join Realms or servers that require Microsoft authentication.

## Add content

- **Local files** — Drop a trusted JAR or ZIP onto the instance and choose its content type.
- **Modrinth** — Search by game version and loader. Review dependencies and replacements, then confirm the downloaded files before applying changes.
- **Modpacks** — Import a `.mrpack`, a CurseForge ZIP or a folder with `manifest.json` and overrides. Supply missing files manually from the project page. Live CurseForge search and downloads are unavailable.

A `.mrpack` export omits worlds, screenshots and profiles. [Back up your library](recovery.md) before changing versions.

## Import from PolyMC or Prism Launcher

Select one instance folder containing `instance.cfg`, `mmc-pack.json` and `.minecraft` or `minecraft`. Review the copy size. LolyMC leaves the source intact and skips credentials, custom commands and external executables. For legacy versions, transfer saves and screenshots only.

To change game version or loader, work on a copy. Disable incompatible mods there and keep the original world until you verify the upgrade.

## Library shortcuts

Use `Ctrl+F` to search, `Enter` to open the first result on the page, `F5` to rescan and `Esc` to go back. Start with `--compact` for [list view](list.png).
