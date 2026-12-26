//! Sections whose names an admin chooses.

use std::collections::{BTreeMap, BTreeSet};

use super::apply::with;
use super::own::Own;
use super::reader::Reader;
use super::rule::bare_or_quoted;
use super::section::{Part, Section, below, is_within};
use crate::files::Problem;
use crate::message::Message;

/// Sections of the same kind with names an admin chooses, such as `[worlds.arena]`. What a section
/// does not say is as in the base: the defaults of `S`, or another section of the same settings if
/// it is named behind `=>` in [`settings!`](crate::settings):
///
/// ```
/// use soulkit::config::{Named, Section, Whole};
/// use soulkit::settings;
///
/// settings! {
///     /// What holds in every world that does not say otherwise.
///     pub struct World {
///         /// Animals at once.
///         animals: u32 = 10 => Whole(0, 1000),
///         /// Visitors at once.
///         visitors: u32 = 5 => Whole(0, 1000),
///     }
/// }
///
/// settings! {
///     /// Settings of the zoo.
///     pub struct Zoo {
///         world_defaults: World,
///         /// A section for each world that differs: [worlds.arena].
///         worlds: Named<World> => world_defaults,
///     }
/// }
///
/// let text = "world-defaults.animals = 20\n[worlds.arena]\nvisitors = 50";
/// let (zoo, problems) = Zoo::parse("config.toml", text);
/// let arena = zoo.worlds.get("arena").unwrap();
/// assert_eq!((arena.animals, arena.visitors, problems), (20, 50, vec![]));
/// ```
///
/// Sections in a file of their own, with the base in another one, are read with
/// [`load_part`](super::load_part), whose `base` is made with [`Named::over`].
///
/// Only what a section says itself is written into a file. [`change`](Self::change) and
/// [`pin`](Self::pin) add to that, [`unset`](Self::unset) and [`remove`](Self::remove) take away, and
/// [`config::change`](super::change) brings it into the file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Named<S> {
    base: S,
    sections: BTreeMap<String, One<S>>,
}

#[derive(Clone, Debug, PartialEq)]
struct One<S> {
    value: S,
    /// The keys it has itself, counted from the section: `road.width`.
    own: BTreeSet<String>,
}

impl<S: Section> Named<S> {
    /// No sections yet, and what holds where they say nothing.
    pub const fn over(base: S) -> Self {
        Self {
            base,
            sections: BTreeMap::new(),
        }
    }

    /// What holds where a section says nothing.
    pub const fn base(&self) -> &S {
        &self.base
    }

    /// A section with everything it takes from the base; `None` if there is none with this name.
    pub fn get(&self, name: &str) -> Option<&S> {
        self.sections.get(name).map(|one| &one.value)
    }

    /// A section, or the base if there is none with this name.
    pub fn get_or_base(&self, name: &str) -> &S {
        self.get(name).unwrap_or(&self.base)
    }

    /// Whether a section says a setting itself instead of taking it from the base. A key counts
    /// from the section and can be a table, of which one setting is enough.
    pub fn says(&self, name: &str, key: &str) -> bool {
        let one = self.sections.get(name);
        one.is_some_and(|one| one.own.iter().any(|own| is_within(own, key)))
    }

    /// What a section says itself; `None` if there is none with this name.
    pub fn own(&self, name: &str) -> Option<Own> {
        let one = self.sections.get(name)?;
        let all = values(&one.value).into_iter();
        Some(all.filter(|(key, _)| one.own.contains(key)).collect())
    }

