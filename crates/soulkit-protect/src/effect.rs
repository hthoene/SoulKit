//! What a place does with a player as long as they are there: game mode, time, weather, healing
//! and feeding. Applied, compared and taken back again.
//!
//! The earlier game mode is noted down before another one is set, so that it comes back after a
//! crash as well. Two plugins that both do this hand it over to each other in few [`Word`]s:
//! the place entered last wins, and in the end the player has what they had before both.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// The game modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "everybody knows them")]
pub enum GameMode {
    Survival,
    Creative,
    Adventure,
    Spectator,
}

impl GameMode {
    /// All of them, in the order of the numbers the game gives them.
    pub const ALL: [Self; 4] = [
        Self::Survival,
        Self::Creative,
        Self::Adventure,
        Self::Spectator,
    ];

    /// As it stands in files and commands.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Survival => "survival",
            Self::Creative => "creative",
            Self::Adventure => "adventure",
            Self::Spectator => "spectator",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }
}

/// The weather a player can be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weather {
    /// No rain.
    Clear,
    /// Rain, or snow where it is cold.
    Rain,
}

impl Weather {
    /// As it stands in files and commands.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Rain => "rain",
        }
    }
}

/// The time a player can be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Time {
    /// It stands still at this tick of the day.
    Fixed(i32),
    /// It runs, by so many ticks ahead of that of the world.
    Ahead(i32),
}

/// Healing or feeding: a step every few seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steps {
    /// Seconds between two steps; 0 for none.
    pub every: u32,
    /// How much a step adds; negative takes away.
    pub by: f64,
    /// A step takes away down to this.
    pub min: f64,
    /// A step adds up to this, but never more than fits.
    pub max: f64,
}

/// What holds for a player at a place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wants {
    /// The game mode while there.
    pub mode: Option<GameMode>,
    /// The time they see.
    pub time: Option<Time>,
    /// The weather they see.
    pub weather: Option<Weather>,
    /// Health.
    pub heal: Option<Steps>,
    /// Food.
    pub feed: Option<Steps>,
    /// Nothing may be taken from them. The same holds in creative mode.
    pub is_safe: bool,
}

/// What two plugins say to each other about one player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// I am about to set a game mode. Taken by whoever holds one: the earlier mode lies there or
    /// is known there.
    ModeBegins,
    /// I hold no game mode any more. With the earlier one, if it lay with me. Taken by whoever
    /// still holds one.
    ModeEnds(Option<GameMode>),
    /// This is the player's normal game mode now. Taken by whoever has the earlier one.
    ModeBase(GameMode),
    /// I hold no time any more. Taken by whoever still does.
    TimeEnds,
    /// The same for the weather.
    WeatherEnds,
}

/// The note of an earlier game mode, for the next start after a crash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    /// What the player had.
    pub earlier: GameMode,
    /// What is set instead.
    pub set: GameMode,
    /// Whether it has gone back already. The note still counts for a player whom the server
    /// saved before that.
    pub is_over: bool,
}

/// The player, as far as effects need them, and whoever listens. A player who is gone answers
/// `None` and lets everything pass.
pub trait Stage {
    /// The present game mode.
    fn mode(&self) -> Option<GameMode>;
    /// Sets the game mode.
    fn set_mode(&self, mode: GameMode);
    /// Shows a time; `None`: that of the world.
    fn show_time(&self, time: Option<Time>);
    /// Shows a weather; `None`: that of the world.
    fn show_weather(&self, weather: Option<Weather>);
    /// The health and its maximum.
    fn health(&self) -> Option<(f64, f64)>;
    /// Sets the health.
    fn set_health(&self, health: f64);
    /// The food and its maximum.
    fn food(&self) -> Option<(f64, f64)>;
    /// Sets the food.
    fn set_food(&self, food: f64);
    /// Says it to the other plugins. Answers whether one of them has taken it.
    fn say(&self, word: Word) -> bool;
    /// Notes it down where it outlasts a crash, in place of an earlier note, and calls
    /// [`Effects::noted`] afterwards.
    fn note(&self, note: Note);
}

/// The effects one plugin has on one player at the moment. Nothing is locked while the [`Stage`]
/// is asked.
#[derive(Debug, Default)]
pub struct Effects(Mutex<Held>);

