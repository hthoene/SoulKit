//! The values of a file, asked for one after the other.

use std::collections::BTreeMap;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::rule::{Rule, Value};
use super::section::is_within;
use crate::files::Problem;
use crate::message::{Message, Tone};

/// The values of a file that nobody has asked for yet, and what was wrong so far. For settings
/// [`settings!`](crate::settings) cannot describe; the others are read with it too.
#[derive(Debug)]
pub struct Reader<'a> {
    file: &'a str,
    text: &'a str,
    /// By their whole keys. Of tables only empty ones are here.
    values: BTreeMap<String, Spanned<DeValue<'a>>>,
    /// The names of the tables directly below a table, by its whole key.
    sections: BTreeMap<String, Vec<String>>,
    problems: Vec<Problem>,
}

impl<'a> Reader<'a> {
    /// Reads the text of a file. If it is no TOML, that is the only problem and all settings
    /// keep their values.
    pub fn new(file: &'a str, text: &'a str) -> Self {
        let mut reader = Self {
            file,
            text,
            values: BTreeMap::new(),
            sections: BTreeMap::new(),
            problems: Vec::new(),
        };
        match DeTable::parse(text) {
            Ok(table) => {
                flatten(
                    "",
                    table.into_inner(),
                    &mut reader.values,
                    &mut reader.sections,
                );
            }
            Err(error) => {
                let what = Message::new("common.config.syntax").arg(error.message());
                let line = error.span().map(|span| line(text, span.start));
                reader.problem(line, String::new(), what);
            }
        }
        reader
    }

    fn problem(&mut self, line: Option<usize>, key: String, what: Message) {
        self.problems.push(Problem {
            file: self.file.to_owned(),
            line,
            key,
            what,
        });
    }

    /// Reads the value of a key as a rule says. Without one, or with a wrong one, `into` stays as
    /// it is.
    pub fn read<R: Rule>(&mut self, key: &str, into: &mut R::Value, rule: &R) {
        rule.take(self, key, into);
    }

    /// The same for a secret one: what is wrong with it is told without the rule's words, which
    /// could repeat it.
    #[doc(hidden)]
    pub fn read_secret<R: Rule>(&mut self, key: &str, into: &mut R::Value, rule: &R) {
        let before = self.problems.len();
        self.read(key, into, rule);
        for problem in self.problems.iter_mut().skip(before) {
            problem.what = Message::new("common.config.not-secret");
        }
    }

    /// The value of exactly this key.
    pub(super) fn value<T>(
        &mut self,
        key: &str,
        read: impl FnOnce(&Value<'_>) -> Result<T, Message>,
    ) -> Option<T> {
        let value = self.values.remove(key)?;
        match read(&Value(value.get_ref())) {
            Ok(value) => Some(value),
            Err(what) => {
                let line = line(self.text, value.span().start);
                self.problem(Some(line), key.to_owned(), what);
                None
            }
        }
    }

    /// The whole keys below a table that nobody has asked for yet; `None` if the table is not in
    /// the file at all.
    pub(super) fn below(&mut self, table: &str) -> Option<Vec<String>> {
        let is_empty = self
            .values
            .get(table)
            .is_some_and(|value| value.get_ref().is_table());
        if is_empty {
            self.values.remove(table);
        }
        let below = |key: &&String| key.strip_prefix(table).is_some_and(|k| k.starts_with('.'));
        let keys: Vec<_> = self.values.keys().filter(below).cloned().collect();
        (is_empty || !keys.is_empty()).then_some(keys)
    }

    /// The whole keys of all values nobody has asked for yet.
    pub(super) fn keys(self) -> Vec<String> {
        self.values.into_keys().collect()
    }

    /// Reports a key as wrong and forgets its value.
    pub(super) fn refuse(&mut self, key: &str, what: Message) {
        let refused = |_: &Value<'_>| Err::<(), _>(what);
        self.value(key, refused);
    }

    /// Forgets a setting or a whole section that earlier versions of the plugin had. If the file
    /// still has it, that is no mistake; one [notice](Problem::is_notice) says `why` it is gone.
    /// [`settings!`](crate::settings) calls this for what stands behind `gone`.
    pub fn gone(&mut self, key: &str, why: &str) {
        let mut first: Option<usize> = None;
        self.values.retain(|own, value| {
            let stays = !is_within(own, key);
            if !stays {
                let at = value.span().start;
                first = Some(first.map_or(at, |first| first.min(at)));
            }
            stays
        });
        if let Some(at) = first {
            let what = Message::new("common.config.gone").arg(why);
            let line = line(self.text, at);
            self.problem(Some(line), key.to_owned(), what.tone(Tone::Quiet));
        }
    }

    /// The names of the tables below a table that hold a value nobody has asked for yet.
    pub fn tables(&self, table: &str) -> Vec<String> {
        let mut names: Vec<String> = self
            .values
            .keys()
            .filter_map(|key| key.strip_prefix(table)?.strip_prefix('.')?.rsplit_once('.'))
            .map(|(name, _)| name.to_owned())
            .collect();
        names.dedup();
        names
    }

    /// The names of the tables directly below a table, each as a whole even if it has a dot.
    pub(super) fn sections(&self, table: &str) -> Vec<String> {
        self.sections.get(table).cloned().unwrap_or_default()
    }

    /// Everything that was wrong. Values nobody has asked for are unknown keys.
    pub fn finish(mut self) -> Vec<Problem> {
        for (key, value) in std::mem::take(&mut self.values) {
            if value.get_ref().is_table() {
                continue;
            }
            let line = line(self.text, value.span().start);
            self.problem(Some(line), key, Message::new("common.config.unknown-key"));
        }
        self.problems.sort_by_key(|problem| problem.line);
        self.problems
    }
}

/// A mistake that shows only when several settings, or the server, are asked, with the line of its
/// key in the text of the file. If the key is that of a table, the first setting in it counts; what
/// the file does not say has no line.
///
/// ```
/// use soulkit::config::mistake;
/// use soulkit::message::Message;
///
/// let text = "[plot]\nlowest = 9\nhighest = 5";
/// let what = Message::new("settings.below-lowest");
/// assert_eq!(mistake("config.toml", text, "plot.highest", what).line, Some(3));
/// ```
pub fn mistake(file: &str, text: &str, key: &str, what: Message) -> Problem {
    let values = Reader::new(file, text).values.into_iter();
    let own = values.filter(|(own, _)| is_within(own, key));
    let first = own.map(|(_, value)| value.span().start).min();
    Problem {
        file: file.to_owned(),
        line: first.map(|at| line(text, at)),
        key: key.to_owned(),
        what,
    }
}

fn flatten<'a>(
    above: &str,
    table: DeTable<'a>,
    out: &mut BTreeMap<String, Spanned<DeValue<'a>>>,
    sections: &mut BTreeMap<String, Vec<String>>,
) {
    for (key, value) in table {
        let path = if above.is_empty() {
            key.get_ref().to_string()
        } else {
            format!("{above}.{}", key.get_ref())
        };
        let span = value.span();
        if value.get_ref().is_table() {
            let names = sections.entry(above.to_owned()).or_default();
            names.push(key.get_ref().to_string());
        }
        match value.into_inner() {
            DeValue::Table(table) if !table.is_empty() => flatten(&path, table, out, sections),
            value => {
                out.insert(path, Spanned::new(span, value));
            }
        }
    }
}

