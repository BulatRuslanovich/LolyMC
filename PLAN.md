# LolyMC development plan

## Handoff

| Item | Status on 31 December 2026 |
|---|---|
| Active stages | 03 — application reliability and 11 — release testing |
| Build | `0.0.2-dev` on `master`. Local, unsigned, unpublished. |
| Next | Test the [installer](docs/packaging.md) on clean Windows, including upgrade and rollback. Then finish localization and themes. |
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

- [ ] **00 · Project identity** — Recheck name, domains and trademarks. Review [Minecraft usage guidelines](https://www.minecraft.net/en-us/usage-guidelines), code provenance and the proposed GPL-3.0-only license.
- [x] **01 · Launch prototype** — Resolve manifests and preview launch arguments for [seven Vanilla versions](docs/audit.md).
- [x] **02 · Interface** — Build the native library, original logo, demo and compact view.
- [ ] **03 · Application** — Finish permissions and space checks, concurrent write protection, recovery journals, themes, localization and error handling.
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

## Acceptance tests

Use isolated libraries. Follow the [contributor checks](CONTRIBUTING.md) and record results separately for each platform.

- **Windows** — Native installer upgrade, rollback and removal with preserved saves. Verify portable mode on a removable drive.
- **Linux** — Native AppImage with FUSE, persistent XDG paths and interactive X11 and Wayland sessions.
- **Both** — Repeat full game and loader tests after the ZIP update. Exercise offline launch, interrupted transfers, low disk space, locked files, backup recovery and opening original screenshots.
- **Interface** — Test 0, 1 and 500 instances, 1,000 mods, long names, keyboard navigation, 100–200% scaling and software rendering.
- **Performance** — Measure release builds on the same SSD and library. Target 1.5 s cold start, 700 ms warm start, under 0.5% CPU after 60 s idle, at most 100 MB RAM, 60 fps and 50 MB installed excluding game, Java and caches. Record time to Java separately.

## Session journal

| Date | Work and evidence |
|---|---|
| 2026-12-30 | Audited Vanilla metadata, tested isolated launches, built the Iced prototype and added storage, loaders, content and recovery. Game trials used reduced assets. |
| 2026-12-31 | Added migration, profiles and packaging. Windows passed 191 tests and 2 doc tests, Linux passed 199 and 2. Three tests were ignored on each platform. Dependency checks passed with duplicate warnings. |
| 2026-12-31 | Tested the Windows ZIP, installer under Wine and extracted AppImage under X11. Weston rendered frames. Fixed the NSIS error flag on first install. |
| 2026-12-31 | Consolidated documentation in English and checked local links. No new desktop tests on Windows or Linux. |

Update the handoff, checkboxes and journal after each session.
