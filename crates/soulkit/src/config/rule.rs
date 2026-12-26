//! What a setting may be.

use std::collections::BTreeMap;
use std::fmt::{Debug, Display, Write as _};
use std::time::Duration;

use toml::de::DeValue;

use super::reader::Reader;
use super::shape::Shape;
use crate::language;
use crate::message::Message;
use crate::palette::{Color, NotColor, Style};
use crate::span;

/// What a setting may be: how its value is read and written. A plugin adds its own rules by
/// implementing this.
///
/// ```
/// use soulkit::config::{Rule, Value};
/// use soulkit::message::Message;
///
/// /// A temperature such as `"21 C"`.
/// struct Celsius;
///
/// impl Rule for Celsius {
///     type Value = i32;
///     fn read(&self, value: &Value<'_>) -> Result<i32, Message> {
///         let number = value.as_str().and_then(|text| text.strip_suffix(" C"));
///         let number = number.and_then(|text| text.parse().ok());
///         number.ok_or_else(|| Message::new("settings.not-celsius"))
///     }
///     fn write(&self, value: &i32) -> String {
///         format!("\"{value} C\"")
///     }
/// }
/// ```
pub trait Rule {
    /// What the plugin gets.
    type Value;

    /// Reads a value, or says what it must be.
    fn read(&self, value: &Value<'_>) -> Result<Self::Value, Message>;

    /// The value as TOML, on one line.
    fn write(&self, value: &Self::Value) -> String;

    /// What [`read`](Self::read) allows, for programs that show the setting and let somebody change
    /// it. A rule that does not say so counts as a text only `read` can check.
    fn shape(&self) -> Shape {
        Shape::Checked
    }

    /// Reads the setting with this key, if the file has it. Only a rule for a whole table needs
    /// another way than this one.
    #[doc(hidden)]
    fn take(&self, reader: &mut Reader<'_>, key: &str, into: &mut Self::Value) {
        if let Some(value) = reader.value(key, |value| self.read(value)) {
            *into = value;
        }
    }
}

/// A value of the file.
#[derive(Clone, Copy, Debug)]
pub struct Value<'a>(pub(super) &'a DeValue<'a>);

impl<'a> Value<'a> {
    /// `true` or `false`.
    pub fn as_bool(&self) -> Option<bool> {
        self.0.as_bool()
    }

    /// A text.
    pub fn as_str(&self) -> Option<&'a str> {
        self.0.as_str()
    }

    /// A whole number.
    pub fn as_whole(&self) -> Option<i64> {
        let number = self.0.as_integer()?;
        i64::from_str_radix(number.as_str(), number.radix()).ok()
    }

    /// A number, whole or not.
    pub fn as_decimal(&self) -> Option<f64> {
        match self.0.as_float() {
            Some(number) => number.as_str().parse().ok(),
            None => self.0.as_integer()?.as_str().parse().ok(),
        }
    }

    /// The values of a list.
    pub fn as_list(&self) -> Option<impl ExactSizeIterator<Item = Value<'a>>> {
        let items = self.0.as_array()?;
        Some(items.iter().map(|item| Value(item.get_ref())))
    }
}

/// `true` or `false`.
#[derive(Clone, Copy, Debug)]
pub struct Switch;

impl Rule for Switch {
    type Value = bool;

    fn read(&self, value: &Value<'_>) -> Result<bool, Message> {
        let switch = value.as_bool();
        switch.ok_or_else(|| Message::new("common.config.not-switch"))
    }

    fn write(&self, value: &bool) -> String {
        value.to_string()
    }

    fn shape(&self) -> Shape {
        Shape::Switch
    }
}

/// A whole number between two others, both included.
#[derive(Clone, Copy, Debug)]
pub struct Whole<T>(pub T, pub T);

impl<T: Copy + PartialOrd + Display + TryFrom<i64>> Rule for Whole<T> {
    type Value = T;

    fn read(&self, value: &Value<'_>) -> Result<T, Message> {
        value
            .as_whole()
            .and_then(|number| T::try_from(number).ok())
            .filter(|number| (self.0..=self.1).contains(number))
            .ok_or_else(|| {
                Message::new("common.config.not-whole")
                    .arg(self.0.to_string())
                    .arg(self.1.to_string())
            })
    }

