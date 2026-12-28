//! What a value may be, for a side that does not know its owner.

use std::collections::BTreeMap;

use soulkit::message::Message;
use soulkit::palette::Color;
use soulshale_plugin::calls::Data;

use super::{Choice, MOST_LEVELS};
use crate::record::short;
use crate::value::{Form, Unknown, Value, Wrong, kind};

/// What a value may be, as a page describes it. The owner has the last word in any case.
///
/// It holds everything that was sent, also what this version does not know, and hands it on
/// unchanged.
///
/// ```
/// use soulkit_api::panel::{Kind, Shape};
/// use soulkit_api::sdk::data;
///
/// let shape = Shape::list(Shape::whole(1, 9), 3);
/// assert!(shape.check(&data!([1, 2])).is_ok());
/// let wrong = shape.check(&data!([1, 20])).unwrap_err();
/// assert_eq!(wrong.to_string(), "the field [1]: it is not from 1 to 9");
///
/// // A kind of a later version, with a simpler one that its values fit as well.
/// let times = Shape::new("times").or_else(Shape::list(Shape::text(1, Some(20)), 50));
/// assert!(matches!(times.kind(), Kind::Other(kind) if kind == "times"));
/// assert!(matches!(times.usable().unwrap().kind(), Kind::List { most: Some(50), .. }));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Shape(BTreeMap<String, Data>);

/// The kind of a [`Shape`] with what this version knows of it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Kind {
    /// `true` or `false`.
    YesNo,
    /// A whole number, both ends included.
    #[non_exhaustive]
    Whole {
        /// The lowest.
        from: i64,
        /// The highest.
        to: i64,
    },
    /// A number, both ends included.
    #[non_exhaustive]
    Decimal {
        /// The lowest.
        from: f64,
        /// The highest.
        to: f64,
        /// The most digits behind the point, if there is a limit.
        decimals: Option<usize>,
    },
    /// A text, its length counted in characters.
    #[non_exhaustive]
    Text {
        /// The fewest.
        least: usize,
        /// The most, if there is a limit.
        most: Option<usize>,
        /// How colours are written in it, if it can have some.
        markup: Option<String>,
    },
    /// One of some words.
    #[non_exhaustive]
    Word {
        /// All of them.
        words: Vec<Choice>,
    },
    /// A list.
    #[non_exhaustive]
    List {
        /// What each value may be.
        of: Shape,
        /// The most values, if there is a limit.
        most: Option<usize>,
    },
    /// Fields with names the owner has given.
    #[non_exhaustive]
    Record {
        /// The fields in their order.
        fields: Vec<Part>,
    },
    /// Values with names a person chooses.
    #[non_exhaustive]
    Map {
        /// What each value may be.
        of: Shape,
        /// The most entries, if there is a limit.
        most: Option<usize>,
    },
    /// The UUID of a player, and if the shape says so also a [group](Shape::or_groups) or a
    /// [name](Shape::or_names).
    Player,
    /// The id of a world.
    World,
    /// A place: `x`, `y`, `z`, and if it matters `world`, `yaw` and `pitch`.
    Position,
    /// An area as text, see [`Shape`](crate::Shape).
    Area,
    /// The id of something in the game.
    Id,
    /// A colour of the chat: a name of the game or `#rrggbb`.
    #[non_exhaustive]
    Color {
        /// Whether ` bold` may stand behind it.
        bold: bool,
    },
    /// Only the owner knows: the value is the text that stands in the file.
    Checked,
    /// A kind this version does not know.
    Other(String),
}

crate::record! {
    /// A field of a [`record`](Shape::record).
    #[non_exhaustive]
    pub struct Part {
        /// Its name in the value.
        name: String,
        /// Its name for people.
        title: Option<String>,
        /// What it is for.
        help: Option<String>,
        /// What it may be.
        shape: Shape,
        /// What it is in a new record.
        default: Option<Data>,
        /// Whether it may be missing.
        optional: bool = false,
        /// What a number counts.
        unit: Option<String>,
    }
}

