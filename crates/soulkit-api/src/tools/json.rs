//! From JSON to the data plugins send each other, and back.

use serde_json::{Number, Value as Json};
use soulshale_plugin::calls::Data;

use crate::value::Wrong;

/// Data as JSON. Bytes become base64, and a number JSON does not have, such as infinity, `null`.
pub fn from_data(data: Data) -> Json {
    match data {
        Data::Null => Json::Null,
        Data::Bool(value) => Json::Bool(value),
        Data::Int(value) => Json::Number(value.into()),
        Data::Float(value) => Number::from_f64(value).map_or(Json::Null, Json::Number),
        Data::Text(text) => Json::String(text),
        Data::Bytes(bytes) => Json::String(base64(&bytes)),
        Data::List(all) => Json::Array(all.into_iter().map(from_data).collect()),
        Data::Fields(all) => {
            let all = all.into_iter();
            Json::Object(all.map(|(name, value)| (name, from_data(value))).collect())
        }
    }
}

/// JSON as data. Whole numbers beyond 64 bits with a sign are a mistake. That a text is meant as
/// bytes only a [`Schema`](super::Schema::check) knows.
pub fn to_data(json: Json) -> Result<Data, Wrong> {
    Ok(match json {
        Json::Null => Data::Null,
        Json::Bool(value) => Data::Bool(value),
        Json::Number(number) => match (number.as_i64(), number.as_f64()) {
            (Some(value), _) => Data::Int(value),
            (None, Some(value)) if number.is_f64() => Data::Float(value),
            _ => return Err(Wrong::new(format!("{number} is too large"))),
        },
        Json::String(text) => Data::Text(text),
        Json::Array(all) => {
            let one = |(index, one)| to_data(one).map_err(|wrong| wrong.at(index));
            Data::List(
                all.into_iter()
                    .enumerate()
                    .map(one)
                    .collect::<Result<_, _>>()?,
            )
        }
        Json::Object(all) => {
            let one = |(name, one): (String, _)| match to_data(one) {
                Ok(value) => Ok((name, value)),
                Err(wrong) => Err(wrong.within(&crate::record::short(&name))),
            };
            Data::Fields(all.into_iter().map(one).collect::<Result<_, _>>()?)
        }
    })
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Bytes as text, as RFC 4648 describes it.
fn base64(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let all = three
            .iter()
            .fold(0, |all, byte| all << 8 | u32::from(*byte));
        let all = all << (8 * (3 - three.len()));
        for place in 0..4 {
            let letter = LETTERS.get((all >> (18 - 6 * place) & 63) as usize);
            let letter = letter.filter(|_| place <= three.len());
            text.push(letter.map_or('=', |letter| char::from(*letter)));
        }
    }
    text
}

/// The bytes [`base64`] made a text of; the `=` at the end may be missing.
pub(super) fn unbase64(text: &str) -> Result<Vec<u8>, Wrong> {
    let wrong = || Wrong::new("it is no base64");
    let letters = text.trim_end_matches('=').as_bytes();
    let mut bytes = Vec::with_capacity(letters.len() / 4 * 3 + 2);
    for four in letters.chunks(4) {
        let mut all = 0_u32;
        for letter in four {
            let value = match letter {
                b'A'..=b'Z' => letter - b'A',
                b'a'..=b'z' => letter - b'a' + 26,
                b'0'..=b'9' => letter - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return Err(wrong()),
            };
            all = all << 6 | u32::from(value);
        }
        if four.len() == 1 {
            return Err(wrong());
        }
        let [_, three @ ..] = (all << (6 * (4 - four.len()))).to_be_bytes();
        bytes.extend(three.iter().take(four.len() - 1));
    }
    Ok(bytes)
}
