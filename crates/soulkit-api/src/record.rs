//! Requests, answers and events with named fields, and words.

use std::collections::BTreeMap;

use soulshale_plugin::calls::Data;

use crate::value::{Unknown, Value, Wrong, kind, schema};

/// Declares a request, an answer or an event: a structure whose fields are known by name.
///
/// ```
/// use soulkit_api::{Unknown, Value, record};
/// use soulshale_plugin::data;
///
/// record! {
///     /// What the zoo shall feed.
///     pub struct Feed {
///         /// Which animal.
///         animal: String,
///         /// Kilograms of meat. Missing: as much as it likes.
///         meat: Option<u32>,
///         /// How often a day.
///         times_a_day: u32 = 2,
///     }
/// }
///
/// let feed = Feed { animal: "lion".to_owned(), meat: None, times_a_day: 3 };
/// let sent = feed.clone().into_data();
/// assert_eq!(sent, data!({ "animal": "lion", "times-a-day": 3 }));
/// assert_eq!(Feed::read(&sent, Unknown::Refused)?.times_a_day, 3);
///
/// let wrong = Feed::read(&data!({ "animal": 5 }), Unknown::Refused).unwrap_err();
/// assert_eq!(wrong.to_string(), "the field animal: it is a whole number, not a text");
/// # Ok::<(), soulkit_api::Wrong>(())
/// ```
///
/// - A field is called like that of the structure, with hyphens. `r#do` is `do`.
/// - An `Option` may be missing, and so may a field with a default, whose type has to be `PartialEq`. A field that is `None` or has its
///   default is not sent, so that an older plugin that does not know it yet is not disturbed.
/// - The comments stand in the page that describes the interface.
/// - `#[non_exhaustive]` between the comment and the structure is for what other crates only read or
///   get from a function: then a new field is no breaking change for them.
/// - No field of an answer is called `refused`: that is how a [refusal](crate::Refused) is known.
#[macro_export]
macro_rules! record {
    ($(#[doc = $about:literal])* #[non_exhaustive] $vis:vis struct $($rest:tt)*) => {
        $crate::__record!([#[non_exhaustive]] $(#[doc = $about])* $vis struct $($rest)*);
    };
    ($(#[doc = $about:literal])* $vis:vis struct $($rest:tt)*) => {
        $crate::__record!([] $(#[doc = $about])* $vis struct $($rest)*);
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __record {
    ([$($more:tt)*] $(#[doc = $about:literal])* $vis:vis struct $name:ident {
        $($(#[doc = $doc:literal])* $field:ident: $type:ty $(= $default:expr)?),* $(,)?
    }) => {
        $(#[doc = $about])*
        #[derive(Clone, Debug)]
        $($more)*
        #[allow(clippy::struct_excessive_bools, reason = "each is a field of its own")]
        $vis struct $name { $($(#[doc = $doc])* pub $field: $type),* }

        impl $crate::Fields for $name {}

        impl $crate::Value for $name {
            fn form() -> $crate::Form {
                let mut form = $crate::Form::new("fields");
                form.fields.0.push('.');
                $(form.fields.1.push($crate::Field {
                    name: $crate::__name!($field),
                    about: concat!($($doc, "\n"),*),
                    form: <$type as $crate::Value>::form(),
                    missing: $crate::__field!(missing $type $(, $default)?),
                });)*
                form
            }

            fn schema() -> $crate::sdk::calls::Data {
                $crate::record::object([$((
                    $crate::__name!($field),
                    concat!($($doc, "\n"),*),
                    <$type as $crate::Value>::field_schema(),
                    $crate::__field!(default $type $(, $default)?),
                )),*])
            }

            fn into_data(self) -> $crate::sdk::calls::Data {
                #[allow(unused_mut, reason = "there are records without fields")]
                let mut fields = ::std::collections::BTreeMap::new();
                #[allow(clippy::float_cmp, reason = "any other number than the default is sent")]
                {
                    $($crate::__field!(put fields, $field, self.$field, $type $(, $default)?);)*
                }
                $crate::sdk::calls::Data::Fields(fields)
            }

            fn read(
                data: &$crate::sdk::calls::Data,
                unknown: $crate::Unknown,
            ) -> ::std::result::Result<Self, $crate::Wrong> {
                #[allow(unused_variables, reason = "there are records without fields")]
                let reader = $crate::record::Reader::new(data, &[$($crate::__name!($field)),*], unknown)?;
                ::std::result::Result::Ok(Self {
                    $($field: $crate::__field!(take reader, $field $(, $default)?)),*
                })
            }

            fn size(&self) -> usize {
                5 $(+ 5 + $crate::__name!($field).len() + $crate::Value::size(&self.$field))*
            }
        }
    };
}

/// One field of [`record!`].
#[doc(hidden)]
#[macro_export]
macro_rules! __field {
    (missing $type:ty) => {
        <$type as $crate::Value>::missing().map(|_| ::std::string::String::new())
    };
    (missing $type:ty, $default:expr) => {{
        let default: $type = $default;
        ::std::option::Option::Some($crate::Shown(&$crate::Value::into_data(default)).to_string())
    }};
    (default $type:ty) => {
        <$type as $crate::Value>::missing().map(|_| $crate::sdk::calls::Data::Null)
    };
    (default $type:ty, $default:expr) => {{
        let default: $type = $default;
        ::std::option::Option::Some($crate::Value::into_data(default))
    }};
    (put $fields:ident, $field:ident, $value:expr, $type:ty) => {
        if let ::std::option::Option::Some(data) = $crate::Value::into_field($value) {
            $fields.insert(::std::string::String::from($crate::__name!($field)), data);
        }
    };
    (put $fields:ident, $field:ident, $value:expr, $type:ty, $default:expr) => {{
        let default: $type = $default;
        if $value != default {
            $crate::__field!(put $fields, $field, $value, $type);
        }
    }};
    (take $reader:ident, $field:ident) => {
        $reader.take($crate::__name!($field))?
    };
    (take $reader:ident, $field:ident, $default:expr) => {
        $reader.take_or($crate::__name!($field), || $default)?
    };
}

/// The name of a field, made when the crate is built.
#[doc(hidden)]
#[macro_export]
macro_rules! __name {
    ($field:ident) => {{
        const FIELD: &str = stringify!($field);
        const NAME: [u8; $crate::record::name_len(FIELD)] = $crate::record::name(FIELD);
        const TEXT: &str = match ::std::str::from_utf8(&NAME) {
            Ok(name) => name,
            Err(_) => FIELD,
        };
        TEXT
    }};
}

const fn is_raw(field: &[u8]) -> bool {
    field.len() > 2 && field[0] == b'r' && field[1] == b'#'
}

#[doc(hidden)]
pub const fn name_len(field: &str) -> usize {
    let field = field.as_bytes();
    if is_raw(field) {
        field.len() - 2
    } else {
        field.len()
    }
}

#[doc(hidden)]
pub const fn name<const N: usize>(field: &str) -> [u8; N] {
    let field = field.as_bytes();
    let start = field.len() - N;
    let mut name = [0; N];
    let mut at = 0;
    while at < N {
        let letter = field[start + at];
        name[at] = if letter == b'_' { b'-' } else { letter };
        at += 1;
    }
    name
}

/// The schema of a record: of each field its name, what it says, its schema, and what holds if it is
/// missing: `None` if it must not be, `null` if that means nothing.
#[doc(hidden)]
pub fn object<const N: usize>(fields: [(&str, &str, Data, Option<Data>); N]) -> Data {
    let (mut properties, mut required) = (BTreeMap::new(), Vec::new());
    for (name, about, mut schema, missing) in fields {
        if let Data::Fields(words) = &mut schema {
            // What the value itself has to say stands behind it.
            let about = match words.get("description") {
                Some(Data::Text(more)) => in_one_line(&format!("{about} {more}")),
                _ => in_one_line(about),
            };
            if !about.is_empty() {
                words.insert("description".to_owned(), about.into());
            }
            if let Some(default) = missing.clone().filter(|default| *default != Data::Null) {
                words.insert("default".to_owned(), default);
            }
        }
        if missing.is_none() {
            required.push(Data::from(name));
        }
        properties.insert(name.to_owned(), schema);
    }
    let mut words = BTreeMap::from([
        ("type".to_owned(), "object".into()),
        ("properties".to_owned(), Data::Fields(properties)),
        ("additionalProperties".to_owned(), false.into()),
    ]);
    if !required.is_empty() {
        words.insert("required".to_owned(), Data::List(required));
    }
    Data::Fields(words)
}

/// The schema of words, each with its meaning.
#[doc(hidden)]
pub fn one_of(words: &[(&str, &str)]) -> Data {
    let meaning = |(word, about): &(&str, &str)| match in_one_line(about) {
        about if about.is_empty() => (*word).to_owned(),
        about => format!("{word}: {about}"),
    };
    let meanings: Vec<_> = words.iter().map(meaning).collect();
    let words = words.iter().map(|(word, _)| Data::from(*word)).collect();
    schema([
        ("type", "string".into()),
        ("enum", Data::List(words)),
        ("description", meanings.join(" ").into()),
    ])
}

fn in_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Takes the fields of a record out of what was sent. [`record!`](crate::record) uses it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Reader<'a> {
    fields: &'a BTreeMap<String, Data>,
    unknown: Unknown,
}

impl<'a> Reader<'a> {
    /// `known` are the fields there are.
    pub fn new(data: &'a Data, known: &[&str], unknown: Unknown) -> Result<Self, Wrong> {
        let Data::Fields(fields) = data else {
            return Err(Wrong::new(format!("it is {}, not fields", kind(data))));
        };
        if unknown == Unknown::Refused {
            let mut names = fields.keys();
            if let Some(name) = names.find(|name| !known.contains(&name.as_str())) {
                let known = if known.is_empty() {
                    "none".to_owned()
                } else {
                    known.join(", ")
                };
                let what = format!("this version does not know it; the fields are {known}");
                return Err(Wrong::new(what).within(&short(name)));
            }
        }
        Ok(Self { fields, unknown })
    }

    /// A field.
    pub fn take<T: Value>(&self, name: &str) -> Result<T, Wrong> {
        let value = match self.fields.get(name) {
            Some(data) => T::read(data, self.unknown),
            None => T::missing().ok_or_else(|| Wrong::new("it is missing")),
        };
        value.map_err(|wrong| wrong.within(name))
    }

    /// A field with a default.
    pub fn take_or<T: Value>(&self, name: &str, default: impl FnOnce() -> T) -> Result<T, Wrong> {
        if self.fields.contains_key(name) {
            self.take(name)
        } else {
            Ok(default())
        }
    }
}

/// A text of somebody else for a sentence of ours: not too long and in one line.
pub(crate) fn short(text: &str) -> String {
    let mut short: String = text.chars().take(64).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    short.escape_debug().to_string()
}

/// Declares words: what a field with a few possible values holds.
///
/// ```
/// use soulkit_api::{Unknown, Value, words};
/// use soulshale_plugin::data;
///
/// words! {
///     /// How a feeding ended.
///     pub enum Fed {
///         /// Everything is eaten.
///         Eaten = "eaten",
///         /// There is something left.
///         LeftOver = "left-over",
///     }
/// }
///
/// assert_eq!(Fed::read(&data!("left-over"), Unknown::Skipped), Ok(Fed::LeftOver));
/// // A later version of the plugin may have more words.
/// let new = Fed::read(&data!("stolen"), Unknown::Skipped).unwrap();
/// assert_eq!((new.word(), &new), ("stolen", &Fed::Other("stolen".to_owned())));
/// // In a request it is a mistake.
/// assert!(Fed::read(&data!("stolen"), Unknown::Refused).is_err());
/// ```
#[macro_export]
macro_rules! words {
    ($(#[doc = $about:literal])* $vis:vis enum $name:ident {
        $($(#[doc = $doc:literal])* $variant:ident = $word:literal),* $(,)?
    }) => {
        $(#[doc = $about])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        #[non_exhaustive]
        $vis enum $name {
            $($(#[doc = $doc])* $variant,)*
            /// A word this version does not know.
            Other(::std::string::String),
        }

        impl $name {
            /// The word as it is sent.
            pub fn word(&self) -> &str {
                match self {
                    $(Self::$variant => $word,)*
                    Self::Other(word) => word,
                }
            }
        }

        impl ::std::convert::From<&str> for $name {
            fn from(word: &str) -> Self {
                match word {
                    $($word => Self::$variant,)*
                    word => Self::Other(::std::string::String::from(word)),
                }
            }
        }

        impl $crate::Value for $name {
            fn form() -> $crate::Form {
                let mut form = $crate::Form::new("a word");
                form.words = &[$(($word, concat!($($doc, "\n"),*))),*];
                form
            }

            fn schema() -> $crate::sdk::calls::Data {
                $crate::record::one_of(&[$(($word, concat!($($doc, "\n"),*))),*])
            }

            fn into_data(self) -> $crate::sdk::calls::Data {
                match self {
                    Self::Other(word) => $crate::sdk::calls::Data::Text(word),
                    known => $crate::sdk::calls::Data::from(known.word()),
                }
            }

            fn read(
                data: &$crate::sdk::calls::Data,
                unknown: $crate::Unknown,
            ) -> ::std::result::Result<Self, $crate::Wrong> {
                let word = $crate::record::word(data, &[$($word),*], unknown)?;
                ::std::result::Result::Ok(Self::from(word))
            }

            fn size(&self) -> usize {
                5 + self.word().len()
            }
        }
    };
}

/// The word some data are.
#[doc(hidden)]
pub fn word<'a>(data: &'a Data, known: &[&str], unknown: Unknown) -> Result<&'a str, Wrong> {
    let word = crate::value::text(data, "a word")?;
    if unknown == Unknown::Refused && !known.contains(&word) {
        let (word, known) = (short(word), known.join(", "));
        let what = format!("this version does not know \"{word}\"; the words are {known}");
        return Err(Wrong::new(what));
    }
    Ok(word)
}
