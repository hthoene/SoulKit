//! Which objects of a page are asked for.

use std::cell::OnceCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};
use std::sync::Arc;

use soulkit_api::panel::{List, Sequence, Where};
use soulkit_api::{Fields, Reason, Refused};
use soulshale_plugin::calls::Data;

use super::Asker;
use super::step::{Rules, held};

/// What is asked for. [`find`](Self::find) does everything for a plugin that can go through its
/// objects; one with a store of its own reads [`list`](Self::list) and answers a [`Found`].
#[derive(Clone)]
pub struct Ask {
    /// The request. All paths in it exist.
    pub list: List,
    /// How many rows there are at most.
    pub most: usize,
    /// Who asks, for a plugin that shows [not everybody](super::Objects::may_read) every object.
    pub who: Asker,
    /// The paths the search looks into.
    pub(super) searched: Vec<String>,
    /// The order people give to the objects.
    pub(super) order: Option<Sequence>,
    pub(super) rules: Arc<Rules>,
}

impl std::fmt::Debug for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Ask").field(&self.list).finish()
    }
}

/// Objects of a page.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Found<O> {
    /// Each with its name.
    pub objects: Vec<(String, O)>,
    /// Where the next answer goes on, if there are more: any text of 1 to 256 letters.
    pub next: Option<String>,
    /// How many there are in all, if that is known.
    pub total: Option<u64>,
}

impl<O> Found<O> {
    /// These and no more.
    pub const fn new(objects: Vec<(String, O)>) -> Self {
        Self {
            objects,
            next: None,
            total: None,
        }
    }
}

impl Ask {
    /// Picks, sorts and cuts. `all` are the objects with their names, in the order of the plugin. If
    /// the table has an [order](super::Table::order) and nobody asks for another one, they come in
    /// that: groups as the plugin has them, and within a group the lowest number first.
    /// It goes through all of them each time, which takes about a millisecond for a thousand; for
    /// more of them there is [`find_by`](Self::find_by).
    pub fn find<O: Fields + Clone>(&self, all: impl IntoIterator<Item = (String, O)>) -> Found<O> {
        let all = all
            .into_iter()
            .map(|(name, object)| (name, (object, OnceCell::new())));
        let found = self.find_by(all, |(object, fields), path| {
            let fields = fields.get_or_init(|| held(object.clone()));
            fields.get(path).cloned()
        });
        let objects = found.objects.into_iter();
        Found {
            objects: objects.map(|(name, (object, _))| (name, object)).collect(),
            next: found.next,
            total: found.total,
        }
    }

    /// The same for tens of thousands: `value` gives one value of an object, and is only asked for
    /// those that matter to the request. `T` is whatever finds the object again, such as a
    /// reference; only those that are found have to be made into objects, a hundred at most.
    pub fn find_by<T>(
        &self,
        all: impl IntoIterator<Item = (String, T)>,
        value: impl Fn(&T, &str) -> Option<Data>,
    ) -> Found<T> {
        self.find_with(all, &value, |name, object, text| {
            let value = |path: &String| value(object, path).is_some_and(|value| has(&value, text));
            name.to_lowercase().contains(text) || self.searched.iter().any(value)
        })
    }

    /// The same with a search of the plugin's own, such as for names that hold more than people
    /// look for: `is_meant` gets the name, the object and what was typed, in small letters.
    pub fn find_with<T>(
        &self,
        all: impl IntoIterator<Item = (String, T)>,
        value: impl Fn(&T, &str) -> Option<Data>,
        is_meant: impl Fn(&str, &T, &str) -> bool,
    ) -> Found<T> {
        let List {
            r#where,
            sort,
            search,
            ..
        } = &self.list;
        let search = search
            .as_deref()
            .map(|text| text.trim().to_lowercase())
            .filter(|text| !text.is_empty());
        let order = self.order.as_ref().filter(|_| sort.is_empty());
        let mut groups = HashMap::new();
        let mut found = Vec::new();
        for (name, object) in all {
            let holds = |one: &Where| holds(one, value(&object, &one.path).as_ref());
            let has = |text: &str| is_meant(&name, &object, text);
            if r#where.iter().all(holds) && search.as_deref().is_none_or(has) {
                let key = |path: &String| Key::of(value(&object, path));
                // Mostly there is one, which needs no memory of its own.
                let (first, more) = match (&**sort, order) {
                    ([first, more @ ..], _) => (
                        key(&first.path),
                        more.iter().map(|by| key(&by.path)).collect(),
                    ),
                    (
                        [],
                        Some(Sequence {
                            path, within: None, ..
                        }),
                    ) => (key(path), Vec::new()),
                    (
                        [],
                        Some(Sequence {
                            path,
                            within: Some(within),
                            ..
                        }),
                    ) => {
                        let group = value(&object, within);
                        let group = group.and_then(|group| group.encode().ok());
                        let next = groups.len();
                        let place = *groups.entry(group).or_insert(next);
                        (Key::Place(place), vec![key(path)])
                    }
                    ([], None) => (Key::None, Vec::new()),
                };
                found.push(((first, more), name, object));
            }
        }
        if !sort.is_empty() || order.is_some() {
            let is_down = |at: usize| sort.get(at).is_some_and(|by| by.down);
            found.sort_by(|((one, ones), ..), ((other, others), ..)| {
                let pairs = std::iter::once((one, other)).chain(ones.iter().zip(others));
                let mut orders = pairs.enumerate().map(|(at, (one, other))| {
                    let order = one.compare(other);
                    if is_down(at) { order.reverse() } else { order }
                });
                orders
                    .find(|order| order.is_ne())
                    .unwrap_or(Ordering::Equal)
            });
        }
        let names: Vec<_> = found.iter().map(|(_, name, _)| &**name).collect();
        let start = self
            .list
            .after
            .as_deref()
            .map_or(0, |after| start(after, &names));
        let start = start.saturating_add(self.list.skip.unwrap_or(0) as usize);
        let end = start.saturating_add(self.most);
        let next = names.get(end).and_then(|_| names.get(end - 1));
        let next = next.map(|last| format!("{end}-{:x}", mark(last)));
        let total = u64::try_from(names.len()).ok();
        let rows = found.into_iter().skip(start).take(self.most);
        Found {
            objects: rows.map(|(_, name, object)| (name, object)).collect(),
            next,
            total,
        }
    }

    /// Whether every path is there, and none of them is a secret, which could be guessed that way.
    pub(super) fn verify(&self) -> Result<(), Refused> {
        let of = self.list.r#where.iter().map(|one| &one.path);
        let of = of.chain(self.list.sort.iter().map(|sort| &sort.path));
        for path in of {
            let block = self.rules.fields.get(path);
            let block = block.ok_or_else(|| Refused::not_found(&format!("value {path}")))?;
            if block.is_secret() {
                return Err(Refused::new(Reason::Invalid, format!("{path} is secret")));
            }
        }
        Ok(())
    }
}

