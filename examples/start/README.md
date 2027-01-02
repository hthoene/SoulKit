# __plugin_name__

A plugin for [Soulshale](https://soulshale.org): `/roll` rolls a die and remembers the best roll of each player.

## Install

Put **one** of the two files on the server and restart it:

| File | Copy it into | Runs on |
|---|---|---|
| `__plugin_id__.soul` | `plugins/` | the systems it was built for; the fastest |
| `__plugin_id__.wasm` | `plugins/wasm/` | every system |

## Build

You need [Rust](https://rustup.rs), [git](https://git-scm.com) and the build tool:

```sh
cargo install --locked --git https://github.com/hthoene/soulshale-wasm --tag v0.1.10 soulshale-wasm-pack
```

```sh
cargo test              # the tests, without a server
soulshale-wasm build    # both files, in dist/
```

## Where things are

| File | What is in it |
|---|---|
| `src/lib.rs` | the code |
| `lang/en_us.json` | the texts players see |
| `plugin.toml` | id, name, version, authors: what the server reads |
| `soulshale-plugin.toml` | what the plugin list on soulshale.org shows |
| `.github/workflows/build.yml` | builds the files for all systems on GitHub |

How to go on: [the guide of SoulKit](https://github.com/hthoene/SoulKit/blob/main/docs/guide.md). It also shows how to add [a page for SoulPanel](https://github.com/hthoene/SoulKit/blob/main/docs/guide.md#8-a-page-for-soulpanel), so that operators can change your settings in the browser. We recommend it; the plugin runs the same without it.
