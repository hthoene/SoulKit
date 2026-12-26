//! Texts for players: keys of the language files with arguments, colours and clicks. The server
//! fills in the text in the language of each player.
//!
//! Keys are written without the plugin's name; it is added where texts are looked up. Arguments
//! are never interpreted, so a player's name or input cannot colour or fill in anything.
//!
//! How a message looks follows from its [`Tone`] alone, the same in every plugin:
//!
//! - What is put into a grey text is white: names, numbers, words. A text with arguments of its own
//!   is grey again, and a whole sentence as an argument has to be [quiet](Tone::Quiet).
//! - Of an [error](Tone::Error) the first sentence is red. What stands behind it, the way out, is grey.
//! - What stands between backticks in a language file can be typed: ``Type `/zoo help` for more.``
//!   It is gold, and a click puts it into the chat field if it begins with a slash. The console
//!   shows no backticks.
//!
//! A text that counts something has a key for each [form](crate::language::Form), `zoo.fed_one` and
//! `zoo.fed_other`; code names it `fed` and gives the number with [`Message::count`]. Numbers of
//! [`count`](Message::count) and [`decimal`](Message::decimal) look as the player's language
//! writes them. Ids, coordinates and what can be typed again are plain arguments: `.arg(1204)`.
//!
//! ```
//! use soulkit::message::{Message, Tone};
//!
//! let going = Message::new("warp.going").arg("home");
//! let english = |key: &str| (key == "warp.going").then(|| "On your way to %s.".to_owned());
//! assert_eq!(going.render(&english), "On your way to home.");
//! ```

use std::borrow::Cow;
use std::time::Duration;

use crate::language::{Form, Language};
use crate::marks;

/// A text of the language files with what stands for its `%s`, for errors of crates that show
/// nothing themselves. Becomes a [`Message`] where it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    /// The key without the plugin's name.
    pub key: &'static str,
    /// What the `%s` stand for: names, numbers and typed text.
    pub args: Vec<String>,
}

/// A text for a player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// What it says.
    pub content: Content,
    /// How it looks.
    pub tone: Tone,
    /// What a click does.
    pub click: Option<Click>,
    /// What shows when somebody points at it, see [`Message::explanation`].
    pub hover: Option<Box<Message>>,
}

/// What a message says.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Content {
    /// The same in every language: names, numbers, typed text.
    Text(String),
    /// Written by an admin or somebody with the permission for it: its colours and placeholders
    /// are filled in.
    Markup(String),
    /// Written by any player: of its markup only colours and formats count.
    Colored(String),
    /// A key of the language files, without the plugin's name, and what its `%s` stand for.
    Key(Cow<'static, str>, Vec<Message>),
    /// Several messages in a row.
    Parts(Vec<Message>),
    /// How many there are of something, see [`Message::count`].
    Count(u64),
    /// Another number, as Rust writes it, see [`Message::decimal`].
    Decimal(String),
    /// The id of a block or an item, see [`Message::item`].
    Item(String),
}

/// What kind of message it is, or a part of one. The plugin's
/// [`Palette`](crate::palette::Palette) has the colour of each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Tone {
    /// As the message around it, or a value if it stands in a grey text. A whole message is a
    /// text: what a command has done or found.
    #[default]
    Plain,
    /// Something went wrong or is refused. Only the first sentence is red.
    Error,
    /// The faulty word or place in what the player typed.
    Marked,
    /// Hints, explanations, and sentences within others.
    Quiet,
    /// Something to click, such as an entry in a list.
    Accent,
    /// The title of a list, see [`Message::heading`].
    Heading,
    /// A value: a number, a name, a place.
    Value,
    /// A command or a word for the player to type or click, see [`Message::typed`].
    Command,
    /// What separates parts, see [`Message::dotted`].
    Line,
}

impl Tone {
    /// How many there are. `Line` stays the last one.
    pub(crate) const COUNT: usize = Self::Line as usize + 1;
}

/// What a click on a message does.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Click {
    /// Runs a command, given with its slash.
    Run(String),
    /// Puts a command into the chat field.
    Suggest(String),
    /// Copies a text.
    Copy(String),
    /// Opens a web address in the player's browser, once they have agreed to it. It begins with
    /// `http://` or `https://`; the client takes no message with another one, so the click of any
    /// other is left out.
    Open(String),
}

impl Click {
    /// What the click does, in a sentence.
    pub fn explain(&self) -> Message {
        let (key, text, tone) = match self {
            Self::Run(command) => ("common.click.run", command, Tone::Command),
            Self::Suggest(command) => ("common.click.suggest", command, Tone::Command),
            Self::Copy(text) => ("common.click.copy", text, Tone::Value),
            Self::Open(address) => ("common.click.open", address, Tone::Value),
        };
        Message::new(key).arg(Message::text(text.trim_end()).tone(tone))
    }
}