impl PartialEq for Part {
    fn eq(&self, other: &Self) -> bool {
        self.clone().into_data() == other.clone().into_data()
    }
}

impl Part {
    /// A field that has to be there.
    pub fn new(name: impl Into<String>, shape: Shape) -> Self {
        Self {
            name: name.into(),
            title: None,
            help: None,
            shape,
            default: None,
            optional: false,
            unit: None,
        }
    }

    /// Has a name for people.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Is this in a new record.
    #[must_use]
    pub fn default(mut self, default: impl Into<Data>) -> Self {
        self.default = Some(default.into());
        self
    }

    /// May be missing.
    #[must_use]
    pub const fn optional(mut self) -> Self {
        self.optional = true;
        self
    }
}

const KIND: &str = "kind";
const GROUPS: &str = "groups";
const NAMES: &str = "names";
const MARKUP: &str = "markup";
const DECIMALS: &str = "decimals";
pub(super) const ELSE: &str = "else";

/// What a shape or a block can say: name, form, and whether it is needed.
#[cfg(test)]
pub(super) type Property = (&'static str, &'static str, bool);

/// All kinds of the first version, each with what it can say.
#[cfg(test)]
pub(super) const KINDS: &[(&str, &[Property])] = &[
    ("yes-no", &[]),
    (
        "whole",
        &[
            ("from", "a whole number", false),
            ("to", "a whole number", false),
        ],
    ),
    (
        "decimal",
        &[
            ("from", "a number", false),
            ("to", "a number", false),
            ("decimals", "a whole number", false),
        ],
    ),
    (
        "text",
        &[
            ("least", "a whole number", false),
            ("most", "a whole number", false),
            ("markup", "a word", false),
        ],
    ),
    ("word", &[("words", "a list of choices", true)]),
    (
        "list",
        &[("of", "a shape", true), ("most", "a whole number", false)],
    ),
    ("record", &[("fields", "a list of parts", true)]),
    (
        "map",
        &[("of", "a shape", true), ("most", "a whole number", false)],
    ),
    (
        "player",
        &[
            ("groups", "`true` or `false`", false),
            ("names", "`true` or `false`", false),
        ],
    ),
    ("world", &[]),
    ("position", &[]),
    ("area", &[]),
    ("id", &[("registry", "a text", false)]),
    ("color", &[("bold", "`true` or `false`", false)]),
    ("checked", &[]),
];

/// The [markup](Shape::markup) with tags: `<gold>Welcome`.
pub const MINIMESSAGE: &str = "minimessage";
/// The [markup](Shape::markup) with codes: `&6Welcome`, `&#e6b04aWelcome`.
pub const LEGACY: &str = "legacy";

impl Shape {
    /// A kind by its name, for one this version has no function for.
    pub fn new(kind: impl Into<String>) -> Self {
        Self(BTreeMap::from([(KIND.to_owned(), Data::Text(kind.into()))]))
    }

    /// Says more about it.
    #[must_use]
    pub fn with(mut self, property: impl Into<String>, value: impl Into<Data>) -> Self {
        self.0.insert(property.into(), value.into());
        self
    }

    /// Names a simpler shape that every value of this one also fits, for sides that do not know
    /// this one.
    #[must_use]
    pub fn or_else(self, simpler: Self) -> Self {
        self.with(ELSE, simpler.into_data())
    }

    /// `true` or `false`.
    pub fn yes_no() -> Self {
        Self::new("yes-no")
    }

    /// A whole number between two others, both included.
    pub fn whole(from: i64, to: i64) -> Self {
        let whole = Self::new("whole");
        whole
            .with("from", Data::Int(from))
            .with("to", Data::Int(to))
    }

    /// A number between two others, both included.
    pub fn decimal(from: f64, to: f64) -> Self {
        Self::new("decimal").with("from", from).with("to", to)
    }