    fn write(&self, value: &T) -> String {
        value.to_string()
    }

    fn shape(&self) -> Shape {
        match (end(&self.0), end(&self.1)) {
            (Some(from), Some(to)) => Shape::whole(from, to),
            _ => Shape::Checked,
        }
    }
}

/// An end of a range of whole numbers. A file has none beyond those of an `i64`.
fn end(number: &impl Display) -> Option<i64> {
    let number: i128 = number.to_string().parse().ok()?;
    i64::try_from(number.clamp(i64::MIN.into(), i64::MAX.into())).ok()
}

/// A number between two others, both included.
#[derive(Clone, Copy, Debug)]
pub struct Decimal(pub f64, pub f64);

impl Rule for Decimal {
    type Value = f64;

    fn read(&self, value: &Value<'_>) -> Result<f64, Message> {
        value
            .as_decimal()
            .filter(|number| (self.0..=self.1).contains(number))
            .ok_or_else(|| {
                Message::new("common.config.not-decimal")
                    .arg(self.0)
                    .arg(self.1)
            })
    }

    fn write(&self, value: &f64) -> String {
        // Always with a point or an exponent, as TOML wants it.
        format!("{value:?}")
    }

    fn shape(&self) -> Shape {
        Shape::decimal(self.0, self.1)
    }
}

/// A length of time between two others, both included, in whole seconds: `"90s"`, `"3d12h"`.
/// [`span::read`] says what can stand there.
#[derive(Clone, Copy, Debug)]
pub struct Span(pub Duration, pub Duration);

impl Rule for Span {
    type Value = Duration;

    fn read(&self, value: &Value<'_>) -> Result<Duration, Message> {
        let text = value.as_str();
        let text = text.ok_or_else(|| Message::new("common.config.not-span"))?;
        span::within(text, self.0, self.1)
    }

    fn write(&self, value: &Duration) -> String {
        quoted(&span::write(*value))
    }

    fn shape(&self) -> Shape {
        Shape::Checked
    }
}

/// One of some words, each with what it stands for.
pub struct Choice<T: 'static>(pub &'static [(&'static str, T)]);

impl<T> Debug for Choice<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let words = self.0.iter().map(|(word, _)| word);
        f.debug_list().entries(words).finish()
    }
}

impl<T: Copy + PartialEq> Rule for Choice<T> {
    type Value = T;

    fn read(&self, value: &Value<'_>) -> Result<T, Message> {
        let typed = value.as_str();
        let found = self.0.iter().find(|(word, _)| typed == Some(*word));
        found.map(|&(_, value)| value).ok_or_else(|| {
            let words: Vec<_> = self.0.iter().map(|(word, _)| quoted(word)).collect();
            Message::new("common.not-in-list").arg(words.join(", "))
        })
    }

    fn write(&self, value: &T) -> String {
        let word = self.0.iter().find(|(_, known)| known == value);
        // A default that is no choice is found by the check of the settings.
        quoted(word.map_or("", |(word, _)| word))
    }

    fn shape(&self) -> Shape {
        Shape::words(self.0.iter().map(|&(word, _)| word))
    }
}

/// Any text.
#[derive(Clone, Copy, Debug)]
pub struct Text;

impl Rule for Text {
    type Value = String;

    fn read(&self, value: &Value<'_>) -> Result<String, Message> {
        let text = value.as_str().map(str::to_owned);
        text.ok_or_else(|| Message::new("common.config.not-text"))
    }

    fn write(&self, value: &String) -> String {
        quoted(value)
    }

    fn shape(&self) -> Shape {
        Shape::TEXT
    }
}

/// Any text, with colours in `MiniMessage` if it has some: `<gold>Name</gold>`. A program that shows
/// the setting can show what it looks like.
#[derive(Clone, Copy, Debug)]
pub struct MiniText;

impl Rule for MiniText {
    type Value = String;

    fn read(&self, value: &Value<'_>) -> Result<String, Message> {
        Text.read(value)
    }

    fn write(&self, value: &String) -> String {
        Text.write(value)
    }

    fn shape(&self) -> Shape {
        Shape::markup("minimessage")
    }
}

/// The name of a language as its file has it: `en_us`, `de`.
#[derive(Clone, Copy, Debug)]
pub struct LanguageName;

impl Rule for LanguageName {
    type Value = String;

