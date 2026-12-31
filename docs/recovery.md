# Backup and recovery

Close Minecraft and LolyMC. Copy the settings folder and **every data folder**, including hidden files, to another drive. Keep the originals until you verify the copy.

| Mode | Settings (`lolymc.toml`) | Default data |
|---|---|---|
| Windows | `%APPDATA%\LolyMC\config` | `%LOCALAPPDATA%\LolyMC\data` |
| Linux | `~/.config/lolymc` | `~/.local/share/lolymc` |
| Portable | `LolyMC-data` beside the executable | `LolyMC-data/data` |

The portable ZIP includes `portable.txt`. For a standalone binary, use `--portable`. External paths stay absolute. Back up portable data under `target` before running `cargo clean`.

Keep any `curseforge.key` in a private backup. Remove it from copies you share.

## Recover a settings change

If another copy has the library open, close it before retrying. When LolyMC detects a conflicting edit, preserve both versions and reopen the library before making the change again. A lock file may remain after the launcher closes. Deleting it while a process is active can break write protection.

After an interruption, reconnect any external drives, free space if needed and restart. Leave `.lolymc-edit.json` in the settings folder. LolyMC uses it to finish cleanup or undo an incomplete instance edit. If another program changed the files, recovery stops to protect those changes.

If only `lolymc.toml` is damaged and no recovery journal is pending, close LolyMC and back up the entire settings folder. Keep the damaged file under another name and copy `lolymc.previous.toml`, if available, to `lolymc.toml`. Verify paths and profiles before launching a game. This restores the preceding configuration only. Worlds and instance folders need their own backups.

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
