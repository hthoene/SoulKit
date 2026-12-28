//! What a field can hold, and how it goes from one plugin to another.

use std::collections::BTreeMap;
use std::fmt::{self, Display};

use soulkit::message::Message;
use soulkit::texts;
use soulshale_plugin::calls::Data;
use soulshale_plugin::{BlockPos, Error, ErrorCode, Result as SdkResult, Uuid, World, WorldHandle};

/// What happens to a field or word that this version does not know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unknown {
    /// It is a mistake. For requests: whoever leaves out a part of one does something else than was
    /// wanted.
    Refused,
    /// It is passed over. For answers and events, which may say more with each version.
    Skipped,
}

/// A value with a form both sides know.
///
/// There are numbers, texts, `bool`, lists, maps with names, `Option`, [`Bytes`], and from the SDK
/// `Uuid` and `BlockPos`. [`record!`](crate::record) and [`words!`](crate::words) make more.
pub trait Value: Sized {
    /// The form in words, for the page that describes an interface.
    fn form() -> Form;

    /// The form as a JSON Schema, for programs that read it, such as those behind
    /// [`tools`](crate::tools). Without one of its own a value counts as anything.
    fn schema() -> Data {
        schema([("description", Self::form().text.into())])
    }

    /// The value as it is sent.
    fn into_data(self) -> Data;

    /// The value that was sent.
    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong>;

    /// How many bytes it takes at most, about. For lists that must not become too long.
    fn size(&self) -> usize;

    /// What a missing field stands for, if it may be missing.
    #[doc(hidden)]
    fn missing() -> Option<Self> {
        None
    }

    /// What `null` stands for, if it may stand there.
    #[doc(hidden)]
    fn null() -> Option<Self> {
        None
    }

    /// The schema of a field that holds the value.
    #[doc(hidden)]
    fn field_schema() -> Data {
        Self::schema()
    }

    /// The value as a field; `None` leaves the field out.
    #[doc(hidden)]
    fn into_field(self) -> Option<Data> {
        Some(self.into_data())
    }
}

/// A value with named fields: what a [`Function`](crate::Function) takes and answers, and what an
/// [`Event`](crate::Event) says. Plugins in other languages can read nothing else there, and a field
/// can still be added later. [`record!`](crate::record) makes them.
pub trait Fields: Value {}

impl Fields for () {}

impl<T: Value> Fields for BTreeMap<String, T> {}

/// What is wrong with data that were sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    field: String,
    what: String,
    /// The same for whoever speaks another language.
    said: Option<Box<Message>>,
}

impl Wrong {
    /// Says what is wrong with a value, such as `it is no name`.
    pub fn new(what: impl Into<String>) -> Self {
        Self {
            field: String::new(),
            what: what.into(),
            said: None,
        }
    }

    /// The same with one of the library's own texts, which has translations.
    pub(crate) fn said(message: Message) -> Self {
        Self {
            field: String::new(),
            what: message.render(&|key| texts::own(key).map(str::to_owned)),
            said: Some(Box::new(message)),
        }
    }

    /// The whole sentence as a message, for whoever speaks another language. What has no translation
    /// is a text in English.
    pub fn message(&self) -> Message {
        let said = self.said.clone();
        let what = said.map_or_else(|| Message::text(&*self.what), |said| *said);
        if self.field.is_empty() {
            return what;
        }
        Message::new("common.panel.field")
            .arg(&*self.field)
            .arg(what)
    }

    /// Says in which field the value stands.
    #[must_use]
    pub fn within(mut self, field: &str) -> Self {
        let has_dot = !self.field.is_empty() && !self.field.starts_with('[');
        let dot = if has_dot { "." } else { "" };
        self.field = format!("{field}{dot}{}", self.field);
        self
    }

    /// Says at which place of a list the value stands.
    #[must_use]
    pub fn at(self, index: usize) -> Self {
        self.within(&format!("[{index}]"))
    }

    /// The field, such as `changes[3].area`; empty for the whole.
    pub fn field(&self) -> &str {
        &self.field
    }

    pub(crate) fn other(wanted: &str, data: &Data) -> Self {
        Self::new(format!("it is {}, not {wanted}", kind(data)))
    }
}

impl Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.field.is_empty() {
            write!(f, "the field {}: ", self.field)?;
        }
        f.write_str(&self.what)
    }
}

impl std::error::Error for Wrong {}

impl From<Wrong> for Error {
    fn from(wrong: Wrong) -> Self {
        Self::new(ErrorCode::InvalidArgument, wrong.to_string())
    }
}

