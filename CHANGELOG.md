# Changelog

Versions follow [SemVer](https://semver.org); below 1.0 a breaking change raises the middle number. [Section 8.3 of the design](docs/architecture.md#83-what-counts-as-breaking) says what counts as breaking.

## 0.1.0 (2026-12-23)

The first version. Needs Soulshale 0.1.0-beta.37 or newer.

- `soulkit`: commands with typed arguments, suggestions, help and mistakes that show their place; settings from TOML with `settings!`; messages; texts an admin can change; positions and polygons; files that survive a crash; checks for the tests of a plugin.
- `soulkit-server`: `Kit`, which connects all of that to a server, native and as WASM; `Names` and `Runs` for plugins that run their commands themselves; `Background` and `Soon` for work off the tick.
- `examples/warps`: a whole plugin.
