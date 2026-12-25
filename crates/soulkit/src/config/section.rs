//! Settings that belong together: a whole file or a part of it.

use std::fmt::{Debug, Formatter, Write as _};

use super::reader::Reader;
use super::renewed::Renewed;
use super::rule::Whole;
use super::shape::{Marks, Shape, Shown};
use crate::files::Problem;
use crate::message::Message;

/// The key of [`Section::VERSION`] in a file.
pub(super) const VERSION_KEY: &str = "config-version";

/// The comment above it.
pub(super) const VERSION_ABOUT: &str = "The format of this file. Do not change it.";

/// Settings that belong together: a whole file or a table in one. Made by
/// [`settings!`](crate::settings), or by hand where names or defaults are not known before.
pub trait Section: Clone + Default + Send + Sync + 'static {
    /// What they are for, as it stands in the file.
    const ABOUT: &'static str;

    /// The newest `config-version` the plugin knows, for the settings of a whole file.
    const VERSION: u32 = 1;

    /// Tables that have changed as a whole with [`VERSION`](Self::VERSION).
    const RENEWED: &'static [Renewed] = &[];

    /// Replaces what the file names below `path`; the path of the whole file is empty.
    fn read(&mut self, reader: &mut Reader<'_>, path: &str);

    /// The settings with their present values, in the order of the file.
    fn parts(&self, path: &str) -> Vec<Part>;

    /// Takes over from the settings in force what counts only after the next start, and says
    /// whether anything of that differs. [`settings!`](crate::settings) does it for what is marked
    /// `restart`.
    fn hold(&mut self, live: &Self) -> bool {
        let _ = live;
        false
    }

    /// Reads the text of a file. What it does not name or names wrongly keeps its default.
    fn parse(file: &str, text: &str) -> (Self, Vec<Problem>) {
        Self::read_over(&Self::default(), file, text)
    }

    /// Reads the text of a file that names only what differs from `base`, such as the settings of
    /// one world.
    fn read_over(base: &Self, file: &str, text: &str) -> (Self, Vec<Problem>) {
        Self::read_part(base, file, text, &[])
    }

    /// As [`read_over`](Self::read_over), but some settings exist only in the main file. Their
    /// keys, such as `commands.familiar-names`, are mistakes here.
    fn read_part(base: &Self, file: &str, text: &str, only_main: &[&str]) -> (Self, Vec<Problem>) {
        let mut reader = Reader::new(file, text);
        for key in only_main {
            reader.refuse(key, Message::new("common.config.only-main"));
        }
        let mut settings = base.clone();
        let mut version = Self::VERSION;
        reader.read(VERSION_KEY, &mut version, &Whole(1, Self::VERSION));
        settings.read(&mut reader, "");
        for renewed in Self::RENEWED {
            for (key, ..) in renewed.former {
                reader.gone(&below(renewed.table, key), "Delete it.");
            }
        }
        (settings, reader.finish())
    }

    /// A whole file with the present values and a comment above each.
    fn text(&self) -> String {
        let mut out = String::new();
        for part in self.parts("") {
            comment(&mut out, part.about);
            if part.path.is_empty() {
                out.push('\n');
                comment(&mut out, VERSION_ABOUT);
                let _ = writeln!(out, "{VERSION_KEY} = {}", Self::VERSION);
            } else if !part.entries.is_empty() || part.is_listed {
                let _ = writeln!(out, "[{}]", part.header);
            }
            for entry in &part.entries {
                if part.path.is_empty() {
                    out.push('\n');
                }
                entry.comment(&mut out);
                let _ = writeln!(out, "{} = {}", entry.name, entry.value);
            }
            out.push('\n');
        }
        out.truncate(out.trim_end().len());
        out.push('\n');
        out
    }
}

pub(super) fn comment(out: &mut String, about: &str) {
    for line in about.lines() {
        out.push_str(format!("# {}", line.trim_start_matches(' ')).trim_end());
        out.push('\n');
    }
}

