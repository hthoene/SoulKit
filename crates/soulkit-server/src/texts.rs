//! Messages as the server takes them.
//!
//! The server has the language files and shows each player their language; this adds the
//! library's own texts and those an admin has changed. Every text goes through here, so this is
//! also where an admin's markup and the placeholders of other plugins are read.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError, RwLock};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use soulkit::command::Sender;
use soulkit::files::Problem;
use soulkit::message::{Click, Content, Message, Tone};
use soulkit::palette::{Palette, Style};
use soulkit::texts::{self, Overrides};
use soulshale_plugin::{Player, Result, Text, Uuid, info, services, translations, warn};

use crate::fillers::{self, Fillers};
use crate::repeats::Repeats;
use crate::trouble;

/// The language of the console and of players whose language has no texts.
const LOCALE: &str = "en_us";

/// How many hyphens and letters fill a line of the chat beside a heading, about.
const LINE: usize = 45;

/// How [`Message::markup`] is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Markup {
    /// `MiniMessage`: `<gold>Welcome`.
    Mini,
    /// Codes with `&`: `&6Welcome`.
    Legacy,
}

/// Keys texts had earlier and those they have now, both without the plugin's name.
pub type Renamed = &'static [(&'static str, &'static str)];

/// The texts of a plugin.
#[derive(Debug)]
pub struct Texts {
    /// What stands before the keys in the language files.
    plugin: &'static str,
    is_legacy: AtomicBool,
    /// `None` until the plugin gives one.
    palette: RwLock<Option<Palette>>,
    /// What stands in front of answers.
    prefix: RwLock<Option<Message>>,
    /// What players were told last.
    repeats: Repeats,
    renamed: OnceLock<Renamed>,
    /// The texts of the package that an admin has changed, by language and key.
    originals: Mutex<BTreeMap<(String, String), String>>,
    /// The placeholders of other plugins in those texts.
    fillers: Fillers,
}

impl Texts {
    /// The texts of the plugin with this id.
    pub const fn new(plugin: &'static str) -> Self {
        Self {
            plugin,
            is_legacy: AtomicBool::new(false),
            palette: RwLock::new(None),
            prefix: RwLock::new(None),
            repeats: Repeats::new(),
            renamed: OnceLock::new(),
            originals: Mutex::new(BTreeMap::new()),
            fillers: Fillers::new(),
        }
    }

    /// Sets how [`Message::markup`] is read, at any time; [`Markup::Mini`] until then.
    pub fn read_markup_as(&self, markup: Markup) {
        self.is_legacy
            .store(markup == Markup::Legacy, Ordering::Relaxed);
    }

    /// Sets the colours of all messages, at any time; [`Palette::default`] until then.
    pub fn use_palette(&self, palette: Palette) {
        let mut now = self.palette.write().unwrap_or_else(PoisonError::into_inner);
        *now = Some(palette);
    }

    /// Sets what stands in front of answers to players, such as the plugin's name in brackets, at
    /// any time; nothing until then. It brings its own space behind it. The console names the
    /// plugin anyway.
    pub fn use_prefix(&self, prefix: Option<Message>) {
        *self.prefix.write().unwrap_or_else(PoisonError::into_inner) = prefix;
    }

    /// Sets how long [`send`](Self::send) waits until a player reads the same line again right
    /// after itself, at any time; zero, which is so until then: not at all. Another line comes at
    /// once, and so do answers of several lines.
    pub fn repeat_after(&self, wait: Duration) {
        self.repeats.set(wait);
    }

    /// Texts an admin has changed under an earlier key go on counting. Once, before they are read.
    pub fn rename(&self, renamed: Renamed) {
        self.renamed.get_or_init(|| renamed);
    }

    /// The message as the server takes it, for this player if it is for one: placeholders of
    /// other plugins depend on them.
    pub fn text(&self, message: &Message, player: Option<Uuid>) -> Text {
        Text::json(self.shown(message, player).to_string())
    }

    fn shown(&self, message: &Message, player: Option<Uuid>) -> Value {
        let palette = *self.palette.read().unwrap_or_else(PoisonError::into_inner);
        let palette = palette.unwrap_or_default();
        // An admin's own markup alone decides how it looks.
        let is_result =
            message.tone == Tone::Plain && !matches!(message.content, Content::Markup(_));
        let result = palette.style(Tone::Plain);
        let is_bold = is_result && result.is_bold;
        let mut component = self.component(message, player, &palette, is_bold);
        if message.tone == Tone::Heading {
            component = self.between_lines(message, component, &palette);
        }
        if is_result {
            paint(&mut component, result, false);
        }
        component
    }

