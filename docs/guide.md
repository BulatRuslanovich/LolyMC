# Getting started

## Play your first instance

1. Start LolyMC without `--demo`. On the [welcome screen](redesign/welcome.png), choose Russian or English, pick a writable data folder and a local nickname (1–16 letters A–Z, digits or underscores).
2. Press `Ctrl+N` and type a name. The [card preview](redesign/create.png) updates as you choose a version such as 1.21.1. Use Vanilla or select a specific Fabric, Quilt, Forge or NeoForge version.
3. Select compatible 64-bit Java or accept the offered Temurin download. Review the destination, size and any loader tools before installing.
4. Launch the instance. You can override Java, memory, JVM arguments and profile for each instance.

Use [Profiles](redesign/profiles.png) to switch local players or set an avatar. The advanced settings in the instance editor let you pin a profile to that instance. Changing your nickname changes your player ID and can affect inventory and permissions. Local profiles cannot join Realms or servers that require Microsoft authentication.

## Language, themes and updates

Open [Settings](redesign/settings.png) at the bottom of the sidebar. Russian and Lavender are the defaults. Preview English, Mint or [Contrast](redesign/contrast.png), then choose **Save** to keep the changes or **Cancel** to revert. The launcher checks the desktop animation preference when it regains focus. If the desktop does not expose that preference, turn off **Interface animations** here.

**Check now** asks GitHub for the latest stable LolyMC release. Startup checks are off by default. When an update is available, **Open releases** opens the [project releases](https://github.com/BulatRuslanovich/LolyMC/releases) in your browser. You choose whether to download and install anything. Back up your library before an upgrade.

## Profile skins

Open [Profiles](redesign/profiles.png), select the player and choose **Добавить скин**. Choose a PNG or drop it while the skin importer is open. The limit is 1 MiB. A drop in the regular profile view still selects an avatar. Choose classic or slim arms for a 64 × 64 texture. Legacy 64 × 32 textures use classic arms. Rotate the model, then select **Сохранить скин**. A custom avatar takes precedence over the face from the skin.

Saving is local. It does not update a Microsoft account, change the vanilla game client or upload a file. To share the skin on **Chank 4** with SkinsRestorer enabled, follow these steps.

1. Join the server using the same nickname, including case. Check the instance's pinned profile if it differs from the active one.
2. Run `/lolyskin` in game and click **Скопировать ссылку** in the private reply. Stay online. The link works once, lasts three minutes and belongs to this connection. Keep it private.
3. In LolyMC open **Профили → Применить на сервере → Вставить ссылку**. [Check the player and panel domain](redesign/skin-confirm.png) before confirming. The launcher needs no game or admin password.
4. Check the SkinsRestorer reply in Minecraft. The launcher can confirm queue acceptance only. After a successful change the server keeps the selection for that player, including on another computer. Other players can see it without installing LolyMC. Client skin mods may override the server's choice.

For another server with [SkinsRestorer](https://skinsrestorer.net/docs/features/skin-upload), select **Команда для чата**, confirm publication, then **Скопировать команду** and paste it into game chat. The server must allow `/skin url`. Use `/skin clear` there to reset the server selection. Deleting a local skin leaves server selections intact.

The first publication sends a re-encoded PNG and model to [MineSkin](https://docs.mineskin.org/docs/mineskin-api/queue-skin-generation/) with unlisted visibility. [Texture URLs can be shared](https://skinsrestorer.net/docs/integrations/mineskin). LolyMC caches the resulting ID for reuse. The Chank panel receives the ID, model and nickname. If the pairing expires, get a fresh link or copy the generated command.

## Find and launch an instance

An [empty library](empty.png) offers creation, import and discovery. With [one instance](redesign/single.png), use the main button to install or play. Open mods, worlds, logs and settings from the row underneath. Review the destination, file changes and any external tools before approving installation. Progress and cancellation stay available in the library while the task runs.

With [multiple instances](library.png), the panel above the search box always names the launch target. Open a card or list row to select that instance. Search and favorites only filter the results. If the selection falls outside the results, the panel says so. A running game locks a second launch. Open the activity log to see the task.

When you [scroll a long library](redesign/scroll.png), the launch target, search box and page controls stay in view. Status reports and errors can use the full page. Changing a filter or switching views brings the first row into view. Returning from instance details restores your position.

To change a cover, open the instance and choose or drop a PNG or JPEG up to 16 MiB. Check the [cropped preview](redesign/cover-preview-after.png) and save or cancel. If the instance drive is disconnected, reconnect it and retry with the same preview.

## Add content

- **Local files** — Drop a trusted JAR or ZIP onto the instance and choose its content type.
- **Modrinth** — Search by game version and loader. Review dependencies and replacements, then confirm the downloaded files before applying changes.
- **CurseForge** — In [Catalog](redesign/curseforge.png), select CurseForge and choose mods, resource packs or shaders. The selected instance supplies the game version and loader. Review the files and dependencies before installing.
- **Modpacks** — [Import a pack](redesign/packs.png) from a `.mrpack`, a CurseForge ZIP or a folder with `manifest.json` and overrides. Supply missing files manually from the project page.

Online CurseForge access requires an approved API key. Store it as a single line of plain text in `curseforge.key` beside [`lolymc.toml`](recovery.md). Restrict access to your account. Keep this file private, including on portable drives and in backups. Never attach it to a report or redistribute it with the launcher.

LolyMC sends the key only to the CurseForge API. Automatic downloads require explicit project distribution permission, an approved file URL and a SHA-1 checksum. If access or a file is unavailable, you can still import local files. The CurseForge pack importer uses its own manual checklist.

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