/// How a value looks, for the page that describes an interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    /// In words: `a list of texts`.
    pub text: String,
    /// The words it can be, each with its meaning.
    pub words: &'static [(&'static str, &'static str)],
    /// The fields in it, and what stands before their names: `[].` within a list.
    pub fields: (String, Vec<Field>),
}

impl Form {
    /// A form without words and fields.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            words: &[],
            fields: (String::new(), Vec::new()),
        }
    }

    /// The form of many of this kind; `before` is what stands before the fields of each.
    fn many(self, text: &str, before: &str) -> Self {
        let (inner, fields) = self.fields;
        Self {
            text: format!("{text} {}", self.text),
            words: self.words,
            fields: (format!("{before}{inner}"), fields),
        }
    }
}

/// A field of a record, for the page that describes an interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// Its name.
    pub name: &'static str,
    /// What it says.
    pub about: &'static str,
    /// What it can hold.
    pub form: Form,
    /// What holds if it is missing: `None` if it must not be, an empty text if that means nothing.
    pub missing: Option<String>,
}

/// Bytes. A `Vec<u8>` would be a list of numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bytes(pub Vec<u8>);

/// The kind of some data, for a mistake.
pub(crate) const fn kind(data: &Data) -> &'static str {
    match data {
        Data::Null => "nothing",
        Data::Bool(_) => "true or false",
        Data::Int(_) => "a whole number",
        Data::Float(_) => "a number with a point",
        Data::Text(_) => "a text",
        Data::Bytes(_) => "bytes",
        Data::List(_) => "a list",
        Data::Fields(_) => "fields",
    }
}

/// Data for people, in one line and shortened: long lists and texts end with how much is missing.
#[derive(Clone, Copy, Debug)]
pub struct Shown<'a>(pub &'a Data);

impl Display for Shown<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const ENTRIES: usize = 8;
        const CHARS: usize = 64;
        match self.0 {
            Data::Null => f.write_str("null"),
            Data::Bool(value) => write!(f, "{value}"),
            Data::Int(value) => write!(f, "{value}"),
            Data::Float(value) => write!(f, "{value:?}"),
            Data::Text(text) => match text.char_indices().nth(CHARS) {
                Some((end, _)) => write!(f, "{:?}…", text.get(..end).unwrap_or_default()),
                None => write!(f, "{text:?}"),
            },
            Data::Bytes(bytes) => write!(f, "{} bytes", bytes.len()),
            Data::List(all) => {
                f.write_str("[")?;
                for (index, one) in all.iter().take(ENTRIES).enumerate() {
                    let comma = if index > 0 { ", " } else { "" };
                    write!(f, "{comma}{}", Shown(one))?;
                }
                if let Some(more) = all.len().checked_sub(ENTRIES + 1) {
                    write!(f, ", … {} more", more + 1)?;
                }
                f.write_str("]")
            }
            Data::Fields(all) => {
                f.write_str("{ ")?;
                for (name, value) in all.iter().take(2 * ENTRIES) {
                    write!(f, "{}: {}, ", name.escape_debug(), Shown(value))?;
                }
                if let Some(more) = all.len().checked_sub(2 * ENTRIES + 1) {
                    write!(f, "… {} more ", more + 1)?;
                }
                f.write_str("}")
            }
        }
    }
}

/// The keywords of a schema.
pub(crate) fn schema<const N: usize>(words: [(&str, Data); N]) -> Data {
    Data::Fields(words.map(|(name, value)| (name.to_owned(), value)).into())
}

/// The schema of values of a type JSON has a name for.
fn typed(name: &str) -> Data {
    schema([("type", name.into())])
}

/// The id of a world as fields hold it, `minecraft:overworld`.
pub fn world_id(world: WorldHandle) -> SdkResult<String> {
    World(world).dimension()
}

const NUMBER: usize = 9;
const HEAD: usize = 5;