    fn read(&self, value: &Value<'_>) -> Result<String, Message> {
        let name = value.as_str().and_then(language::name);
        name.ok_or_else(|| Message::new("common.config.not-language"))
    }

    fn write(&self, value: &String) -> String {
        quoted(value)
    }

    fn shape(&self) -> Shape {
        Shape::Checked
    }
}

/// The id of something in the game; `minecraft:` may be missing.
#[derive(Clone, Copy, Debug)]
pub struct Id;

impl Rule for Id {
    type Value = String;

    fn read(&self, value: &Value<'_>) -> Result<String, Message> {
        let text = value.as_str().unwrap_or_default();
        let (space, name) = text.split_once(':').unwrap_or(("minecraft", text));
        let valid = |text: &str, more: &[u8]| {
            let known = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || more.contains(&b);
            !text.is_empty() && text.bytes().all(known)
        };
        if valid(space, b"_-.") && valid(name, b"_-./") {
            Ok(format!("{space}:{name}"))
        } else {
            Err(Message::new("common.config.not-id"))
        }
    }

    fn write(&self, value: &String) -> String {
        quoted(value)
    }

    fn shape(&self) -> Shape {
        Shape::Id
    }
}

/// A colour of the chat for a [`Palette`](crate::palette::Palette): a name of the game,
/// `#rrggbb`, or `none`.
#[derive(Clone, Copy, Debug)]
pub struct ChatColor;

impl Rule for ChatColor {
    type Value = Option<Color>;

    fn read(&self, value: &Value<'_>) -> Result<Option<Color>, Message> {
        let color = color(value.as_str().unwrap_or_default());
        color.map_err(|_| Message::new("common.config.not-color").arg(Color::NAMES.join(", ")))
    }

    fn write(&self, value: &Option<Color>) -> String {
        quoted(&value.map_or(NO_COLOR.to_owned(), |color| color.to_string()))
    }

    fn shape(&self) -> Shape {
        Shape::Color
    }
}

/// A [`Style`] of the chat: a colour as for [`ChatColor`], with ` bold` behind it if it is.
#[derive(Clone, Copy, Debug)]
pub struct ChatStyle;

impl Rule for ChatStyle {
    type Value = Style;

    fn read(&self, value: &Value<'_>) -> Result<Style, Message> {
        let text = value.as_str().unwrap_or_default();
        let bold = text.strip_suffix(BOLD);
        let is_bold = bold.is_some();
        let color = color(bold.unwrap_or(text)).map(|color| Style { color, is_bold });
        color.map_err(|_| Message::new("common.config.not-style").arg(Color::NAMES.join(", ")))
    }

    fn write(&self, value: &Style) -> String {
        let color = value.color.map_or(NO_COLOR.to_owned(), |c| c.to_string());
        quoted(&(color + if value.is_bold { BOLD } else { "" }))
    }

    fn shape(&self) -> Shape {
        Shape::Style
    }
}

/// How a tone without a colour is written.
const NO_COLOR: &str = "none";
/// What stands behind the colour of a bold tone.
const BOLD: &str = " bold";

/// Reads a colour or `none`.
fn color(text: &str) -> Result<Option<Color>, NotColor> {
    if text == NO_COLOR {
        return Ok(None);
    }
    text.parse().map(Some)
}

/// A list of values that follow the same rule, at most so many.
#[derive(Clone, Copy, Debug)]
pub struct List<R>(pub R, pub usize);

impl<R: Rule> Rule for List<R> {
    type Value = Vec<R::Value>;

    fn read(&self, value: &Value<'_>) -> Result<Self::Value, Message> {
        let list = value.as_list().filter(|list| list.len() <= self.1);
        let list = list.ok_or_else(|| Message::new("common.config.not-list").arg(self.1))?;
        list.map(|value| self.0.read(&value)).collect()
    }

    fn write(&self, value: &Self::Value) -> String {
        let values: Vec<_> = value.iter().map(|value| self.0.write(value)).collect();
        format!("[{}]", values.join(", "))
    }

    fn shape(&self) -> Shape {
        Shape::list(self.0.shape(), self.1)
    }
}

/// Values with names an admin chooses, at most so many, such as a limit for each group. If the
/// file has the table, only what stands there counts.
#[derive(Clone, Copy, Debug)]
pub struct Table<R>(pub R, pub usize);

