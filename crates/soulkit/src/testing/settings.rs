//! A check over all settings of a plugin.

use crate::config::{Part, Plain, Section, Shape, bare_or_quoted};

/// Checks that every setting is explained, whether or not its section is, that the file with the
/// defaults, read again, gives the defaults, and that what a rule says about itself with
/// [`Rule::shape`](crate::config::Rule::shape) is what it reads: at both ends of each range, and
/// beyond them. A rule may also take a value in another form than its shape has, such as `5` for the
/// text `"5"`, if it writes it as the shape says. A value behind the mark `none` has to be one the rule reads.
///
/// # Panics
///
/// If anything is wrong.
pub fn check_settings<S: Section>() {
    let defaults = S::default();
    let parts = defaults.parts("");
    for part in &parts {
        let place = &part.path;
        for entry in &part.entries {
            let name = &entry.name;
            assert!(
                !entry.about.trim().is_empty(),
                "[{place}] {name} is not explained"
            );
            let table = match &*part.header {
                "" => String::new(),
                header => format!("[{header}]\n"),
            };
            let none = entry.none().map(|none| (none.to_owned(), true));
            for (value, is_allowed) in samples(&entry.shape).into_iter().chain(none) {
                let text = format!("{table}{} = {value}", bare_or_quoted(name));
                let (read, problems) = S::parse("", &text);
                let is_read = problems.is_empty()
                    && (is_allowed || is_as_given(&read.parts(""), (place, name), &value));
                assert_eq!(
                    is_read, is_allowed,
                    "[{place}] {name} = {value} does not fit {:?}: {problems:?}",
                    entry.shape
                );
            }
        }
    }
    let (read, problems) = S::parse("", &defaults.text());
    assert_eq!(problems, []);
    assert_eq!(read.parts(""), parts);
}

/// Whether a setting has just this value now, and not another form of it.
fn is_as_given(read: &[Part], (place, name): (&str, &str), value: &str) -> bool {
    let part = read.iter().find(|part| part.path == place);
    let entry = part.and_then(|part| part.entries.iter().find(|entry| entry.name == name));
    entry.is_none_or(|entry| Plain::read(&entry.value) == Plain::read(value))
}

/// Values as TOML at the edges of a shape, and whether they are allowed. None if only the rule
/// knows.
pub(crate) fn samples(shape: &Shape) -> Vec<(String, bool)> {
    let text = |text: &str| format!("{text:?}");
    let owned = |values: &[(&str, bool)]| -> Vec<(String, bool)> {
        let values = values.iter();
        values.map(|&(value, is)| (value.to_owned(), is)).collect()
    };
    match shape {
        Shape::Switch => owned(&[
            ("true", true),
            ("false", true),
            ("1", false),
            ("'true'", false),
        ]),
        &Shape::Whole { from, to } => {
            let beyond = [from.checked_sub(1), to.checked_add(1)];
            let beyond = beyond.into_iter().flatten().map(|n| (n.to_string(), false));
            let ends = [from, to].map(|end| (end.to_string(), true));
            let others = owned(&[("'1'", false), ("true", false)]);
            ends.into_iter().chain(beyond).chain(others).collect()
        }
        &Shape::Decimal { from, to } => {
            let beyond = [from.next_down(), to.next_up()].into_iter();
            let beyond = beyond.filter(|end| end.is_finite());
            let ends = [from, to].map(|end| (format!("{end:?}"), true));
            let beyond = beyond.map(|end| (format!("{end:?}"), false));
            let others = owned(&[("nan", false), ("'1'", false)]);
            ends.into_iter().chain(beyond).chain(others).collect()
        }
        &Shape::Text { least, most, .. } => {
            let long = |length: usize| text(&"a".repeat(length));
            let mut values = vec![(long(least), true), ("1".to_owned(), false)];
            values.extend(least.checked_sub(1).map(|less| (long(less), false)));
            if let Some(most) = most {
                values.extend([(long(most), true), (long(most + 1), false)]);
            }
            values
        }
        Shape::Word { words } => {
            let other = words.concat() + "?";
            let words = words.iter().map(|word| (text(word), true));
            words
                .chain([(text(&other), false), ("1".to_owned(), false)])
                .collect()
        }
        Shape::Id => owned(&[
            ("'stone'", true),
            ("'minecraft:stone'", true),
            ("'a stone'", false),
            ("1", false),
        ]),
        Shape::Color | Shape::Style => {
            let is_style = *shape == Shape::Style;
            owned(&[
                ("'none'", true),
                ("'dark_red'", true),
                ("'#ffaa00'", true),
                ("'red bold'", is_style),
                ("'golden'", false),
                ("1", false),
            ])
        }
        Shape::List { of, most } => {
            let list = |value: &str, count: usize| format!("[{}]", vec![value; count].join(", "));
            of_many(of, *most, &list)
        }
        Shape::Table { of, most } => {
            let table = |value: &str, count: usize| {
                let entries: Vec<_> = (0..count).map(|at| format!("k{at} = {value}")).collect();
                format!("{{ {} }}", entries.join(", "))
            };
            of_many(of, *most, &table)
        }
        Shape::Span | Shape::Checked => Vec::new(),
    }
}

/// The same for several values of a shape, put together by `many`.
fn of_many(of: &Shape, most: usize, many: &dyn Fn(&str, usize) -> String) -> Vec<(String, bool)> {
    let mut values = vec![(many("", 0), true), ("1".to_owned(), false)];
    let of = samples(of);
    if let Some((value, _)) = of.iter().find(|(_, is_allowed)| *is_allowed) {
        values.extend([(many(value, most), true), (many(value, most + 1), false)]);
    }
    if most > 0 {
        let single = of.iter();
        values.extend(single.map(|(value, is_allowed)| (many(value, 1), *is_allowed)));
    }
    values
}
