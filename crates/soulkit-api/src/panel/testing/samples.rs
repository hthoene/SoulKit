//! Values that fit a shape and values that do not.

use std::collections::BTreeMap;

use soulshale_plugin::calls::Data;

use crate::panel::{Block, Kind, Shape};

/// Another value than this one that fits the shape. `None`: only the owner knows one.
pub fn other(shape: &Shape, now: Option<&Data>) -> Option<Data> {
    let differs = |all: Vec<Data>| all.into_iter().find(|one| Some(one) != now);
    match shape.usable()?.kind() {
        Kind::YesNo => differs(vec![true.into(), false.into()]),
        Kind::Whole { from, to } => {
            let near = match now {
                Some(Data::Int(now)) => vec![now.saturating_add(1), now.saturating_sub(1)],
                _ => Vec::new(),
            };
            let near = near.into_iter().filter(|one| (from..=to).contains(one));
            differs(near.chain([from, to]).map(Data::Int).collect())
        }
        Kind::Decimal { from, to, .. } => {
            // A whole one, so that no rule for the digits behind the point is hurt.
            let whole = [1.0, 2.0]
                .into_iter()
                .filter(|one| (from..=to).contains(one));
            differs(whole.chain([from, to]).map(Data::Float).collect())
        }
        Kind::Text { least, most, .. } => {
            let text = |letter: &str| {
                let length = 5.max(least).min(most.unwrap_or(usize::MAX));
                Data::Text(letter.repeat(length))
            };
            differs(vec![text("a"), text("b")])
        }
        Kind::Word { words } => differs(words.into_iter().map(|word| word.value.into()).collect()),
        Kind::Color { .. } => differs(vec!["red".into(), "#336699".into()]),
        Kind::Position => {
            let Some(Data::Fields(now)) = now else {
                return None;
            };
            let mut place = now.clone();
            let y = place.get("y").and_then(|y| y.to::<f64>().ok())?;
            place.insert("y".to_owned(), Data::Float(y + 1.0));
            Some(Data::Fields(place))
        }
        Kind::List { of, .. } => match now {
            Some(Data::List(all)) if !all.is_empty() => {
                Some(Data::List(all.iter().skip(1).cloned().collect()))
            }
            _ => Some(Data::List(vec![other(&of, None)?])),
        },
        Kind::Map { of, .. } => match now {
            Some(Data::Fields(all)) if !all.is_empty() => {
                let rest = all.iter().skip(1);
                Some(Data::Fields(
                    rest.map(|(name, one)| (name.clone(), one.clone()))
                        .collect(),
                ))
            }
            _ => {
                let one = ("trial".to_owned(), other(&of, None)?);
                Some(Data::Fields(BTreeMap::from([one])))
            }
        },
        Kind::Record { fields } => {
            let now = match now {
                Some(Data::Fields(now)) => now.clone(),
                _ => BTreeMap::new(),
            };
            if now.is_empty() {
                let mut new = BTreeMap::new();
                for part in fields.iter().filter(|part| !part.optional) {
                    let value = part.default.clone().or_else(|| other(&part.shape, None))?;
                    new.insert(part.name.clone(), value);
                }
                return Some(Data::Fields(new));
            }
            fields.iter().find_map(|part| {
                let value = other(&part.shape, now.get(&part.name))?;
                let mut new = now.clone();
                new.insert(part.name.clone(), value);
                Some(Data::Fields(new))
            })
        }
        _ => None,
    }
}

/// A value that surely does not fit. `None`: nobody here can tell.
pub fn wrong(block: &Block) -> Option<Data> {
    match block.shape()?.usable()?.kind() {
        Kind::Whole { to, .. } if to < i64::MAX => Some(Data::Int(to + 1)),
        Kind::List { .. } | Kind::Record { .. } | Kind::Map { .. } | Kind::Position => {
            Some(Data::Int(1))
        }
        _ => Some(Data::List(vec![Data::Null])),
    }
}
