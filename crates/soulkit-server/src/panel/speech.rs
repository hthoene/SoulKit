//! The language an answer is in: that of `_language`, where the plugin has it, and English
//! otherwise.
//!
//! What a page says of itself is written in English in the code and gets its translation on the way
//! out, by a key made of the English words. Everything else, such as a refusal, is a message.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use soulkit::language;
use soulkit::message::Message;
use soulkit::texts::{self, PAGES};
use soulkit_api::panel::LANGUAGE;
use soulkit_api::{Reason, Refused};
use soulshale_plugin::calls::Data;

use super::values::Shared;
use crate::texts::pattern_in;

/// The variable that makes [`compare`] write the file.
const UPDATE: &str = "UPDATE_PAGES";
/// So many letters of a text at most stand in its key.
const SHOWN: usize = 40;

/// Stands between the parts of a title.
const BETWEEN: &str = ": ";

/// Gives the translation of a text by its whole key.
pub(super) type Lookup = Box<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;

/// Whose texts an answer has, and in which language. `None`: English.
#[derive(Clone)]
pub(super) struct Speech {
    language: Option<Arc<str>>,
    shared: Shared,
}

thread_local! {
    static NOW: RefCell<Option<Speech>> = const { RefCell::new(None) };
}

/// Ends with it that this thread speaks for somebody.
pub(super) struct Speaking(Option<Speech>);

impl Drop for Speaking {
    fn drop(&mut self) {
        let before = self.0.take();
        NOW.with(|now| now.replace(before));
    }
}

impl Speech {
    pub(super) fn new(request: &Data, shared: &Shared) -> Self {
        let wanted = match request.field(LANGUAGE) {
            Some(Data::Text(wanted)) => {
                let wanted = wanted.replace('-', "_");
                // A tag can be longer than the name of a file.
                let first = || language::name(wanted.split('_').next()?);
                language::name(&wanted).or_else(first)
            }
            _ => None,
        };
        let is_english = |name: &str| name == "en" || name.starts_with("en_");
        Self {
            language: wanted.filter(|name| !is_english(name)).map(Arc::from),
            shared: shared.clone(),
        }
    }

    /// What this thread says at the moment, for one that goes on with its work.
    pub(super) fn now() -> Option<Self> {
        NOW.with(|now| now.borrow().clone())
    }

    /// From here on this thread answers in this language.
    pub(super) fn begin(speech: Option<Self>) -> Speaking {
        Speaking(NOW.with(|now| now.replace(speech)))
    }

    /// Translates what a page says of itself.
    pub(super) fn translate(&self, id: &str, page: &mut Data) {
        let Some(language) = &self.language else {
            return;
        };
        let own = self.shared.plugin.get();
        let lookup = own.and_then(|plugin| plugin.lookup.as_ref());
        each(page, &mut |text| {
            let key = format!("{id}.{}", key(text));
            let found = match lookup {
                Some(lookup) => lookup(&key, language),
                None => pattern_in(&key, language),
            };
            found.map(|text| text.replace("%%", "%"))
        });
    }
}

/// The language of whoever a page is answered for on this thread, if that is not English.
pub fn language() -> Option<Arc<str>> {
    NOW.with(|now| now.borrow().as_ref()?.language.clone())
}

/// A message for whoever is answered at the moment, as [`Panel::words`](super::Panel::words) gives
/// it: the text of a refusal, a question or a result, and the title of an object. Only where a page
/// is answered; anywhere else use the texts themselves.
pub fn told(message: &Message) -> String {
    let speech = Speech::now();
    let plugin = speech
        .as_ref()
        .and_then(|speech| speech.shared.plugin.get());
    match plugin.and_then(|plugin| plugin.words.as_ref()) {
        Some(words) => words(message),
        None => message.render(&|key| texts::own(key).map(str::to_owned)),
    }
}

/// The refusal with this message.
pub(super) fn no(reason: Reason, message: &Message) -> Refused {
    Refused::new(reason, told(message))
}

/// There is no such object.
pub(super) fn no_object(name: &str) -> Refused {
    let mut refused = Refused::not_found(&format!("object {name}"));
    refused.text = told(&Message::new("common.panel.no-object").arg(name));
    refused
}

/// The key of a text without the id of the plugin: `pages.all-worlds-there-are-3f2a`. Another text
/// has another key, so a translation never says what the English text no longer does.
fn key(text: &str) -> String {
    let mut words = String::new();
    let all = text.split(|c: char| !c.is_ascii_alphanumeric());
    for word in all.filter(|word| !word.is_empty()) {
        if !words.is_empty() && words.len() + word.len() > SHOWN {
            break;
        }
        words.push_str(&word.to_ascii_lowercase());
        words.push('-');
    }
    // FNV-1a, for what the words leave out. A test finds two texts with one key.
    let hash = text.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    format!("{PAGES}.{words}{:04x}", (hash >> 16) ^ (hash & 0xffff))
}

