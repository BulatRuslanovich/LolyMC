# Dependency checks

Use the CI version of `cargo-deny` (0.22.3) with the committed lockfile.

~~~sh
cargo deny --workspace --locked check --show-stats --hide-inclusion-graph
~~~

Review duplicate version warnings and the MPL-2.0 exception for `option-ext` in [deny.toml](../deny.toml). Keep archive header validation covered when updating `zip` from 9.10.1 ([RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2026-0548.html)).

Before distribution, choose a project license and prepare notices for each platform. Include bundled fonts, Iced and the AppImage runtime where applicable. See [packaging](packaging.md).
