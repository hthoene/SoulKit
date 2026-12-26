//! Messages as the server takes them.
//!
//! The server has the language files and shows each player their language; this adds the
//! library's own texts and those an admin has changed. Every text goes through here, so this is
//! also where an admin's markup and the placeholders of other plugins are read.
//!
//! The look is the same in all plugins: the name in front of an answer, further lines indented,
//! colours by [`Tone`]. A plugin does nothing for it.
//!
//! What the server cannot know is how a language counts, so that is done here: [`Message::count`]
//! gets the form and the look of the language its text is shown in. For this the texts know what
//! each player reads. A client says so when its player joins; after the plugin has been loaded
//! again with players in the game, their numbers and forms are English ones until their client
//! says it once more.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use soulkit::command::Sender;
use soulkit::files::Problem;
use soulkit::language::Language;
use soulkit::message::{Click, Content, Message, Tone};
use soulkit::palette::{Palette, Style};
use soulkit::texts::{self, Overrides};
use soulshale_plugin::event::{PlayerClientOptions, PlayerLeave};
use soulshale_plugin::{
    BlockState, Key, Load, Mode, Player, Result, Text, Uuid, block_type, info, item_type, services,
    translations, warn,
};

use crate::fillers::{self, Files, Filler, Fillers, Patterns, Taken};
use crate::locales::{ENGLISH, Spoken};
use crate::rendered;
use crate::repeats::Repeats;
use crate::trouble;

/// What stands before each line of an answer but the first one.
const INDENT: &str = "  ";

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
    /// What stands in front of answers. `None` until the plugin gives something: its id.
    name: RwLock<Option<Message>>,
    /// What players were told last.
    repeats: Repeats,
    renamed: OnceLock<Renamed>,
    /// What the server gets in place of the texts of the package, and who reads which language.
    fillers: Fillers,
}

impl Texts {
    /// The texts of the plugin with this id.
    pub fn new(plugin: &'static str) -> Self {
        Self {
            plugin,
            is_legacy: AtomicBool::new(false),
            palette: RwLock::new(None),
            name: RwLock::new(None),
            repeats: Repeats::new(),
            renamed: OnceLock::new(),
            fillers: Fillers::new(),
        }
    }

