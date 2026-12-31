# Dependency checks

Use the CI version of `cargo-deny` (0.22.3) with the committed lockfile.

~~~sh
cargo deny --workspace --locked check --show-stats --hide-inclusion-graph
~~~

Review duplicate version warnings and the MPL-2.0 exception for `option-ext` in [deny.toml](../deny.toml). Keep archive header validation covered when updating `zip` from 9.10.1 ([RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2026-0548.html)).

The desktop embeds three static Inter faces. They were generated from the Inter Variable font distributed with `cosmic-text` 0.15.0 at optical size 14, with weights 400, 500 and 600. Packaging includes its [SIL Open Font License](../assets/fonts/OFL.txt).

Before distribution, choose a project license and prepare notices for each platform. Include bundled fonts, Iced and the AppImage runtime where applicable. See [packaging](packaging.md).
