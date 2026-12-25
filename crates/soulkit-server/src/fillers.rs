//! What in the texts gives way to arguments: the placeholders of other plugins that an admin has
//! written, `{luckperms_prefix}`, and what stands between backticks and can be typed, and the
//! dots between parts of a line, which have a colour of their own.
//!
//! Each of them becomes an argument behind those of the message, `%33$s`, and its value is sent as
//! that argument. So the server goes on choosing the language, a value is shown as it is, and what
//! somebody has typed is never searched for placeholders. Of a text with several sentences the
//! first one and the others get keys of their own, for messages that show a reason in another
//! colour than the way out.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::sync::{Arc, PoisonError, RwLock};

use soulkit::marks::{Piece, has_typed_arguments, numbered, pieces, reason};
use soulkit::texts::Overrides;
use soulshale_plugin::{Uuid, services};

/// The arguments a message can have of its own; those behind them are fillers.
pub const FIRST: usize = 32;

/// What the key of the first sentence has behind that of the text, and what that of the others.
pub const REASON: &str = "#reason";
pub const WAY_OUT: &str = "#way-out";

/// What an argument behind those of the message stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filler {
    /// A placeholder of another plugin, without its braces. Only in the texts of an admin.
    Placeholder(String),
    /// Something to type; it can hold arguments of the message.
    Typed(String),
    /// A dot between parts of the line.
    Dot,
}

/// A text of the language files as it is sent.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// The English pattern with its fillers as arguments.
    pub english: String,
    /// What the arguments from [`FIRST`] on stand for.
    pub fillers: Vec<Filler>,
    /// Whether [`REASON`] and [`WAY_OUT`] have texts.
    pub is_split: bool,
}

/// Texts by their keys, for the server.
pub type Patterns = BTreeMap<String, String>;

/// The texts that were asked for so far.
#[derive(Debug, Default)]
pub struct Fillers(RwLock<State>);

#[derive(Debug, Default)]
struct State {
    /// By their whole keys.
    taken: HashMap<String, Arc<Taken>>,
    /// The English texts of the package that the server has in another form now.
    package: HashMap<String, String>,
    changed: Overrides,
    /// The languages in which an admin has or had a text of their own, by keys.
    locales: BTreeSet<(String, String)>,
}

impl Fillers {
    /// Without any.
    pub fn new() -> Self {
        Self::default()
    }

    /// The text with this key. The first time `package` gives the English text of the package, and
    /// `register` hands the server what it has to know, by language.
    pub fn text(
        &self,
        key: &str,
        locale: &str,
        package: impl FnOnce() -> Option<String>,
        register: impl Fn(&str, &Patterns),
    ) -> Option<Arc<Taken>> {
        {
            let state = self.0.read().unwrap_or_else(PoisonError::into_inner);
            if let Some(taken) = state.taken.get(key) {
                return Some(Arc::clone(taken));
            }
        }
        let mut state = self.0.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(taken) = state.taken.get(key) {
            return Some(Arc::clone(taken));
        }
        let package = match state.package.get(key) {
            Some(text) => text.clone(),
            None => package()?,
        };
        let changed = state.changed.iter();
        let mut texts: BTreeMap<&str, (&str, bool)> = changed
            .filter_map(|(locale, texts)| Some((locale.as_str(), (texts.get(key)?.as_str(), true))))
            .collect();
        texts.entry(locale).or_insert((&package, false));
        // Where an admin has taken a text back, the sentences of the earlier one go too.
        let from = (key.to_owned(), String::new());
        for (_, locale) in state.locales.range(from..).take_while(|(of, _)| of == key) {
            texts.entry(locale).or_insert((&package, false));
        }
        let (taken, patterns) = take(key, locale, &texts);
        for (locale, patterns) in &patterns {
            register(locale, patterns);
        }
        let taken = Arc::new(taken);
        state.package.insert(key.to_owned(), package);
        state.taken.insert(key.to_owned(), Arc::clone(&taken));
        Some(taken)
    }

