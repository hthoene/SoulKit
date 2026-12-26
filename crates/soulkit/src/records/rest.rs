//! What a later version of a plugin has written into a file and this one does not know.

use serde_json::{Map, Value};

use super::Record;

/// The unknown fields of a JSON object, for a plugin that keeps its data in files of its own.
/// [`Records`](super::Records) does this by itself.
///
/// ```
/// use soulkit::records::Rest;
///
/// let (file, known) = (r#"{"size":3,"color":"red"}"#, r#"{"size":3}"#);
/// let rest = Rest::of(file, known, &[])?.unwrap();
/// assert_eq!(rest.add_to(r#"{"size":4}"#)?, r#"{"color":"red","size":4}"#);
/// # Ok::<(), String>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Rest {
    fields: Map<String, Value>,
    /// Those within objects that are known.
    within: Vec<(String, Rest)>,
}

impl Rest {
    /// The fields of `file` that `known`, the same data as this version writes it, does not have,
    /// without the `old` ones of the outermost object.
    pub fn of(file: &str, known: &str, old: &[&str]) -> Result<Option<Self>, String> {
        if file == known {
            return Ok(None);
        }
        let (Value::Object(mut file), Value::Object(known)) = (parse(file)?, parse(known)?) else {
            return Ok(None);
        };
        file.retain(|key, _| !old.contains(&key.as_str()));
        Ok(Self::between(file, &known))
    }

    fn between(file: Map<String, Value>, known: &Map<String, Value>) -> Option<Self> {
        let (mut fields, mut within) = (Map::new(), Vec::new());
        for (key, value) in file {
            match (value, known.get(&key)) {
                (value, None) => {
                    fields.insert(key, value);
                }
                (Value::Object(value), Some(Value::Object(known))) => {
                    within.extend(Self::between(value, known).map(|rest| (key, rest)));
                }
                _ => {}
            }
        }
        let is_empty = fields.is_empty() && within.is_empty();
        (!is_empty).then_some(Self { fields, within })
    }

    /// The data as this version writes it, with these fields. Those of an object that is no longer
    /// there go with it. In lines if `known` is.
    pub fn add_to(&self, known: &str) -> Result<String, String> {
        let mut json = parse(known)?;
        if let Value::Object(known) = &mut json {
            self.add(known);
        }
        // In a text a line ends as `\n`, so one that ends here is between the values.
        if known.contains('\n') {
            return serde_json::to_string_pretty(&json).map_err(|error| error.to_string());
        }
        Ok(json.to_string())
    }

    fn add(&self, known: &mut Map<String, Value>) {
        for (key, value) in &self.fields {
            if !known.contains_key(key) {
                known.insert(key.clone(), value.clone());
            }
        }
        for (key, rest) in &self.within {
            if let Some(Value::Object(known)) = known.get_mut(key) {
                rest.add(known);
            }
        }
    }
}

/// Reads a record: what it is, what a later version has added, and the text this version makes of
/// it alone.
pub(super) fn read<T: Record>(file: &str) -> Result<(T, Option<Rest>, String), String> {
    let record = T::read(file)?;
    let json = record.write()?;
    let rest = Rest::of(file, &json, T::OLD)?;
    // Otherwise the file would count as damaged the next time.
    let rest = rest.filter(|rest| rest.add_to(&json).is_ok_and(|both| T::read(&both).is_ok()));
    Ok((record, rest, json))
}

fn parse(json: &str) -> Result<Value, String> {
    serde_json::from_str(json).map_err(|error| error.to_string())
}
