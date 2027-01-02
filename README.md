<p align="center">
  <img src="docs/assets/logo.svg" width="112" alt="SoulKit logo">
</p>

<h1 align="center">SoulKit</h1>

<p align="center">
  <b>Shared building blocks for Soulshale plugins.</b><br>
  Commands, settings, messages, safe files and data per player, in Rust. Native and WASM from the same code.
</p>

<p align="center">
  <a href="https://crates.io/crates/soulkit"><img src="https://img.shields.io/crates/v/soulkit?label=crates.io&color=e2ac3f" alt="Latest version"></a>
  <a href="https://github.com/hthoene/soulshale/releases"><img src="https://img.shields.io/badge/Soulshale-0.1.0--beta.45%20or%20newer-e2ac3f" alt="Needs Soulshale 0.1.0-beta.45 or newer"></a>
  <img src="https://img.shields.io/badge/Minecraft-26.4.1-62b47a" alt="Minecraft 26.4.1">
  <a href="rust-toolchain.toml"><img src="https://img.shields.io/badge/rust-1.99-dea584?logo=rust" alt="Rust 1.99"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache 2.0"></a>
</p>

<p align="center">
  <a href="https://soulshale.org"><img src="https://img.shields.io/badge/website-soulshale.org-e2ac3f" alt="Website of Soulshale"></a>
  <a href="docs/architecture.md"><img src="https://img.shields.io/badge/docs-in%20this%20repository-e2ac3f" alt="Documentation"></a>
  <a href="https://discord.soulshale.org"><img src="https://img.shields.io/badge/Discord-join-5865f2?logo=discord&logoColor=white" alt="Discord"></a>
</p>

<p align="center">
  <a href="#a-plugin">A plugin</a> ·
  <a href="#what-it-does">What it does</a> ·
  <a href="#start-your-own">Start your own</a> ·
  <a href="#crates">Crates</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="#help">Help</a>
</p>

> [!NOTE]
> **For plugin developers.** SoulKit is no plugin and does nothing on a server by itself. It is young: below 1.0 a breaking change raises the middle number, so name it as below and read the [changelog](CHANGELOG.md) before you take the next one.

> **Built with AI.** SoulKit is developed with AI. A person decides what is changed and what is released, and every change has to pass the automatic checks first.

## A plugin

It is four small files. **New to this?** [The guide](docs/guide.md) goes from an empty folder to a published plugin.

`Cargo.toml`:

```toml
[package]
name = "dice"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
soulkit = "0.11"
soulkit-server = "0.11"
```

`plugin.toml`:

```toml
id = "dice"
name = "Dice"
version = "0.1.0"
api = "1.0"
```

`src/lib.rs`:

```rust,no_run
use soulkit::arguments;
use soulkit::command::kind::Whole;
use soulkit::command::{App, Command, Commands, Or};
use soulkit::message::Message;
use soulkit_server::sdk::{self, prelude::{Load, Plugin, Result}};
use soulkit_server::{Act, Kit};

/// What the library has to know about the plugin.
struct Dice;

impl App for Dice {
    type Own = ();    // what commands and argument types may use
    type Effect = Act; // what a command can want besides an answer: any call into the server
}

arguments! {
    struct Input for Dice {
        sides: u32 = Or(Whole(2, 100), "6"),
    }
}

const ROLL: Command<Dice> = Command::new(&["roll"], "dice.roll", |given, _| {
    let sides = Input::read(given)?.sides;
    let rolled = std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.subsec_nanos());
    Ok(Message::new("roll.done").arg(rolled % sides + 1).into())
})
.text("roll")
.takes(Input::PARAMS);

const COMMANDS: Commands<Dice> = &[&[&ROLL]];

struct DicePlugin;

impl Plugin for DicePlugin {
    fn load(load: &mut Load<Self>) -> Result<Self> {
        let kit = Kit::new("dice", COMMANDS, |_| ()).named("Dice");
        kit.load(load)?;
        Ok(Self)
    }
}

sdk::export_plugin!(DicePlugin);
```