impl Message {
    /// A text of the language files.
    pub fn new(key: impl Into<Cow<'static, str>>) -> Self {
        Self::of(Content::Key(key.into(), Vec::new()))
    }

    /// The same text in every language.
    pub fn text(text: impl Into<String>) -> Self {
        Self::of(Content::Text(text.into()))
    }

    /// A text with colours and placeholders, such as a greeting an admin has written. Never for
    /// what any player can type, see [`colored`](Self::colored).
    pub fn markup(text: impl Into<String>) -> Self {
        Self::of(Content::Markup(text.into()))
    }

    /// A text a player has typed, with the colours and formats of its markup. Everything else in
    /// it, such as a click that runs a command, does nothing.
    pub fn colored(text: impl Into<String>) -> Self {
        Self::of(Content::Colored(text.into()))
    }

    /// How many there are of something, as the player's language writes it: `1,204` or `1.204`. A
    /// text takes the form of the first count among its arguments, so a sentence with two of them
    /// gets the second one in a text of its own, as an argument. Less than none is none.
    ///
    /// ```
    /// use soulkit::message::Message;
    ///
    /// let english = |key: &str| match key {
    ///     "fed_one" => Some("Fed %s animal.".to_owned()),
    ///     "fed_other" => Some("Fed %s animals.".to_owned()),
    ///     _ => None,
    /// };
    /// let fed = |count: usize| Message::new("fed").arg(Message::count(count)).render(&english);
    /// assert_eq!([fed(1), fed(1204)], ["Fed 1 animal.", "Fed 1,204 animals."]);
    /// ```
    pub fn count(number: impl TryInto<u64>) -> Self {
        Self::of(Content::Count(number.try_into().unwrap_or(0)))
    }

    /// A number with this many digits behind the point, as the player's language writes it. A text
    /// does not take its form from it.
    pub fn decimal(number: f64, digits: usize) -> Self {
        Self::of(Content::Decimal(format!("{number:.digits$}")))
    }

    /// A length of time in its two largest units, `3 d 4 h`. Their signs look the same in every
    /// sentence, which words such as "days" do not in many languages.
    pub fn span(length: Duration) -> Self {
        let seconds = length.as_secs();
        let units = [
            (seconds / 31_536_000, "common.span.years"),
            (seconds / 86_400 % 365, "common.span.days"),
            (seconds / 3600 % 24, "common.span.hours"),
            (seconds / 60 % 60, "common.span.minutes"),
            (seconds % 60, "common.span.seconds"),
        ];
        let largest = units.iter().position(|(number, _)| *number > 0);
        let shown = units.iter().skip(largest.unwrap_or(4)).take(2).enumerate();
        let shown = shown.filter(|(at, (number, _))| *at == 0 || *number > 0);
        let mut parts = Vec::new();
        for (at, &(number, key)) in shown {
            if at > 0 {
                parts.push(Self::text(" "));
            }
            parts.push(Self::new(key).arg(number));
        }
        Self::join(parts)
    }

    /// How long something is past, `3 d 4 h ago`.
    pub fn ago(length: Duration) -> Self {
        Self::new("common.ago").arg(Self::span(length))
    }

    /// The name of a block or an item, in the language of whoever reads it: the game translates
    /// it. The console shows `oak log` for `minecraft:oak_log`. Where a player has to type an id,
    /// use the id.
    pub fn item(id: impl Into<String>) -> Self {
        Self::of(Content::Item(id.into()))
    }

    /// The number a text takes its form from.
    pub fn counted(&self) -> Option<u64> {
        let Content::Key(_, args) = &self.content else {
            return None;
        };
        args.iter().find_map(|arg| match arg.content {
            Content::Count(number) => Some(number),
            _ => None,
        })
    }

    /// Several messages in a row.
    pub fn join(parts: impl IntoIterator<Item = Message>) -> Self {
        Self::of(Content::Parts(parts.into_iter().collect()))
    }

    /// What separates parts of a line, ` · `. In a language file it can stand as it is.
    pub fn dot() -> Self {
        Self::text(marks::DOT).tone(Tone::Line)
    }

    /// Parts of a line with ` · ` between them.
    pub fn dotted(parts: impl IntoIterator<Item = Message>) -> Self {
        let mut all = Vec::new();
        for part in parts {
            if !all.is_empty() {
                all.push(Self::dot());
            }
            all.push(part);
        }
        Self::join(all)
    }