    /// Of a [`decimal`](Self::decimal): with at most so many digits behind the point.
    #[must_use]
    pub fn decimals(self, most: usize) -> Self {
        self.with(DECIMALS, count(most))
    }

    /// Of a [`text`](Self::text): with colours, written as [`MINIMESSAGE`] or [`LEGACY`] or another
    /// way with a name. A side that knows it can show what the text looks like.
    #[must_use]
    pub fn markup(self, markup: impl Into<String>) -> Self {
        self.with(MARKUP, markup.into())
    }

    /// A text with so many characters.
    pub fn text(least: usize, most: Option<usize>) -> Self {
        let text = Self::new("text");
        let text = if least > 0 {
            text.with("least", count(least))
        } else {
            text
        };
        text.at_most(most)
    }

    /// One of these words.
    pub fn word(words: impl IntoIterator<Item = Choice>) -> Self {
        let words = words.into_iter().map(Value::into_data).collect();
        Self::new("word").with("words", Data::List(words))
    }

    /// A list with at most so many values.
    pub fn list(of: Self, most: usize) -> Self {
        let list = Self::new("list").with("of", of.into_data());
        list.at_most(Some(most))
    }

    /// Fields with these names.
    pub fn record(fields: impl IntoIterator<Item = Part>) -> Self {
        let fields = fields.into_iter().map(Value::into_data).collect();
        Self::new("record").with("fields", Data::List(fields))
    }

    /// At most so many values with names a person chooses.
    pub fn map(of: Self, most: usize) -> Self {
        let map = Self::new("map").with("of", of.into_data());
        map.at_most(Some(most))
    }

    /// The UUID of a player.
    pub fn player() -> Self {
        Self::new("player")
    }

    /// Of a [`player`](Self::player): or a group of players, written `g:<name>`.
    #[must_use]
    pub fn or_groups(self) -> Self {
        self.with(GROUPS, true)
    }

    /// Of a [`player`](Self::player): or somebody only known by the name, written `n:<name>`.
    #[must_use]
    pub fn or_names(self) -> Self {
        self.with(NAMES, true)
    }

    /// The id of a world.
    pub fn world() -> Self {
        Self::new("world")
    }

    /// A place.
    pub fn position() -> Self {
        Self::new("position")
    }

    /// An area as text.
    pub fn area() -> Self {
        Self::new("area")
    }

    /// The id of something in the game, such as `block` or `item`, if it is known of what.
    pub fn id(registry: Option<&str>) -> Self {
        let id = Self::new("id");
        match registry {
            Some(registry) => id.with("registry", registry),
            None => id,
        }
    }

    /// A colour of the chat, with ` bold` behind it if that is allowed.
    pub fn color(bold: bool) -> Self {
        let color = Self::new("color");
        if bold {
            color.with("bold", true)
        } else {
            color
        }
    }

    /// Only the owner knows.
    pub fn checked() -> Self {
        Self::new("checked")
    }

    fn at_most(self, most: Option<usize>) -> Self {
        match most {
            Some(most) => self.with("most", count(most)),
            None => self,
        }
    }

    /// The shape of what a [`Value`] is, from its [schema](Value::schema). What a schema cannot say
    /// is [`checked`](Self::checked).
    pub fn of<T: Value>() -> Self {
        Self::of_schema(&T::field_schema())
    }

