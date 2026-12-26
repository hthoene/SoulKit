//! Settings in a file of their own that names only what differs from others.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Debug};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use super::Section;
use super::apply::{entries, with};
use super::current::add;
use super::missing::{changed, without};
use super::reader::Reader;
use super::section::{Part, is_within};
use crate::files::{self, Problem};

/// What a file says itself that names only what differs from other settings, such as those of one
/// world over those of the server: keys and values, these as TOML in the way the rule writes them.
///
/// ```
/// # let folder = soulkit::testing::folder("own-example");
/// use soulkit::config::{Own, Switch, Whole};
///
/// soulkit::settings! {
///     /// Settings of the zoo.
///     struct Zoo {
///         /// Whether it is open.
///         open: bool = true => Switch,
///         /// Animals at once.
///         animals: u32 = 10 => Whole(1, 100),
///     }
/// }
///
/// let (path, zoo) = (folder.join("north.toml"), Zoo::default());
/// std::fs::write(&path, "animals = 20 # for now")?;
/// let (north, own, problems) = Own::load(&zoo, &path, "north.toml", &[]);
/// assert!(north.open && north.animals == 20 && problems.is_empty());
///
/// // One more, and one that is as in the zoo again. Everything else in the file stays.
/// let wanted: Own = [("open".to_owned(), "false".to_owned())].into_iter().collect();
/// let left = Own::change(&path, &zoo, &[], own.as_ref(), Some(&wanted))?;
/// assert!(left.is_empty());
/// assert_eq!(std::fs::read_to_string(&path)?, "# Whether it is open.\nopen = false\n");
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Own(BTreeMap<String, String>);

/// Without the values, since one of them can be secret.
impl Debug for Own {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

impl FromIterator<(String, String)> for Own {
    fn from_iter<I: IntoIterator<Item = (String, String)>>(all: I) -> Self {
        Self(all.into_iter().collect())
    }
}

impl Own {
    /// Reads such a file as [`load_part`](super::load_part) does: the settings with those of `base`
    /// below, what the file says itself, `None` without a file, and what is wrong. What is wrong
    /// there counts as not said. Touches files.
    pub fn load<S: Section>(
        base: &S,
        path: &Path,
        name: &str,
        only_main: &[&str],
    ) -> (S, Option<Self>, Vec<Problem>) {
        match fs::read_to_string(path) {
            Ok(text) => {
                let (settings, own, problems) = Self::read(base, name, &text, only_main);
                (settings, Some(own), problems)
            }
            Err(error) if error.kind() == ErrorKind::NotFound => (base.clone(), None, Vec::new()),
            Err(error) => (base.clone(), None, vec![Problem::failed(name, &error)]),
        }
    }

    /// The same for the text of a file.
    pub fn read<S: Section>(
        base: &S,
        name: &str,
        text: &str,
        only_main: &[&str],
    ) -> (S, Self, Vec<Problem>) {
        let (settings, problems) = S::read_part(base, name, text, only_main);
        let given = Reader::new(name, text).keys();
        let is_own = |key: &String| {
            let is_wrong = problems
                .iter()
                .any(|problem| !problem.is_notice() && is_within(&problem.key, key));
            !is_wrong && given.iter().any(|given| is_within(given, key))
        };
        let own = entries(&settings).into_iter();
        let own = own.filter(|(key, _)| is_own(key));
        let own = own.map(|(key, entry)| (key, entry.value)).collect();
        (settings, own, problems)
    }

    /// The settings of `base` with these, and these as the rules write them, or what is wrong with
    /// them. Each problem has the key.
    pub fn over<S: Section>(&self, base: &S, name: &str) -> Result<(S, Self), Vec<Problem>> {
        if self.0.is_empty() {
            return Ok((base.clone(), Self::default()));
        }
        let wanted: Vec<_> = self
            .iter()
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect();
        let settings = with(base, name, &wanted)?;
        let own = entries(&settings).into_iter();
        let own = own.filter(|(key, _)| self.0.contains_key(key));
        let own = own.map(|(key, entry)| (key, entry.value)).collect();
        Ok((settings, own))
    }

    /// The value of a key, if it is said here.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    /// All keys with their values.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&str, &str)> {
        self.0.iter().map(|(key, value)| (&**key, &**value))
    }

