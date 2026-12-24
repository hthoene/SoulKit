//! What a place does with a player as long as they are there: game mode, flight, speeds, status
//! effects, time, weather, healing and feeding. Applied, compared and taken back again.
//!
//! What the player had before is noted down before anything else is set, so that it comes back
//! after a crash as well. Two plugins that both do this hand it over to each other in few
//! [`Word`]s: the place entered last wins, and in the end the player has what they had before both.

mod value;
mod word;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub use value::{Kind, Layer, Value};
pub use word::{Note, Word};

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

/// What a place does with one status effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// Its name with the namespace, such as `minecraft:speed`.
    pub name: Arc<str>,
    /// How it holds while there; `None`: it does not work there.
    pub given: Option<Given>,
}

/// How a status effect holds at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Given {
    /// Its strength; 0 is level I.
    pub level: u8,
    /// Whether its particles show.
    pub has_particles: bool,
}

/// What holds for a player at a place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wants {
    /// The game mode while there.
    pub mode: Option<GameMode>,
    /// Whether they can fly; `None`: as they could before. Spectators always can.
    pub flight: Option<bool>,
    /// How fast they walk, from -1 to 1. The game's own speed is 0.1.
    pub walk_speed: Option<f32>,
    /// How fast they fly, from -1 to 1. The game's own speed is 0.05.
    pub fly_speed: Option<f32>,
    /// Status effects, each of them once.
    pub status: Vec<Status>,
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

/// The player, as far as effects need them, and whoever listens. A player who is gone answers
/// `None` and lets everything pass.
pub trait Stage {
    /// The present game mode.
    fn mode(&self) -> Option<GameMode>;
    /// Sets the game mode.
    fn set_mode(&self, mode: GameMode);
    /// Whether they can fly at present.
    fn may_fly(&self) -> Option<bool>;
    /// Lets them fly, or takes that away.
    fn set_may_fly(&self, may: bool);
    /// How fast they walk.
    fn walk_speed(&self) -> Option<f32>;
    /// Sets how fast they walk.
    fn set_walk_speed(&self, speed: f32);
    /// How fast they fly.
    fn fly_speed(&self) -> Option<f32>;
    /// Sets how fast they fly.
    fn set_fly_speed(&self, speed: f32);
    /// The status effects they have, by name.
    fn status(&self) -> Option<Vec<(Arc<str>, Vec<Layer>)>>;
    /// Sets one status effect in place of all layers there are of it.
    fn set_status(&self, name: &str, layers: &[Layer]);
    /// A clock in ticks, by which status effects run out that are put away.
    fn now(&self) -> u64;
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
    /// Notes it down where it outlasts a crash, in place of earlier notes about the same, and
    /// calls [`Effects::noted`] with this number afterwards.
    fn note(&self, notes: Vec<Note>, number: u32);
}

/// The effects one plugin has on one player at the moment. Nothing is locked while the [`Stage`]
/// is asked.
#[derive(Debug, Default)]
pub struct Effects(Mutex<Held>);

#[derive(Debug, Default)]
struct Held {
    /// What comes back afterwards, in the order of its [`Kind`].
    slots: Vec<Slot>,
    /// The number of the last notes.
    noted: u32,
    /// Whether a status effect is being set, so that its change is ours.
    is_setting: bool,
    time: Option<Time>,
    weather: Option<Weather>,
    heal: Pace,
    feed: Pace,
    is_safe: bool,
}

/// One thing that is held.
#[derive(Clone, Debug)]
struct Slot {
    kind: Kind,
    value: Value,
    /// The earlier one; `None` if it lies with another plugin. A status effect also has here what
    /// the player got meanwhile.
    earlier: Option<Value>,
    /// The tick from which on the earlier one runs out.
    since: u64,
    /// The value is set only once the notes with this number are written.
    waits_for: Option<u32>,
    /// Another plugin has set its own value over it.
    is_covered: bool,
    /// The player does not have the value any more, or not yet.
    is_lost: bool,
}