    pub(crate) fn of_schema(schema: &Data) -> Self {
        let number = |name: &str| match schema.field(name) {
            Some(Data::Int(number)) => Some(*number),
            _ => None,
        };
        let most = |name: &str| number(name).and_then(|most| usize::try_from(most).ok());
        let is =
            |name: &str, text: &str| matches!(schema.field(name), Some(Data::Text(t)) if t == text);
        if let Some(Data::List(words)) = schema.field("enum") {
            let word = |word: &Data| match word {
                Data::Text(word) => Some(Choice::new(word.clone())),
                _ => None,
            };
            return Self::word(words.iter().filter_map(word));
        }
        if is("type", "boolean") {
            Self::yes_no()
        } else if is("type", "integer") {
            let ends = (number("minimum"), number("maximum"));
            Self::whole(ends.0.unwrap_or(i64::MIN), ends.1.unwrap_or(i64::MAX))
        } else if is("type", "number") {
            Self::new("decimal")
        } else if is("format", "uuid") {
            Self::player()
        } else if is("type", "string") && !is("contentEncoding", "base64") {
            Self::text(most("minLength").unwrap_or(0), most("maxLength"))
        } else if let (true, Some(of)) = (is("type", "array"), schema.field("items")) {
            let list = Self::new("list").with("of", Self::of_schema(of).into_data());
            list.at_most(most("maxItems"))
        } else if let Some(Data::Fields(fields)) = schema.field("properties") {
            let needed = |name: &str| match schema.field("required") {
                Some(Data::List(all)) => all.iter().any(|one| *one == Data::from(name)),
                _ => false,
            };
            Self::record(fields.iter().map(|(name, schema)| {
                let mut part = Part::new(name.clone(), Self::of_schema(schema));
                part.default = schema.field("default").cloned();
                part.optional = !needed(name);
                part
            }))
        } else if let Some(of @ Data::Fields(_)) = schema.field("additionalProperties") {
            Self::new("map").with("of", Self::of_schema(of).into_data())
        } else {
            Self::new("any")
        }
    }

    /// Everything that was sent.
    pub const fn fields(&self) -> &BTreeMap<String, Data> {
        &self.0
    }

    fn whole_of(&self, name: &str) -> Option<i64> {
        match self.0.get(name) {
            Some(Data::Int(number)) => Some(*number),
            _ => None,
        }
    }

    fn count_of(&self, name: &str) -> Option<usize> {
        self.whole_of(name).and_then(|n| usize::try_from(n).ok())
    }

    fn inner(&self, name: &str) -> Self {
        let inner = self
            .0
            .get(name)
            .map(|data| Self::read(data, Unknown::Skipped));
        // Without it nothing is known of the values.
        inner.and_then(Result::ok).unwrap_or_else(|| Self::new(""))
    }

    /// The name of its kind.
    pub fn name(&self) -> &str {
        match self.0.get(KIND) {
            Some(Data::Text(kind)) => kind,
            _ => "",
        }
    }

    /// Its kind with what this version knows of it.
    pub fn kind(&self) -> Kind {
        let decimal = |name: &str| self.0.get(name).and_then(|data| data.to::<f64>().ok());
        let most = self.count_of("most");
        match self.name() {
            "yes-no" => Kind::YesNo,
            "whole" => Kind::Whole {
                from: self.whole_of("from").unwrap_or(i64::MIN),
                to: self.whole_of("to").unwrap_or(i64::MAX),
            },
            "decimal" => Kind::Decimal {
                from: decimal("from").unwrap_or(f64::MIN),
                to: decimal("to").unwrap_or(f64::MAX),
                decimals: self.count_of(DECIMALS),
            },
            "text" => Kind::Text {
                least: self.count_of("least").unwrap_or(0),
                most,
                markup: match self.0.get(MARKUP) {
                    Some(Data::Text(markup)) => Some(markup.clone()),
                    _ => None,
                },
            },
            "word" => Kind::Word {
                words: self.all("words"),
            },
            "list" => Kind::List {
                of: self.inner("of"),
                most,
            },
            "record" => Kind::Record {
                fields: self.all("fields"),
            },
            "map" => Kind::Map {
                of: self.inner("of"),
                most,
            },
            "player" => Kind::Player,
            "world" => Kind::World,
            "position" => Kind::Position,
            "area" => Kind::Area,
            "id" => Kind::Id,
            "color" => Kind::Color {
                bold: self.0.get("bold") == Some(&Data::Bool(true)),
            },
            "checked" => Kind::Checked,
            other => Kind::Other(other.to_owned()),
        }
    }