/// Shows a function every text a description has for people, and puts what it gives in its place.
/// Names that only repeat a path are none.
fn each(data: &mut Data, change: &mut dyn FnMut(&str) -> Option<String>) {
    let fields = match data {
        Data::List(all) => return all.iter_mut().for_each(|one| each(one, change)),
        Data::Fields(fields) => fields,
        _ => return,
    };
    let name = ["path", "value", "name", "id"]
        .iter()
        .find_map(|name| match fields.get(*name) {
            Some(Data::Text(name)) => Some(name.clone()),
            _ => None,
        });
    for (field, value) in fields {
        match (&**field, value) {
            ("title", Data::Text(text)) if is_name(text, name.as_deref()) => {}
            // A setting named with its section: each has its text alone already.
            ("title", Data::Text(text)) if text.contains(BETWEEN) => {
                let parts: Vec<_> = text.split(BETWEEN).map(&mut *change).collect();
                if let Some(parts) = parts.into_iter().collect::<Option<Vec<_>>>() {
                    *text = parts.join(BETWEEN);
                }
            }
            (
                "title" | "help" | "text" | "unit" | "none-title" | "above-title" | "empty" | "one"
                | "many" | "removal",
                Data::Text(text),
            ) => {
                if let Some(other) = change(text) {
                    *text = other;
                }
            }
            ("words", Data::List(words)) => {
                for word in words {
                    each_word(word, change);
                }
            }
            // The words of a list are names, such as those of flags.
            ("of", Data::Fields(shape)) if shape.contains_key("words") => {
                if let Some(words) = shape.get_mut("words") {
                    each(words, change);
                }
            }
            ("gone", Data::Fields(gone)) => gone.values_mut().for_each(|why| {
                if let Data::Text(text) = why
                    && let Some(other) = change(text)
                {
                    *text = other;
                }
            }),
            (
                "pages" | "blocks" | "object" | "shape" | "of" | "fields" | "columns" | "noun"
                | "facts" | "making" | "else" | "chosen",
                value,
            ) => each(value, change),
            _ => {}
        }
    }
}

/// A word without a title gets one if there is a translation of the word itself.
fn each_word(word: &mut Data, change: &mut dyn FnMut(&str) -> Option<String>) {
    each(word, change);
    let Data::Fields(fields) = word else { return };
    if let (None, Some(Data::Text(value))) = (fields.get("title"), fields.get("value"))
        && let Some(title) = change(value)
    {
        fields.insert("title".to_owned(), title.into());
    }
}

fn is_name(title: &str, name: Option<&str>) -> bool {
    name.is_some_and(|name| {
        let end = name.strip_suffix(title);
        end.is_some_and(|before| before.is_empty() || before.ends_with(['.', '-']))
    })
}

/// Compares `en_us.json` in a folder with what these descriptions say, or writes it.
#[allow(clippy::panic, reason = "only tests call it")]
pub(super) fn compare(id: &str, descriptions: Vec<Data>, folder: &Path) {
    let mut all: BTreeMap<String, String> = BTreeMap::new();
    for mut description in descriptions {
        each(&mut description, &mut |text| {
            if text.contains(char::is_alphabetic) {
                let pattern = text.replace('%', "%%");
                let key = format!("{id}.{}", key(text));
                let before = all.insert(key.clone(), pattern.clone());
                let is_same = before.is_none_or(|before| before == pattern);
                assert!(
                    is_same,
                    "two texts have the key {key}: change a word in one"
                );
            }
            None
        });
    }
    let file = folder.join("en_us.json");
    let shown = file.display();
    if std::env::var_os(UPDATE).is_some() {
        let json = serde_json::to_string_pretty(&all).unwrap_or_default();
        std::fs::create_dir_all(folder).unwrap_or_else(|e| panic!("{shown}: {e}"));
        std::fs::write(&file, json + "\n").unwrap_or_else(|e| panic!("{shown}: {e}"));
        return;
    }
    let json = std::fs::read_to_string(&file).unwrap_or_default();
    let there: BTreeMap<String, String> = serde_json::from_str(&json).unwrap_or_default();
    let new: Vec<_> = all
        .iter()
        .filter(|(key, _)| !there.contains_key(*key))
        .collect();
    let gone: Vec<_> = there.keys().filter(|key| !all.contains_key(*key)).collect();
    let package = std::env::var("CARGO_PKG_NAME").unwrap_or_default();
    assert!(
        there == all,
        "{shown} is out of date, new texts {new:?}, gone {gone:?}; write it with\n    \
         {UPDATE}=1 cargo test --package={package} pages"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_shows_the_text_and_differs_with_it() {
        let long = key("All worlds the plugin knows, loaded or not. A deleted world stays.");
        assert!(
            long.starts_with("pages.all-worlds-the-plugin-knows-loaded-or-"),
            "{long}"
        );
        assert_ne!(key("Flags"), key("flags"));
        assert_eq!(key("Größe"), key("Größe"));
    }

    #[test]
    fn only_what_is_for_people_is_translated() {
        let read = |text: &str| {
            soulkit_api::tools::json::to_data(serde_json::from_str(text).unwrap()).unwrap()
        };
        let page = |help: &str, words: &str| {
            read(
                &r#"{ "blocks": [{ "kind": "field", "path": "flags.build", "title": "build",
                "help": "HELP", "default": { "title": "Old" },
                "shape": { "kind": "word", "words": WORDS } }], "object": "Old", "gone": { "b": "HELP" } }"#
                    .replace("HELP", help)
                    .replace("WORDS", words),
            )
        };
        let mut change = |text: &str| (text == "Old").then(|| "Neu".to_owned());
        let mut found = page(
            "Old",
            r#"[{ "value": "Old" }, { "value": "x", "title": "Old" }]"#,
        );
        each(&mut found, &mut change);
        let new = r#"[{ "value": "Old", "title": "Neu" }, { "value": "x", "title": "Neu" }]"#;
        assert_eq!(found, page("Neu", new));
        let mut found = read(r#"{ "title": "Old: Old", "help": "Old: Old" }"#);
        each(&mut found, &mut change);
        assert_eq!(
            found,
            read(r#"{ "title": "Neu: Neu", "help": "Old: Old" }"#)
        );
        // The words of a list are names.
        let list = r#"{ "shape": { "of": { "words": [{ "value": "Old" }] } } }"#;
        let mut found = read(list);
        each(&mut found, &mut change);
        assert_eq!(found, read(list));
    }
}
