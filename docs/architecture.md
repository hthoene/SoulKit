# SoulKit: architecture

What the library offers, how a plugin uses it, and how it grows. Basis: the code of SoulEdit's `main` at `5801e70`, SoulGuard's architecture plan, and Soulshale's documentation and SDK at `a609e2e` (beta.37) and `628c2a696` (`dev`). State: 2026-12-23. The sketches show names and shapes; where they are shortened, `cargo doc` counts.

**Marks**

| Mark | Meaning |
|---|---|
| **[T]** | Tried: a throwaway crate with these signatures compiled and ran, or was built and packed for WASM. |
| **[A]** | Assumption. Section 11 says who confirms it. |

## Contents

0. The design in ten sentences
1. Crates, modules, features
2. How a plugin uses it: three examples
3. Commands
4. Settings
5. Messages and texts
6. The server side
7. Now, later, never
8. Versions and compatibility
9. Conventions, checks, tests, documentation
10. Order of the work: the library, then SoulEdit
11. Open assumptions and gaps in Soulshale
12. Protecting places
13. Interfaces for other plugins

---

## 0. The design in ten sentences

1. SoulKit does what every plugin with commands has to do and what Soulshale's SDK leaves to the plugin: reading typed lines, explaining mistakes, suggestions, help, checked settings, changeable texts, safe files, background work.
2. Two crates: `soulkit` knows no server and is tested without one; `soulkit-server` connects it to Soulshale.
3. A plugin describes each command, setting and message once, in one place; usage, help, suggestions, checks and the settings file come from that description.
4. A plugin's own argument types reach its own data through a type the compiler checks, not through `dyn Any`.
5. Each layer can be used without the ones above it, so a plugin with special needs, such as SoulEdit, replaces a layer instead of fighting it.
6. What a plugin does not use costs nothing at run time: no task, no thread, no table; the linker drops it.
7. Native and WASM come from the same code; the difference is one file in `soulkit-server`, decided at compile time, and a plugin never asks for the target.
8. The library brings the SDK with it, so a plugin names one version, that of SoulKit.
9. Nothing in it names a plugin, its permissions, its texts or its types; a check enforces that.
10. New parts arrive as new modules when a second plugin really needs them; section 7 says where they will fit.

---

## 1. Crates, modules, features

```mermaid
flowchart TD
    plugin["your plugin (cdylib)"]
    own["your plugin's crates without a server<br/>(optional)"]
    server["soulkit-server<br/>registration, texts, background, worlds"]
    api["soulkit-api<br/>calls, events and orders between plugins"]
    kit["soulkit<br/>commands, settings, messages, files, positions"]
    sdk["soulshale-plugin (SDK)"]
    guest["soulshale-wasm-guest<br/>(wasm32 only)"]
    plugin --> own --> kit
    plugin --> server --> kit
    server --> api --> kit
    server --> sdk
    api --> sdk
    server -.-> guest
```

| `soulkit` | Holds | Comes from | Feature |
|---|---|---|---|
| `pos` | `BlockPos`, `SectionPos`, `ChunkPos`, `BlockIndex`, `BlockBox` | SoulEdit `core::common::pos` | always |
| `polygon` | ground plan of a polygon: which blocks of a row lie inside | the edges and rows of SoulEdit's `shape::polygon`, without `BlockSet` | always |
| `place` | the nearest place somebody can arrive at, over a trait for the blocks | SoulPlots `travel`, now also to the sides and with places that are safe | always |
| `selection` | what a player has selected, as a text between plugins: read, written, and the request to set it | new, for SoulEdit and SoulGuard | always |
| `message` | `Message`, `Tone`, `Click`; `Text` for crates that only name a key | SoulEdit `message`, `shared::Text` | always |
| `palette` | `Color`, `Style`, `Palette`: how each `Tone` looks | the one look of all plugins | always |
| `marks` | what a pattern of a language file says about its look | new | always |
| `language` | how languages count and write numbers | new | always |
| `texts` | the library's own texts; what an admin has changed | SoulEdit `overrides`, `lang/common` | always |
| `files` | write a file, at once or piece by piece, so that a crash leaves the old or the new one; put a damaged one aside; `Kept` for one that may be edited by hand, which it never writes over; `Problem`, a mistake in a file with its line | SoulEdit `session::store`, 15 lines, plus flushing; `config::Problem` | always |
| `folders` | copy, measure and delete whole folders piece by piece, rename them, write a small file, all so that a crash at any moment leaves something that can be told apart; `Disk`, the calls it is made of, for the machine or for tests | new, for plugins that manage worlds | `folders` |
| `price` | `Price`, items or money; `Ledger`, which writes payments down so that a crash at any moment costs nobody anything (6.1) | SoulPlots `payment`, written anew for any plugin with money | always |
| `records` | a file with data of the plugin for each player, and `OneRecord`, one of the whole plugin: their states in memory and on disk, unknown fields | SoulEdit `session::store` without history and clipboard, written anew | always |
| `report` | a file for whoever helps: versions, settings that differ, the last errors; no names, addresses and paths | SoulGuard `admin::report`; the errors are new, for SoulEdit and SoulGuard | `commands` and `config` |
| `uuid` | UUIDs as texts, with and without hyphens | from `records` and the players of commands | always |
| `command` | description, arguments, argument types, reading, suggestions, running, help, pages, directions, sender | SoulEdit `spec`, `args`, `kind`, `line`, `suggest`, `fault`, `page`, `direction`, `caller`, and the parts of `run` and `general::help` that know nothing of editing | `commands` |
| `config` | settings from TOML with key and line of each mistake; `settings!`; the settings in force | SoulEdit `config`, the general half of `settings` and `state` | `config` |
| `state` | `State`: what counts right now, read without a lock and replaced as a whole; `Follow`: what has to happen around a change | `soulkit-protect`, which names it still | `state` |
| `foreign` | YAML of other plugins, read as a stream; their settings laid over ours | SoulGuard `store::yaml`, `import::options` | `foreign` |
| `testing` | a sender, a folder, folders in memory that can be cut off, random numbers, checks over all commands, settings and texts, the reference of a plugin as Markdown | SoulEdit `common::testing`, the general half of `testing` | `testing` |

| `soulkit-server` | Holds | Comes from |
|---|---|---|
| `sdk` | the SDK, handed on | new |
| `kit` | `Kit`: a plugin's commands, texts and data tied together | SoulEdit `input`, half of `server` |
| `register` | names, permissions and suggestions at the server; usable without `Kit` | SoulEdit `input` |
| `texts` | a `Message` as the server takes it, for players and for the console | SoulEdit `common::texts` |
| `background` | workers with urgent work first; `Soon` for saving | SoulEdit `common::exec::background`; `Soon` is new |
| `panel` | settings and objects of a plugin as pages for a panel (13.18) | new |
| `data` | `PluginData`: one small file of the whole plugin, saved by itself | new; `examples/warps` and SoulEdit's brushes for everybody had each written it themselves |
| `players` | `PlayerData`: the records of players who come, leave or are not in the game | SoulEdit `players`, without what is about editing |
| `price` | `Till`: players pay with items or money and get back what comes to nothing (6.1) | new, for SoulWorlds and later SoulPlots |
| `who` | what the server knows about whoever typed a command | SoulEdit `server` |
| `travel` | `Travel`: a player goes somewhere, and no tick waits for a chunk | SoulPlots `travel` |
| `trouble` | the last kinds of errors, for `report` | new |
| `wake` | `Wake`: handlers that rest while nobody needs them, so that the server does not even build their events | `soulkit-protect-server`, which names it still |
| `target` | the only file that knows native from WASM; `by_target` | SoulEdit `common::exec::{native,wasm}` |
| `grants` | what the WASM build may only with a grant, and the line that names what is missing | SoulGuard `grants`, for all plugins |
| `permission_sets` | `PermissionSets`: one permission that brings a player many others | SoulEdit `builders`, for SoulPlots too |
| `clock` | date and time of day where the server is, the same in both builds | new, for daily files |
| `worlds` | loaded worlds by id or usual name; positions between SDK and library | SoulEdit `server` |
| `api` | functions for other plugins with the settings `[api]`, their orders, what they add (section 13) | new |

`soulkit-api` holds what both sides of a call between plugins share: section 13. A plugin that calls others can use it alone.

`soulkit-web` fetches files from the web and sends them there, for SoulEdit (schematics) and SoulMCP (plugins). It depends on no other crate, and only the native build of a plugin can have it, since the sandbox has no network. A name that leads to any address that is not public is refused, and the connection goes to an address that was looked at, so nobody who types an address reaches what only the server can reach. Size and time have bounds, and a transfer can be stopped at any moment. Which servers may be asked, and by whom, is a matter of the plugin.

`soulkit-protect` and `soulkit-protect-server` stand on top of these two and are only for plugins that protect places: section 12.

`alloc-counter` stands apart: an allocator that counts, which only tests and benchmarks use. It needs `unsafe`, so it is no part of `soulkit::testing`.

**Features.** `commands` and `config` are on by default. `foreign` (settings of other plugins, brings the YAML parser along), `folders` (brings `rustix` along) and `state` (brings `arc-swap` along) are off, and so is `testing`, which belongs into `dev-dependencies`. They exist to spare a small crate the TOML parser and compile time. At run time they make no difference: whatever a plugin does not call is not in its library. More features only for parts that bring an outside crate along.

**Outside crates:** `toml` (parser only) and `serde_json`, both already in SoulEdit; `saphyr-parser` with the feature `foreign`; `rustix` with the feature `folders`, on Linux and macOS alone, for files that share their content on the disk, which the standard library does not offer and which would take unsafe code of our own; `arc-swap` with the feature `state`; `sha2` in `soulkit-server`, for versions of values (13.17), the same as in SoulMCP: a checksum written by us would be slower, because it cannot use the processor's instructions without unsafe code. Their types never appear in a public signature, so that a new version of them is not a change for plugins. The SDK is the exception, on purpose (8.2).

**Decision: two crates for a plugin's own work.** One crate would tie every test to the SDK and let logic slip into places only a running server can test. One crate per topic (commands, settings, messages …) would mean more manifests and versions, and nothing gained: features and the linker already leave out what is unused, and the topics share `Message`.

---

## 2. How a plugin uses it: three examples

### 2.1 A small plugin: warps

Unrelated to SoulEdit and SoulGuard, one crate, the SDK's simple threading. This is the example that ships with the library (9.4). First what the plugin is to the library:

```rust
/// What the library has to know about the plugin.
pub struct Warps;

impl App for Warps {
    type Own = Arc<State>;   // what its commands and argument types may use
    type Effect = Act;       // what a command can want besides an answer: here, any call into the server
}

pub type Command = soulkit::command::Command<Warps>;
```

**One command** (`warp.rs`):

```rust
arguments! {
    struct Input for Warps {
        warp: String = Required(WarpName),
    }
}

pub const COMMAND: Command = Command::new(&["warp"], "warps.use", |given, call| {
    let name = Input::read(given)?.warp;
    let (player, goal) = (call.player()?, call.own().goal(&name)?);
    let wait = Duration::from_secs(call.own().settings.get().delay_seconds.into());
    let (travel, journey) = (call.own().travel.clone(), Journey::new(player, goal).stand_still(wait));
    Ok(act(move |_| {
        travel.go(journey); // loads the chunks first and finds a safe place
        Ok(vec![Message::new("warp.going").arg(name)])
    }))
})
.text("warp")
.takes(Input::PARAMS);
```

An argument type of its own, needed once for all commands that take a warp:

```rust
#[derive(Clone, Copy, Debug)]
struct WarpName;

impl Kind<Warps> for WarpName {
    type Value = String;
    fn parse(&self, text: &str, caller: &dyn Caller<Warps>) -> Result<String, Fault> {
        if caller.own().has(text) { return Ok(text.to_owned()); }
        Err(Fault::all(text, Message::new("no-warp")))
    }
    fn suggest(&self, caller: &dyn Caller<Warps>, offers: &mut Offers<'_>) {
        caller.own().names().for_each(|name| offers.add(&name));
    }
    fn explain(&self) -> Message { Message::new("kind.warp") }
}
```

**One setting:**

```rust
settings! {
    /// Settings of Warps. `/warps reload` reads them again.
    pub struct Settings {
        /// Seconds players have to stand still before they travel.
        delay_seconds: u32 = 3 => Whole(0, 60),
    }
}
```

**One message:** a line in `lang/en_us.json`, `"warps.warp.going": "You are on your way to %s."`, and `Message::new("warp.going").arg(name)` where it is needed.

**Once per plugin:**

```rust
struct WarpsPlugin;

impl Plugin for WarpsPlugin {
    fn load(load: &mut Load<Self>) -> Result<Self> {
        let (state, problems) = State::open(&data_dir()?);
        let state = Arc::new(state);
        let kit = Kit::new("warps", COMMANDS, move |_| Arc::clone(&state));
        kit.log(&problems);
        kit.load(load)?;
        Ok(Self)
    }
}

soulkit_server::sdk::export_plugin!(WarpsPlugin);
```

For this the plugin has, without another line: suggestions for warps and flags, `Usage: /warp <warp>`, a mark under the faulty word, "Only players in the game can use this command", the permission registered for operators, a commented `config.toml` written at the first start, wrong values reported with file, line and key, texts an admin can change per language, and the same as a WASM build.

### 2.2 SoulGuard: three crates, own rules

Its commands live in a crate without a server, so its effects are data, carried out by the plugin crate. `Own` is made once per command: the state of all regions at that moment, so one command sees one consistent state.

```rust
impl App for Guard {
    type Own = Seen;         // the present `View` and what commands change it with
    type Effect = Effect;    // enum: teleport, set a selection, …
}

arguments! {
    struct Input for Guard {
        region: String = Required(RegionName),
        priority: i32 = Required(Whole(i32::MIN, i32::MAX)),
        world: Option<String> = Setting('w', OneWorld),
    }
}

pub const COMMAND: Command = Command::new(
    &["setpriority", "priority", "pri"],
    "soulguard.region.setpriority",
    |given, call| {
        let input = Input::read(given)?;
        let region = access::region(call, call.world(input.world)?, &input.region)?;
        region.set_priority(input.priority)?;
        Ok(Message::new("region.setpriority.done").arg(input.region).arg(input.priority).into())
    },
)
.within(&REGION)
.asks_itself()               // the permission depends on the region
.text("region.setpriority")
.takes(Input::PARAMS);
```

A setting is one entry in `settings!`; the file of a world is read over the one of the server (4.2). What only SoulGuard knows, such as the setting's name in the original or which handlers it wakes, stays in SoulGuard's own list, and a test there compares both lists.

### 2.3 SoulPlots: many players, own storage

SoulPlots has no specification yet; this only checks that the shapes fit. Its commands change plots in memory, ask other players, and often need a player by name.

