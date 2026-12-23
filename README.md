# SoulKit

Shared building blocks for native [Soulshale](https://soulshale.org) plugins, written in Rust: commands, configuration, messages, positions and safe files. SoulEdit, SoulGuard and SoulPlots build on it, and any other plugin can too.

In the making: positions, polygons, messages and safe files are there; commands, settings and the connection to the server follow. The [design](docs/architecture.md) says what the library will offer, how a plugin uses it, and what counts as a breaking change.

## Check

`scripts/quick-check.sh` checks what a change can break, `scripts/check.sh` everything. You need [Rust](https://rustup.rs) (the toolchain of `rust-toolchain.toml` installs itself), `cargo-deny`, git, bash and Python 3.11 or newer. The rules are in the [conventions](docs/CONVENTIONS.md).

Licensed under the [Apache License 2.0](LICENSE).
