//! `/roll` rolls a die: one command, one setting, one text, and the best roll of each player,
//! which is saved.

use std::hash::{BuildHasher, RandomState};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use soulkit::command::{self, App, Commands};
use soulkit::config::{self, Current};
use soulkit::files::Problem;
use soulkit::message::Message;
use soulkit::records::Record;
use soulkit::settings;
use soulkit_server::sdk::{self, data_dir, prelude::*};
use soulkit_server::{Act, Kit, PlayerData, players};

/// The plugin's id, as in `plugin.toml`. Texts, permissions and settings belong to it.
const ID: &str = "__plugin_id__";

settings! {
    /// Settings of __plugin_name__.
    struct Settings {
        /// Sides of the die.
        sides: u32 = 6 => config::Whole(2, 100),
    }
}

/// What is saved for each player, in a small file of their own.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Score {
    best: u32,
}

impl Record for Score {
    fn read(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|error| error.to_string())
    }

    fn write(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|error| error.to_string())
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

type Command = command::Command<__PluginType__>;

const COMMANDS: Commands<__PluginType__> = &[&[&ROLL]];

const ROLL: Command = Command::new(&["roll"], "__plugin_id__.roll", |_, call| {
    let player = call.player()?;
    let state = call.own();
    let sides = state.settings.get().sides;
    let rolled = random_below(sides) + 1;
    let best = state.scores.change(player, |score| {
        score.best = score.best.max(rolled);
        score.best
    });
    // In the moment after joining, the player's file is not read yet.
    let best = best.unwrap_or(rolled);
    Ok(Message::new("roll.done").arg(rolled).arg(best).into())
})
.player()
.text("roll");

fn random_below(end: u32) -> u32 {
    // Other keys each time.
    let random = RandomState::new().hash_one(0);
    u32::try_from(random % u64::from(end)).unwrap_or(0)
}

struct __PluginType__ {
    state: Arc<State>,
}

impl App for __PluginType__ {
    type Own = Arc<State>;
    type Effect = Act;
}

impl ConcurrentPlugin for __PluginType__ {
    fn load(load: &mut Load<Self, sdk::Concurrent>) -> Result<Self> {
        let (state, problems) = State::open(&data_dir()?);
        let state = Arc::new(state);
        let own = Arc::clone(&state);
        let kit = Kit::new(ID, COMMANDS, move |_| Arc::clone(&own)).named("__plugin_name__");
        kit.log(&problems);
        kit.load(load)?;
        // Without this line only operators may.
        load.permission("__plugin_id__.roll", PermissionDefault::True)?;
        state.scores.load(load)?;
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

sdk::export_plugin!(concurrent __PluginType__);

#[cfg(test)]
mod tests {
    use soulkit::testing::{English, Somebody, check_commands, check_settings, folder, type_line};

    use super::*;

    const FOLDER: &str = env!("CARGO_MANIFEST_DIR");

    /// A player with this number, whose file has been read.
    fn player(test: &str) -> Somebody<__PluginType__> {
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
    fn descriptions_texts_and_settings_are_complete() {
        check_commands(
            COMMANDS,
            &player("check"),
            &english(),
            format!("{FOLDER}/src"),
        );
        check_settings::<Settings>();
    }
}
