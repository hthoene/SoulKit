//! The plugin at the end of `docs/guide.md`: `/roll [guess]`, `/dice reload` and a page for a panel.
//! It began as a copy of `examples/start`.

use std::hash::{BuildHasher, RandomState};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use soulkit::arguments;
use soulkit::command::{self, App, Commands, Group, Optional, Outcome, kind};
use soulkit::config::{self, Api, Current};
use soulkit::files::Problem;
use soulkit::message::Message;
use soulkit::{record, settings};
use soulkit_server::api::Gate;
use soulkit_server::panel::{Pages, Panel, Settings as SettingsPage};
use soulkit_server::sdk::{self, data_dir, prelude::*};
use soulkit_server::{Act, Kit, PlayerData, players};

/// The plugin's id, as in `plugin.toml`. Texts, permissions and settings belong to it.
const ID: &str = "dice";

/// The longest wait.
const DAY: Duration = Duration::from_hours(24);

settings! {
    /// Settings of Dice.
    struct Settings {
        /// Sides of the die.
        sides: u32 = 6 => config::Whole(2, 100); mark(normal),
        /// How long a player has to wait before the next roll. "0s": not at all.
        wait: Duration = Duration::from_secs(5) => config::Span(Duration::ZERO, DAY); mark(normal),
        api: Api,
    }
}

/// What is saved for each player, in a small file of their own.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Score {
    best: u32,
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

/// What all commands share.
struct State {
    settings: Arc<Current<Settings>>,
    scores: PlayerData<Score>,
}

impl State {
    /// Reads the settings in the plugin's folder, and says what is wrong in them.
    fn open(folder: &Path) -> (Self, Vec<Problem>) {
        let (settings, problems) = Current::open(folder.join("config.toml"));
        let state = Self {
            settings: Arc::new(settings),
            scores: PlayerData::new(ID, folder.join("players"), players::WAIT),
        };
        (state, problems)
    }
}

type Command = command::Command<Dice>;

const COMMANDS: Commands<Dice> = &[&[&ROLL, &RELOAD]];

arguments! {
    struct Input for Dice {
        guess: Option<u32> = Optional(kind::Whole(1, 100)),
    }
}