```rust
arguments! {
    struct Input for Plots {
        player: OnlinePlayer = Required(OnePlayer),
    }
}

pub const COMMAND: Command = Command::new(&["trust"], "soulplots.trust", |given, call| {
    let plot = call.own().plot_at(call.position()?)?;
    let player = Input::read(given)?.player;
    plot.trust(call.player()?, player.id)?;
    call.own().saving.ask();
    Ok(Message::new("trust.done").arg(player.name).into())
})
.within(&PLOT)
.text("trust")
.takes(Input::PARAMS);
```

### 2.4 What each has to write

| | Warps | SoulGuard | SoulPlots | With the SDK alone |
|---|---|---|---|---|
| Once per plugin | 25 lines: `App`, `load` | the same, plus one function that carries out its effects | the same | registration, reading of flags and quotes, suggestions, texts for the console, settings: SoulEdit has about 4,000 lines for this, tests included |
| **One command** | description and body: 15 lines | 20 lines | 15 lines | tree, reading, usage, suggestions, messages by hand |
| Its texts | 1 line of help, 1 per answer | the same | the same | the same |
| **One setting** | 2 lines | 2 lines, plus its own list | 2 lines | field, default, range check, comment in the file, message with line |
| **One message** | 1 line, 1 call | the same | the same | the same, without colours, clicks, and the console |
| An argument type of its own | 15 lines | 15 lines | 15 lines | per command |

**Findings from the comparison,** already part of the design: a plugin with one crate must not be forced into three (`Act`); a command must be able to ask for its permission itself; brackets in arguments and names with two slashes are habits of editors and must be off by default (3.2); a player by name is needed by everybody.

---

## 3. Commands

### 3.1 Four layers

| Layer | Part | A plugin replaces it when |
|---|---|---|
| Describing | `Command`, `Group`, `arguments!`, `Kind` | never |
| Reading | `Reader`, `suggest`, `Fault` | never |
| Running | `run`, `Call`, `Outcome`, `Failure`, `help` | its commands need more than `Call` offers |
| Registering | `register` in `soulkit-server`, through the trait `Runs` | never |

SoulEdit replaces the third: its commands wait for `//confirm`, need a loaded session and order edits. It describes commands as `Command<SoulEdit, Handler>` with a handler type of its own and implements `Runs`. The other plugins use `Kit`, which is `Runs` for the standard handler.

```rust
pub trait App: Sized + 'static {
    /// What the plugin's commands and argument types may use, made once per typed line, when it is first asked for.
    type Own: 'static;
    /// What a command can want besides an answer.
    type Effect: Send + 'static;

    /// Which brackets keep spaces together; by default only quotes do.
    const BRACKETS: Brackets = Brackets::Plain;
    /// Whether a sender other than players and the console is served.
    fn serves(_sender: Sender, _own: &Self::Own) -> bool { false }
}

pub struct Command<A: App, R: 'static = Run<A>> { … }
pub type Run<A> = fn(&mut Reader<'_, A>, &Call<'_, A>) -> Answer<A>;
pub type Answer<A> = Result<Outcome<A>, Failure>;

#[non_exhaustive]
pub enum Outcome<A: App> {
    Reply(Vec<Message>),
    Later(Job<A>),       // off the tick: files, long computing; answers then with an `Answer<A>` of its own
    Own(A::Effect),
}

#[non_exhaustive]
pub enum Failure { Typed(Fault), Refused(Message), Confirm(Box<Question>) }
```