/// The number of the line a byte is in.
fn line(text: &str, at: usize) -> usize {
    let before = text.as_bytes().iter().take(at);
    before.filter(|&&byte| byte == b'\n').count() + 1
}

#[cfg(test)]
mod tests {
    use super::super::{Choice, Switch, Whole};
    use super::*;
    use crate::testing::Rng;

    fn problems(reader: Reader<'_>) -> Vec<(Option<usize>, String, String)> {
        let problems = reader.finish().into_iter();
        problems
            .map(|p| (p.line, p.key, p.what.render(&|_| None)))
            .collect()
    }

    #[test]
    fn values_replace_defaults_and_wrong_ones_do_not() {
        let text = "a = 0x10\nb.c = true\n[d]\ne = \"two\"\nf = 99\ng = 'x'\n[d.h]\ni = 1\n[j]";
        let mut reader = Reader::new("config.toml", text);
        let (mut a, mut c, mut e, mut f, mut g, mut missing) = (1_u32, false, 1, 5_i64, 7, 3_u8);
        reader.read("a", &mut a, &Whole(0, 20));
        reader.read("b.c", &mut c, &Switch);
        reader.read("d.e", &mut e, &Choice(&[("one", 1), ("two", 2)]));
        reader.read("d.f", &mut f, &Whole(0, 10));
        reader.read("d.g", &mut g, &Choice(&[("one", 1)]));
        reader.read("missing", &mut missing, &Whole(0, 9));
        assert_eq!((a, c, e, f, g, missing), (16, true, 2, 5, 7, 3));
        assert_eq!(reader.tables("d"), ["h"]);
        assert_eq!(
            problems(reader),
            [
                (Some(5), "d.f".into(), "common.config.not-whole".into()),
                (Some(6), "d.g".into(), "common.not-in-list".into()),
                (Some(8), "d.h.i".into(), "common.config.unknown-key".into()),
            ]
        );
    }

    #[test]
    fn a_broken_file_is_one_problem_with_its_line() {
        let reader = Reader::new("config.toml", "a = 1\nb = = 2\nc = 3");
        let problems = problems(reader);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].0, Some(2));
    }

    #[test]
    fn damaged_files_do_no_harm() {
        let text = include_str!("reader.rs").as_bytes();
        let mut random = Rng::new(7);
        for _ in 0..200 {
            let start = random.below(u32::try_from(text.len()).unwrap()) as usize;
            let end = (start + random.below(60) as usize).min(text.len());
            let text = String::from_utf8_lossy(&text[start..end]);
            Reader::new("config.toml", &text).finish();
        }
    }
}
