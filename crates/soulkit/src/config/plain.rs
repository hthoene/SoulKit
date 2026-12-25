//! Values of a file for programs that know nothing of TOML.

use std::collections::BTreeMap;

use toml::de::DeValue;

use super::rule::{Value, bare_or_quoted, quoted};

/// A value as a program handles it, and as TOML.
///
/// ```
/// use soulkit::config::Plain;
///
/// let animals = Plain::read(r#"["lion", "ape"]"#);
/// let Some(Plain::List(all)) = &animals else { panic!() };
/// assert_eq!(all[0], Plain::Text("lion".to_owned()));
/// assert_eq!(animals.unwrap().write(), r#"["lion", "ape"]"#);
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Plain {
    /// `true` or `false`.
    Switch(bool),
    /// A whole number.
    Whole(i64),
    /// A number with a point.
    Decimal(f64),
    /// A text.
    Text(String),
    /// Several values.
    List(Vec<Self>),
    /// Values with names.
    Table(BTreeMap<String, Self>),
}

impl Plain {
    /// Reads a value written as TOML. `None` if it is none, or one there is nothing for here, such as
    /// a date.
    pub fn read(toml: &str) -> Option<Self> {
        Self::of(DeValue::parse(toml).ok()?.get_ref())
    }

    fn of(value: &DeValue<'_>) -> Option<Self> {
        let known = Value(value);
        Some(match value {
            DeValue::Boolean(is) => Self::Switch(*is),
            DeValue::Integer(_) => Self::Whole(known.as_whole()?),
            DeValue::Float(_) => Self::Decimal(known.as_decimal()?),
            DeValue::String(text) => Self::Text(text.to_string()),
            DeValue::Array(all) => {
                let all = all.iter().map(|one| Self::of(one.get_ref()));
                Self::List(all.collect::<Option<_>>()?)
            }
            DeValue::Table(all) => {
                let one = |(name, one): (&toml::Spanned<_>, &toml::Spanned<DeValue<'_>>)| {
                    let name: &std::borrow::Cow<'_, str> = name.get_ref();
                    Some((name.to_string(), Self::of(one.get_ref())?))
                };
                Self::Table(all.iter().map(one).collect::<Option<_>>()?)
            }
            DeValue::Datetime(_) => return None,
        })
    }

    /// The value as TOML, in one line.
    pub fn write(&self) -> String {
        match self {
            Self::Switch(is) => is.to_string(),
            Self::Whole(number) => number.to_string(),
            Self::Decimal(number) if number.is_nan() => "nan".to_owned(),
            Self::Decimal(number) => format!("{number:?}"),
            Self::Text(text) => quoted(text),
            Self::List(all) => {
                let all: Vec<_> = all.iter().map(Self::write).collect();
                format!("[{}]", all.join(", "))
            }
            Self::Table(all) if all.is_empty() => "{}".to_owned(),
            Self::Table(all) => {
                let one = |(name, one): (&String, &Self)| {
                    format!("{} = {}", bare_or_quoted(name), one.write())
                };
                let all: Vec<_> = all.iter().map(one).collect();
                format!("{{ {} }}", all.join(", "))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_go_both_ways() {
        for text in [
            "true",
            "-7",
            "0.5",
            "1e300",
            "\"a \\\"b\\\" \\u000A\\\\\"",
            "[]",
            "{}",
            "[[1, 2], [3]]",
            "{ \"a b\" = 1, c = { d = \"\" } }",
        ] {
            let value = Plain::read(text).unwrap();
            assert_eq!(Plain::read(&value.write()), Some(value.clone()), "{text}");
            if text != "1e300" {
                assert_eq!(value.write(), text);
            }
        }
        assert_eq!(Plain::read("0xff"), Some(Plain::Whole(255)));
        for none in ["", "1 2", "a = 1", "1\nb = 2", "2026-12-24", "nothing"] {
            assert_eq!(Plain::read(none), None, "{none}");
        }
    }

    #[test]
    fn a_text_can_never_say_more_than_itself() {
        let mean = "\"\nopen = false\n#\u{7f}\u{1b}'''\"\"\"";
        let text = Plain::Text(mean.to_owned());
        assert!(!text.write().contains('\n'));
        assert_eq!(Plain::read(&text.write()), Some(text));
        let named = Plain::Table(BTreeMap::from([(mean.to_owned(), Plain::Whole(1))]));
        assert_eq!(Plain::read(&named.write()), Some(named));
    }
}