macro_rules! whole {
    ($($type:ty)*) => {$(
        impl Value for $type {
            fn form() -> Form {
                Form::new("a whole number")
            }

            fn schema() -> Data {
                // Bounds beyond those of a number in JavaScript would only confuse.
                let bound = |value: i128| i32::try_from(value).ok().map(Data::from);
                let bounds = [
                    ("minimum", bound(Self::MIN.into())),
                    ("maximum", bound(Self::MAX.into())),
                ];
                let mut words = std::collections::BTreeMap::from([("type".to_owned(), "integer".into())]);
                for (name, bound) in bounds {
                    words.extend(bound.map(|bound| (name.to_owned(), bound)));
                }
                Data::Fields(words)
            }

            fn into_data(self) -> Data {
                // Only counts beyond all bounds do not fit.
                Data::Int(i64::try_from(self).unwrap_or(i64::MAX))
            }

            fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
                let Data::Int(value) = data else {
                    return Err(Wrong::other("a whole number", data));
                };
                Self::try_from(*value).map_err(|_| {
                    let (min, max) = (Self::MIN, Self::MAX);
                    Wrong::new(format!("{value} is not between {min} and {max}"))
                })
            }

            fn size(&self) -> usize {
                NUMBER
            }
        }
    )*};
}
#[allow(
    clippy::useless_conversion,
    clippy::unnecessary_fallible_conversions,
    reason = "one macro for all widths"
)]
mod wholes {
    use super::{Data, Form, NUMBER, Unknown, Value, Wrong};
    whole!(i8 i16 i32 i64 u8 u16 u32 u64);
}

impl Value for bool {
    fn form() -> Form {
        Form::new("`true` or `false`")
    }

    fn schema() -> Data {
        typed("boolean")
    }

    fn into_data(self) -> Data {
        Data::Bool(self)
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        match data {
            Data::Bool(value) => Ok(*value),
            _ => Err(Wrong::other("true or false", data)),
        }
    }

    fn size(&self) -> usize {
        1
    }
}

impl Value for f64 {
    fn form() -> Form {
        Form::new("a number")
    }

    fn schema() -> Data {
        typed("number")
    }

    fn into_data(self) -> Data {
        Data::Float(self)
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        // Other languages write 5.0 as 5, which the SDK allows.
        data.to().map_err(|_| Wrong::other("a number", data))
    }

    fn size(&self) -> usize {
        NUMBER
    }
}

impl Value for String {
    fn form() -> Form {
        Form::new("a text")
    }

    fn schema() -> Data {
        typed("string")
    }

    fn into_data(self) -> Data {
        Data::Text(self)
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        text(data, "a text").map(str::to_owned)
    }

    fn size(&self) -> usize {
        HEAD + self.len()
    }
}

/// The text some data are; `wanted` says what they should be otherwise.
pub(crate) fn text<'a>(data: &'a Data, wanted: &str) -> Result<&'a str, Wrong> {
    match data {
        Data::Text(text) => Ok(text),
        _ => Err(Wrong::other(wanted, data)),
    }
}

impl Value for Bytes {
    fn form() -> Form {
        Form::new("bytes")
    }

    fn schema() -> Data {
        // What `tools::json` makes of bytes.
        schema([
            ("type", "string".into()),
            ("contentEncoding", "base64".into()),
        ])
    }

    fn into_data(self) -> Data {
        Data::Bytes(self.0)
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        let bytes = data.as_bytes();
        let bytes = bytes.ok_or_else(|| Wrong::other("bytes", data))?;
        Ok(Self(bytes.to_vec()))
    }

    fn size(&self) -> usize {
        HEAD + self.0.len()
    }
}

impl Value for Uuid {
    fn form() -> Form {
        Form::new("a UUID as text")
    }

    fn schema() -> Data {
        schema([("type", "string".into()), ("format", "uuid".into())])
    }

    fn into_data(self) -> Data {
        self.into()
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        let uuid = data.to();
        uuid.map_err(|_| match data {
            Data::Text(_) => Wrong::new(format!("{} is no UUID", Shown(data))),
            _ => Wrong::other("a UUID", data),
        })
    }

    fn size(&self) -> usize {
        HEAD + 36
    }
}

impl Value for BlockPos {
    fn form() -> Form {
        Form::new("a block as `[x, y, z]`")
    }

    fn schema() -> Data {
        schema([
            ("type", "array".into()),
            ("items", typed("integer")),
            ("minItems", 3.into()),
            ("maxItems", 3.into()),
            ("description", "A block as [x, y, z].".into()),
        ])
    }

    fn into_data(self) -> Data {
        let all = [self.x, self.y, self.z];
        Data::List(all.map(|number| Data::Int(number.into())).to_vec())
    }

    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong> {
        let Data::List(all) = data else {
            return Err(Wrong::other("a block as [x, y, z]", data));
        };
        let [x, y, z] = all.as_slice() else {
            let count = all.len();
            return Err(Wrong::new(format!("a block has 3 numbers, not {count}")));
        };
        let read = |data| i32::read(data, unknown);
        let (x, y, z) = (read(x)?, read(y)?, read(z)?);
        Ok(Self { x, y, z })
    }

