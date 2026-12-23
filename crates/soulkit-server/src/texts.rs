//! Messages as the server takes them.
//!
//! The server has the language files and shows each player their language; this adds the
//! library's own texts and those an admin has changed. Every text goes through here, so this is
//! also where an admin's markup and the placeholders of other plugins are read.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use serde_json::{Map, Value, json};
use soulkit::files::Problem;
use soulkit::message::{Click, Content, Message, Tone};
use soulkit::texts::{self, Overrides};
use soulshale_plugin::{Result, Text, Uuid, services, translations};

/// The language of the console and of players whose language has no texts.
const LOCALE: &str = "en_us";

/// How [`Message::markup`] is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Markup {
    /// `MiniMessage`: `<gold>Welcome`.
    Mini,
    /// Codes with `&`: `&6Welcome`.
    Legacy,
}

/// The texts of a plugin.
#[derive(Debug)]
pub struct Texts {
    /// What stands before the keys in the language files.
    plugin: &'static str,
    is_legacy: AtomicBool,
    /// The texts of the package that an admin has changed, by language and key.
    originals: Mutex<BTreeMap<(String, String), String>>,
}

impl Texts {
    /// The texts of the plugin with this id.
    pub const fn new(plugin: &'static str) -> Self {
        Self {
            plugin,
            is_legacy: AtomicBool::new(false),
            originals: Mutex::new(BTreeMap::new()),
        }
    }

    /// Sets how [`Message::markup`] is read, at any time; [`Markup::Mini`] until then.
    pub fn read_markup_as(&self, markup: Markup) {
        self.is_legacy
            .store(markup == Markup::Legacy, Ordering::Relaxed);
    }

    /// The message as the server takes it, for this player if it is for one: placeholders of
    /// other plugins depend on them.
    pub fn text(&self, message: &Message, player: Option<Uuid>) -> Text {
        Text::json(self.component(message, player).to_string())
    }

    fn component(&self, message: &Message, player: Option<Uuid>) -> Value {
        let each = |parts: &[Message]| -> Vec<_> {
            let parts = parts.iter();
            parts.map(|part| self.component(part, player)).collect()
        };
        let mut component = match &message.content {
            Content::Text(text) => json!({ "text": text }),
            Content::Markup(text) => self.markup(text, player),
            Content::Key(key, args) if args.is_empty() => {
                json!({ "translate": self.full(key) })
            }
            Content::Key(key, args) => {
                json!({ "translate": self.full(key), "with": each(args) })
            }
            Content::Parts(parts) if parts.is_empty() => json!({ "text": "" }),
            Content::Parts(parts) => json!({ "text": "", "extra": each(parts) }),
            // Without a text rather than without an answer.
            _ => json!({ "text": "" }),
        };
        if let Value::Object(component) = &mut component {
            style(component, message);
        }
        component
    }

    /// The text an admin has written. Placeholders are filled in after the markup is read, so
    /// their values, such as the name a player has given themselves, cannot add any.
    fn markup(&self, text: &str, player: Option<Uuid>) -> Value {
        let read = if self.is_legacy.load(Ordering::Relaxed) {
            Text::legacy(text)
        } else {
            Text::mini(text)
        };
        let component = read
            .is_json()
            .then(|| serde_json::from_str(read.as_str()).ok())
            .flatten();
        let mut component = match component {
            Some(component @ Value::Object(_)) => component,
            Some(other) => json!({ "text": "", "extra": [other] }),
            None => json!({ "text": read.as_str() }),
        };
        if text.contains('%') {
            each_text(&mut component, &mut |text| {
                if text.contains('%')
                    && let Ok(filled) = services::resolve_placeholders(player, text)
                {
                    *text = filled;
                }
            });
        }
        component
    }

    /// The message for the console and the log, in English and without colours.
    pub fn plain(&self, message: &Message) -> String {
        let read = |text: &str| {
            let mut out = String::new();
            each_text(&mut self.markup(text, None), &mut |text| out.push_str(text));
            out
        };
        without_markup(message, &read).render(&|key| {
            let own = translations::pattern(&self.full(key), LOCALE).ok();
            own.or_else(|| texts::own(key).map(str::to_owned))
        })
    }

    fn full(&self, key: &str) -> String {
        format!("{}.{key}", self.plugin)
    }

    /// Gives the server the library's own texts, except those the plugin has in its own files.
    /// Once, before the texts of an admin.
    pub fn register_own(&self) -> Result<()> {
        let own = texts::all_own().iter();
        let own = own.map(|(key, text)| (self.full(key), text.clone()));
        let missing: BTreeMap<_, _> = own
            .filter(|(key, _)| translations::pattern(key, LOCALE).is_err())
            .collect();
        translations::register(LOCALE, &texts::json(&missing))
    }