/// How a status effect of a player is about to change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Somebody or something gives it to them.
    Given(Layer),
    /// It is taken from them, such as by milk or a command.
    Taken,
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
        let holds = !held.slots.is_empty();
        drop(held);

        if time != wants.time && (wants.time.is_some() || !stage.say(Word::TimeEnds)) {
            stage.show_time(wants.time);
        }
        if weather != wants.weather && (wants.weather.is_some() || !stage.say(Word::WeatherEnds)) {
            stage.show_weather(wants.weather);
        }
        let wanted = wants.values();
        if holds || !wanted.is_empty() {
            self.change(wanted, stage);
        }
    }

    /// Takes back what is not wanted any more, and holds the rest from now on.
    fn change(&self, wanted: Vec<(Kind, Value)>, stage: &impl Stage) {
        let now = stage.now();
        let mut held = self.held();
        let is_over = |slot: &mut Slot| !wanted.iter().any(|(kind, _)| *kind == slot.kind);
        let over: Vec<Slot> = held.slots.extract_if(.., is_over).collect();
        drop(held);
        let mut notes: Vec<Note> = Vec::new();
        for slot in over {
            notes.extend(end(&slot, now, self, stage));
        }

        // What the player has now is asked for before anything is set, because a new game mode
        // changes who flies.
        let mut status = None;
        let mut begins = Vec::new();
        for (kind, value) in wanted {
            let before = self.slot(&kind);
            let (earlier, since) = match before {
                Some(slot) if slot.value == value => continue,
                Some(slot) => {
                    stage.say(Word::Begins(kind.clone()));
                    (slot.earlier, slot.since)
                }
                None => {
                    let Some(present) = earlier(&kind, &mut status, stage) else {
                        continue;
                    };
                    let is_known = stage.say(Word::Begins(kind.clone()));
                    ((!is_known).then_some(present), now)
                }
            };
            begins.push((kind, value, earlier, since));
        }
        let mut begun = Vec::new();
        for (kind, value, earlier, since) in begins {
            begun.push(self.hold(kind, value, earlier, since));
        }
        self.settle(begun, notes, stage);
    }

    /// The slot of this kind as it is now.
    fn slot(&self, kind: &Kind) -> Option<Slot> {
        let held = self.held();
        held.slots.iter().find(|slot| slot.kind == *kind).cloned()
    }

    /// Holds a value from now on, without setting it yet.
    fn hold(&self, kind: Kind, value: Value, earlier: Option<Value>, since: u64) -> Slot {
        let slot = Slot {
            kind,
            value,
            earlier,
            since,
            waits_for: None,
            is_covered: false,
            is_lost: true,
        };
        let mut held = self.held();
        held.slots.retain(|other| other.kind != slot.kind);
        let at = held.slots.partition_point(|other| other.kind < slot.kind);
        held.slots.insert(at, slot.clone());
        slot
    }

    /// Notes down the earlier values of what has just begun, and sets what has none here at once.
    fn settle(&self, begun: Vec<Slot>, mut notes: Vec<Note>, stage: &impl Stage) {
        let now = stage.now();
        for slot in begun {
            notes.extend(slot.note(now));
        }
        let mut held = self.held();
        held.noted = held.noted.wrapping_add(1);
        let number = held.noted;
        for slot in &mut held.slots {
            let is_noted = |note: &Note| note.kind == slot.kind && !note.is_over;
            if slot.is_lost && notes.iter().any(is_noted) {
                slot.waits_for = Some(number);
            }
        }
        drop(held);
        self.keep(stage);
        if !notes.is_empty() {
            stage.note(notes, number);
        }
    }

    /// Sets whatever of what counts here the player does not have.
    fn keep(&self, stage: &impl Stage) {
        // Copied, because setting something can lead to questions.
        let slots = self.held().slots.clone();
        for slot in slots {
            if slot.waits_for.is_some() || slot.is_covered {
                continue;
            }
            let has_gone = match (&slot.kind, &slot.value) {
                // Spectators would fall out of the world. Their next game mode decides anew.
                (Kind::Flight, Value::Flight(may)) => {
                    stage.mode() != Some(GameMode::Spectator)
                        && stage.may_fly().is_some_and(|now| now != *may)
                }
                (Kind::WalkSpeed, value) => stage
                    .walk_speed()
                    .is_some_and(|now| Value::Speed(now) != *value),
                (Kind::FlySpeed, value) => stage
                    .fly_speed()
                    .is_some_and(|now| Value::Speed(now) != *value),
                // A command inside counts, and only a death ends a status effect unheard.
                _ => slot.is_lost,
            };
            if has_gone {
                self.set(&slot.kind, &slot.value, stage);
            }
            let mut held = self.held();
            if let Some(slot) = held.slots.iter_mut().find(|one| one.kind == slot.kind) {
                slot.is_lost = false;
            }
        }
    }

    fn set(&self, kind: &Kind, value: &Value, stage: &impl Stage) {
        match (kind, value) {
            (_, Value::Mode(mode)) => stage.set_mode(*mode),
            (_, Value::Flight(may)) => stage.set_may_fly(*may),
            (Kind::FlySpeed, Value::Speed(speed)) => stage.set_fly_speed(*speed),
            (_, Value::Speed(speed)) => stage.set_walk_speed(*speed),
            (Kind::Status(name), Value::Status(layers)) => {
                self.held().is_setting = true;
                stage.set_status(name, layers);
                self.held().is_setting = false;
            }
            (_, Value::Status(_)) => {}
        }
    }

    /// The notes with this number are written: what waited for them is set now.
    pub fn noted(&self, number: u32, stage: &impl Stage) {
        let mut held = self.held();
        for slot in &mut held.slots {
            // Numbers begin again some day.
            let is_written = |one: &mut u32| number.wrapping_sub(*one) < u32::MAX / 2;
            slot.waits_for.take_if(is_written);
        }
        drop(held);
        self.keep(stage);
    }

    /// Goes on with notes from before a crash. `false` if one of them has no meaning any more,
    /// because the player has their earlier value already.
    pub fn resume(&self, notes: Vec<Note>, stage: &impl Stage) -> bool {
        let (now, mut status) = (stage.now(), None);
        let mut all_count = true;
        for note in notes {
            let present = present(&note.kind, &mut status, stage);
            let is_set = present.is_some_and(|present| present.is_set_as(&note.set));
            if note.is_over && !is_set {
                all_count = false;
                continue;
            }
            let kind = note.kind.clone();
            self.hold(note.kind, note.set, Some(note.earlier), now);
            let mut held = self.held();
            for slot in held.slots.iter_mut().filter(|slot| slot.kind == kind) {
                slot.is_lost = !is_set;
            }
        }
        all_count
    }

    /// Another plugin says something about this player. Answers whether it is taken.
    pub fn hear(&self, word: Word, stage: &impl Stage) -> bool {
        match word {
            Word::TimeEnds => {
                let time = self.held().time;
                if time.is_some() {
                    stage.show_time(time);
                }
                time.is_some()
            }
            Word::WeatherEnds => {
                let weather = self.held().weather;
                if weather.is_some() {
                    stage.show_weather(weather);
                }
                weather.is_some()
            }
            Word::Begins(kind) => {
                let mut held = self.held();
                let slot = held.slots.iter_mut().find(|slot| slot.kind == kind);
                slot.map(|slot| slot.is_covered = true).is_some()
            }
            Word::Ends(kind, given) => {
                let Some(slot) = self.slot(&kind) else {
                    return false;
                };
                let now = stage.now();
                let own = slot
                    .earlier
                    .map(|own| own.after(now.saturating_sub(slot.since)));
                let earlier = match own {
                    Some(own) => Some(own.with(given)),
                    None => given,
                };
                let begun = self.hold(kind, slot.value, earlier, now);
                self.settle(vec![begun], Vec::new(), stage);
                true
            }
            Word::ModeBase(base) => {
                let slot = self.slot(&Kind::Mode);
                let Some(slot) = slot.filter(|slot| slot.earlier.is_some()) else {
                    return false;
                };
                let (base, now) = (Some(Value::Mode(base)), stage.now());
                let mut held = self.held();
                for slot in held.slots.iter_mut().filter(|slot| slot.kind == Kind::Mode) {
                    slot.earlier.clone_from(&base);
                }
                drop(held);
                let slot = Slot {
                    earlier: base,
                    ..slot
                };
                self.settle(Vec::new(), slot.note(now).into_iter().collect(), stage);
                true
            }
        }
    }

    /// A status effect of the player is about to change. Answers whether that may happen: what is
    /// given at a place stays, and what comes meanwhile waits until the player leaves.
    pub fn hear_status(&self, name: &str, change: Change, stage: &impl Stage) -> bool {
        let mut held = self.held();
        if held.is_setting || held.slots.is_empty() {
            return true;
        }
        let is_it = |slot: &&mut Slot| matches!(&slot.kind, Kind::Status(own) if **own == *name);
        let Some(slot) = held.slots.iter_mut().find(is_it) else {
            return true;
        };
        if slot.is_covered {
            return true;
        }
        let now = stage.now();
        let passed = now.saturating_sub(std::mem::replace(&mut slot.since, now));
        let earlier = slot.earlier.take().map(|earlier| earlier.after(passed));
        let (may, is_noted) = match change {
            Change::Given(new) => {
                let given = Value::Status(vec![new]);
                slot.earlier = Some(match earlier {
                    Some(earlier) => earlier.with(Some(given)),
                    None => given,
                });
                (false, new.flags & Layer::AMBIENT == 0)
            }
            Change::Taken => {
                slot.earlier = earlier.map(|_| Value::Status(Vec::new()));
                (slot.waits_for.is_some(), true)
            }
        };
        // A beacon would lead to a file every few seconds.
        let note = slot.note(now).filter(|_| is_noted);
        drop(held);
        if let Some(note) = note {
            self.settle(Vec::new(), vec![note], stage);
        }
        may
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

    /// Whether a status effect holds, so that [`Self::hear_status`] has a say.
    pub fn has_status(&self) -> bool {
        let held = self.held();
        // They stand behind everything else.
        let last = held.slots.last();
        last.is_some_and(|slot| matches!(slot.kind, Kind::Status(_)))
    }

    /// Whether anything holds.
    pub fn has_any(&self) -> bool {
        let held = self.held();
        !held.slots.is_empty() || held.time.is_some() || held.weather.is_some() || {
            held.heal.steps.is_some() || held.feed.steps.is_some()
        }
    }

    /// The player has come back to life: the seconds count anew, and of status effects nothing is
    /// left, neither of those that hold nor of earlier ones.
    pub fn restart(&self) {
        let mut held = self.held();
        for slot in &mut held.slots {
            if let Kind::Status(_) = slot.kind {
                slot.is_lost = true;
                slot.earlier = slot.earlier.take().map(|_| Value::Status(Vec::new()));
            }
        }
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

impl Wants {
    /// What comes back afterwards, in the order of its [`Kind`].
    fn values(&self) -> Vec<(Kind, Value)> {
        let mut values = Vec::new();
        values.extend(self.mode.map(|mode| (Kind::Mode, Value::Mode(mode))));
        values.extend(self.flight.map(|may| (Kind::Flight, Value::Flight(may))));
        let speed = |speed: f32| Value::Speed(speed.clamp(-1.0, 1.0));
        values.extend(self.walk_speed.map(|by| (Kind::WalkSpeed, speed(by))));
        values.extend(self.fly_speed.map(|by| (Kind::FlySpeed, speed(by))));
        values.extend(self.status.iter().map(|status| {
            let layers = status.given.map(|given| Layer {
                level: given.level,
                ticks: None,
                flags: if given.has_particles {
                    0
                } else {
                    Layer::HIDES_PARTICLES
                },
            });
            let value = Value::Status(layers.into_iter().collect());
            (Kind::Status(Arc::clone(&status.name)), value)
        }));
        values
    }
}

impl Slot {
    /// What is noted down of it; nothing if the earlier value lies elsewhere.
    fn note(&self, now: u64) -> Option<Note> {
        let earlier = self.earlier.clone()?;
        Some(Note {
            kind: self.kind.clone(),
            earlier: earlier.after(now.saturating_sub(self.since)),
            set: self.value.clone(),
            is_over: false,
        })
    }
}

/// The status effects of a player, asked for only once.
type Read = Option<Option<Vec<(Arc<str>, Vec<Layer>)>>>;

/// What the player has; `None` if they are gone.
fn present(kind: &Kind, status: &mut Read, stage: &impl Stage) -> Option<Value> {
    match kind {
        Kind::Mode => stage.mode().map(Value::Mode),
        Kind::Flight => stage.may_fly().map(Value::Flight),
        Kind::WalkSpeed => stage.walk_speed().map(Value::Speed),
        Kind::FlySpeed => stage.fly_speed().map(Value::Speed),
        Kind::Status(name) => {
            let all = status.get_or_insert_with(|| stage.status()).as_ref()?;
            let own = all.iter().find(|(one, _)| one == name);
            let layers = own.map(|(_, layers)| layers.clone());
            Some(Value::Status(layers.unwrap_or_default()))
        }
    }
}

/// What the player is to get back later.
fn earlier(kind: &Kind, status: &mut Read, stage: &impl Stage) -> Option<Value> {
    Some(match present(kind, status, stage)? {
        Value::Flight(may) => Value::Flight(may && !flies_anyway(stage)),
        value => value,
    })
}

/// Whether the present game mode lets the player fly.
fn flies_anyway(stage: &impl Stage) -> bool {
    matches!(stage.mode(), Some(GameMode::Creative | GameMode::Spectator))
}

/// Holds something no longer: hands the earlier value over, or gives it back. Answers the note
/// about that.
fn end(slot: &Slot, now: u64, effects: &Effects, stage: &impl Stage) -> Option<Note> {
    let note = slot.note(now);
    let earlier = note.as_ref().map(|note| note.earlier.clone());
    let is_taken = stage.say(Word::Ends(slot.kind.clone(), earlier));
    let note = note?;
    if !is_taken {
        let back = match note.earlier {
            Value::Flight(may) => &Value::Flight(may || flies_anyway(stage)),
            ref value => value,
        };
        effects.set(&slot.kind, back, stage);
    }
    Some(Note {
        is_over: true,
        ..note
    })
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

#[cfg(test)]
mod tests;