impl<R: Rule> Rule for Table<R> {
    type Value = BTreeMap<String, R::Value>;

    /// A table never gets here, see `take`.
    fn read(&self, _: &Value<'_>) -> Result<Self::Value, Message> {
        Err(Message::new("common.config.not-table").arg(self.1))
    }

    fn write(&self, value: &Self::Value) -> String {
        if value.is_empty() {
            return "{}".to_owned();
        }
        let values = value.iter();
        let values: Vec<_> = values
            .map(|(name, value)| format!("{} = {}", bare_or_quoted(name), self.0.write(value)))
            .collect();
        format!("{{ {} }}", values.join(", "))
    }

    fn shape(&self) -> Shape {
        Shape::table(self.0.shape(), self.1)
    }

    fn take(&self, reader: &mut Reader<'_>, key: &str, into: &mut Self::Value) {
        let Some(keys) = reader.below(key) else {
            // Something else than a table.
            reader.value(key, |value| self.read(value));
            return;
        };
        let mut found = BTreeMap::new();
        for whole in keys {
            if found.len() == self.1 {
                reader.refuse(&whole, Message::new("common.config.not-table").arg(self.1));
            } else if let Some(value) = reader.value(&whole, |value| self.0.read(value)) {
                let name = whole.get(key.len() + 1..).unwrap_or_default();
                found.insert(name.to_owned(), value);
            }
        }
        *into = found;
    }
}

pub(crate) fn bare_or_quoted(key: &str) -> String {
    let is_bare = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    if !key.is_empty() && key.bytes().all(is_bare) {
        key.to_owned()
    } else {
        quoted(key)
    }
}