    /// The English text of the package if the server has it in another form now.
    pub fn of_package(&self, key: &str) -> Option<String> {
        let state = self.0.read().unwrap_or_else(PoisonError::into_inner);
        state.package.get(key).cloned()
    }

    /// Takes over the texts an admin has changed, in place of the earlier ones.
    pub fn change(&self, changed: Overrides) {
        let mut state = self.0.write().unwrap_or_else(PoisonError::into_inner);
        state.taken.clear();
        for (locale, texts) in &changed {
            let keys = texts.keys().map(|key| (key.clone(), locale.clone()));
            state.locales.extend(keys);
        }
        state.changed = changed;
    }
}

/// The value of a placeholder; one that nobody knows stays as it was written. Calls other
/// plugins.
pub fn value(name: &str, player: Option<Uuid>) -> String {
    let (namespace, params) = name.split_once('_').unwrap_or((name, ""));
    let value = services::placeholder(namespace, params, player);
    value
        .ok()
        .flatten()
        .unwrap_or_else(|| format!("{{{name}}}"))
}

/// Takes the fillers out of a text in all its languages, and gives what the server has to know.
/// Each text comes with whether an admin has written it.
fn take(
    key: &str,
    english: &str,
    texts: &BTreeMap<&str, (&str, bool)>,
) -> (Taken, BTreeMap<String, Patterns>) {
    let mut taken = Taken::default();
    let mut patterns = BTreeMap::new();
    for (&locale, &(text, is_changed)) in texts {
        let pattern = without(text, is_changed, &mut taken.fillers);
        let pattern = pattern.unwrap_or_else(|| text.to_owned());
        let sentences = reason(&pattern);
        taken.is_split |= sentences.is_some();
        if locale == english {
            taken.english.clone_from(&pattern);
        }
        patterns.insert(locale.to_owned(), (text, pattern, sentences));
    }
    let is_split = taken.is_split;
    let patterns = patterns
        .into_iter()
        .map(|(locale, (text, pattern, sentences))| {
            let mut own = Patterns::new();
            if is_split {
                let (reason, way_out) =
                    sentences.unwrap_or_else(|| (pattern.clone(), String::new()));
                own.insert(format!("{key}{REASON}"), reason);
                own.insert(format!("{key}{WAY_OUT}"), way_out);
            }
            if pattern != text {
                own.insert(key.to_owned(), pattern);
            }
            (locale, own)
        });
    let patterns = patterns.filter(|(_, own)| !own.is_empty()).collect();
    (taken, patterns)
}