    /// All sections by name.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &S)> {
        let sections = self.sections.iter();
        sections.map(|(name, one)| (name.as_str(), &one.value))
    }

    /// Changes a section, which is there from now on. It says itself what differs afterwards.
    pub fn change(&mut self, name: &str, change: impl FnOnce(&mut S)) {
        let one = self.section(name);
        let before = values(&one.value);
        change(&mut one.value);
        let after = values(&one.value).into_iter();
        let changed = after.filter(|(key, value)| before.get(key) != Some(value));
        one.own.extend(changed.map(|(key, _)| key));
    }

    /// Sets one setting of a section that is there; the value is TOML. The section says it itself from
    /// now on. The problems say what is wrong with the key or the value, and have the key.
    pub fn set(&mut self, name: &str, key: &str, value: &str) -> Result<(), Vec<Problem>> {
        let one = self.sections.get_mut(name).ok_or_else(|| absent(key))?;
        one.value = with(&one.value, "", &[(key.to_owned(), value.to_owned())])?;
        one.own.insert(key.to_owned());
        Ok(())
    }

    /// Lets a section take this setting from the base again. Answers whether it said it itself.
    pub fn unset(&mut self, name: &str, key: &str) -> bool {
        let base = values(&self.base);
        let Some(one) = self.sections.get_mut(name) else {
            return false;
        };
        let Some(base) = base.get(key).filter(|_| one.own.contains(key)) else {
            return false;
        };
        let Ok(value) = with(&one.value, "", &[(key.to_owned(), base.clone())]) else {
            return false;
        };
        one.value = value;
        one.own.remove(key)
    }

    /// Takes a section away. Answers whether it was there.
    pub fn remove(&mut self, name: &str) -> bool {
        self.sections.remove(name).is_some()
    }

    /// Lets a section say these settings itself, with the values they have now, so that they stay
    /// when the base changes. A key counts from the section and can be a whole table: `road`.
    /// Answers the keys that do not exist.
    pub fn pin<'k>(&mut self, name: &str, keys: &[&'k str]) -> Vec<&'k str> {
        let one = self.section(name);
        let mut unknown = keys.to_vec();
        for own in values(&one.value).into_keys() {
            if keys.iter().any(|key| is_within(&own, key)) {
                unknown.retain(|key| !is_within(&own, key));
                one.own.insert(own);
            }
        }
        unknown
    }

    /// Reads the sections below `path`, for a [`Section`] written by hand that has something else with
    /// a fixed name among them: `others` are those names, which are left to it.
    pub fn read_beside(&mut self, reader: &mut Reader<'_>, path: &str, others: &[&str]) {
        for name in reader.sections(path) {
            if others.contains(&&*name) {
                continue;
            }
            let table = below(path, &name);
            let given = reader.below(&table).unwrap_or_default();
            let one = self.section(&name);
            one.value.read(reader, &table);
            let is_given = |key: &String| {
                let key = below(&table, key);
                given.iter().any(|given| is_within(given, &key))
            };
            let own = values(&one.value).into_keys().filter(is_given);
            one.own.extend(own);
        }
    }

    fn section(&mut self, name: &str) -> &mut One<S> {
        let base = &self.base;
        let section = self.sections.entry(name.to_owned());
        section.or_insert_with(|| One {
            value: base.clone(),
            own: BTreeSet::new(),
        })
    }

    /// Takes another base, before the sections are read. [`settings!`](crate::settings) does it.
    pub fn fall_back_on(&mut self, base: &S) {
        self.base = base.clone();
    }

    /// For [`settings!`](crate::settings): the sections, below what they are for.
    #[doc(hidden)]
    pub fn parts_about(&self, path: &str, about: &'static str) -> Vec<Part> {
        let mut parts = vec![Part::with_free_names(path, about)];
        parts.extend(self.parts(path));
        parts
    }
}

fn absent(key: &str) -> Vec<Problem> {
    let mut problem = Problem::of("", Message::new("common.config.not-loaded"));
    key.clone_into(&mut problem.key);
    vec![problem]
}

/// All settings with their whole keys, as TOML.
fn values<S: Section>(section: &S) -> BTreeMap<String, String> {
    let parts = section.parts("").into_iter();
    let entries = parts.flat_map(|part| {
        let keys: Vec<_> = part.entries.iter().map(|entry| part.key(entry)).collect();
        keys.into_iter()
            .zip(part.entries.into_iter().map(|entry| entry.value))
    });
    entries.collect()
}

impl<S: Section> Section for Named<S> {
    const ABOUT: &'static str = "";

    fn read(&mut self, reader: &mut Reader<'_>, path: &str) {
        self.read_beside(reader, path, &[]);
    }

    fn hold(&mut self, live: &Self) -> bool {
        let mut is_held = self.base.hold(&live.base);
        let names: BTreeSet<_> = self.sections.keys().chain(live.sections.keys()).collect();
        let names: Vec<_> = names.into_iter().cloned().collect();
        for name in names {
            let mut value = self.get_or_base(&name).clone();
            if !value.hold(live.get_or_base(&name)) {
                continue;
            }
            is_held = true;
            // It says itself what holds until then, unless the base says the same. That keeps a
            // section somebody has taken out of the file.
            let new = values(self.get_or_base(&name));
            let base = values(&self.base);
            let held = values(&value)
                .into_iter()
                .filter(|(key, value)| new.get(key) != Some(value) && base.get(key) != Some(value));
            let held: Vec<_> = held.map(|(key, _)| key).collect();
            if held.is_empty() && !self.sections.contains_key(&name) {
                continue;
            }
            let one = self.section(&name);
            one.value = value;
            one.own.extend(held);
        }
        is_held
    }