#[derive(Debug, Default)]
struct Held {
    mode: Option<Mode>,
    time: Option<Time>,
    weather: Option<Weather>,
    heal: Pace,
    feed: Pace,
    is_safe: bool,
}

#[derive(Clone, Copy, Debug)]
struct Mode {
    value: GameMode,
    /// The earlier one; `None` if it lies with another plugin.
    earlier: Option<GameMode>,
    /// Whether the value is set only once the earlier one is noted down.
    is_waiting: bool,
}

/// Steps, and the seconds since the last one. They go on where a player left off.
#[derive(Clone, Copy, Debug, Default)]
struct Pace {
    steps: Option<Steps>,
    waited: u32,
}

impl Effects {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Applies what differs from what holds so far, and takes back what is not wanted any more.
    pub fn apply(&self, wants: &Wants, stage: &impl Stage) {
        let mut held = self.held();
        held.heal.steps = wants.heal.filter(Steps::do_something);
        held.feed.steps = wants.feed.filter(Steps::do_something);
        held.is_safe = wants.is_safe;
        let time = std::mem::replace(&mut held.time, wants.time);
        let weather = std::mem::replace(&mut held.weather, wants.weather);
        let mode = held.mode;
        drop(held);

        if time != wants.time && (wants.time.is_some() || !stage.say(Word::TimeEnds)) {
            stage.show_time(wants.time);
        }
        if weather != wants.weather && (wants.weather.is_some() || !stage.say(Word::WeatherEnds)) {
            stage.show_weather(wants.weather);
        }
        match (mode, wants.mode) {
            (None, Some(value)) => self.begin(value, stage),
            (Some(mode), Some(value)) if mode.value != value => {
                self.hold(value, mode.earlier, stage);
            }
            (Some(mode), None) => self.end(mode, stage),
            _ => {}
        }
    }

    fn begin(&self, value: GameMode, stage: &impl Stage) {
        let Some(present) = stage.mode() else {
            return;
        };
        let earlier = (!stage.say(Word::ModeBegins)).then_some(present);
        self.hold(value, earlier, stage);
    }

    /// Holds a value from now on. It is set once the earlier one is noted down, or at once if
    /// that lies elsewhere.
    fn hold(&self, value: GameMode, earlier: Option<GameMode>, stage: &impl Stage) {
        self.held().mode = Some(Mode {
            value,
            earlier,
            is_waiting: earlier.is_some(),
        });
        match earlier {
            Some(earlier) => stage.note(Note {
                earlier,
                set: value,
                is_over: false,
            }),
            None => stage.set_mode(value),
        }
    }

    fn end(&self, mode: Mode, stage: &impl Stage) {
        self.held().mode = None;
        let is_taken = stage.say(Word::ModeEnds(mode.earlier));
        let Some(earlier) = mode.earlier else {
            return;
        };
        if !is_taken {
            stage.set_mode(earlier);
        }
        stage.note(Note {
            earlier,
            set: mode.value,
            is_over: true,
        });
    }

    /// The last [`Note`] is written: what waited for it is set now.
    pub fn noted(&self, stage: &impl Stage) {
        let mut held = self.held();
        let Some(mode) = held.mode.as_mut().filter(|mode| mode.is_waiting) else {
            return;
        };
        mode.is_waiting = false;
        let value = mode.value;
        drop(held);
        stage.set_mode(value);
    }

    /// Goes on with a note from before a crash. `false` if it has no meaning any more, because
    /// the player has their earlier game mode already.
    pub fn resume(&self, note: Note, stage: &impl Stage) -> bool {
        let counts = !note.is_over || stage.mode() == Some(note.set);
        if counts {
            self.held().mode = Some(Mode {
                value: note.set,
                earlier: Some(note.earlier),
                is_waiting: false,
            });
        }
        counts
    }

    /// Another plugin says something about this player. Answers whether it is taken.
    pub fn hear(&self, word: Word, stage: &impl Stage) -> bool {
        let held = self.held();
        let (mode, time, weather) = (held.mode, held.time, held.weather);
        drop(held);
        match (word, mode) {
            (Word::TimeEnds, _) => {
                if time.is_some() {
                    stage.show_time(time);
                }
                time.is_some()
            }
            (Word::WeatherEnds, _) => {
                if weather.is_some() {
                    stage.show_weather(weather);
                }
                weather.is_some()
            }
            (_, None) => false,
            (Word::ModeBegins, Some(_)) => true,
            (Word::ModeEnds(given), Some(mode)) => {
                self.hold(mode.value, mode.earlier.or(given), stage);
                true
            }
            (Word::ModeBase(base), Some(mode)) => {
                let has_earlier = mode.earlier.is_some();
                if has_earlier {
                    self.hold(mode.value, Some(base), stage);
                }
                has_earlier
            }
        }
    }