    /// Learns from now on which language each player reads. Belongs into `load`;
    /// [`Kit::load`](crate::Kit::load) does it.
    pub fn load<P: Send + 'static, M: Mode<P>>(
        self: &Arc<Self>,
        load: &mut Load<P, M>,
    ) -> Result<()> {
        let texts = Arc::clone(self);
        load.on::<PlayerClientOptions>()
            .handle(move |_, _, event| {
                texts
                    .fillers
                    .arrive(event.player(), event.locale(), &texts.files());
                Ok(())
            })?;
        let texts = Arc::clone(self);
        load.on::<PlayerLeave>().handle(move |_, _, event| {
            texts.fillers.leave(event.player());
            Ok(())
        })?;
        Ok(())
    }

    /// Sets what players read whose own language has no texts, as its file is called, `de`; at any
    /// time, `en_us` until then. The console stays English.
    pub fn use_default_language(&self, language: &str) {
        self.fillers.use_default(language, &self.files());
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

    /// Sets the name in front of answers to players, at any time; the plugin's id until then. It
    /// is `Zoo`, or a text with colours in `MiniMessage` and its own sign behind the name, such as
    /// `<gray>Zoo:`, whatever [`read_markup_as`](Self::read_markup_as) says. An empty one: no
    /// name. The console names the plugin anyway.
    pub fn use_name(&self, name: &str) {
        *self.name.write().unwrap_or_else(PoisonError::into_inner) = Some(in_front(name));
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

    /// The message with its words in place of keys, in the language of the player, for the names
    /// and descriptions of items: the server leaves those as they are. Not slanted, as clients show
    /// them otherwise. The words stay as they are if the player changes the language.
    pub fn rendered(&self, message: &Message, player: Uuid) -> Text {
        let mut component = self.shown(message, Some(player));
        let (files, locale) = (self.files(), self.fillers.locale(player));
        rendered::finish(&mut component, &|key| files.pattern(key, &locale));
        if let Value::Object(fields) = &mut component {
            fields.entry("italic").or_insert_with(|| false.into());
        }
        Text::json(component.to_string())
    }

    fn shown(&self, message: &Message, player: Option<Uuid>) -> Value {
        let palette = *self.palette.read().unwrap_or_else(PoisonError::into_inner);
        let reader = Reader {
            player,
            palette: palette.unwrap_or_default(),
            spoken: OnceCell::new(),
        };
        self.whole(message, &reader)
    }

    /// A message with nothing around it.
    fn whole(&self, message: &Message, reader: &Reader) -> Value {
        // An admin's own markup alone decides how it looks.
        let is_text = message.tone == Tone::Plain && !matches!(message.content, Content::Markup(_));
        let text = reader.palette.style(Tone::Plain);
        let around = Around {
            tone: Tone::Plain,
            is_bold: is_text && text.is_bold,
            text: None,
        };
        let mut component = self.component(message, message.tone, reader, around);
        if is_text {
            paint(&mut component, text, false);
        }
        component
    }

    /// `tone`: that of the message, or what it gets from its place.
    fn component(
        &self,
        message: &Message,
        tone: Tone,
        reader: &Reader,
        around: Around<'_>,
    ) -> Value {
        let style = match tone {
            Tone::Plain => Style::NONE,
            tone => reader.palette.style(tone),
        };
        let inside = Around {
            tone: if tone == Tone::Plain {
                around.tone
            } else {
                tone
            },
            is_bold: if style == Style::NONE {
                around.is_bold
            } else {
                style.is_bold
            },
            text: around.text,
        };
        let mut component = match &message.content {
            Content::Text(text) => json!({ "text": text }),
            Content::Markup(text) => self.markup(text, reader.player),
            Content::Colored(text) => colored(&parsed(&Text::mini(text))),
            Content::Key(key, args) => {
                self.translated(key, args, message.counted(), reader, inside)
            }
            Content::Count(number) => {
                json!({ "text": self.language(around, reader).whole(*number) })
            }
            Content::Decimal(number) => {
                json!({ "text": self.language(around, reader).decimal(number) })
            }
            Content::Item(id) => item(id, message),
            Content::Parts(parts) if parts.is_empty() => json!({ "text": "" }),
            Content::Parts(parts) => {
                let parts = parts.iter();
                let parts = parts.map(|p| self.component(p, p.tone, reader, inside));
                json!({ "text": "", "extra": parts.collect::<Vec<_>>() })
            }
            // Without a text rather than without an answer.
            _ => json!({ "text": "" }),
        };
        paint(&mut component, style, around.is_bold);
        let Value::Object(fields) = &mut component else {
            return component;
        };
        if tone == Tone::Marked {
            fields.insert("underlined".to_owned(), true.into());
        }
        if let Some(click) = &message.click {
            fields.extend(event(click));
        }
        if let Some(explanation) = message.explanation() {
            let shown = self.whole(&explanation, reader);
            let hover = json!({ "action": "show_text", "value": shown });
            fields.insert("hover_event".to_owned(), hover);
        }
        component
    }

    /// How numbers are written in this place: as in the text they stand in.
    fn language(&self, around: Around<'_>, reader: &Reader) -> Language {
        let spoken = self.spoken(reader);
        around.text.map_or_else(
            || spoken.map_or(Language::ENGLISH, |spoken| spoken.language),
            |text| text.language(spoken),
        )
    }

    /// The language of the reader, asked for once and only if something counts.
    fn spoken(&self, reader: &Reader) -> Option<Spoken> {
        *reader
            .spoken
            .get_or_init(|| self.fillers.spoken(reader.player?))
    }

    /// A text of the language files. Of a mistake with several sentences only the first one is
    /// red.
    fn translated(
        &self,
        key: &str,
        args: &[Message],
        count: Option<u64>,
        reader: &Reader,
        around: Around<'_>,
    ) -> Value {
        let mut full = self.full(key);
        let taken = self.taken(&full);
        if let Some(form) = taken.as_deref().and_then(|taken| {
            let spoken = count.and_then(|_| self.spoken(reader));
            taken.form(count, spoken)
        }) {
            full.push_str(form.suffix());
        }
        let around = Around {
            text: taken.as_deref(),
            ..around
        };
        let filled = taken.as_deref().filter(|taken| !taken.fillers.is_empty());
        let one = |key: String, around: Around<'_>| {
            let each = args.iter().map(|arg| {
                let tone = in_text(arg, around.tone);
                self.component(arg, tone, reader, around)
            });
            let mut with: Vec<_> = each.collect();
            if let Some(taken) = filled {
                with.resize(fillers::FIRST, json!({ "text": "" }));
                with.extend(taken.fillers.iter().map(|filler| {
                    let filler = self.filler(filler, args, reader.player);
                    self.component(&filler, filler.tone, reader, around)
                }));
            }
            if with.is_empty() {
                json!({ "translate": key })
            } else {
                json!({ "translate": key, "with": with })
            }
        };
        if around.tone != Tone::Error || !taken.as_ref().is_some_and(|taken| taken.is_split) {
            return one(full, around);
        }
        let hint = reader.palette.style(Tone::Quiet);
        let reason = one(format!("{full}{}", fillers::REASON), around);
        let behind = Around {
            tone: Tone::Quiet,
            is_bold: hint.is_bold,
            ..around
        };
        let mut way_out = one(format!("{full}{}", fillers::WAY_OUT), behind);
        paint(&mut way_out, hint, around.is_bold);
        json!({ "text": "", "extra": [reason, way_out] })
    }

    /// What an argument behind those of the message shows.
    fn filler(&self, filler: &Filler, args: &[Message], player: Option<Uuid>) -> Message {
        match filler {
            Filler::Placeholder(name) => Message::text(fillers::value(name, player)),
            Filler::Typed(typed) if typed.contains('%') => {
                let args = args.iter().map(|arg| Message::text(self.typed(arg)));
                let typed = args.fold(Message::new(typed.clone()), Message::arg);
                Message::typed(typed.render(&|pattern| Some(pattern.to_owned())))
            }
            Filler::Typed(typed) => Message::typed(typed.as_str()),
            Filler::Dot => Message::dot(),
        }
    }

    /// An argument within something to type: a number has no separators there.
    fn typed(&self, arg: &Message) -> String {
        match &arg.content {
            Content::Count(number) => number.to_string(),
            Content::Decimal(number) => number.clone(),
            _ => self.plain(arg),
        }
    }

    const fn files(&self) -> Package {
        Package {
            plugin: self.plugin,
        }
    }

    /// A text of the language files as it is sent, by its whole key; `None` without such a text.
    fn taken(&self, full: &str) -> Option<Arc<Taken>> {
        self.fillers.text(full, &self.files())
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
        let pattern = |pattern: &str| Some(pattern.to_owned());
        self.filled_in(message).render(&pattern)
    }

    /// The message without colours for whoever a page of a [panel](crate::panel) is answered for at
    /// this moment, on this thread: in their language if the plugin has it, and as
    /// [`plain`](Self::plain) otherwise. For everything a page answers that people read, such as why
    /// something is refused.
    pub fn for_panel(&self, message: &Message) -> String {
        match crate::panel::language() {
            Some(language) => self.spoken_in(message, &language),
            None => self.plain(message),
        }
    }

    /// The message without colours in a language, named as its file is, `de`; what that lacks in
    /// English. For whoever reads it outside of the game and is not answered by a page of the
    /// plugin.
    pub fn spoken_in(&self, message: &Message, locale: &str) -> String {
        let files = self.files();
        let reader = Reader {
            player: None,
            palette: Palette::default(),
            spoken: OnceCell::from(self.fillers.speak(locale, &files)),
        };
        let mut component = self.whole(message, &reader);
        rendered::finish(&mut component, &|key| {
            let own = files.pattern(key, locale);
            own.or_else(|| files.pattern(key, ENGLISH))
        });
        rendered::words(&component)
    }

    /// The message with all its markup read, English patterns in place of keys and the values of
    /// their fillers as arguments.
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
                let mut with = each(args);
                let Some(taken) = self.taken(&self.full(key)) else {
                    return Message::new(key.clone());
                };
                if !taken.fillers.is_empty() {
                    with.resize(fillers::FIRST, Message::text(""));
                    let fillers = taken.fillers.iter();
                    with.extend(fillers.map(|filler| self.filler(filler, args, None)));
                }
                let pattern = taken.english(message.counted()).to_owned();
                with.into_iter().fold(Message::new(pattern), Message::arg)
            }
            Content::Count(_) | Content::Decimal(_) | Content::Item(_) => {
                Message::text(message.render(&|_| None))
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
            .filter(|(key, _)| translations::pattern(key, ENGLISH).is_err())
            .collect();
        translations::register(ENGLISH, &texts::json(&missing))
    }

    /// The first line of an answer to a player: the message with the [name](Self::use_name) in
    /// front of it. What stands above the hotbar has none, so that takes [`text`](Self::text).
    pub fn answer(&self, message: &Message, player: Option<Uuid>) -> Text {
        let name = self.name.read().unwrap_or_else(PoisonError::into_inner);
        let name = name.clone().unwrap_or_else(|| in_front(self.plugin));
        self.behind(&name, message, player)
    }

    fn behind(&self, first: &Message, message: &Message, player: Option<Uuid>) -> Text {
        let parts = [first, message].map(|part| self.shown(part, player));
        Text::json(json!({ "text": "", "extra": parts }).to_string())
    }

    /// Tells somebody something; what is for no player goes to the log. Of several lines the first
    /// one gets the [name](Self::use_name), and the others are indented. A line the player has just
    /// read can be left out, see [`repeat_after`](Self::repeat_after).
    pub fn send(&self, to: Sender, lines: Vec<Message>) {
        if let Sender::Player(player) = to
            && !self.repeats.is_news(player, &lines, Instant::now())
        {
            return;
        }
        let Sender::Player(player) = to else {
            return self.plain_lines(lines).for_each(|line| info!("{line}"));
        };
        let player = Uuid::from_u128(player);
        for (at, line) in lines.into_iter().enumerate() {
            let text = if at == 0 {
                self.answer(&line, Some(player))
            } else {
                self.behind(&Message::text(INDENT), &line, Some(player))
            };
            // Fails only when the player has left.
            let _ = Player::new(player).send(text);
        }
    }

    /// Lines without colours, for the console and those who read it from afar.
    pub(crate) fn plain_lines(&self, lines: Vec<Message>) -> impl Iterator<Item = String> {
        lines.into_iter().enumerate().map(|(at, line)| {
            let indent = if at == 0 { "" } else { INDENT };
            format!("{indent}{}", self.plain(&line))
        })
    }

    /// The id of the plugin.
    pub(crate) const fn plugin(&self) -> &'static str {
        self.plugin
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
    /// Answers with the texts that do not exist, those with arguments of their own, for which the
    /// original one holds, and those that lack a form their language counts with.
    pub fn change(&self, changed: &Overrides) -> Result<Vec<Problem>> {
        let is_own = |key: &str| {
            let key = key.strip_prefix(self.plugin);
            key.is_some_and(|key| key.starts_with('.'))
        };
        self.fillers
            .change(self.by_present_keys(changed), is_own, &self.files())
    }
}

