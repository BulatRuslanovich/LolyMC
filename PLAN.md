# LolyMC development plan

## Handoff

| Item | Status on 31 December 2026 |
|---|---|
| Active stages | 02 — library redesign, 03 — reliability and 11 — release testing |
| Build | `0.0.2-dev` on `master`. Local, unsigned, unpublished. |
| Reliability | See [installation and offline checks](#installation-and-offline-checks) for results by platform. |
| Next | Capture the [UI baseline](#interface-redesign) and prototype the single-instance layout. Keep the release checks scheduled. Test the [installer](docs/packaging.md) on clean Windows, including upgrade and rollback. Then finish localization and themes. |
| Release blockers | Name clearance, project license, third-party notices and platform testing |
| External dependency | Confirm [CurseForge API](https://docs.curseforge.com/rest-api/) access for a standalone desktop client. Keep manual import available. |

## Technical specification

Build an independent Rust launcher for Windows and Linux x64. Support modern Minecraft launch arguments, local profiles and offline play after installation. Exclude versions requiring a separate legacy launch path, including 1.12.2 and earlier.

| Component | Responsibility |
|---|---|
| `lolymc-core` | Deterministic version rules, local UUIDs, dependency resolution, safe paths and launch plans |
| `lolymc-runtime` | Files, downloads, Java, processes, logs, archive validation and recovery |
| `lolymc-desktop` | Native Iced UI with tiny-skia, library grid and list, settings and progress |
| CLI | Reproducible metadata audits, installation and launch checks |

Use stable Rust and the workspace lockfile. Keep Tokio, reqwest and rustls in the runtime. Use Serde for JSON manifests and TOML settings. Keep any SQLite index rebuildable from disk. Plan Fluent resources for Russian and English UI text.

Each instance owns its game directory under `instances/<id>`. Share verified components and caches. Preserve worlds, user changes and the original PolyMC checkout.

Before launch, resolve the profile, Java, game and loader. Show downloads, disk use and external tools for approval. Validate files before committing changes. Run Java outside the UI thread and redact diagnostics.

## Roadmap

Checked items describe implemented work. Remaining acceptance tests follow below.

- [ ] **00 · Project identity** — Check trademarks and recheck domain availability before registration. Review [Minecraft usage guidelines](https://www.minecraft.net/en-us/usage-guidelines), code provenance and the proposed GPL-3.0-only license.
- [x] **01 · Launch prototype** — Resolve manifests and preview launch arguments for [seven Vanilla versions](docs/audit.md).
- [x] **02 · Interface prototype** — Build the native library, original logo, demo and compact view.
- [ ] **02 · Redesign** — Complete the [interface redesign](#interface-redesign), including [mod details](#5-mod-icons-and-descriptions), and verify both platforms.
- [ ] **03 · Application** — Finish concurrent write protection, recovery journals, themes, localization and error handling.
- [x] **04 · Library** — Save profiles, avatars, covers and per-instance settings.
- [x] **05 · Vanilla** — Install, detect Java, repair files and launch offline.
- [x] **06 · Loaders** — Pin Fabric, Quilt, Forge and NeoForge versions.
- [x] **07 · Content** — Install local files and Modrinth projects with dependency review and undo.
- [x] **08 · Packs** — Import local CurseForge packs and import or export Modrinth packs.
- [ ] **08 · Online access** — Add authorized CurseForge search and downloads if approved. Keep secrets out of builds.
- [x] **09 · Recovery** — Restore worlds, mod snapshots and trashed instances. Export sanitized logs.
- [x] **10 · Migration** — Copy PolyMC and Prism instances, move data and preserve originals.
- [x] **11 · Preparation** — Build local packages and publish one English documentation set in the repository.
- [ ] **11 · Release** — Complete acceptance tests, verify notices, document signing status and publish checksums. Make update checks optional.

## Installation and offline checks

- [x] **Disk space** — Check the total declared download size during preview and again before installation. An 8 MiB Linux test volume rejected a 196,922,199-byte install before downloads started. Extraction and third-party processor output can require additional space.
- [x] **Folder access** — Probe the nearest existing parent of each destination with a temporary file before downloading. Reject conflicting paths without overwriting them. Verified denial and recovery as an unprivileged Linux user. Windows ACL tests remain open.
- [x] **Original screenshots** — Windows Photos and Linux ImageMagick via GIO under Xvfb opened the original 800 × 450 PNG with a Cyrillic file name. The file remained unchanged. Repeat with `cargo test --locked -p lolymc-runtime --test worlds open_original_screenshot -- --ignored` in a desktop session.
- [x] **Offline startup** — The CLI launched cached Vanilla 1.21.1 to the welcome screen in Linux Xvfb with Docker networking disabled. The fixture uses reduced assets. Full gameplay and offline Windows startup remain unverified.
- [x] **Locked files** — A Windows sharing violation preserved the old JAR. After unlocking it, retry reused the verified download. Linux also passed the cross-process world lock test.
- [x] **Name and domains** — On 31 December 2026, [GitHub](https://api.github.com/search/repositories?q=lolymc+in:name) returned only this repository. [crates.io](https://crates.io/api/v1/crates?q=lolymc) returned no matches. Verisign RDAP returned HTTP 404 for [lolymc.com](https://rdap.verisign.com/com/v1/domain/lolymc.com) and [lolymc.net](https://rdap.verisign.com/net/v1/domain/lolymc.net). Registration and trademark clearance remain open.

## Interface redesign

**Goal** — Open LolyMC, see which instance is selected and launch it in one click. During a download, see what is happening without leaving the library. Keep the native Rust and Iced stack.

### 1. Capture the baseline

- [ ] Reproduce the 1862 × 677 reference with one instance, both ready and busy. The same artwork appears twice, the search field spans most of the window and the main action becomes a generic activity link.
- [ ] Save matching release-build screenshots and timings before changing layout. Use the same hardware, renderer, scale, fonts, covers and synthetic libraries for each comparison. Record OS, CPU, GPU and commit. Measure the real library separately from the demo.

### 2. Make the library adapt to its contents

- [ ] **Empty** — Show one creation action with secondary links to import or find existing instances. Hide sorting and filters. Give an empty search its own reset action.
- [ ] **One instance** — Use one featured panel. Put name, version, loader, profile, status and primary action on the left. Keep artwork on the right. Below it, offer direct access to mods, worlds, logs and settings. Keep New and Import available. Hide the duplicate tile, count, search and view switch until a second instance exists.
- [ ] **Multiple instances** — Use a compact selected row above a grid or list. Show each cover once. Keep the selected name visible when filtering, show when it is outside the results and never silently switch the launch target. Preserve filters, page, scroll and selection by ID when returning from details.
- [ ] **Navigation** — Keep sidebar labels stable. Group library, catalog and packs together. Put transfers and activity below them, settings at the bottom and profile in the header. Show a task count next to Activity. Give every icon a tooltip and keyboard focus.

### 3. Fix layout and visual hierarchy

Start with these dimensions in logical pixels. Adjust them after checking real text and scaling.

| Area | Proposed behavior |
|---|---|
| Shell | Keep the 920 × 620 minimum usable. Below 1100 wide, collapse the sidebar to a 64 px rail with labels on focus. Otherwise use 192 px. Center content up to 1440 px with 16–32 px gutters. |
| Featured panel | Use 200–240 px height at normal sizes. Below 720 px high, aim for 160–184 px and keep launch controls visible. Allow height to grow when text wraps. |
| Toolbar | Cap search at 420 px. Group view controls, filters and refresh. Move secondary actions into an overflow menu before labels collide. |
| Grid | Derive columns from available content width, 16 px gaps and a 220 px minimum card width. Keep incomplete rows aligned. Offer 56–64 px list rows for dense libraries. |
| Type and controls | Use 28 px page headings, 20 px section headings, 15–16 px body text and 14 px metadata. Align labels and icons vertically in 40 px controls. Use a 4 px spacing scale and consistent 8/12/16 px radii. |

- [ ] In `ui.rs`, replace the built-in scene's stretched `ContentFit::Fill` with proportional cropping. Keep the tower and circular sun visible using an artwork focal point or a separate wide composition. Match the image and overlay clipping at all four corners. Test custom covers from `visuals.rs` too.
- [ ] Use a near-black background, slightly lighter panels and lavender for the main action. Distinguish selection with an outline and marker. Give hover, focus, busy, error and disabled states distinct treatments. Target 4.5:1 text contrast and 3:1 for control boundaries and focus rings.
- [ ] Replace character-count truncation with available-width layout. Keep version and loader readable, expose full names on hover and focus, and test Russian and English labels. Avoid animated backgrounds and blur.

#### Typography and icons

- [ ] Bundle a licensed UI font with Latin and Cyrillic coverage and real Regular, Medium and Semibold weights. Define shared text styles and a monospace style for logs. Include license notices and test fallback glyphs offline.
- [ ] Use one vector icon set for controls with consistent stroke, padding and alignment at 16, 20 and 24 px. Give icon-only buttons accessible names, tooltips and visible keyboard focus. Keep project artwork separate.

#### Microinteractions

- [ ] Use 100 ms color transitions for hover and press, 120 ms for switches and 150 ms fades for panels and cover changes. Show keyboard focus immediately. Never delay input or move surrounding controls.
- [ ] Reverse interrupted transitions from their current state. Stop redraws when idle or minimized. Respect reduced motion and provide an option to disable animations. Keep status text visible without motion.

#### Loading and feedback

- [ ] After 200 ms, show static skeletons matching the final rows, cards and image sizes. Keep existing content visible during refresh. Preserve focus and scroll position as results arrive.
- [ ] Cover first run, empty lists, no matches, missing images, offline mode, progress, cancellation, success and failure across the library, catalog and details. Give each state a clear next action where needed.
- [ ] Show recovery actions for failed installs and game crashes. Identify the affected instance before deletion or restore. Confirm completion and offer undo only when supported.

### 4. Make actions predictable

The current `library()` switches to Activity for any active job. Resolve the visible action from the selected instance ID, operation and actual runtime permissions. Use the same decision in details and keyboard shortcuts.

| State | Primary control | Supporting information |
|---|---|---|
| Missing files | Install | Show download size and destination before approval |
| Plan ready | Review installation | Show changed files and required tools |
| Installing | Progress and current step | Show bytes, speed and cancel only when safe |
| Ready | Play | Show effective profile and Java |
| Starting or running | Starting or Running | Prevent duplicate starts and offer logs |
| Failed | Retry or repair when safe | Show cause, next step and log link |
| Another job active | Keep Play if allowed | Otherwise explain the lock and link to that job |

- [ ] Keep Tab order aligned with the screen. Preserve Ctrl+F, Ctrl+N, F5 and Esc. Enter in search opens the first visible result. Never launch while typing. Restore focus after dialogs.
- [ ] Apply the same controls and progress feedback to creation, catalog, imports and instance details. Keep destructive actions separate and identify the affected instance before confirmation.

### 5. Mod icons and descriptions

- [ ] **Installed mods and catalog** — Show a 40 px icon, display name, author, version and a two-line summary. Keep enabled state and compatibility warnings visible. Use a compact single-line option for large lists.
- [ ] **Details** — Open a side panel, or a full page in narrow windows. Show a larger icon, formatted description, dependencies, conflicts, loader, file name and project links when available. Preserve the list position and filters on return.
- [ ] **Offline metadata** — Read authors, descriptions and declared icons from Fabric, Quilt, Forge and NeoForge archives without executing code. Prefer local metadata for installed files. Use cached provider data only for verified matches. Fall back to initials and the file name when metadata is missing.
- [ ] **Native rendering** — Format Modrinth Markdown with Iced headings, lists, emphasis, code and clickable links. Keep plain text readable. Disable embedded HTML, scripts and automatic remote media. Open approved HTTPS links only on user action.
- [ ] **Performance and safety** — Validate archive paths, cap decompressed bytes and decoded dimensions, and load visible icons in the background. Cache thumbnails by file or project revision. Reserve space to prevent layout shifts.
- [ ] **Acceptance** — Test offline startup, missing and corrupt icons, multiple mods in one JAR, long descriptions and a 1,000-mod scroll while thumbnails load. Verify that replacing a JAR refreshes its details.

### 6. Profile before optimizing

- [ ] Measure input to visible response, frame intervals, filtering, image decoding and task updates separately. Trace the UI thread during downloads, scrolling, live log output and resize. Keep filesystem work, network, hashing and image decoding off that thread.
- [ ] Profile `visible_entries()` in `ui.rs`. It lowercases fields and collects matching indices before slicing a 24-item page. Cache normalized fields on edits and reuse results until the query, filters or data change. Verify invalidation on rename, deletion, import and favorite changes.
- [ ] Preserve the background image cache in `visuals.rs`. Bound decoded bytes and concurrent work. Reuse handles, discard stale results and request thumbnails at display size. Keep pagination until measurements justify virtual scrolling. Render only visible rows in large mod and log views if frame times exceed budget.
- [ ] Coalesce frequent progress messages to at most 10 visual updates per second per job. Deliver completion and errors immediately. Bound log history in memory. Avoid continuous redraws at idle. Compare tiny-skia and GPU rendering only if profiling identifies drawing as a bottleneck.

### 7. Verify before merging

- [ ] On Windows and Linux, compare English and Russian text and icons at each test scale. Simulate fast, slow and failed loads. Check for flashing placeholders, layout shifts and missing feedback with animation disabled.

- [ ] Test 0, 1, 2, 24, 25 and 500 instances plus 1,000 mods. Include long names, missing covers, offline mode, concurrent activity, cancellation and errors. Check 920 × 620, 1160 × 760, 1862 × 677 and maximized windows at 100%, 125%, 150% and 200% where supported.
- [ ] Add tests for action selection, width thresholds, filter invalidation and focus restoration. Compare screenshots for clipped text, uneven corners, stretched art and layout shifts. Verify the selected instance launches once.
- [ ] On a 60 Hz display, target 60 fps during 30 seconds of scrolling, p95 frame interval ≤ 20 ms, no UI stalls over 100 ms and p95 input-to-visible feedback ≤ 100 ms. Repeat three times during downloads and at rest. Check memory after ten page cycles and apply the startup and idle budgets below.
- [ ] **Windows** — Verify native scaling, monitor changes, keyboard navigation and resizing on integrated graphics.
- [ ] **Linux** — Verify X11 and Wayland separately, including fractional scaling, font fallback and software rendering. Record unsupported cases explicitly.

## Acceptance tests

Use isolated libraries. Follow the [contributor checks](CONTRIBUTING.md) and record results separately for each platform.

- **Windows** — Native installer upgrade, rollback and removal with preserved saves. Verify portable mode on a removable drive.
- **Linux** — Native AppImage with FUSE, persistent XDG paths and interactive X11 and Wayland sessions.
- **Both** — Repeat full game and loader tests after the ZIP update. Verify full offline gameplay, interrupted transfers, disk exhaustion during extraction and backup recovery.
- **Interface** — Test 0, 1 and 500 instances, 1,000 mods, long names, keyboard navigation, 100–200% scaling and software rendering.
- **Performance** — Measure release builds on the same SSD and library. Target 1.5 s cold start, 700 ms warm start, under 0.5% CPU after 60 s idle, at most 100 MB RAM, 60 fps and 50 MB installed excluding game, Java and caches. Record time to Java separately.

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

Update the handoff, checkboxes and journal after each session.
