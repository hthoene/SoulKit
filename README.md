# SoulKit

Shared building blocks for native [Soulshale](https://soulshale.org) plugins, written in Rust: commands, settings, messages, positions, safe files and data per player. A plugin describes each command and each setting once; reading, mistakes with their place, suggestions, help, the settings file and the registration at the server follow from that, for the native `.soul` package and for WASM from the same code.

| SoulKit | Oldest server | Rust |
|---|---|---|
| 0.5 | Soulshale 0.1.0-beta.39 for Minecraft 26.4.1 | 1.99 |
| 0.1 to 0.4 | Soulshale 0.1.0-beta.37 for Minecraft 26.4.1 | 1.99 |

## A plugin

`Cargo.toml`, with `crate-type = ["cdylib"]` below `[lib]`:

```toml
[dependencies]
soulkit = { git = "https://github.com/hthoene/SoulKit", tag = "v0.7.0" }
soulkit-server = { git = "https://github.com/hthoene/SoulKit", tag = "v0.7.0" }
```

`src/lib.rs`:

```rust,no_run
use soulkit::arguments;
use soulkit::command::kind::Whole;
use soulkit::command::{App, Command, Commands, Or};
use soulkit::message::Message;
use soulkit_server::sdk::{self, prelude::{Ctx, Load, Plugin, Result}};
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

And `lang/en_us.json`: `{ "dice.roll.help": "Rolls a die.", "dice.roll.done": "You rolled %s." }`.

A player reads `Dice » You rolled 4.` in the colours of [all plugins](docs/chat-design.md).

`/roll x` now answers with "Not a whole number.", the line with the mistake marked, and `Usage: /roll [sides=6]`.

## Where to go on

- [`examples/warps`](examples/warps) is a whole plugin with arguments of its own, settings, saving, data per player and tests. It also offers functions to other plugins, described in [`examples/warps-api`](examples/warps-api). Copy it to start one. `scripts/package.sh` builds its packages into `dist/`, `scripts/server.py run` starts a server with it.
- `cargo doc --open` is the reference; each module begins with an example.
- The [design](docs/architecture.md) says what belongs into the library, what will come, and what counts as a breaking change. [CHANGELOG.md](CHANGELOG.md) says what changed.

| Crate | Holds |
|---|---|
| `soulkit` | commands, settings, messages, positions, files, data per player; knows no server and is tested without one. Features: `commands` and `config` (on), `testing` for `dev-dependencies` |
| `soulkit-server` | the connection to Soulshale, and its SDK as `soulkit_server::sdk` |
| `soulkit-api` | for plugins that call others or are called: requests, answers, refusals, events and orders as types, the same on both sides |
| `soulkit-protect` | only for plugins that protect places: what is done there, by whom, and the question whether it may be; without a server |
| `soulkit-protect-server` | asks such a plugin before something happens on the server, and prevents what it refuses |

## Check

`scripts/quick-check.sh` checks what a change can break, `scripts/check.sh` everything, `scripts/server.py test` the example on a real server, `scripts/interface.py` two plugins that use each other; `scripts/bench.sh` measures the hot paths. You need [Rust](https://rustup.rs) (the toolchain of `rust-toolchain.toml` installs itself), `cargo-deny`, git, bash and Python 3.11 or newer. The rules are in the [conventions](docs/CONVENTIONS.md).

Licensed under the [Apache License 2.0](LICENSE).