    /// Makes this the normal game mode of the player: what they have, or what they get back.
    pub fn set_base(&self, base: GameMode, stage: &impl Stage) {
        if !self.hear(Word::ModeBase(base), stage) && !stage.say(Word::ModeBase(base)) {
            stage.set_mode(base);
        }
    }

    /// Whether a [`Self::second`] would do anything.
    pub fn has_steps(&self) -> bool {
        let held = self.held();
        held.heal.steps.is_some() || held.feed.steps.is_some()
    }

    /// Whether anything holds.
    pub fn has_any(&self) -> bool {
        let held = self.held();
        held.mode.is_some() || held.time.is_some() || held.weather.is_some() || {
            held.heal.steps.is_some() || held.feed.steps.is_some()
        }
    }

    /// Begins to count the seconds anew.
    pub fn restart(&self) {
        let mut held = self.held();
        held.heal.waited = 0;
        held.feed.waited = 0;
    }

    /// A second has passed: heals and feeds if it is time.
    pub fn second(&self, stage: &impl Stage) {
        let mut held = self.held();
        let (heal, feed) = (held.heal.second(), held.feed.second());
        let is_safe = held.is_safe;
        drop(held);
        if heal.is_none() && feed.is_none() {
            return;
        }
        // Whoever is dead stays so.
        let Some((health, most)) = stage.health().filter(|(health, _)| *health > 0.0) else {
            return;
        };
        let is_safe = is_safe || stage.mode() == Some(GameMode::Creative);
        if let Some(new) = heal.and_then(|steps| steps.next(health, most, is_safe)) {
            stage.set_health(new);
        }
        if let Some(steps) = feed
            && let Some((food, most)) = stage.food()
            && let Some(new) = steps.next(food, most, is_safe)
        {
            stage.set_food(new);
        }
    }
}

impl Pace {
    /// The steps if it is time for one.
    fn second(&mut self) -> Option<Steps> {
        let steps = self.steps?;
        self.waited += 1;
        (self.waited >= steps.every).then(|| {
            self.waited = 0;
            steps
        })
    }
}

impl Steps {
    fn do_something(&self) -> bool {
        self.every > 0 && self.by != 0.0
    }

    /// The value after a step; `None` if it stays.
    fn next(&self, now: f64, most: f64, is_safe: bool) -> Option<f64> {
        let max = self.max.min(most);
        if self.by > 0.0 {
            (now < max).then(|| (now + self.by).min(max))
        } else {
            let min = self.min.max(0.0);
            (now > min && !is_safe).then(|| (now + self.by).max(min))
        }
    }
}

impl Word {
    /// As the plugins send it to each other.
    pub fn to_text(self) -> String {
        match self {
            Self::ModeBegins => "game-mode begins".into(),
            Self::ModeEnds(None) => "game-mode ends".into(),
            Self::ModeEnds(Some(mode)) => format!("game-mode ends {}", mode.name()),
            Self::ModeBase(mode) => format!("game-mode base {}", mode.name()),
            Self::TimeEnds => "time ends".into(),
            Self::WeatherEnds => "weather ends".into(),
        }
    }

    /// Reads [`Self::to_text`]; `None` for what this version does not know.
    pub fn read(text: &str) -> Option<Self> {
        Some(match text {
            "game-mode begins" => Self::ModeBegins,
            "game-mode ends" => Self::ModeEnds(None),
            "time ends" => Self::TimeEnds,
            "weather ends" => Self::WeatherEnds,
            _ => {
                if let Some(mode) = text.strip_prefix("game-mode ends ") {
                    Self::ModeEnds(Some(GameMode::named(mode)?))
                } else {
                    Self::ModeBase(GameMode::named(text.strip_prefix("game-mode base ")?)?)
                }
            }
        })
    }
}

impl Note {
    /// The note as a file.
    pub fn to_text(self) -> String {
        format!(
            "# The game mode this player gets back.\n\
             earlier = \"{}\"\nset = \"{}\"\nis-over = {}\n",
            self.earlier.name(),
            self.set.name(),
            self.is_over
        )
    }