/// The pattern with arguments for its fillers, which are added to `fillers`; placeholders only if
/// an admin `is_free` to write some. `None` if it has none, or if it is shown as it stands because
/// of a `%` that is no argument.
fn without(pattern: &str, is_free: bool, fillers: &mut Vec<Filler>) -> Option<String> {
    let mut all = fillers.clone();
    let mut out = String::with_capacity(pattern.len());
    let counted = has_typed_arguments(pattern).then(|| numbered(pattern));
    let pieces = pieces(counted.as_deref().unwrap_or(pattern));
    let mut put = |filler: Filler, out: &mut String| {
        let known = all.iter().position(|one| *one == filler);
        let at = known.unwrap_or_else(|| {
            all.push(filler);
            all.len() - 1
        });
        // A text takes whatever is written.
        let _ = write!(out, "%{}$s", FIRST + at + 1);
    };
    for piece in pieces {
        let mut rest = match piece {
            Piece::Typed(typed) => {
                put(Filler::Typed(typed.to_owned()), &mut out);
                continue;
            }
            Piece::Dot => {
                put(Filler::Dot, &mut out);
                continue;
            }
            Piece::Text(text) => text,
        };
        while let Some((before, after)) = rest.split_once('{') {
            out.push_str(before);
            if let Some(name) = name(after).filter(|_| is_free) {
                put(Filler::Placeholder(name.to_owned()), &mut out);
                rest = &after[name.len() + 1..];
            } else {
                out.push('{');
                rest = after;
            }
        }
        out.push_str(rest);
    }
    (out != pattern && is_pattern(&out)).then(|| {
        *fillers = all;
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

    fn placeholder(name: &str) -> Filler {
        Filler::Placeholder(name.to_owned())
    }

    #[test]
    fn placeholders_become_arguments_behind_those_of_the_message() {
        let mut names = Vec::new();
        for (text, expected) in [
            ("{rank_prefix} %s set", Some("%33$s %s set")),
            ("{a_b}{rank_prefix}: %2$s%%", Some("%34$s%33$s: %2$s%%")),
            ("{math_{a_b}*5%3} {", Some("%35$s {")),
            ("%s · %s·", Some("%s%36$s%s·")),
            // What was typed must not become part of a placeholder.
            ("{a_%s} {%s} {a_%1$s}", None),
            ("chest{Items:[]} {} {_x} {a_} {a b_c} {x", None),
            // Shown as it stands anyway.
            ("100 % {a_b}", None),
            ("{a_b} %", None),
            ("{a_b} %5", None),
        ] {
            let found = without(text, true, &mut names);
            assert_eq!(found.as_deref(), expected, "{text}");
        }
        let expected = ["rank_prefix", "a_b", "math_{a_b}*5%3"].map(placeholder);
        assert_eq!(names[..3], expected);
        assert_eq!(names[3..], [Filler::Dot]);
        // The package's own braces are text.
        assert_eq!(without("{a_b}", false, &mut names), None);
    }

    #[test]
    fn arguments_beside_and_in_what_can_be_typed_keep_their_order() {
        let mut fillers = Vec::new();
        let text = "%s of %s are missing. `/zoo find %s` brings %s back at 5 %%.";
        let found = without(text, false, &mut fillers).unwrap();
        assert_eq!(
            found,
            "%1$s of %2$s are missing. %33$s brings %4$s back at 5 %%."
        );
        assert_eq!(fillers, [Filler::Typed("/zoo find %3$s".to_owned())]);
    }

    #[test]
    fn a_text_has_the_same_arguments_in_all_languages() {
        let texts = BTreeMap::from([
            ("de", ("Nur `/zoo %s`. {a_b}", true)),
            ("en_us", ("No `all`. Type `/zoo %s`.", false)),
            ("fr", ("Non", true)),
        ]);
        let (taken, patterns) = take("zoo.fed", "en_us", &texts);
        assert_eq!(taken.english, "No %35$s. Type %33$s.");
        assert!(taken.is_split);
        let typed = |text: &str| Filler::Typed(text.to_owned());
        let fillers = [typed("/zoo %1$s"), placeholder("a_b"), typed("all")];
        assert_eq!(taken.fillers, fillers);
        let of = |locale: &str, key: &str| patterns[locale].get(key).map(String::as_str);
        assert_eq!(of("de", "zoo.fed"), Some("Nur %33$s. %34$s"));
        assert_eq!(of("en_us", "zoo.fed#reason"), Some("No %35$s."));
        assert_eq!(of("en_us", "zoo.fed#way-out"), Some(" Type %33$s."));
        // Unchanged, but without the way out of another language.
        assert_eq!(of("fr", "zoo.fed"), None);
        assert_eq!(of("fr", "zoo.fed#way-out"), Some(""));
    }

    #[test]
    fn a_text_is_taken_once_until_it_changes() {
        let fillers = Fillers::default();
        let taken = |package: Option<&str>| {
            let package = package.map(str::to_owned);
            fillers.text("zoo.fed", "en_us", || package, |_, _| {})
        };
        assert_eq!(taken(None), None);
        assert_eq!(taken(Some("Type `a`.")).unwrap().english, "Type %33$s.");
        let changed = BTreeMap::from([("zoo.fed".to_owned(), "{a_b}".to_owned())]);
        fillers.change(Overrides::from([("en_us".to_owned(), changed)]));
        assert_eq!(taken(None).unwrap().fillers, [placeholder("a_b")]);
        fillers.change(Overrides::new());
        // The server has another form of it now.
        assert_eq!(taken(None).unwrap().english, "Type %33$s.");
        assert_eq!(fillers.of_package("zoo.fed").as_deref(), Some("Type `a`."));
    }
}
