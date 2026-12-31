# Contributing

Read the [development plan](PLAN.md) and run the [demo](README.md). Use a separate test library and synthetic saves. Keep changes focused and include a regression test for bug fixes.

## Checks

~~~sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked --all-targets
cargo test --workspace --locked --doc
git diff --check
~~~

Describe what changed, how to reproduce it and which platforms you tested. Include screenshots for UI changes. [Report vulnerabilities privately](SECURITY.md).

## CLI smoke test

The CLI uses version folders separate from the desktop library. The first command may fetch metadata. Review the plan before adding `--apply`.

~~~sh
cargo run --locked --bin install -- 1.21.1 ./games
cargo run --locked --bin install -- 1.21.1 ./games --apply --limit 0
cargo run --locked --bin launch -- check 1.21.1 ./games auto Steve
cargo run --locked --bin install -- --list-loaders fabric 1.21.1
cargo run --locked --bin install -- 1.21.1 ./games --loader fabric:0.20.1 --apply
cargo run --locked --bin launch -- play 1.21.1 ./games auto Steve --loader fabric:0.20.1
~~~

[Compatibility audit](docs/audit.md) · [Dependency checks](docs/dependencies.md) · [Packaging](docs/packaging.md)