    fn size(&self) -> usize {
        1 + 3 * HEAD
    }
}

impl<T: Value> Value for Vec<T> {
    fn form() -> Form {
        T::form().many("a list, each", "[]")
    }

    fn schema() -> Data {
        schema([("type", "array".into()), ("items", T::schema())])
    }

    fn into_data(self) -> Data {
        Data::List(self.into_iter().map(T::into_data).collect())
    }

    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong> {
        let Data::List(all) = data else {
            return Err(Wrong::other("a list", data));
        };
        let read = |(index, one)| T::read(one, unknown).map_err(|wrong| wrong.at(index));
        all.iter().enumerate().map(read).collect()
    }

    fn size(&self) -> usize {
        HEAD + self.iter().map(T::size).sum::<usize>()
    }
}

impl<T: Value> Value for BTreeMap<String, T> {
    fn form() -> Form {
        T::form().many("fields with names of any kind, each", ".<name>")
    }

    fn schema() -> Data {
        schema([
            ("type", "object".into()),
            ("additionalProperties", T::schema()),
        ])
    }

    fn into_data(self) -> Data {
        let all = self.into_iter();
        Data::Fields(all.map(|(name, value)| (name, value.into_data())).collect())
    }

    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong> {
        let Data::Fields(all) = data else {
            return Err(Wrong::other("fields", data));
        };
        let read = |(name, one): (&String, _)| {
            let value = T::read(one, unknown).map_err(|wrong| wrong.within(name))?;
            Ok((name.clone(), value))
        };
        all.iter().map(read).collect()
    }

    fn size(&self) -> usize {
        let one = |(name, value): (&String, &T)| HEAD + name.len() + value.size();
        HEAD + self.iter().map(one).sum::<usize>()
    }
}

/// A schema that lets `null` through as well.
fn or_null(mut schema: Data) -> Data {
    if let Data::Fields(words) = &mut schema {
        if let Some(Data::Text(name)) = words.get("type") {
            let both = Data::List(vec![name.clone().into(), "null".into()]);
            words.insert("type".to_owned(), both);
        }
        if let Some(Data::List(all)) = words.get_mut("enum") {
            all.push(Data::Null);
        }
    }
    schema
}

/// Missing or `null`. In an `Option<Option<T>>` `null` is `Some(None)`, for changes where a missing
/// field leaves a value alone and `null` removes it.
impl<T: Value> Value for Option<T> {
    fn form() -> Form {
        T::form()
    }

    fn schema() -> Data {
        or_null(T::schema())
    }

    fn field_schema() -> Data {
        T::schema()
    }

    fn into_data(self) -> Data {
        self.map_or(Data::Null, T::into_data)
    }

    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong> {
        match data {
            Data::Null => Ok(T::null()),
            data => T::read(data, unknown).map(Some),
        }
    }

    fn size(&self) -> usize {
        self.as_ref().map_or(1, T::size)
    }

    fn missing() -> Option<Self> {
        Some(None)
    }

    fn null() -> Option<Self> {
        Some(None)
    }

    fn into_field(self) -> Option<Data> {
        self.map(T::into_data)
    }
}

/// Nothing: a request or an answer without fields.
impl Value for () {
    fn form() -> Form {
        Form::new("no fields")
    }

    fn schema() -> Data {
        crate::record::object([])
    }

    fn into_data(self) -> Data {
        Data::Fields(BTreeMap::new())
    }

    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong> {
        crate::record::Reader::new(data, &[], unknown).map(|_| ())
    }

    fn size(&self) -> usize {
        1
    }
}

/// Whatever the sender wants, unread.
impl Value for Data {
    fn form() -> Form {
        Form::new("anything")
    }

    fn schema() -> Data {
        schema([])
    }

    fn into_data(self) -> Data {
        self
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        Ok(data.clone())
    }

    fn size(&self) -> usize {
        match self {
            Self::Null | Self::Bool(_) => 1,
            Self::Int(_) | Self::Float(_) => NUMBER,
            Self::Text(text) => HEAD + text.len(),
            Self::Bytes(bytes) => HEAD + bytes.len(),
            Self::List(all) => HEAD + all.iter().map(Value::size).sum::<usize>(),
            Self::Fields(all) => {
                let one = |(name, value): (&String, &Self)| HEAD + name.len() + value.size();
                HEAD + all.iter().map(one).sum::<usize>()
            }
        }
    }
}