/// The pattern of a key in this language, or in the one that stands in for missing ones; `None` if
/// that is English.
pub(crate) fn pattern_in(key: &str, locale: &str) -> Option<String> {
    let own = translations::pattern(key, locale).ok()?;
    let english = translations::pattern(key, ENGLISH).ok();
    (Some(&own) != english.as_ref()).then_some(own)
}

/// The language files of a plugin, as the server has them.
struct Package {
    plugin: &'static str,
}

impl Files for Package {
    fn pattern(&self, key: &str, locale: &str) -> Option<String> {
        let own = translations::pattern(key, locale).ok();
        own.or_else(|| {
            // Only without a server: there the library's texts are among those of the plugin.
            let key = key.strip_prefix(self.plugin)?.strip_prefix('.')?;
            let own = (locale == ENGLISH).then(|| texts::own(key))?;
            own.map(str::to_owned)
        })
    }

    fn register(&self, locale: &str, patterns: &Patterns) -> Result<()> {
        translations::register(locale, &texts::json(patterns))
    }

    fn set_default(&self, locale: &str) -> Result<()> {
        translations::set_default_locale(locale)
    }

    fn library(&self, locale: &str) -> Patterns {
        let texts = texts::all_own_in(locale).into_iter().flatten();
        let texts = texts.map(|(key, text)| (format!("{}.{key}", self.plugin), text.clone()));
        texts.collect()
    }
}

