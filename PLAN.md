# LolyMC development plan

## Handoff

| Item | Status on 31 December 2026 |
|---|---|
| Active stages | 02 — platform acceptance, 04 — live skins and 08 — live CurseForge check |
| Build | [1.0.0 published](https://github.com/BulatRuslanovich/LolyMC/releases/tag/v1.0.0) from `afd2c6f`. [CI packages](docs/packaging.md#github-actions) for Windows MSVC and Linux x64 are unsigned. Public downloads and checksums verified. |
| Reliability | Instance writes use a lock, a [recovery journal](docs/recovery.md#recover-a-settings-change) and a previous settings copy. See [installation and offline checks](#installation-and-offline-checks). |
| Interface | Russian and English, three [themes](docs/redesign.md#language-and-appearance), optional update checks and saved motion preferences. Checked [cover clipping](docs/redesign.md#custom-cover-preview) and [input response](docs/redesign.md#release-preparation) in isolated libraries. |
| Skins | [Profile skins and server setup](docs/guide.md#profile-skins) implemented. Chank 1.8 deployed. Live generation and two-player verification remain open. |
| Next | Run the [acceptance tests](#acceptance-tests) on native Windows and interactive Linux. Verify 60 Hz presentation, real downloads, full game assets and the two live services. |
| Outstanding checks | Name and provenance review, final notice review, live and platform checks. See [project license](LICENSE). |
| CurseForge | Owner confirmed approved [API](https://docs.curseforge.com/rest-api/) access. The [catalog](docs/guide.md#add-content) reads a local key. Fixture tests passed. No live key was available for this run. |

## Technical specification

Build an independent Rust launcher for Windows and Linux x64. Support modern Minecraft launch arguments, local profiles and offline play after installation. Exclude versions requiring a separate legacy launch path, including 1.12.2 and earlier.

| Component | Responsibility |
|---|---|
| `lolymc-core` | Deterministic version rules, local UUIDs, dependency resolution, safe paths and launch plans |
| `lolymc-runtime` | Files, downloads, Java, processes, logs, archive validation and recovery |
| `lolymc-desktop` | Native Iced UI with tiny-skia, library grid and list, settings and progress |
| CLI | Reproducible metadata audits, installation and launch checks |

Use stable Rust and the workspace lockfile. Keep Tokio, reqwest and rustls in the runtime. Use Serde for JSON manifests and TOML settings. Keep any SQLite index rebuildable from disk. Keep Russian and English Fluent resources in sync.

Each instance owns its game directory under `instances/<id>`. Share verified components and caches. Preserve worlds, user changes and the original PolyMC checkout.

Before launch, resolve the profile, Java, game and loader. Show downloads, disk use and external tools for approval. Validate files before committing changes. Run Java outside the UI thread and redact diagnostics.

## Roadmap

Checked items describe implemented work. Remaining acceptance tests follow below.

- [x] **00 · License** — Adopt GPL-3.0-only in the repository and workspace, include the license and generate platform-specific [notices](docs/dependencies.md).
- [ ] **00 · Project identity** — Complete trademark and provenance review, check the release materials against the [Minecraft usage guidelines](https://www.minecraft.net/en-us/usage-guidelines) and recheck domain availability before registration.
- [x] **01 · Launch prototype** — Resolve manifests and preview launch arguments for [seven Vanilla versions](docs/audit.md).
- [x] **02 · Interface prototype** — Build the native library, original logo, demo and compact view.
- [x] **02 · Redesign implementation** — Build the [adaptive library](#interface-redesign), shared launch controls and [mod details](#5-mod-icons-and-descriptions).
- [ ] **02 · Redesign acceptance** — Complete [platform and performance checks](#7-verify-before-merging) on Windows and Linux.
- [x] **03 · Application** — Protect concurrent writes, recover interrupted edits, preserve the previous settings file, and add themes, Russian and English messages and actionable errors.
- [x] **04 · Library** — Save profiles, avatars, covers and per-instance settings.
- [x] **04 · Profile skins** — Validate and preview local PNGs, support classic and slim arms, keep custom avatars and offer explicit MineSkin publication, Chank pairing and a portable SkinsRestorer command.
- [ ] **04 · Skin verification** — Use a consenting test player and live MineSkin. Check another client's view, reconnect from a second computer, and confirm the server reset.
- [x] **05 · Vanilla** — Install, detect Java, repair files and launch offline.
- [x] **06 · Loaders** — Pin Fabric, Quilt, Forge and NeoForge versions.
- [x] **07 · Content** — Install local files and Modrinth projects with dependency review and undo.
- [x] **08 · Packs** — Import local CurseForge packs and import or export Modrinth packs.
- [x] **08 · Online access** — Add authorized CurseForge search, dependency review and verified downloads. Exclude credentials from packages and keep local import available.
- [ ] **08 · Live verification** — Use the approved key to check search, a permitted download and dependency installation in an isolated instance.
- [x] **09 · Recovery** — Restore worlds, mod snapshots and trashed instances. Export sanitized logs.
- [x] **10 · Migration** — Copy PolyMC and Prism instances, move data and preserve originals.
- [x] **11 · Preparation** — Build local packages and publish one English documentation set in the repository.
- [x] **11 · Local distribution** — Include notices, record signing status, generate checksums and provide opt-in update checks.
- [x] **11 · Automation** — Build downloadable Windows and Linux packages on push. Verify tagged assets and include matching sources and checksums.
- [x] **11 · Release verification** — Confirmed the [public release](https://github.com/BulatRuslanovich/LolyMC/releases/tag/v1.0.0), all four SHA-256 values and the matching source archive. The remaining platform and provenance checks are tracked separately.

## Installation and offline checks

- [x] **Disk full during extraction** — A 12 MiB Linux tmpfs ran out of space mid-import. The original survived, no partial instance was published and retry succeeded.
- [x] **Offline loader smoke tests** — After the ZIP update, loaded a test mod and joined a saved world with each of the [four loaders](docs/audit.md#offline-loader-checks-on-31-december-2026) on Linux with reduced assets and networking disabled.
- [x] **Local packaging** — Tested AppImage FUSE and extraction, the portable ZIP and the installer under Wine. See [platform details](docs/packaging.md#local-checks-on-31-december-2026).
- [x] **Disk space** — Check the total declared download size during preview and again before installation. An 8 MiB Linux test volume rejected a 196,922,199-byte install before downloads started. Extraction and third-party processor output can require additional space.
- [x] **Folder access** — Probe the nearest existing parent of each destination with a temporary file before downloading. Reject conflicting paths without overwriting them. Verified denial and recovery as an unprivileged Linux user. Windows ACL tests remain open.
- [x] **Original screenshots** — Windows Photos and Linux ImageMagick via GIO under Xvfb opened the original 800 × 450 PNG with a Cyrillic file name. The file remained unchanged. Repeat with `cargo test --locked -p lolymc-runtime --test worlds open_original_screenshot -- --ignored` in a desktop session.
- [x] **Offline startup** — The CLI launched cached Vanilla 1.21.1 to the welcome screen in Linux Xvfb with Docker networking disabled. The fixture uses reduced assets. Full gameplay and offline Windows startup remain unverified.
- [x] **Locked files** — A Windows sharing violation preserved the old JAR. After unlocking it, retry reused the verified download. Linux also passed the cross-process world lock test.
- [x] **Name and domains** — On 31 December 2026, [GitHub](https://api.github.com/search/repositories?q=lolymc+in:name) returned only this repository. [crates.io](https://crates.io/api/v1/crates?q=lolymc) returned no matches. Verisign RDAP returned HTTP 404 for [lolymc.com](https://rdap.verisign.com/com/v1/domain/lolymc.com) and [lolymc.net](https://rdap.verisign.com/net/v1/domain/lolymc.net). Registration and trademark clearance remain open.

## Interface redesign

**Goal** — Open LolyMC, see which instance is selected and launch it in one click. During a download, see what is happening without leaving the library. Keep the native Rust and Iced stack.

### 1. Capture the baseline

- [x] Reproduce the 1862 × 677 reference with one instance, both ready and busy. The same artwork appears twice, the search field spans most of the window and the main action becomes a generic activity link.
- [x] Save release screenshots and warm measurements for the original and revised library on the same Linux host. See [measurements and comparison limits](docs/redesign.md) for fonts, scene changes, synthetic libraries and demo results.

### 2. Make the library adapt to its contents

- [x] **Empty** — Show one creation action with secondary links to import or find existing instances. Hide sorting and filters. Give an empty search its own reset action.
- [x] **One instance** — Use one featured panel. Put name, version, loader, profile, status and primary action on the left. Keep artwork on the right. Below it, offer direct access to mods, worlds, logs and settings. Keep New and Import available. Hide the duplicate tile, count, search and view switch until a second instance exists.
- [x] **Multiple instances** — Use a compact selected row above a grid or list. Show each cover once. Keep the selected name visible when filtering, show when it is outside the results and never silently switch the launch target. Preserve filters, page, scroll and selection by ID when returning from details.
- [x] Keep search, launch and pagination visible while scrolling multi-instance grids and lists. Reset the position on filter or view changes and allow long reports to use the whole viewport.
- [x] **Navigation** — Keep sidebar labels stable. Group library, catalog and packs together. Put transfers and activity below them, settings at the bottom and profile in the header. Show a task count next to Activity. Give every icon a tooltip and keyboard focus.

### 3. Fix layout and visual hierarchy

Start with these dimensions in logical pixels. Adjust them after checking real text and scaling.

| Area | Proposed behavior |
|---|---|
| Shell | Keep the 920 × 620 minimum usable. Below 1100 wide, collapse the sidebar to a 64 px rail with labels on focus. Otherwise use 192 px. Center content up to 1440 px with 16–32 px gutters. |
| Featured panel | Use 200–240 px height at normal sizes. Below 720 px high, aim for 160–184 px and keep launch controls visible. Allow height to grow when text wraps. |
| Toolbar | Cap search at 420 px. Group view controls, filters and refresh. Move secondary actions into an overflow menu before labels collide. |
| Grid | Derive columns from available content width, 16 px gaps and a 220 px minimum card width. Keep incomplete rows aligned. Offer 56–64 px list rows for dense libraries. |
| Type and controls | Use 28 px page headings, 20 px section headings, 15–16 px body text and 14 px metadata. Align labels and icons vertically in 40 px controls. Use a 4 px spacing scale and consistent 8/12/16 px radii. |

- [x] Replace stretched artwork with proportional cropping in `artwork.rs`. Keep the tower and circular sun visible, match corner clipping and test custom covers from `visuals.rs`.
- [x] Clip custom cover previews before saving. Test portrait PNG and panoramic JPEG selection, cancellation, saving and restart under X11. Check rendered pixels around the action buttons and margins.
- [x] Use a near-black background, slightly lighter panels and lavender for the main action. Distinguish selection with an outline and marker. Give hover, focus, busy, error and disabled states distinct treatments. Target 4.5:1 text contrast and 3:1 for control boundaries and focus rings.
- [x] Replace character-count truncation with available-width layout. Keep version and loader readable, expose full names on hover and focus, and test Russian and English labels. Avoid animated backgrounds and blur.
- [x] Group form fields and actions on first run, in profiles, settings, import and transfer. Preview instance changes with the selected profile and cover. Give empty sections a local illustration and instructions.

#### Typography and icons

- [x] Bundle a licensed UI font with Latin and Cyrillic coverage and real Regular, Medium and Semibold weights. Define shared text styles and a monospace style for logs. Include license notices and test fallback glyphs offline.
- [x] Use one vector icon set for controls with consistent stroke, padding and alignment at 16, 20 and 24 px. Give icon-only buttons accessible names, tooltips and visible keyboard focus. Keep project artwork separate.

#### Microinteractions

- [x] Use 100 ms color transitions for hover and press, 120 ms for switches and 150 ms fades for panels and cover changes. Show keyboard focus immediately. Never delay input or move surrounding controls.
- [x] Reverse hover and press transitions from the current color. Keep status text visible, stop idle redraws and provide a saved reduced-motion setting and environment overrides.
- [x] Read desktop animation preferences on focus via Windows system parameters or the Linux settings portal. Keep manual and environment overrides.
- [ ] Check minimized windows, interrupted panel and image fades and native motion preference changes on both desktops.

#### Loading and feedback

- [x] Delay static placeholders by 200 ms. Retain existing search results, mod rows and cached covers during refresh. Reserve space for thumbnails.
- [ ] Check placeholder geometry and focus through delayed responses on both platforms, including dialogs and secondary screens.
- [x] Cover first run, empty lists, no matches, missing images, offline mode, progress, cancellation, success and failure across the library, catalog and details. Give each state a clear next action where needed.
- [x] Show recovery actions for failed installs and game crashes. Identify the affected instance before deletion or restore. Confirm completion and offer undo only when supported.

### 4. Make actions predictable

The library and instance details resolve the primary action from the selected instance, operation and actual runtime permissions. Starting a task keeps the target bound to its original instance.

| State | Primary control | Supporting information |
|---|---|---|
| Missing files | Install | Show download size and destination before approval |
| Plan ready | Review installation | Show changed files and required tools |
| Installing | Progress and current step | Show bytes, speed and cancel only when safe |
| Ready | Play | Show effective profile and Java |
| Starting or running | Starting or Running | Prevent duplicate starts and offer logs |
| Failed | Retry or repair when safe | Show cause, next step and log link |
| Another job active | Keep Play if allowed | Otherwise explain the lock and link to that job |

- [x] Add Tab navigation to native controls and preserve Ctrl+F, Ctrl+N, F5 and Esc. Enter in search opens the first visible result. Restore focus by ID when returning from library cards and mod details.
- [x] Focus the name on creation, keep drafts on repeated Ctrl+N, and bring validation errors into view after submitting long forms.
- [ ] Audit keyboard order and focus after system file choosers on Windows and Linux.
- [x] Apply the same controls and progress feedback to creation, catalog, imports and instance details. Keep destructive actions separate and identify the affected instance before confirmation.

### 5. Mod icons and descriptions

- [x] **Installed mods and catalog** — Show a 40 px icon, display name, author, installed version or catalog version ID when supplied and a two-line summary. Keep enabled state and compatibility warnings visible. Offer a compact single-line option.
- [x] **Details** — Open a side panel, or a full page in narrow windows. Show a larger icon, formatted description, dependencies, conflicts, loader, file name and project links when available. Preserve the list position and filters on return.
- [x] **Offline metadata** — Read authors, descriptions and declared icons from Fabric, Quilt, Forge and NeoForge archives without executing code. Prefer local metadata for installed files. Use cached provider data only for verified matches. Fall back to initials and the file name when metadata is missing.
- [x] **Native rendering** — Format Modrinth Markdown with Iced headings, lists, emphasis, code and clickable links. Keep plain text readable. Disable embedded HTML, scripts and automatic remote media. Open approved HTTPS links only on user action.
- [x] **Performance and safety** — Validate archive paths, cap decompressed bytes and decoded dimensions, and load visible icons in the background. Cache thumbnails by file or project revision. Reserve space to prevent layout shifts.
- [x] **Acceptance** — Test offline startup, missing and corrupt icons, multiple mods in one JAR, long descriptions and a 1,000-mod scroll while thumbnails load. Verify that replacing a JAR refreshes its details.

### 6. Profile before optimizing

- [ ] Measure input to visible response, frame intervals, filtering, image decoding and task updates separately. Trace the UI thread during downloads, scrolling, live log output and resize. Keep filesystem work, network, hashing and image decoding off that thread.
- [x] Move `visible_entries()` to `library.rs`. Cache normalized fields on edits and reuse filtered index slices until the query, filters or data change. Verify invalidation on rename, deletion, import and favorite changes.
- [x] Preserve bounded background image loading in `visuals.rs`, reuse unchanged handles and discard stale results. Keep 24 entries per page and a 100-line live log view backed by a 500-line buffer.
- [x] Coalesce progress and log batches on worker threads at 100 ms intervals. Flush pending updates before completion or failure. Avoid continuous redraws at idle.
- [x] Profile `visible_entries()`, filtering, task updates and view construction [separately from drawing](docs/redesign.md#release-preparation).
- [ ] If frame times exceed budget on a physical display, measure rendering only visible mod and log rows. Compare tiny-skia with GPU rendering if drawing is the bottleneck.

### 7. Verify before merging

- [ ] On Windows and Linux, compare English and Russian text and icons at each test scale. Simulate fast, slow and failed loads. Check for flashing placeholders, layout shifts and missing feedback with animation disabled.
- [x] Test 0, 1, 2, 24, 25 and 500 instances plus 1,000 mods under X11. Include long names, missing covers, offline mode, concurrent activity, cancellation and errors. Check 920 × 620, 1160 × 760, 1862 × 677 and 1920 × 1080 windows at 100%, 125%, 150% and 200%.
- [ ] Repeat the matrix on Windows and interactive Wayland, including actual maximization and monitor changes.
- [x] Add tests for action selection, width thresholds, filter invalidation and focus restoration. Compare screenshots for clipped text, uneven corners, stretched art and layout shifts. Verify the selected instance launches once.
- [x] Repeat X11 wheel sampling three times at rest and under synthetic I/O. Measure separate single-tick latency, memory over ten page cycles and CPU after 60 seconds idle. See [measurement limits](docs/redesign.md#release-preparation).
- [ ] On a 60 Hz display, target 60 fps during 30 seconds of scrolling, p95 frame interval ≤ 20 ms, no UI stalls over 100 ms and p95 input-to-visible feedback ≤ 100 ms. Repeat three times during downloads and at rest. Check memory after ten page cycles and apply the startup and idle budgets below.
- [ ] **Windows** — Verify native scaling, monitor changes, keyboard navigation and resizing on integrated graphics.
- [x] **Linux smoke tests** — Xvfb at four scales with offline font fallback and headless Weston at 100% and 200%. See the [rendering checks](docs/redesign.md).
- [ ] **Linux desktop** — Verify interactive X11 and Wayland separately, including fractional Wayland scaling and real display timing.

## Acceptance tests

Use isolated libraries. Follow the [contributor checks](CONTRIBUTING.md) and record results separately for each platform.

- **Windows** — Native installer upgrade, rollback and removal with preserved saves. Verify portable mode on a removable drive.
- **Linux** — Native AppImage with FUSE, persistent XDG paths and interactive X11 and Wayland sessions.
- **Both** — Repeat full game and loader tests after the ZIP update. Verify full offline gameplay, interrupted transfers, disk exhaustion during extraction and backup recovery.
- **Interface** — Test 0, 1 and 500 instances, 1,000 mods, long names, keyboard navigation, 100–200% scaling and software rendering.
- **Performance** — Measure release builds on the same SSD and library. Target 1.5 s cold start, 700 ms warm start, under 0.5% CPU after 60 s idle, at most 100 MB RAM, 60 fps and 50 MB installed excluding game, Java and caches. Record time to Java separately.
- **Services** — Check CurseForge with an approved local key. With a consenting player, verify MineSkin publication, pairing, visibility to another client, reconnect from a second computer and server reset.

## Session journal

| Date | Work and evidence |
|---|---|
| 2026-12-30 | Audited Vanilla metadata, tested isolated launches, built the Iced prototype and added storage, loaders, content and recovery. Game trials used reduced assets. |
| 2026-12-31 | Added migration, profiles and packaging. Windows passed 191 tests and 2 doc tests, Linux passed 199 and 2. Three tests were ignored on each platform. Dependency checks passed with duplicate warnings. |
| 2026-12-31 | Tested the Windows ZIP, installer under Wine and extracted AppImage under X11. Weston rendered frames. Fixed the NSIS error flag on first install. |
| 2026-12-31 | Consolidated documentation in English and checked local links. No new desktop tests on Windows or Linux. |
| 2026-12-31 | Reviewed the library screenshot and Iced source. Added the UI redesign and measurement plan. Windows and Linux benchmarks remain pending. |
| 2026-12-31 | Planned native mod icons and formatted descriptions. Windows and Linux UI tests are pending implementation. |
| 2026-12-31 | Added font, icon, motion and loading requirements. Windows and Linux checks await implementation. |
| 2026-12-31 | Added install preflight checks. Windows passed 99 runtime tests and Clippy. Linux passed 43 runtime library and world tests. Tested original image opening separately on both platforms. See [check results](#installation-and-offline-checks). |
| 2026-12-31 | Implemented the adaptive library, instance-specific actions, keyboard focus, motion settings, Inter, offline mod details and native Markdown. Linux passed 219 tests with four ignored by default. Two of those passed separately against live Modrinth metadata. Formatting, Clippy, doc tests and the Windows GNU cross-check passed. See [screenshots and timings](docs/redesign.md). |
| 2026-12-31 | **Linux** — Tested Xvfb at 100–200% and headless Weston at 100% and 200%. Real 60 Hz presentation, interactive monitor changes, fractional Wayland scaling, sustained download and log traffic and a real game launch through the new controls remain open. |
| 2026-12-31 | **Windows** — Native UI, scaling and performance remain untested for this redesign. The cross-check ran on Linux. |
| 2026-12-31 | Fixed [custom cover preview overflow](docs/redesign.md#custom-cover-preview) and added a tiny-skia pixel regression test. Linux passed 220 tests with four ignored, formatting, Clippy and doc checks. Tested the release build on X11 at 100% and 150%. The native Wayland file chooser remains untested. |
| 2026-12-31 | **Windows** — The GNU target cross-check passed on Linux. Native file selection, preview clipping and saving remain untested on Windows. |
| 2026-12-31 | Refined [first run, editor previews, import, profiles and empty screens](docs/redesign.md#forms-and-navigation). Added fixed library controls, eased transitions and keyboard access to the motion preference. The median of three p95 [scrolling samples](docs/redesign.md#scrolling-with-fixed-controls) fell from 70.75 ms to 28.71 ms. |
| 2026-12-31 | **Linux** — Passed 226 tests with four ignored, formatting, Clippy and doc checks. In Xvfb, checked the keyboard-only welcome flow, draft recovery on repeated Ctrl+N, error visibility, 35 synthetic mods, 500 instances, and portrait and wide cover drops at 100% and 150% respectively. Interactive X11 and Wayland, native chooser focus, monitor changes, 60 Hz frame presentation and sustained load remain open. |
| 2026-12-31 | **Windows** — The GNU target cross-check passed on Linux. Native scaling, keyboard and chooser focus, custom covers, scrolling and task performance remain untested on Windows. |
| 2026-12-31 | Added [profile skins](docs/guide.md#profile-skins), a rotating layered preview and optional server sharing. Chank 1.8 passed five Java tests and 123 panel tests. An isolated Paper 26.3 instance registered `/lolyskin`. Backed up Chank 4, deployed the update and verified the sleeping service and rejection of an invalid link over HTTPS. |
| 2026-12-31 | **Linux** — Passed 232 tests with four ignored, formatting, Clippy and doc checks. Exercised Xvfb at 100% and 150%, including import, rotation, profile avatar and restart. An isolated HTTPS test connected the release launcher to the Chank panel with a simulated MineSkin queue and simulated player heartbeats. Verified acceptance, replay rejection and command fallback. Live MineSkin, actual player delivery and interactive Wayland remain open. |
| 2026-12-31 | **Windows** — Both the GNU cross-check and the x64 release build passed on Linux. Native file selection, clipboard, rendering and multiplayer remain untested. |
| 2026-12-31 | Added [English and Russian settings, three themes](docs/redesign.md#language-and-appearance), desktop motion checks and optional GitHub release checks. Added [edit recovery](docs/recovery.md#recover-a-settings-change), conflicts and regression coverage. A missing instance folder now keeps the selected cover ready for retry. |
| 2026-12-31 | Adopted GPL-3.0-only. Built [unsigned packages](docs/packaging.md) with license notices for 299 Linux and 223 Windows GNU dependencies. The MSVC generator produced 222 entries. Cargo-deny covered Linux, Windows GNU and MSVC with 19 duplicate-version warnings and no errors. No publication. |
| 2026-12-31 | Implemented [CurseForge search and downloads](docs/guide.md#add-content). Local HTTP fixtures covered authentication, distribution restrictions, file filtering and dependency selection. Verified the no-key UI. Live API and CDN checks with the approved key remain open. |
| 2026-12-31 | **Linux** — Passed 244 tests plus all six opt-in checks separately, formatting, Clippy and doc checks. These included three live Modrinth tests, disk exhaustion, an original image in ImageMagick and the library benchmark. Tested [four offline loaders](docs/audit.md#offline-loader-checks-on-31-december-2026), AppImage on Debian 12 and 13 X11 and FUSE under Weston. Interactive Linux, physical 60 Hz timing, native motion changes, full assets and live skins remain open. |
| 2026-12-31 | **Windows** — GNU cross-check and release build passed. Under Wine 10, 236 tests passed with six ignored. Verified installer upgrade, rollback and removal, portable mode, appearance, image chooser, retry and cover restart. Native Windows installation, removable drive, ACLs, keyboard, monitors, full gameplay and multiplayer remain open. |
| 2026-12-31 | Prepared 1.0.0 with a shared workspace version and tag validation. Added Windows MSVC and Linux AppImage builds on push. Only the approved first release publishes automatically. Later tags create drafts. |
| 2026-12-31 | **Linux** — Passed 244 tests with six opt-in tests skipped, formatting, Clippy, doc checks and dependency checks with 19 duplicate warnings. Ran the 1.0.0 AppImage under Debian 12 and 13 Xvfb. Interactive displays and full-asset gameplay remain open. |
| 2026-12-31 | **Windows** — Cross-checked and built GNU x64. Wine tested 0.0.2-dev to 1.0.0 upgrade, rollback and removal with preserved saves. Native installer UX, removable drives and gameplay still need dedicated checks. |
| 2026-12-31 | [Tag run](https://github.com/BulatRuslanovich/LolyMC/actions/runs/52942910081) published 1.0.0 as the latest stable release. Downloaded all five assets anonymously and checked the four hashes against the manifest and GitHub. All 193 source files matched the tag. |
| 2026-12-31 | **Windows** — Native MSVC CI passed 236 tests with six opt-in checks skipped. The published installer and portable ZIP ran under Wine 10. Verified upgrade, previous version reinstall, removal, preserved saves and registry version 1.0.0. Native graphical and gameplay checks remain open. |
| 2026-12-31 | **Linux** — Native CI passed 244 tests with six opt-in checks skipped. The published AppImage matched the tested Debian 12 and 13 Xvfb build byte for byte. Physical display timing and full-asset gameplay remain open. |

Update the handoff, checkboxes and journal after each session.
