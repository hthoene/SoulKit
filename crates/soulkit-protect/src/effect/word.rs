//! What plugins say to each other about a player, and what is noted down for the time after a
//! crash.

use std::fmt::Write as _;

use super::GameMode;
use super::value::{Kind, Value};

/// What two plugins say to each other about one player.
#[derive(Clone, Debug, PartialEq)]
pub enum Word {
    /// I am about to set this. Taken by whoever holds it: the earlier value lies there or is known
    /// there, and mine is the one that counts now.
    Begins(Kind),
    /// I do not hold this any more. With the earlier value, if it lay with me. Taken by whoever
    /// still holds it.
    Ends(Kind, Option<Value>),
    /// This is the player's normal game mode now. Taken by whoever has the earlier one.
    ModeBase(GameMode),
    /// The same for whether the player can fly in modes in which not everybody does.
    FlightBase(bool),
    /// I hold no time any more. Taken by whoever still does.
    TimeEnds,
    /// The same for the weather.
    WeatherEnds,
}

/// The note of an earlier value, for the next start after a crash.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// What it is about.
    pub kind: Kind,
    /// What the player had.
    pub earlier: Value,
    /// What is set instead.
    pub set: Value,
    /// Whether it has gone back already. The note still counts for a player whom the server
    /// saved before that.
    pub is_over: bool,
}

impl Word {
    /// As the plugins send it to each other.
    pub fn to_text(&self) -> String {
        match self {
            Self::Begins(kind) => format!("{kind} begins"),
            Self::Ends(kind, None) => format!("{kind} ends"),
            Self::Ends(kind, Some(value)) => format!("{kind} ends {value}"),
            Self::ModeBase(mode) => format!("game-mode base {}", mode.name()),
            Self::FlightBase(may) => format!("flight base {may}"),
            Self::TimeEnds => "time ends".into(),
            Self::WeatherEnds => "weather ends".into(),
        }
    }

    /// Reads [`Self::to_text`]; `None` for what this version does not know.
    pub fn read(text: &str) -> Option<Self> {
        match text {
            "time ends" => return Some(Self::TimeEnds),
            "weather ends" => return Some(Self::WeatherEnds),
            _ => {}
        }
        let (kind, rest) = text.split_once(' ')?;
        let kind = Kind::read(kind)?;
        let (what, value) = match rest.split_once(' ') {
            Some((what, value)) => (what, Some(kind.value(value)?)),
            None => (rest, None),
        };
        match (what, value) {
            ("begins", None) => Some(Self::Begins(kind)),
            ("ends", value) => Some(Self::Ends(kind, value)),
            ("base", Some(Value::Mode(mode))) => Some(Self::ModeBase(mode)),
            ("base", Some(Value::Flight(may))) => Some(Self::FlightBase(may)),
            _ => None,
        }
    }
}

impl Note {
    /// The notes of one player as a file.
    pub fn to_text<'a>(notes: impl IntoIterator<Item = &'a Self>) -> String {
        let mut text = String::from("# What this player gets back.\n");
        for note in notes {
            // Writing into a text does not fail.
            let _ = write!(
                text,
                "\n[\"{}\"]\nearlier = \"{}\"\nset = \"{}\"\nis-over = {}\n",
                note.kind, note.earlier, note.set, note.is_over
            );
        }
        text
    }

    /// Reads [`Self::to_text`]; `None` if something is missing or wrong. Kinds of a later version
    /// are left out. What stands before the first of them is about the game mode, as version 0.3
    /// wrote it.
    pub fn read(text: &str) -> Option<Vec<Self>> {
        let mut parts = vec![(Some(Kind::Mode), Vec::new())];
        for line in text.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix('[') {
                let name = name.trim_end_matches(']').trim().trim_matches('"');
                parts.push((Kind::read(name), Vec::new()));
            } else if let Some((key, value)) = line.split_once('=')
                && !line.starts_with('#')
                && let Some((_, lines)) = parts.last_mut()
            {
                lines.push((key.trim(), value.trim().trim_matches('"')));
            }
        }
        let mut notes = Vec::new();
        for (kind, lines) in parts {
            let Some(kind) = kind.filter(|_| !lines.is_empty()) else {
                continue;
            };
            let value = |name: &str| {
                let line = lines.iter().find(|(key, _)| *key == name);
                line.map(|(_, value)| *value)
            };
            notes.push(Self {
                earlier: kind.value(value("earlier")?)?,
                set: kind.value(value("set")?)?,
                is_over: value("is-over")? == "true",
                kind,
            });
        }
        (!notes.is_empty()).then_some(notes)
    }
}