    /// Brings a file from what it says to something else. A new setting comes with its comment, one
    /// that goes takes that along, and everything else stays byte for byte. Without `to` the file is
    /// kept beside its place with `.removed` behind the name, and without a file one is written. `base` and `only_main`
    /// are as for [`load`](Self::load).
    ///
    /// Answers the keys an unusual file has no place for, such as those in a table on one line;
    /// nothing has changed then. A file that no longer says `from`, because somebody has edited it,
    /// is left alone and an error. Touches files.
    pub fn change<S: Section>(
        path: &Path,
        base: &S,
        only_main: &[&str],
        from: Option<&Self>,
        to: Option<&Self>,
    ) -> io::Result<Vec<String>> {
        let old = match fs::read_to_string(path) {
            Ok(old) => Some(old),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let own = |text: &str| Self::read(base, "", text, only_main).1;
        if old.as_deref().map(own).as_ref() != from {
            return Err(ErrorKind::ResourceBusy.into());
        }
        let Some(to) = to else {
            return match old {
                Some(_) => files::aside(path, "removed").map(|_| Vec::new()),
                None => Ok(Vec::new()),
            };
        };
        let none = Self::default();
        let from = from.unwrap_or(&none);
        let text = old.as_deref().unwrap_or_default();
        let gone: BTreeSet<_> = from
            .0
            .keys()
            .filter(|key| !to.0.contains_key(*key))
            .collect();
        let parts = base.parts("");
        let new = without(text, &gone, &parts);
        let new = new.and_then(|new| changed(&new, &from.parts(&parts), &to.parts(&parts)));
        let new = new.ok_or(ErrorKind::InvalidData)?.text;
        // What a table on one line has, for example, can neither go nor come.
        let now = own(&new);
        if now != *to {
            let keys = now.0.keys().chain(to.0.keys()).collect::<BTreeSet<_>>();
            let is_other = |key: &&String| now.0.get(*key) != to.0.get(*key);
            return Ok(keys.into_iter().filter(is_other).cloned().collect());
        }
        match &old {
            Some(old) if *old == new => {}
            Some(old) => add(path, old, &new)?,
            None => files::write(path, new.as_bytes())?,
        }
        Ok(Vec::new())
    }

    /// Only these settings, with these values.
    fn parts(&self, all: &[Part]) -> Vec<Part> {
        let of = |part: &Part| {
            let mut part = part.clone();
            let path = part.path.clone();
            part.entries.retain_mut(|entry| {
                let own = self.0.get(&super::section::below(&path, &entry.name));
                own.map(|own| entry.value.clone_from(own)).is_some()
            });
            part
        };
        all.iter().map(of).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Switch, Table, Text, Whole};
    use super::*;
    use crate::testing::folder;

    crate::settings! {
        /// Food.
        struct Food {
            /// Portions a day.
            portions: u8 = 3 => Whole(1, 9),
            /// Prices.
            prices: BTreeMap<String, u32> = BTreeMap::new() => Table(Whole(0, 99), 9),
        }
    }

    crate::settings! {
        /// Settings of the zoo.
        struct Zoo {
            /// Whether it is open.
            open: bool = true => Switch,
            /// The name.
            /// Of the zoo.
            name: String = "Zoo".to_owned() => Text,
            food: Food,
        }
    }

    fn own(all: &[(&str, &str)]) -> Own {
        let all = all.iter();
        all.map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn settings_come_and_go_and_the_rest_stays() {
        let path = folder("own-change").join("north.toml");
        let zoo = Zoo::default();
        let read = || Own::load(&zoo, &path, "", &["name"]);
        assert_eq!(read().1, None);
        let first = own(&[("open", "false"), ("food.portions", "5")]);
        let left = Own::change(&path, &zoo, &[], None, Some(&first)).unwrap();
        assert_eq!(left, [""; 0]);
        assert_eq!(read().1.as_ref(), Some(&first));
        let text = fs::read_to_string(&path).unwrap();
        let text = text.replace("# Whether", "# Mine.\n\n# Whether") + "\n# End.\n";
        fs::write(&path, text).unwrap();
        // The same as in the zoo is something of its own as well.
        let second = Own::read(
            &zoo,
            "",
            "food = { portions = 3, prices = { hay = 5 } }",
            &[],
        )
        .1;
        assert_eq!(second.iter().len(), 2, "{second:?}");
        let left = Own::change(&path, &zoo, &[], Some(&first), Some(&second)).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(left.is_empty(), "{left:?}");
        assert!(text.contains("# Mine.") && text.contains("# End.") && !text.contains("open ="));
        assert_eq!(read().1.as_ref(), Some(&second));
        // Whoever has edited it meanwhile is not written over.
        assert!(Own::change(&path, &zoo, &[], Some(&first), None).is_err());
        Own::change(&path, &zoo, &[], Some(&second), None).unwrap();
        assert_eq!(read().1, None);
    }

    #[test]
    fn what_is_wrong_or_only_for_the_main_file_is_not_its_own() {
        let zoo = Zoo::default();
        let text = "open = 5\nname = 'x'\nfood.portions = 4\nlions = 1";
        let (north, said, problems) = Own::read(&zoo, "", text, &["name"]);
        assert_eq!((said, problems.len()), (own(&[("food.portions", "4")]), 3));
        assert_eq!((north.open, north.food.portions), (true, 4));
        let wrong = own(&[("food.portions", "40")]).over(&zoo, "").unwrap_err();
        assert_eq!(wrong[0].key, "food.portions");
    }

    #[test]
    fn a_file_without_a_place_for_it_is_left_alone() {
        let path = folder("own-inline").join("north.toml");
        let (zoo, text) = (Zoo::default(), "food = { portions = 4 }\n");
        fs::write(&path, text).unwrap();
        let said = own(&[("food.portions", "4")]);
        let left = Own::change(&path, &zoo, &[], Some(&said), Some(&Own::default())).unwrap();
        assert_eq!(left, ["food.portions"]);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
}
