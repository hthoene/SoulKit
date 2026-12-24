//! Settings of another plugin in YAML, for plugins that take over the files of the one admins come
//! from.
//!
//! Most of our settings have the name they have there, so each finds its value by itself, also one
//! that comes with a later version. [`Names`] says the rest: other names, and what has no
//! counterpart. **Nothing is left out silently:** whatever does not come over is told with its
//! line and the reason.
//!
//! ```
//! use soulkit::config::{Switch, Whole};
//! use soulkit::foreign::{Foreign, Names};
//! use soulkit::settings;
//!
//! settings! {
//!     /// Plots.
//!     pub struct Plots {
//!         /// Blocks along a side.
//!         size: u32 = 42 => Whole(1, 1000),
//!         /// Whether there are signs.
//!         has_signs: bool = true => Switch,
//!     }
//! }
//!
//! let names = Names { renamed: &[("create-signs", "has-signs")], ..Names::default() };
//! let text = "size: 20\ncreate-signs: off\nspeed: 7\n";
//! let old = Foreign::read("old/config.yml", text).unwrap();
//! let mut lost = Vec::new();
//! let plots = old.over(&Plots::default(), &names, &mut lost);
//! assert_eq!((plots.size, plots.has_signs), (20, false));
//! assert_eq!((lost.len(), lost[0].line, lost[0].key.as_str()), (1, Some(3), "speed"));
//! ```

pub mod yaml;

use std::collections::BTreeMap;

use crate::config::{Rule as _, Section, Text as Quoted};
use crate::files::Problem;
use crate::message::Message;
use yaml::{Damage, Piece, Placed, Yaml};

/// The entries of a file or of a part of one.
#[derive(Clone, Debug, Default)]
pub struct Foreign {
    file: String,
    /// The key of this part; empty for the whole file.
    path: String,
    entries: Vec<Entry>,
}

/// A key with its value.
#[derive(Clone, Debug)]
pub struct Entry {
    /// The key, without those around it.
    pub key: String,
    /// Its line, counted from 1.
    pub line: usize,
    /// What it says.
    pub value: Value,
}

/// What a key says.
#[derive(Clone, Debug)]
pub enum Value {
    /// `null` or no value at all.
    Nothing,
    /// A single value.
    Text {
        /// The text without quotes.
        content: String,
        /// Whether it stands there without quotes, so that it can be a number or a switch.
        is_plain: bool,
    },
    /// Several values.
    List(Vec<Self>),
    /// Entries below the key.
    Map(Vec<Entry>),
}

/// How the settings of the other plugin differ from ours.
#[derive(Clone, Copy, Debug, Default)]
pub struct Names {
    /// Settings with another name here: theirs, and ours.
    pub renamed: &'static [(&'static str, &'static str)],
    /// Settings that do not exist here: the name, the value nobody has to know about, and the text
    /// with the reason.
    pub others: &'static [(&'static str, &'static str, &'static str)],
    /// Values that only say what our default says: our name, and the value.
    pub defaults: &'static [(&'static str, &'static str)],
    /// Tables without a counterpart about which nothing has to be said, because the setting they
    /// belong to stands in `others`.
    pub silent: &'static [&'static str],
    /// Settings of ours that only the main file can have, if this is the file of a part, such as a
    /// world.
    pub only_main: &'static [&'static str],
}

/// Every setting with its value as it stands in a file of ours.
pub fn values(settings: &impl Section) -> BTreeMap<String, String> {
    let parts = settings.parts("").into_iter();
    let entries = parts.flat_map(|part| {
        let path = part.path;
        let entries = part.entries.into_iter();
        entries.map(move |entry| (joined(&path, &entry.name), entry.value))
    });
    entries.collect()
}

/// The settings with another value, written as in a file of ours; `None` if it is wrong.
pub fn with<S: Section>(settings: &S, key: &str, value: &str) -> Option<S> {
    let (settings, problems) = S::read_over(settings, "", &format!("{key} = {value}"));
    problems.is_empty().then_some(settings)
}

impl Foreign {
    /// Reads the text of a file; `file` stands before each problem.
    pub fn read(file: &str, text: &str) -> Result<Self, Box<Problem>> {
        let mut yaml = Yaml::new(text);
        let mut read = || match yaml.begin()? {
            Some((Piece::Map, _)) => {
                let entries = map(&mut yaml)?;
                yaml.finish()?;
                Ok(entries)
            }
            Some((Piece::Text(text), _)) if text.is_nothing() => Ok(Vec::new()),
            Some((_, line)) => Err(Damage::new(line, "common.yaml.not-key")),
            None => Ok(Vec::new()),
        };
        let entries = read().map_err(|damage: Damage| {
            let line = (damage.line > 0).then_some(damage.line);
            Box::new(Problem {
                line,
                ..Problem::of(file, damage.what)
            })
        })?;
        Ok(Self {
            file: file.to_owned(),
            path: String::new(),
            entries,
        })
    }