    /// The entries of a list that can be read.
    fn all<T: Value>(&self, name: &str) -> Vec<T> {
        let Some(Data::List(all)) = self.0.get(name) else {
            return Vec::new();
        };
        let read = |one| T::read(one, Unknown::Skipped).ok();
        all.iter().filter_map(read).collect()
    }

    /// This one, or the first behind `else` whose kind this version knows. `None`: the value can
    /// only be shown as it is, and is never part of a change.
    pub fn usable(&self) -> Option<Self> {
        let mut shape = self.clone();
        for _ in 0..MOST_LEVELS {
            if !matches!(shape.kind(), Kind::Other(_)) {
                return Some(shape);
            }
            shape = Self::read(shape.0.get(ELSE)?, Unknown::Skipped).ok()?;
        }
        None
    }

    /// Whether a value fits, as far as this version can tell. What it does not know it lets through:
    /// the owner checks as well.
    pub fn check(&self, value: &Data) -> Result<(), Wrong> {
        self.check_as(value, Unknown::Skipped)
    }

    /// The same for the owner of the value, who knows all there is: fields a record does not have
    /// are refused, too.
    pub fn check_own(&self, value: &Data) -> Result<(), Wrong> {
        self.check_as(value, Unknown::Refused)
    }

    fn check_as(&self, value: &Data, unknown: Unknown) -> Result<(), Wrong> {
        self.usable()
            .map_or(Ok(()), |shape| shape.check_kind(value, unknown))
    }