/// Who gets a message.
struct Reader {
    /// `None` for the console and for several.
    player: Option<Uuid>,
    palette: Palette,
    spoken: OnceCell<Option<Spoken>>,
}

/// The name of an item or a block. The client translates it; one that does not know it shows the
/// English name.
fn item(id: &str, message: &Message) -> Value {
    let (space, name) = id.split_once(':').unwrap_or(("minecraft", id));
    let id = format!("{space}:{name}");
    let is_block = Key::of(&id).and_then(block_type).is_ok();
    // Wheat is an item and, as another thing, the block that grows.
    let places = Key::of(&id).and_then(item_type);
    let is_item = places.is_ok_and(|item| BlockState(item.block_state) == BlockState::NONE);
    let kind = if is_block && !is_item {
        "block"
    } else {
        "item"
    };
    let key = format!("{kind}.{space}.{}", name.replace('/', "."));
    json!({ "translate": key, "fallback": message.render(&|_| None) })
}

/// What a part of a message stands in.
#[derive(Clone, Copy)]
struct Around<'a> {
    /// Never that of the part itself; `Plain` is a text.
    tone: Tone,
    is_bold: bool,
    /// The text of the language files around it.
    text: Option<&'a Taken>,
}

/// How an argument looks: in a grey text what has no tone is a value, unless it is a text with
/// values of its own.
fn in_text(arg: &Message, around: Tone) -> Tone {
    let is_value = match &arg.content {
        Content::Key(_, args) => args.is_empty(),
        _ => true,
    };
    if arg.tone == Tone::Plain && matches!(around, Tone::Plain | Tone::Quiet) && is_value {
        Tone::Value
    } else {
        arg.tone
    }
}