const ROLL: Command = Command::new(&["roll"], "dice.roll", |given, call| {
    let guess = Input::read(given)?.guess;
    let player = call.player()?;
    let state = call.own();
    let settings = state.settings.get();
    let wait = settings.wait.as_secs();
    if let Some(left @ 1..) = state.scores.change(player, |score| score.wait(wait)) {
        let left = Message::span(Duration::from_secs(left));
        return Err(Message::new("roll.wait").arg(left).into());
    }
    let rolled = random_below(settings.sides) + 1;
    let best = state.scores.change(player, |score| {
        score.best = score.best.max(rolled);
        score.best
    });
    // In the moment after joining, the player's file is not read yet.
    let best = best.unwrap_or(rolled);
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

fn random_below(end: u32) -> u32 {
    // Other keys each time.
    let random = RandomState::new().hash_one(0);
    u32::try_from(random % u64::from(end)).unwrap_or(0)
}

fn pages(state: &State) -> Pages {
    Panel::new(ID)
        .settings(SettingsPage::new("settings", "Settings", &state.settings))
        .pages()
}

struct Dice {
    state: Arc<State>,
}

impl App for Dice {
    type Own = Arc<State>;
    type Effect = Act;
}

impl ConcurrentPlugin for Dice {
    fn load(load: &mut Load<Self, sdk::Concurrent>) -> Result<Self> {
        let (state, problems) = State::open(&data_dir()?);
        let state = Arc::new(state);
        let own = Arc::clone(&state);
        let kit = Kit::new(ID, COMMANDS, move |_| Arc::clone(&own)).named("Dice");
        kit.log(&problems);
        kit.load(load)?;
        state.scores.load(load)?;
        let settings = Arc::clone(&state.settings);
        let gate = Gate::new(move || settings.get(), |settings| &settings.api);
        pages(&state).offer(load, &gate)?;
        Ok(Self { state })
    }

    fn enable(&self, _: &Ctx<'_>) -> Result<()> {
        self.state.scores.enable()
    }

    fn disable(&self, _: &Ctx<'_>) -> Result<()> {
        self.state.scores.finish();
        Ok(())
    }
}

sdk::export_plugin!(concurrent Dice);

#[cfg(test)]
mod tests {
    use soulkit::testing::{English, Somebody, check_commands, check_settings, folder, type_line};

    use soulkit_api::panel::testing::Trial;

    use super::*;

    const FOLDER: &str = env!("CARGO_MANIFEST_DIR");

    /// A player with this number, whose file has been read.
    fn player(test: &str) -> Somebody<Dice> {
        let (state, problems) = State::open(&folder(&format!("{ID}-{test}")));
        assert_eq!(problems, []);
        state.scores.records().join(1);
        state.scores.records().load(1).unwrap();
        Somebody::player(Arc::new(state))
    }

    fn english() -> English {
        English::read(ID, format!("{FOLDER}/lang"))
    }

    #[test]
    fn the_best_roll_is_remembered() {
        let anna = player("best");
        let answer = type_line(COMMANDS, "/roll", &anna, &english()).lines;
        let best = anna.own.scores.get(1).unwrap().best;
        assert!((1..=6).contains(&best));
        assert_eq!(answer, [format!("You rolled {best}. Your best is {best}.")]);
    }

    #[test]
    fn whoever_has_rolled_has_to_wait() {
        let anna = player("wait");
        let typed = |line: &str| type_line(COMMANDS, line, &anna, &english()).lines;
        typed("/roll");
        assert_eq!(typed("/roll")[0], "Not yet. Roll again in 5 s.");
    }

    #[test]
    fn a_guess_is_a_number() {
        let answer = type_line(COMMANDS, "/roll six", &player("guess"), &english()).lines;
        assert_eq!(answer[..2], ["Not a whole number.", "/roll six ← here"]);
    }

    #[test]
    fn a_panel_can_change_the_settings() {
        let tried = Trial::new(&pages(&player("panel").own)).run();
        assert_eq!(tried.pages, 1);
    }

    #[test]
    fn descriptions_texts_and_settings_are_complete() {
        check_commands(
            COMMANDS,
            &player("check"),
            &english(),
            format!("{FOLDER}/src"),
        );
        check_settings::<Settings>();
    }

    /// The guide must not show code that does not compile, or texts nobody sees.
    #[test]
    fn the_code_of_the_guide_is_here() {
        let read = |file: &str| std::fs::read_to_string(format!("{FOLDER}/{file}")).unwrap();
        // Indentation, empty lines and the comma at the end of a JSON line do not count.
        let lines = |text: &str| {
            let lines = text.lines().map(|line| line.trim().trim_end_matches(','));
            let lines = lines.filter(|line| !line.is_empty());
            lines.fold("\n".to_owned(), |all, line| all + line + "\n")
        };
        let here = [
            ("rust\n", lines(&read("src/lib.rs"))),
            ("json\n", lines(&read("lang/en_us.json"))),
        ];
        let guide = read("../../docs/guide.md");
        let mut found = 0;
        for block in guide.split("```").skip(1).step_by(2) {
            for (language, source) in &here {
                if let Some(code) = block.strip_prefix(language) {
                    assert!(source.contains(&lines(code)), "not in the example:\n{code}");
                    found += 1;
                }
            }
        }
        assert!(found >= 10, "{found} blocks");
    }

    /// A build tool of another release makes packages the released server may refuse.
    #[test]
    fn the_guide_installs_the_build_tool_this_soulkit_is_built_for() {
        let read = |file: &str| std::fs::read_to_string(format!("{FOLDER}/../../{file}")).unwrap();
        let lock = read("Cargo.lock");
        let (_, guest) = lock
            .split_once("name = \"soulshale-wasm-guest\"\nversion = \"")
            .unwrap();
        let (version, _) = guest.split_once('"').unwrap();
        let install = format!("soulshale-wasm --tag v{version} soulshale-wasm-pack");
        for file in [
            "docs/guide.md",
            "examples/start/README.md",
            "examples/start/.github/workflows/build.yml",
        ] {
            assert!(read(file).contains(&install), "{file} needs `{install}`");
        }
    }
}