    /// Whether nothing stands there.
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The entries in the order of the file.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The value below these keys.
    pub fn get(&self, path: &[&str]) -> Option<&Value> {
        let (last, above) = path.split_last()?;
        let find =
            |entries: &'_ [Entry], key: &str| entries.iter().position(|entry| entry.key == key);
        let mut entries = &*self.entries;
        for key in above {
            let Value::Map(next) = &entries[find(entries, key)?].value else {
                return None;
            };
            entries = next;
        }
        Some(&entries[find(entries, last)?].value)
    }

    /// What stands below a key of this part; empty if that is no table.
    #[must_use]
    pub fn part(&self, key: &str) -> Self {
        let found = self.entries.iter().find(|entry| entry.key == key);
        let entries = match found.map(|entry| &entry.value) {
            Some(Value::Map(entries)) => entries.clone(),
            _ => Vec::new(),
        };
        Self {
            file: self.file.clone(),
            path: joined(&self.path, key),
            entries,
        }
    }

    /// The same without the entries with these keys.
    #[must_use]
    pub fn without(mut self, keys: &[&str]) -> Self {
        self.entries.retain(|entry| !keys.contains(&&*entry.key));
        self
    }

    /// Something wrong with a key of this part.
    pub fn problem(&self, key: &str, line: usize, what: Message) -> Problem {
        Problem {
            file: self.file.clone(),
            line: Some(line),
            key: joined(&self.path, key),
            what,
        }
    }

    /// All single values and lists: the key, the line, and what stands there.
    fn all(&self) -> impl Iterator<Item = (String, &Entry)> {
        // From behind, so that the first entry is the next one.
        let entries = self.entries.iter().rev();
        let mut open: Vec<_> = entries.map(|entry| (entry.key.clone(), entry)).collect();
        std::iter::from_fn(move || {
            let (key, entry) = open.pop()?;
            if let Value::Map(below) = &entry.value {
                let below = below.iter().rev();
                open.extend(below.map(|entry| (joined(&key, &entry.key), entry)));
            }
            Some((key, entry))
        })
    }

    /// Our settings as this part has them, on top of `base`. What cannot be taken over goes to
    /// `lost`.
    pub fn over<S: Section>(&self, base: &S, names: &Names, lost: &mut Vec<Problem>) -> S {
        let mut settings = base.clone();
        let known = values(&S::default());
        // The tables that are settings of ours as a whole: what is in them is done.
        let mut done: Option<String> = None;
        for (key, entry) in self.all() {
            if done.as_ref().is_some_and(|done| is_within(&key, done)) {
                continue;
            }
            let renamed = names.renamed.iter().find(|(old, _)| *old == key);
            let ours = renamed
                .filter(|_| !known.contains_key(&key))
                .map_or(&*key, |(_, new)| new);
            let Some(default) = known.get(ours) else {
                if let Some(why) = names.missing(&key, &entry.value) {
                    lost.push(self.problem(&key, entry.line, Message::new(why)));
                }
                continue;
            };
            done = matches!(entry.value, Value::Map(_)).then(|| key.clone());
            if names.defaults.contains(&(ours, &*entry.value.shown())) {
                continue;
            }
            let mut problem = |what| lost.push(self.problem(&key, entry.line, what));
            let Some(next) = taken(&settings, ours, default, &entry.value, &mut problem) else {
                continue;
            };
            if !names.only_main.contains(&ours) {
                settings = next;
            } else if values(&next) != values(&settings) {
                problem(Message::new("common.config.only-main"));
            }
        }
        settings
    }
}

impl Value {
    /// The text of a single value.
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text { content, .. } => Some(content),
            _ => None,
        }
    }

    /// Whether it is one of the words for yes and no in YAML files.
    pub fn is_on(&self) -> Option<bool> {
        Some(switch(self.text()?)? == "true")
    }

    /// It in one line for a message: texts without quotes, `[…]` and `{…}` for more.
    pub fn shown(&self) -> String {
        match self {
            Self::Text { content, .. } => content.clone(),
            Self::Nothing => String::new(),
            Self::List(list) if list.is_empty() => "[]".to_owned(),
            Self::List(_) => "[…]".to_owned(),
            Self::Map(map) if map.is_empty() => "{}".to_owned(),
            Self::Map(_) => "{…}".to_owned(),
        }
    }
}

