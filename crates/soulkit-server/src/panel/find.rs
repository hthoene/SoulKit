//! Which objects of a page are asked for.

use std::cmp::Ordering;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};
use std::sync::Arc;

use soulkit_api::panel::{List, Where};
use soulkit_api::{Fields, Reason, Refused};
use soulshale_plugin::calls::Data;

use super::step::{Rules, held};

/// What is asked for. [`find`](Self::find) does everything for a plugin that can go through its
/// objects; one with a store of its own reads [`list`](Self::list) and answers a [`Found`].
#[derive(Clone)]
pub struct Ask {
    /// The request. All paths in it exist.
    pub list: List,
    /// How many rows there are at most.
    pub most: usize,
    /// The paths the search looks into.
    pub(super) searched: Vec<String>,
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
    /// Picks, sorts and cuts. `all` are the objects with their names, in the order of the plugin.
    /// It goes through all of them each time, which takes about a millisecond for a thousand.
    pub fn find<O: Fields + Clone>(&self, all: impl IntoIterator<Item = (String, O)>) -> Found<O> {
        let List {
            r#where,
            sort,
            search,
            ..
        } = &self.list;
        let search = search
            .as_deref()
            .map(str::to_lowercase)
            .filter(|text| !text.is_empty());
        let mut found = Vec::new();
        for (name, object) in all {
            // Without a wish nothing is made of the object.
            if r#where.is_empty() && search.is_none() && sort.is_none() {
                found.push((Data::Null, name, object));
                continue;
            }
            let fields = held(object.clone());
            let holds = |one: &Where| holds(one, fields.get(&one.path));
            let has = |text: &str| {
                let value = |path: &String| fields.get(path).is_some_and(|value| has(value, text));
                name.to_lowercase().contains(text) || self.searched.iter().any(value)
            };
            if r#where.iter().all(holds) && search.as_deref().is_none_or(has) {
                let key = sort.as_ref().and_then(|sort| fields.get(&sort.path));
                found.push((key.cloned().unwrap_or(Data::Null), name, object));
            }
        }
        if let Some(sort) = sort {
            found.sort_by(|(one, ..), (other, ..)| {
                let order = compare(one, other);
                if sort.down { order.reverse() } else { order }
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
    let is = one
        .is
        .as_ref()
        .is_none_or(|all| value.is_some_and(|value| all.contains(value)));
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

/// Numbers by their size, texts by their letters, what is missing first.
fn compare(one: &Data, other: &Data) -> Ordering {
    match (one, other) {
        (Data::Text(one), Data::Text(other)) => one
            .to_lowercase()
            .cmp(&other.to_lowercase())
            .then_with(|| one.cmp(other)),
        (Data::Bool(one), Data::Bool(other)) => one.cmp(other),
        (Data::Null, Data::Null) => Ordering::Equal,
        (Data::Null, _) => Ordering::Less,
        (_, Data::Null) => Ordering::Greater,
        _ => match (number(one), number(other)) {
            (Some(one), Some(other)) => one.total_cmp(&other),
            _ => Ordering::Equal,
        },
    }
}
