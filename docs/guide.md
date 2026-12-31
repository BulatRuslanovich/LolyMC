# Getting started

## Play your first instance

1. Start LolyMC without `--demo`. On the [welcome screen](redesign/welcome.png), pick a writable data folder and a local nickname (1–16 letters A–Z, digits or underscores).
2. Press `Ctrl+N` and type a name. The [card preview](redesign/create.png) updates as you choose a version such as 1.21.1. Use Vanilla or select a specific Fabric, Quilt, Forge or NeoForge version.
3. Select compatible 64-bit Java or accept the offered Temurin download. Review the destination, size and any loader tools before installing.
4. Launch the instance. You can override Java, memory, JVM arguments and profile for each instance.

Use [Profiles](redesign/profiles.png) to switch local players or set an avatar. The advanced settings in the instance editor let you pin a profile to that instance. Changing your nickname changes your player ID and can affect inventory and permissions. Local profiles cannot join Realms or servers that require Microsoft authentication.

## Find and launch an instance

An [empty library](empty.png) offers creation, import and discovery. With [one instance](redesign/single.png), use the main button to install or play. Open mods, worlds, logs and settings from the row underneath. Review the destination, file changes and any external tools before approving installation. Progress and cancellation stay available in the library while the task runs.

With [multiple instances](library.png), the panel above the search box always names the launch target. Open a card or list row to select that instance. Search and favorites only filter the results. If the selection falls outside the results, the panel says so. A running game locks a second launch. Open the activity log to see the task.

When you [scroll a long library](redesign/scroll.png), the launch target, search box and page controls stay in view. Status reports and errors can use the full page. Changing a filter or switching views brings the first row into view. Returning from instance details restores your position.

To change a cover, open the instance and choose or drop a PNG or JPEG up to 16 MiB. Check the [cropped preview](redesign/cover-preview-after.png) and save or cancel.

## Add content

- **Local files** — Drop a trusted JAR or ZIP onto the instance and choose its content type.
- **Modrinth** — Search by game version and loader. Review dependencies and replacements, then confirm the downloaded files before applying changes.
- **Modpacks** — [Import a pack](redesign/packs.png) from a `.mrpack`, a CurseForge ZIP or a folder with `manifest.json` and overrides. Supply missing files manually from the project page. Live CurseForge search and downloads are unavailable.

Select an [installed mod](redesign/details-mods.png) to inspect its authors, file, loader, dependencies and conflicts. The [details panel](redesign/large-mod.png) switches to a [separate page](redesign/details-mod.png) in narrow windows. Local metadata works offline. Initials take the place of missing or unreadable icons. Refresh the list after replacing files outside LolyMC.

A `.mrpack` export omits worlds, screenshots and profiles. [Back up your library](recovery.md) before changing versions.

## Import from PolyMC or Prism Launcher

Select one instance folder containing `instance.cfg`, `mmc-pack.json` and `.minecraft` or `minecraft`. Review the copy size. LolyMC leaves the source intact and skips credentials, custom commands and external executables. For legacy versions, transfer saves and screenshots only.

To change game version or loader, work on a copy. Disable incompatible mods there and keep the original world until you verify the upgrade.

## Library shortcuts

| Key | Action |
|---|---|
| `Ctrl+N` | Focus the name in a new or open draft |
| `Ctrl+F` | Return to the library and focus search when multiple instances exist |
| `Enter` in search | Open the first visible result on the current page |
| `Tab` or `Shift+Tab` | Move focus forward or backward |
| `Enter` or `Space` on a button | Activate the focused button |
| `F5` | Rescan the library and reload covers |
| `Esc` | Clear the library search or go back |

Start with `--compact` for [list view](list.png). Disable animations in settings or set `LOLYMC_REDUCED_MOTION=1` before launch.