    /// Reads [`Self::to_text`]; `None` if something is missing or wrong. Other lines are left
    /// alone.
    pub fn read(text: &str) -> Option<Self> {
        let value = |name: &str| {
            text.lines().find_map(|line| {
                let (key, value) = line.split_once('=')?;
                (key.trim() == name).then(|| value.trim().trim_matches('"'))
            })
        };
        Some(Self {
            earlier: GameMode::named(value("earlier")?)?,
            set: GameMode::named(value("set")?)?,
            is_over: value("is-over")? == "true",
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::GameMode::{Adventure, Creative, Spectator, Survival};
    use super::*;

    /// A player and two plugins, 0 and 1, that both have effects on them.
    struct Game {
        plugins: [Effects; 2],
        notes: [Cell<Option<Note>>; 2],
        mode: Cell<GameMode>,
        time: Cell<Option<Time>>,
        health: Cell<f64>,
        food: Cell<f64>,
        words: RefCell<Vec<Word>>,
    }

    /// The game as one of the plugins sees it.
    struct Seen<'a>(&'a Game, usize);

    impl Stage for Seen<'_> {
        fn mode(&self) -> Option<GameMode> {
            Some(self.0.mode.get())
        }
        fn set_mode(&self, mode: GameMode) {
            self.0.mode.set(mode);
        }
        fn show_time(&self, time: Option<Time>) {
            self.0.time.set(time);
        }
        fn show_weather(&self, _: Option<Weather>) {}
        fn health(&self) -> Option<(f64, f64)> {
            Some((self.0.health.get(), 20.0))
        }
        fn set_health(&self, health: f64) {
            self.0.health.set(health);
        }
        fn food(&self) -> Option<(f64, f64)> {
            Some((self.0.food.get(), 20.0))
        }
        fn set_food(&self, food: f64) {
            self.0.food.set(food);
        }
        fn say(&self, word: Word) -> bool {
            assert_eq!(Word::read(&word.to_text()), Some(word));
            self.0.words.borrow_mut().push(word);
            let other = 1 - self.1;
            self.0.plugins[other].hear(word, &Seen(self.0, other))
        }
        fn note(&self, note: Note) {
            assert_eq!(Note::read(&note.to_text()), Some(note));
            self.0.notes[self.1].set(Some(note));
            self.0.plugins[self.1].noted(self);
        }
    }

    impl Game {
        fn new() -> Self {
            Self {
                plugins: Default::default(),
                notes: Default::default(),
                mode: Cell::new(Survival),
                time: Cell::new(None),
                health: Cell::new(10.0),
                food: Cell::new(10.0),
                words: RefCell::default(),
            }
        }

        fn wants(&self, plugin: usize, wants: &Wants) {
            self.plugins[plugin].apply(wants, &Seen(self, plugin));
        }

        /// The game mode after a plugin wants this one.
        fn mode(&self, plugin: usize, mode: Option<GameMode>) -> GameMode {
            let wants = Wants {
                mode,
                ..Wants::default()
            };
            self.wants(plugin, &wants);
            self.mode.get()
        }

        /// The players a crash leaves behind: as they were saved, with the notes.
        fn crash(self, saved: GameMode) -> Self {
            let game = Self::new();
            game.mode.set(saved);
            for (plugin, note) in self.notes.iter().enumerate() {
                if let Some(note) = note.get() {
                    game.plugins[plugin].resume(note, &Seen(&game, plugin));
                }
            }
            game
        }
    }

    #[test]
    fn the_earlier_game_mode_comes_back_whatever_happens_inside() {
        let game = Game::new();
        assert_eq!(game.mode(0, Some(Creative)), Creative);
        assert_eq!(game.mode(0, Some(Adventure)), Adventure);
        game.mode.set(Spectator);
        assert_eq!(game.mode(0, Some(Adventure)), Spectator, "a command counts");
        assert_eq!(game.mode(0, None), Survival);
        assert!(game.notes[0].get().unwrap().is_over);
        game.mode.set(Creative);
        assert_eq!(game.mode(0, None), Creative, "nothing is held any more");
    }

    #[test]
    fn two_plugins_end_where_the_player_began_in_either_order() {
        for first in [0, 1] {
            for leaves in [0, 1] {
                let game = Game::new();
                let second = 1 - first;
                assert_eq!(game.mode(first, Some(Creative)), Creative);
                assert_eq!(game.mode(second, Some(Adventure)), Adventure);
                let stays = if leaves == first { Adventure } else { Creative };
                assert_eq!(game.mode(leaves, None), stays);
                assert_eq!(game.mode(1 - leaves, None), Survival);
            }
        }
    }

    #[test]
    fn after_a_crash_the_earlier_game_mode_is_known() {
        // Inside, and saved there.
        let game = Game::new();
        game.mode(0, Some(Creative));
        let game = game.crash(Creative);
        assert_eq!(game.mode(0, None), Survival);
        // Left, but saved before that; saved afterwards, a command counts again.
        assert_eq!(game.crash(Creative).mode(0, None), Survival);
        let game = Game::new();
        game.mode(0, Some(Creative));
        game.mode(0, None);
        assert_eq!(game.crash(Spectator).mode(0, None), Spectator);
        // Handed over: the one who left last had it.
        let game = Game::new();
        game.mode(0, Some(Creative));
        game.mode(1, Some(Adventure));
        game.mode(0, None);
        let game = game.crash(Adventure);
        assert_eq!(game.mode(0, None), Adventure);
        assert_eq!(game.mode(1, None), Survival);
    }

    #[test]
    fn the_normal_game_mode_changes_behind_an_effect() {
        let game = Game::new();
        let base = |plugin: usize, mode| {
            game.plugins[plugin].set_base(mode, &Seen(&game, plugin));
            game.mode.get()
        };
        assert_eq!(base(0, Adventure), Adventure);
        assert_eq!(game.mode(0, Some(Creative)), Creative);
        assert_eq!(base(1, Spectator), Creative);
        assert_eq!(base(0, Survival), Creative);
        assert_eq!(game.mode(0, None), Survival);
    }

    #[test]
    fn time_goes_back_only_when_nobody_wants_another() {
        let game = Game::new();
        let time = |plugin, time| {
            let wants = Wants {
                time,
                ..Wants::default()
            };
            game.wants(plugin, &wants);
            game.time.get()
        };
        let (noon, later) = (Some(Time::Fixed(6000)), Some(Time::Ahead(500)));
        assert_eq!(time(0, noon), noon);
        assert_eq!(time(1, later), later);
        assert_eq!(time(1, None), noon);
        assert_eq!(time(0, None), None);
        let said = game.words.borrow().len();
        time(0, None);
        assert_eq!(game.words.borrow().len(), said, "said only once");
    }

    #[test]
    fn steps_heal_and_hurt_within_their_limits() {
        let steps = |by, min, max| Steps {
            every: 2,
            by,
            min,
            max,
        };
        let cases: [(f64, f64, f64, f64, bool, f64); 10] = [
            // by, min, max, before, safe, after
            (3.0, 0.0, 20.0, 10.0, false, 13.0),
            (3.0, 0.0, 12.0, 10.0, false, 12.0),
            (3.0, 0.0, 99.0, 19.0, false, 20.0),
            (3.0, 0.0, 8.0, 10.0, false, 10.0),
            (-3.0, 0.0, 20.0, 10.0, false, 7.0),
            (-3.0, 9.0, 20.0, 10.0, false, 9.0),
            (-3.0, 12.0, 20.0, 10.0, false, 10.0),
            (-3.0, 0.0, 20.0, 10.0, true, 10.0),
            (3.0, 0.0, 20.0, 10.0, true, 13.0),
            (3.0, 0.0, 20.0, 0.0, false, 0.0),
        ];
        for case in cases {
            let (by, min, max, before, is_safe, after) = case;
            let game = Game::new();
            game.health.set(before);
            let wants = Wants {
                heal: Some(steps(by, min, max)),
                is_safe,
                ..Wants::default()
            };
            game.wants(0, &wants);
            let second = || {
                game.plugins[0].second(&Seen(&game, 0));
                game.health.get().to_bits()
            };
            assert_eq!(second(), before.to_bits(), "{case:?}");
            assert_eq!(second(), after.to_bits(), "{case:?}");
        }
        let game = Game::new();
        let wants = Wants {
            feed: Some(steps(0.0, 0.0, 20.0)),
            ..Wants::default()
        };
        game.wants(0, &wants);
        assert!(!game.plugins[0].has_steps());
    }
}
