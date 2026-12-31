# Dependency checks

Use the CI version of `cargo-deny` (0.22.3) with the committed lockfile.

~~~sh
cargo deny --workspace --locked check --show-stats --hide-inclusion-graph
~~~

Review duplicate version warnings and the MPL-2.0 exception for `option-ext` in [deny.toml](../deny.toml). Keep archive header validation covered when updating `zip` from 9.10.1 ([RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2026-0548.html)).

The desktop embeds three static Inter faces. They were generated from the Inter Variable font distributed with `cosmic-text` 0.15.0 at optical size 14, with weights 400, 500 and 600. Packaging includes its [SIL Open Font License](../assets/fonts/OFL.txt).

## Notices in the packages

LolyMC uses [GPL-3.0-only](../LICENSE). The [packager](packaging.md) includes the project license and the Inter license in `NOTICES.txt`. The AppImage also carries the pinned runtime license.

Run [notices.py](../packaging/notices.py) for the exact target used to build the executable. It reads the locked normal dependency tree of `lolymc-desktop`, excludes build tools, development dependencies and procedural macros, and collects the corresponding license files from Cargo's registry. Identical texts share an index entry. Missing or invalid texts stop generation.

Review any fallback licenses on dependency upgrades. Iced subcrates can use the parent project's MIT text and the Windows GNU import library can use the parent winapi licenses. For `clipboard-win`, the generator uses the Boost 1.0 text shipped with `ryu`. The `option-ext` entry links to its unmodified source. The generated list still needs a review of provenance and any additional notices for bundled assets before publication.
