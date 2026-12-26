# soulkit

Building blocks for plugins of [Soulshale](https://soulshale.org), a Minecraft server: commands with suggestions and help, checked settings, messages in the language of each player, and files that survive a crash. You describe each command and each setting once, the rest follows.

This crate knows no server, so everything written with it is tested without one. [`soulkit-server`](https://crates.io/crates/soulkit-server) connects it to one.

**Begin with [the guide](https://github.com/hthoene/SoulKit/blob/main/docs/guide.md):** it goes from an empty folder to a published plugin.

| Feature | Brings |
|---|---|
| `commands` (on) | describing, reading, running and explaining commands |
| `config` (on) | settings from a TOML file |
| `state` | a state that is read without a lock and replaced as a whole |
| `folders` | copying, measuring, renaming and deleting whole folders |
| `foreign` | settings of other plugins in YAML |
| `testing` | help for tests, for `dev-dependencies` |

Below 1.0 a breaking change raises the middle number. The [changelog](https://github.com/hthoene/SoulKit/blob/main/CHANGELOG.md) says what to change then.

Apache License 2.0. Not affiliated with Mojang or Microsoft.
