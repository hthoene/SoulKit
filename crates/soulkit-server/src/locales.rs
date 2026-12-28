//! Which languages the players of a server read, and who reads which.

use std::collections::HashMap;
use std::iter::once;

use soulkit::language::{self, Language};

/// The language of the console and of players whose language has no texts.
pub const ENGLISH: &str = "en_us";

/// What Minecraft has of English, the language alone: that of the countries, Anglish, Shakespeare's
/// and that of cats.
const ENGLISHES: [&str; 4] = ["en", "enp", "enws", "lol"];

/// Languages known at a time. Minecraft has about 130, but a client can send any name.
const MOST: usize = 200;

/// A language in the list of [`Locales`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place(u16);

impl Place {
    /// `en_us`, which is always there.
    pub const ENGLISH: Self = Self(u16::MAX);
}

/// The language of a player.
#[derive(Clone, Copy, Debug)]
pub struct Spoken {
    place: Place,
    /// The language alone, `de` for `de_at`.
    alone: Option<Place>,
    default: Option<Place>,
    /// How they count and write numbers.
    pub language: Language,
}

impl Spoken {
    /// The language itself.
    pub const fn place(self) -> Place {
        self.place
    }

    /// Where the server looks for a text, English aside.
    pub fn places(self) -> impl Iterator<Item = Place> {
        once(self.place).chain(self.alone).chain(self.default)
    }

    /// Whether texts from there are in the player's own language.
    pub fn speaks(self, place: Place) -> bool {
        place == self.place || self.alone == Some(place)
    }
}

#[derive(Debug)]
struct Locale {
    name: String,
    alone: Option<Place>,
    is_english: bool,
    language: Language,
}

/// The languages in the order they came, and who reads which.
#[derive(Debug, Default)]
pub struct Locales {
    all: Vec<Locale>,
    default: Option<Place>,
    /// Without those who read English.
    players: HashMap<u128, Place>,
}

impl Locales {
    fn get(&self, place: Place) -> Option<&Locale> {
        self.all.get(usize::from(place.0))
    }

    fn find(&self, name: &str) -> Option<Place> {
        let at = self.all.iter().position(|locale| locale.name == name)?;
        u16::try_from(at).ok().map(Place)
    }

    /// The place of a language and those that are new with it, the language alone first. `None`
    /// for English, for what is no language, and if there are too many.
    pub fn add(&mut self, name: &str) -> Option<(Place, Vec<Place>)> {
        let name = language::name(name).filter(|name| name != ENGLISH)?;
        if let Some(place) = self.find(&name) {
            return Some((place, Vec::new()));
        }
        let (alone, mut new) = match name.split_once('_') {
            Some((alone, _)) => {
                let (place, new) = self.add(alone)?;
                (Some(place), new)
            }
            None => (None, Vec::new()),
        };
        if self.all.len() >= MOST {
            return None;
        }
        let place = Place(u16::try_from(self.all.len()).ok()?);
        let language = Language::of(&name);
        let is_english = ENGLISHES.contains(&name.split('_').next().unwrap_or_default());
        self.all.push(Locale {
            name,
            alone,
            is_english,
            language,
        });
        new.push(place);
        Some((place, new))
    }

    /// All of them but English: first the one that stands in for others, then as they came.
    pub fn places(&self) -> impl Iterator<Item = Place> {
        let all = (0..u16::MAX).zip(&self.all).map(|(at, _)| Place(at));
        let others = all.filter(|place| Some(*place) != self.default);
        self.default.into_iter().chain(others)
    }

    /// The default if it is one that a kind of English must not get. The server would give it to
    /// them, since it does not know that they are English.
    pub fn foreign_default(&self, place: Place) -> Option<Place> {
        let is_english = |place| self.get(place).is_some_and(|locale| locale.is_english);
        self.default
            .filter(|&default| is_english(place) && !is_english(default))
    }

    /// Whether the server needs the English texts under this name as well.
    pub fn needs_english(&self, place: Place) -> bool {
        let is_alone = self.get(place).is_some_and(|locale| locale.alone.is_none());
        is_alone && self.foreign_default(place).is_some()
    }

    fn default_for(&self, place: Place) -> Option<Place> {
        let is_foreign = self.foreign_default(place).is_some();
        self.default.filter(|_| !is_foreign)
    }

    /// Where a player gets texts from that this language does not have, English aside.
    pub fn behind(&self, place: Place) -> Vec<Place> {
        let alone = self.get(place).and_then(|locale| locale.alone);
        let behind = alone.into_iter().chain(self.default_for(place));
        behind.filter(|other| *other != place).collect()
    }

    /// The name of a language, as its file has it.
    pub fn name(&self, place: Place) -> &str {
        self.get(place).map_or(ENGLISH, |locale| &locale.name)
    }

    /// How a language counts.
    pub fn language(&self, place: Place) -> Language {
        self.get(place)
            .map_or(Language::ENGLISH, |locale| locale.language)
    }

    /// Whether a player is known to read this language.
    pub fn is_known(&self, player: u128, name: &str) -> bool {
        match self.players.get(&player) {
            Some(place) => self.name(*place) == name,
            None => name == ENGLISH,
        }
    }

    /// A player reads this language, or English.
    pub fn set(&mut self, player: u128, place: Option<Place>) {
        if let Some(place) = place {
            self.players.insert(player, place);
        } else {
            self.players.remove(&player);
        }
    }

    /// What stands in for languages without texts; whether it is another one than before.
    pub fn set_default(&mut self, place: Option<Place>) -> bool {
        std::mem::replace(&mut self.default, place) != place
    }

    /// The language at this place.
    pub fn spoken(&self, place: Place) -> Option<Spoken> {
        let locale = self.get(place)?;
        Some(Spoken {
            place,
            alone: locale.alone,
            default: self.default_for(place),
            language: locale.language,
        })
    }

    /// The language of a player; `None` for English.
    pub fn of(&self, player: u128) -> Option<Spoken> {
        self.spoken(*self.players.get(&player)?)
    }
}