    fn check_kind(&self, value: &Data, unknown: Unknown) -> Result<(), Wrong> {
        let text = |wanted| crate::value::text(value, wanted);
        match self.kind() {
            Kind::YesNo => bool::read(value, Unknown::Skipped).map(drop),
            Kind::Whole { from, to } => {
                let number = i64::read(value, Unknown::Skipped)?;
                within((from..=to).contains(&number), &from, &to)
            }
            Kind::Decimal { from, to, decimals } => {
                let number = f64::read(value, Unknown::Skipped)?;
                within((from..=to).contains(&number), &from, &to)?;
                let Some(digits) = decimals else {
                    return Ok(());
                };
                // As it is written: 0.29 is not quite 29 hundredths.
                let text = number.to_string();
                let count = text.split_once('.').map_or(0, |(_, digits)| digits.len());
                fits(count, Some(digits), "common.panel.many-digits")
            }
            Kind::Text { least, most, .. } => {
                let count = text("a text")?.chars().count();
                if count < least {
                    let few = Message::new("common.panel.few-letters");
                    return Err(Wrong::said(few.arg(count).arg(least)));
                }
                fits(count, most, "common.panel.many-letters")
            }
            Kind::Word { words } => {
                let word = text("a word")?;
                if words.iter().any(|known| known.value == word) {
                    return Ok(());
                }
                let word = short(word);
                Err(Wrong::said(Message::new("common.panel.no-word").arg(word)))
            }
            Kind::List { of, most } => {
                let Data::List(all) = value else {
                    return Err(Wrong::other("a list", value));
                };
                fits(all.len(), most, "common.panel.many-values")?;
                let mut all = all.iter().enumerate();
                all.try_for_each(|(at, one)| {
                    of.check_as(one, unknown).map_err(|wrong| wrong.at(at))
                })
            }
            Kind::Record { fields } => {
                let Data::Fields(values) = value else {
                    return Err(Wrong::other("fields", value));
                };
                let is_known = |name: &str| fields.iter().any(|field| field.name == name);
                if unknown == Unknown::Refused
                    && let Some(name) = values.keys().find(|name| !is_known(name))
                {
                    return Err(Wrong::new("there is no such field").within(&short(name)));
                }
                fields.iter().try_for_each(|field| {
                    let checked = match values.get(&field.name) {
                        Some(value) => field.shape.check_as(value, unknown),
                        // The owner says what is missing in a part nobody else understands.
                        None if field.optional || field.shape.usable().is_none() => Ok(()),
                        None => Err(Wrong::said(Message::new("common.panel.missing"))),
                    };
                    checked.map_err(|wrong| wrong.within(&field.name))
                })
            }
            Kind::Map { of, most } => {
                let Data::Fields(values) = value else {
                    return Err(Wrong::other("fields", value));
                };
                fits(values.len(), most, "common.panel.many-entries")?;
                let mut values = values.iter();
                values.try_for_each(|(name, one)| {
                    of.check_as(one, unknown)
                        .map_err(|wrong| wrong.within(&short(name)))
                })
            }
            Kind::Player => {
                let is_named = |property: &str, sign: &str| {
                    let name = match value {
                        Data::Text(text) => text.strip_prefix(sign),
                        _ => None,
                    };
                    let has_name = name.is_some_and(|name| !name.trim().is_empty());
                    has_name && self.0.get(property) == Some(&Data::Bool(true))
                };
                if is_named(GROUPS, "g:") || is_named(NAMES, "n:") {
                    return Ok(());
                }
                soulshale_plugin::Uuid::read(value, Unknown::Skipped).map(drop)
            }
            Kind::Position => {
                let place = ["x", "y", "z"].map(|name| (name, value.field(name)));
                place.into_iter().try_for_each(|(name, one)| {
                    let one = one.ok_or_else(|| Wrong::said(Message::new("common.panel.missing")));
                    let one = one.and_then(|one| f64::read(one, Unknown::Skipped));
                    one.map(drop).map_err(|wrong| wrong.within(name))
                })?;
                for name in ["yaw", "pitch"] {
                    let turn = value
                        .field(name)
                        .map(|turn| f64::read(turn, Unknown::Skipped));
                    turn.transpose().map_err(|wrong| wrong.within(name))?;
                }
                let world = value.field("world");
                let world = world.map(|world| Self::world().check(world));
                world.transpose().map_err(|wrong| wrong.within("world"))?;
                Ok(())
            }
            Kind::World | Kind::Id => {
                let id = text("an id")?;
                let what = || Wrong::said(Message::new("common.panel.no-id").arg(short(id)));
                is_id(id).then_some(()).ok_or_else(what)
            }
            Kind::Area => crate::Shape::read(value, unknown).map(drop),
            Kind::Color { bold } => {
                let color = text("a colour")?;
                let bare = color.strip_suffix(" bold").filter(|_| bold);
                // Bold, and in the colour of the text around it.
                let is_color =
                    bare == Some("none") || bare.unwrap_or(color).parse::<Color>().is_ok();
                let what = || Wrong::said(Message::new("common.panel.no-color").arg(short(color)));
                is_color.then_some(()).ok_or_else(what)
            }
            Kind::Checked => text("a text").map(drop),
            Kind::Other(_) => Ok(()),
        }
    }

    /// Whether a new value still has all parts of the old one that this version does not know, as
    /// they were. A record may move, be copied or go; a new one lacks such a part only if that is
    /// allowed. If one goes and a new one comes at once, nobody could tell that from a loss, so
    /// these two have to be saved one after the other.
    ///
    /// Whoever passes on a change asks this first. A side in between that drops what it does not
    /// know is found here and not when the part is gone.
    pub fn check_kept(&self, old: Option<&Data>, new: &Data) -> Result<(), Wrong> {
        let old: Vec<_> = old.into_iter().collect();
        self.kept(&old, &old, &[(String::new(), new)])
    }