/// The key of something below a table; the path of the whole file is empty.
pub(super) fn below(above: &str, key: &str) -> String {
    if above.is_empty() {
        key.to_owned()
    } else {
        format!("{above}.{key}")
    }
}

/// Whether a key is that of a table or stands below it.
pub(super) fn is_within(key: &str, table: &str) -> bool {
    let rest = key.strip_prefix(table);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// The settings of one table, without those of the tables in it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Part {
    /// The table; empty for the beginning of the file.
    pub path: String,
    /// What the settings are for.
    pub about: &'static str,
    /// The settings.
    pub entries: Vec<Entry>,
    /// Whether they come into an existing file only together, see
    /// [`only_together`](Self::only_together).
    pub is_whole: bool,
    /// The table as its header names it: like the path, but with quotes around names that need
    /// them.
    pub header: String,
    /// Whether the table stands in the file even without settings, because its name alone says
    /// something, see [`Named`](super::Named).
    pub is_listed: bool,
    /// Whether an admin chooses the names of the tables below this one.
    pub has_free_names: bool,
}

/// A setting as it stands in the file, and what a program has to know to show it.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Entry {
    /// Its key in its table.
    pub name: String,
    /// What it does.
    pub about: &'static str,
    /// Its value as TOML, for the file. Of a secret one, too: whatever is shown to somebody comes
    /// from [`shown`](Self::shown).
    pub value: String,
    /// What it may be.
    pub shape: Shape,
    /// What the plugin says about it besides.
    pub marks: Marks,
}

impl Debug for Entry {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry")
            .field("name", &self.name)
            .field("about", &self.about)
            .field("value", &self.shown())
            .field("shape", &self.shape)
            .field("marks", &self.marks)
            .finish()
    }
}

impl Part {
    /// For a [`Section`] that is written by hand, such as one with names an admin chooses.
    pub fn new(path: &str, about: &'static str, entries: Vec<Entry>) -> Self {
        Self {
            path: path.to_owned(),
            about,
            entries,
            is_whole: false,
            header: path.to_owned(),
            is_listed: false,
            has_free_names: false,
        }
    }

    /// For a table whose names an admin chooses: where a file has it, only what stands there
    /// counts, so nothing is added to it later. A file without it gets all of it.
    #[must_use]
    pub fn only_together(mut self) -> Self {
        self.is_whole = true;
        self
    }

    /// What tables with names an admin chooses are for, in front of them.
    pub(super) fn with_free_names(path: &str, about: &'static str) -> Self {
        Self {
            has_free_names: true,
            ..Self::new(path, about, Vec::new())
        }
    }

    /// The whole key of a setting of this table.
    pub(crate) fn key(&self, entry: &Entry) -> String {
        below(&self.path, &entry.name)
    }
}

impl Entry {
    /// For a [`Section`] that is written by hand; `value` is TOML, as
    /// [`Rule::write`](super::Rule::write) makes it.
    pub fn new(field: &str, about: &'static str, value: String) -> Self {
        Self::named(super::key("", field), about, value)
    }

    /// The same with a key that is taken as it is.
    pub const fn named(name: String, about: &'static str, value: String) -> Self {
        Self {
            name,
            about,
            value,
            shape: Shape::Checked,
            marks: Marks::NONE,
        }
    }

    /// Says what the value may be, usually with [`Rule::shape`](super::Rule::shape). Without it
    /// only reading the file tells.
    #[must_use]
    pub fn with_shape(mut self, shape: Shape) -> Self {
        self.shape = shape;
        self
    }

    /// Says more about it, as the marks of [`settings!`](crate::settings) do.
    #[must_use]
    pub fn with_marks(mut self, marks: Marks) -> Self {
        self.marks = marks;
        self
    }

    /// The lines above it in the file.
    pub(super) fn comment(&self, out: &mut String) {
        comment(out, self.about);
        comment(out, self.marks.counts.note());
    }

    /// The value that means "none", as TOML, if there is one.
    pub fn none(&self) -> Option<&str> {
        self.marks.none.as_deref().or_else(|| self.shape.none())
    }