- **`Caller<A>`** is the sender as commands see it: `sender`, `may`, `position`, `view`, `world`, `worlds`, `players`, `select` (whom a selector stands for), `own`, `about` (version, build, server), `reload_texts`, `is_refused` (whether another plugin stops what is about to happen). It is one trait because tests need a second implementation.
- **`Call<A>`** adds what has an error message of its own: `player()?`, `position()?`, `world(named)?` (the world named by a flag, else the sender's, else "name a world"), and hands on `own()`.
- **Permissions** are asked before a line is read. With `asks_itself()` the command does so later, and its node only stands in help and reference. Operators have them by default, everybody those of a command with `for_everybody()`.
- **Mistakes** carry the place in the line and a key, never a finished sentence.
- **An argument type sees the sender, not the other arguments** when it reads. The name of something in the world of `-w` is therefore looked up in the body, as in 2.2. For suggestions it can ask for an argument typed before, with `Offers::earlier(name)`: the values of a flag depend on the flag.
- **A job answers like a body:** `Job<A>` gives an `Answer<A>`, not only lines. So a name looked up off the tick can still turn out wrong and be marked in the line, or lead to an effect.
- **`Command`, `Group`, `Failure` and `Outcome` are `#[non_exhaustive]`,** and `Call` has no public fields, so that the parts named in 7.2 fit in later.

**Decision: a builder for descriptions.** `Command::new` takes the three things that must not be forgotten: names, permission, body. Everything else has a default and can grow without breaking a plugin. As a plain structure, each new field would have to be added to every command of every plugin. The body's type must stand fixed in `new`, otherwise the compiler cannot tell the types of `given` and `call` **[T]**; a plugin with a handler type of its own starts with `Command::with`. `Group::new` follows the same form. Since `Command` cannot be written as a plain structure outside the library, SoulEdit's old descriptions change in the same step in which it takes over the library (10.2).

### 3.2 Own argument types: typed

Commands need argument types that ask the plugin: a region, a warp, a pattern. Section 2.2 of SoulGuard's plan proposed `Caller::own() -> &dyn Any`. **Decision: a type parameter instead, `Caller<A>::own() -> &A::Own`.**

| | `&dyn Any` | `App::Own` |
|---|---|---|
| A wrong or forgotten type | shows when a player types the command | does not compile |
| What an author writes | a cast and an answer for the case that it fails, in each type | nothing |
| Works for an author who knows neither SoulEdit nor SoulGuard | only with a rule in the documentation | the compiler explains it |
| Data that borrows from a callback | impossible | impossible in `Own`, but possible in a wider trait of the plugin, as SoulEdit's `Host` **[T]** |
| Speed | one more check per use | none; the same indirect calls as SoulEdit has today |
| Price | none | `for Warps` in `arguments!`, `<Warps>` at own types |

The argument against it was that the parameter would run through every command of SoulEdit. Counted today: 8 argument types of its own change one line each; 27 lists of arguments stay as they are behind a macro of five lines that adds `for SoulEdit`.

The library's own types work for every plugin: `impl<A: App> Kind<A> for Whole<T>`. One plugin has one `A`, so nothing is compiled twice.

**Rules that belong to one plugin stay switchable.** SoulEdit reads `stone[a=b, c=d]` as one piece and answers to `/schem` and `//schem` alike. For a warp called `home(1` that would be wrong. So brackets are `App::BRACKETS`, and doubled slashes are an option of `register`; both are off by default.

### 3.3 Argument types in the first version

`Whole`, `Decimal`, `Choice`, `SWITCH`, `Word`, `Words`, `CommandLine`, `Radii`, `Coordinates`, `Offset`, `OneDirection`, `Directions`, `OneWorld`, `PAGE` as in SoulEdit; new: `OnePlayer`, an online player by name, with suggestions. SoulEdit looks it up by hand in `Call::whose`. `Span`, a length of time such as `90s` or `3d12h`, with limits.

Positions of an argument stay: `Required`, `Optional`, `Or`, `Preset`, `Many`, `Switch`, `Setting`, `Ignored`. Flags with a word are `LongSwitch`, `LongSetting` and `LongEither`, `--seed [seed]`, whose value may be left out; each can have a letter as well. Only in a command that has one does `--` in front of a word begin a flag.

Since 0.1.11 also: `SomePlayers`, players by name or UUID who need not be in the game, several with commas, `*` for everybody if the command allows it. It gives names only. `PlayerNames::look_up` goes on at once if all of them are in the game, else in a job, where `Caller::find_player` asks the server and Mojang's service. One unknown name stops the whole command.

**An argument in front of the command,** `/plot 3;-2 clear`, is the form `Before`, declared like all others by each command that takes one, so its value is typed and the usage, the help and the suggestions know it. The server's tree cannot describe it. A group with such a command therefore gets one more node, which takes every line that begins with no command, and `run::run_in` reads it. Groups without one are registered as before.

**Names of several words** (`set home`) exist in groups only. The tree gets a node for each word; if `set` is a command as well, the longest name that fits counts.

### 3.4 Ready-made commands

Every plugin has the same three. The library offers their content, not the commands, because names, groups and permissions are the plugin's:

| Function | Answer |
|---|---|
| `help::list`, `help::explain`, `help::Topic` | the commands somebody may use, in pages; one command with arguments, flags, aliases, permission |
| `config::reloaded` | what changed or what was wrong after reading settings and texts again |
| `Call::about` | version, build, server |

A group typed without a command shows its list by itself, or runs the command that `Group::alone` names.

### 3.5 Asking before a command goes on

- A body calls `call.confirm(Question::new(text, stamp))?`. The stamp is whatever the answer depends on: for a plot its id, version and price. It is kept byte for byte, not as a sum, so two of them are never the same by chance.
- `Question::by(player)` asks another player instead of the sender.
- `Question::numbered(true)` wants a number of three digits that the question shows, for what cannot be undone. The plugin takes `Command::confirm_number` for it; a click on the question fills the number in. With another number the question stays open.
- `Question::only(Whom)` says who is asked at all: everybody, players, all but command blocks, all but the console, nobody. For the others the command goes on at once. Another player is always asked.
- The plugin's `Command::confirm(names, permission)` agrees. Then the body **runs again from its beginning, as the one who typed it**: permission, money and limits are checked once more. If it arrives with another stamp, the answer does not count. A body may ask several questions in a row, also in a job (`Call::agreement`).
- `Kit` keeps at most one open question for each who is asked, for the seconds the question names. An own question replaces the open one. A question from somebody else never does: whoever is about to agree would otherwise agree to something they have not read. If the one who asked has left, nothing happens.
- Without a question nothing is stored and no task runs.

### 3.6 Defaults from the settings

`Or(SIZE, "10")` is a default the plugin fixes. `Preset(SIZE, "10", "green-radius", "The radius of /green.")` is one an admin can change: type, shipped default, name and comment of the setting stand at the argument and nowhere else.

- **The section** `Presets<A>` is a field of the plugin's `settings!`. It finds the presets in the descriptions of the commands, in their order, so a new one needs no second entry.
- **The type checks the file:** a type of arguments that can be a preset is also a `Rule` whose value is the typed text. Range and wording of a mistake come from there, with file and line as for every setting.
- **Compile time:** a command with a `Preset` compiles only if the plugin implements `HasPresets`, which says where its commands and its settings are. `check_commands` finds names used for two different settings.
- **In force:** the value is looked up when an argument is missing, when usage or help is shown and when a player asks for suggestions. The server knows nothing of it, so a reload is enough.
- **Limits of a sender:** `Kind::left_out` may cut a default, which nobody has typed, where `parse` would refuse it.
- **Cost:** `Presets` holds only what differs from the shipped defaults. A plugin without presets has no more code or memory for them.

---

## 4. Settings

### 4.1 One entry per setting

```rust
settings! {
    /// How players travel.
    pub struct Travel {
        /// Seconds between typing the command and the teleport.
        /// 0 means at once.
        delay_seconds: u32 = 3 => Whole(0, 60),
        /// Who may travel between worlds.
        between_worlds: Who = Who::Everybody => Choice(&[("everybody", Who::Everybody), ("nobody", Who::Nobody)]),
    }
}

settings! {
    /// Settings of the plugin.
    pub struct Settings {
        travel: Travel,          // a section: [travel]
        /// Warps a player may have.
        most_warps: u32 = 10 => Whole(1, 1000),
    }
}
```

This gives the structure with typed fields, its defaults, the reading with key and line of each mistake, and the text of the shipped file with the comments. Keys are the field names with hyphens, or with `#[underscores]` exactly the field names. **[T]** for structure, defaults, reading, nesting and text.

- **`Rule`** says what a value may be: `Switch`, `Whole`, `Decimal`, `Choice`, `Text`, `Id`, `Span` for lengths of time, `List(rule, most)`, `Table(rule, most)` for entries with free names such as limit groups. A plugin adds its own by implementing `Rule` with `read` and `write`.
- **`Rule::shape`** says what the rule allows, as a `Shape`: `Switch`, `Whole` and `Decimal` with their ends, `Text` with its length, `Word`, `Id`, `Color`, `Style`, `List` and `Table` with what is in them. An own rule that does not say it is `Checked`: programs treat its value as the text in the file and let `read` decide. `check_settings` compares shape and `read` at the edges of each range.
- **Marks** say more about one setting, behind its rule and a semicolon, in any order: `=> Whole(-1, 9); restart unit "MB" none(-1)`.

  | Mark | Says |
  |---|---|
  | `title "…"`, `unit "…"` | a name for people; what a number counts |
  | `none(-1)` | the value that means "none", which the rule has to allow |
  | `reload`, `restart` | when a new value counts, if not at once (4.2); the file says so above the setting |
  | `secret` | a password or the like; nobody is shown it |
  | `mark(normal)`, `careful`, `power`, `private`, `locked` | how much it gives power over; programs that let somebody change settings take a setting without it for `power` |

  `Entry` has shape and marks for a page, SoulMCP and the reference. A section written by hand gives them with `Entry::with_shape` and `with_marks`.
- **A secret** is in the file and in the settings themselves, nowhere else. `Entry::shown` says only whether there is one, and comparison, report, reference and `{:?}` go through it. A mistake in it has a text of its own, since the words of the rule could repeat the value. `Entry::value` is the text for the file and has it.
- `config-version` is added by the library. With tables behind `renewed` a file without one gets it at the start; it counts as older if it names a setting that is gone. A version newer than the plugin knows is a mistake like any other.
- `Section::parts()` lists the tables with key, comment and present value of each setting, for a reference in the documentation and for tests.
- **Sections with free names:** `worlds: Named<World> => world_defaults` reads `[worlds.<name>]` for any name. What a section does not say is as in `world_defaults`, wherever that stands in the file; `Named::over(base)` takes the base from elsewhere, such as another file. `Named` remembers which settings a section says itself: only those are written, so a changed default still reaches all others. `pin` writes down what must not follow the defaults, `unset` and `remove` take a setting or a whole section out of the file again, `says` answers which ones a section has itself. `config::mistake` names the line of a key for mistakes that show only when several settings are asked.
- If a file has a `Table`, its entries replace the default ones, also when it is empty.

**Decision: a macro.** By hand, a setting stands in four places: field, default, reading, shipped file; SoulEdit has a test only to keep them together. SoulGuard has about 100 settings and had planned such a macro for itself. `Reader`, on which the macro rests, stays public: SoulEdit's limits need it, and a plugin with unusual settings can use it directly.

### 4.2 Reading and changing

- `Current<S>` holds the settings in force: `open` reads the file and writes it first if there is none; `get` hands out the present ones; `reload` replaces them as a whole, or keeps the old ones if anything is wrong.
- **New settings reach existing files:** `open` and `load` add the settings a file does not name, with comment and default, where the shipped file has them, and log which. Every line that was there stays byte for byte, in its order. What an admin has commented out does not come back. A table with free names, `Part::only_together`, is added only if the file does not have it at all. `reload` adds nothing, since somebody may be editing the file; nor is anything added to a file that is no TOML or of a newer version. Before the new file takes the place of the old one it is read again: every old value has to be there unchanged.
- **Settings that are gone:** `gone { "region-events" => "Why." }` behind the structure in `settings!` names a setting or a whole section earlier versions had, by its key in this section. A file that still has it is right: one notice names line and reason, in the main file, in those read over it and at a reload, and nothing is changed in the file. Its value is not looked at, so a setting that got another name keeps its old value nowhere.
- A file can be read **over** existing values: `Settings::read_over(&base, …)`. SoulGuard's files per world hold only what differs. `load` and `load_part` read the files of a plugin that keeps its settings itself, and `read_part` refuses settings that exist only in the main file.
- **A command changes a setting** with `Current::change(|settings| …)`: checked by the rules, written into the file, then in force. Only what differs is written, everything else in the file stays byte for byte. `config::change` does the writing alone, for a plugin that keeps its settings itself.
- **What counts only after a restart** is marked `restart`. `Current::get` then goes on giving the value from the start, also after `reload` and `change`; `stored` has the settings as the file has them, `waiting` names what differs, and `reload` tells it in a notice. A change starts from the stored settings, so it never writes back what is merely still in force. Reading costs the same: `get` hands out one shared state, which is made when the file is read.
- **A program changes settings by their keys** with `Current::apply`: TOML values, all of them or none. A check that is handed in sees each of them as it is in force and in the file, while nobody can change them, so whoever has read a value before can compare. `try_apply` changes nothing, `Current::settings` lists all.
- **`Current::compare`** reads the file without taking anything over and names what it has otherwise than what is in force, each with the time it counts. A value that is wrong in the file is a problem, no difference.
- A wrong value never stops the server: at the start its default holds, at a reload the old settings stay.
- Whoever reads settings on a hot path keeps what it needs in its own state; `Current::get` is meant for once per command.

The SDK has a configuration of its own (`Load::config`). It does not name the line of a mistake, does not notice unknown keys and has no defaults with checks, so it is not used here.

---

## 5. Messages and texts

- **Keys in code have no plugin name:** `Message::new("warp.going")` is `warps.warp.going` in the language files. The name comes in at one place, in `soulkit-server`.
- **Arguments are never interpreted,** neither as markup nor as a placeholder, so a player's name or input cannot colour or fill in anything.
- **`Message::markup(text)`** is new: a text an admin or somebody with the permission has written, such as a greeting. The server side reads its colours (MiniMessage or the old codes, as the plugin says) and then fills in placeholders of other plugins through Soulshale's service: in this order, so that a value, such as a nickname, cannot add markup of its own. A placeholder inside a colour gradient is therefore not filled in, because the gradient takes the text apart. SoulGuard needs it for greetings and refusals.
- **The library's own texts** live under `common.` and come with the library, in English and whatever else is in `crates/soulkit/lang`. At the start `soulkit-server` registers those the plugin's language files do not have, as `<plugin>.common.…`. So they appear under the plugin's name, admins can change them in the same place as all others, and a plugin that wants another wording puts the key into its own file. Texts of SoulEdit that name its own commands stay there; the library's wording is neutral.
- **Changed texts** in `plugins/<plugin>/lang/<locale>.json` work as in SoulEdit: read at the start and at a reload, unknown keys are reported.
- **Placeholders in changed texts** stand in braces, `{luckperms_prefix}`, since `%` marks the arguments. They are found once, when a text is first sent, and become arguments behind those of the message (`fillers`); sending asks Soulshale's placeholder service for their values, for the player who gets the message. So the server goes on choosing the language, neither a value nor an argument is searched for placeholders, and a text without any costs one look into a table that is mostly empty. One that nobody knows stays as it is written, and so does one with an argument in it, `{player_%s}`. The texts of a package are not searched.
- **One look for all plugins:** [chat-design.md](chat-design.md) has the rules, and SoulKit does what follows from them: the name in front, indented lines, pages, the usage behind a mistake. A plugin gives its name and nothing else.
- **Colours by the kind of message:** a message names a `Tone` (a mistake, a value, a heading, a command …), never a colour. `Palette::STANDARD` has the colours; what an admin has set in `[colors]` goes through `Texts::use_palette`, at any time and so again after a reload. A whole message without a tone is a text. An argument without one is a value, unless it is a text with arguments of its own; every other part without one looks like the message around it. An admin's markup is left as it is. The rule `config::ChatStyle` reads a colour from the settings, with ` bold` behind it for bold text; `config::ChatColor` reads a colour alone. A part with a colour of its own in a bold message is bold only if its own look says so.
- **What a language file says about the look** is only what depends on the sentence (`marks`): backticks around what can be typed, and that the first sentence of a refusal is its reason. The first time a text is sent, `fillers` takes it apart: what is between backticks and the dots between parts become arguments behind those of the message, and a text with several sentences gets a key for the first one and a key for the others. The server gets these patterns once, by `translations::register`, and goes on choosing the language. Texts in other languages are taken apart as well, see 5.1.
- **`Texts::use_name`** sets the name in front of the first line of each answer to a player; without it the plugin's id stands there. `Texts::text` is a message without it.
- **What can be clicked explains itself** when somebody points at it: that a click runs, writes, copies or opens something, and what. These texts come with the library; `Message::hover` gives a message another one, such as "Click to travel to home". They are keys like all others, so an admin can change them, and nothing is built for a message that has no click.
- The console and remote consoles get the text without colours. **RCON:** whoever typed a command there reads its answers in their client, also those that come after the handler has returned. The client waits until the last `Reply` of the command is dropped, at most 5 seconds; what comes later goes to the log. A plugin does nothing for it as long as it answers with `Outcome`, `Ask::later` or `Here::later`; one that hands on who has typed a command, such as to a queue of its own, gets the `Source` with `Kit::by_source` and keeps it with the work; one that runs its commands itself takes `Source::reply`. `Kit::send` to `Sender::Console` is for what nobody has asked for, and goes to the log. In a WASM plugin all of it goes to the log.

### 5.1 Languages

Each player reads the language their game is set to; there is no command to choose another one. **The server picks the text:** the player's `de_at`, else `de`, else the default, else `en_us`, for each text alone. Players with any kind of English get `en_us` before the default. So a translation may be incomplete, and a language belongs into `de.json`. SoulKit adds what the server cannot do.

- **Who reads what:** `Kit::load` listens to the options a client sends (`PlayerClientOptions`, which comes before `PlayerJoin`), and forgets a player who leaves. A plugin without `Kit` calls `Texts::load`. English players take no place in that list. **After a reload with players in the game** nobody says their language again until their options change: until then their numbers and forms are those of English, while the words are in their language as always. `Player::locale()` is asked for at Soulshale.
- **Counts:** `Message::new("list.names").arg(Message::count(n))` stands for `zoo.list.names_one`, `_other` and whatever forms the language has, spelled as in i18next. The first count of a text decides; a second one goes into a text of its own. The rules are a table in `soulkit::language`, written from the charts of the Unicode CLDR.
- **The form is that of the language the text is in,** not that of the player: Russian counts 21 as one, an English text shown to a Russian does not. SoulKit finds out by comparing what the server has for that language with the English text. Two texts that are the same in both are therefore taken for English; that shows only where the languages count differently.
- **Numbers:** `count` and `decimal` get the separators of the text they stand in, in the way of the player's country: `1.204` in Germany, `1'204` in Switzerland. The separator is a wide space where a language prefers a narrow one, which Minecraft's font shows as a box. `.arg(1204)` stays as it is, for ids, coordinates and what can be typed again. Within backticks a count has no separators either.
- **Times:** `Message::span` gives the two largest units, `3 d 4 h`, `Message::ago` the same as past. The signs are texts of the library. They are signs since words like "days" change with the sentence in many languages.
- **Times typed:** `soulkit::span::read` is the one reader for `3d12h`, behind `kind::Span` for arguments and `config::Span` for settings: `s`, `m`, `h`, `d`, `w`, `y`, in any order, small or capital, in every language. The same unit twice adds up, as in the plugins this comes from. A number without a unit is refused, since `90` could mean anything, and so are months, which differ in length. A setting that is a number of seconds or days stays one.
- **Names of items:** `Message::item` sends the key of the game, which the client translates.
- **Texts on items:** the server leaves names and descriptions of items alone, so `Texts::rendered` puts the words in. They stay in the language the player had then.
- **Default:** `[messages] default-language` of every plugin with `message_settings!` goes to `Texts::use_default_language`. It is for languages without a translation. The server asks it before `en_us` and does not know that `en_gb` is English too. So if the default is another language, SoulKit gives the server our English texts for `en` as well, and for the other kinds of English in Minecraft (`enp`, `enws`, `lol_us`): each text when it is in use and the first such player is there. An operator's `en_gb.json` or `en.json` still wins. If the default is itself a kind of English, such as `en_gb`, it stands in for the others.
- **Texts an admin has changed** count for all forms if they stand under the key without a form, as they did before the text had any. One that asks for arguments the original does not have is named in the console, and the original holds; so is a language that lacks a form. A file that is no JSON is named and left out.
- **The library speaks only English,** as our plugins do. Its texts in another language stand in the file of the plugin or of the operator, `zoo.common.not-number`.

`testing::check_languages("…/lang")` finds in a test: texts English does not have, other arguments, other commands between backticks, forms that are missing or that the language does not have, and names of files that leave players out. Missing texts are no mistake; it prints how many there are.

**What it costs,** measured on a server with release builds before and after: a text with a word or a number takes 0.63 µs as it did, for English and for other languages alike; one with a count 1.0 µs, since two arguments and a form come with it; one with the name of an item 0.8 to 1.2 µs. The machine was busy, so take these as the best of 30 runs. Nobody asks for a language per message where the text has no count, item or decimal in it.

**Memory:** nothing until a player of the language comes. Then what SoulKit keeps for each of its texts, once it has been shown, is less than 90 bytes: for the largest plugin, SoulEdit with 1249 texts, about 105 KiB per language with all of them in use, and 50 KiB of patterns the server gets back in its own form. The file itself is the server's, whether anybody reads it or not. A player who reads another language than English takes about 60 bytes.

---

## 6. The server side

```rust
impl<A: App> Kit<A> {
    /// A plugin whose effects are calls into the server.
    pub fn new(id: &'static str, commands: Commands<A>, own: impl Fn(Sender) -> A::Own + …) -> Self
    where A: App<Effect = Act>;
    /// A plugin with effects of its own, and the function that carries them out.
    pub fn with(id, commands, own, perform: impl Fn(A::Effect, &Ask<'_, A>) -> Result<Vec<Message>> + …) -> Self;

    pub fn load<P, M: Mode<P>>(&self, load: &mut Load<P, M>) -> Result<()>;
    pub fn enable(&self) -> Result<()>;
    pub fn send(&self, to: Sender, lines: Vec<Message>);
    pub fn texts(&self) -> &Arc<Texts>;
    pub fn log(&self, problems: &[Problem]);
}
```

`act(…)` makes the outcome of a command from a call into the server; without it the compiler cannot tell the type of the closure.

- **Any plugin type, both kinds of threading.** `load` needs neither the plugin's type nor its state, because `Kit` holds what it needs itself **[T]**. A plugin with `threading = "serialized"` works like a `concurrent` one.
- **Options of `Kit`:** without the names that can be switched off (`familiar`), with further ones an admin has chosen (`also`), and answering to one and two slashes alike, as editors do.
- **`Ask`** is `Caller` on the server and gives an effect the context of the callback; an `Act` gets it as `Here`, which does not know the plugin's type. After `Outcome::Later` there is no context, since the effect then runs in the background. `later()` of both gives a `Reply`, for answers that come after the call.
- **Without `Kit`:** `register::Names` registers the names of the commands and keeps those the server gave the plugin; whoever runs its commands itself implements `register::Runs` for it. `Who` answers what `Caller` asks about the sender, `Texts` sends and logs.
- **A text key that changes** is named in `Texts::rename`, so that what admins have changed under the old key goes on counting.
- **Where a player is** comes from the owner's context if there is one. From elsewhere Soulshale tells what their world published at the end of its last tick, which is nothing in the first moment after joining.
- **No own lock is held during a call into the server,** as in SoulEdit.

**Background work.** `scheduler::run_async` of the SDK is enough for one job now and then, and the library does not wrap it. `Background` is for plugins with a stream of jobs: a fixed number of workers, urgent jobs first. It has no threads of its own and costs nothing without work. A long job is given with `run_pieces`: in the sandbox, where the worlds wait while the plugin works, the server gets a turn every 2 ms and urgent jobs go between; the native build does all pieces at once and looks at no clock. Whoever waits for a job within a call, such as `disable` or a tick, has to `help` in the sandbox, since no worker runs meanwhile.

**`Soon`: once for many changes.** SoulEdit saves sessions some seconds after a change, SoulGuard its regions, SoulPlots its plots.

```rust
let saving = Soon::new("warps.json", Wait { quiet: secs(1), most: secs(10) }, move || store.save());
saving.ask();       // after each change, from any thread; cheap
saving.finish();    // in `disable`: does what is still open, and waits for it
```

`Soon::after` answers whether what was asked for is done by now, so that nobody says "saved" too early; `Soon::hurry` puts it first when somebody waits.

The work runs in the background, once `quiet` has passed without a new request, at the latest after `most`. If it fails, the console says once that the file cannot be written, and it runs again after `most`. Between requests there is no task.

**`PermissionSets`: one permission that brings many.** The server checks the permission of each command itself, so what a set brings is granted, as one list for each player with all their sets. A plugin names its sets, calls `load`, `look_at_all` in `enable` and `finish` in `disable`.

- **A denial always wins.** The server answers from grants before it asks the permission plugin, so only nodes that nobody has set go into the list, and asking leaves our own grant out (`permission_states` with `WITHOUT_OWN_GRANTS`).
- **In the background,** a tick after something has changed. The new grant comes before the old one ends, so nobody is without their permissions in between; only on a change of world, or when asking fails, it ends at once.
- **Grants are changes too:** `PERMISSIONS_CHANGED` with just the nodes given last is passed over.
- **Costs:** whoever has no set costs one question on joining, on changing the world and when a permission of a set may have changed, and nothing is kept of them.
- **Limits:** no wildcards, which the sandbox refuses to grant, and there 1,024 granted nodes for each player. Numbers that are limits, such as `plot.5`, do not belong into a set: it could raise what an operator has set lower. The plugin asks for the set where it asks for the number.

**`PlayerData`: data for each player.** The plugin says what it keeps with `record!(Traveller);` behind a type with serde's derives, or by implementing `Record` itself; the library does the rest.

```rust
let data = PlayerData::<Traveller>::new("warps", folder.join("players"), players::WAIT);
data.load(load)?;                                 // follows who comes and leaves
data.get(player);                                 // Option<Arc<Traveller>>, for the tick
data.change(player, |t| t.favourite = None);      // for the tick, saved soon
data.change_any(player, |t| t.favourite = None)?; // also for who is not in the game; touches files
data.finish();                                    // in `disable`
```

```mermaid
stateDiagram-v2
    [*] --> Unread: joins, or is asked for with any
    Unread --> Same: file read, or damaged and put aside
    Same --> Changed: change
    Changed --> Same: written
    Unread --> Gone: has left
    Same --> Gone: has left
    Gone --> [*]
```

- **The tick never waits for a file.** Each record has two locks: one for its file, held only in the background, and one for the data, held for a moment. `get` hands out an `Arc`, so nothing is locked while the plugin looks at it. In the moment between joining and reading there is no data; `on_loaded` runs when it is there.
- **One order per player.** Reading and writing hold the lock of the file, and whoever finds a record that has just been forgotten looks again, so changes from several threads all count.
- **Players who are not in the game** are read, changed, written and forgotten in one call, so that a command can say what went wrong. If writing fails, the change stays in memory and is tried again.
- **Memory:** players in the game, and those who have left until they are saved. If files cannot be written, at most 1,024 players who are not in the game are kept before `change_any` refuses more; what players did in the game is never thrown away.
- **Files:** `<folder>/<uuid>.json`, replaced as a whole. A damaged one is put aside and named in the log. One that cannot be read for another reason stays, the player has no data meanwhile, and the next attempt reads it again. With `players::WAIT` a crash costs at most the last five seconds, longer only if the disk does not keep up.
- **Later versions:** fields `Record::read` does not know are found by comparing the file with what `Record::write` makes of it. They are kept and written again, also within objects that still exist, but not within lists. A field a plugin has given up belongs into `Record::OLD`, or it would count as one of a later version.
- **In the sandbox** saving goes on for 2 ms before the server gets a turn.

*Decision: text between library and plugin.* `Record` reads and writes JSON as text instead of asking for serde's traits, so that no outside crate is part of the interface (1). `record!` writes both for a type with serde's derives. It costs a second parsing of a small file, in the background, and only if it is not exactly what this version writes.

**`PluginData`: one small file of the plugin's own.** What belongs to no player: warps, presets, owners. It takes the same `Record`.

```rust
let warps = PluginData::<Warps>::open("warps", folder.join("warps.json")); // in `load`
warps.get();                                 // Arc<Warps>, for the tick
warps.change(|all| all.insert(name, place)); // for the tick, saved soon
warps.change_now(|all| …)?;                  // on the disk when it answers; touches the file
warps.reload();                              // takes over an edit by hand, for the command that reads the settings again
warps.finish();                              // in `disable`
```

- **The tick never waits for the file.** As for a player there are two locks, one for the file and one for the data, held for a moment. Saving is done by `Soon` with `players::WAIT`, so a crash costs at most the last five seconds.
- **`change_now` writes first.** The changed copy goes to the disk, folder included, and counts only then; if that fails, nothing has changed. If the tick has changed something meanwhile, the change is made once more on top of that. Therefore it is a `Fn`, and what it refuses it refuses before changing anything.
- **Nothing is written over that nobody has read:** not a file that could not be read at the start, and not one somebody has edited since. The console says so once and saving is tried again. `reload` takes the edited file over; if it has a mistake, everything stays as it was.
- **Nothing is dropped silently.** Changes that lose against an edited file, or cannot be written in `disable`, go into `<name>.unsaved` beside it, and the console names it.
- **A damaged file** is put aside as `<name>.damaged`, and the plugin begins with the default. There is no copy of the last good one: since a file is only ever replaced as a whole, damage comes from an edit or from the disk, and the file put aside is what can be repaired.
- **Bound:** up to some thousand entries, since a change writes all of it, and copies all of it while somebody still holds what `get` gave them. Whoever has more, or searches in it, needs a store of their own.
- **`OneRecord`** in `soulkit` is all of this without `Soon`, for tests and for a plugin that only uses `change_now`.

*Decision: not `Kept`, as planned.* `files::Kept` is the file below it, and `soulkit-protect-server` has a third thing of that name. `PluginData` stands beside `PlayerData`.

**`Travel`: going somewhere.** SoulPlots takes players to plots, SoulWorlds to other worlds. Both want the same: nobody waits in a tick for a chunk, and the player goes on playing until the place is ready.

```rust
let travel = Travel::new();
travel.load(load)?;                               // follows who leaves and who dies
travel.go(Journey::new(player, goal)              // from any thread
    .stand_still(secs(3))                         // the rest is there only if asked for
    .at_most(secs(20))
    .slow(move || above_hotbar(player))           // after half a second, then every two
    .first(move |go| load_world(move || { go.on(); }))
    .last(move |go| take_price(move |paid| if paid { go.on(); }))
    .then(move |end| tell(player, end)));         // once, however it ends
```

```mermaid
stateDiagram-v2
    [*] --> Still: stand_still
    [*] --> Waiting
    Still --> Waiting: time is over
    Waiting --> Over: first, chunks, place, last
    Over --> [*]: Arrived, Refused
    Still --> [*]: Moved
    Waiting --> [*]: NoWorld, NoPlace, TooLong, Stopped
```

- **It ends once.** A table holds the latest journey of each player; whoever takes it out there tells `then`. So a second journey, leaving, dying, the time limit and a chunk that comes late cannot get in each other's way. From the moment a player is sent over, only the arrival or its refusal can end it, so a price is never given back to somebody who is about to arrive because time ran out.
- **`Go`** is handed to `first` and `last`. `on` goes on and answers whether the journey is still there; dropped, it ends it. After `last` the place is looked for again, since a payment may take a while.
- **Chunks** are held until the player is there, at most nine per journey. If the plugin has no holds left, the chunk is only requested; it stays for a moment then, too.
- **`place`** in `soulkit` decides where one can be. `Land` gives it the blocks of a world, for a plugin that wants to check a place without a journey as well.
- **No texts here:** each plugin says in its own words how it ended.
- **Cost:** none while nobody travels, but for the two handlers. On the way one task looks each tick for the arrival, for some ticks.

**Native and WASM.** One file, `target`, holds every difference:

| | Native | WASM |
|---|---|---|
| Workers | as many as asked for; half of the cores, at most 8, by default | 1 |
| Jobs per call | until there are none | 1, so that the worlds get a turn |
| Suggestions | from the event, off the tick | from the command tree, because an admin has to allow a WASM plugin the event |
| Rights an admin has to grant | all there | `grants::has` asks, and `grants::tell_missing` names on the console what does not work without which. A plugin is loaded without those under `[optional-permissions]` |
| Folders of other plugins | beside the plugin's own | `/plugins/<folder>`, with the grant `files.read.<folder>`; `target::plugins_folder` knows both |
| Entry points of the guest | not there | linked by `soulkit-server`; the plugin has no line for it **[T]** |

`by_target(native, wasm)` is a `const fn` for the rare value a plugin itself wants to differ, such as SoulEdit's memory bound of 256 or 32 MiB. The compiler knows the result, so the other branch is not in the build.

### 6.1 Prices

Whoever pays gets what they have paid for, or keeps what they had, also when the server is killed in between. For that, the price and what it is for have to be saved together or be put right at the next start.

| Paid with | For something in the player's own data: where they are, what they carry | For something the plugin keeps itself, such as a plot |
|---|---|---|
| Items | `Till::charge`: taken and noted in the player's data in one callback, so that no save comes between. After a crash both are as they were, or the note gives the items back | not offered, no user |
| Money | `Till::charge`: written into the ledger first. `Paid::done` puts the number of the payment into the player's data, and the entry ends once that is on the disk | `Till::pay` or `begin`; then `done` once the plugin has saved, or `back`. `pending` names after a start what the plugin has to decide |

**Payments with a number:** if the plugin with the money takes them (`soulshale.services` 1.4), each payment and each payback has a UUID of its own. The ledger has it on the disk, with the id of that plugin, before the money moves. After a crash the plugin says what became of each number, and only that plugin is asked:

| Payment | What it was for is on the disk | What happens |
|---|---|---|
| made | yes | nothing; the entry ends once the plugin has saved the payment |
| made | no | the money goes back, with a number of its own |
| not made | yes | it is paid now, with a new number. Whoever has spent the money since keeps what they got, and a seller gets theirs from the server |
| not made | no | nothing |
| nobody can say | either | nothing is repeated. The console names the payment and the plugin, and it is asked again at the next start; after 30 days the payment goes to `payments-open.log` |

An entry that is decided stays until the plugin has saved the money too, so a crash in between is put right as well. `event::EconomyPaymentsSaved` (`soulshale.events` 1.106) tells when it has, and the entry goes with it. It only counts with the number and the id of the plugin of the entry, and it may come before the entry is decided or even before the payment has returned: then the entry goes as soon as it is decided. What was told is not in the file, since after a start the plugin is asked anyway. A plugin that does not tell is asked when the entry is decided and every 5 minutes from then on. The plugin may start after ours: what it does not say in `enable` is asked once more with the first tick.

**Without numbers**, as with Vault, nobody knows after a crash whether the plugin with the money has saved. The ledger has, for each open payment, what the accounts held before it. The payments of an account follow one another, so its balance fits after exactly one of them: all before it have taken place, none after it. What has moved without need goes back, and nobody is charged a second time. If the balance fits nowhere, or in several places with different results, nothing moves; the payment is named on the console and kept in `payments-open.log` for an admin.

- **Where it cannot tell:** another plugin changes the same balance between the payment and the crash. Usually that fits nowhere and goes to the admin; if the sums happen to match, the result can be wrong. Payments with a number rule that out.
- **Items** count only without anything of their own, such as a name. They are taken from the inventory and the other hand, never from the armour. Who is dead or gone gets them back when they are there again.
- **Threads:** items at the player's place, money and the file off the tick. For what is in a player's data `Paid::done` asks the server to save soon (`Player::save_soon`), and `PlayersSaved` ends the payment. The plugin looks every 15 seconds only for players the server cannot tell about. `EconomyPaymentsSaved` costs the tick one look at our own numbers, under a lock that is never held while something is written; the file follows in the background.

**What a plugin does:**

- **For something in the player's data** (SoulWorlds: a journey, an entrance fee): `Till::open` and `Till::load` in `load`, `Till::enable` in `enable`, then `charge` and `Paid::done` or `back`. Numbers, saving and the start need no line of the plugin. If the server is killed on the way, the money is back after the start, unless the arrival was noted.
- **For something in a file of its own** (SoulPlots: a plot): off the tick, `Till::pay` gives a number. `Till::load` in `load` lets the payments end as soon as they are saved. The plugin writes the number into the same file as the goods, in the same write. Once that is on the disk, `Till::done`; if nothing comes of it, `Till::back`. After a start it asks `Till::pending`, in a task two ticks after `enable`: `done` for each number that is in its file, `back` for the others. The number may leave the file once `done` has answered.
- **Money a player gets for something they give** (a plot that is sold): `Till::begin` before, then the goods, then `done`, which pays.
- Nobody calls `Economy` for a payment beside the `Till`: it would have no number.

---

## 7. Now, later, never

A part enters the library when a second plugin really needs it. Until then its place is named here and nothing is built for it.

### 7.1 First version

Everything of section 1. Each part has two users among SoulEdit, SoulGuard and the example, except these, taken in with a reason:

| Part | Reason |
|---|---|
| `Background` | only SoulEdit uses it, but it is the part that hides the difference to WASM |
| `Before`, names of several words, `SomePlayers`, `confirm`, `Named`, `Current::change` | SoulPlots needs all of them before its first command and is planned with them; the example is the second user |
| `PluginData` | the example and SoulEdit's brushes for everybody |
| `records`, `PlayerData` | SoulPlots keeps the switches of its players, grants and seen notices in it; the example is the second user, and SoulEdit's sessions can follow |
| `place`, `Travel` | SoulPlots uses them, SoulWorlds is planned with them |
| `polygon` | SoulEdit and SoulGuard must agree on every block of an edge, so there must be one version |
| `folders` | a plugin that manages worlds needs it first. It is hard to get right, and other plugins delete and keep folders of worlds, too |
| `Radii`, `Offset`, diagonal directions | come along with SoulEdit's argument types; leaving them out would split tested files |

### 7.2 Later

| Part | Comes with | Where it fits | Why not now |
|---|---|---|---|
| **Data per player:** deleting what nobody has used for some days, a folder for each player instead of a file | SoulEdit, when its sessions move here | `Records` | SoulPlots needs neither: grants stay |
| **Reading YAML** of another plugin | the first plugin that takes over settings | the plugin itself, or a feature of its own if a second one needs it | it brings an outside crate along |
| **Renamed settings** | the first renamed setting | an option of an entry in `settings!` | nothing has been renamed |
| Sums of money | the first plugin with them | a `Kind` and a `Rule` | no user |
| Texts on hovering, titles, bars | the second plugin with them | fields of `Message`, functions of `Kit` | no user |

None of these breaks a plugin: new modules, new variants of enums marked `#[non_exhaustive]`, new builder functions with a default, new methods with a default.

### 7.3 Not in the library

| | Reason |
|---|---|
| Tasks at a time or in intervals | `scheduler::run_on` and `every` of the SDK do it in one line |
| Keeping money, permission groups, placeholders, asking whether a place is protected | Soulshale has common contracts for them; a second layer would only hide them. That a payment survives a crash is not part of the contract, so it is here (6.1). Writing a plugin that protects is another matter (12). |
| Menus, scoreboards, boss bars, items, packets | the SDK has them |
| Databases | a plugin that needs one chooses it; storage in files covers our own |
| Block states, sections, masks, patterns, NBT, schematics | SoulEdit's subject; if SoulPlots needs schematics, SoulEdit's core is the place |
| Limits by permission or by group | SoulEdit asks permissions, SoulGuard groups; the common part is a line |
| Regions, flags, plots | the subject of one plugin each; what both do around them is in 12, how others reach them in 13 |
| Its own event system or its own asynchronous runtime | Soulshale has both; a second one would cost speed and clarity |

---

## 8. Versions and compatibility

### 8.1 How a plugin names the library

```toml
[dependencies]
soulkit = "0.11"
soulkit-server = "0.11"
```

- All crates have one version and one tag. Our own plugins name a commit (`rev`), since they share files with this repository (9.1) and follow Soulshale's `dev` between releases.
- A plugin updates when it wants to. The library is linked into each plugin, so plugins with different versions run side by side on one server.
- **On crates.io:** `soulkit`, `soulkit-api` and `soulkit-server`, what every author can use. `scripts/packed.sh` tries their packages, `scripts/releases.py` publishes them after each release. A version there can be yanked, but not changed or deleted.
- **Only from git:** `soulkit-protect` and `soulkit-protect-server`, since few write such a plugin and each new action breaks them (8.3), and `soulkit-web`, since it has nothing of Soulshale in it and works beside the others from git just as well.
- **A plugin takes all crates that need `soulkit` from the same place.** One from git and one from crates.io are two different crates for Cargo.

### 8.2 The SDK

`soulkit-server` names the SDK and the WASM guest, on the same Soulshale commit, and hands the SDK on as `soulkit_server::sdk`. A plugin uses it from there and does not name the SDK itself. A second commit of the SDK in one build would mean two incompatible sets of the same types. A plugin that does name it has to name the same commit; `scripts/lint.py` checks that.

- **The SDK decides the oldest server a plugin runs on.** SoulKit therefore stays on the oldest release it can use and moves on only when a plugin needs something newer. README and changelog say which server each version needs.
- **A plugin needs a newer SDK:** the library gets a new version with it, a change of two lines and a run of the checks. Other plugins stay where they are.
- **On crates.io the SDK is a range:** 2.2.0 or a later 2.x, and the guest 0.1.7 or a later 0.1.x, whose ABI only the SDK 2.3.0 and later ones have. With an exact version two libraries that ask for different ones could not be in one plugin. SDK and guest each name one ABI exactly, so Cargo only finds pairs that fit. A new project gets the newest SDK, and with it the need for a newer server; the plugin's `Cargo.lock` keeps what it has.
- `soulkit` does not depend on the SDK. Crates without a server are not affected by such a change.

### 8.3 What counts as breaking

Versions follow SemVer. Below 1.0 a breaking change raises the middle number, everything else the last one. 1.0 comes when SoulEdit and SoulGuard are released with the library and SoulPlots has shown that it fits a third time.

| Breaking | Not breaking |
|---|---|
| removing or renaming something public, changing a signature | new modules, functions, argument types, rules |
| another Soulshale commit in `soulkit-server`, for those who take it from git; on crates.io only another major version of the SDK | a new variant of an enum marked `#[non_exhaustive]` |
| **a text key** under `common.` removed or with other arguments, because admins change texts by key | other wording of a text |
| a line, a setting or a file that was accepted before and is now refused or means something else | a clearer message, a mistake found earlier in a line that was wrong anyway |
| a newer minimum version of Rust | a new version of an outside crate, since none is visible |
| a new required method of a trait plugins implement (`App`, `Kind`, `Rule`, `Runs`, `Ground`, `Spot`, `Protects`, `Follows`, `Answers`, `Objects`) | a new method with a default |
| a new `Action` of `soulkit-protect`, or a new kind in one: no plugin compiles until it says what it means there (12.3) | a new `Topic` for actions that are there already |

`Caller` is implemented by the library and its test sender. Whoever implements it as well accepts new methods in any version; its documentation says so. The fields of `Command` are readable, but only the builder is covered by this promise.

Each breaking entry in `CHANGELOG.md` says what to change in a plugin. If a change can keep the old name for one version, it does, marked `#[deprecated]`.

---

## 9. Conventions, checks, tests, documentation

### 9.1 Conventions and shared files

`docs/CONVENTIONS.md`, part 1, holds for SoulKit as for every plugin. Part 2 of SoulKit:

- **Nothing of one plugin:** no names, permissions, keys, texts or types of a plugin in `crates/`.
- **A second user first.** A change that adds a part names the two plugins that use it, or stands in 7.1.
- **Every public item** has a sentence, every module and macro an example that compiles.
- **No outside type in a public signature** except the SDK's in `soulkit-server`.
- **`soulkit` never touches** clock, thread or server; `#![forbid(unsafe_code)]` in every crate but `alloc-counter`.
- Only `target.rs` asks for the target.
- **Protection** belongs to no plugin either (12).

**SoulKit becomes the home of the files all repositories share:** part 1 of the conventions, `scripts/`, `clippy.toml`, `rustfmt.toml`, `deny.toml`, `rust-toolchain.toml`. They stay copies in each repository, because a check must run without fetching anything first. So that the copies do not drift apart, `lint.py` of a plugin compares them with the SoulKit commit the plugin names, which Cargo has fetched anyway, and says which file to take over. What differs per repository is read from its manifests.

Two rules of part 1 change with it: shared code lives in SoulKit instead of below `common/`, and the difference between native and WASM lies in `soulkit-server` instead of `common::exec`.

### 9.2 Checks

| Script | What |
|---|---|
| `scripts/quick-check.sh` (for landing) | conventions, formatting, licences; clippy for native and `wasm32-wasip2`; `soulkit` also without its default features; tests with documentation examples; `cargo doc` without warnings |
| `scripts/interface-lock` (part of it) | `<plugin>:panel` has only additions since `main` and since the last release (13.18) |
| `scripts/check.sh` | all of that, security advisories, both packages of the example, the types of all crates below `crates/` for Windows |
| `scripts/server.py test` | the example on a real server, both builds: a command, a changed text, a wrong setting; with a player from Soulshale's `tools/loadbot` also a suggestion, a teleport and saving |
| `scripts/interface.py` | the interface for other plugins on real servers: both examples in all four pairs of builds, and a plugin in Java; with each new Soulshale and after changes to `soulkit-api` or `soulkit-server::api` |

The checks fit into 2 GiB of memory. From 5 GiB on the steps run side by side, which takes about half the time (`scripts/env.sh`).

`lint.py` additionally checks part 2 above, that the crates for protection have no word of one plugin and register their handlers where they can rest (12.3), that SDK and guest name the same Soulshale commit, and that the example's native build contains no WASM crate.

### 9.3 Tests

SoulEdit's tests of these files move along. The library also gives plugins what they would otherwise write themselves:

| `soulkit::testing` | For |
|---|---|
| `Somebody` | a sender for tests: place, view, permissions, `Own` |
| `type_line` | types a line and gives the answer in English |
| `check_commands` | names are unique, every text exists and is used, defaults are valid, flags do not collide |
| `check_random_lines` | no command panics on random lines |
| `check_settings` | every entry has a comment; the shipped file, read again, gives the defaults |
| `Reference` | writes a page about all commands, permissions, settings and other lists of a plugin and fails when the file in the repository differs |
| `Tree` | folders in memory as a `Disk`: work on them is cut off at every change, as by a killed program or a loss of power, and the test looks at what is left |
| `Rng`, `folder` | repeatable random numbers, an empty folder |

Each is one line in a plugin's test.

**Speed.** `pos` is the only part on hot paths. Its small functions are marked `#[inline]`, so that they stay as quick across the border of a crate as within SoulEdit's core; SoulEdit's switch states its benchmarks before and after (10.2). A command line, settings and texts are handled once per typed line. While nobody types, a plugin with `Kit` has one handler for suggestions and no task.

### 9.4 Documentation and example

- **README:** what it is, which server each version needs, a plugin in 40 lines, where to go on.
- **`cargo doc`** is the reference. Each module begins with its task and an example.
- **`examples/warps`**, about 200 lines: `/warp`, `/setwarp`, `/delwarp`, `/warps [reload]`, two settings, the warps in `PluginData`, a favourite warp for each player with `PlayerData`, tests. It is a member of the workspace, so it always compiles. It is the check that the library also fits somebody who knows neither SoulEdit nor SoulGuard.
- **`examples/start`**, about 100 lines and two tests: one command, one setting, one text and the best roll of each player. It is the template a new plugin begins with. Its names are the placeholders of `soulshale-wasm new --template`, which are valid names, so it is a member of the workspace and compiles as it is. It names SoulKit by its address as any plugin does; `[patch]` in the workspace puts the crates beside it in their place. The folder needs nothing from outside, so it can stand at the top of a repository of its own.
- **[The guide](guide.md)** goes from there to a published plugin. **`examples/dice`** is what it ends with, and a test there compares every piece of code in the guide with it.

*Decision: the template is an example in this repository* and no repository of its own, which nothing would check when the library changes.

---

## 10. Order of the work

### 10.1 The library (package K1)

One developer, one piece: the parts depend on each other, and the example at the end shows whether they fit. Nothing in SoulEdit changes.

| Step | Goal | Done when |
|---|---|---|
| 1 | Workspace, shared files, checks | the quick check runs, and PlainBoard uses it for landing |
| 2 | `pos`, `polygon`, `message`, `texts`, `files`, with their tests | |
| 3 | `command` with `App`, builder, typed `Caller`, `OnePlayer`; `run` and `help` | SoulEdit's tests of these files pass; 2.1 compiles as a documentation example |
| 4 | `config` with `Rule` and `settings!` | text and defaults agree; damaged files do no harm |
| 5 | `soulkit-server` | |
| 6 | `testing`, `examples/warps`, README, changelog, tag `v0.1.0` | the example works in both builds on a real server |

SoulGuard's foundation (its package G1) needs steps 1 to 5, its core only steps 1 and 2.

**What is copied** is taken from SoulEdit's `main` on that day. Texts and comments that name SoulEdit's commands get neutral wording.

### 10.2 SoulEdit switches over (package K2)

Done with 0.1.1, in one step. SoulEdit has no copies any more and no files of one line in their place: its imports name `soulkit::…`. It uses `Command::with` and its own `Runs` instead of `Kit`, and brought `Who`, `WithOwn`, `Texts::rename` and `Part::new` into the library.

What was compared before and after: names, arguments, permissions and help of all commands, the written `config.toml`, the texts by key, saved sessions, both builds on a real server, and the benchmarks of the core.

---

## 11. Open assumptions and gaps in Soulshale

| Assumption | Matters for | Confirmed by |
|---|---|---|
| `Soon` with `quiet` and `most` also suits SoulPlots | 6 | SoulPlots' plan |

Tried and found to work **[T]**: flushing and swapping files in the WASM sandbox; registering the library's texts at the start, 0.4 ms native and 0.7 ms as WASM; the typed `App` with library and own argument types, a sender that borrows from the callback, a wider trait such as SoulEdit's `Host`, constant descriptions with the builder, `settings!` with sections; and with the real SDK, registration for both kinds of threading and a WASM component whose guest comes only from the library.

**Gaps in Soulshale.** None blocks the first version, and none is worked around.

| | Today | Use case | Proposal |
|---|---|---|---|
| **1** The SDK on crates.io | **There** since Beta 40, with ABI, keys, WASM guest and its generator, from the same source as our commits. The next ones follow with each release of the server. | A library for plugins can be published there (8.1). | none |
| **2** Suggestions that find a word in the middle | The server keeps a suggestion of a command only if the typed text begins it or a part behind `.`, `_` or `/`. | `stone` finds `minecraft:stone`, as with the server's own arguments, so native plugins answer from `TabComplete` instead. | A colon counts as well, or a provider can say that its suggestions are chosen already. |

---

## 12. Protecting places

`soulkit-protect` and `soulkit-protect-server` are for plugins that decide who may do what where, as SoulGuard does with regions and SoulPlots with plots. Everything before that question and after its answer is the same work for all of them. The two crates were written in SoulGuard's repository and came here with their history.

- **Crates of their own,** split as the library itself is: the first knows no server, the second connects it to Soulshale. They depend on `soulkit` and `soulkit-server`, never the other way round, so a plugin that protects nothing compiles and links nothing of them.
- **They share version and tag** with the other crates (8.1).
- Each plugin links its own copy. On a server with two of them each hears an event for itself, and one refusal is enough; the second copy costs its catalog, about 80 KB.

*Alternatives:* modules inside `soulkit` and `soulkit-server` would make every plugin compile them and get their version changes; a repository of its own would be a third version to keep in step; a plugin that others ask at run time would mean a second file to install, a call between plugins per event, and no generics across that border.

### 12.1 What is shared

```mermaid
flowchart LR
    e["Event"] --> t["what is done, to what,<br/>at which places"]
    t --> f{"anything<br/>here?"}
    f -- "no" --> end1["done"]
    f -- "yes" --> w["who is behind it"]
    w --> d{"may it?"}
    d -- "yes" --> end1
    d -- "no" --> b{"overruled?"}
    b -- "yes" --> end1
    b -- "no" --> x["cancel, give back,<br/>tell once"]
    subgraph plugin["the plugin's own"]
        f
        d
        b
    end
```

| | Shared | Each plugin's own |
|---|---|---|
| **What is done** | the catalog: which block is a door, a container, a note block; what the item in the hand adds; which being is an animal, tamed, a villager, a monster, a vehicle | which flags permit it; lists such as `interaction-whitelist` or `use` |
| **Who does it** | arrow → bow → player, TNT → who lit it, mob → its target or its place, dispenser → its block | who is owner, member, trusted, stranger |
| **At which places** | old and new place of each block a piston moves, both halves of doors, beds and chests, the blocks of an explosion | how regions or plots at a place are found |
| **Refusing** | cancelling, giving an item back, sending a block again, taking single blocks out of an explosion, silence for plates and sensors, remembering what a player was told last | the text, bypass permissions, side effects such as a hopper that breaks |
| **Resting** | putting handlers to rest and waking them in the right order | what wakes which handler |
| **State** | reading without a lock, swapping as a whole | what is in it |
| **Movement** | who reached another block, on foot, riding or by teleport; setting back | where a player is, who may enter, what is said on the way |
| **Effects on players** | game mode, flight, speeds, status effects, time, weather, healing, feeding: applied, compared, taken back, also after a crash | which values hold where |
| **Contract** | registering while something is protected, translating `may` and `may_area`, with the block or kind of being whoever asks has named, a box answered block by block | the answer; a faster one for a box; what tools may less than hands |

**Not shared,** although two plugins may have it: greetings and titles, blocked commands, flags with their kinds and storage, bypass permissions, commands. The rules differ, and the common rest is a few lines. What only one plugin needs stays there and moves when a second one gets it (7).

### 12.2 What the crates hold

| `soulkit-protect` | Holds |
|---|---|
| `action` | `Action`: everything a player or a thing can do that a plugin may want to answer differently; `ActionSet` |
| `case` | `Case`: action, subject, what it is about, where it comes from; classes of beings; kinds of explosions |
| `cause` | the chain back to whoever is behind an arrow, a potion, a burning TNT, a mob |
| `catalog` | which action using a block is, what an item in the hand makes of it, which class a being belongs to |
| `ground` | `Ground` and `Spot`: how a plugin answers |
| `ask` | the way from an action and its places to the answer, in the order of 12.1; which places a piston, a door, a bed or a double chest has |
| `effect` | game mode, flight, speeds, status effects, time, weather, healing and feeding: what is wanted, what was there before, handing over between two plugins |
| `testing` | `Squares`, small second rules; the table of situations that runs with any rules |

| `soulkit-protect-server` | Holds |
|---|---|
| `protects` | `Protects`: what a plugin gives and is told; `Refusal` |
| `kept` | what is kept for the plugin between events: players and catalog; reads the catalog at the start and after a reload of data packs |
| `handler` | one file per topic: `blocks`, `using`, `things`, `passing`, `pistons`, `hoppers`, `dispensers`, `falling`, `nature` (fluids, fire, growing, forming, fading), `growth` (trees and bone meal, block by block), `sponges`, `explosions`, `fighting` with `hurting`, `beings` (appearing, mobs, shots, vehicles, portals), `items`. `Topic::actions`: which actions each handler asks for |
| `handler::probe` | the questions the handlers would ask if a player did something, built by the same functions; for a command that explains |
| `wake` | which handlers rest; the module of `soulkit-server` |
| `refuse` | cancelling, giving back, sending again, how often a player is told (by default at most once per half second) |
| `players` | who is online and where, the last step |
| `movement` | the trait `Follows`: who reaches another block and how, setting back; the effects on the server, the event between two plugins, the notes on disk |
| `contract` | `Answers`: a plugin as the one who answers others; `Contract`: registering at Soulshale's protection contract, translating `may` and `may_area`; `Edit`: a tool's question for a box |

### 12.3 The interface

Shortened; `cargo doc` counts.

```rust
/// Where a plugin's rules hold: one world in one consistent state.
pub trait Ground {
    type Why: Copy;                               // why not: numbers, no text
    type Spot<'a>: Spot<Why = Self::Why> where Self: 'a;
    /// What lies in this box. `None`: nothing here has a say in this action, the handler ends.
    fn spot(&self, action: Action, within: BlockBox) -> Option<Self::Spot<'_>>;
}

/// What was found there, asked as often as needed without searching again.
pub trait Spot {
    type Why: Copy;
    /// All places together: one refusal refuses.
    fn may(&self, case: &Case, places: &[BlockPos]) -> Result<(), Self::Why>;
    /// The same for one place and somebody who also asks others. `None`: no opinion.
    /// By default there is always one.
    fn answer(&self, case: &Case, place: BlockPos) -> Option<Result<(), Self::Why>>;
    /// Each place on its own: `stay` gets the index of what has to stay. An error refuses all of it.
    fn sift(&self, case: &Case, places: &[BlockPos], stay: impl FnMut(usize)) -> Result<(), Self::Why>;
}

/// What happens, in terms neither regions nor plots appear in.
pub struct Case {
    pub action: Action,             // Break, OpenContainer, Rework, PushBlock, HurtAnimal, Flow …
    pub what: What,                 // block state, item, or being with its class
    pub subject: Subject,           // Player(uuid), Place(block) or Unknown
    pub from: Option<BlockPos>,     // piston, hopper, source of a fluid, centre of an explosion
}

/// What the plugin gives and is told; its plugin type implements it.
pub trait Protects: Send + Sync + 'static {
    type Why: Copy;
    type Ground<'a>: Ground<Why = Self::Why>;
    type Own: Default + Send + Sync;              // what the plugin itself remembers of a player online
    /// The players online and the catalog, which the shared part keeps for the plugin.
    fn kept(&self) -> &Kept<Self>;
    /// Runs `ask` on a world's ground. `None`: nothing is protected in this world.
    fn ground<R>(&self, world: WorldHandle, ask: impl FnOnce(&Self::Ground<'_>) -> R) -> Option<R>;
    /// Only after a refusal and only for players: bypass, or another plugin that permits it.
    fn overrule(&self, player: u128, refusal: &Refusal<'_, Self::Why>) -> bool;
    /// Whether another plugin lets a refused hit on a player happen. By default nobody is asked.
    fn is_let(&self, ctx: &Ctx<'_>, refusal: &Refusal<'_, Self::Why>) -> bool;
    /// After every refusal: side effects such as a hopper that breaks. By default nothing.
    fn refused(&self, ctx: &Ctx<'_>, refusal: &Refusal<'_, Self::Why>);
    /// Whether a falling block that may not land drops as an item (the default) or disappears.
    fn drops_fallen(&self, refusal: &Refusal<'_, Self::Why>) -> bool;
    /// Whether the player is to be told, knowing what they were told last and how long ago.
    /// By default at most every half second.
    fn tells(&self, refusal: &Refusal<'_, Self::Why>, last: Option<Told<Self::Why>>) -> bool;
    /// Message and particles for the player who tried it.
    fn tell(&self, ctx: &Ctx<'_>, player: u128, refusal: &Refusal<'_, Self::Why>);
    /// The place a mob belongs to; by default where it is.
    fn place_of(&self, being: &EntityMut<'_>) -> Option<Location>;
}

/// A plugin whose places decide who comes in, or do something with the players there. A handle on
/// the plugin's state, because tasks ask it, too. A trait of its own: not every plugin that
/// protects follows players.
pub trait Follows: Clone + Send + Sync + 'static {
    type Plugin: Protects;
    fn kept(&self) -> &Kept<Self::Plugin>;
    /// The event, the notes of what players get back and whether anybody is followed; made in `load`.
    fn walks(&self) -> &Walks;
    /// Whether the same holds at both blocks for everybody: then nothing is compared.
    fn is_same(&self, world: WorldHandle, from: BlockPos, to: BlockPos) -> bool;
    /// Whether the player may take this step. `Step`: from, to, and how (walk, ride, teleport, respawn).
    fn enter(&self, ctx: &Ctx<'_>, player: u128, step: &Step) -> Result<(), Why>;
    fn tells(&self, step: &Step, last: Option<Told<Why>>) -> bool;
    fn tell(&self, ctx: &Ctx<'_>, player: u128, step: &Step, why: Why);
    /// Game mode, flight, speeds, status effects, time, weather, healing and feeding that hold for the player there.
    fn wants(&self, player: u128, at: Place) -> Wants;
    /// The player has reached a place that is not the same: greetings and the like.
    fn crossed(&self, ctx: &Ctx<'_>, player: u128, step: &Step);
    /// What the plugin wants there is applied: effects of its own, such as music. `None`: the
    /// player leaves. By default nothing.
    fn stays(&self, ctx: &Ctx<'_>, player: u128, at: Option<Place>);
}

/// What answers other plugins that ask the server. A handle as well, because the server asks from
/// any thread. `Contract::new(answers, priority, yes)` holds it and registers it with `wake`.
pub trait Answers: Clone + Send + Sync + 'static {
    type Plugin: Protects;
    fn kept(&self) -> &Kept<Self::Plugin>;
    fn ground<R>(&self, world: WorldHandle, ask: impl FnOnce(&Ground<'_>) -> R) -> Option<R>;
    fn overrule(&self, player: u128, refusal: &Refusal<'_, Why>) -> bool;
    /// Whether a player may come to a place, from wherever. By default nobody is kept out.
    fn may_enter(&self, player: u128, world: WorldHandle, at: BlockPos) -> bool;
}
/// What it means when a plugin has nothing against something.
pub enum Yes { Allowed, NoOpinion }

/// Something that may not happen.
pub struct Refusal<'a, W> { pub world: WorldHandle, pub case: &'a Case, pub places: &'a [BlockPos], pub why: W }
```

**Rules**

- **An action is as fine as the finest plugin needs.** An action never says what permits it.
- **What an action asks is one `match` over all actions in each plugin, without a "rest" arm.** Therefore `Action` is not `#[non_exhaustive]`: with a new action no plugin compiles until it says what the action means there. Nothing slips through because a plugin has not heard of it. It counts as a breaking change of the crates, on purpose.
- **An attack on a player is two questions:** `HurtPlayer` at the victim's place and `HurtPlayerFrom` at the attacker's. So a safe zone far from the victim is asked, too, and `spot` never needs a box from one to the other. With an explosion that is not wind, `BlowUpPlayer` takes the place of `HurtPlayer`: some protection lets no flag for fights decide about TNT.
- **A push is not always a blow.** Where an explosion hurts, one answer holds for both. Players it does not hurt, in creative mode or with wind, are asked about with `PushByBlast`; everything else with `HurtByBlast`.
- **Wind asks for candles on their own.** `Explode` is asked once for all blocks around it, with `What::Nothing`. Candles among what wind moves are asked after that, one by one with `What::Block`, because some protection tells them from doors; whoever does not look at `what` answers as before.
- **A plugin adds handlers of its own** in the same form (event, function, topic) and has them put to rest with the shared ones: its topics are a type of its own that contains the shared `Topic` (`IsTopic`).
- **Second rules of the same plugin** that have nothing to do with places, such as a permission for each kind of block, are a `Protects` of their own. The plugin `Holds` them, `Kept::beside` gives them its players and catalog, and `handler::add_beside` takes in the shared handlers once more for them, `Handlers::only` those for the topics they have a say in. Registered later, they are asked later and never about what the first rules have refused. `Holds::rules` answers `None` while they are switched off: a resting handler is still called while another one of its event is awake. The compiler resolves it, so a plugin with one set of rules does not pay for it.
- **Each shared `Topic` names the actions its handlers ask for** (`Topic::actions`). A plugin only says whether it has a say in an action, and thus which handlers may rest.
- **An action that nobody does carries what is known:** always the target, and the source where the event names it (fluids, pistons, hoppers, dispensers, falling blocks). Otherwise the subject is unknown.
- **A question of another plugin is the one our own events ask.** It can name the block and the kind of being (`soulshale.services` 1.3): a chest is asked as `OpenContainer`, a cow as `HurtAnimal`, a door or bed at both halves, a chest beside another one as `JoinChest` and `SplitChest`, too. The world is not read, so what only it could tell counts as usual: an empty hand, a saddle that is on, a being that is not tame, a frame whose item changes. Without a name a block counts as a door (`Operate`) and a being as an animal.
- **No plugin's word in it:** no region, plot, flag, permission or text key. `scripts/lint.py` looks for the names of the plugins, for `region` and `plot`, and for dependencies on a plugin.

### 12.4 What a plugin chooses

| | Where |
|---|---|
| What a being is: its class for clicks and for harm, whether it is tame, the number of its type, its UUID | `What::Being` with `kind`, `harm`, `is_tame`, `number`, `id` |
| How often somebody is told | `Protects::tells`, for steps `Follows::tells`, with the reason and the age of the last refusal |
| Whether a player is online, without a lock and from any thread | `Kept::players`, `Players::is_online` |
| Which plugin's effects hold where two want some, and what comes back in the end | `effect::Word`, exchanged by itself; `movement::set_normal_mode` is the base for the game mode of a whole world |
| How somebody comes to a place | `Step::way`: `Way::{Walk, Ride, Teleport(Cause), Respawn}`; `Follows::wants` gets the player, too |
| When other plugins that ask are answered, and whether "yes" ends the question | `Contract::new(answers, priority, yes)` with `Yes::Allowed` or `Yes::NoOpinion`. The server stops asking at the first answer, so the highest priority belongs to plugins that only ever refuse |

### 12.5 What it costs

On hot paths nothing worth measuring, by construction:

- **No indirect call.** The handlers are generic over the plugin and compiled into it; `may` is called directly and can be inlined, as if it stood in the handler. No `dyn`, no message between plugins.
- **One search per event.** `spot` finds, `may` and `sift` only look at what was found.
- **The expensive part comes last.** Catalog (two bytes per block state), then `spot`; only if something lies here the calls into the server that find out who shot; the bypass permission only after a refusal. An arrow in the wilderness costs one search.
- **No heap, no lock.** A `Case` is about 64 bytes on the stack, the places of a piston or a door are a short array there, too; the blocks of an explosion are read from the event.
- **One more step than in a plugin of its own:** the class of a block leads to an action and the action to its flags, instead of straight to the flags. That is one load from a small constant table, about 1 ns **[A]**.
- **At rest nothing:** a handler nobody needs is not called; the crates have no task and no thread of their own.

Measured without the calls into the server: 0.009 µs for the shared part of a check. `scripts/bench.sh` measures it again.

### 12.6 How it stays general

- `testing::Squares` are rules of about 150 lines: squares with one owner each and paths between them that belong to nobody. They are a user of the interface that belongs to no plugin.
- **Each topic has one table of situations** (who, what, from where to where), which goes through `ask` without a server. It runs with the squares here and with each plugin's own rules there, each with its own expected answers. What the squares cannot answer sensibly belongs into the plugin.
- A wish that only one plugin has becomes a default in the trait (as `place_of`) or stays outside, never a switch in the shared code.

---

## 13. Interfaces for other plugins

*State: 2026-12-24. `soulkit-api` and `soulkit-server::api` are built (AP2, AP3) and tried between real plugins on Soulshale's `dev` and on beta.39 (AP4): `examples/warps` and `examples/tour`, each as native and as WASM build, and, on `dev` only, a plugin in Java. 13.12 says where the crates differ from the first plan, 13.14 what WASM waits for.* It holds for every plugin of this project; what each of them offers is in its own architecture plan: SoulEdit section 13, SoulGuard section 14, SoulPlots section 16. Basis: `soulshale.interop` 1.1 and the SDK 2.0 on Soulshale's `dev` (2026-12-24, after beta.38), its page "Functions other plugins call" (`docs/plugins-calls.md`), and the public documentation of the originals for programmers.

### 13.1 In short

1. Other plugins **call functions by name** through the server. Native, WASM and Java plugins use the same ones, and either side may be missing or reloaded.
2. Requests and answers have **named fields** (CBOR, made by the SDK). Blocks travel as whole sections in bytes, never one by one.
3. What Soulshale has a common contract for stays there: `may`, `may_area`, placeholders. Events that exist stay as they are. The functions are for the rest.
4. A "no" of the matter is an **answer with a reason**, not an error. An error says that the call itself was wrong or did not get through.
5. Whatever may take longer than a moment is an **order**: the call returns at once, and an event tells the end. The caller gives the order its id, so nothing is ever done twice.
6. A plugin that **adds** something (a flag, a pattern, a brush) offers it under its own name. Our plugin finds it, whichever of the two starts first and whichever is reloaded.
7. An interface only grows. A request with a field the other side does not know is refused, never half understood.
8. Authors use one small crate for each plugin: `souledit-api`, `soulguard-api`, `soulplots-api`. All three stand on `soulkit-api`.
9. Nobody calls: nothing runs. No task, no thread, no check on a hot path.

### 13.2 Which way for what

| Need | Way | State |
|---|---|---|
| May this player break, place, use, hit, enter here? | `services::may`, for areas `may_area` | there; `may_area` since beta.39 |
| A value as text, for scoreboards and chat | placeholders | there |
| The selection of a player | placeholder `souledit_selection`, event `souledit:select` | there |
| Hear that something happened, or stop it | events `soulguard:*`, `soulplots:*` | there |
| Ask for data, change something | **functions** | this plan |
| Add flags, patterns, masks, brushes | **extensions** (13.9) | this plan |
| Compute blocks at full speed in a plugin of one's own | `souledit-core` and `souledit-world` as a library | there |

No function repeats one of the first four rows. The crates wrap those as well, so that an author finds everything in one place.

### 13.3 Names

| | Rule | Example |
|---|---|---|
| API | the id of the plugin; one for each plugin | `soulguard` |
| Function | `<thing>.<verb>`, lower case; the plural if it is about many | `region.get`, `regions.change` |
| Event | `<plugin>:<word>`, as before | `soulguard:region`, `souledit:done` |
| Extension | `<plugin that adds>:<plugin it adds to>` | `my-jobs:soulguard` |
| Field, word in an answer | lower case with hyphens | `left-out`, `not-found` |

**Decision: one API for each plugin, not one for each topic.** Topics with versions of their own (`soulguard:regions`, `soulguard:flags`) would let one of them break alone. But an author would have to know several numbers, and nothing is meant to break at all (13.4).

### 13.4 Versions, and how they grow

The interface has a version of its own, apart from that of the plugin. It starts with 1.0.

| Raises the second number | Never happens within a first number |
|---|---|
| a new function, event or extension function | another meaning of a function or field |
| a new field in an answer or event | a field that goes away or changes its type |
| a new **optional** field in a request | a request that was accepted and is refused now |
| a new word where the documentation says that words may be added | another meaning of a word |

- **What has to change gets a new name** (`region.find` beside `region.get`), and the old function stays. Raising the first number is the last resort. Soulshale can then offer both side by side, and the old one stays for at least a year.
- **Unknown fields in a request are refused** with the name of the field. Otherwise an older plugin would run an edit and ignore the new field `mask`, and the edit would change more than the caller wanted. Unknown fields in answers and events are skipped.
- **A caller names the version it needs.** An older plugin then answers `NotFound`, and the text says which version is there.
- **Words may be added** to reasons, ends and kinds. The crates keep an unknown one as `Other(text)`.
- **The promise begins with publication.** Until the example plugin and a trial from Java (13.13) have used an interface, it is not documented for authors and may still change.

### 13.5 Encoding

Fields as `Data` of the SDK, CBOR on the way. All plugins use the same forms:

| Value | Form | Reason |
|---|---|---|
| player | UUID as text with hyphens | the SDK's form |
| world | its id, `minecraft:overworld` | valid across restarts, the same in files and commands |
| block position | list `[x, y, z]` | |
| area | text of `soulkit::selection`: `cuboid <world> x,y,z x,y,z`, `poly2d …` | one form for calls, events and placeholders; new shapes are new words |
| block, pattern, mask, flag value | text as a player types it | the whole language of the plugin at once, documented already |
| many blocks | a section, one field with two in it: `palette` (numbers of block states) and `blocks` (4,096 × 2 bytes, little-endian, in the server's order; missing if the palette has one entry) | 8 KiB for each section; a section of one block a few bytes |
| set of blocks | 512 bytes, one bit per block | |
| time | milliseconds, as a whole number | |

- **Numbers of block states** hold for one run of the server, for all its plugins. Whoever stores something stores names.
- **Large lists** come in pages: `after` (the last name) and `count`. A page ends at 512 KiB at the latest, and `next` says where to go on. Nothing depends on the server's bound of 1 MiB.
- **Events that exist keep their lines `key=value`.** They are documented and in use; new keys are allowed. New events have fields. The crates read both, so an author sees no difference.
- **An event with lines has a second name with fields,** `soulguard:cross` and `soulguard:cross-fields`, because the library for Java reads fields only and never calls the listener of an event with lines. The plugin writes the lines alone; `BothForms` makes the fields of them with the reader of the crate, so the two cannot differ. Each name costs nothing while nobody listens to it. A plugin listens to one of the two. An event that can be cancelled is told with lines first; if one of those listeners cancels it, it is decided, and the fields are not told.
- **Events are published with `events.publish`,** and the crates listen to genuine ones only. Those with lines go the same way (`LineEvent` in `soulkit-server`), and a listener looks at the plugin the server names as their source. `souledit:select` is the exception: it is a request that others fire.

*Alternatives:* **a table of C functions** (`provide_service`) reaches only native plugins, needs `unsafe` on both sides and dangles when the plugin is reloaded; with whole sections it would save about 1 ns per block (13.11). **JSON or lines of text** would need a parser of our own for what the SDK does already, and has no bytes. **"Run this command for me"** exists already as a server call, but its answers are sentences for people.

### 13.6 Answers, refusals, errors

```mermaid
flowchart TD
    c["call"] --> r{"did the function run?"}
    r -- "no" --> e["error of the server:<br/>Busy, Denied, NotFound, Disabled, Limit"]
    r -- "yes" --> f{"is the request well-formed?"}
    f -- "no" --> i["error Other, its text names the field:<br/>a mistake in the calling plugin"]
    f -- "yes" --> m{"does the matter allow it?"}
    m -- "no" --> n["answer: refused, text, more fields"]
    m -- "yes" --> a["answer"]
```

A refusal is `{ "refused": "<word>", "text": "<one English sentence for a log>" }`, with more fields where they help. If it is about one value of the request, `field` names it, and `index` the change it stands in. A change is made as a whole or not at all, so a refusal always means: nothing has changed.

| Word | Means |
|---|---|
| `not-found` | no such region, plot, edit, clipboard; `what` names it |
| `exists` | the name is taken |
| `conflict` | values are not as the caller has seen them; `conflicts` names each one (13.17) |
| `not-loaded` | the world is not loaded |
| `unreadable` | a pattern, mask or value cannot be read; `at` is the place in the text |
| `limit` | a limit of the settings; `limit` is its value |
| `refused-by-plugin` | another plugin cancelled the event before it |
| `closed` | the data of this world have a mistake and are locked |
| `offline` | the player has to be in the game for this |
| `off` | the operator has switched this off or shut the calling plugin out |
| `stopping` | the plugin is about to stop |

**A malformed request arrives as `Other`,** not as `InvalidArgument`: the SDK gives every error of an offered function this code and keeps the text.

Texts for players are the caller's business: it knows what the player wanted. The words are enough to choose one.

**`Unclear`** (the other plugin failed in the middle) needs an answer to "did it happen?". Orders are looked up by their id. Changes of regions and members name a final state, so whoever repeats them does no harm.

### 13.7 Who asks, and which rights hold

- **The caller** is known from the server and cannot be forged. **A function works for the calling plugin**, with no permission of any player: whoever has installed a native or Java plugin has given it everything anyway.
- **A field `player`** makes the call one *for* that player where it matters: their protected areas, limits and history count. Each function says what the field does. **Permissions of commands are never asked.** Whether a player may use a kit that pastes a house is up to the plugin with the kit.
- **Open or restricted** (it matters for WASM callers only): open is what everybody can learn already through placeholders and `may`. Everything else is restricted: every change, every list, everything about people. An operator allows it with `/wasm grant <plugin> plugins.call.soulguard`.
- **Settings of each plugin,** section `[api]`, the same in all:

| Setting | Default | |
|---|---|---|
| `api.enabled` | `true` | Off: the functions answer `off`, extensions are not asked. Contract, placeholders and events stay. |
| `api.denied-plugins` | `[]` | Ids of plugins that are shut out |
| `api.max-open-orders` | 64 | for each plugin |
| `api.log-changes` | `false` | A line in the log for each change, with the plugin that made it |

### 13.8 Orders: what takes longer

The server gives a delayed answer at most 30 seconds. An edit of ten million blocks, or a chunk that has to be generated first, can take longer. So no long call waits for its end:

```mermaid
sequenceDiagram
    participant A as Other plugin
    participant P as Our plugin
    A->>P: edit.start { id, … }
    P-->>A: { } within microseconds: taken
    Note over P: works between the ticks
    P-->>A: event done { id, end, … }
    A->>P: edit.get { id } (whenever it likes)
    P-->>A: { state, changed, … }
```

- **The id is a UUID the caller makes up,** before the call. So the event cannot come before the caller knows the id, and a second call with the same id does nothing. If the first one is over by then, its answer has the end in the field `end`, just as the event told it (`Taken`).
- **The end is told once,** as the event `<plugin>:done` with `id`, `plugin`, `end` and what belongs to the kind. Only orders of plugins appear there.
- **Ends:** `done`, `cancelled`, `limit`, `stopped`, `failed` with a `text`.
- **Remembered** are the open orders and the last 1,024 that ended, for an hour. What is asked for later is `not-found`, unless a file knows it (the history of SoulEdit, the works of SoulPlots).
- **If the calling plugin goes away,** what it has ordered goes on to its end: half a building helps nobody.

`soulkit-api` hides this. The caller hands over a function that runs exactly once. It also runs if our plugin is switched off or reloaded meanwhile: with the end `stopped`, which `Orders::finish` tells in `disable`, or with `Lost` if it went without a word. If the calling plugin itself stops first, it hears nothing any more; at the stop of the server the plugin that was loaded last goes first.

### 13.9 Extensions: adding something of one's own

A plugin that adds something offers a small API itself, `my-jobs:soulguard`, with a function `describe`. Our plugin looks at `apis()` when it starts and hears `PLUGIN_API_ADDED` and `PLUGIN_API_REMOVED` afterwards.

```mermaid
sequenceDiagram
    participant E as my-jobs
    participant S as Server
    participant G as SoulGuard
    E->>S: offer "my-jobs:soulguard"
    G->>S: in enable: which APIs are there?
    S-->>G: … or later: API added
    G->>E: describe
    E-->>G: { flags: [ … ] }
```

- **`describe` is called with `call_later`,** because the news of an added API comes while its plugin may still be in the middle of its `enable`.
- **No order of starting, no registration that gets lost.** If either plugin is reloaded, the other one finds or is found again. Without our plugin nobody asks, and the author needs no dependency.
- **The functions are open:** they describe or compute and give nobody power. Only so can the WASM build of our plugin call them without a grant. There is one exception: if the plugin that adds something is WASM as well and has a grant ours lacks, such as `plugins.call.soulguard`, the server wants one in return (`/wasm grant soulguard plugins.call.<plugin>`). The console names the command; afterwards a reload of the settings asks again.
- **What a plugin has added may be missing later.** Values in files stay as text, and what a player has typed (a brush with a foreign pattern) names the missing plugin.
- **Names:** the short one (`mcjobs-xp`) belongs to whoever comes first; the same name and kind from two plugins is shared, another kind is refused with a line in the log. Ours always win.
- **Bounds:** at most 256 entries for each plugin, names up to 64 characters. A `describe` that fails is a line in the log, nothing more.

**Functions for AI agents** are such an extension, added to `tools`: any plugin may offer `<its id>:tools`, and any may read it. The agreement is a page of its own, [tools.md](tools.md), so that it can be followed without SoulKit; `soulkit_api::tools` is the Rust side of it. JSON stays outside: plugins send each other the same data as everywhere, and only whoever talks to an agent makes JSON of them.

*Alternative: a function `register` on our side,* as the originals have it. It would have to be called at the right moment, again after each reload, and somebody would have to clear up afterwards.

### 13.10 Threads, reload, a missing plugin

- **Every function answers at once:** it reads the state in memory or puts an order into a queue. None reads a file, waits for a chunk or for another thread. So each can be called from any thread, on a tick as well, and may also be called with "must not wait".
- **None touches the world the caller owns.**
- **Reading functions may be nested:** a handler of `soulplots:ask` can ask SoulPlots about the plot. Without the mark `nested` the server would answer `Busy`, because SoulPlots is still in its own call. It takes `threading = "concurrent"` in `plugin.toml`. **The WASM build always answers `Busy` there,** since a sandbox lets nobody in twice. Changing ones are not nested: from such a handler they need `call_later`.
- **No lock of ours is held** while we fire an event or call an extension, as everywhere.
- **What was changed is seen by the next call.** Files follow some seconds later, as for commands.

| Situation | What the caller sees |
|---|---|
| Our plugin is not installed | `is_there()` is false, calls answer `Missing` |
| It is older than needed | the same, with both versions in the text |
| It is reloaded | functions are found again by the SDK; open orders end with `Lost` |
| It calls before its own `enable` | `WrongPhase`; events and extensions are set up in `load` |
| The caller is reloaded | what we keep for it in memory (clipboards) goes with `PLUGIN_DISABLE`; its orders end; its flags stay known until the next start |

### 13.11 Cost

Soulshale's figures for one call, on its own machine: 0.35 µs between native plugins, 0.7 to 0.9 µs with a Java plugin on one side, 1.1 to 1.9 µs with a WASM plugin on one side; 1,000 bytes more in request and answer add 0.1 to 0.6 µs. The fields come on top: writing and reading a request of three fields and its answer takes 1.1 µs for both sides together, a whole section each way 8 µs (`crates/soulkit-api/benches/records.rs`, build server under load, 2026-12-24).

**Measured on a server** with `scripts/interface.py`, everything included (`warps.near`: three fields, settings asked, a list as the answer; release packages, load 70 to 85 on 32 processors, so upper bounds):

| Caller | Function | A call | with 8 KiB more in the request |
|---|---|---|---|
| native | native | 1.2 µs | 2.2 µs |
| native | WASM | 4.0 µs | 4.4 µs |
| WASM | native | 3.0 µs | 2.9 µs |
| WASM | WASM | 5.4 µs | 7.4 µs |

The first row was measured alone, the others beside three more servers and with some names in the answer to the small request, which is why 8 KiB seem to cost nothing in the third.

| Nobody calls | Cost |
|---|---|
| Offering the functions | some KB, once |
| `soulkit-server::api` in a plugin that does not use it | nothing: the linker leaves it out |
| Handlers, decisions, edits | nothing: none of them asks whether somebody listens or has added something |

| Use | Is a call right? | Instead |
|---|---|---|
| on a command, a click, a broken block | yes, thousands per tick fit | |
| each player each tick | works, but is wasteful | the event of crossing, then keep the answer until the next one |
| many places at once | one call with a list | |
| **each block of an edit** | **no:** 10 million calls are 3.5 s between native plugins, 9 s with Java, 19 s with WASM, before the plugin has computed anything | **a call for each section:** 2,441 calls with 8 KiB each way, 20 ms for the fields and some for the server **[A]**, about 2 to 4 ns per block beside the 56 ns of writing it |
| in a handler for each hopper or piston | no | `may`, which the server answers from the plugin directly |

So **no second, faster way for native plugins is needed.** The C table that the plans had in mind for patterns and masks is dropped.

### 13.12 The crates

```mermaid
flowchart TD
    author["another plugin"] --> ea["souledit-api"] & ga["soulguard-api"] & pa["soulplots-api"]
    ea & ga & pa --> ka["soulkit-api"]
    ka --> kit["soulkit (without features)"]
    ka --> sdk["soulshale-plugin"]
    ours["souledit, soulguard, soulplots"] --> ks["soulkit-server::api"] --> ka
    ours --> ea & ga & pa
```

| | Holds |
|---|---|
| **`soulkit-api`** | `record!`, `words!`, `Function`, `Api`, `Offer`, `Refused`, `Page`, `Shape`, `Section`, `Event` for both forms, `Orders` of the caller, `extension` |
| **`soulkit-server::api`** | our side: `Gate` and `offer` (settings, log), `Orders` (the list of orders), `Tell` (their ends as events), `LineEvent` (events with lines, and whether somebody hears them), `BothForms` (the same with fields as well), `Extensions` (who adds something) |
| **`soulkit::config`** | `api_settings!`, the section `[api]`; `config::Api` for a plugin without settings of its own there |
| **`<plugin>-api`** (in the repository of each plugin) | the requests and answers of this plugin as types, one method for each function, its events, its placeholders and contract questions; no logic |

- **`record!` describes a request or an answer once:** name, type, documentation, whether it may be missing. From it come reading and writing in both directions, the check for unknown fields and the reference for authors who do not use Rust (`docs/api.md`, generated). Our plugin uses the same types to read what the crate has written, so both sides cannot drift apart.
- **Positions, UUIDs and worlds are those of the SDK,** because the author has them in the hand. No type of `soulkit` appears in a public signature.
- **Light:** no feature, no outside crate beyond those of `soulkit` without features. What an author does not call is not in the plugin.
- **Native and WASM alike:** `calls` of the SDK is the same source for both. No crate asks for the target.
- **Versions:** the crate has the version of the interface (`soulguard-api` 1.2 speaks interface 1.2) and not that of the plugin.
- **Where from:** a git tag is not enough for others. Two crates that name different commits of the SDK have two sets of the same types, and Cargo cannot tell. So they go to **crates.io**, as `soulkit-api` has (8.1).

**Where practice differs from the first plan:**

| | Now | Reason |
|---|---|---|
| Settings `[api]` | in `soulkit`, not in `soulkit-server` | the settings of the plugins live in crates that know no server |
| Records | have no `==` | positions and UUIDs of the SDK had none before 2.1.0 (13.14) |
| `extend` | the author names the id of their own plugin | the SDK did not say it before 2.1.0 (13.14) |
| Nested or not | follows from the kind of function: `Function::open` and `restricted` read and may be nested, `change` may not | one decision less for each function |
| Ends of orders | are told in a task of their own, never within the call that gave the order | the server does not tell a plugin what its own call has caused; an end within the call would never arrive |
| `Tell` | can be used without `Orders` | SoulEdit has a queue with a list of its own |
| The same name from two plugins | is decided in the tables of each plugin, not here | only they know what a kind is; all three have it already |
| Reference | `soulkit_api::testing::Interface` writes functions and events into the `Reference` of a plugin | |
| Requests, answers, events | have to be fields (`Fields`), which the compiler checks; no bare number or list | the libraries for Java, Go and C# read nothing else, and a field can still be added |
| The answer to an order | is `Taken`, the same for all; `Orders::start` runs the end at once if it is in there | otherwise the end would never come for an order that is given again after it is over |
| Asking for extensions again | `Extensions::look_soon` after a reload of the settings, also for those whose last answer was no good | the operator may have allowed it meanwhile |
| `api/examples/` (13.13) | dropped | the reference and the library of the Java layer were enough to write the plugin in Java |

**What it looks like** (a jobs plugin that pays nothing where a region says so, and builds a house):

```rust
use soulguard_api::{Flag, SoulGuard, State};
use souledit_api::{Clipboard, Edit, SoulEdit};

static PAID: Flag<State> = Flag::state("job-pay").allow().help("Whether work is paid here");

fn load(load: &mut Load<Self>) -> Result<Self> {
    SoulGuard::extend(load).flag(&PAID).register()?;   // works without SoulGuard, too
    SoulEdit::listen(load)?;                           // hears the end of orders
    …
}

// In the handler of a broken block; without SoulGuard the default holds.
if PAID.at(ctx, player, world, pos)? == State::Allow { pay(player); }

// From a command. The function at the end runs exactly once.
let house = Clipboard::file("house.schem");
Edit::paste(house, world, pos).player(player).start(ctx, move |ctx, end| {
    tell(ctx, player, if end.is_done() { "Your house is ready." } else { "That did not work." })
})?;
```

`depends` or `soft-depends` in `plugin.toml` as Soulshale describes it; only calls in `enable` need it.

### 13.13 Java and the compatibility jars

A Java plugin calls the same functions; `docs/api.md` describes fields and forms. `examples/tour/java` is one that calls, orders, hears events and adds something. Events with lines it hears under their second name (13.5). `scripts/java.py` fetches the layer and compiles such an example, in every repository.

The jars that make plugins for the originals run (a project of its own, the last one) need nothing more:

| The original's interface | How a jar serves it |
|---|---|
| reads single flags and regions | a call each; or a copy of all regions from pages, kept up to date by the event |
| sets blocks one by one, then closes the edit | collects sections, sends them as one order |
| waits for the end of an edit | off the main thread: waits for `done`. **On the main thread waiting is impossible:** the edit needs the ticks that would stand still. The jar returns at once there. |
| registers flags, patterns, masks | an extension; a pattern that is asked for each block runs inside the jar, section by section |

### 13.14 Gaps in Soulshale

None stops the work.

| | Today | Proposal |
|---|---|---|
| **1** `soulshale.interop`, `has_handlers`, `may_area` | **there** since beta.39, which brings WASM layer 0.1.4 and Open Bukkit Layer 0.1.54 along | none |
| **2** SDK on crates.io | **there** since Beta 40: SDK 2.1.0, ABI, keys and WASM guest | none |
| **3** One right for a whole plugin | **there** since WASM layer 0.1.5: `plugins.call.soulguard:read` allows only the API of this name. Nothing of ours is divided into several yet | none |
| **4** Costs between two WASM plugins | "not measured" | measure them |
| **5** Comparing values | **there** since SDK 2.1.0: `Uuid`, `BlockPos` and `WorldHandle` have `==` and a hash | none |
| **6** Names known only at run time | **there** since SDK 2.1.0: `PluginApi::named`. `Extensions` still leaks the name of each plugin that adds something once | none |
| **7** The plugin's own id | **there** since SDK 2.1.0: `plugin_id` (`soulshale.lifecycle` 1.2), not yet in the WASM layer. `extend` still takes the id | none |
| **8** Calls in `enable` | **there** for WASM plugins as well since layer 0.1.5 (`soulshale.hosting` 1.6) | none |
| **9** Events with raw data | **there** since SDK 2.1.0: `Ctx::publish_raw` and `On::genuine`. `LineEvent` still uses the raw function, with the number of the event it already has | none |

### 13.15 Order of the work

| Package | Holds | Needs |
|---|---|---|
| **AP1**, done | SoulKit and the plugins on SDK 2.0, for beta.39 | |
| **AP2** `soulkit-api`, done | `record!`, refusals, shapes, sections, pages, orders, extensions, both forms of events | AP1 |
| **AP3** `soulkit-server::api`, done | offering, settings `[api]`, orders, finding extensions, the generated reference | AP2 |
| **AP4** Trial, done | `examples/warps` offers two functions, one order and takes an extension; a second example calls them; both as native and WASM, and once from a Java plugin | AP3 |
| **AP5** Publication | `soulkit`, `soulkit-api` and the three crates on crates.io, documentation for authors | the packages of the plugins, gap 2 |

Files: `crates/soulkit-api/`, `crates/soulkit-server/src/api/`, `crates/soulkit/src/config/api.rs`; `examples/{warps,warps-api,tour}`, `scripts/interface.py`.

**Test cases.** The first three rows are covered as far as they need no server, except names that two plugins share, which each plugin tests. The row about the server and the orders and extensions there are in `scripts/interface.py`, which runs all four pairs of builds side by side in a minute and can be repeated with each new Soulshale.

| Where | Cases |
|---|---|
| `soulkit-api` | every record written and read again; a missing, a wrong and an unknown field name themselves; an unknown word becomes `Other`; random and damaged bytes never panic and never reserve more than they have; sections of one, two and 4,096 different states; pages without a gap or a repetition while entries come and go |
| Orders | the same id twice runs once; the end before the call has returned; the end told exactly once when the plugin stops at every step; the 65th open order is refused |
| Extensions | either plugin first; either one reloaded; two with the same name and kind, and with another kind; `describe` that fails, answers nonsense or too much |
| On a server | native calls native, WASM calls native, native calls WASM, Java calls native; without the grant `Denied`; a nested question from a handler; switched off by `api.enabled`; shut out by `api.denied-plugins` |
| Cost | a call with three fields and answer, natively, below 2 µs; the benchmarks of handlers and engine unchanged with an extension registered |

### 13.16 Open assumptions

| Assumption | Confirmed by |
|---|---|
| A section each way costs an edit little in WASM too: 8 KiB more take 1 µs natively and 2 µs between two WASM plugins, but its fields were only measured natively (8 µs) | SE5 |

### 13.17 Versions, and whether a change is saved

Two callers who change the same thing must not overwrite each other unnoticed, and whoever changes something wants to know when it is on the disk. SoulGuard has it since its interface 1.2; every other plugin takes the same form.

| Where | Field | Says |
|---|---|---|
| request that reads | `versions: true` | the answer has versions as well. Without it nothing is computed |
| each thing in an answer | `versions` | fields with the name of a value, `flags.pvp`, and its version |
| each change of a request | `expects` | the same form: the versions the caller has seen. Only for the values it names; a value nobody names is not compared |
| request that changes | `versions: true` | the answer has `regions` (or what the things are called): `name` and `versions` of what was changed, as it is afterwards |
| refusal `conflict` | `conflicts` | for each value `index`, `field`, `value`, `version`, `by`; and `left-out`, how many did not fit |
| function `<things>.saved` | things with `versions`, as the change has answered them | for each one `saved`, `waiting`, `failed` or `different`; `all` and `text` for the whole file |
| event `<plugin>:saved` | `saved`, `text` | the file was written, or could not be |

- **A version is made of the content:** the first 12 bytes of the SHA-256 of the value's CBOR, as 24 hexadecimal digits. A counter would need room for each value, would start anew with each reload and would not see edits of the file by hand. The price: whoever changes a value and back again is not noticed, which does no harm. Callers only compare versions; a plugin with real counters may send those, up to 64 letters.
- **What is not there has the version `none`.** So "I have seen that there is no such flag" can be said as well, and a thing that is gone answers a conflict and not `not-found`.
- **A group of values has a version, too,** such as `flags` for all flags together. Whoever removes a thing names the groups, and is refused if somebody has added a flag they have not seen.
- **Compared under the lock of the change,** with the state before the call, all of them before anything changes. Nothing can slip in between.
- **Who it was** is remembered from the first call on that asks for versions (`Changers`, at most 2,048 changes). Nobody needs to know earlier ones: a conflict is always about something after the version was read. So a server on which nobody asks for versions pays nothing. After a reload `by` can be missing.
- **Whether it is saved is a question with versions, not a number of the change.** A number would mean nothing after a reload or a crash, or would have to be written to the disk itself, which is just what may be full. The content answers in each case: what the file has is saved, whoever has written it. After a crash the answer is `different`, and the caller knows that the change is lost.
- **The event only says when it is worth asking.** It is told by the thread that has written the file, a moment later on the global owner, only while somebody listens, and for a file that cannot be written once and not with each attempt. It names no changes: one file has those of many callers. A plugin that is about to stop writes and tells it in `disable`.
- **Nothing waits for the disk:** the change answers at once as before, and the function compares states in memory.

### 13.18 Pages for a panel

A plugin can show and change its settings and contents in a panel, or let a program do it, with an interface `<its id>:panel`. [panel.md](panel.md) is the agreement, so that it can be followed without SoulKit: version 1.0, which only grows. This is how the library follows it and why it is so.

| Where | What |
|---|---|
| `soulkit_api::panel` | the types of both sides. `Block` and `Shape` are made with builders and keep whatever else was sent; `Reader` asks; `verify` and `verify_page` check a description; `Reader::verify` and `Shape::check_kept` a change; `Owner` is a plugin without a server |
| `soulkit_api::panel::testing` | `Trial`, a panel for tests, against any `Owner` or any function that answers |
| `crates/soulkit-api/recorded/panel` | the interface as a list, and messages of each version, also of a plugin in Java |
| `soulkit_server::panel` | `Panel` ties the pages together, `Settings` makes one of a `Current`, `Table` one of a trait `Objects`; `Pages` offers them and is an `Owner` |

**What the server side does with a change:**

- **All or nothing over several pages:** first every page only looks, so that all mistakes and questions come at once. Those behind learn from `Step::earlier` what those before would make: a rule of the plugin has to ask for it, since only the plugin knows its own state, and changing that before every page has agreed would let players see what is taken back a moment later. Then settings are written, since a disk can fail, then objects change in memory. If one still fails, those before it are taken back; if that is not possible because somebody else was there meanwhile, the answer says that nobody knows.
- **Versions are compared under the lock** that also keeps the change: that of the file for settings, that of the plugin for objects, in `Step::compare`. Whoever forgets it hands out no change. The version of a setting covers the value in force and that of the file, so an edit by hand is not lost either.
- **A secret's version has a key** drawn at each start; a checksum alone would let anybody guess. It is in no answer, not in `before`, and requests are never written into the log, only which values they changed.
- **A shape promises nothing that nobody checks:** `Block::check_own` looks at everything a shape says, also ids, colours, areas, digits behind the point and fields a record does not have. A panel uses `check`, which lets through what a later version may know.
- **"Saved" is a fact:** `Soon::after` gives a `Pass` that is done when a work that began after the change has succeeded. `order` asks it; nobody has to be told. `Soon::hurry` saves at once when a person waits.
- **No tick waits for a disk:** functions run in the background. Called on a tick, a change of settings answers `order` and is done beside it, `check` answers `busy`, and `read` comes from memory.
- **The last 1,024 requests** are remembered, at most 1 MiB, by the plugin that made them. After a restart reading tells.
- **Nothing runs without a reader:** no page is put together (0.95 MB in SoulPlots), no task, no event nobody hears, no note of who changed what before somebody has asked for versions.

**It has to grow without a break,** since plugins of other authors stand on it, also in languages SoulKit does not reach. So the rules stand in the messages, not in our types, and each has a test:

- **Descriptions are open, requests are strict.** A reader passes over what it does not know and hands it on; an owner refuses it, because a part of a request left out does something else than was wanted. Only hints, `_…`, may be passed over.
- **Unknown never means more:** a mark counts as `power`, a condition as not fulfilled, a kind of answer as "nobody knows", somebody as a guest.
- **A new field of a request has an ability,** listed in `ABILITIES`. `Reader` does not send it to an owner that has not named it. `jump-1` is the first one, and shows the way.
- **A part of a value nobody knows goes back as it came.** `Shape::check_kept` compares old and new value. Where a loss could also be a wish, such as one record of a list gone and a new one there without that part, it refuses: rather two saves than a silent loss.
- **`scripts/interface-lock`** compares the list with that of `main` and of the last release: only new lines, a new field of a request only with an ability, nothing new that is always needed. 1.0 had to be the last draft with additions, since whoever reads 1.0 reads 0.2 as well. `Pages::offer` therefore offers both, with the same functions behind them, so that operators can update plugins and panels in any order; from the first SoulKit after 30 June 2027 on only 1.x.
- **The Rust types grow, too:** `#[non_exhaustive]`, builders, methods with defaults.

**A kit that finds nothing proves nothing.** So it is tried against an owner written by hand with 18 mistakes on purpose, each of which it has to find, and against the plugin in Java of panel.md.
