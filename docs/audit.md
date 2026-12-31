# Compatibility audit

On 30 December 2026, the launcher resolved these Vanilla manifests. Counts show Windows / Linux. Isolated game trials used a reduced asset index without audio. Full gameplay remains unverified.

| Version | Java | Classpath entries | Native archives | Manifest SHA-1 |
|---|---|---|---|---|
| 1.13 | 8 | 44 / 44 | 7 / 7 | c24c2fd37c8ca2e1c18721e2c77caf4d24c87f92 |
| 1.16.5 | 8 | 42 / 42 | 8 / 8 | fba9f7833e858a1257d810d21a3a9e3c967f9077 |
| 1.17.1 | 16 | 45 / 45 | 8 / 8 | e0e7ab5ed6f55bbd874ef95be3c9356d67e64b57 |
| 1.18.2 | 17 | 45 / 45 | 8 / 8 | 1a561f13f2d007d968f01636e726bbb5aabbf01f |
| 1.20.1 | 17 | 65 / 53 | 0 / 0 | 1b7bc59c96a8f0461b9adc15cbe7d3985b2d6004 |
| 1.21.1 | 21 | 71 / 57 | 0 / 0 | 46a0d7e24a0c94496e0390bbe6e6c416d1ee16be |
| 26.4.1 | 25 | 76 / 68 | 0 / 0 | 9e644161ef390571bf01f72f722d6a428aedbbfd |

## Reproduce

~~~sh
cargo run --locked --bin audit
cargo run --locked --bin audit -- --offline
cargo run --locked --bin preview -- 1.21.1 windows
~~~

The first run downloads metadata. The offline run reuses the cache. Inspect `.cache/report.json` and the launch preview.

## Interface

Before the redesign, the Windows debug demo at 1160 × 760 appeared in 1.30 s and 0.35 s on two runs, using about 46 and 45 MiB. Repeat on release builds before drawing conclusions. Linux checks covered X11 with Openbox and frame rendering under Weston.

[Redesign screenshots and release measurements](redesign.md) · [Empty library](empty.png) · [Grid](library.png) · [List](list.png)
