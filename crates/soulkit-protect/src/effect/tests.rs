use std::cell::{Cell, RefCell};

use super::GameMode::{Adventure, Creative, Spectator, Survival};
use super::*;

const SPEED: &str = "minecraft:speed";

const GIVES: [Option<Given>; 1] = [Some(Given {
    level: 1,
    has_particles: true,
})];
const BLOCKS: [Option<Given>; 1] = [None];

/// A layer of this strength for so many ticks.
fn layer(level: u8, ticks: impl Into<Option<u32>>) -> Layer {
    let (ticks, flags) = (ticks.into(), 0);
    Layer {
        level,
        ticks,
        flags,
    }
}

/// A player and two plugins, 0 and 1, that both have effects on them.
struct Game {
    plugins: [Effects; 2],
    notes: [RefCell<Vec<Note>>; 2],
    mode: Cell<GameMode>,
    flies: Cell<bool>,
    speed: Cell<f32>,
    status: RefCell<Vec<Layer>>,
    now: Cell<u64>,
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
        self.0.flies.set(matches!(mode, Creative | Spectator));
    }
    fn may_fly(&self) -> Option<bool> {
        Some(self.0.flies.get())
    }
    fn set_may_fly(&self, may: bool) {
        self.0.flies.set(may);
    }
    fn walk_speed(&self) -> Option<f32> {
        Some(self.0.speed.get())
    }
    fn set_walk_speed(&self, speed: f32) {
        self.0.speed.set(speed);
    }
    fn fly_speed(&self) -> Option<f32> {
        Some(0.05)
    }
    fn set_fly_speed(&self, _: f32) {}
    fn status(&self) -> Option<Vec<(Arc<str>, Vec<Layer>)>> {
        Some(vec![(SPEED.into(), self.0.status.borrow().clone())])
    }
    fn set_status(&self, name: &str, layers: &[Layer]) {
        assert_eq!(name, SPEED);
        self.0.status.replace(layers.to_vec());
        // The game tells of it, and what a plugin does itself passes.
        assert!(self.0.plugins[self.1].hear_status(name, Change::Taken, self));
    }
    fn now(&self) -> u64 {
        self.0.now.get()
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
        assert_eq!(Word::read(&word.to_text()), Some(word.clone()));
        self.0.words.borrow_mut().push(word.clone());
        let other = 1 - self.1;
        self.0.plugins[other].hear(word, &Seen(self.0, other))
    }
    fn note(&self, new: Vec<Note>, number: u32) {
        let mut notes = self.0.notes[self.1].borrow_mut();
        notes.retain(|old| new.iter().all(|new| new.kind != old.kind));
        notes.extend(new);
        assert_eq!(Note::read(&Note::to_text(&*notes)).as_ref(), Some(&*notes));
        drop(notes);
        self.0.plugins[self.1].noted(number, self);
    }
}

