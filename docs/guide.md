# Your first plugin with SoulKit

From an empty folder to a published plugin for [Soulshale](https://soulshale.org). You should know a little Rust. The plugin rolls a die: `/roll`.

| Step | |
|---|---|
| [1. Set up](#1-set-up) | Rust and the build tool |
| [2. Create and build it](#2-create-and-build-it) | a plugin that already works |
| [3. Try it on a server](#3-try-it-on-a-server) | |
| [4. What is where](#4-what-is-where) | command, setting, text, saving |
| [5. Add to it](#5-add-to-it) | an argument, a second command |
| [6. Messages](#6-messages) | one look for all plugins |
| [7. Tests](#7-tests) | without a server |
| [8. A page for SoulPanel](#8-a-page-for-soulpanel) | optional, recommended |
| [9. Publish it](#9-publish-it) | for all systems, and on soulshale.org |
| [Often needed](#often-needed) | a cooldown, and where to find more |
| [When something does not work](#when-something-does-not-work) | |

The plugin at the end of this page is [`examples/dice`](../examples/dice/src/lib.rs). A test makes sure that all code shown here is in it.

## 1. Set up

You need [Rust](https://rustup.rs) and [git](https://git-scm.com). Rust also needs a linker: its installer offers one on Windows and macOS, on Linux install `gcc`. Then install the build tool of Soulshale:

```sh
cargo install --locked --git https://github.com/hthoene/soulshale-wasm --tag v0.1.7 soulshale-wasm-pack
```

This version belongs to the SoulKit you fetch in the next step. With a newer SoulKit, install the one its guide names, also in `.github/workflows/build.yml`.

## 2. Create and build it

The starter project is a folder of SoulKit. Fetch SoulKit and make your plugin from it. The name of the new folder becomes the plugin's **id**: small letters, digits and `-`.

```sh
git clone --depth 1 https://github.com/hthoene/SoulKit
soulshale-wasm new dice --template SoulKit/examples/start
cd dice
soulshale-wasm build
```

The first build takes some minutes, because Cargo fetches and compiles everything the plugin needs. Afterwards there are two files. They are the same plugin; a server takes **one** of them:

| File | Copy it into | Runs on |
|---|---|---|
| `dist/dice.soul`, native | `plugins/` | the system you built it on; the fastest |
| `dist/dice.wasm`, WebAssembly | `plugins/wasm/` | every system |

While you try things out, `soulshale-wasm build --native` builds only the first one.

## 3. Try it on a server

1. Download the server from [soulshale.org/downloads](https://soulshale.org/downloads) and put it into a folder of its own.
2. Start it once. It writes the file `eula.txt` and ends. Read what is said there, and change `eula=false` to `eula=true` in it.
3. Make a folder `plugins` beside it and copy `dist/dice.soul` into it. Start the server again; `stop` ends it.
4. Join `localhost` with Minecraft and type `/roll`.

You read:

```text
Dice » You rolled 4. Your best is 4.
```

The settings are now in `plugins/dice/config.toml`, and your best roll is in a file in `plugins/dice/players/`. Those of a WebAssembly plugin are below `plugins/wasm/dice/`.

**After a change** build again, copy the file and restart the server.

**Quicker, for the native build on a test server:** open `soulshale.toml`, find the line `#development = false` below `[plugins]`, make it `development = true` and restart once. From then on copy the new file and type `soulshale plugin reload dice` into the console.

## 4. What is where

| File | |
|---|---|
| `src/lib.rs` | the code |
| `lang/en_us.json` | the texts |
| `plugin.toml` | id, name, version and authors, for the server |
| `Cargo.toml` | what the plugin is built with; SoulKit comes from [crates.io](https://crates.io/crates/soulkit) |

Now open `src/lib.rs`. **A command** is described once. Reading what was typed, suggestions, help, permission and mistakes follow from that:

```rust
.player()
.for_everybody()
.text("roll")
```

`.player()` says that only players can use it, `.for_everybody()` that not only operators may, and `.text("roll")` where its texts begin. The first lines name the command and its permission, `dice.roll`. The code between them is what it does. `call` says who has typed it, and `call.own()` is the plugin's own `State`.

**A setting** is a field with a comment, a default and a rule. SoulKit writes `config.toml` from it. A wrong value is reported with its line, and the default stays in force:

```rust
/// Sides of the die.
```

**A text** stands in the language file, never in the code. `%s` is where a value goes. The code names it without the id of the plugin, `Message::new("roll.done")`:

```json
"dice.roll.done": "You rolled %s. Your best is %s.",
```

**What is saved for each player** is a structure with `record!` behind it, here `Score`. `state.scores.change(…)` changes it, and SoulKit writes it to the disk soon after, beside the tick. It is read when the player comes. In the short moment before that `change` answers `None`.

**The end of the file** ties it all together: `load` runs when the plugin starts, `enable` when the server is ready for it, `disable` when it stops. There everything not yet saved is written.

## 5. Add to it

### An argument

`/roll 4` shall say that you guess a 4. Describe the argument above `ROLL`:

```rust
arguments! {
    struct Input for Dice {
        guess: Option<u32> = Optional(kind::Whole(1, 100)),
    }
}
```

`Optional` may be left out, `Required` may not, and `Or` has a default. `kind` has types for numbers, words, players, worlds and more. Its `kind::Whole` is for arguments, `config::Whole` for settings. Read it in the command, whose first line gets a name for what was typed, `given`:

```rust
const ROLL: Command = Command::new(&["roll"], "dice.roll", |given, call| {
    let guess = Input::read(given)?.guess;
```

The answer depends on it. Put this in place of the `Ok(…)` at the end, and tell the command about its arguments:

```rust
    let answer = if guess == Some(rolled) {
        Message::new("roll.guessed")
    } else {
        Message::new("roll.done")
    };
    Ok(answer.arg(rolled).arg(best).into())
})
.player()
.for_everybody()
.text("roll")
.takes(Input::PARAMS);
```

The new text goes into `lang/en_us.json`, and the help says what the number is for:

```json
"dice.roll.guessed": "You rolled %s, as you said. Your best is %s.",
"dice.roll.help": "Rolls a die. With a number you guess what it will show.",
```

At the top of `src/lib.rs` the new names are missing. With those of the next section:

```rust
use soulkit::arguments;
use soulkit::command::{self, App, Commands, Group, Optional, Outcome, kind};
```

`/roll six` now answers by itself, with the mistake marked:

```text
Dice » Not a whole number.
  /roll six ← here
  Usage: /roll [guess]
```

### A second command

`/dice reload` shall read the settings again. Commands that belong together share a first word, a `Group`:

```rust
/// The commands that begin with `/dice`.
const DICE: Group<Dice> = Group::new(&["dice"]);

const RELOAD: Command = Command::new(&["reload"], "dice.reload", |_, call| {
    let state = Arc::clone(call.own());
    // It reads files, so it runs beside the tick.
    Ok(Outcome::later(move |caller| {
        let settings = state.settings.reload();
        Ok(config::reloaded(&settings, &caller.reload_texts()).into())
    }))
})
.within(&DICE)
.text("reload");
```

```json
"dice.reload.help": "Reads settings and texts again.",
```

And name it in the list of all commands:

```rust
const COMMANDS: Commands<Dice> = &[&[&ROLL, &RELOAD]];
```

**Whatever takes long goes into `Outcome::later`:** files, large calculations. The server makes 20 ticks in a second, and a command that waits holds up everybody. To change something in the world or on a player, answer with `act(…)`, as [`/warp`](../examples/warps/src/commands/warp.rs) does.

## 6. Messages

All plugins with SoulKit look alike in the chat: your plugin's name in gold in front, text grey, values white, mistakes red. You get that without doing anything:

| You write | Players see |
|---|---|
| `Ok(Message::new("roll.done").arg(4).into())` | an answer; what you put in with `arg` is white |
| `Err(Message::new("roll.wait").arg(5).into())` | a refusal: the first sentence red, what comes after it grey |
| `` Type `/roll` to try again. `` in the language file | the command in gold; a click writes it into the chat field |
| `.arg(Message::count(3))`, with the texts `roll.left_one` and `roll.left_other` | `1 roll left`, `3 rolls left`; from 1,000 on with separators |
| `.arg(Message::span(time))`, `Message::ago(time)`, `Message::item("stone")` | `3 d 4 h`, `3 d 4 h ago`, the name of the item in the player's language |

Write short sentences, without colours, frames and capitals. Say why something does not work first, and then what helps. All rules: [chat design](chat-design.md).

An operator can change every text in `plugins/dice/lang/en_us.json`. Another language is a further file in your `lang` folder, such as `de.json`; each player sees their own, and the operator's `default-language` where a text is missing, which is English unless they change it. Players with any kind of English always read English. `testing::check_languages("lang")` in a test finds mistakes in it. A language can need more endings than `_one` and `_other`; the check names them. [What stands in such a file](translating.md), and how operators add a language themselves. Pages for a panel are translated [without keys](panel.md#in-rust).

## 7. Tests

`cargo test` runs commands without a server. `player` and `english` are small helpers at the end of `src/lib.rs`:

```rust
#[test]
fn a_guess_is_a_number() {
    let answer = type_line(COMMANDS, "/roll six", &player("guess"), &english()).lines;
    assert_eq!(answer[..2], ["Not a whole number.", "/roll six ← here"]);
}
```

Keep the test `descriptions_texts_and_settings_are_complete`. It finds missing and unused texts, double names and wrong defaults, also in what you add later.

## 8. A page for SoulPanel

> **Draft.** The agreement behind this can still change until its version 1.0. Then you may have to build your plugin with a newer SoulKit.

[SoulPanel](https://github.com/hthoene/SoulPanel) lets operators change plugins in the browser. We recommend a page for it. It is optional: without SoulPanel your plugin runs the same, and the page does nothing until somebody asks for it.

**1. The settings.** `api` is a section in which the operator can shut other plugins out. `mark(normal)` says that a setting is harmless; without a mark SoulPanel treats it as one that gives power.

```rust
    sides: u32 = 6 => config::Whole(2, 100); mark(normal),
```

```rust
    api: Api,
```

**2. The page.** It is made from the settings; there is nothing else to describe:

```rust
fn pages(state: &State) -> Pages {
    Panel::new(ID)
        .settings(SettingsPage::new("settings", "Settings", &state.settings))
        .pages()
}
```

**3. Offer it** in `load`, before `Ok(Self { state })`:

```rust
let settings = Arc::clone(&state.settings);
let gate = Gate::new(move || settings.get(), |settings| &settings.api);
pages(&state).offer(load, &gate)?;
```

**4. The new names** at the top. The first line takes the place of the one that is there:

```rust
use soulkit::config::{self, Api, Current};
```

```rust
use soulkit_server::api::Gate;
use soulkit_server::panel::{Pages, Panel, Settings as SettingsPage};
```

**5. A test** that plays the panel: it changes values, also wrong and old ones, and checks what comes back. It needs one more line below `[dev-dependencies]` in `Cargo.toml`:

```toml
soulkit-api = { version = "0.10", features = ["testing"] }
```

Both go into `mod tests` at the end of `src/lib.rs`:

```rust
use soulkit_api::panel::testing::Trial;
```

```rust
#[test]
fn a_panel_can_change_the_settings() {
    let tried = Trial::new(&pages(&player("panel").own)).run();
    assert_eq!(tried.pages, 1);
}
```

What your plugin manages, such as warps or shops, can be a page with a table: [`examples/warps`](../examples/warps/src/panel.rs) has one. Everything else is in [Pages for a panel](panel.md#in-rust).

## 9. Publish it

1. **Fill in** `authors` in `plugin.toml`, and the description in `plugin.toml` and `soulshale-plugin.toml`. Raise `version` in `plugin.toml` with each release.
2. **Choose a licence:** `license` in `Cargo.toml`, and its text in a file `LICENSE`.
3. **Push the project** to a **public** repository of its own on GitHub. Its workflow builds the plugin for Linux, Windows and macOS. Open the run under **Actions** and download **plugin**: this `dice.soul` runs on all of them, the one from your computer only on your system.
4. **Try that file** on a server.
5. **Make a release** on GitHub, and attach `dice.soul` and `dice.wasm`. The list on soulshale.org takes version and downloads from there.
6. **Add the topic `soulshale-plugin`** to the repository, with the gear next to **About**.

[soulshale.org/plugins](https://soulshale.org/plugins) finds the repository by its topic. A moderator looks at it, which takes up to 48 hours. `soulshale-plugin.toml` sets the name and text shown there, and an image if you add one: [all fields](https://soulshale.org/plugin-info). You can [check it](https://soulshale.org/plugins/check) before.

## Often needed

### A cooldown

A player shall wait before the next roll, also after a restart. SoulKit needs no function for this: it is a setting, a time that is saved, and a refusal.

```rust
/// The longest wait.
const DAY: Duration = Duration::from_hours(24);
```

```rust
/// How long a player has to wait before the next roll. "0s": not at all.
wait: Duration = Duration::from_secs(5) => config::Span(Duration::ZERO, DAY); mark(normal),
```

An operator writes `wait = "90s"` or `wait = "3d12h"`. A command takes the same with `Required(kind::Span(Duration::ZERO, DAY))`, and `soulkit::span::read` reads it inside another value.

`Score` gets the time of the last roll. Files of players who have none yet stay readable, because of `#[serde(default)]`:

```rust
    /// When they rolled last, in seconds since 1970.
    last: u64,
}
record!(Score);

impl Score {
    /// Begins a new wait if the last one is over. Answers how many seconds are left of it.
    fn wait(&mut self, seconds: u64) -> u64 {
        let now = UNIX_EPOCH.elapsed().map_or(0, |time| time.as_secs());
        match now.checked_sub(self.last) {
            Some(passed) if passed < seconds => seconds - passed,
            _ => {
                self.last = now;
                0
            }
        }
    }
}
```

It needs `use std::time::{Duration, UNIX_EPOCH};`. The command asks before it rolls, in place of the two lines with `let sides` and `let rolled`:

```rust
let settings = state.settings.get();
let wait = settings.wait.as_secs();
if let Some(left @ 1..) = state.scores.change(player, |score| score.wait(wait)) {
    let left = Message::span(Duration::from_secs(left));
    return Err(Message::new("roll.wait").arg(left).into());
}
let rolled = random_below(settings.sides) + 1;
```

```json
"dice.roll.wait": "Not yet. Roll again in %s."
```

- **Look and note the time in one `change`,** as here. Two steps would let a second command slip in between.
- **For something of value,** such as a daily reward, refuse on `None` too: then the player's file is not read yet, and nobody knows whether they have to wait.
- **If a restart may forget it,** keep an `Instant` for each player in memory instead.

### More

| You want to | Look at |
|---|---|
| teleport somebody | [`Travel`](../examples/warps/src/commands/warp.rs): it loads the chunks first and finds a safe place |
| save something that belongs to no player | `PluginData`, as [`examples/warps`](../examples/warps/src/state.rs) does |
| ask "Are you sure?" | [`/delwarp`](../examples/warps/src/commands/delwarp.rs) |
| take money or items | `soulkit_server::price` |
| react to events, blocks and entities | the guides of Soulshale: [events](https://github.com/hthoene/soulshale/blob/dev/docs/plugins-events.md), [worlds](https://github.com/hthoene/soulshale/blob/dev/docs/plugins-worlds.md) |
| let other plugins call yours | [`examples/warps-api`](../examples/warps-api) |
| offer functions to AI agents | [Functions for agents](tools.md) |

Each module of SoulKit begins with an example. [docs.rs](https://docs.rs/soulkit) shows them, `cargo doc --open` in your project also those of Soulshale's SDK.

## When something does not work

| You see | Do this |
|---|---|
| `/roll` is unknown | Type `/plugins`. Red: point at it for the reason. Not there: is the file in the right folder, and was the server restarted? |
| Only operators can use a command | Add `.for_everybody()` to it. |
| `missing generics for struct Command`, or `type annotations needed` at `call.own()` | Use the type `Command` of the starter project, not `soulkit::command::Command`. |
| `Dice: Plugin` is not satisfied at `export_plugin!` | The word `concurrent` is missing in it. It belongs to `ConcurrentPlugin` and to `threading = "concurrent"` in `plugin.toml`. |
| The console says `unknown capability` for your `.wasm` | The build tool is newer than the server. Take the newest server. |
| `build` makes no `.wasm` | It says why. A crate you have added may not work in WebAssembly. The `.soul` is there all the same. |
| A new version of SoulKit does not compile with your code | Read the [changelog](../CHANGELOG.md). `cargo update` only fetches what fits. To take a version with another middle number, change it in `Cargo.toml`, in every line with `soulkit`. |
| The server refuses the plugin after `cargo update` | It has fetched a newer SDK than the server knows. Update the server, or take the old `Cargo.lock` back; keep that file in git. |

Questions: [Discord](https://discord.soulshale.org). Mistakes in this page: [issues](https://github.com/hthoene/SoulKit/issues).
