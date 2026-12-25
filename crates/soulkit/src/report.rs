//! A file for whoever helps with a problem: which versions run, what an admin has set and what
//! went wrong last. It holds nothing about persons: no names, also none an admin has chosen, no
//! addresses, no paths and no free text.
//!
//! ```
//! use soulkit::command::caller::About;
//! use soulkit::config::{Section, Whole};
//! use soulkit::report::{self, AboutServer};
//!
//! soulkit::settings! {
//!     /// Settings of the zoo.
//!     struct Zoo {
//!         /// Animals at once.
//!         animals: u32 = 10 => Whole(0, 1000),
//!     }
//! }
//!
//! let about = About {
//!     version: "1.2.0".to_owned(),
//!     format: "native",
//!     server: "Soulshale 1.0 for Minecraft 26.1".to_owned(),
//! };
//! let server = AboutServer {
//!     system: "linux x86_64".to_owned(),
//!     plugins: vec![("zoo".to_owned(), "1.2.0".to_owned())],
//!     players: 3,
//! };
//! let mut text = report::begin("zoo", &about, &server);
//! text.push_str("\n[settings]\n");
//! report::differences(&mut text, &Zoo::default(), &Zoo { animals: 20 });
//! assert!(text.starts_with("zoo = \"1.2.0\"\nbuild = \"native\"\n"));
//! assert!(text.ends_with("\n[settings]\nanimals = 20\n"));
//! ```

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::time::SystemTime;

use crate::command::caller::About;
use crate::config::{Part, Section};
use crate::files::time_name;

/// So many kinds of trouble are kept; the oldest one goes first.
const MOST_TROUBLES: usize = 20;

/// What a report says about the server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AboutServer {
    /// The operating system and the kind of processor.
    pub system: String,
    /// The ids and versions of all plugins.
    pub plugins: Vec<(String, String)>,
    /// How many players are in the game.
    pub players: usize,
}

/// The beginning of a report in TOML: the plugin with this id, the server and its other plugins.
pub fn begin(plugin: &str, about: &About, server: &AboutServer) -> String {
    let mut out = String::new();
    // Writing to a text cannot fail.
    let _ = write!(
        out,
        "{plugin} = {:?}\nbuild = {:?}\nserver = {:?}\nsystem = {:?}\nplayers = {}\n\n[plugins]\n",
        about.version, about.format, about.server, server.system, server.players
    );
    for (id, version) in &server.plugins {
        let _ = writeln!(out, "{id:?} = {version:?}");
    }
    out
}

/// Adds the settings of `now` that are not as in `usual`, one in a line. A value is shown only if
/// it can tell nothing about anybody: a switch, a number or ids of the game. Settings below names
/// an admin has chosen are only counted.
pub fn differences<S: Section>(out: &mut String, usual: &S, now: &S) {
    let (known, usual) = (S::default().parts(""), usual.parts(""));
    let mut hidden = 0;
    for part in now.parts("") {
        for entry in &part.entries {
            if value(&usual, &part.path, &entry.name) == Some(&entry.value) {
                continue;
            }
            if value(&known, &part.path, &entry.name).is_none() {
                hidden += 1;
                continue;
            }
            let value = if !entry.marks.is_secret && is_harmless(&entry.value) {
                &*entry.value
            } else {
                "\"changed\""
            };
            let _ = writeln!(out, "{} = {value}", part.key(entry));
        }
    }
    if hidden > 0 {
        let _ = writeln!(out, "# And below names an admin has chosen: {hidden}");
    }
}

fn value<'p>(parts: &'p [Part], path: &str, name: &str) -> Option<&'p String> {
    let part = parts.iter().find(|part| part.path == path)?;
    let entry = part.entries.iter().find(|entry| entry.name == name)?;
    Some(&entry.value)
}

/// Whether a value can tell nothing about anybody. Everything else stays out, so that no new
/// setting can betray something.
fn is_harmless(value: &str) -> bool {
    let is_id = |id: &str| {
        let id = id.strip_prefix('"').and_then(|id| id.strip_suffix('"'));
        let id = id.map(|id| id.strip_prefix('#').unwrap_or(id));
        id.and_then(|id| id.strip_prefix("minecraft:"))
            .is_some_and(|id| {
                id.chars()
                    .all(|c| c.is_ascii_lowercase() || "_/".contains(c))
            })
    };
    let is_plain = |one: &str| {
        let one = one.trim();
        matches!(one, "true" | "false") || one.parse::<f64>().is_ok() || is_id(one)
    };
    let list = value
        .strip_prefix('[')
        .and_then(|list| list.strip_suffix(']'));
    value == "[]" || list.unwrap_or(value).split(',').all(is_plain)
}

