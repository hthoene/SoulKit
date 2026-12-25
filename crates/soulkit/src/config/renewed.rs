//! Tables that have changed as a whole in a later version, such as the colours: former defaults
//! give way to the present ones once, and what an admin has set stays.

use toml::de::DeTable;

use super::missing::{exchange, values};
use super::section::{Section, VERSION_KEY, below};

/// A table whose defaults or names have changed with [`Section::VERSION`].
#[derive(Clone, Copy, Debug)]
pub struct Renewed {
    /// The table, such as `colors`.
    pub table: &'static str,
    /// Its former settings.
    pub former: &'static [Former],
}

/// A setting as an earlier version had it: its name, its default as TOML, and the name it has now;
/// empty if it is gone.
pub type Former = (&'static str, &'static str, &'static str);

/// What became of an older file.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Renewal {
    /// Nothing to do.
    None,
    /// The new text, and what an admin had set for something that is gone, as lines of the file.
    Done { text: String, lost: Vec<String> },
    /// It cannot be told whether these are only former defaults: their keys.
    Unsure(Vec<String>),
}

/// Renews the tables of a file that an earlier version has written.
pub(super) fn renew<S: Section>(text: &str) -> Renewal {
    let Some(old) = values(text).filter(|_| !S::RENEWED.is_empty()) else {
        return Renewal::None;
    };
    let version = old.get(VERSION_KEY).map(|version| version.parse::<u32>());
    if matches!(version, Some(Err(_))) || matches!(version, Some(Ok(v)) if v >= S::VERSION) {
        return Renewal::None;
    }
    let is_default = |table: &str, former: &Former| {
        let value = old.get(&below(table, former.0));
        value.is_some_and(|value| is_same(value, former.1))
    };
    let unsure = || {
        let tables = S::RENEWED.iter().flat_map(|renewed| {
            let former = renewed.former.iter();
            let former = former.filter(|former| is_default(renewed.table, former));
            former.map(|former| below(renewed.table, former.0))
        });
        let keys: Vec<_> = tables.collect();
        if keys.is_empty() {
            Renewal::None
        } else {
            Renewal::Unsure(keys)
        }
    };
    if version.is_none() {
        return unsure();
    }
    let shipped = S::default().parts("");
    let mut new = text.to_owned();
    let mut lost = Vec::new();
    for renewed in S::RENEWED {
        // What an admin has set, by the names of today. A setting that has kept its name goes
        // before one that has got it.
        let mut own: Vec<(String, String)> = Vec::new();
        let mut former: Vec<_> = renewed.former.iter().collect();
        former.sort_by_key(|(before, _, now)| before != now);
        for former in former {
            let (before, _, now) = *former;
            let key = below(renewed.table, before);
            let Some(value) = old.get(&key).filter(|_| !is_default(renewed.table, former)) else {
                continue;
            };
            let now = below(renewed.table, now);
            if former.2.is_empty() || own.iter().any(|(key, _)| *key == now) {
                lost.push(format!("{key} = {value}"));
            } else {
                own.push((now, value.clone()));
            }
        }
        // What it has besides stays, too.
        let within = format!("{}.", renewed.table);
        let others = old.iter().filter(|(key, _)| {
            let name = key.strip_prefix(&within);
            name.is_some_and(|name| renewed.former.iter().all(|former| former.0 != name))
        });
        let is_shipped = |key: &str| {
            let mut entries = shipped
                .iter()
                .flat_map(|part| part.entries.iter().map(|e| part.key(e)));
            entries.any(|shipped| shipped == key)
        };
        for (key, value) in others {
            if is_shipped(key) {
                own.push((key.clone(), value.clone()));
            } else {
                lost.push(format!("{key} = {value}"));
            }
        }
        match exchange(&new, &shipped, renewed.table, &own) {
            Some(text) => new = text,
            None => return unsure(),
        }
    }
    let version = [(VERSION_KEY.to_owned(), S::VERSION.to_string())];
    match super::missing::replaced(&new, &version) {
        Some(text) => Renewal::Done { text, lost },
        None => unsure(),
    }
}

