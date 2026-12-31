# Library redesign

The main action belongs to the instance named on the panel. During installation the panel shows progress, speed when available and a cancel action while cancellation is safe. A running game offers its log. If another task prevents launch, the panel identifies that task.

## Single instance at 1862 × 677

| State | Before | After |
|---|---|---|
| Ready | [Original library](redesign/original.png) | [Play and shortcuts](redesign/single.png) |
| Running | [Original activity link](redesign/original-busy.png) | [Running status and logs](redesign/single-busy.png) |

![Single instance with Play and four shortcuts](redesign/single.png)

[Empty library](empty.png) · [Grid](library.png) · [Compact list](list.png) · [Keyboard shortcuts](guide.md#library-shortcuts)

## Forms and navigation

The [welcome screen](redesign/welcome.png) opens with the default nickname selected. Type to replace it. The [instance editor](redesign/create.png) shows the card while you choose a name, version and loader. Advanced settings include profile, Java, memory and JVM options. Repeating `Ctrl+N` focuses the name and keeps the draft. A failed submission scrolls back to the error.

![Instance creation with a Fabric card preview](redesign/create.png)

[Profiles](redesign/profiles.png) and [package import](redesign/packs.png) group related actions. The [worlds screen](redesign/worlds.png) shows how to populate an empty list. The launcher draws five small pixel illustrations locally and caches the image handles. Hover, press, panel and cover transitions ease out over their existing durations. The motion preference applies when saved.

In a [scrolled library at 920 × 620](redesign/scroll.png), the selected instance, search box and pagination stay in view. Only the cards move. The grid reserves 12 px beside the scrollbar and keeps a minimum card width of 220 px. While showing an error or task report, the entire page can scroll so long messages remain readable.

## Language and appearance

Use the language switch on the [welcome screen](redesign/welcome.png) or preview Russian and English in [Settings](redesign/settings.png). The default Lavender theme, Mint and [Contrast](redesign/contrast.png) share the same dimensions. The two Fluent files have 1,042 matching entries. The build checks message IDs and parameters. Technical errors, operating system messages and third-party descriptions can retain their original language.

The Debian 13 X11 run covered 920 × 620 at 100%, 125%, 150% and 200%, including 500 instances, English with reduced motion and Contrast, Russian with Lavender, focus traversal and return from the editor. A separate Mint run checked Settings, offline update feedback and [CurseForge](redesign/curseforge.png) without a key.

## Custom cover preview

Open an instance, choose a portrait PNG or a wide JPEG and scroll to the preview. At `0e8610a`, the preview could paint outside its frame and cover nearby controls. The preview now uses the same clipping as the saved cover. Save and Cancel stay above it.

[Before](redesign/cover-preview-before.png) · [After](redesign/cover-preview-after.png)

The Linux X11 release check used the Zenity file picker with a 320 × 1280 PNG and a 3000 × 260 JPEG. It covered scrolling, resizing to 920 × 620, saving, canceling a replacement, restarting and switching between grid and list. The original cover stayed byte-for-byte identical after cancellation. At 150% scale with reduced motion, the wide cover stayed within the preview and persisted after a restart. A headless tiny-skia regression test checks the actual pixels outside the preview for both aspect ratios.

The follow-up X11 check used drag and drop. A portrait PNG was saved at 920 × 620, then checked in the editor, grid and compact list. After restarting at 150% with reduced motion, a panoramic JPEG stayed inside the preview. Canceling the replacement preserved the original file checksum.

The packaged AppImage repeated the drop test on Debian 13. After scrolling, both [portrait PNG at 100%](redesign/cover-portrait.png) and [wide JPEG at 150%](redesign/cover-wide.png) stayed clear of the buttons. The saved portrait appeared after restart and canceling the other image preserved the saved bytes.

The portable ZIP under Wine also exercised the Windows file chooser, a [missing instance folder](redesign/cover-retry.png), retry, restart and cancellation. Restoring the folder allowed the same preview to be saved. No empty instance was created while it was absent. The linked error example is from X11.

## Installed mods

[Installed files](redesign/details-mods.png) show the local name, version, authors, description, compatibility issues and enablement when available. Selecting a file opens the details beside the list or on a [separate page](redesign/details-mod.png). The examples use synthetic JARs and the launcher logo.

![Installed mod with its file, dependencies and conflicts](redesign/large-mod.png)

## Linux checks on 31 December 2026

Compared the release build at `eed4e86` with the redesign in the working tree. The host ran CachyOS on an Intel Core i5-11400H with integrated Intel UHD graphics. The Debian 13 test container ran Xvfb with six CPUs and 6 GiB of memory. Iced used tiny-skia software rendering. The same system fonts, built-in scene choice and synthetic libraries were available to both builds. The redesign bundles [Inter](../assets/fonts/OFL.txt) at weights 400, 500 and 600 and recomposes landscapes for each aspect ratio.

The normal application loaded isolated TOML libraries with networking disabled. Only the demo used `--demo`. A Java stand-in answered the version probe and recorded the working directory. Double-clicking Play started one child for the chosen instance, including after switching to the fifth card. Switching again exposed the lock. A delayed probe exercised cancellation, and a cached installation exercised review and completion. A missing version exercised the offline error and retry path. These checks cover launcher behavior only.

| Fixture at 100% | First painted pixel before / after | RSS before / after |
|---|---|---|
| One instance, 1862 × 677 | 26 / 30 ms | 28,612 / 31,596 KiB |
| Demo grid, 1160 × 760 | 28 / 28 ms | 23,404 / 26,604 KiB |
| 500 instances, 1160 × 760 | 32 / 32 ms | 25,836 / 28,496 KiB |

These are single warm samples from process start until a nonzero pixel appeared at (5, 5) in the default window. RSS was sampled after resizing to the listed dimensions. Cold starts, full readiness and time to real Java still need separate measurements.

- **X11** — Tested 0, 1, 2, 24, 25 and 500 instances at 100%, 125%, 150% and 200% using 920 × 620, 1160 × 760, 1862 × 677 and 1920 × 1080 logical windows. The 150% run disabled motion. Checked a custom cover, long Cyrillic names, English text, fallback glyphs, focus, search, F5 and navigation. The largest sample at 200% used 67,820 KiB RSS.
- **Wayland** — Captured the native demo on headless Weston with the pixman renderer at 100% and 200%. Fractional scaling and interactive monitor changes remain open.
- **Mods** — Scrolled through a page of a 1,000-file library with valid, missing and corrupt icons. Opened a mod mid-page and returned to the same position. Replaced an archive and checked a description exceeding the 16,000-character display limit. Automated cases cover multiple mods per archive, metadata and icon bounds, stale revisions and Markdown complexity.
- **Catalog** — A separate online X11 session searched Modrinth, displayed PNG and WebP icons, expanded an author’s Markdown description and returned focus to the selected result. Two live metadata tests covered mods, resource packs and shaders. The CDN installation test and external screenshot viewer were skipped.
- **Input and memory** — On 500 instances, 30 alternating keystrokes in search produced a p95 of 43 ms from XTest injection to a visible change in the results heading. RSS went from 28,528 to 28,924 KiB after search and ten round trips between the first two pages. A separate 60-second idle run recorded no additional CPU ticks.

## Scrolling and remaining verification

Each run sent 60 wheel ticks per second, reversing every ten ticks for 30 seconds. A vertical pixel strip sampled through XGetImage detected changes in the 1160 × 760 grid of 500 instances. The optimized build cached the rounded corners of the four built-in thumbnails. Later changes included navigation and contrast adjustments.

| p95 interval between observed changes | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| Original | 118.38 ms | 118.26 ms | 116.98 ms |
| Cached thumbnails | 68.04 ms | 68.34 ms | 67.18 ms |

The longest observed gap after the change was 103.3 ms. This method can miss changes and Xvfb has no physical refresh cycle. The 20 ms frame target remains open.

### Scrolling with fixed controls

A follow-up compared `487e8a5` with the fixed library controls in release builds. The same 500-instance fixture, window, Xvfb server and 30-second wheel pattern were used without concurrent builds. The probe sampled a single column of pixels in the scrolling area and counted at most one visible change per tick. No downloads or game were running.

| Build | p95 gap, run 1 | Run 2 | Run 3 | Longest gap | RSS after run 3 |
|---|---|---|---|---|---|
| `487e8a5` | 70.65 ms | 70.75 ms | 77.69 ms | 108.14 ms | 28,696 KiB |
| Fixed controls | 29.83 ms | 28.06 ms | 28.71 ms | 51.54 ms | 29,312 KiB |

The median of the three p95 gaps fell from 70.75 ms to 28.71 ms. These are intervals between visible changes in the sampled pixels. Measuring presented frames and input latency still requires a physical display.

### Release preparation

The follow-up X11 run used the same grid, wheel pattern and sampling method. The load came from a separate local HTTP client writing and hashing approximately 8 MiB/s. It simulated resource contention. Launcher downloads and live logs still need a separate run.

| Condition | p95 gap, run 1 | Run 2 | Run 3 | Longest gap |
|---|---|---|---|---|
| At rest | 27.75 ms | 26.35 ms | 26.35 ms | 43.25 ms |
| HTTP, file writes and hashing | 26.52 ms | 26.23 ms | 26.39 ms | 30.00 ms |

A separate sequence of 50 single wheel ticks gave 41.13 ms p95 and 42.64 ms maximum from injection to a visible change. The 20 ms frame interval target remains unverified. RSS changed from 31,080 to 31,696 KiB after ten round trips to the creation form. The 60-second idle sample used 0.017% of one CPU.

Run `cargo test --locked --release -p lolymc-desktop profile_library -- --ignored --nocapture` for the CPU-only measurements. With 500 entries, cached lookup took about 1 ns, filtering 3.2 µs, a progress update 44 ns and view construction 42 µs per iteration in one run. This excludes layout and drawing.

### Remaining checks

- **Linux** — Repeat on interactive X11 and Wayland with a 60 Hz display, fractional Wayland scaling, live downloads, log traffic, resize and minimized windows. Trace the UI thread, measure frame presentation and check system motion preferences.
- **Windows** — The GNU target ran under Wine on Linux. Native scaling, monitor changes, keyboard interaction, installation, performance and game startup still need Windows hardware.
- **Both** — Review both languages throughout the full scale and loading matrix. Repeat cold starts and real gameplay with the release packages.