    /// A heading with a line on both sides that fills the width of the chat. Its length follows
    /// the English text, since only the server knows the player's.
    fn between_lines(&self, message: &Message, heading: Value, palette: &Palette) -> Value {
        let letters = self.plain(message).chars().count();
        let hyphens = LINE.saturating_sub(letters) / 2;
        if palette.color(Tone::Line).is_none() || hyphens == 0 {
            return heading;
        }
        let mut line = json!({ "text": "-".repeat(hyphens), "strikethrough": true });
        paint(&mut line, palette.style(Tone::Line), false);
        let space = json!({ "text": " " });
        json!({ "text": "", "extra": [line, space, heading, space, line] })
    }

    /// `in_bold`: whether the message around it is bold.
    fn component(
        &self,
        message: &Message,
        player: Option<Uuid>,
        palette: &Palette,
        in_bold: bool,
    ) -> Value {
        let style = match message.tone {
            Tone::Plain => Style::NONE,
            tone => palette.style(tone),
        };
        let is_bold = if style == Style::NONE {
            in_bold
        } else {
            style.is_bold
        };
        let each = |parts: &[Message]| -> Vec<_> {
            let parts = parts.iter();
            parts
                .map(|part| self.component(part, player, palette, is_bold))
                .collect()
        };
        let mut component = match &message.content {
            Content::Text(text) => json!({ "text": text }),
            Content::Markup(text) => self.markup(text, player),
            Content::Colored(text) => colored(&parsed(&Text::mini(text))),
            Content::Key(key, args) => {
                let (key, mut with) = (self.full(key), each(args));
                if let Some(values) = self.fillers.values(&key, player) {
                    with.resize(fillers::FIRST, json!({ "text": "" }));
                    with.extend(values.iter().map(|value| json!({ "text": value })));
                }
                if with.is_empty() {
                    json!({ "translate": key })
                } else {
                    json!({ "translate": key, "with": with })
                }
            }
            Content::Parts(parts) if parts.is_empty() => json!({ "text": "" }),
            Content::Parts(parts) => json!({ "text": "", "extra": each(parts) }),
            // Without a text rather than without an answer.
            _ => json!({ "text": "" }),
        };
        paint(&mut component, style, in_bold);
        let Value::Object(fields) = &mut component else {
            return component;
        };
        if message.tone == Tone::Marked {
            fields.insert("underlined".to_owned(), true.into());
        }
        if let Some(click) = &message.click {
            fields.extend(event(click));
        }
        if let Some(explanation) = message.explanation() {
            let shown = self.component(&explanation, player, palette, false);
            let hover = json!({ "action": "show_text", "value": shown });
            fields.insert("hover_event".to_owned(), hover);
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
        let mut component = parsed(&read);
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
        self.filled_in(message).render(&|key| {
            let own = translations::pattern(&self.full(key), LOCALE).ok();
            own.or_else(|| texts::own(key).map(str::to_owned))
        })
    }

    /// The message with all its markup read and the values of its placeholders as arguments.
    fn filled_in(&self, message: &Message) -> Message {
        let each =
            |parts: &[Message]| -> Vec<_> { parts.iter().map(|p| self.filled_in(p)).collect() };
        match &message.content {
            Content::Markup(text) => {
                let mut out = String::new();
                each_text(&mut self.markup(text, None), &mut |text| out.push_str(text));
                Message::text(out)
            }
            Content::Parts(parts) => Message::join(each(parts)),
            Content::Key(key, args) => {
                let mut args = each(args);
                if let Some(values) = self.fillers.values(&self.full(key), None) {
                    args.resize(fillers::FIRST, Message::text(""));
                    args.extend(values.into_iter().map(Message::text));
                }
                args.into_iter()
                    .fold(Message::new(key.clone()), Message::arg)
            }
            _ => message.clone(),
        }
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

    /// An answer to a player: the message with the [prefix](Self::use_prefix) in front of it.
    /// Headings have none, since a line on each side marks them.
    pub fn answer(&self, message: &Message, player: Option<Uuid>) -> Text {
        let prefix = self.prefix.read().unwrap_or_else(PoisonError::into_inner);
        let prefix = prefix.clone().filter(|_| message.tone != Tone::Heading);
        let Some(prefix) = prefix else {
            return self.text(message, player);
        };
        let parts = [prefix, message.clone()].map(|part| self.shown(&part, player));
        Text::json(json!({ "text": "", "extra": parts }).to_string())
    }

    /// Tells somebody something; what is for no player goes to the log. Of several lines only the
    /// first one gets the [prefix](Self::use_prefix). A line the player has just read can be left
    /// out, see [`repeat_after`](Self::repeat_after).
    pub fn send(&self, to: Sender, lines: Vec<Message>) {
        if let Sender::Player(player) = to
            && !self.repeats.is_news(player, &lines, Instant::now())
        {
            return;
        }
        for (at, line) in lines.into_iter().enumerate() {
            if let Sender::Player(uuid) = to {
                let uuid = Uuid::from_u128(uuid);
                let text = if at == 0 {
                    self.answer(&line, Some(uuid))
                } else {
                    self.text(&line, Some(uuid))
                };
                // Fails only when the player has left.
                let _ = Player::new(uuid).send(text);
            } else {
                info!("{}", self.plain(&line));
            }
        }
    }

    /// Writes problems to the log.
    pub fn log(&self, problems: &[Problem]) {
        for problem in problems {
            let line = self.plain(&problem.message());
            if problem.is_notice() {
                info!("{line}");
            } else {
                trouble::note("reading settings and texts", problem);
                warn!("{line}");
            }
        }
    }

    /// Reads the texts an admin has changed from a folder, see [`soulkit::texts::load`], and
    /// answers with what is wrong. Touches files.
    pub fn read(&self, folder: &Path) -> Vec<Problem> {
        let (changed, mut problems) = texts::load(folder);
        match self.change(&changed) {
            Ok(unknown) => problems.extend(unknown),
            Err(error) => problems.push(Problem::of("lang", Message::text(error.to_string()))),
        }
        problems
    }

    /// The key a text has now.
    fn now<'k>(&self, key: &'k str) -> Cow<'k, str> {
        let own = key.strip_prefix(self.plugin);
        let own = own.and_then(|key| key.strip_prefix('.'));
        let mut renamed = self.renamed.get().copied().unwrap_or_default().iter();
        renamed
            .find(|(before, _)| own == Some(*before))
            .map_or(Cow::Borrowed(key), |(_, now)| self.full(now).into())
    }