/// Something that went wrong, once or several times.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Trouble {
    /// What did not work, in the plugin's own words.
    pub what: &'static str,
    /// The kind of error, never its text, which can hold names and paths.
    pub kind: String,
    /// How often.
    pub times: u64,
    /// When for the last time.
    pub last: SystemTime,
}

/// What went wrong last, in bounded memory.
///
/// ```
/// use std::time::SystemTime;
/// use soulkit::report::Troubles;
///
/// let mut troubles = Troubles::new();
/// for _ in 0..3 {
///     troubles.note("saving homes", "PermissionDenied".to_owned(), SystemTime::UNIX_EPOCH);
/// }
/// let mut text = String::new();
/// troubles.write(&mut text);
/// assert!(text.contains("what = \"saving homes\"\nkind = \"PermissionDenied\"\ntimes = 3\n"));
/// ```
#[derive(Clone, Debug, Default)]
pub struct Troubles(VecDeque<Trouble>);

impl Troubles {
    /// None yet.
    pub const fn new() -> Self {
        Self(VecDeque::new())
    }

    /// Notes something down. The same thing again is only counted.
    pub fn note(&mut self, what: &'static str, kind: String, now: SystemTime) {
        let known = self
            .0
            .iter()
            .position(|one| one.what == what && one.kind == kind);
        let times = known
            .and_then(|at| self.0.remove(at))
            .map_or(0, |one| one.times);
        if self.0.len() == MOST_TROUBLES {
            self.0.pop_front();
        }
        self.0.push_back(Trouble {
            what,
            kind,
            times: times + 1,
            last: now,
        });
    }

    /// What went wrong, the latest last.
    pub fn iter(&self) -> impl Iterator<Item = &Trouble> {
        self.0.iter()
    }

    /// Adds them to a report, each as `[[errors]]`; nothing if there are none. The times are UTC.
    pub fn write(&self, out: &mut String) {
        for one in &self.0 {
            let _ = write!(
                out,
                "\n[[errors]]\nwhat = {:?}\nkind = {:?}\ntimes = {}\nlast = {:?}\n",
                one.what,
                one.kind,
                one.times,
                time_name(one.last)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Id, Named, Table, Text, Whole};
    use crate::settings;

    settings! {
        /// A cage.
        struct Cage {
            /// Its size.
            size: u32 = 5 => Whole(1, 100),
        }
    }

    settings! {
        /// Settings of the zoo.
        struct Zoo {
            /// Who feeds the animals.
            keeper: String = String::new() => Text,
            /// What they get.
            food: String = "minecraft:apple".to_owned() => Id,
            /// How much each of them gets.
            portions: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new()
                => Table(Whole(0, 9), 9),
            cage: Cage,
            /// Those with a name.
            cages: Named<Cage> => cage,
        }
    }

    #[test]
    fn differences_name_nothing_an_admin_has_written() {
        let text = "keeper = 'Kim'\nfood = 'bread'\nportions = { Leo = 3 }\ncage.size = 7\n\
                    [cages.Leo]\nsize = 9";
        let (zoo, problems) = Zoo::parse("", text);
        assert_eq!(problems, []);
        let mut out = String::new();
        differences(&mut out, &Zoo::default(), &zoo);
        let shown = "keeper = \"changed\"\nfood = \"minecraft:bread\"\nportions = \"changed\"\n\
                     cage.size = 7\n# And below names an admin has chosen: 1\n";
        assert_eq!(out, shown);
        out.clear();
        differences(&mut out, &zoo, &zoo);
        assert_eq!(out, "");
    }

    #[test]
    fn only_switches_numbers_and_ids_are_shown() {
        for value in [
            "true",
            "-5",
            "0.5",
            "[]",
            "[1, 2]",
            "\"minecraft:stone\"",
            "\"#minecraft:logs\"",
            "[\"minecraft:a\", \"minecraft:b_c\"]",
        ] {
            assert!(is_harmless(value), "{value}");
        }
        for value in [
            "\"Kim\"",
            "[\"minecraft:a\", \"Kim\"]",
            "{ Kim = 5 }",
            "\"minecraft:a\", \"b",
            "\"zoo:kims_cage\"",
            "",
        ] {
            assert!(!is_harmless(value), "{value}");
        }
    }

    #[test]
    fn the_latest_troubles_stay_and_repeated_ones_are_counted() {
        let mut troubles = Troubles::new();
        for kind in 0..30 {
            troubles.note("feeding", "often".to_owned(), SystemTime::UNIX_EPOCH);
            troubles.note("feeding", kind.to_string(), SystemTime::UNIX_EPOCH);
        }
        assert_eq!(troubles.iter().count(), MOST_TROUBLES);
        let often = troubles.iter().find(|one| one.kind == "often").unwrap();
        assert_eq!(often.times, 30);
        assert_eq!(troubles.iter().last().unwrap().kind, "29");
    }
}
