//! What a function takes and answers, as a JSON Schema.

use std::collections::BTreeMap;

use soulshale_plugin::calls::Data;

use super::json;
use crate::record::short;
use crate::value::{Fields, Form, Unknown, Value, Wrong, schema};

/// How deep a schema may be.
const MOST_DEPTH: usize = 16;

/// What the programs of some agents cannot read, or [`Schema::check`] does not look at although it
/// decides what is allowed.
const NOT_ALLOWED: &[&str] = &[
    "$ref",
    "$dynamicRef",
    "allOf",
    "anyOf",
    "oneOf",
    "not",
    "if",
    "patternProperties",
    "dependentSchemas",
    "dependentRequired",
    "propertyNames",
    "prefixItems",
    "contains",
    "const",
];

/// The types of JSON, and what they are called in a mistake.
const TYPES: &[(&str, &str)] = &[
    ("object", "fields"),
    ("array", "a list"),
    ("string", "a text"),
    ("integer", "a whole number"),
    ("number", "a number"),
    ("boolean", "true or false"),
    ("null", "nothing"),
];

/// The format of a field that names a world.
pub(super) const WORLD: &str = "world";

/// The name or id of a world in what a function takes. Whoever limits agents to some worlds knows such
/// fields by their [format](Schema::worlds) and looks at them before the call. So no field should
/// name a world in any other way, and one that may be missing should say in the answer which world it
/// was.
///
/// ```
/// use soulkit_api::{record, tools::{Schema, WorldName}};
///
/// record! {
///     /// What to light up.
///     pub struct Light {
///         /// Where.
///         world: WorldName,
///         /// How bright.
///         level: u8,
///     }
/// }
///
/// assert_eq!(Schema::of::<Light>().worlds().collect::<Vec<_>>(), ["world"]);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldName(pub String);

impl Value for WorldName {
    fn form() -> Form {
        Form::new("the name or id of a world")
    }

    fn schema() -> Data {
        schema([("type", "string".into()), ("format", WORLD.into())])
    }

    fn into_data(self) -> Data {
        self.0.into_data()
    }

    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong> {
        String::read(data, unknown).map(Self)
    }

    fn size(&self) -> usize {
        self.0.size()
    }
}

/// A JSON Schema of fields: the part of it that programs for agents have in common.
///
/// ```
/// use soulkit_api::{record, tools::{Schema, json}};
/// use serde_json::json;
///
/// record! {
///     /// What to feed.
///     pub struct Feed {
///         /// Which animal.
///         animal: String,
///         /// Kilograms of meat.
///         meat: f64 = 2.5,
///     }
/// }
///
/// let schema = Schema::of::<Feed>();
/// assert_eq!(json::from_data(schema.data().clone()), json!({
///     "type": "object",
///     "properties": {
///         "animal": { "type": "string", "description": "Which animal." },
///         "meat": { "type": "number", "description": "Kilograms of meat.", "default": 2.5 },
///     },
///     "required": ["animal"],
///     "additionalProperties": false,
/// }));
///
/// let feed = json::to_data(json!({ "animal": "lion", "meat": 3 }))?;
/// assert!(schema.check(&feed).is_ok());
/// let wrong = schema.check(&json::to_data(json!({ "animal": 5 }))?).unwrap_err();
/// assert_eq!(wrong.to_string(), "the field animal: it is a whole number, not a text");
/// # Ok::<(), soulkit_api::Wrong>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Schema(Data);

impl Schema {
    /// The schema of fields a plugin has described with [`record!`](crate::record).
    pub fn of<T: Fields>() -> Self {
        Self(T::schema())
    }

    /// Any fields.
    pub fn any() -> Self {
        Self(schema([("type", "object".into())]))
    }

    /// The schema itself.
    pub const fn data(&self) -> &Data {
        &self.0
    }

    /// The names of the fields.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        properties(&self.0)
            .into_iter()
            .flat_map(|all| all.keys().map(String::as_str))
    }

    /// The fields at the top that name a world, as a [`WorldName`] does.
    pub fn worlds(&self) -> impl Iterator<Item = &str> {
        let all = properties(&self.0).into_iter().flatten();
        let named = all.filter(|(_, field)| field.field("format") == Some(&Data::from(WORLD)));
        named.map(|(name, _)| name.as_str())
    }

    /// Whether [`check`](Self::check) and the programs of all agents understand it: fields at the
    /// top, no references, no choice between schemas, at most 16 levels.
    pub fn verify(&self) -> Result<(), Wrong> {
        if self.0.field("type") != Some(&Data::from("object")) {
            return Err(Wrong::new("it has to be an object").within("type"));
        }
        verify(&self.0, 0)
    }

    /// Checks fields and answers them as the function wants them: a whole number where one with a
    /// point is meant becomes one, and the other way round; base64 becomes bytes; `null` for a field
    /// that may be missing is left out. A field the schema does not have is a mistake, unless it
    /// allows others.
    pub fn check(&self, fields: &Data) -> Result<Data, Wrong> {
        fit(&self.0, fields)
    }
}