/// Whether two values are the same, whatever quotes they have.
fn is_same(one: &str, other: &str) -> bool {
    let text = |value: &str| {
        let line = format!("a = {value}");
        let table = DeTable::parse(&line).ok()?;
        Some(table.get_ref().get("a")?.get_ref().as_str()?.to_owned())
    };
    one == other || text(one).is_some_and(|one| Some(one) == text(other))
}

#[cfg(test)]
mod tests {
    use super::super::{Text, Whole};
    use super::*;
    use crate::settings;

    settings! {
        /// Colours.
        struct Colors {
            /// Texts.
            text: String = "gray".to_owned() => Text,
            /// Names.
            name: String = "#e6b04a".to_owned() => Text,
            /// Values.
            value: String = "white".to_owned() => Text,
        }
    }

    settings! {
        /// The zoo.
        struct Zoo {
            /// How many.
            most: u8 = 3 => Whole(1, 9),
            colors: Colors,
        }
        renewed 2 {
            "colors" => &[
                ("result", "\"light_purple\"", "text"),
                ("name", "\"gold\"", "name"),
                ("value", "\"gold\"", "value"),
                ("place", "\"blue\"", ""),
            ],
        }
    }

    const OLD: &str = "# The zoo.

config-version = 1

# Mine.
most = 5

# Colours of old.
[colors]
# What was done.
result = \"light_purple\"
# Names.
name = 'gold'
value = \"aqua\"
place = \"blue\"

[lions]
meat = 5
";

    #[test]
    fn former_defaults_give_way_and_what_was_set_stays() {
        let expected = "# The zoo.

config-version = 2

# Mine.
most = 5

# Colours.
[colors]
# Texts.
text = \"gray\"
# Names.
name = \"#e6b04a\"
# Values.
value = \"aqua\"

[lions]
meat = 5
";
        let done = |text: &str, lost: &[&str]| {
            let lost = lost.iter().map(|&line| line.to_owned()).collect();
            let text = text.to_owned();
            Renewal::Done { text, lost }
        };
        assert_eq!(renew::<Zoo>(OLD), done(expected, &[]));
        // Only once: from now on the former default is a value like any other.
        let again = expected.replace("#e6b04a", "gold");
        assert_eq!(renew::<Zoo>(&again), Renewal::None);
        let own = OLD.replace("light_purple", "red").replace("blue", "green");
        let expected = expected.replace("gray", "red");
        let lost = ["colors.place = \"green\""];
        assert_eq!(renew::<Zoo>(&own), done(&expected, &lost));
        // A file without the table only gets the version.
        let bare = done("config-version = 2\nmost = 4\n", &[]);
        assert_eq!(renew::<Zoo>("config-version = 1\nmost = 4\n"), bare);
    }

    #[test]
    fn an_unusual_file_is_left_alone() {
        let unsure =
            |keys: &[&str]| Renewal::Unsure(keys.iter().map(|&key| key.to_owned()).collect());
        let unnumbered = OLD.replace("config-version = 1\n", "");
        let keys = ["colors.result", "colors.name", "colors.place"];
        assert_eq!(renew::<Zoo>(&unnumbered), unsure(&keys));
        let dotted = "config-version = 1\ncolors.name = \"gold\"\n";
        assert_eq!(renew::<Zoo>(dotted), unsure(&["colors.name"]));
        assert_eq!(renew::<Zoo>("most = 4\n"), Renewal::None);
        assert_eq!(renew::<Zoo>("config-version = [\n"), Renewal::None);
        assert_eq!(renew::<Zoo>("config-version = 3\n"), Renewal::None);
        // What is gone is no mistake there.
        let (_, problems) = Zoo::parse("", &unnumbered.replace("[lions]\nmeat = 5\n", ""));
        assert!(problems.iter().all(crate::files::Problem::is_notice));
        assert_eq!(problems.len(), 2);
    }
}
