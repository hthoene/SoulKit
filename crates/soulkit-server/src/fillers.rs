//! The placeholders of other plugins in the texts an admin has changed: `{luckperms_prefix}`.
//!
//! When the texts are read, each placeholder gives way to an argument behind those of the
//! message, `%33$s`, and its value is sent as that argument. So the server goes on choosing the
//! language, a value is shown as it is, and what somebody has typed is never searched for
//! placeholders.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Arc, PoisonError, RwLock};

use soulkit::texts::Overrides;
use soulshale_plugin::{Uuid, services};

/// The arguments a message can have of its own; those behind them are placeholders.
pub const FIRST: usize = 32;

/// The placeholders of the changed texts.
#[derive(Debug, Default)]
pub struct Fillers(RwLock<ByKey>);

/// Those of a text in all languages, without their braces.
type ByKey = BTreeMap<String, Arc<[String]>>;

impl Fillers {
    /// Without any.
    pub const fn new() -> Self {
        Self(RwLock::new(BTreeMap::new()))
    }

    /// Takes the placeholders out of the texts and remembers them in place of the earlier ones.
    pub fn take(&self, texts: &mut Overrides) {
        let found = take(texts);
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = found;
    }

    /// The values for the text with a key, for the arguments from [`FIRST`] on. `None` for a text
    /// without placeholders. Calls other plugins.
    pub fn values(&self, key: &str, player: Option<Uuid>) -> Option<Vec<String>> {
        let names = self.0.read().unwrap_or_else(PoisonError::into_inner);
        let names = Arc::clone(names.get(key)?);
        Some(names.iter().map(|name| value(name, player)).collect())
    }
}

/// The value of a placeholder; one that nobody knows stays as it was written.
fn value(name: &str, player: Option<Uuid>) -> String {
    let (namespace, params) = name.split_once('_').unwrap_or((name, ""));
    let value = services::placeholder(namespace, params, player);
    value
        .ok()
        .flatten()
        .unwrap_or_else(|| format!("{{{name}}}"))
}

fn take(texts: &mut Overrides) -> ByKey {
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (key, text) in texts.values_mut().flatten() {
        if text.contains('{') {
            let mut names = found.remove(key).unwrap_or_default();
            if let Some(taken) = without(text, &mut names) {
                *text = taken;
            }
            if !names.is_empty() {
                found.insert(key.clone(), names);
            }
        }
    }
    let found = found.into_iter();
    found.map(|(key, names)| (key, names.into())).collect()
}

/// The pattern with arguments for its placeholders, which are added to `names`. `None` if it
/// has none, or if it is shown as it stands because of a `%` that is no argument.
fn without(pattern: &str, names: &mut Vec<String>) -> Option<String> {
    let mut all = names.clone();
    let mut out = String::with_capacity(pattern.len());
    let mut rest = pattern;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        if let Some(name) = name(after) {
            let known = all.iter().position(|one| one == name);
            let at = known.unwrap_or_else(|| {
                all.push(name.to_owned());
                all.len() - 1
            });
            // A text takes whatever is written.
            let _ = write!(out, "%{}$s", FIRST + at + 1);
            rest = &after[name.len() + 1..];
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    (out != pattern && is_pattern(&out)).then(|| {
        *names = all;
        out
    })
}

/// The placeholder a text begins with, up to the brace that closes it. Others may stand in it,
/// but no arguments: these can be anything.
fn name(text: &str) -> Option<&str> {
    let mut depth = 1;
    let end = text.find(|sign| {
        depth += i32::from(sign == '{') - i32::from(sign == '}');
        depth == 0
    })?;
    let name = &text[..end];
    let (namespace, params) = name.split_once('_')?;
    let is_namespace = |sign: char| sign.is_ascii_alphanumeric() || "-.".contains(sign);
    let is_name = !namespace.is_empty()
        && namespace.chars().all(is_namespace)
        && !params.is_empty()
        && !params.contains("%s")
        && !params.contains("$s");
    is_name.then_some(name)
}

/// Whether each `%` in a pattern of a language file means something.
fn is_pattern(text: &str) -> bool {
    let mut signs = text.split('%').skip(1);
    while let Some(after) = signs.next() {
        if after.is_empty() {
            // `%%`: what follows is text. A single one at the end is a mistake.
            if signs.next().is_none() {
                return false;
            }
            continue;
        }
        let number = after.trim_start_matches(|sign: char| sign.is_ascii_digit());
        let is_argument =
            after.starts_with('s') || number.len() < after.len() && number.starts_with("$s");
        if !is_argument {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_become_arguments_behind_those_of_the_message() {
        let mut names = Vec::new();
        for (text, expected) in [
            ("{rank_prefix} %s set", Some("%33$s %s set")),
            ("{a_b}{rank_prefix}: %2$s%%", Some("%34$s%33$s: %2$s%%")),
            ("{math_{a_b}*5%3} {", Some("%35$s {")),
            // What was typed must not become part of a placeholder.
            ("{a_%s} {%s} {a_%1$s}", None),
            ("chest{Items:[]} {} {_x} {a_} {a b_c} {x", None),
            // Shown as it stands anyway.
            ("100 % {a_b}", None),
            ("{a_b} %", None),
            ("{a_b} %5", None),
        ] {
            assert_eq!(without(text, &mut names).as_deref(), expected, "{text}");
        }
        assert_eq!(names, ["rank_prefix", "a_b", "math_{a_b}*5%3"]);
    }

    #[test]
    fn a_text_has_the_same_arguments_in_all_languages() {
        let text = |text: &str| BTreeMap::from([("zoo.fed".to_owned(), text.to_owned())]);
        let mut texts = Overrides::from([
            ("de".to_owned(), text("{a_b} %s")),
            ("en_us".to_owned(), text("%s {c_d} {a_b}")),
            ("fr".to_owned(), text("%s")),
        ]);
        let found = take(&mut texts);
        assert_eq!(texts["de"], text("%33$s %s"));
        assert_eq!(texts["en_us"], text("%s %34$s %33$s"));
        assert_eq!(texts["fr"], text("%s"));
        assert_eq!(found.len(), 1);
        assert_eq!(*found["zoo.fed"], ["a_b", "c_d"]);
        assert_eq!(take(&mut texts), ByKey::new());
    }
}