impl Names {
    /// Why a setting is missing here, if somebody has to know.
    fn missing(&self, key: &str, value: &Value) -> Option<&'static str> {
        let text = value.shown();
        let shown = switch(&text).unwrap_or(&text);
        if let Some((_, usual, why)) = self.others.iter().find(|(other, ..)| *other == key) {
            return (shown != *usual).then_some(why);
        }
        // What is off or empty changes nothing, and tables are gone through.
        let is_nothing = matches!(shown, "" | "false" | "[]") || matches!(value, Value::Map(_));
        let is_silent = self.silent.iter().any(|table| is_within(key, table));
        (!is_nothing && !is_silent).then_some("common.foreign.unknown")
    }
}

/// The entries of a map, behind its beginning.
fn map(yaml: &mut Yaml<'_>) -> Result<Vec<Entry>, Damage> {
    let mut entries = Vec::new();
    while let Some((key, line)) = yaml.key()? {
        let first = yaml.next_piece()?;
        entries.push(Entry {
            key: key.content.into_owned(),
            line,
            value: value(yaml, first)?,
        });
    }
    Ok(entries)
}

/// The value that begins with this piece. How deep it can be is limited by the reader.
fn value<'a>(yaml: &mut Yaml<'a>, first: Placed<'a>) -> Result<Value, Damage> {
    Ok(match first.0 {
        Piece::Text(text) if text.is_nothing() => Value::Nothing,
        Piece::Text(text) => Value::Text {
            is_plain: text.is_plain(),
            content: text.content.into_owned(),
        },
        Piece::Map => Value::Map(map(yaml)?),
        Piece::List | Piece::End => {
            let mut list = Vec::new();
            loop {
                let next = yaml.next_piece()?;
                if matches!(next.0, Piece::End) {
                    break Value::List(list);
                }
                list.push(value(yaml, next)?);
            }
        }
    })
}

/// The settings with a value of the old file. What of it is wrong is told to `problem`; `None` if
/// nothing of it can be used.
fn taken<S: Section>(
    settings: &S,
    key: &str,
    default: &str,
    value: &Value,
    problem: &mut impl FnMut(Message),
) -> Option<S> {
    let wrong = |value: &str| Message::new("common.foreign.wrong").arg(value);
    // Single entries of a list or table can be wrong; the others still count.
    let mut entries = |entries: Vec<(String, &Value)>, [open, close]: [char; 2]| {
        let mut right = Vec::new();
        for (name, value) in entries {
            let written = written(value)
                .into_iter()
                .map(|value| name.clone() + &value);
            let fits = |entry: &String| with(settings, key, &format!("{open}{entry}{close}"));
            match { written }.find(|entry| fits(entry).is_some()) {
                Some(entry) => right.push(entry),
                None => problem(wrong(&(name + &value.shown()))),
            }
        }
        let all = with(settings, key, &format!("{open}{}{close}", right.join(", ")));
        if all.is_none() {
            problem(Message::new("common.foreign.too-many"));
        }
        all
    };
    match value {
        Value::Nothing => None,
        Value::List(list) if default.starts_with('[') => {
            let list = list.iter().map(|value| (String::new(), value));
            entries(list.collect(), ['[', ']'])
        }
        Value::Map(map) if default.starts_with('{') => {
            let map = map.iter();
            let map = map.map(|entry| (format!("{} = ", quoted(&entry.key)), &entry.value));
            entries(map.collect(), ['{', '}'])
        }
        value => {
            let mut written = written(value).into_iter();
            let next = written.find_map(|value| with(settings, key, &value));
            if next.is_none() {
                problem(wrong(&value.shown()));
            }
            next
        }
    }
}

/// What a value can be in our file, the likeliest first.
fn written(value: &Value) -> Vec<String> {
    let Value::Text { content, is_plain } = value else {
        return Vec::new();
    };
    let mut all = Vec::new();
    if *is_plain {
        all.extend(switch(content).map(str::to_owned));
        all.extend(content.parse::<i64>().ok().map(|number| number.to_string()));
        let decimal = content.parse::<f64>().ok();
        all.extend(decimal.map(|number| format!("{number:?}")));
    }
    // Names of blocks and items may stand there in capitals.
    all.extend([quoted(content), quoted(&content.to_lowercase())]);
    all
}

/// The words that mean yes and no in YAML files.
fn switch(text: &str) -> Option<&'static str> {
    match &*text.to_ascii_lowercase() {
        "true" | "yes" | "on" => Some("true"),
        "false" | "no" | "off" => Some("false"),
        _ => None,
    }
}

fn quoted(text: &str) -> String {
    Quoted.write(&text.to_owned())
}

