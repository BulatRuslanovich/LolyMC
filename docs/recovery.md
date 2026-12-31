# Backup and recovery

Close Minecraft and LolyMC. Copy the settings folder and **every data folder**, including hidden files, to another drive. Keep the originals until you verify the copy.

| Mode | Settings (`lolymc.toml`) | Default data |
|---|---|---|
| Windows | `%APPDATA%\LolyMC\config` | `%LOCALAPPDATA%\LolyMC\data` |
| Linux | `~/.config/lolymc` | `~/.local/share/lolymc` |
| Portable | `LolyMC-data` beside the executable | `LolyMC-data/data` |

The portable ZIP includes `portable.txt`. For a standalone binary, use `--portable`. External paths stay absolute. Back up portable data under `target` before running `cargo clean`.

## Restore an instance

| Problem | Action |
|---|---|
| Lost world progress | Restore a world backup into a new `saves` folder entry. Check the directory and game version, as both worlds can share a name. |
| Broken mod update | Undo the last recorded content operation. To replace the entire `mods` folder, restore a mod snapshot. LolyMC snapshots the current folder first. |
| Deleted instance | Reconnect the original drive, free the original destination and restore from Trash. |
| Missing instance | Check filters, startup mode and data folder. Press `F5`, then verify Java and JVM settings. |
| Damaged game files | Review the instance repair plan. Downloads require internet access. |

## Move an instance

Changing the default folder affects new instances. Use the move action to transfer an existing instance and its backups. If interrupted, reconnect both drives and restart LolyMC. Keep temporary folders and the journal until recovery succeeds.

## Share a log

Refresh the log, check the crash date and export sanitized text. Review it for private information before sharing. [Report sensitive issues privately](../SECURITY.md).
