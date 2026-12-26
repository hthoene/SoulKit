//! A check over the translations of a plugin.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::language::{Form, Language, name};
use crate::marks::{Piece, arguments, numbered, pieces};
use crate::texts;

const ENGLISH: &str = "en_us";

/// Languages whose countries Minecraft tells apart. Any other has one file for all its players.
const WITH_COUNTRIES: [&str; 7] = ["de", "en", "es", "fr", "nl", "pt", "zh"];

/// The texts of a language by their keys.
type Texts = BTreeMap<String, String>;

/// Checks the language files in a folder and the folders in it. Every other language is compared
/// with `en_us.json`: a text English does not have, other arguments, another command between
/// backticks, a form for counts that is missing or that the language does not have, and a file
/// whose name leaves out players are mistakes. A text that is missing is none, since English stands
/// in for it; the test prints how much of each language is there.
///
/// ```no_run
/// soulkit::testing::check_languages(concat!(env!("CARGO_MANIFEST_DIR"), "/lang"));
/// ```
///
/// # Panics
///
/// With a list of all mistakes, or if a file cannot be read.
pub fn check_languages(folder: impl AsRef<Path>) {
    let languages = read(folder.as_ref());
    let english = languages.get(ENGLISH);
    let english = english.unwrap_or_else(|| panic!("there is no {ENGLISH}.json"));
    let mut wrong = mistakes_of_english(english);
    for (language, texts) in languages.iter().filter(|(name, _)| *name != ENGLISH) {
        wrong.extend(mistakes(language, texts, english));
        let whole = |texts: &Texts| texts.keys().map(|key| base(key).to_owned()).collect();
        let (all, there): (BTreeSet<_>, BTreeSet<_>) = (whole(english), whole(texts));
        let there = all.intersection(&there).count();
        println!("{language}: {there} of {} texts", all.len());
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

fn read(folder: &Path) -> BTreeMap<String, Texts> {
    let list = |folder: &Path| {
        let entries = fs::read_dir(folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display()));
        entries.flatten().map(|entry| entry.path())
    };
    let mut languages: BTreeMap<String, Texts> = BTreeMap::new();
    let below = list(folder).filter(|path| path.is_dir());
    for file in below.chain([folder.to_owned()]).flat_map(|f| list(&f)) {
        if file.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let shown = file.display();
        let json = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{shown}: {e}"));
        let texts: Texts = serde_json::from_str(&json).unwrap_or_else(|e| panic!("{shown}: {e}"));
        let language = file.file_stem().unwrap_or_default().to_string_lossy();
        languages
            .entry(language.into_owned())
            .or_default()
            .extend(texts);
    }
    languages
}

/// The key of a text without its form.
fn base(key: &str) -> &str {
    Form::split(key).map_or(key, |(key, _)| key)
}

fn in_form(key: &str, form: Form) -> String {
    format!("{key}{}", form.suffix())
}

fn mistakes_of_english(texts: &Texts) -> Vec<String> {
    let mut wrong = Vec::new();
    for (key, text) in texts {
        let mut say = |what: &str| wrong.push(format!("{ENGLISH}.json: {key}: {what}"));
        if arguments(text).is_none() {
            say("a % stands for nothing; write %% for the sign itself");
        }
        let Some((key, form)) = Form::split(key) else {
            continue;
        };
        if texts.contains_key(key) {
            say("the same text is there without a form");
        }
        let forms = Language::ENGLISH.forms();
        if !forms.contains(&form) {
            say("English has no such form");
        }
        for form in forms {
            if !texts.contains_key(&in_form(key, *form)) {
                say(&format!("{} is missing", form.suffix()));
            }
        }
    }
    wrong
}

fn mistakes(file: &str, texts: &Texts, english: &Texts) -> Vec<String> {
    let mut wrong = Vec::new();
    let (alone, country) = file.split_once('_').unwrap_or((file, ""));
    if name(file).as_deref() != Some(file) {
        wrong.push(format!("{file}.json: this is no name of a language"));
    } else if !country.is_empty() && (country == alone || !WITH_COUNTRIES.contains(&alone)) {
        wrong.push(format!(
            "{file}.json: call it {alone}.json, or players from other countries get English"
        ));
    }
    let language = Language::of(file);
    // The library's texts stand among those of the plugin, below its name.
    let original = |key: &str| {
        let own = || key.split_once('.').and_then(|(_, key)| texts::own(key));
        english.get(key).map(String::as_str).or_else(own)
    };
    for (key, text) in texts {
        let mut say = |what: &str| wrong.push(format!("{file}.json: {key}: {what}"));
        let counted = |key| original(&in_form(key, Form::Other));
        let (english, form) = match (original(key), Form::split(key)) {
            (_, Some((key, form))) if counted(key).is_some() => (counted(key), Some((key, form))),
            (Some(english), _) => (Some(english), None),
            _ => (None, None),
        };
        let Some(english) = english else {
            say(if counted(key).is_some() {
                "this text counts, so it needs a form, such as _other"
            } else {
                "English has no such text"
            });
            continue;
        };
        let mut may_lack = 0;
        if let Some((key, form)) = form {
            if !language.forms().contains(&form) {
                say("no number has this form in this language");
            }
            for form in language.forms() {
                if !texts.contains_key(&in_form(key, *form)) {
                    say(&format!("{} is missing", form.suffix()));
                }
            }
            // "One plot" needs no number, "%s plots" does.
            let counts = (0..=200).filter(|&count| language.form(count) == form);
            may_lack = usize::from(counts.count() == 1);
        }
        match (arguments(text), arguments(english)) {
            (None, _) => say("a % stands for nothing; write %% for the sign itself"),
            (Some(own), Some(english))
                if !own.is_subset(&english) || own.len() + may_lack < english.len() =>
            {
                say("the arguments are not those of the English text");
            }
            _ => {}
        }
        if typed(text) != typed(english) {
            say("what stands between backticks is not the same, but it is typed in every language");
        }
    }
    wrong
}

/// What can be typed in a text, in any order.
fn typed(text: &str) -> Vec<String> {
    let text = numbered(text);
    let typed = pieces(&text).filter_map(|piece| match piece {
        Piece::Typed(typed) => Some(typed.to_owned()),
        _ => None,
    });
    let mut typed: Vec<_> = typed.collect();
    typed.sort_unstable();
    typed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(texts: &[(&str, &str)]) -> Texts {
        let texts = texts.iter();
        texts
            .map(|&(key, text)| (key.to_owned(), text.to_owned()))
            .collect()
    }

    #[test]
    fn mistakes_in_translations_are_found() {
        let english = texts(&[
            ("zoo.fed_one", "Fed %s animal in %s."),
            ("zoo.fed_other", "Fed %s animals in %s."),
            ("zoo.how", "Type `/feed %s`, %s."),
        ]);
        let none: [String; 0] = [];
        assert_eq!(mistakes_of_english(&english), none);
        let found = |file: &str, own: &[(&str, &str)]| mistakes(file, &texts(own), &english);
        let good = [
            ("zoo.common.usage", "So: %s"),
            ("zoo.fed_one", "Ein Tier in %2$s."),
            ("zoo.fed_other", "In %2$s: %1$s Tiere."),
            ("zoo.how", "%2$s, tippe `/feed %1$s`."),
        ];
        assert_eq!(found("de", &good), none);
        assert_eq!(found("fr_ca", &[]), none);
        // French counts none as one, so "one" needs the number.
        assert_eq!(found("fr", &good).len(), 3);
        assert_eq!(found("de_de", &[]).len(), 1);
        assert_eq!(found("pl_pl", &[]).len(), 1);
        assert_eq!(found("Deutsch!", &[]).len(), 1);
        for (key, text) in [
            ("zoo.gone", "Weg"),
            ("zoo.fed", "%s Tiere in %s"),
            ("zoo.how", "Tippe `/feed %s`."),
            ("zoo.how", "Tippe `/feed %s`, %s %s."),
            ("zoo.how", "Tippe `/füttere %s`, %s."),
            ("zoo.how", "Zu 100% `/feed %s`, %s."),
        ] {
            assert_eq!(found("de", &[(key, text)]).len(), 1, "{text}");
        }
        let lacks = found("pl", &[("zoo.fed_other", "%s w %s")]);
        assert_eq!(lacks.len(), 3, "{lacks:?}");
    }

    #[test]
    fn english_has_all_its_forms() {
        let wrong = texts(&[("zoo.a_one", "%s"), ("zoo.b_few", "%s"), ("zoo.b", "5%")]);
        // a: other; b: the whole text, few, one, other, and the sign.
        assert_eq!(mistakes_of_english(&wrong).len(), 6);
    }
}