    /// Parts with commas between them.
    pub fn listed(parts: impl IntoIterator<Item = Message>) -> Self {
        let mut all = Vec::new();
        for part in parts {
            if !all.is_empty() {
                all.push(Self::text(", "));
            }
            all.push(part);
        }
        Self::join(all)
    }

    /// Something to type as it stands. A click puts a command into the chat field, up to the first
    /// `<` or `[`, where something of the player's own belongs. In a language file backticks do the
    /// same.
    pub fn typed(text: impl Into<String>) -> Self {
        let text = text.into();
        let click = text.starts_with('/').then(|| {
            let own = text.find(['<', '[', '…']).unwrap_or(text.len());
            Click::Suggest(text[..own].to_owned())
        });
        let message = Self::text(text).tone(Tone::Command);
        match click {
            Some(click) => message.click(click),
            None => message,
        }
    }

    const fn of(content: Content) -> Self {
        Self {
            content,
            tone: Tone::Plain,
            click: None,
            hover: None,
        }
    }

    /// Adds what the next `%s` stands for, or one more part.
    #[must_use]
    pub fn arg(mut self, arg: impl Into<Message>) -> Self {
        match &mut self.content {
            Content::Key(_, args) | Content::Parts(args) => args.push(arg.into()),
            _ => {}
        }
        self
    }

    /// The same message in another tone.
    #[must_use]
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// The message as the title of a list. What has a tone of its own keeps it.
    #[must_use]
    pub fn heading(self) -> Self {
        Self::join([self]).tone(Tone::Heading)
    }

    /// The same message with a click.
    #[must_use]
    pub fn click(mut self, click: Click) -> Self {
        self.click = Some(click);
        self
    }

    /// The same message with an explanation of its own for whoever points at it. What can be
    /// clicked has one without this.
    #[must_use]
    pub fn hover(mut self, explanation: impl Into<Message>) -> Self {
        self.hover = Some(Box::new(explanation.into()));
        self
    }

    /// What shows when somebody points at the message: its own explanation, or what its click
    /// does. The console never shows it.
    pub fn explanation(&self) -> Option<Cow<'_, Message>> {
        let own = self.hover.as_deref().map(Cow::Borrowed);
        own.or_else(|| Some(Cow::Owned(self.click.as_ref()?.explain())))
    }

    /// The message in English and without colours, for the console. `pattern` gives the text of a
    /// key; a key without one stands for itself, and so does markup.
    pub fn render(&self, pattern: &dyn Fn(&str) -> Option<String>) -> String {
        let mut out = String::new();
        self.write(pattern, &mut out);
        out
    }

    fn write(&self, pattern: &dyn Fn(&str) -> Option<String>, out: &mut String) {
        match &self.content {
            Content::Text(text) | Content::Markup(text) | Content::Colored(text) => {
                out.push_str(text);
            }
            Content::Count(number) => out.push_str(&Language::ENGLISH.whole(*number)),
            Content::Decimal(number) => out.push_str(&Language::ENGLISH.decimal(number)),
            Content::Item(id) => {
                let name = id.split_once(':').map_or(&**id, |(_, name)| name);
                out.push_str(&name.replace('_', " "));
            }
            Content::Parts(parts) => parts.iter().for_each(|part| part.write(pattern, out)),
            Content::Key(key, args) => match pattern(key).or_else(|| self.in_form(key, pattern)) {
                Some(text) => fill(&marks::without(&text), out, &mut |index, out| {
                    if let Some(arg) = args.get(index) {
                        arg.write(pattern, out);
                    }
                }),
                None => out.push_str(key),
            },
        }
    }

    /// The English pattern of a text that counts.
    fn in_form(&self, key: &str, pattern: &dyn Fn(&str) -> Option<String>) -> Option<String> {
        let form = self.counted().map(|count| Language::ENGLISH.form(count));
        let mut forms = form.into_iter().chain([Form::Other]);
        forms.find_map(|form| pattern(&format!("{key}{}", form.suffix())))
    }
}

/// Copies a pattern of a language file and calls `arg` for each `%s` and `%1$s`.
pub(crate) fn fill(pattern: &str, out: &mut String, arg: &mut dyn FnMut(usize, &mut String)) {
    let mut rest = pattern;
    let mut next = 0;
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if let Some(tail) = after.strip_prefix('s') {
            arg(next, out);
            next += 1;
            rest = tail;
        } else if let Some(tail) = after.strip_prefix('%') {
            out.push('%');
            rest = tail;
        } else if let (Ok(number @ 1..), Some(tail)) = (
            after[..digits].parse::<usize>(),
            after[digits..].strip_prefix("$s"),
        ) {
            arg(number - 1, out);
            rest = tail;
        } else {
            out.push('%');
            rest = after;
        }
    }
    out.push_str(rest);
}