    /// The value as anybody may see it.
    pub fn shown(&self) -> Shown {
        if self.marks.is_secret {
            let is_empty = matches!(&*self.value, "\"\"" | "[]" | "{}");
            let is_set = !is_empty && self.none() != Some(&self.value);
            return Shown::Secret { is_set };
        }
        Shown::Value(self.value.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Id, Switch};
    use super::*;
    use crate::settings;
    use crate::testing::check_settings;

    settings! {
        /// Food for the animals.
        struct Food {
            /// Portions a day.
            portions: u8 = 3 => Whole(1, 9),
            drinks: Drinks,
        }
    }

    settings! {
        /// And what they drink.
        struct Drinks {
            /// From where.
            source: String = "minecraft:water".to_owned() => Id,
        }
    }

    settings! {
        /// Settings of the zoo.
        /// Read once a day.
        struct Zoo {
            food: Food,
            /// Whether it is open.
            ///
            /// Not at night.
            is_open: bool = true => Switch,
        }
    }

    const TEXT: &str = r#"# Settings of the zoo.
# Read once a day.

# The format of this file. Do not change it.
config-version = 1

# Whether it is open.
#
# Not at night.
is-open = true

# Food for the animals.
[food]
# Portions a day.
portions = 3

# And what they drink.
[food.drinks]
# From where.
source = "minecraft:water"
"#;

    #[test]
    fn the_file_shows_every_setting_with_its_comment() {
        assert_eq!(Zoo::default().text(), TEXT);
        check_settings::<Zoo>();
    }

    settings! {
        /// The kennel.
        #[underscores]
        struct Kennel {
            /// How many.
            most_dogs: u8 = 3 => Whole(1, 9),
            /// Which kind.
            r#type: String = "minecraft:wolf".to_owned() => Id,
            food: Food,
        }
    }

    #[test]
    fn keys_can_be_the_names_of_the_fields() {
        let text = "most_dogs = 5\ntype = 'fox'\nfood.portions = 2\nmost-dogs = 1";
        let (kennel, problems) = Kennel::parse("", text);
        assert_eq!((kennel.most_dogs, kennel.food.portions), (5, 2));
        assert_eq!(kennel.r#type, "minecraft:fox");
        assert_eq!((problems.len(), problems[0].key.as_str()), (1, "most-dogs"));
        assert!(kennel.text().contains("\n# How many.\nmost_dogs = 5\n"));
        check_settings::<Kennel>();
    }

    #[test]
    fn a_file_is_read_over_other_values() {
        let (base, _) = Zoo::parse("", "is-open = false\nfood.portions = 5");
        let (world, problems) = Zoo::read_over(&base, "", "[food.drinks]\nsource = 'honey'");
        assert_eq!(problems, []);
        assert_eq!((world.is_open, world.food.portions), (false, 5));
        assert_eq!(world.food.drinks.source, "minecraft:honey");
    }

    #[test]
    fn settings_of_the_main_file_are_mistakes_in_others() {
        let (base, _) = Zoo::parse("", "is-open = false");
        let text = "is-open = true\nfood.portions = 5";
        let (world, problems) = Zoo::read_part(&base, "world.toml", text, &["is-open"]);
        assert_eq!((world.is_open, world.food.portions), (false, 5));
        assert_eq!((problems.len(), problems[0].line), (1, Some(1)));
        assert_eq!(problems[0].what, Message::new("common.config.only-main"));
    }

    #[test]
    fn mistakes_have_key_and_line() {
        let text = "config-version = 2\n[food]\nportions = 0\ndrinks.source = 1\nportion = 1";
        let (zoo, problems) = Zoo::parse("zoo.toml", text);
        assert_eq!(zoo, Zoo::default());
        let shown: Vec<_> = problems.iter().map(|p| (p.line, p.key.as_str())).collect();
        assert_eq!(
            shown,
            [
                (Some(1), "config-version"),
                (Some(3), "food.portions"),
                (Some(4), "food.drinks.source"),
                (Some(5), "food.portion"),
            ]
        );
    }
}