/// The row to go on with: behind the last one of the answer before, wherever that is by now.
fn start(after: &str, names: &[&str]) -> usize {
    let (end, last) = after.split_once('-').unwrap_or((after, ""));
    let (end, last) = (
        end.parse::<usize>().unwrap_or(0),
        u64::from_str_radix(last, 16).ok(),
    );
    let is_last = |name: &&str| Some(mark(name)) == last;
    let place = match end.checked_sub(1).and_then(|at| names.get(at)) {
        Some(name) if is_last(name) => return end,
        _ => names.iter().position(is_last),
    };
    // It is gone: then the one behind it stands in its place.
    place.map_or(end.saturating_sub(1), |place| place + 1)
}

/// Stands for a name, which can be longer than a place to go on may be.
fn mark(name: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    hasher.finish()
}

fn number(value: &Data) -> Option<f64> {
    value.to().ok()
}

fn holds(one: &Where, value: Option<&Data>) -> bool {
    // Of a list one of its entries is enough, such as a member.
    let is_one = |all: &Vec<Data>, value: &Data| match value {
        Data::List(entries) if entries.iter().any(|entry| all.contains(entry)) => true,
        value => all.contains(value),
    };
    let is = one
        .is
        .as_ref()
        .is_none_or(|all| value.is_some_and(|value| is_one(all, value)));
    let number = value.and_then(number);
    let from = one
        .from
        .is_none_or(|from| number.is_some_and(|number| number >= from));
    let to = one
        .to
        .is_none_or(|to| number.is_some_and(|number| number <= to));
    is && from && to
}

fn has(value: &Data, text: &str) -> bool {
    match value {
        Data::Text(value) => value.to_lowercase().contains(text),
        Data::List(all) => all.iter().any(|one| has(one, text)),
        _ => false,
    }
}

/// What a value is sorted by: what is missing first, texts by their letters.
enum Key {
    None,
    /// The place of its group.
    Place(usize),
    Bool(bool),
    Number(f64),
    /// In small letters, and as it is.
    Text(String, String),
    /// By the first entry, then by the next one.
    Many(Vec<Key>),
    Other,
}

impl Key {
    fn of(value: Option<Data>) -> Self {
        match value {
            None | Some(Data::Null) => Self::None,
            Some(Data::Bool(value)) => Self::Bool(value),
            Some(Data::Text(text)) => Self::Text(text.to_lowercase(), text),
            Some(Data::List(entries)) => Self::many(entries),
            Some(Data::Fields(fields)) => Self::many(fields.into_values()),
            Some(value) => number(&value).map_or(Self::Other, Self::Number),
        }
    }

    fn many(values: impl IntoIterator<Item = Data>) -> Self {
        let keys = values.into_iter().map(|value| Self::of(Some(value)));
        Self::Many(keys.collect())
    }

    fn compare(&self, other: &Self) -> Ordering {
        let kind = |key: &Self| match key {
            Self::None => 0,
            Self::Bool(_) => 1,
            Self::Number(_) => 2,
            Self::Text(..) => 3,
            Self::Many(_) => 4,
            Self::Other => 5,
            Self::Place(_) => 6,
        };
        match (self, other) {
            (Self::Place(one), Self::Place(other)) => one.cmp(other),
            (Self::Bool(one), Self::Bool(other)) => one.cmp(other),
            (Self::Number(one), Self::Number(other)) => one.total_cmp(other),
            (Self::Text(one, whole), Self::Text(other, other_whole)) => {
                one.cmp(other).then_with(|| whole.cmp(other_whole))
            }
            (Self::Many(ones), Self::Many(others)) => {
                let pairs = ones.iter().zip(others);
                let mut orders = pairs.map(|(one, other)| one.compare(other));
                let first = orders.find(|order| order.is_ne());
                first.unwrap_or_else(|| ones.len().cmp(&others.len()))
            }
            _ => kind(self).cmp(&kind(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use soulkit_api::sdk::data;

    use super::*;

    #[test]
    fn lists_are_sorted_by_their_entries() {
        let mut all = [
            data!(["b"]),
            data!(["a", "c"]),
            data!([]),
            data!(["B", 1]),
            data!(["a"]),
            Data::Null,
        ];
        all.sort_by(|one, other| Key::of(Some(one.clone())).compare(&Key::of(Some(other.clone()))));
        let sorted = [
            Data::Null,
            data!([]),
            data!(["a"]),
            data!(["a", "c"]),
            data!(["B", 1]),
            data!(["b"]),
        ];
        assert_eq!(all, sorted);
    }
}