    /// `old` are the values the new ones can come from, `gone` those of them that have to be
    /// somewhere in the new ones, unless they were removed.
    fn kept(&self, old: &[&Data], gone: &[&Data], new: &[(String, &Data)]) -> Result<(), Wrong> {
        let Some(shape) = self.usable() else {
            let lost = new.iter().find(|(_, new)| !old.contains(new));
            return lost.map_or(Ok(()), |(place, _)| Err(lost_at(place)));
        };
        match shape.kind() {
            Kind::List { of, .. } => {
                let entries = |all: &[&'_ Data]| -> Vec<Data> {
                    all.iter().flat_map(|one| list(one)).cloned().collect()
                };
                let (old, gone) = (entries(old), entries(gone));
                let new = new.iter().flat_map(|(place, new)| {
                    let all = list(new).iter().enumerate();
                    all.map(move |(at, one)| (format!("{place}[{at}]"), one))
                });
                let new: Vec<_> = new.collect();
                of.kept(
                    &old.iter().collect::<Vec<_>>(),
                    &gone.iter().collect::<Vec<_>>(),
                    &new,
                )
            }
            Kind::Map { of, .. } => of.kept_by_name(old, gone, new),
            Kind::Record { fields } => kept_records(&fields, old, gone, new),
            _ => Ok(()),
        }
    }

    /// The entries of maps: under the same name it is the same one.
    fn kept_by_name(
        &self,
        old: &[&Data],
        gone: &[&Data],
        new: &[(String, &Data)],
    ) -> Result<(), Wrong> {
        let mut by_name: BTreeMap<&str, Vec<(String, &Data)>> = BTreeMap::new();
        for (place, new) in new {
            for (name, one) in fields(new).into_iter().flatten() {
                let one = (inside(place, &short(name)), one);
                by_name.entry(name).or_default().push(one);
            }
        }
        let named = |all: &[&'_ Data], name: &str| -> Vec<Data> {
            all.iter()
                .filter_map(|one| one.field(name))
                .cloned()
                .collect()
        };
        let mut others = Vec::new();
        for (name, new) in &by_name {
            let (old, gone) = (named(old, name), named(gone, name));
            if old.is_empty() {
                others.extend(new.iter().cloned());
            } else {
                self.kept(&refs(&old), &refs(&gone), new)?;
            }
        }
        // Under a new name it can be any of them.
        let entries = |all: &[&'_ Data], is_meant: &dyn Fn(&str) -> bool| -> Vec<Data> {
            let all = all.iter().filter_map(|one| fields(one)).flatten();
            all.filter(|(name, _)| is_meant(name))
                .map(|(_, one)| one.clone())
                .collect()
        };
        let old = entries(old, &|_| true);
        let gone = entries(gone, &|name| !by_name.contains_key(name));
        self.kept(&refs(&old), &refs(&gone), &others)
    }
}

fn refs(all: &[Data]) -> Vec<&Data> {
    all.iter().collect()
}

/// The place of a field within another place, as [`Wrong`] names them.
fn inside(place: &str, field: &str) -> String {
    let dot = if place.is_empty() { "" } else { "." };
    format!("{place}{dot}{field}")
}

