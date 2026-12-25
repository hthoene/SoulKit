//! Tables that have changed as a whole in a later version, such as the colours: former defaults
//! give way to the present ones once, and what an admin has set stays.

use std::collections::BTreeMap;

use toml::de::DeTable;

use super::missing::{exchange, numbered, replaced, values};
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
    /// The tables stay. The text, with its version if it had none, and the keys of what may be
    /// nothing but former defaults.
    Kept { text: String, former: Vec<String> },
}

/// Renews the tables of a file that an earlier version has written.
///
/// A file without a version gets the present one. An earlier version has written it if it names a
/// setting that is gone. Otherwise its values are those of today or an admin's own, unless no
/// setting is gone at all: then nobody can tell.
pub(super) fn renew<S: Section>(text: &str) -> Renewal {
    let Some(old) = values(text).filter(|_| !S::RENEWED.is_empty()) else {
        return Renewal::None;
    };
    let version = old.get(VERSION_KEY).map(|version| version.parse::<u32>());
    if matches!(version, Some(Err(_))) || matches!(version, Some(Ok(v)) if v >= S::VERSION) {
        return Renewal::None;
    }
    let shipped = S::default().parts("");
    let present: BTreeMap<String, &str> = shipped
        .iter()
        .flat_map(|part| part.entries.iter().map(|e| (part.key(e), e.value.as_str())))
        .collect();
    let is_present =
        |key: &str, value: &str| present.get(key).is_some_and(|now| is_same(value, now));
    let is_default = |table: &str, former: &Former| {
        let value = old.get(&below(table, former.0));
        value.is_some_and(|value| is_same(value, former.1))
    };
    // Somebody reads what is lost in the log. Beside a secret setting a former one can have been
    // secret as well, so only names are told.
    let line = |table: &str, key: &str, value: &str| {
        let own = shipped.iter().filter(|part| part.path == table);
        let has_secret = own
            .flat_map(|part| &part.entries)
            .any(|e| e.marks.is_secret);
        if has_secret {
            key.to_owned()
        } else {
            format!("{key} = {value}")
        }
    };
    let kept = |text: String, may_be_former: bool| {
        let tables = S::RENEWED.iter().flat_map(|renewed| {
            let former = renewed.former.iter();
            let former = former.filter(|former| is_default(renewed.table, former));
            former.map(|former| (below(renewed.table, former.0), former.1))
        });
        // What has not changed is no former default.
        let former = tables.filter(|(key, value)| may_be_former && !is_present(key, value));
        let former = former.map(|(key, _)| key).collect();
        Renewal::Kept { text, former }
    };
    let mut new = text.to_owned();
    if version.is_none() {
        let Some(text) = numbered(text, S::VERSION) else {
            return Renewal::None;
        };
        new = text;
        let keys = S::RENEWED.iter().flat_map(|renewed| {
            let names = renewed.former.iter();
            names.map(|former| below(renewed.table, former.0))
        });
        let gone: Vec<_> = keys.filter(|key| !present.contains_key(key)).collect();
        if !gone.iter().any(|key| old.contains_key(key)) {
            return kept(new, gone.is_empty());
        }
    }
    let unchanged = new.clone();
    let mut lost = Vec::new();
    for renewed in S::RENEWED {
        // What an admin has set, by the names of today. First what only the present version has.
        let within = format!("{}.", renewed.table);
        let others = old.iter().filter(|(key, _)| {
            let name = key.strip_prefix(&within);
            name.is_some_and(|name| renewed.former.iter().all(|former| former.0 != name))
        });
        let mut own: Vec<(String, String)> = Vec::new();
        for (key, value) in others {
            if !present.contains_key(key) {
                lost.push(line(renewed.table, key, value));
            } else if !is_present(key, value) {
                own.push((key.clone(), value.clone()));
            }
        }
        // Then what has kept its name, before what has got another.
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
                lost.push(line(renewed.table, &key, value));
            } else {
                own.push((now, value.clone()));
            }
        }
        match exchange(&new, &shipped, renewed.table, &own) {
            Some(text) => new = text,
            None => return kept(unchanged, true),
        }
    }
    let version = [(VERSION_KEY.to_owned(), S::VERSION.to_string())];
    match replaced(&new, &version) {
        Some(text) => Renewal::Done { text, lost },
        None => kept(unchanged, true),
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
    fn a_file_without_a_version_is_told_by_its_names() {
        let kept = |text: String| {
            let former = Vec::new();
            Renewal::Kept { text, former }
        };
        let version = "# The format of this file. Do not change it.\nconfig-version = 2\n";
        // The section is new, or the plugin has added it at an earlier start.
        let first = format!("most = 4\n\n{version}");
        assert_eq!(renew::<Zoo>("most = 4\n"), kept(first.clone()));
        let present = "\n[colors]\ntext = \"gray\"\nname = \"#e6b04a\"\nvalue = \"white\"\n";
        let text = format!("most = 4\n{present}");
        assert_eq!(renew::<Zoo>(&text), kept(first.clone() + present));
        // An admin's own, also where a former default was the same.
        let own = present.replace("#e6b04a", "gold").replace("white", "aqua");
        let text = format!("most = 4\n{own}");
        assert_eq!(renew::<Zoo>(&text), kept(first + &own));

        // Former names, also beside those that a later version has added.
        let unnumbered = OLD.replace("config-version = 1\n", "");
        let added = unnumbered.replace("[colors]\n", "[colors]\ntext = \"gray\"\n");
        for (old, color) in [
            (unnumbered, "gray"),
            (added.clone(), "gray"),
            (added.replace("light_purple", "red"), "red"),
        ] {
            let Renewal::Done { text, lost } = renew::<Zoo>(&old) else {
                panic!("not renewed: {old}");
            };
            let (zoo, problems) = Zoo::parse("", &text.replace("[lions]\nmeat = 5\n", ""));
            let colors =
                [&zoo.colors.text, &zoo.colors.name, &zoo.colors.value].map(String::as_str);
            assert_eq!((zoo.most, colors), (5, [color, "#e6b04a", "aqua"]));
            assert_eq!((problems, lost), (vec![], vec![]));
            assert!(text.contains(version));
            assert_eq!(renew::<Zoo>(&text), Renewal::None);
        }
    }

    settings! {
        /// A shop.
        struct Shop {
            colors: Colors,
        }
        renewed 2 {
            "colors" => &[("name", "\"gold\"", "name"), ("value", "\"white\"", "value")],
        }
    }

    #[test]
    fn an_unusual_file_is_left_alone() {
        let kept = |text: &str, keys: &[&str]| {
            let former = keys.iter().map(|&key| key.to_owned()).collect();
            let text = text.to_owned();
            Renewal::Kept { text, former }
        };
        let dotted = "config-version = 1\ncolors.name = \"gold\"\n";
        assert_eq!(renew::<Zoo>(dotted), kept(dotted, &["colors.name"]));
        assert_eq!(renew::<Zoo>("config-version = [\n"), Renewal::None);
        assert_eq!(renew::<Zoo>("config-version = 3\n"), Renewal::None);
        // Without a name that is gone nobody can tell: the value stays, and an admin learns of it
        // once. What is a default today, too, is not named.
        let text = "[colors]\nname = \"gold\"\nvalue = \"white\"\n";
        let Renewal::Kept { text: new, former } = renew::<Shop>(text) else {
            panic!("not kept");
        };
        assert_eq!(former, ["colors.name"]);
        assert!(new.ends_with(text) && new.contains("config-version = 2"));
        assert_eq!(renew::<Shop>(&new), Renewal::None);
        // What is gone is no mistake there.
        let (_, problems) = Zoo::parse("", &OLD.replace("[lions]\nmeat = 5\n", ""));
        assert!(problems.iter().all(crate::files::Problem::is_notice));
        assert_eq!(problems.len(), 2);
    }
}