    fn parts(&self, path: &str) -> Vec<Part> {
        let mut all = Vec::new();
        for (name, one) in &self.sections {
            let table = below(path, name);
            let header = below(path, &bare_or_quoted(name));
            let mut parts = one.value.parts(&table);
            if parts.first().is_none_or(|part| part.path != table) {
                parts.insert(0, Part::new(&table, "", Vec::new()));
            }
            parts[0].is_listed = true;
            // It stands above the base already.
            parts[0].about = "";
            for part in &mut parts {
                let inner = part.header.strip_prefix(table.as_str());
                part.header = format!("{header}{}", inner.unwrap_or_default());
                let key = below(&part.path, "");
                let inner = key.strip_prefix(table.as_str()).unwrap_or_default();
                let inner = inner.trim_start_matches('.').to_owned();
                part.entries
                    .retain(|entry| one.own.contains(&format!("{inner}{}", entry.name)));
            }
            let is_shown =
                |part: &Part| part.is_listed || part.has_free_names || !part.entries.is_empty();
            all.extend(parts.into_iter().filter(is_shown));
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::{Current, Switch, Whole, change, load_part};
    use super::*;
    use crate::settings;
    use crate::testing::{check_settings, folder};

    settings! {
        /// The road around a plot.
        struct Road {
            /// Its width.
            width: u8 = 7 => Whole(1, 9),
            /// Whether it has a wall.
            wall: bool = true => Switch,
        }
    }

    settings! {
        /// What holds in every area.
        struct Area {
            /// The length of a side.
            size: u8 = 42 => Whole(1, 99),
            /// The height of the ground.
            height: u8 = 62 => Whole(1, 99),
            road: Road,
        }
    }

    settings! {
        /// Settings.
        struct Settings {
            /// One section for each area: [areas.plains].
            areas: Named<Area> => area_defaults,
            // Below the areas, but read before them.
            area_defaults: Area,
        }
    }

    settings! {
        /// The areas alone.
        struct Areas {
            areas: Named<Area>,
        }
    }

    const TEXT: &str = "area-defaults.size = 10\n\
        [areas.\"my.world: 2\"] # The second.\nroad.wall = false\n\
        [areas.empty]\n[areas.plains]\nheight = 3 # low\n";

    #[test]
    fn sections_say_what_differs_from_the_base() {
        let (settings, problems) = Settings::parse("", TEXT);
        assert_eq!(problems, []);
        let shown: Vec<_> = settings
            .areas
            .iter()
            .map(|(name, area)| (name, area.size, area.height, area.road.wall))
            .collect();
        assert_eq!(
            shown,
            [
                ("empty", 10, 62, true),
                ("my.world: 2", 10, 62, false),
                ("plains", 10, 3, true)
            ]
        );
        assert_eq!(settings.areas.get("moon"), None);
        let says = |name, key| settings.areas.says(name, key);
        assert!(says("plains", "height") && says("my.world: 2", "road"));
        assert!(!says("plains", "size") && !says("plains", "road") && !says("moon", "size"));
        assert_eq!(settings.areas.get_or_base("moon").size, 10);

        // Written and read again it is the same, and only what differs is there.
        let text = settings.text();
        assert_eq!(Settings::parse("", &text), (settings, vec![]));
        let areas = "# One section for each area: [areas.plains].\n\n[areas.empty]\n\n\
            [areas.\"my.world: 2\"]\n\n# The road around a plot.\n\
            [areas.\"my.world: 2\".road]\n# Whether it has a wall.\nwall = false\n\n\
            [areas.plains]\n# The height of the ground.\nheight = 3\n\n";
        assert!(text.contains(areas), "{text}");
        check_settings::<Settings>();
    }

    #[test]
    fn mistakes_in_a_section_have_key_and_line() {
        let text = "[areas]\nx = 1\n[areas.plains]\nsize = 0\nsiez = 1\nroad.x = 2";
        let (settings, problems) = Settings::parse("", text);
        assert_eq!(settings.areas.get("plains"), Some(&Area::default()));
        let shown: Vec<_> = problems.iter().map(|p| (p.line, p.key.as_str())).collect();
        assert_eq!(
            shown,
            [
                (Some(2), "areas.x"),
                (Some(4), "areas.plains.size"),
                (Some(5), "areas.plains.siez"),
                (Some(6), "areas.plains.road.x"),
            ]
        );
    }

    #[test]
    fn changes_come_into_the_file_and_the_rest_stays() {
        let path = folder("named-change").join("config.toml");
        fs::write(&path, TEXT).unwrap();
        let (from, _) = Settings::parse("", TEXT);
        let mut to = from.clone();
        to.areas.change("plains", |area| {
            area.height = 4;
            area.road.width = 5;
        });
        to.areas.change("my.world: 2", |area| area.size = 11);
        to.areas.change("a b", |area| area.road.wall = false);
        to.areas.change("same", |_| {});
        assert_eq!(to.areas.pin("empty", &["size", "siez"]), ["siez"]);
        assert_eq!(change(&path, &from, &to).unwrap(), Vec::<String>::new());
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "area-defaults.size = 10\n\n\
            [areas.\"a b\"]\n\n\
            # The road around a plot.\n[areas.\"a b\".road]\n\
            # Whether it has a wall.\nwall = false\n\n\
            [areas.\"my.world: 2\"] # The second.\n\
            # The length of a side.\nsize = 11\nroad.wall = false\n\
            [areas.empty]\n# The length of a side.\nsize = 10\n\
            [areas.plains]\nheight = 4 # low\n\n\
            # The road around a plot.\n[areas.plains.road]\n# Its width.\nwidth = 5\n\n\
            [areas.same]\n"
        );
        assert_eq!(Settings::parse("", &text), (to, vec![]));
    }

    #[test]
    fn settings_and_sections_go_out_of_the_file_and_the_rest_stays() {
        let path = folder("named-gone").join("config.toml");
        let text = "area-defaults.size = 10\n\n# Of the king.\n[areas.castle]\nsize = 5\n\
            [areas.castle.road]\nwall = false\n\n# Flat land.\n[areas.plains]\n\
            # The height of the ground.\nheight = 3 # low\n# Mine: wide.\nroad.width = 4\n\
            size = 7\n\n[area-defaults.road]\nwidth = 2\n";
        fs::write(&path, text).unwrap();
        let (current, _) = Current::<Settings>::open(path.clone());
        let shipped = fs::read_to_string(&path).unwrap();
        // Written by hand meanwhile.
        fs::write(&path, shipped.replace("size = 7", "size = 8")).unwrap();
        let done = current.plan(false, |file| {
            assert_eq!(file.areas.get("plains").unwrap().size, 8);
            Ok::<_, ()>(|settings: &mut Settings| {
                assert!(settings.areas.remove("castle"));
                assert!(settings.areas.unset("plains", "height"));
                assert!(settings.areas.unset("plains", "road.width"));
                assert!(!settings.areas.unset("plains", "road.wall"));
                Ok(())
            })
        });
        assert_eq!(done, Ok(vec![]));
        let new = fs::read_to_string(&path).unwrap();
        let start = "\n# Flat land.\n[areas.plains]\n# Mine: wide.\nsize = 8\n";
        assert!(new.contains(start), "{new}");
        assert!(!new.contains("castle") && !new.contains("king"), "{new}");
        let now = current.get();
        let plains = now.areas.get("plains").unwrap();
        assert_eq!((plains.height, plains.road.width, plains.size), (62, 2, 7));
        assert_eq!(current.reload(), []);
        assert_eq!(current.get().areas.get("plains").unwrap().size, 8);

        // One line cannot be cut in two.
        fs::write(&path, "areas = { plains = { size = 5 } }").unwrap();
        current.reload();
        let done = current.plan(false, |_| {
            Ok::<_, ()>(|settings: &mut Settings| {
                settings.areas.unset("plains", "size");
                Ok(())
            })
        });
        assert_eq!(done, Ok(vec!["areas.plains.size".to_owned()]));
    }

    #[test]
    fn a_table_on_one_line_takes_no_new_section() {
        let path = folder("named-inline").join("config.toml");
        fs::write(&path, "areas = { plains = { size = 5 } }").unwrap();
        let (current, problems) = Current::<Settings>::open(path);
        // Only that settings were added.
        assert!(problems.iter().all(crate::files::Problem::is_notice));
        let from = current.get();
        assert_eq!(from.areas.get("plains").map(|area| area.size), Some(5));
        let mut to = Settings::clone(&from);
        to.areas.change("new", |_| {});
        let path = folder("named-inline-again").join("config.toml");
        fs::write(&path, "areas = { plains = { size = 5 } }").unwrap();
        assert_eq!(change(&path, &*from, &to).unwrap(), ["areas.new"]);
    }

    #[test]
    fn the_base_can_come_from_another_file() {
        let path = folder("named-base").join("areas.toml");
        let base = Area {
            size: 20,
            ..Area::default()
        };
        let base = Areas {
            areas: Named::over(base),
        };
        let (from, problems) = load_part(&base, &path, "areas.toml", &[]);
        assert_eq!((&from, problems), (&base, vec![]));
        let mut to = from.clone();
        to.areas.change("plains", |area| area.height = 5);
        assert_eq!(to.areas.pin("plains", &["road"]), Vec::<&str>::new());
        assert_eq!(change(&path, &from, &to).unwrap(), Vec::<String>::new());
        let (read, problems) = load_part(&base, &path, "areas.toml", &[]);
        assert_eq!((&read, problems), (&to, vec![]));
        assert_eq!(read.areas.get("plains").unwrap().size, 20);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("width = 7") && !text.contains("size"));
    }
}