`lang/en_us.json`:

```json
{ "dice.roll.help": "Rolls a die.", "dice.roll.done": "You rolled %s." }
```

[`soulshale-wasm build`](docs/guide.md#1-set-up) makes the packages `dice.soul` and `dice.wasm` from it. An operator who types `/roll` reads, in the colours of [all our plugins](docs/chat-design.md):

```text
Dice » You rolled 4.
```

`/roll x` answers "Not a whole number.", with the mistake marked, and `Usage: /roll [sides=6]`.

## What it does

You describe each command and each setting once. The rest follows from that:

- **Commands:** reading what was typed, mistakes with their place, suggestions, help and registration at the server.
- **Settings:** a `config.toml` with explanations, checked, and carried over when defaults change.
- **Messages:** one look for all plugins, in the language of each player, with the right plural form and numbers as usual there. An operator can change or translate every text.
- **Files and data per player** that survive a crash.
- **Functions for other plugins,** and for AI agents, as types both sides share.
- **Protection of places,** for plugins that need it.

What a plugin does not use costs nothing while it runs.

## Start your own

Follow [the guide](docs/guide.md). It makes a project of your own from [`examples/start`](examples/start), a small plugin with a command, a setting, a text and something it saves.

| Example | Shows |
|---|---|
| [`examples/start`](examples/start) | the template to begin with; words such as `__plugin_id__` become your plugin's name |
| [`examples/dice`](examples/dice) | what the guide makes of it: an argument, a cooldown, a page for a panel |
| [`examples/warps`](examples/warps) | a larger plugin: arguments of its own, questions, travelling, data per player, functions for other plugins ([`warps-api`](examples/warps-api)) |
| [`examples/tour`](examples/tour) | a plugin that uses the functions of another one |

**In a plugin you have already:** `cargo add soulkit soulkit-server`, and `cargo add --dev soulkit --features testing` for tests. Do not name Soulshale's SDK as well: it comes along as `soulkit_server::sdk`. A new project gets the newest SDK, which may need a newer server than the table says; `Cargo.lock` keeps what a plugin has.

How plugins work in general: [Soulshale's guide](https://github.com/hthoene/soulshale/blob/dev/docs/plugins.md).

| SoulKit | Oldest server | Rust |
|---|---|---|
| 0.12 | Soulshale 0.1.0-beta.45 or newer for Minecraft 26.4.1 | 1.99 |
| 0.11 | Soulshale 0.1.0-beta.42 or newer for Minecraft 26.4.1 | 1.99 |
| 0.10 | Soulshale 0.1.0-beta.42 or newer for Minecraft 26.4.1 | 1.99 |
| 0.9 | Soulshale 0.1.0-beta.41 or newer for Minecraft 26.4.1 | 1.99 |
| 0.8 | Soulshale 0.1.0-beta.40 for Minecraft 26.4.1 | 1.99 |
| 0.5 to 0.7 | Soulshale 0.1.0-beta.39 for Minecraft 26.4.1 | 1.99 |
| 0.1 to 0.4 | Soulshale 0.1.0-beta.37 for Minecraft 26.4.1 | 1.99 |

## Crates

`soulkit`, `soulkit-server` and `soulkit-api` are on [crates.io](https://crates.io/crates/soulkit), the others only here. `soulkit-web` can be added from git beside them. A plugin that needs `soulkit-protect` takes all crates from git, with one tag.

| Crate | Holds |
|---|---|
| `soulkit` | Commands, settings, messages, positions, files, data per player and of the whole plugin; knows no server and is tested without one. Features: `commands` and `config` (on), `testing` for `dev-dependencies` |
| `soulkit-server` | The connection to Soulshale, and its SDK as `soulkit_server::sdk` |
| `soulkit-api` | For plugins that call others or are called: requests, answers, refusals, events and orders as types, the same on both sides |
| `soulkit-web` | Only for native builds: fetches files from the web and sends them there, without reaching what only the server can reach |
| `soulkit-protect` | Only for plugins that protect places: what is done there, by whom, and the question whether it may be; without a server |
| `soulkit-protect-server` | Asks such a plugin before something happens on the server, and prevents what it refuses |

## Documentation

| Page | What is in it |
|---|---|
| [Guide](docs/guide.md) | From an empty folder to a published plugin |
| [docs.rs](https://docs.rs/soulkit), [for the server](https://docs.rs/soulkit-server), [between plugins](https://docs.rs/soulkit-api) | The reference; each module begins with an example |
| [Design](docs/architecture.md) | What belongs into the library, what will come, and what counts as a breaking change |
| [Chat design](docs/chat-design.md) | One look for all messages |
| [Translating](docs/translating.md) | How to add a language to your server |
| [README design](docs/readme-design.md) | One look for the front pages of our repositories |
| [Releases](docs/releases.md) | How this library and all plugins are released |
| [Functions for agents](docs/tools.md) | The agreement by which a plugin offers functions to AI agents, in any language |
| [Pages for a panel](docs/panel.md) | The agreement by which a plugin shows and changes its settings and contents in a panel, in any language |
| [Changelog](CHANGELOG.md) | What each version has brought |

These pages describe `main`.

## Used by

| | Plugin | What it is |
|---|---|---|
| <img src="https://raw.githubusercontent.com/hthoene/SoulEdit/main/docs/assets/logo.svg" width="32" alt=""> | [SoulEdit](https://github.com/hthoene/SoulEdit) | World editing: selections, brushes, schematics and undo |
| <img src="https://raw.githubusercontent.com/hthoene/SoulGuard/main/docs/assets/logo.svg" width="32" alt=""> | [SoulGuard](https://github.com/hthoene/SoulGuard) | Region protection: who may build, use and fight where |
| <img src="https://raw.githubusercontent.com/hthoene/SoulPlots/main/docs/assets/logo.svg" width="32" alt=""> | [SoulPlots](https://github.com/hthoene/SoulPlots) | Plots: worlds in which every player gets a place of their own |
| <img src="https://raw.githubusercontent.com/hthoene/SoulWorlds/main/docs/assets/logo.svg" width="32" alt=""> | [SoulWorlds](https://github.com/hthoene/SoulWorlds) | Many worlds on one server, with portals and separate inventories |
| <img src="https://raw.githubusercontent.com/hthoene/SoulMCP/main/docs/assets/logo.svg" width="32" alt=""> | [SoulMCP](https://github.com/hthoene/SoulMCP) | AI agents such as Claude Code and Codex look after your server, on your terms |
| <img src="https://raw.githubusercontent.com/hthoene/SoulPanel/main/docs/assets/logo.svg" width="32" alt=""> | [SoulPanel](https://github.com/hthoene/SoulPanel) | Set up your plugins in the browser: type a command, open the link |

## Help

- [Report a problem](https://github.com/hthoene/SoulKit/issues) or tell us what is missing
- [Discord](https://discord.soulshale.org): questions and news about Soulshale and its plugins

## Changing SoulKit

You need [Rust](https://rustup.rs) (the toolchain of `rust-toolchain.toml` installs itself), `cargo-deny`, git, bash and Python 3.11 or newer.

```sh
scripts/quick-check.sh        # what a change can break, before every push
scripts/check.sh              # everything
scripts/server.py run         # a server with the example
scripts/server.py test        # the example on a real server
scripts/interface.py          # two plugins that use each other
scripts/bench.sh              # the hot paths
scripts/packed.sh             # the packages for crates.io, and a plugin built with them
scripts/releases.py due       # what is to be released, here and in all plugins (docs/releases.md)
```

The rules are in the [conventions](docs/CONVENTIONS.md).

## Licence

[Apache License 2.0](LICENSE). SoulKit is not affiliated with Mojang or Microsoft.