/// The name in front of an answer, with the sign and the space behind it.
fn in_front(name: &str) -> Message {
    let name = name.trim();
    if name.is_empty() {
        Message::text("")
    } else if name.contains('<') {
        // Always read in the same way, whatever the plugin reads its own markup as.
        Message::colored(format!("{name} "))
    } else {
        let sign = Message::text(" » ").tone(Tone::Line);
        Message::join([Message::text(name).tone(Tone::Accent), sign])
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

/// Gives a component a look; colours somebody has written stay. `in_bold`: whether what is around
/// it is bold.
fn paint(component: &mut Value, style: Style, in_bold: bool) {
    let Value::Object(component) = component else {
        return;
    };
    if let Some(color) = style.color {
        let color = color.to_string();
        component.entry("color").or_insert_with(|| color.into());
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
        let message = Message::new("fed").arg("<red>cat").tone(Tone::Error);
        let message = Message::join([message, Message::text("!").click(Click::Run("/a".into()))]);
        let gold = TextColor::parse("#e6b04a").unwrap();
        let expected = Component::empty().color(TextColor::GRAY).children([
            Component::translatable("zoo.fed")
                .args([Component::text("<red>cat")])
                .color(TextColor::RED),
            Component::text("!")
                .click(ClickEvent::RunCommand("/a".into()))
                .hover(HoverEvent::ShowText(Box::new(
                    Component::translatable("zoo.common.click.run")
                        .args([Component::text("/a").color(gold)])
                        .color(TextColor::GRAY),
                ))),
        ]);
        // The SDK writes colours in capitals.
        let expected = Text::from(expected).as_str().replace("#E6B04A", "#e6b04a");
        let expected: Value = serde_json::from_str(&expected).unwrap();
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

    fn colors(component: &Value) -> Value {
        component["color"].clone()
    }

    #[test]
    fn a_text_is_grey_and_what_is_put_into_it_white() {
        let inner = Message::new("inner").arg(3);
        let quiet = Message::new("sentence").tone(Tone::Quiet);
        let message = Message::new("fed").arg("cat").arg(inner).arg(quiet);
        let shown = json(&message.arg(Message::new("nobody")));
        assert_eq!(colors(&shown), "gray");
        let with = &shown["with"];
        let args = [0, 1, 2, 3].map(|at| colors(&with[at]));
        assert_eq!(
            args,
            [json!("white"), Value::Null, json!("gray"), json!("white")]
        );
        assert_eq!(colors(&with[1]["with"][0]), "white");
        assert_eq!(colors(&json(&Message::markup("x"))), Value::Null);
        assert_eq!(colors(&json(&Message::text("x").heading())), "white");
    }

    #[test]
    fn the_way_out_behind_a_mistake_is_grey() {
        // A text of the library stands for one of the plugin.
        let word = Message::text("moon").tone(Tone::Marked);
        let shown = json(
            &Message::new("common.unknown-flag")
                .arg(word)
                .tone(Tone::Error),
        );
        assert_eq!(colors(&shown), "red");
        let [reason, way_out] = [0, 1].map(|part| &shown["extra"][part]);
        assert_eq!(reason["translate"], "zoo.common.unknown-flag#reason");
        assert_eq!(reason["with"][0]["underlined"], true);
        assert_eq!(way_out["translate"], "zoo.common.unknown-flag#way-out");
        assert_eq!(colors(way_out), "gray");
        let typed = &way_out["with"][fillers::FIRST];
        assert_eq!(
            (&typed["text"], colors(typed)),
            (&json!("--"), json!("#e6b04a"))
        );
        // A value in the reason is as red as the rest.
        let shown = json(&Message::new("common.last-page").arg(3).tone(Tone::Error));
        assert_eq!(colors(&shown["with"][0]), Value::Null);
        let texts = Texts::new("zoo");
        let plain = texts.plain(&Message::new("common.unknown-flag").arg("x"));
        assert_eq!(
            plain,
            "There is no flag x here. Put -- in front if it is no flag."
        );
    }

    #[test]
    fn answers_begin_with_the_name() {
        let texts = Texts::new("zoo");
        let parts = || -> Value {
            let fed = Message::new("fed").tone(Tone::Error);
            let shown: Value = serde_json::from_str(texts.answer(&fed, None).as_str()).unwrap();
            shown["extra"].clone()
        };
        let name = |parts: &Value| {
            let name = &parts[0]["extra"];
            assert_eq!(name[1]["text"], " » ");
            assert_eq!(
                [colors(&name[0]), colors(&name[1])],
                ["#e6b04a", "dark_gray"]
            );
            name[0]["text"].clone()
        };
        assert_eq!(name(&parts()), "zoo");
        texts.use_name("Zoo");
        assert_eq!(name(&parts()), "Zoo");
        assert_eq!(parts()[1]["translate"], "zoo.fed");
        texts.read_markup_as(Markup::Legacy);
        texts.use_name("<aqua>Zoo:");
        assert!(parts()[0].to_string().contains("aqua"));
        texts.use_name(" ");
        assert_eq!(parts()[0]["text"], "");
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