impl Game {
    fn new() -> Self {
        Self {
            plugins: Default::default(),
            notes: Default::default(),
            mode: Cell::new(Survival),
            flies: Cell::new(false),
            speed: Cell::new(0.1),
            status: RefCell::default(),
            now: Cell::new(0),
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
        Seen(&game, 0).set_mode(saved);
        self.begin_again(game)
    }

    /// The players of this game go on with the notes of the one before.
    fn begin_again(self, game: Self) -> Self {
        for (plugin, notes) in self.notes.into_iter().enumerate() {
            game.plugins[plugin].resume(notes.into_inner(), &Seen(&game, plugin));
        }
        game
    }

    /// The status effect after a plugin wants these for it.
    fn status<const N: usize>(&self, plugin: usize, given: [Option<Given>; N]) -> Vec<Layer> {
        let status = given.map(|given| Status {
            name: SPEED.into(),
            given,
        });
        let wants = Wants {
            status: status.into(),
            ..Wants::default()
        };
        self.wants(plugin, &wants);
        self.status.borrow().clone()
    }

    /// Something of the game changes the status effect, if both plugins let it.
    fn changes(&self, change: Change) {
        if (0..2).all(|one| self.plugins[one].hear_status(SPEED, change, &Seen(self, one))) {
            self.status.replace(match change {
                Change::Given(layer) => vec![layer],
                Change::Taken => Vec::new(),
            });
        }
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
    assert!(game.notes[0].borrow()[0].is_over);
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
fn whether_somebody_flies_normally_changes_behind_an_effect() {
    let game = Game::new();
    let hears = |may| game.plugins[0].hear(Word::FlightBase(may), &Seen(&game, 0));
    let wants = |flight| {
        let wants = Wants {
            flight,
            ..Wants::default()
        };
        game.wants(0, &wants);
        game.flies.get()
    };
    assert!(!hears(true), "nothing holds");
    assert!(!wants(Some(false)));
    assert!(hears(true));
    assert!(!game.flies.get());
    assert!(wants(None));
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

#[test]
fn flight_goes_with_the_game_mode() {
    let game = Game::new();
    let flies = |mode, flight| {
        let wants = Wants {
            mode,
            flight,
            ..Wants::default()
        };
        game.wants(0, &wants);
        (game.mode.get(), game.flies.get())
    };
    assert_eq!(flies(Some(Creative), Some(false)), (Creative, false));
    Seen(&game, 0).set_mode(Creative);
    assert_eq!(
        flies(Some(Creative), Some(false)),
        (Creative, false),
        "again"
    );
    assert_eq!(flies(None, Some(true)), (Survival, true));
    assert_eq!(flies(None, None), (Survival, false));
    // Somebody else lets them fly, and gives them another game mode inside.
    game.flies.set(true);
    assert_eq!(flies(None, Some(false)), (Survival, false));
    Seen(&game, 0).set_mode(Creative);
    assert_eq!(flies(None, None), (Creative, true));
    Seen(&game, 0).set_mode(Survival);
    assert_eq!(flies(Some(Adventure), Some(false)), (Adventure, false));
    assert_eq!(
        flies(None, None),
        (Survival, false),
        "a new game mode took it"
    );
    Seen(&game, 0).set_mode(Spectator);
    assert_eq!(flies(None, Some(false)), (Spectator, true));
    assert_eq!(flies(None, None), (Spectator, true));
}

#[test]
fn a_speed_comes_back_after_two_plugins_and_a_crash() {
    let walks = |game: &Game, plugin, walk_speed| {
        let wants = Wants {
            walk_speed,
            ..Wants::default()
        };
        game.wants(plugin, &wants);
        game.speed.get().to_bits()
    };
    let is = f32::to_bits;
    let game = Game::new();
    game.speed.set(0.3);
    assert_eq!(walks(&game, 0, Some(5.0)), is(1.0));
    assert_eq!(walks(&game, 1, Some(0.5)), is(0.5));
    assert_eq!(
        walks(&game, 0, Some(5.0)),
        is(0.5),
        "the place entered last"
    );
    let after = Game::new();
    after.speed.set(0.5);
    let game = game.begin_again(after);
    assert_eq!(walks(&game, 0, None), is(0.3));
    assert_eq!(walks(&game, 1, None), is(0.3));
}

#[test]
fn a_status_effect_waits_while_another_one_holds() {
    let game = Game::new();
    game.status.replace(vec![layer(2, 100), layer(0, 900)]);
    assert_eq!(game.status(0, GIVES), [layer(1, None)]);
    game.now.set(60);
    assert_eq!(game.status(0, GIVES), [layer(1, None)]);
    assert_eq!(game.status(0, []), [layer(2, 40), layer(0, 840)]);
    // The time runs on inside, and milk ends only the earlier one.
    game.status(0, GIVES);
    game.now.set(200);
    assert_eq!(game.status(0, []), [layer(0, 700)]);
    game.status(0, GIVES);
    game.changes(Change::Taken);
    assert_eq!(*game.status.borrow(), [layer(1, None)]);
    assert_eq!(game.status(0, []), []);
    // What is given where nothing works comes later.
    assert_eq!(game.status(0, BLOCKS), []);
    game.changes(Change::Given(layer(0, 500)));
    game.changes(Change::Given(layer(3, 50)));
    game.changes(Change::Given(layer(0, 30)));
    assert_eq!(*game.status.borrow(), []);
    game.now.set(210);
    assert_eq!(game.status(0, []), [layer(3, 40), layer(0, 490)]);
    // Death ends all of them, and what holds is there again afterwards.
    game.status(0, GIVES);
    game.status.take();
    game.plugins[0].restart();
    assert_eq!(game.status(0, GIVES), [layer(1, None)]);
    assert_eq!(game.status(0, []), []);
}

#[test]
fn two_plugins_and_a_crash_lose_no_status_effect() {
    let game = Game::new();
    game.status.replace(vec![layer(0, 900)]);
    game.status(0, GIVES);
    assert_eq!(game.status(1, BLOCKS), []);
    game.changes(Change::Given(layer(4, 80)));
    assert_eq!(game.status(0, []), []);
    assert_eq!(game.status(1, []), [layer(4, 80), layer(0, 900)]);
    game.status(1, BLOCKS);
    let game = game.begin_again(Game::new());
    assert_eq!(game.status(1, []), [layer(4, 80), layer(0, 900)]);
}

#[test]
fn notes_of_the_version_before_are_read() {
    let old = "# The game mode.\nearlier = \"survival\"\nset = \"creative\"\nis-over = false\n";
    let note = Note {
        kind: Kind::Mode,
        earlier: Value::Mode(Survival),
        set: Value::Mode(Creative),
        is_over: false,
    };
    assert_eq!(Note::read(old), Some(vec![note.clone()]));
    let newer = Note::to_text([&note]) + "\n[\"size\"]\nearlier = \"1\"\n";
    assert_eq!(Note::read(&newer), Some(vec![note]));
    assert_eq!(Note::read(&old.replace("creative", "flying")), None);
    assert_eq!(Note::read(""), None);
}
