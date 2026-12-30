# LolyMC

[Русский](README.md) · [Recovery](docs/recovery.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

LolyMC is a native Minecraft Java Edition launcher for Windows and Linux x64. Keep multiple instances with different game versions, mods and worlds in one library. Each instance has its own game directory. Instances in the same data folder can share downloaded game components.

**Unofficial Minecraft project. Mojang and Microsoft are not involved in development and do not endorse this product.** LolyMC is in development. It ships without Minecraft files, mods or Java.

![LolyMC library showing four demo instances](docs/library.png)

## Try the interface

Install stable Rust with rustup. Run the following commands from the repository root. Cargo needs network access to fetch any dependencies missing from its cache.

~~~sh
cargo run --locked -p lolymc-desktop -- --demo
~~~

Try searching, marking favorites, opening instance cards and filtering the sample mod lists. Demo mode leaves your library untouched, saves no changes and cannot launch Minecraft. Add `--compact` after `--demo` to open the [list view](docs/list.png). The controls to the right of the search field switch between the two layouts.

## Create and launch an instance

Start the regular application.

~~~sh
cargo run --locked -p lolymc-desktop
~~~

The Russian button labels below match the interface.

1. Choose a nickname using 1–16 ASCII letters, digits or underscores and select a writable data folder. Creating a local profile works offline.
2. Select **Создать сборку** in an empty library or **Новая сборка**. Name the instance and type a Minecraft version such as `1.21.1`. **Получить версии** fetches Mojang's version list. Enable snapshots in the form if needed.
3. Keep **Vanilla** or choose **Fabric**, **Quilt**, **NeoForge** or **Forge**. For modded instances, enter an exact loader version or use **Подобрать версию** to fetch the available releases. Save the instance.
4. Open the instance and select **Подготовить установку**. LolyMC retrieves missing metadata. Forge and NeoForge may also need the installer archive during preparation. In **Активность**, review the destination, Java version, download size, files and any installation tools to be run. Confirm the installation.
5. Select **Играть** to play. Once the instance is ready, LolyMC checks its local files and starts Java without requesting the online version catalog. Use **Проверить и восстановить** to repair missing or damaged components. Downloading replacements requires connectivity.

Minecraft and mods may contact online services. Local profiles cannot join Realms or servers requiring Microsoft authentication.

### Profiles, folders and controls

- Select the nickname in the library header to switch players, create a local profile or choose an avatar. A different nickname produces a different local UUID. Server inventory and permissions may change.
- The **Параметры** page of an instance lets you pin a nickname, memory limit, Java executable or JVM arguments. Empty fields inherit global settings. You can set avatars and covers from PNG or JPEG files up to 16 MiB.
- **Настройки → Папка для новых сборок** changes the default destination for new instances. To move an existing instance with its backups, open **Переместить или удалить**. See [moving and restoring instances](docs/relocate.md) in Russian.
- For portable mode, pass `--portable` or put `portable.txt` next to the executable. LolyMC creates `LolyMC-data` in that directory. With Cargo this may be inside `target/debug`. **Back it up outside the build directory before cleaning it.** Explicitly selected external paths remain absolute.
- Use `Ctrl+F` to find an instance, `Ctrl+N` to create one and `F5` to scan the data folder. `Esc` or `Alt+Left` takes you back.

### Compatibility and Java

LolyMC targets game versions with the modern launch argument format. The earliest stable Vanilla release tested is 1.13. Releases such as 1.12.2 using the legacy format are excluded. Check loader and modpack compatibility separately. Forge and NeoForge require a supported client installer profile and processor set.

| Vanilla examples | Required Java x64 |
|---|---|
| 1.13, 1.16.5 | 8 |
| 1.17.1 | 16 |
| 1.18.2, 1.20.1 | 17 |
| 1.21.1 | 21 |
| 26.4.1 | 25 |

Game metadata determines the required Java version. In `auto` mode, LolyMC looks for a matching JVM. If necessary, it offers to install Eclipse Temurin from Adoptium. It requests a JDK for Java 16 and a JRE for the other versions in the table. The launcher checks the archive's SHA-256 and the Java version and stores the runtime under `runtime/java-<major>` in the data folder. It leaves system Java installations in place.

Game downloads use up to six concurrent connections. Set the bandwidth cap in KiB/s under **Настройки → Дополнительные параметры**. Zero disables the cap. After cancellation, repeat the check to reuse completed downloads.

The [initial test report](docs/audit.md) in Russian lists tested versions and limitations. The isolated game trials used a reduced asset index without audio.

## Mods, packs and existing worlds

The detailed guides linked in the table are in Russian. [Recovery](docs/recovery.md) also has an English quick reference.

| Task | Steps |
|---|---|
| Install a mod and its dependencies | Select the instance and open **Каталог**. Find the project on Modrinth and choose a release. Review replacements after the download and before applying changes. [Modrinth guide](docs/modrinth.md) |
| Add local files | Open **Моды и ресурсы** and drop a JAR or ZIP. Select the content type for an ambiguous ZIP. |
| Import a modpack | In **Пакеты**, open a `.mrpack`, a CurseForge ZIP or a directory with `manifest.json` and `overrides`. Provide missing files and create a new instance. [CurseForge guide](docs/curseforge.md) |
| Import from PolyMC or Prism Launcher | Close the game. Open **Перенос** and select a single instance folder containing `instance.cfg`. Review the report before copying. For legacy versions, choose **Сохранить только миры и скриншоты** to export worlds and screenshots separately. [Migration guide](docs/transfer.md) |
| Change Minecraft version or loader | Select **Сделать копию**, choose the new components and review mod compatibility. Keep the original until you have tested your world in the copy. |
| Export a `.mrpack` | Use **Пакеты → Подготовить экспорт** and check the file list. The pack omits worlds, screenshots, disabled files and profiles. |
| Back up a world or restore your mods | Open **Миры и снимки**. See [backup and recovery](docs/recovery.md). |

CurseForge search and automatic downloads through its API are unavailable. Local import works without a key. For files without a checksum in the manifest, check the project and file IDs on the author's page. Mods, scripts and installation tools can execute code. Use trusted sources and inspect the contents of packs before sharing them.

## Command line

Use a separate data folder for CLI tests. The first command shows the plan, the second applies it. Relative paths such as `./games` resolve from the current directory. Even without `--apply`, the planner can fetch and cache metadata and the installer archive.

~~~sh
cargo run --locked --bin install -- 1.21.1 ./games
cargo run --locked --bin install -- 1.21.1 ./games --apply --limit 0
cargo run --locked --bin launch -- check 1.21.1 ./games auto Steve
~~~

For a specific JVM, pass `--java` and the executable path to `install`. Use that path in place of `auto` in `launch`. The `check` command verifies Java and the installation. With Java 9+, `dry-run` asks the JVM to load the main class without calling `main`. Use `play` to start the game.

For Fabric, list the releases and pin the same version for installation and launch.

~~~sh
cargo run --locked --bin install -- --list-loaders fabric 1.21.1
cargo run --locked --bin install -- 1.21.1 ./games --loader fabric:0.20.1 --apply
cargo run --locked --bin launch -- play 1.21.1 ./games auto Steve --loader fabric:0.20.1
~~~

For Quilt on the same game version, use `quilt:0.30.2`. The CLI uses `instances/1.21.1` for Vanilla and `instances/1.21.1-fabric-0.20.1` for this Fabric example. The GUI assigns a unique ID to each instance it creates. To play a world from your library, open that instance in the GUI.

[Development and metadata checks](CONTRIBUTING.md) · [Reporting a security issue](SECURITY.md) · [Project plan in Russian](PLAN.md)

[Packaging for Windows and Linux](docs/packaging.md) · [Dependency checks](docs/dependencies.md) (in Russian)