fn kept_records(
    known: &[Part],
    old: &[&Data],
    gone: &[&Data],
    new: &[(String, &Data)],
) -> Result<(), Wrong> {
    let part = |name: &str| known.iter().find(|part| part.name == name);
    let is_strange = |name: &str| part(name).is_none_or(|part| part.shape.usable().is_none());
    // All strange parts of a record together, so that they come from the same one.
    let strange = |record: &Data| -> BTreeMap<String, Data> {
        let all = fields(record).into_iter().flatten();
        let all = all.filter(|(name, _)| is_strange(name));
        all.map(|(name, value)| (name.clone(), value.clone()))
            .collect()
    };
    let may_lack =
        |name: &str| part(name).is_some_and(|part| part.optional || part.default.is_some());
    let mut names = known.iter().filter(|part| is_strange(&part.name));
    let may_be_new = names.all(|part| may_lack(&part.name));

    let before: Vec<_> = old.iter().map(|old| strange(old)).collect();
    let gone_parts: Vec<_> = gone.iter().map(|gone| strange(gone)).collect();
    let now: Vec<_> = new.iter().map(|(_, new)| strange(new)).collect();
    for ((place, _), parts) in new.iter().zip(&now) {
        if !(before.contains(parts) || parts.is_empty() && may_be_new) {
            return Err(lost_at(place));
        }
    }
    let count = |all: &[BTreeMap<String, Data>], wanted: &BTreeMap<String, Data>| {
        all.iter().filter(|one| *one == wanted).count()
    };
    let none = BTreeMap::new();
    let mut parts = gone_parts.iter().filter(|parts| !parts.is_empty());
    let is_less = parts.any(|parts| count(&now, parts) < count(&gone_parts, parts));
    if is_less && count(&now, &none) > count(&gone_parts, &none) {
        let mut empty = new.iter().zip(&now).filter(|(_, parts)| parts.is_empty());
        return Err(lost_at(empty.next().map_or("", |((place, _), _)| place)));
    }
    let known = known.iter().filter(|part| !is_strange(&part.name));
    known.into_iter().try_for_each(|part| {
        let of = |all: &[&'_ Data]| -> Vec<Data> {
            all.iter()
                .filter_map(|one| one.field(&part.name))
                .cloned()
                .collect()
        };
        let new = new
            .iter()
            .filter_map(|(place, new)| Some((inside(place, &part.name), new.field(&part.name)?)));
        let new: Vec<_> = new.collect();
        part.shape.kept(&refs(&of(old)), &refs(&of(gone)), &new)
    })
}

fn list(data: &Data) -> &[Data] {
    match data {
        Data::List(all) => all,
        _ => &[],
    }
}

const fn fields(data: &Data) -> Option<&BTreeMap<String, Data>> {
    match data {
        Data::Fields(fields) => Some(fields),
        _ => None,
    }
}

fn lost_at(place: &str) -> Wrong {
    let wrong = Wrong::new("a part this version does not know has changed or is missing");
    if place.is_empty() {
        wrong
    } else {
        wrong.within(place)
    }
}

fn within(is: bool, from: &impl ToString, to: &impl ToString) -> Result<(), Wrong> {
    let what = || {
        let message = Message::new("common.panel.not-within").arg(from.to_string());
        Wrong::said(message.arg(to.to_string()))
    };
    is.then_some(()).ok_or_else(what)
}

/// Whether this can be the id of something in the game. Without a namespace it is one of `minecraft`.
fn is_id(text: &str) -> bool {
    let (space, name) = text.split_once(':').unwrap_or(("minecraft", text));
    let is_made_of = |text: &str, more: &[u8]| {
        let is_known = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || more.contains(&b);
        !text.is_empty() && text.bytes().all(is_known)
    };
    is_made_of(space, b"_-.") && is_made_of(name, b"_-./")
}

fn fits(count: usize, most: Option<usize>, key: &'static str) -> Result<(), Wrong> {
    match most {
        Some(most) if count > most => Err(Wrong::said(Message::new(key).arg(count).arg(most))),
        _ => Ok(()),
    }
}

fn count(count: usize) -> Data {
    Data::Int(i64::try_from(count).unwrap_or(i64::MAX))
}

impl Value for Shape {
    fn form() -> Form {
        Form::new("a shape")
    }

    fn into_data(self) -> Data {
        Data::Fields(self.0)
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        match data {
            Data::Fields(all) if matches!(all.get(KIND), Some(Data::Text(_))) => {
                Ok(Self(all.clone()))
            }
            Data::Fields(_) => Err(Wrong::said(Message::new("common.panel.missing")).within(KIND)),
            _ => Err(Wrong::new(format!("it is {}, not a shape", kind(data)))),
        }
    }

    fn size(&self) -> usize {
        self.clone().into_data().size()
    }
}
