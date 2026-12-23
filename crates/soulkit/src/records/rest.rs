//! What a later version of a plugin has written into a file and this one does not know.

use serde_json::{Map, Value};

/// The unknown fields of a JSON object.
#[derive(Debug, PartialEq)]
pub(super) struct Rest {
    fields: Map<String, Value>,
    /// Those within objects that are known.
    within: Vec<(String, Rest)>,
}

impl Rest {
    /// The fields of `file` that `known`, the same data as this version writes it, does not have,
    /// without the `old` ones of the outermost object.
    pub(super) fn of(file: &str, known: &str, old: &[&str]) -> Result<Option<Self>, String> {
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
    /// there go with it.
    pub(super) fn add_to(&self, known: &str) -> Result<String, String> {
        let mut json = parse(known)?;
        if let Value::Object(known) = &mut json {
            self.add(known);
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

fn parse(json: &str) -> Result<Value, String> {
    serde_json::from_str(json).map_err(|error| error.to_string())
}