fn joined(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

/// Whether a key is that of a table or stands below it.
fn is_within(key: &str, table: &str) -> bool {
    let rest = key.strip_prefix(table);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;
    use crate::config::{Id, List, Switch, Table, Text, Whole};
    use crate::settings;

    settings! {
        /// A zoo.
        struct Zoo {
            /// How many come at once.
            guests: u32 = 5 => Whole(1, 100),
            /// Which animals there are.
            animals: Vec<String> = Vec::new() => List(Text, 3),
            /// What they eat.
            food: BTreeMap<String, String> = BTreeMap::new() => Table(Text, 3),
            gate: Gate,
        }
    }

    settings! {
        /// The way in.
        struct Gate {
            /// Whether it is open.
            is_open: bool = true => Switch,
            /// Of what it is made.
            block: String = "minecraft:stone".to_owned() => Id,
        }
    }

    const NAMES: Names = Names {
        renamed: &[("visitors", "guests")],
        others: &[("statistics.on", "true", "zoo.no-statistics")],
        defaults: &[("gate.block", "null")],
        silent: &["statistics"],
        only_main: &[],
    };

    fn over(text: &str, names: &Names) -> (Zoo, Vec<Problem>) {
        let mut lost = Vec::new();
        let old = Foreign::read("old.yml", text).unwrap();
        let zoo = old.over(&Zoo::default(), names, &mut lost);
        (zoo, lost)
    }

    #[test]
    fn what_has_the_same_name_comes_over() {
        let text = "visitors: 7\nanimals: [cat, DOG]\nfood: {cat: fish, dog: 7}\n\
                    gate:\n  is-open: no\n  block: minecraft:OAK_LOG\nstatistics: {on: yes, to: x}\n";
        let (zoo, lost) = over(text, &NAMES);
        assert_eq!(lost, []);
        assert_eq!((zoo.guests, zoo.gate.is_open), (7, false));
        assert_eq!(zoo.animals, ["cat", "DOG"]);
        assert_eq!(zoo.food["dog"], "7");
        assert_eq!(zoo.gate.block, "minecraft:oak_log");
        let (zoo, lost) = over("gate: {block: 'null'}\nguests:\n", &NAMES);
        assert_eq!((zoo, lost), (Zoo::default(), Vec::new()));
    }

    #[test]
    fn what_does_not_is_told_with_its_line() {
        let text = "guests: 700\nanimals: [cat, [dog]]\nstatistics:\n  on: off\nspeed: 3\n\
                    old: false\ngate:\n  is-open: false\n";
        let names = Names {
            only_main: &["gate.is-open"],
            ..NAMES
        };
        let (zoo, lost) = over(text, &names);
        assert_eq!(zoo.animals, ["cat"]);
        assert!(zoo.gate.is_open && zoo.guests == 5);
        let wrong = |value: &str| Message::new("common.foreign.wrong").arg(value);
        let expected = [
            (1, "guests", wrong("700")),
            (2, "animals", wrong("[…]")),
            (4, "statistics.on", Message::new("zoo.no-statistics")),
            (5, "speed", Message::new("common.foreign.unknown")),
            (8, "gate.is-open", Message::new("common.config.only-main")),
        ];
        let expected = expected.map(|(line, key, what)| Problem {
            line: Some(line),
            key: key.to_owned(),
            ..Problem::of("old.yml", what)
        });
        assert_eq!(lost, expected);
    }

    #[test]
    fn a_part_keeps_its_place_in_the_file() {
        let text = "worlds:\n  one.two:\n    guests: 0\n    areas: {a: {guests: 3}}\n";
        let old = Foreign::read("old.yml", text).unwrap();
        let world = old.part("worlds").part("one.two");
        assert!(
            world
                .get(&["areas", "a", "guests"])
                .is_some_and(|value| value.shown() == "3")
        );
        assert!(old.part("nothing").is_empty());
        let mut lost = Vec::new();
        let zoo = world
            .without(&["areas"])
            .over(&Zoo::default(), &NAMES, &mut lost);
        assert_eq!(zoo, Zoo::default());
        assert_eq!((lost.len(), &*lost[0].key), (1, "worlds.one.two.guests"));
    }

    #[test]
    fn a_damaged_file_names_the_line() {
        for (text, line) in [
            ("a: 1\nb: [", Some(2)),
            ("- a", Some(1)),
            ("a: &x [*x]", Some(1)),
            ("a: 1\n<<: {b: 1}", Some(2)),
            ("a: 1\n---\nb: 1", Some(2)),
        ] {
            let problem = Foreign::read("old.yml", text).unwrap_err();
            assert!(problem.line >= line, "{text}: {problem:?}");
        }
        assert!(Foreign::read("old.yml", "# nothing\n").unwrap().is_empty());
        // Each name repeats the one before ten times.
        let mut text = "a0: &a0 [x]\n".to_owned();
        for at in 1..12 {
            let before = format!("*a{},", at - 1).repeat(10);
            let _ = writeln!(text, "a{at}: &a{at} [{before}]");
        }
        assert!(Foreign::read("old.yml", &text).is_err());
    }
}