/// How many arguments a pattern of a language file takes.
#[cfg(any(test, all(feature = "testing", feature = "commands")))]
pub(crate) fn places(pattern: &str) -> usize {
    let mut places = 0;
    fill(pattern, &mut String::new(), &mut |index, _| {
        places = places.max(index + 1);
    });
    places
}

impl From<Text> for Message {
    fn from(text: Text) -> Self {
        text.args.into_iter().fold(Self::new(text.key), Self::arg)
    }
}

impl From<String> for Message {
    fn from(text: String) -> Self {
        Self::text(text)
    }
}

impl From<&str> for Message {
    fn from(text: &str) -> Self {
        Self::text(text)
    }
}

macro_rules! from_numbers {
    ($($number:ty),*) => {$(
        impl From<$number> for Message {
            fn from(number: $number) -> Self {
                Self::text(number.to_string())
            }
        }
    )*};
}
from_numbers!(u8, u16, u32, u64, usize, i32, i64, f64);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_fill_patterns_in_order_and_by_number() {
        let pattern = |key: &str| match key {
            "outer" => Some("100%% of %2$s, not %1$s: %s 5%".to_owned()),
            "inner" => Some("<%s>".to_owned()),
            _ => None,
        };
        let message = Message::new("outer")
            .arg("a%s")
            .arg(Message::new("inner").arg(7_u32));
        assert_eq!(message.render(&pattern), "100% of <7>, not a%s: a%s 5%");
        assert_eq!(Message::new("unknown").render(&pattern), "unknown");
    }

    #[test]
    fn what_can_be_typed_stands_there_without_its_marks() {
        let pattern = |_: &str| Some("Type `/feed %s` or `all`.".to_owned());
        let message = Message::new("how").arg("cat");
        assert_eq!(message.render(&pattern), "Type /feed cat or all.");
        let click = |text: &str| Message::typed(text).click;
        assert_eq!(click("/feed"), Some(Click::Suggest("/feed".to_owned())));
        let open = Click::Suggest("/feed ".to_owned());
        assert_eq!(click("/feed <animal> [count]"), Some(open));
        assert_eq!(click("all"), None);
        let dotted = Message::dotted(["a".into(), "b".into()]);
        assert_eq!(dotted.render(&pattern), "a · b");
    }

    #[test]
    fn lengths_of_time_have_their_two_largest_units() {
        let own = |key: &str| crate::texts::own(key).map(str::to_owned);
        let shown = |seconds| Message::span(Duration::from_secs(seconds)).render(&own);
        let day = 86_400;
        assert_eq!([0, 59, 60].map(shown), ["0 s", "59 s", "1 min"]);
        assert_eq!(shown(3 * day + 4 * 3600 + 59), "3 d 4 h");
        // The unit below the largest one, or none.
        assert_eq!([3605, 5400].map(shown), ["1 h", "1 h 30 min"]);
        assert_eq!(shown(400 * day), "1 y 35 d");
        let ago = Message::ago(Duration::from_secs(90)).render(&own);
        assert_eq!(ago, "1 min 30 s ago");
    }

    #[test]
    fn numbers_and_names_in_english() {
        let nothing = |_: &str| None;
        let shown = |message: Message| message.render(&nothing);
        assert_eq!(shown(Message::decimal(1204.25, 1)), "1,204.2");
        assert_eq!(shown(Message::count(-3)), "0");
        assert_eq!(shown(Message::item("minecraft:oak_log")), "oak log");
        // A plain argument is no count, and the text takes its general form.
        let forms = |key: &str| (key == "fed_other").then(|| "Fed %s.".to_owned());
        assert_eq!(Message::new("fed").arg(1204).render(&forms), "Fed 1204.");
    }

    #[test]
    fn what_can_be_clicked_is_explained() {
        let shown = |message: &Message| {
            let own = |key: &str| crate::texts::own(key).map(str::to_owned);
            message.explanation().map(|text| text.render(&own))
        };
        let zoo = Message::text("zoo");
        assert_eq!(shown(&zoo), None);
        let zoo = zoo.click(Click::Suggest("/feed ".to_owned()));
        let expected = "Click to write /feed into the chat field";
        assert_eq!(shown(&zoo).as_deref(), Some(expected));
        assert_eq!(shown(&zoo.hover("Feeds")).as_deref(), Some("Feeds"));
    }
}