    /// Replaces texts by those of an admin; earlier changes that are gone are taken back.
    /// Answers with the texts that do not exist.
    pub fn change(&self, changed: &Overrides) -> Result<Vec<Problem>> {
        let mut problems = Vec::new();
        let mut originals = self
            .originals
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut texts: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        originals.retain(|(locale, key), original| {
            let still = changed.get(locale).is_some_and(|c| c.contains_key(key));
            if !still {
                let texts = texts.entry(locale.clone()).or_default();
                texts.insert(key.clone(), std::mem::take(original));
            }
            still
        });
        for (locale, changed) in changed {
            for (key, text) in changed {
                if let Entry::Vacant(entry) = originals.entry((locale.clone(), key.clone())) {
                    let own = key
                        .strip_prefix(self.plugin)
                        .is_some_and(|key| key.starts_with('.'));
                    match translations::pattern(key, locale) {
                        Ok(original) if own => entry.insert(original),
                        _ => {
                            problems.push(texts::unknown(locale, key));
                            continue;
                        }
                    };
                }
                let texts = texts.entry(locale.clone()).or_default();
                texts.insert(key.clone(), text.clone());
            }
        }
        for (locale, texts) in texts {
            translations::register(&locale, &soulkit::texts::json(&texts))?;
        }
        Ok(problems)
    }
}

/// Puts colour and click of a message on its component.
fn style(component: &mut Map<String, Value>, message: &Message) {
    let color = match message.tone {
        Tone::Error | Tone::Marked => Some("red"),
        Tone::Quiet => Some("gray"),
        Tone::Accent => Some("aqua"),
        _ => None,
    };
    if let Some(color) = color {
        component.insert("color".to_owned(), color.into());
    }
    if message.tone == Tone::Marked {
        component.insert("underlined".to_owned(), true.into());
    }
    let click = match &message.click {
        Some(Click::Run(command)) => json!({ "action": "run_command", "command": command }),
        Some(Click::Suggest(command)) => {
            json!({ "action": "suggest_command", "command": command })
        }
        Some(Click::Copy(text)) => json!({ "action": "copy_to_clipboard", "value": text }),
        _ => return,
    };
    component.insert("click_event".to_owned(), click);
}

/// Shows a function every text of a component in the order they are read; not those that only
/// show when somebody points at it.
fn each_text(component: &mut Value, f: &mut dyn FnMut(&mut String)) {
    match component {
        Value::String(text) => f(text),
        Value::Array(parts) => parts.iter_mut().for_each(|part| each_text(part, f)),
        Value::Object(fields) => {
            for field in ["text", "with", "extra"] {
                if let Some(value) = fields.get_mut(field) {
                    each_text(value, f);
                }
            }
        }
        _ => {}
    }
}

/// The message with all its markup read.
fn without_markup(message: &Message, read: &dyn Fn(&str) -> String) -> Message {
    let each = |parts: &[Message]| -> Vec<_> {
        let parts = parts.iter();
        parts.map(|part| without_markup(part, read)).collect()
    };
    match &message.content {
        Content::Markup(text) => Message::text(read(text)),
        Content::Parts(parts) => Message::join(each(parts)),
        Content::Key(key, args) => {
            let message = Message::new(key.clone());
            each(args).into_iter().fold(message, Message::arg)
        }
        _ => message.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soulshale_plugin::{ClickEvent, Component, TextColor};

    fn json(message: &Message) -> Value {
        let text = Texts::new("zoo").text(message, None);
        serde_json::from_str(text.as_str()).unwrap()
    }

    #[test]
    fn messages_are_components_as_the_sdk_writes_them() {
        let message = Message::new("fed").arg("<red>cat").arg(3).tone(Tone::Error);
        let message = Message::join([message, Message::text("!").click(Click::Run("/a".into()))]);
        let expected = Component::empty().children([
            Component::translatable("zoo.fed")
                .args([Component::text("<red>cat"), Component::text("3")])
                .color(TextColor::RED),
            Component::text("!").click(ClickEvent::RunCommand("/a".into())),
        ]);
        let expected: Value = serde_json::from_str(Text::from(expected).as_str()).unwrap();
        assert_eq!(json(&message), expected);
    }

    #[test]
    fn only_markup_is_read_as_markup() {
        let message = Message::new("hello").arg(Message::markup("<gold>Hi <b>you</b>"));
        let shown = json(&message)["with"][0].to_string();
        assert!(shown.contains("gold") && !shown.contains('<'), "{shown}");

        let texts = Texts::new("zoo");
        let plain = |text: &str| {
            let mut out = String::new();
            each_text(&mut texts.markup(text, None), &mut |text| {
                out.push_str(text);
            });
            out
        };
        assert_eq!(plain("<gold>Hi <b>you</b>, &6friend"), "Hi you, &6friend");
        texts.read_markup_as(Markup::Legacy);
        assert_eq!(plain("&6Hi &lyou<b>"), "Hi you<b>");
    }
}