    /// The changed texts by the keys they have now. One changed under both keeps the present one.
    fn by_present_keys(&self, changed: &Overrides) -> Overrides {
        let changed = changed.iter().map(|(locale, changed)| {
            let mut texts = changed.clone();
            for (key, text) in changed {
                if let Cow::Owned(now) = self.now(key) {
                    texts.remove(key);
                    texts.entry(now).or_insert_with(|| text.clone());
                }
            }
            (locale.clone(), texts)
        });
        changed.collect()
    }

    /// Replaces texts by those of an admin; earlier changes that are gone are taken back.
    /// Placeholders of other plugins in them, `{luckperms_prefix}`, are filled in for each player
    /// who gets the text; what a message puts into it is never searched for them.
    /// Answers with the texts that do not exist.
    pub fn change(&self, changed: &Overrides) -> Result<Vec<Problem>> {
        let mut changed = self.by_present_keys(changed);
        self.fillers.take(&mut changed);
        let changed = &changed;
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

/// A text of the SDK as a component with fields.
fn parsed(text: &Text) -> Value {
    let component = text.is_json().then(|| serde_json::from_str(text.as_str()));
    match component.and_then(std::result::Result::ok) {
        Some(component @ Value::Object(_)) => component,
        Some(other) => json!({ "text": "", "extra": [other] }),
        None => json!({ "text": text.as_str() }),
    }
}

/// How a component looks. Everything else of it could do something or show what others hide.
const LOOKS: [&str; 6] = [
    "color",
    "bold",
    "italic",
    "underlined",
    "strikethrough",
    "obfuscated",
];

/// Only the texts of a component and how they look.
fn colored(component: &Value) -> Value {
    let list = |parts: &Vec<Value>| parts.iter().map(colored).collect::<Vec<_>>();
    match component {
        Value::Array(parts) => json!({ "text": "", "extra": list(parts) }),
        Value::Object(fields) => {
            let mut kept = Map::new();
            let text = fields.get("text").cloned();
            kept.insert("text".to_owned(), text.unwrap_or_else(|| "".into()));
            for look in LOOKS {
                if let Some(value) = fields.get(look) {
                    kept.insert(look.to_owned(), value.clone());
                }
            }
            if let Some(Value::Array(parts)) = fields.get("extra") {
                kept.insert("extra".to_owned(), list(parts).into());
            }
            kept.into()
        }
        text => json!({ "text": text }),
    }
}

/// Gives a component a look. `in_bold`: whether what is around it is bold.
fn paint(component: &mut Value, style: Style, in_bold: bool) {
    let Value::Object(component) = component else {
        return;
    };
    if let Some(color) = style.color {
        component.insert("color".to_owned(), color.to_string().into());
    }
    if style != Style::NONE && style.is_bold != in_bold {
        component.insert("bold".to_owned(), style.is_bold.into());
    }
}

/// What a click does, as a field of a component.
fn event(click: &Click) -> Option<(String, Value)> {
    let click = match click {
        Click::Run(command) => json!({ "action": "run_command", "command": command }),
        Click::Suggest(command) => json!({ "action": "suggest_command", "command": command }),
        Click::Copy(text) => json!({ "action": "copy_to_clipboard", "value": text }),
        Click::Open(address) if is_web(address) => json!({ "action": "open_url", "url": address }),
        _ => return None,
    };
    Some(("click_event".to_owned(), click))
}

fn is_web(address: &str) -> bool {
    let (scheme, rest) = address.split_once("://").unwrap_or_default();
    let is_known = ["http", "https"]
        .iter()
        .any(|known| scheme.eq_ignore_ascii_case(known));
    let is_odd = |c: char| c.is_whitespace() || c.is_control() || "\"<>\\^`{|}".contains(c);
    is_known && !rest.is_empty() && !rest.contains(is_odd)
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

#[cfg(test)]
mod tests {
    use super::*;
    use soulkit::palette::Color;
    use soulshale_plugin::{ClickEvent, Component, HoverEvent, TextColor};

    fn json(message: &Message) -> Value {
        let text = Texts::new("zoo").text(message, None);
        serde_json::from_str(text.as_str()).unwrap()
    }

    #[test]
    fn what_a_player_has_typed_has_colours_and_does_nothing() {
        let typed = "<red>Hi <bold>all</bold> <click:run_command:/op Kim><hover:show_text:x>here\
                     </hover></click><lang:zoo.fed><selector:@a> %vault_balance%";
        let shown = json(&Message::colored(typed)).to_string();
        assert!(shown.contains(r#""color":"red""#) && shown.contains(r#""bold":true"#));
        assert!(
            shown.contains("here") && shown.contains("%vault_balance%"),
            "{shown}"
        );
        for bad in ["event", "translate", "selector"] {
            assert!(!shown.contains(bad), "{shown}");
        }
        assert_eq!(json(&Message::colored("1 < 2"))["text"], "1 < 2");
    }

    #[test]
    fn messages_are_components_as_the_sdk_writes_them() {
        let message = Message::new("fed").arg("<red>cat").arg(3).tone(Tone::Error);
        let message = Message::join([message, Message::text("!").click(Click::Run("/a".into()))]);
        let expected = Component::empty().children([
            Component::translatable("zoo.fed")
                .args([Component::text("<red>cat"), Component::text("3")])
                .color(TextColor::RED),
            Component::text("!")
                .click(ClickEvent::RunCommand("/a".into()))
                .hover(HoverEvent::ShowText(Box::new(
                    Component::translatable("zoo.common.click.run")
                        .args([Component::text("/a").color(TextColor::AQUA)]),
                ))),
        ]);
        let expected: Value = serde_json::from_str(Text::from(expected).as_str()).unwrap();
        assert_eq!(json(&message), expected);
    }

    #[test]
    fn only_web_addresses_can_be_opened() {
        let click = |address: &str| {
            let message = Message::text("here").click(Click::Open(address.to_owned()));
            json(&message).get("click_event").cloned()
        };
        let address = "https://example.com/a?b=1#c";
        let opens = json!({ "action": "open_url", "url": address });
        assert_eq!(click(address), Some(opens));
        for wrong in ["example.com", "file:///etc/a", "https://", "https://a b"] {
            assert_eq!(click(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_palette_colors_whole_messages_and_headings() {
        let texts = Texts::new("zoo");
        let palette = Palette::new().with(Tone::Plain, Some(Color::Green));
        let palette = palette.with(Tone::Error, Some(Color::Rgb(0xff_00_00)));
        texts.use_palette(palette.with(Tone::Heading, Some(Color::White)));
        let json = |message: &Message| -> Value {
            serde_json::from_str(texts.text(message, None).as_str()).unwrap()
        };
        let fed = json(&Message::new("fed").arg("cat"));
        assert_eq!(
            (&fed["color"], &fed["with"][0]["color"]),
            (&"green".into(), &Value::Null)
        );
        assert_eq!(
            json(&Message::text("x").tone(Tone::Error))["color"],
            "#ff0000"
        );
        assert_eq!(json(&Message::markup("x"))["color"], Value::Null);
        let title = Message::text("Zoos").heading();
        assert_eq!(json(&title)["color"], "white");

        texts.use_palette(palette.with(Tone::Line, Some(Color::Gold)));
        let between = &json(&title)["extra"];
        assert_eq!(between[0], between[4]);
        assert_eq!(between[0]["color"], "gold");
        assert_eq!(between[0]["text"].as_str().unwrap().len(), 20);
        assert_eq!(texts.plain(&title), "Zoos");
        let long = Message::text("x".repeat(LINE)).heading();
        assert_eq!(json(&long)["extra"][0]["text"], "x".repeat(LINE));
    }

    #[test]
    fn answers_have_the_prefix_but_headings_do_not() {
        let texts = Texts::new("zoo");
        let json = |message: &Message| -> Value {
            serde_json::from_str(texts.answer(message, None).as_str()).unwrap()
        };
        let fed = Message::new("fed").tone(Tone::Error);
        assert_eq!(json(&fed)["translate"], "zoo.fed");
        texts.use_prefix(Some(Message::text("Zoo ").tone(Tone::Accent)));
        let parts = json(&fed)["extra"].clone();
        assert_eq!(
            (&parts[0]["text"], &parts[1]["translate"]),
            (&"Zoo ".into(), &"zoo.fed".into())
        );
        assert_ne!(parts[0]["color"], parts[1]["color"]);
        assert!(!json(&fed.heading()).to_string().contains("Zoo "));
    }

    #[test]
    fn a_part_is_bold_only_where_its_own_look_says_so() {
        let texts = Texts::new("zoo");
        let bold = Palette::new().with_style(Tone::Plain, Style::of(Color::Green).bold());
        texts.use_palette(bold.with(Tone::Value, Some(Color::Gold)));
        let parts = [
            Message::text("a"),
            Message::text("b").tone(Tone::Value),
            Message::text("c").tone(Tone::Quiet),
        ];
        let shown = texts.text(&Message::join(parts), None);
        let shown: Value = serde_json::from_str(shown.as_str()).unwrap();
        assert_eq!(shown["bold"], true);
        let bold = [0, 1, 2].map(|part| &shown["extra"][part]["bold"]);
        assert_eq!(bold, [&Value::Null, &Value::Bool(false), &Value::Null]);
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

    #[test]
    fn a_text_changed_under_its_earlier_key_counts() {
        let texts = Texts::new("zoo");
        texts.rename(&[("help.title", "common.help.title"), ("fed", "feed.done")]);
        let changed = |pairs: &[(&str, &str)]| {
            let pairs = pairs.iter().map(|&(k, t)| (k.to_owned(), t.to_owned()));
            Overrides::from([("de".to_owned(), pairs.collect())])
        };
        let given = [
            ("zoo.help.title", "Befehle"),
            ("zoo.fed", "alt"),
            ("zoo.feed.done", "neu"),
            ("fed", "nicht unser"),
        ];
        let expected = [
            ("zoo.common.help.title", "Befehle"),
            ("zoo.feed.done", "neu"),
            ("fed", "nicht unser"),
        ];
        assert_eq!(texts.by_present_keys(&changed(&given)), changed(&expected));
    }
}