impl Value for Schema {
    fn form() -> Form {
        Form::new("a JSON Schema as fields")
    }

    fn schema() -> Data {
        Self::any().0
    }

    fn into_data(self) -> Data {
        self.0
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        match data {
            Data::Fields(_) => Ok(Self(data.clone())),
            _ => Err(Wrong::other("a JSON Schema", data)),
        }
    }

    fn size(&self) -> usize {
        self.0.size()
    }
}

fn properties(schema: &Data) -> Option<&BTreeMap<String, Data>> {
    match schema.field("properties") {
        Some(Data::Fields(all)) => Some(all),
        _ => None,
    }
}

/// The names of the types a value may have; none if it may have any.
fn types(schema: &Data) -> Vec<&str> {
    match schema.field("type") {
        Some(Data::Text(one)) => vec![one],
        Some(Data::List(all)) => all.iter().filter_map(text).collect(),
        _ => Vec::new(),
    }
}

fn text(data: &Data) -> Option<&str> {
    match data {
        Data::Text(text) => Some(text),
        _ => None,
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "bounds beyond 2^53 are not exact in JSON either"
)]
fn number(data: &Data) -> Option<f64> {
    match data {
        Data::Int(value) => Some(*value as f64),
        Data::Float(value) => Some(*value),
        _ => None,
    }
}

fn verify(schema: &Data, depth: usize) -> Result<(), Wrong> {
    let Data::Fields(words) = schema else {
        return Err(Wrong::other("a JSON Schema", schema));
    };
    if depth == MOST_DEPTH {
        return Err(Wrong::new(format!("it has more than {MOST_DEPTH} levels")));
    }
    for (word, value) in words {
        if NOT_ALLOWED.contains(&word.as_str()) {
            let what = "the programs of some agents cannot read this";
            return Err(Wrong::new(what).within(word));
        }
        verify_word(schema, (word, value), depth).map_err(|wrong| wrong.within(word))?;
    }
    Ok(())
}

fn verify_word(schema: &Data, (word, value): (&str, &Data), depth: usize) -> Result<(), Wrong> {
    match word {
        "type" => {
            let known = |one: &str| TYPES.iter().any(|(name, _)| *name == one);
            let is_type = match value {
                Data::Text(one) => known(one),
                Data::List(all) => {
                    !all.is_empty() && all.iter().all(|t| text(t).is_some_and(known))
                }
                _ => false,
            };
            is_type
                .then_some(())
                .ok_or_else(|| Wrong::new("there is no such type"))
        }
        "properties" => {
            let Data::Fields(all) = value else {
                return Err(Wrong::other("fields", value));
            };
            all.iter().try_for_each(|(name, one)| {
                let is_name = (1..=64).contains(&name.len())
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
                let checked = if is_name {
                    verify(one, depth + 1)
                } else {
                    Err(Wrong::new(
                        "a name has 1 to 64 letters, digits, dots, - and _",
                    ))
                };
                checked.map_err(|wrong| wrong.within(&short(name)))
            })
        }
        "required" => {
            let known = properties(schema);
            let is_known = |one: &Data| {
                text(one).is_some_and(|name| known.is_some_and(|all| all.contains_key(name)))
            };
            match value {
                Data::List(all) if all.iter().all(is_known) => Ok(()),
                _ => Err(Wrong::new("it has to be a list of names from properties")),
            }
        }
        "items" => verify(value, depth + 1),
        "additionalProperties" => match value {
            Data::Bool(_) => Ok(()),
            _ => verify(value, depth + 1),
        },
        "enum" => match value {
            Data::List(all) if !all.is_empty() => Ok(()),
            _ => Err(Wrong::new("it has to be a list with something in it")),
        },
        "minimum" | "maximum" | "minItems" | "maxItems" | "minLength" | "maxLength" => {
            let is_number = number(value).is_some();
            is_number
                .then_some(())
                .ok_or_else(|| Wrong::other("a number", value))
        }
        "contentEncoding" if text(value) != Some("base64") => {
            Err(Wrong::new("only base64 is known"))
        }
        _ => Ok(()),
    }
}