/// A text as TOML.
pub(super) fn quoted(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::samples;

    /// Reads a value, and shows what is wrong with it.
    fn read<R: Rule>(rule: &R, start: R::Value, text: &str) -> (R::Value, Vec<String>) {
        let mut value = start;
        let mut reader = Reader::new("", text);
        reader.read("a", &mut value, rule);
        let problems = reader.finish().into_iter();
        let shown = problems.map(|p| format!("{} {}", p.key, p.what.render(&|_| None)));
        (value, shown.collect())
    }

    fn comes_back<R: Rule>(rule: &R, start: R::Value, value: &R::Value)
    where
        R::Value: PartialEq + Debug,
    {
        let text = format!("a = {}", rule.write(value));
        let (read, problems) = read(rule, start, &text);
        assert_eq!((&read, problems), (value, vec![]), "{text}");
    }

    fn has_true_shape<R: Rule>(rule: &R, start: &R::Value)
    where
        R::Value: Clone,
    {
        let samples = samples(&rule.shape());
        assert!(!samples.is_empty(), "no shape");
        for (value, is_allowed) in samples {
            let (_, problems) = read(rule, start.clone(), &format!("a = {value}"));
            assert_eq!(problems.is_empty(), is_allowed, "{value}: {problems:?}");
        }
    }

    #[test]
    fn shapes_say_what_the_rules_allow() {
        has_true_shape(&Switch, &false);
        has_true_shape(&Whole(-5_i8, 5), &0);
        has_true_shape(&Whole(0, u64::MAX), &0);
        has_true_shape(&Whole(i64::MIN, i64::MAX), &0);
        has_true_shape(&Decimal(-0.5, 9.0), &0.0);
        has_true_shape(&Choice(&[("a", 1), ("b\"", 2)]), &1);
        has_true_shape(&Text, &String::new());
        has_true_shape(&MiniText, &String::new());
        has_true_shape(&Id, &String::new());
        has_true_shape(&ChatColor, &None);
        has_true_shape(&ChatStyle, &Style::NONE);
        has_true_shape(&List(Whole(1_u8, 9), 2), &vec![]);
        has_true_shape(&List(Text, 0), &vec![]);
        has_true_shape(&Table(Whole(1_u8, 9), 2), &BTreeMap::new());
        assert_eq!(Whole(0, u64::MAX).shape(), Shape::whole(0, i64::MAX));
    }

    #[test]
    fn every_rule_has_a_shape() {
        let sources = [include_str!("rule.rs"), include_str!("../command/kind.rs")];
        let mut rules = 0;
        for source in sources {
            // From the first column or within a module to the brace that ends it.
            for (indent, start) in [("", "\nimpl"), ("    ", "\n    impl")] {
                let code = source.split("\n#[cfg(test)]").next().unwrap();
                for block in code.split(start).skip(1) {
                    let block = block.split(&format!("\n{indent}}}")).next().unwrap();
                    let head = block.lines().next().unwrap();
                    if head.contains(" Rule for ") {
                        rules += 1;
                        assert!(block.contains("fn shape("), "{head}");
                    }
                }
            }
        }
        assert_eq!(rules, 17);
    }

    #[test]
    fn what_is_written_is_read_again() {
        comes_back(&Switch, false, &true);
        comes_back(&Whole(-5_i64, 5), 0, &-5);
        comes_back(&Decimal(0.0, 1e30), 0.0, &1e25);
        comes_back(&Decimal(0.0, 9.0), 0.0, &2.0);
        comes_back(&Choice(&[("a", 1), ("b\"", 2)]), 1, &2);
        let most = Duration::from_hours(24);
        comes_back(&Span(Duration::ZERO, most), most, &Duration::from_secs(90));
        comes_back(&Text, String::new(), &"\\ \"é\"\n\t\u{7f}".to_owned());
        comes_back(&Id, String::new(), &"minecraft:stone".to_owned());
        for color in [None, Some(Color::DarkRed), Some(Color::Rgb(0x00_12_ff))] {
            comes_back(&ChatColor, Some(Color::Gold), &color);
            for is_bold in [false, true] {
                comes_back(&ChatStyle, Style::NONE, &Style { color, is_bold });
            }
        }
        comes_back(&List(Text, 2), vec![], &vec!["x".into(), String::new()]);
        let named = |names: &[&str]| names.iter().map(|&n| (n.to_owned(), 3)).collect();
        for names in [&["vip", "a.b", "é \""][..], &[]] {
            comes_back(&Table(Whole(0, 9), 3), named(&["default"]), &named(names));
        }
    }

    #[test]
    fn wrong_values_change_nothing_and_are_named() {
        let not = |what: &str| vec![format!("a common.config.not-{what}")];
        assert_eq!(
            read(&Decimal(0.0, 1.0), 0.5, "a = nan"),
            (0.5, not("decimal"))
        );
        assert_eq!(read(&Decimal(0.0, 1.0), 0.5, "a = 1").0, 1.0);
        assert_eq!(read(&Text, "x".into(), "a = 1"), ("x".into(), not("text")));
        let most = Duration::from_mins(1);
        assert_eq!(
            read(&Span(Duration::ZERO, most), most, "a = 5"),
            (most, not("span"))
        );
        assert_eq!(read(&Id, "x".into(), "a = 'A b'"), ("x".into(), not("id")));
        let gold = Some(Color::Gold);
        for wrong in ["a = 'golden'", "a = 5"] {
            assert_eq!(read(&ChatColor, gold, wrong), (gold, not("color")));
            assert_eq!(
                read(&ChatStyle, Style::NONE, wrong),
                (Style::NONE, not("style"))
            );
        }
        let list = List(Whole(0, 9), 2);
        assert_eq!(
            read(&list, vec![1], "a = [1, 2, 3]"),
            (vec![1], not("list"))
        );
        assert_eq!(read(&list, vec![1], "a = [1, 20]"), (vec![1], not("whole")));
        let table = Table(Whole(0, 9), 1);
        assert_eq!(read(&table, BTreeMap::new(), "a = 5").1, not("table"));
    }

    #[test]
    fn a_table_keeps_its_right_entries() {
        let start = BTreeMap::from([("default".to_owned(), 1)]);
        let table = Table(Whole(0, 9), 2);
        assert_eq!(read(&table, start.clone(), "b = 1").0, start);
        assert_eq!(read(&table, start.clone(), "[a]").0, BTreeMap::new());
        let (found, problems) = read(&table, start, "[a]\nx = 10\ny = 2\nz.z = 3\nzz = 4");
        let expected = [("y".to_owned(), 2), ("z.z".to_owned(), 3)];
        assert_eq!(found, BTreeMap::from(expected));
        assert_eq!(
            problems,
            [
                "a.x common.config.not-whole",
                "a.zz common.config.not-table"
            ]
        );
    }
}
