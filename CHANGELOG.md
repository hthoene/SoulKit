# Changelog

Versions follow [SemVer](https://semver.org); below 1.0 a breaking change raises the middle number. [Section 8.3 of the design](docs/architecture.md#83-what-counts-as-breaking) says what counts as breaking.

## 0.12.0

- Built with the SDK 2.4.0 of Soulshale 0.1.0-beta.45, which is the oldest server it works with. The WASM build needs WebAssembly layer 0.1.10, which that server brings along. **Breaking** for plugins that take SoulKit from git: they name the same commit of Soulshale.

## 0.11.0 (2027-01-01)

- **The interface for pages of a panel is version 1.0** and no longer a draft: from now on there are only additions. It is 0.2 with additions, and [docs/panel.md](docs/panel.md) says more exactly what was open, such as how long an answer may take, what a language is called and how words of a plugin's own are told from later ones, which is a point: `shop.sold-out`.
- **`Pages::offer` offers 1.0 and, for older panels, 0.2 as well,** with the same functions, so plugins, SoulPanel and SoulMCP can be updated in any order. The first version after 30 June 2027 offers only 1.x. **Breaking:** it answers `()` and no handle, and `panel::VERSION` is `(1, 0)`. A plugin that calls `panel::offer` itself offers the same once more with `panel::DRAFT`, or SoulPanel 0.1 and SoulMCP up to 0.4 no longer see its pages.
- **`panel::readable`** says which of the versions a plugin offers of its pages can be read, 0.2 and every 1.x, and which one to look for. A program that reads pages should use it in place of `panel::VERSION`, or it will miss every plugin on another version. `panel::patience` says how long it waits for an answer.
- **A new password or another secret that counts only after a restart** says so on a page; until now it looked as if it counted at once. `Stamped::set_stored`, `set-stored` in the interface, says besides whether the file has one, so a page no longer has to say "not set" of a secret that was just saved.
- **Private and not to be changed:** a block with the mark `Private` and `needs_to_change(panel::NOBODY)` is shown as private and refused like a locked one.
- **`Trial::on_server` leaves secrets alone.** It replaced each with a random one. `Trial::secrets(true)` asks for that, `secrets(false)` spares them also with `Trial::with`. One that was missing is taken away again, values edited by hand or left behind by a mistake are put back, and a second trial on a running plugin no longer gets the answers of the first.
- `Trial::write_down` keeps the messages between the test kit and a plugin as files.
- A page asked for with a long language tag, such as one with a script and a variant, is in that language and no longer in English.
- **No more warning "was called again while in a call"** when a plugin with `soulkit-protect-server` spawns a being, opens a menu, does damage or puts somebody on a vehicle itself. As before, its own rules are not asked for that, and what other plugins do is. `Handlers` in the reference of the crate has the rule.

## 0.10.0 (2026-12-31)

- Built with the SDK of Soulshale 0.1.0-beta.42, 2.3.0 on crates.io, which is the oldest server it works with. The WASM build needs WebAssembly layer 0.1.7, which that server brings along.
- **Large explosions take less time** in plugins with `soulkit-protect-server`: it reads the blocks of one in a single call.
- **`Till` forgets a payment as soon as the plugin with the money tells that it is saved** (`event::EconomyPaymentsSaved`, `soulshale.events` 1.106), instead of asking every 15 seconds. A plugin that does not tell is asked every 5 minutes. Plugins that call `Till::load` change nothing; one that only uses `Till::pay` and `begin` should call it now. Whoever uses `price::Ledger` without it can call the new `Ledger::saved` and `Ledger::strike`.

## 0.9.1 (2026-12-28)

- **On crates.io:** `soulkit`, `soulkit-server` and `soulkit-api`. A plugin names `soulkit = "0.9"` in place of the git address, in all its lines at once: crates from git and from crates.io do not fit together.
- **Fixed: a payment that a crash had undone was not made again** if the server was killed once more before that, so somebody kept what they had not paid for. This and the next one only happened with a plugin that takes payments with numbers.
- **Fixed: money that could not be put right at the start was forgotten,** if the plugin with the money refused just then. Now it is tried again at each start until it works.

## 0.9.0 (2026-12-28)

- **`Trial::on_server("shop")`** plays the panel of the test kit for a plugin on a running server, also for one in the sandbox (`soulkit_api::panel::testing`, feature `testing`).
- **Pages of a panel take next to no memory until a panel asks:** what a page says of itself is put together at the first question, no longer in `load`, 0.95 MB in SoulPlots. The first question takes a few milliseconds longer. A plugin changes nothing. The function given to `Table::object` first runs at that question, away from `load` and on any thread, and a mistake in a page shows up in the test of the pages or when somebody opens it, not at the start: [what such a test looks like](docs/panel.md#in-rust). What `Tools` says of its functions is kept in a compact form until somebody asks.
- Built with the SDK 2.2.0 of Soulshale 0.1.0-beta.41, which is the oldest server it works with. The WASM build needs WebAssembly layer 0.1.6, which that server brings along.
- **One permission that brings many:** `PermissionSets` keeps what a set brings granted to whoever has its permission, in one world only if the permission plugin says so. What an operator denies stays denied. Players without a set cost next to nothing.
- **Selectors with conditions:** `Caller::select` gives the players a selector such as `@a[distance=..5]` stands for, for commands that read their line themselves. In tests `Somebody::selectors` says whom. It needs Soulshale's `soulshale.commands` 1.18; before, and in the background, the answer is `NoSelection::NotHere`.
- **Rights that an admin has to grant the WASM build:** `grants::has` says whether the plugin has one, `grants::tell_missing` names on the console what does not work without it. Name such rights under `[optional-permissions]` in `package/wasm-plugin.toml`, and the plugin runs without them. The native build has them all and pays nothing.
- `target::plugins_folder` finds the folders of other plugins, for taking over their files: in the WASM build `/plugins`, with the grant `files.read.<folder>`.
- **Date and time of day as the server has them:** `clock::moment` and `clock::offset` ask the server, whose time zone the sandbox does not know. `soulkit::moment::Moment` is a time as year, month, day and so on.
- **Breaking:** new `Action::SwapDisc` for a jukebox that swaps its disc with the chest above it, and `Machine::Jukebox`. Every policy has to answer the action; permitting it always is what happened before. `soulkit-protect-server` needs `soulshale.events` 1.102 for it, and never takes a jukebox for a hopper.
- **RCON reads all answers of commands,** also those that come after the handler has returned, such as from `Outcome::later`. The client waits for them at most 5 seconds. A plugin changes nothing; one that hands on who has typed a command takes the new `Kit::by_source`, and one that implements `Runs` itself answers with the new `Source::reply`. **Breaking:** `Source` and `Who` are no longer `Copy`, and `Who::source` gives a reference.
- **`Till` pays with numbers** where the plugin with the money takes them: each payment is made at most once, and after a crash that plugin says what became of it, instead of a guess from the balance. The calls of `Till` stay as they are; `Till::pending` is complete two ticks after `enable`. What is in a player's data is saved at once with `Player::save_soon`, no longer looked for every 15 seconds. [Section 6.1 of the design](docs/architecture.md#61-prices) has the rules, and what a plugin does. With any other plugin that keeps money everything is as before. **Breaking, only for those who use `price::Ledger` without `Till`:** `resolve` answers with `Resolved`, `Bank` has three new functions with a default, and `Ledger::look` forgets what the economy has saved.
- **Commands only for whoever sits at the console:** `Caller::attended` and `Source::attended` say whether a line was typed there. RCON, scheduled tasks, functions and other plugins run as the console too, and are not it. It needs Soulshale's `soulshale.commands` 1.17; before, the answer is `None`. In tests `Somebody::attended` sets it.
- **Pages of a panel in several languages:** a page answers in the language of the hint `_language`. `Pages::check_texts` in a test writes what the pages say of themselves into `lang/pages/en_us.json`, translations stand beside it, and the code stays as it is. `Texts::for_panel` does it for refusals, questions and results; plugins hand it to `Panel::words` in place of `plain`, and `panel::told` gives a message in the language of whoever asks. `Texts::spoken_in` writes a message in a language named by hand, for whoever reads it outside of the game. The refusals of SoulKit itself are messages under `common.panel.`, `Wrong::message` and `Block::check_file` give them. [How](docs/panel.md#in-rust), and [what the interface says of it](docs/panel.md#languages).

## 0.8.0 (2026-12-27)

- **Lengths of time such as `3d12h`, the same everywhere:** `kind::Span` for arguments, with the units as suggestions, `config::Span` for settings (on a page of a panel without the quotes of the file), and `soulkit::span::read` for texts inside other values. Units are `s`, `m`, `h`, `d`, `w` and `y`. A number without a unit is refused, and so are months, with what to type instead. This is a draft and may still change. A plugin that does not use it pays nothing. `examples/dice` and `examples/warps` use it.
- **A command for everybody:** `Command::for_everybody` gives its permission to all players by default, so the line `load.permission(…, PermissionDefault::True)` is no longer needed. Without it a command stays for operators. Help and reference show it, and `testing::check_commands` finds commands with the same permission that differ in it; such a permission stays with operators.
- **`record!` makes a type with serde's derives a `Record`:** `record!(Score);`, for a file people read `record!(Places; lines);`, and with `old("name")` the fields of earlier versions. A plugin that only saves needs `serde_json` no longer. A `Record` written by hand works as before.
- `config::Whole` in `arguments!` and `kind::Whole` in `settings!`: the compiler now says which of the two belongs there. The same holds for the other rules and types of arguments.
- **One small file of the plugin's own:** `soulkit_server::PluginData` keeps what belongs to no player, such as all warps, as `PlayerData` does for each player. `get` and `change` never wait for the disk, `change_now` answers once the change is on it, `finish` saves the rest. A crash leaves the old file or the new one, a damaged one is put aside, an unreadable one is never written over, fields of a later version stay, and an edit by hand waits for `reload`. `soulkit::records::OneRecord` is the part without a server. At rest there is no task, and the memory is that of the data. This is a draft and may still change. `examples/warps` uses it.
- `files::Kept::is_edited` says whether somebody has edited a file since.
- `Record`: a field that has a new name, and whose old one is still read, no longer makes the file unreadable the next time.
- `Rest::add_to` writes in lines what it was given in lines.
- **A guide for new plugins:** [docs/guide.md](docs/guide.md) goes from an empty folder to a published plugin, with a cooldown as a recipe. `examples/start` is the template it begins with, for `soulshale-wasm new --template`, and `examples/dice` the plugin it ends with.
- `examples/warps` takes players to a warp with `Travel`: the chunks are loaded first, and somebody who has to wait has to stand still.
- `testing::check_commands` allows `_` in permissions, as ids of plugins do.
- **Languages:** players read numbers, plural forms and names of items as their language has them. [Section 5.1 of the design](docs/architecture.md#51-languages) says how.
  - `Message::count` gives a text the form its language has for the number, from the keys `…_one`, `…_other` and so on, and writes `1,204` or `1.204`. `Message::decimal` does the latter for other numbers. New module `soulkit::language` with the rules.
  - `Message::span` shows a length of time, `3 d 4 h`, `Message::ago` how long something is past, and `Message::item` the name of a block or an item.
  - `Texts::rendered` gives a finished text for names and descriptions of items, which the server does not translate.
  - `lang/<language>.json` of a package has the same colours and commands to click as English. Until now only the texts an operator had changed did.
  - `testing::check_languages` checks all translations of a plugin.
  - [docs/translating.md](docs/translating.md) says how to add a language to a server. The library itself speaks English.
  - Texts of an operator go on counting when a text gets forms. Those that cannot be filled in are named, and the original holds.
  - `Till::shown` names items in the player's language.
- **New setting `default-language` in `message_settings!`:** what players read whose own language has no texts. A plugin hands it to `Texts::use_default_language` where it calls `Texts::use_name`, and its reference has to be written again. A plugin that does without `Kit` calls `Texts::load`, for which its `Texts` are in an `Arc`.
  Players with any kind of English, `en_gb` as well as `en_us`, read the English texts whatever it is.
- An operator's text that was in use and then taken back no longer leaves its colours behind.
- New module `soulkit_server::normal`: `Normal` sets the game mode a player has normally and whether they can fly, for a plugin that says so for whole worlds. Where a region or plot of another plugin has set its own, that stays, and the player gets the normal one on leaving. Whoever loses their flight in the air lands softly.
- `Word::FlightBase` tells plugins with places whether a player flies normally, as `Word::ModeBase` does for the game mode. Plugins built with an earlier version do not know it: they give back what the player had when they came.
- `GameMode` has moved from `soulkit-protect` to `soulkit::game_mode`, with its number and whether everybody flies in it. The old name stays.
- **One question instead of two:** `panel::Block::asks` for a button that always asks by itself before it does anything, so that a panel does not ask as well. In the agreement `<plugin>:panel` that is the optional `asks` of a `button`.
- **Work says whether it can be stopped:** `panel::Progress::can_stop`, for a panel that offers "stop" only where it helps. In the agreement `<plugin>:panel` that is the optional `cancel` in the answer of `order`. **The default of this draft has changed:** without the field the work cannot be stopped, where a panel used to offer it, so a plugin whose work heeds `Order::cancel` has to say `can_stop(true)`.
- Whom `panel::Objects::may_see` keeps from a page reads that the plugin has permissions of its own for it.
- **Buttons for several chosen objects of a table:** `panel::Table::for_chosen` adds one, pressed once for all of them. `Picked` hands out those that are as they were seen, and the answer says what has become of each. In the agreement `<plugin>:panel` that is `chosen` of a `table`, `objects` of `do` and of its answer, with the ability `chosen-1`.
- `Table::does` also carries out buttons beside the table, which have no object, such as one that makes something with its own fields and goes on for longer.
- **Values that are worked out of others,** also of what somebody has typed and not saved: `Table::computed` and `Settings::computed`. In the agreement that is `with` of a block with a value and of `read`, with the ability `unsaved-1`. `Block::sized` gives a hint how much room a value needs.
- **Files on the pages of a panel:** a page takes files with a block `import` and gives some with `export`, piece by piece, with a preview that somebody has to agree to before anything changes. `soulkit_server::panel` has `Import`, `Export` and `Plan` for `Settings` and `Table`, `Bounds` for whatever unpacks, `plain_name`, and `Files` for a plugin that answers by hand. The agreement `<plugin>:panel` grows by the functions `import` and `export` and the field `file` of `do`, all with the ability `file-1`; a plugin without files stays as it is. `Trial` tries the blocks for files as well. `PageInfo::settings` says that the objects of a page are settings too, as those of `Sections` are.
- **Sections with names an admin chooses can be made and removed by a program,** and so on a page: `soulkit_server::panel::Sections` offers those of a `Named` as objects, with "taken from above" for what a section does not say itself. `Named::set`, `unset` and `remove` change single settings by their keys, and `config::change` takes out of a file what a section no longer says, with the comment the plugin has written above it; everything else stays byte for byte. `Named::own` answers what a section says itself, `Current::plan` changes settings after a look at the file under its lock. `Named::read_beside` is for a section written by hand with a fixed name among the free ones.
- **Buttons on the page of an object, and work that goes on:** `Table::does` carries out a button that stands among the blocks of an object. It is told who asks, runs beside the tick, and can answer `Did::Begun` for work that takes longer; `Panel::works` then says how far that is, also after a crash.
- `panel::Settings::check` refuses settings that hold only together with other files, before anything is written, and `config::changed_text` says what `change` would make of a text.
- `panel::Objects::may_read` hides single objects from somebody, and `Ask::who` says to `list` who asks.
- `then` and `words` belong to the `Panel` and hold for all its pages with settings. The page `Settings` no longer shows the sections of a `Named`, and `Settings::group` puts sections under a common title. A value of an object that counts only after a restart says so.
- **Calls of agents can be bound:** `Tool::heeds` says that a function keeps to the rights of a player for whom the agent asks, to an area, or to a number of blocks, and `Caller::player`, `Caller::area` and `Caller::blocks` say them. A function that does not heed a bound refuses such a call by itself, also one of a later version, which stands in `_by.bounds`; other unknown fields of `_by` are ignored. `Progress::blocks` tells how many blocks have changed. The agreement `<plugin>:tools` is version 1.4 with this. **Breaking for whoever makes a `By`:** begin with `By::agent`; `Caller` cannot be compared any more.
- **Plugins can offer agents more than functions:** `Tools::resource` adds something to read by an address, `Tools::prompt` a ready-made task with blanks, and `Tools::events` kinds of events that agents can wait for. A `Feed` takes the events and keeps them only while somebody follows. Resources and events lean on a function that reads, whose right counts for them. `tools::news_later` asks a plugin for its events. The agreement `<plugin>:tools` is version 1.3 with this; functions can no longer be called `happened`.
- **Functions for agents can say which field names a world:** `tools::WorldName` in what a function takes, `Schema::worlds` for the reader, who can check it against the worlds an agent may touch. The agreement `<plugin>:tools` is version 1.2 with this.
- **Pages for a panel, as a draft:** [docs/panel.md](docs/panel.md) holds the agreement `<plugin>:panel`, version 0.2, by which a plugin in any language shows and changes its settings and contents in a panel. New module `soulkit_api::panel`: descriptions made with builders (`Block`, `Shape`, `PageInfo`), requests and answers, `Reader` for whoever asks, and `testing::Trial`, a panel for tests that finds what does not keep to the agreement. `scripts/interface-lock` lets the interface only grow.
- New module `soulkit_server::panel`: `Panel` offers these pages. `Settings` makes one of a `Current` without another line, `Table` one of a trait `Objects`, with search, order, filters, versions, several pages in one change, and "saved" only once it is on the disk. `examples/warps` has both. `Table::object` takes a page made by hand, with sections and values that are only known while the plugin runs, `Ask::find_by` searches tens of thousands, `Step::who` says who asks, and `Objects::unsaved` tells that a change did not get into the file.
- **Settings that fall back on others,** such as those of one world over those of the server: `config::Own` is what a file with only the differences says itself. `Own::change` brings settings into it and takes them out again, with their comments, and leaves a file alone that somebody has edited meanwhile. `Current::reload_with` reads the main file together with such files, all or none. `panel::OwnValues` makes objects of a page from them, and `Objects::beside` says what comes from above and what of an edited file does not count yet.
- `panel::Making` says what the name of a new object may be, `Objects::name_new` completes it, and `Ask::find_with` searches in the plugin's own way. `Objects::touches_files` is for objects that are files; `Objects::saving` answers `None` if each change is on the disk at once. The block property `above-title` names what a value falls back on.
- **An order people give:** `Table::order` says that objects can be moved, by a number and if wanted within another value, and `Ask::find` lists by it. The rows of such a table hold both values, also if they are no columns. A list can be sorted by several values: `List::sort` is a list. A value that is a list itself, such as owners, is sorted by its entries.
- **Each page of a request sees the changes before it:** `Step::earlier` and `Step::earlier_settings`, for rules such as "this category exists". `Step::refuse_whole` refuses an object as a whole.
- **All a shape says is checked,** also `decimals`, ids, colours, areas and unknown fields of a record: `Shape::check_own`. A wrong value from an old version is a conflict. `Shape::markup` says how colours are written in a text; settings have the rule `MiniText` for that.
- The kit also finds a wrong value that hides a conflict, lists that ignore the order of a table, and reads again after an edit by hand.
- `docs/panel.md` says which refusal belongs to which case and how to try a plugin on a server. Its example in Java has a page with contents as well.
- `files::Kept` reads and writes a file that somebody may edit, too, and never writes over an edit.
- `Soon::after` answers a `Pass` that says when everything until now is written, and `Soon::hurry` writes at once. `Soon::finish` tries again after what was asked for while it waited.
- `config::Plain` is the value of a setting without its rule, read from TOML and written as such. `Part::key` is public, and `Current::settings_in_memory` lists the settings without touching the file.
- `Current::apply` changes settings by their keys, all or none, with a check under the lock that sees them as they are in force and in the file; `try_apply` only says what would happen, and `Current::settings` lists them all.
- `Reason` has the words `not-understood`, `invalid`, `busy` and `not-saved`, and a `Version` up to 64 letters instead of 32.
- `config::Shape` and `Marks` are made with functions, `Shape::whole(1, 9)` and `Marks::of(…).unit(…)`, and read with `..`, so that later versions can say more in them.
- **Settings describe themselves,** so that a program can make a page from them. `Rule::shape` says what a rule allows (`Shape`: range, words, length, list, table and more), and every `Entry` of `Section::parts` has it. A plugin's own rule without `shape` counts as a text that only its `read` can check; one that wraps another rule passes on that one's shape.
- Behind a rule in `settings!` can stand marks: `=> Whole(-1, 9); restart unit "MB" none(-1) title "Most memory" mark(careful)`, and `reload` and `secret`. The file says above a setting when it counts, and the generated reference shows that, unit and "none". Without marks nothing changes. The settings every plugin shares, `[api]`, `[colors]`, `[messages]` and the defaults of commands, have theirs.
- `Current` keeps the value of a setting marked `restart` as it was at the start: `get` has what is in force, `stored` what the file has, `waiting` what differs, and `reload` names it in a notice. `Current::compare` also finds what somebody has written into the file since it was last read.
- A setting marked `secret` stands only in the file. Mistakes in it are told without its rule's words, and `Entry::shown`, comparison, report, reference and `{:?}` of settings and entries say at most whether there is one. For the file `Entry::value` has it as before.
- `check_settings` also tries the edges of every shape, so it finds an own rule whose `shape` and `read` differ. A rule may take other forms of a value, such as `5` for `"5"`, if it writes them as its shape says.
- Journeys take fewer ticks: one to the spawn of a loaded world whose chunks are there is over in two instead of five, if whoever is asked last goes on at once.
- `Travel::stop` ends the journey of a player from outside, such as when the world they go to is about to be unloaded. It lets go of the chunks, which would keep the world loaded.
- Built with the SDK 2.1.0 of Soulshale 0.1.0-beta.40, which is the oldest server it works with. The WASM build needs WebAssembly layer 0.1.5, which that server brings along.
- Wind asks for each candle it puts out on its own, with `Action::Explode` as before and the candle in `Case::what`. A policy that does not look at it answers as before. `Catalog::is_candle` tells candles.
- Whoever may not ride on is not put down beyond the border in a WASM build either: the server sets riders down beside their vehicle at once, without telling the plugin whose call it was.
- The effects somebody has are read with the call for them (`soulshale.entities` 1.34) and no longer out of the data of the whole player.
- **Changes through an interface no longer overwrite each other unnoticed:** new module `soulkit_api::versions`. `Version` is made of the content of a value (`soulkit_server::api::version`), a change can say which ones its caller has seen, and `Conflicts` makes the refusal `conflict`, which names each value, what it is now, its version and who has changed it. `Refused::conflicts` reads it. `soulkit_server::api::Changers` remembers who has changed what, from the moment somebody asks for versions.
- `Stored` says whether values are on the disk, wait for it, could not be written or do not count any more. `Tell::while_heard` tells an event with fields only while somebody listens. Both plugins that save soon after a change use them the same way; [section 13.17 of the design](docs/architecture.md#1317-versions-and-whether-a-change-is-saved) has the form.
- `soulkit_web::trusting` makes the TLS of connections that fetch no file, such as a WebSocket, with the same authorities.
- `soulkit-server` brings the crate `sha2` along, `soulkit-api` does not.
- Behind an optional argument that stands before several required ones, such as `[world] <action> <property>`, suggestions are those of the next one instead of the one after it.
- Flags can have a word, with a letter or without: `LongSwitch` for `--raw`, `LongSetting` for `--page <page>`, `LongEither` for `--seed [seed]`, whose value may be left out. Suggestions, usage, help and reference show the word. In commands without such flags `--word` stays a text.
- **Breaking for whoever reads descriptions of commands:** the flags of `Role` are a `Flag` with word and letter instead of a letter, `Role::flag` replaces `Role::letter`, and `Command::flag_help` takes a `Flag`.
- An event with lines of `key=value` can be told with fields as well, under a second name, so that plugins in Java and other languages hear it: `Event::and_fields` gives the name, `soulkit_server::api::BothForms` tells both, `Kit::asks` does it for what commands ask other plugins. The reference describes the one with fields.
- `Event` is `Copy`, and `Event::read` reads the lines of one.
- New shared file `scripts/java.py`: the Open Bukkit Layer and the jar of an example in Java, for trials on real servers. `scripts/interface.py` needs only `JAVA_HOME` for its plugin in Java now.
- New module `soulkit::map_color`: what the numbers look like that blocks have on maps.
- A `config.toml` without `config-version` gets it at the start if the plugin has tables behind `renewed`. Colours the plugin has added itself are no longer called defaults of an earlier version. Such a file counts as older only if it names a setting that is gone, and its former defaults are then exchanged once, as in a file with a version. What an admin has set stays.
- **Breaking for whoever calls functions for agents:** `tools::Answer` has a third case, `Order`: the work goes on after the answer. `Tools::orders` and `Instead::Order` offer such work, `tools::follow_later` asks how far it is or stops it. The agreement `<plugin>:tools` is version 1.1 with this; functions and their answers can no longer have the name `order`.
- A question can want a number of three digits that it shows: `Question::numbered`, with `Command::confirm_number` as the command that agrees. `Question::only` with `confirm::Whom` says which senders are asked at all.
- **Breaking for whoever does without `Kit`:** `Outcome::Confirm` holds the number the sender has typed, `Waiting::take` takes it and answers with what they are told, and `Asked::drawn` gives a question its number before it is shown.
- `Wake`, handlers that rest while nobody needs them, has moved from `soulkit-protect-server` to `soulkit-server`, for plugins that protect nothing. The old names stay.
- New module `soulkit::price`: `Price` in items or money, and `Ledger`, which writes payments down before money moves, so that nobody pays twice or for nothing when the server is killed at any moment. `soulkit_server::Till` takes prices from players and gives back what comes to nothing, also after a crash. What it cannot decide is named on the console and kept in `payments-open.log`.
- `State`, a state that is read without a lock and replaced as a whole, has moved from `soulkit-protect` to `soulkit` with the feature `state`, for plugins that protect nothing. The old names stay.
- `Kit::also` gives a first word further names an admin has chosen, and `command::spec::name_also` does it without `Kit`.
- New module `soulkit::folders`, with the feature `folders`, for whole folders of any size: `Work` copies, measures and deletes them piece by piece, so that the caller sets the speed, shows progress and can stop at any time; `rename`, `flush_rename` and `write` keep what they have done after a loss of power; `can_rename` tells whether two places lie on the same disk. Links are never followed. Where the disk can share content between files, a copy writes nothing. The feature brings the crate `rustix` along on Linux and macOS.
- `testing::Tree` keeps folders in memory for tests of such work. It can be cut off at any change, `cut_everywhere` does so at each, and it knows what a killed program or a loss of power leaves behind.
- New module `soulkit_server::travel`: `Travel` takes a player somewhere, and no tick waits for a chunk. The chunks are requested, a place is looked for in memory, and the player goes on playing until the step. A journey ends once, and `Journey::then` is told how: arrived, too long, replaced by another one, gone and more. `Journey::first` waits for something before it, such as a world that is loaded, and `Journey::last` right before the step, such as for a price. `Journey::facing` says where they look on arrival, and `Journey::over` sends them over in a way of the plugin's own, such as with what they ride.
- New module `soulkit::place`: the nearest place somebody can arrive at, with room for the body and something to stand on. The blocks come from a trait, so it is tested without a server; `travel::Land` reads those of a world.
- New crate `soulkit-web`, for native builds: `Client` fetches a file from the web and sends one there, over https only, within a size and a time, and never to an address that is not public, also behind a redirect. `Address` reads what somebody has typed, and `Stop` ends a transfer at once.
- `soulkit_server::worlds::identity` is the UUID in the folder of a loaded world. Data of a world that are kept under its name can tell by it whether the world is still the same one.
- `scripts/check.sh` checks the types of what is shipped for Windows, so a change that no longer builds there fails before it lands and not in the release build. `scripts/windows.sh` is a new shared file, which `scripts/release.sh` uses too; a plugin takes both over and adds the step to its `check.sh`.

## 0.7.0 (2026-12-25)

- **One look for the messages of all plugins,** described in [docs/chat-design.md](docs/chat-design.md). `Texts::send` puts the name in front of the first line and indents the others. The palette has the design's colours, pages end with `‹ previous page · next page ›`, and the answer to a mistake marks the faulty word. `Kit::named` or `Texts::use_name` gives the name; without them the plugin's id stands there.
- **Breaking:** `Tone::Neutral`, `Label` and `Done` are gone, take `Plain`. So are `Place` and `Saved` (an argument is a value by itself, or take `Value`) and `Alert` (take `Error`). `Tone::Line` colours what separates parts; there are no more lines beside headings.
- **Breaking:** an argument without a tone is white in a grey text. A whole sentence as an argument needs `Tone::Quiet`. Of a `Tone::Error` only the first sentence is red.
- **Breaking:** `Texts::use_prefix` is `use_name`, which takes a text. The texts `common.page` and `common.help.line` are gone.
- Backticks in a language file mark what can be typed: gold, and a click puts a command into the chat field. ` · ` in one has the colour of separators. `Message::typed`, `dotted` and `listed` do the same in code. The command that agrees to a question goes into the chat field instead of running at once.
- `color_settings!` and `message_settings!` declare the settings of the look, the same in every plugin; `config::Colors` is ready to use.
- `renewed` behind `settings!` exchanges a table whose defaults or names have changed in the file of an earlier version, once. What an admin has set stays, and the file as it was is kept beside it.
- The scripts take a plugin without `package/wasm-plugin.toml`: one that needs what the sandbox does not offer, and so is built natively only.
- New module `soulkit_api::tools`: a plugin offers functions to AI agents and other programs, each with a text, a class (read, change, danger) and a JSON Schema that comes from `record!`. What changes something is always restricted. [docs/tools.md](docs/tools.md) holds the agreement `<plugin>:tools`, which works without SoulKit and in any language.
- `Value::schema` gives the JSON Schema of a value. Types with their own `impl Value` count as anything until they have one.
- `Called::function` is no longer `'static`.

## 0.6.2 (2026-12-25)

- `scripts/release.sh` links for macOS again when a crate needs `libc`, which asks for iconv. With 0.6.1 such a plugin found CoreFoundation, but no longer iconv.

## 0.6.1 (2026-12-25)

- `scripts/release.sh` links crates that call CoreFoundation, such as `chrono` with `clock`, for macOS too, without Apple's SDK. A plugin that needs more of a framework names the calls there.

## 0.6.0 (2026-12-25)

- Built with the SDK of a commit after Soulshale 0.1.0-beta.39 (`soulshale.events` 1.83, `soulshale.players` 1.31), which needs a server of the same state, and with the WebAssembly guest of that time: the WASM build needs a layer after 0.1.4.
- **Breaking:** new `Action::CarryItem` for copper golems at containers and `Action::JumpEgg` for a dragon egg that jumps. Every policy has to answer them; permitting them always is what happened before. `Held::Cushion` is gone: a cushion is asked for with `ENTITY_PLACE`, as `Action::PlaceThing`.
- `soulkit-protect-server` asks for riders of every mount and for all players on it: `VEHICLE_STEER` before a step that is steered, `PLAYERS_CARRIED` after one of a minecart or a drifting boat, which is undone. Whoever is refused gets off, unless there are more than three blocks of air below. `movement::Topic::Steer` rests as long as nobody asks about steps, and `VEHICLE_MOVE` has no handler any more.
- The push of explosions and maces is asked like the harm they do, and so is lightning from a trident that transforms a being. **Breaking:** what a policy may answer differently has actions of its own: `Action::PushByBlast` for players an explosion does not hurt (in creative mode, or with wind), `Action::BlowUpPlayer` instead of `HurtPlayer` for explosions other than wind, and `Action::PushWithMace`, which says whether a mace pushes only whom one may hurt.
- **Breaking:** new `Blast::Gust` for wind that comes from no wind charge, such as that of a mace with the enchantment "wind burst". What it hurts counts as `Blast::Other`.
- A player's spear is asked at each target before it hits, with `PLAYER_ATTACK_ENTITY` (`soulshale.events` 1.79): it pushes and unseats also whom it does not hurt. The damage that follows is not asked about again. `handler::is_stab` tells such an attack, for a plugin's own handlers. A WASM build that keeps `ENTITY_DAMAGE` refused after a crash names `PLAYER_ATTACK_ENTITY` in `cancel-on-crash`, too.
- The contract answers what other plugins name in their questions (`soulshale.services` 1.3): the contents of containers apart from doors, buttons and levers, and animals, monsters, villagers, players, vehicles, frames and armour stands apart, by the same rules as for events. Policies get it without a change. `Catalog::used` and `Kind::used` say what using something is when nobody knows what is in the hand.
- TNT, projectiles and lightning say themselves who is behind them, also through chains of TNT and inside sulfur cubes. A creeper belongs to who lit it, except where it hurts players.
- A dispenser asks for what the component `dispense_behavior` of its item does. Fire and wind charges, which start in the middle of the block in front of a dispenser, count as coming from it.
- Melons and pumpkins name their stem as the source of `Action::GrowCrop`, and an own fire in a cauldron names who burnt.
- `soulkit-protect-server` leaves the exit portal of the End alone, which comes with the event of nether portals now.
- New module `soulkit::report` for a file an admin can hand to whoever helps: versions, plugins and the settings that differ from the defaults, without names, addresses and paths. `soulkit_server::who::about_server` knows the server for it.
- `soulkit_server::trouble` keeps the last kinds of errors for such a report. The library notes its own there, and `trouble::note` those of a plugin.
- `files::time_name` makes a time part of the name of a file: `20260131-235959`.
- `soulkit_server::api::LineEvent` tells events with lines of `key=value` in the plugin's own name, at once or a moment later, and says whether somebody hears them.
- **Breaking:** `Event::listen` of `soulkit-api` hears events with lines only from the plugin whose id their name begins with. Before, any plugin could fire them.
- What a command asks other plugins with an event of its own plugin (`is_refused`) is published in the plugin's name, too.
- `worlds::find` with the id of a world takes 0.1 µs instead of 7: it no longer asks the server for everything about the world it has found. Functions for other plugins look up a world in each call.
- A group can have one command without a name, which gets each line that begins with no name of the others: for names that only the running server knows, such as those other plugins add. `Runs::suggest_in` has to be there for its suggestions.
- `Offer::in_background` of `soulkit-api` answers `call_later` in the background, so that functions that take their time hold up no tick.
- `config::change` reads the file it has written once instead of once for each changed setting: setting up something in a file with many tables takes less than half the time.
- `testing::check_commands` no longer takes the names of functions for other plugins, such as `Function::open("region.get", …)`, for keys of missing texts.

## 0.5.1 (2026-12-24)

- `Background::work_here` runs a waiting job on the calling thread, also in the native build. **A plugin whose `disable` waits for jobs of `Background` has to call it there:** Soulshale starts no task of a plugin that is being switched off, so no worker comes for them any more. `help` stays as it is.
- `worlds::find` asks the server for one world instead of all of them if it gets the id of a world.

- New crate `soulkit-api`: functions, events and orders between plugins as types that both sides share. `record!` describes a request or an answer once; unknown fields in a request are refused by name.
- `soulkit_server::api` offers such functions. `Gate` heeds the settings, `Orders` runs each order once and tells its end once, `Extensions` finds what other plugins add, whichever starts first or is reloaded.
- `examples/warps` offers functions, orders and an extension, and the new `examples/tour` uses them. `scripts/interface.py` tries both, native and WASM, and a plugin in Java on real servers.
- `scripts/lint.py` and `scripts/project.py` are shared files and have changed: Java code is allowed in `examples/<name>/java`, and the variable `PLUGIN` names the plugin to build.
- `api_settings!` declares the settings `[api]` (switched off, plugins shut out, open orders, changes in the log), with more of the plugin's own; `config::Api` is ready to use.
- `testing::Reference::plain` starts a reference without language files, and `text` adds Markdown.
- `scripts/release.sh`: the libraries for macOS no longer name the folder they were built in.

## 0.5.0 (2026-12-24)

- **Breaking:** built with Soulshale's SDK 2.0. Raw functions with pointers are `unsafe` there; [its notes](https://github.com/hthoene/soulshale/blob/dev/docs/plugins-sdk-2.md) name the safe calls. Needs Soulshale 0.1.0-beta.39 or newer; beta.38 is too old. The WASM build needs WebAssembly layer 0.1.4, which beta.39 brings along.
- **Breaking:** `soulkit-protect-server` refuses only the block of a right click (`refuse_block`), no longer the whole event, so a player at a strange chest can go on eating. The event is not cancelled then: a plugin's own handlers of `PlayerInteract` ask `refuses_block()` where they relied on not being called. `refuse::by` prevents something without cancelling its event.
- **Breaking:** `Kit::enable` and `Names::keep_ours` are gone, without a replacement: the server says now which names another plugin has, so no plugin has to find that out when it starts.
- `settings!` takes `gone { "key" => "Why." }` for settings and sections a plugin no longer has. A file that still has them gets a notice and holds up neither start nor reload. `Current::reload` and `config::reloaded` count only what is wrong; a plugin that reads its settings itself asks `Problem::is_notice` before it keeps the old ones.
- `soulkit-protect-server` answers for whole boxes (`may_area`), which world editors ask before edits of any size. By default each block gets the answer it gets by hand; `Answers::edit` lets a plugin answer a box at once and refuse tools what it permits with hands.
- `soulkit-protect-server`: a drop that is refused falls if the player has no room for it. Newer versions of Soulshale delete such a stack, and refuse what is left over when a menu closes the same way. `soulkit_server::drops::refuse` does it for a plugin's own handlers.
- **Breaking:** `soulkit-protect-server` decides trees, huge mushrooms and bone meal block by block (`GROWTH_BLOCKS`): what may not grow at a border is left out, and the rest grows. Before, nothing grew where something could have reached over. Half a tall plant never grows, and if nothing may, a player keeps the bone meal. `Topic::GrowTree` is `Topic::Growth` now; `ask::whole`, `refuse::whole`, `Reach` and the catalog's `tree`, `fertile` and `is_same_sapling` are gone, because the server names the blocks.
- `soulkit-protect-server`: `refuse::each` asks `Protects::overrule` about all places that stay, so a permission for one of them no longer opens the others.
- `soulkit-protect-server`: what spreads, burns or is lit by a block names that block as the place it comes from (`Case::from`), so that a plugin can keep grass, sculk, fire and lava on their side of a border. Pulled blocks of sticky pistons are asked like pushed ones.
- `soulkit-protect-server`: between two hoppers only the one that moves the item is asked. Before, it was refused only if neither of them may.
- `soulkit-protect-server`: each fire an explosion lights is asked on its own. Before, it lit none at all as soon as one block stayed.
- `soulkit-protect-server`: the blocks an ender dragon flies through are asked, also those further away than one block from its middle, as `Action::Explode(Blast::Dragon)`.
- In WASM a falling block that came through a portal no longer counts by the coordinates of the world it comes from. Needs Soulshale-WASM 0.1.4.
- `Names::change` gives a plugin other first words while the server runs, for example when a setting turns aliases off.
- Suggestions from the command tree, which the WASM build and the console use, replace only the word they belong to and are found off the tick.
- `soulkit-protect-server`: a piston that draws back is also asked for the place of its head, so one that an edit has left extended or without a head no longer removes a block beyond a border.
- `soulkit-protect-server`: explosions that hurt a boat or minecart count as the one that has just been, also if a player is behind them, and a rocket explodes where it is. Before, a plugin that asks where an explosion comes from refused both everywhere.
- `scripts/release.sh` builds crates with C in them for Windows too, such as `ring`, without a clang on the system.
- `scripts/release.sh` and `scripts/release.py` are shared files now, so `scripts/lint.py` compares them in every plugin. With `wasm = false` below `[workspace.metadata.release]` in `Cargo.toml` a plugin leaves its WASM build out of releases; it is still built and checked.

## 0.4.1 (2026-12-24)

- `WorldName::usual` and `worlds::usual_name` say what servers call a world: `world_nether`, `world_the_end`, and `extra` for a world beside the default one, whose `folder` is a path (`world/dimensions/minecraft/extra`) since Soulshale beta.38. Take these for names people read or type and for files, not `folder`.
- `worlds::find` and arguments of the kind `OneWorld` take the usual name in place of the folder, in any case: `world_nether` and `extra` are found now.

## 0.4.0 (2026-12-24)

- **Breaking:** `soulkit_protect::effect` also holds flight, walking and flying speed and status effects, which a place gives or blocks (`Wants::flight`, `walk_speed`, `fly_speed`, `status`). What the player had before is noted down like the earlier game mode and comes back after leaving, quitting, a crash and a start without the plugin; the time of status effects runs on meanwhile. `Wants` is no longer `Copy`: end it with `..Wants::default()` where all fields are written out. A plugin that lets players fly in `Follows::stays` gives that up for `Wants::flight`.
- **Breaking:** `effect::Word` and `Note` name what they are about with a `Kind`, and `Stage` has methods for the new kinds. Plugins with version 0.3 beside this one still understand each other about game mode, time and weather, and their notes are read.
- **Breaking:** `movement::Topic::Status` hears of status effects that somebody gets or loses. `Topic::is_needed` asks as a third thing whether places give or block any; without that the handler rests.
- `soulkit-protect-server`: a new game mode leads to a look at the player by itself, so that flight holds again. A plugin needs no handler of its own for that.
- `scripts/lint.py` lets a plugin listen to gliding and status effects beside the shared handlers.

## 0.3.4 (2026-12-24)

- `soulkit-protect`: `Case::into` names the block a fluid from a bucket goes into, such as a slab, for plugins with rules about single blocks. Whoever writes all fields of a `Case` adds it; `Case::new` and `..case` stay.
- `soulkit-protect-server`: `probe::Deed::Place` asks about the block in the player's main hand, if there is one, instead of about no block in particular.

## 0.3.3 (2026-12-24)

- `foreign`, with the feature of the same name: `Foreign` reads a YAML file of the plugin admins come from, and `over` turns it into settings of ours. Settings with the same name find their value by themselves, `Names` says what is called otherwise or does not exist; everything that does not come over is told with its line. `foreign::yaml` is the reader below it, which hands over one piece after another.

## 0.3.2 (2026-12-24)

- `Caller::is_refused`: a command tells other plugins what is about to happen, as an event with a name and data, and learns whether one of them refuses it. In the background it waits for the answer; there the WASM build cannot, and nobody refuses. In tests `Somebody::plugins` hears the events and refuses what it is told to.

## 0.3.1 (2026-12-24)

- `soulkit-protect-server`: `movement::Follows::has_seconds` and `second` let a plugin do something of its own every second for a player at a place, in the one task that heals and feeds. By default there is nothing, and no task runs for it.

## 0.3.0 (2026-12-24)

- **Breaking:** `soulkit_protect::Action` has three new variants. `OpenEnderChest` is a click on an ender chest, which was a `UseWorkstation` before; `LightPortal` is fire that becomes a nether portal, asked for whoever has lit it; `EnterPortal(Gate)` is somebody or something in a nether portal, an end portal or a gateway. A `match` over all actions needs an arm for each: give the first the arm of `UseWorkstation`, and permit the other two to answer as before.
- `soulkit-protect-server`: `Topic::LightPortal` and `Topic::EnterPortal`, which rest unless the plugin has a say in them. `Topic::Use` also names `UseWorkstation` and `OpenEnderChest`, so a plugin that has a say in nothing else hears of these clicks, too.
- `Click::Open` opens a web address, such as that of a download. The server's part leaves the click out if the address does not begin with `http://` or `https://`, because no client takes such a message.

## 0.2.5 (2026-12-24)

- `soulkit-protect-server`: `movement::Follows::stays` tells a plugin that a player's effects have just been applied, the place for effects of its own such as flying. By default it does nothing.
- `soulkit-protect-server`: whoever is found at another place when the rules are looked at afresh has crossed over: `Follows::crossed` hears of it. Before, such a crossing was lost, and WASM builds never heard of players they had moved themselves; these call `movement::look_at` once the player is there.
- `soulkit-protect-server`: `Handlers::add_at` takes in a handler with a turn of its own, such as one that passes on what a player says once other plugins have been asked.
- `scripts/lint.py` lets a plugin listen to changes of the game mode and choose where players come back to life beside the shared handlers: neither refuses anything.

## 0.2.4 (2026-12-24)

- `Group::alone`: the command that runs when only the first word of a group is typed, for plugins with a help of their own. Without it all commands are listed as before.

## 0.2.3 (2026-12-24)

- `soulkit-protect-server`: `kept::Server` is public, the names, tags and numbers of the running server as a `catalog::Source`. A plugin that looks up names itself no longer needs its own.

## 0.2.2 (2026-12-24)

- `soulkit-protect-server`: a plugin can have a second set of rules, asked after the first and only about what that has let happen. It `Holds` them and says when they are switched off; `Kept::beside` shares the players and the catalog, `handler::add_beside` takes in the shared handlers once more, `Handlers::only` leaves out topics these rules never have a say in. Nothing changes for a plugin with one set of rules.

## 0.2.1 (2026-12-24)

- `Texts::repeat_after`: how long a player waits until the same line is told again right after itself, answers to commands included. Another line and answers of several lines come at once. Nothing changes without it.
- `Message::colored`: a text a player has typed, with the colours and formats of its markup and nothing else of it: no clicks, no placeholders.
- `Kit::run` runs a line as if a player had typed it, such as for a click in a menu.

## 0.2.0 (2026-12-24)

- **Breaking:** `soulkit_protect::Being` also says what the being is as far as hurting it goes (`harm`: an animal, a monster, a boat) and whether somebody has tamed it (`is_tame`), so that a plugin can answer a click on a monster or a tame animal differently. Make one with `Being::new(&catalog, number, id)`, or add `harm: Harm::Nothing, is_tame: false` where one is written out. Plugins that do not look at the new fields answer as before.

## 0.1.20 (2026-12-24)

- `settings!` with `#[underscores]` takes the names of the fields as keys exactly as they are, `r#type` as `type`: for files whose names admins know from elsewhere.
- `Named::says`: whether a section says a setting itself or takes it from the base.
- `config::mistake`: a problem that shows only when several settings or the server are asked, with the line of its key.
- `Texts::use_prefix` sets what stands in front of answers to players, `Texts::answer` makes such an answer. Nothing changes without a prefix.
- For plugins with files of their own: `records::Rest` keeps the fields of a later version, `Soon::pieces` is public, and the new module `uuid` reads and writes UUIDs as texts.

## 0.1.19 (2026-12-24)

- `scripts/env.sh` keeps a check within the memory of its container: all cargo calls share one pool of jobs, and below 5 GiB the steps take turns. Nothing changes where no limit is set, except that calls side by side no longer start a compiler for every processor each.

## 0.1.18 (2026-12-24)

- For plugins that use SoulEdit's engine as a library: `deny.toml` allows its repository, and `scripts/lint.py` names the crates to raise when Cargo.lock has SoulKit in several versions.
- `Tone::Done`: a command has changed something, for plugins that show this apart from what a command has found. In the default palette it has no colour of its own.

## 0.1.17 (2026-12-24)

- `soulkit-protect` and `soulkit-protect-server`, new here: everything a plugin that protects places needs around its own rules. From an event to the question "may this subject do this here?", from the answer to the refusal, handlers that rest while nothing needs them, who enters and leaves, effects on players, and answers for other plugins that ask the server. They come from SoulGuard with their history; [section 12 of the design](docs/architecture.md#12-protecting-places) describes them. Plugins that do not name them compile and link nothing of them.
- For plugins that had them by path: `Action` has two new variants, `Fish` (casting a fishing rod and catching something with it) and `LeaveCobwebs` (somebody dies with the effect "weaving"; Soulshale reports it after beta.38). A `match` over all actions needs an arm for each; `Topic::Fish` rests unless the plugin has a say in it.
- `scripts/lint.py` also checks the crates for protection: no word and no dependency of one plugin, and every handler registered through `Handlers::add`, in the library as in plugins that use it.
- `scripts/bench.sh` runs the benchmarks.

## 0.1.16 (2026-12-24)

- Texts an admin has changed can have placeholders of other plugins, `{luckperms_prefix}`. `Texts` fills them in for the player who gets the message; a plugin does nothing for it. What a message puts into a text is never searched for them.

## 0.1.15 (2026-12-24)

- `command::Preset`: an argument like `Or` whose default is a setting. Its type, shipped default, name and comment stand at the argument; the section `command::preset::Presets` of `settings!` collects them, and `HasPresets` says where a plugin's commands and settings are. Range and mistakes come from the type, a reload is enough.
- Help, usages and the usage after a mistake show the default in force, and suggestions offer it. The reference names the setting. For plugins that run commands themselves: `Command::syntax_for`, `help::{usage_for, explain_to}` and `run::explain_to` take the sender; those without one show the shipped default as before.
- `Kind::left_out`: a type can cut a default to what the sender may have.
- `kind::{Whole, Decimal, Choice, Word}` are a `config::Rule` for a typed text, which a type of a plugin's own needs too to be a `Preset`.

## 0.1.14 (2026-12-24)

- What can be clicked explains itself when somebody points at it: "Click to run /warp home", from the language files. `Message::hover` gives a message an explanation of its own, also without a click, and `Message::explanation` answers with the one that shows. The console shows none. `Message` has the field `hover` for it.
- Bold text: `palette::Style` is a colour and whether it is bold, `Palette::with_style` and `Palette::style` give and answer with it, and the rule `config::ChatStyle` reads `"red bold"` as well as all that `ChatColor` takes. A part with a colour of its own is bold only if its own look says so.
- `Tone::Alert`: the word in front of a refusal, red and bold in the default palette.
- `testing::English::text` also checks the texts of explanations.
- New texts: `common.click.copy`, `common.click.run`, `common.click.suggest`, `common.show-page`, `common.config.not-style`.

## 0.1.13 (2026-12-24)

- `soulkit_server::PlayerData` and `soulkit::records`: a small file with data of the plugin for each player. It is read when they come, saved soon after a change and forgotten once they have left. `get` and `change` are for the tick and never wait for a file; `get_any` and `change_any` are for players who are not in the game, too, off the tick. `on_loaded` does something as soon as the data is there.
- A damaged file is put aside and named in the log, one that cannot be read stays as it is, and fields a later version of the plugin has written survive.
- New text: `common.records.damaged`.

## 0.1.12 (2026-12-24)

- `scripts/check.sh` builds its packages with a profile of its own, `checks`, into `target/checks/dist/`: thin instead of fat LTO, never for a release. A plugin that takes this over needs `[profile.checks]` in its `Cargo.toml`.

## 0.1.11 (2026-12-23)

- `Call::confirm` and `command::confirm`: a command asks the sender or another player before it goes on. `Command::confirm` makes the command that agrees. After the answer the first command runs again from its beginning, and only with the same stamp does the answer count.
- `command::players::SomePlayers`: players by name or UUID who need not be in the game, several with commas, `*` for everybody. `Caller::find_player` and `Caller::player_name` ask for one; a plugin with a `Caller` of its own finds only players in the game until it implements them, for instance with `who::known` and `who::name`.
- For tests: `testing::agree` is the answer of another player, and `Somebody` has the fields `absent` and `question`.
- `command::Before`: an argument between the names of group and command, `/zoo pen-3 feed`, for the commands that declare one. `Command::syntax` is the whole line as shown to players. A plugin that implements `register::Runs` itself and wants such commands also implements `run_in` and `suggest_in`.
- Names of several words in a group, `set home`. If there is a command `set` as well, the longer name counts.
- `config::Named`: sections with names an admin chooses, such as `[worlds.arena]`. What a section does not say is as in another section of the same settings, `worlds: Named<World> => world_defaults`, or as in a base from another file. Only what a section says itself is written.
- `Current::change` changes settings for a command: in force at once and in the file, where comments and all other values stay. A value the rules refuse changes nothing.

## 0.1.10 (2026-12-23)

- `Background::run_pieces` runs a long job in pieces. In the WASM build a worker now goes on for 2 ms instead of one job, whatever its length, before the server gets a turn; the native build runs as before.
- `Background::help` does waiting work on the calling thread of the WASM build, where no worker runs while a call into the plugin does.

## 0.1.9 (2026-12-23)

- `config::change` writes changed settings into the file an admin has: old values are replaced, new ones come with their comment, everything else stays byte for byte. For commands that change settings, such as an import.
- Settings of a later version no longer end up in the wrong table of a file that writes others as `table.name = value`; such a setting stood below the header of a new table and did nothing.

## 0.1.8 (2026-12-23)

- `testing::Reference` writes a page in Markdown about all commands, permissions, settings and other lists of a plugin from the descriptions in its code, and fails a test when the file in the repository is out of date. `UPDATE_REFERENCE=1 cargo test --package=<crate> reference` writes it.
- `scripts/project.py`: a change of `docs/reference.md` alone runs the tests of the plugin's commands.

## 0.1.7 (2026-12-23)

- The WASM guest is v0.1.3 again, as in 0.1.3 and 0.1.4: 0.1.5 and 0.1.6 had an older one, whose plugins damage the header of an event when they change it.

## 0.1.6 (2026-12-23)

- `Current::open` and `config::load` add settings that came with a later version of the plugin to the file an admin has, with comment and default, and name them in the log. Values, comments and order stay as they are; what is commented out stays so. `Part::only_together` is for tables whose names an admin chooses.
- `Problem::is_notice`: something to know instead of a mistake, such as those new settings; `Texts::log` writes it as information. A plugin that counts the problems of `open` or `load` has to leave these out.
- `files::Finished::put` keeps the permissions of the file it replaces.

## 0.1.5 (2026-12-23)

- `palette::{Color, Palette}` and `Texts::use_palette`: a plugin decides in one place which colour each `Tone` has. `config::ChatColor` reads a colour from the settings.
- `Tone::{Neutral, Heading, Label, Value, Command, Place, Saved, Line}` and `Message::heading`. Help, usages, pages and mistakes of settings use them. Without a palette the usage after a mistake is red, and in lists what a command does is no longer gray.
- `command::page::page_turned`: pages of a list for a command that takes the page in another way than with `-p`.

## 0.1.4 (2026-12-23)

- `soulkit::selection`: what a player has selected as a short text, and the request to set it, so that a plugin with regions can use the selection of an editor without a common version.

## 0.1.3 (2026-12-23)

- `files::NewFile` writes a file piece by piece; between finishing it and putting it in its place there is time to look at the old one.
- `config::load` and `load_part` read settings for plugins that keep them themselves; `load_part` and `Section::read_part` read a file that names only what differs, such as that of a world, and refuse settings that exist only in the main file.

## 0.1.2 (2026-12-23)

- `alloc-counter`: an allocator that counts, for tests and benchmarks that check memory bounds. A crate of its own, for `dev-dependencies`.

## 0.1.1 (2026-12-23)

- `soulkit_server::Who`: what the server knows about whoever typed a command, for plugins that run their commands themselves; `who::{online, find, about}` for the rest of a `Caller`.
- `Texts::rename`: texts an admin has changed go on counting after their key has changed. `Texts::{read, send, log}` do without `Kit` what it does.
- `command::caller::WithOwn`: a sender for whom something else counts as `App::Own`.
- `config::Part::new` and `Entry::new` for sections written by hand. `check_settings` no longer asks for a comment above a section, only above each setting.
- `testing::English::renamed` for `check_commands` of a plugin that renames texts.
- `PROFILE=trial scripts/package.sh` builds packages for trying out much faster.
- `OnePlayer` asks the server for the name instead of going through everybody.

## 0.1.0 (2026-12-23)

The first version. Needs Soulshale 0.1.0-beta.37 or newer.

- `soulkit`: commands with typed arguments, suggestions, help and mistakes that show their place; settings from TOML with `settings!`; messages; texts an admin can change; positions and polygons; files that survive a crash; checks for the tests of a plugin.
- `soulkit-server`: `Kit`, which connects all of that to a server, native and as WASM; `Names` and `Runs` for plugins that run their commands themselves; `Background` and `Soon` for work off the tick.
- `examples/warps`: a whole plugin.