fn fit(schema: &Data, data: &Data) -> Result<Data, Wrong> {
    let types = types(schema);
    let is = |name: &str| types.is_empty() || types.contains(&name);
    let mismatch = || {
        let names = TYPES.iter().filter(|(name, _)| types.contains(name));
        let wanted: Vec<_> = names.map(|(_, wanted)| *wanted).collect();
        Err(Wrong::other(&wanted.join(" or "), data))
    };
    let bounded = |value: f64, words: [&str; 2], unit: &str| within(schema, value, words, unit);
    let is_base64 = schema.field("contentEncoding").is_some();
    let fitting = match data {
        Data::Null if is("null") => Data::Null,
        Data::Bool(value) if is("boolean") => Data::Bool(*value),
        Data::Int(_) | Data::Float(_) if is("number") || is("integer") => {
            let fitting = match (whole(data), is("integer"), is("number")) {
                // Where both are allowed, or anything, it stays as it is.
                (_, true, true) => data.clone(),
                (Some(value), true, _) => Data::Int(value),
                (_, _, true) => Data::Float(number(data).unwrap_or_default()),
                _ => return mismatch(),
            };
            bounded(number(data).unwrap_or_default(), ["minimum", "maximum"], "")?;
            fitting
        }
        Data::Text(text) if is("string") && is_base64 => Data::Bytes(json::unbase64(text)?),
        Data::Text(text) if is("string") => {
            bounded(
                count(text.chars().count()),
                ["minLength", "maxLength"],
                " letters",
            )?;
            data.clone()
        }
        Data::Bytes(_) if types.is_empty() || is_base64 => data.clone(),
        Data::List(all) if is("array") => {
            bounded(count(all.len()), ["minItems", "maxItems"], " entries")?;
            let one = |(index, one)| match schema.field("items") {
                Some(items) => fit(items, one).map_err(|wrong| wrong.at(index)),
                None => Ok(one.clone()),
            };
            Data::List(all.iter().enumerate().map(one).collect::<Result<_, _>>()?)
        }
        Data::Fields(all) if is("object") => fit_fields(schema, all)?,
        _ => return mismatch(),
    };
    match schema.field("enum") {
        Some(Data::List(all)) if !all.contains(&fitting) => {
            let all: Vec<_> = all
                .iter()
                .map(|one| crate::Shown(one).to_string())
                .collect();
            let (value, all) = (crate::Shown(data), all.join(", "));
            Err(Wrong::new(format!("it is {value}, not one of {all}")))
        }
        _ => Ok(fitting),
    }
}

fn fit_fields(schema: &Data, all: &BTreeMap<String, Data>) -> Result<Data, Wrong> {
    let properties = properties(schema);
    let others = schema.field("additionalProperties");
    let required = match schema.field("required") {
        Some(Data::List(required)) => required.as_slice(),
        _ => &[],
    };
    let is_required = |name: &str| required.iter().any(|one| text(one) == Some(name));
    let mut fitting = BTreeMap::new();
    for (name, value) in all {
        let value = match (properties.and_then(|known| known.get(name)), others) {
            (Some(schema), _) => {
                let may_be_null = types(schema).is_empty() || types(schema).contains(&"null");
                if *value == Data::Null && !may_be_null && !is_required(name) {
                    continue;
                }
                fit(schema, value)
            }
            (None, Some(others @ Data::Fields(_))) => fit(others, value),
            (None, Some(Data::Bool(true))) => Ok(value.clone()),
            // Nothing is said about any field.
            (None, None) if properties.is_none() => Ok(value.clone()),
            _ => {
                let names = properties.into_iter().flat_map(BTreeMap::keys);
                let names: Vec<_> = names.map(String::as_str).collect();
                let known = if names.is_empty() {
                    "none".to_owned()
                } else {
                    names.join(", ")
                };
                Err(Wrong::new(format!(
                    "it does not exist; the fields are {known}"
                )))
            }
        };
        fitting.insert(
            name.clone(),
            value.map_err(|wrong| wrong.within(&short(name)))?,
        );
    }
    let missing = required
        .iter()
        .filter_map(text)
        .find(|name| !fitting.contains_key(*name));
    match missing {
        Some(name) => Err(Wrong::new("it is missing").within(name)),
        None => Ok(Data::Fields(fitting)),
    }
}

/// The whole number some data are, also if they were written with a point.
fn whole(data: &Data) -> Option<i64> {
    match data {
        Data::Int(value) => Some(*value),
        // Beyond this a number with a point no longer holds each whole one.
        Data::Float(value) if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 =>
        {
            #[allow(clippy::cast_possible_truncation, reason = "whole and in the bounds")]
            Some(*value as i64)
        }
        _ => None,
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "lengths of what fits into a call"
)]
const fn count(length: usize) -> f64 {
    length as f64
}

fn within(schema: &Data, value: f64, words: [&str; 2], unit: &str) -> Result<(), Wrong> {
    let [least, most] = words.map(|word| schema.field(word).and_then(number));
    if let Some(least) = least.filter(|least| value < *least) {
        return Err(Wrong::new(format!("{value}{unit} is less than {least}")));
    }
    if let Some(most) = most.filter(|most| value > *most) {
        return Err(Wrong::new(format!("{value}{unit} is more than {most}")));
    }
    Ok(())
}
