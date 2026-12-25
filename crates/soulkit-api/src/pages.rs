//! Long lists in parts.

use std::ops::ControlFlow;

use soulshale_plugin::Error;
use soulshale_plugin::calls::Data;

use crate::record::Reader;
use crate::refused::Fault;
use crate::value::{Fields, Form, Unknown, Value, Wrong};

crate::record! {
    /// A part of a long list. The next part is asked for with `next` as `after`.
    struct Part {
        /// The entries.
        entries: Vec<Data>,
        /// Behind which entry the list goes on. Missing in the last part.
        next: Option<String>,
    }
}

/// How many bytes a part of a list has at most, half of what the server lets through.
const MOST_BYTES: usize = 512 * 1024;

/// A part of a long list, which the caller asks for with `after` and `count` in the request.
///
/// ```
/// use std::collections::BTreeMap;
/// use std::ops::Bound::{Excluded, Unbounded};
///
/// use soulkit_api::{Fault, Page};
///
/// let animals: BTreeMap<String, u32> =
///     (0..250).map(|n| (format!("animal-{n:03}"), n)).collect();
///
/// // In the plugin: what stands behind `after`, in an order that does not change.
/// let list = |after: Option<String>| {
///     let start = after.as_deref().map_or(Unbounded, Excluded);
///     let behind = animals.range::<str, _>((start, Unbounded));
///     let behind = behind.map(|(name, _)| name.clone());
///     Ok::<_, Fault>(Page::fill(behind, 100, String::clone))
/// };
/// assert_eq!(list(None)?.next.as_deref(), Some("animal-099"));
///
/// // In the other one.
/// assert_eq!(Page::all(list)?.len(), 250);
/// # Ok::<(), Fault>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Page<T> {
    /// The entries.
    pub entries: Vec<T>,
    /// Where to go on, as `after` of the next request; `None` at the end.
    pub next: Option<String>,
}

impl<T: Value> Page<T> {
    /// Takes at most `count` entries and 512 KiB, but at least one entry. `entries` begin behind the
    /// one the caller has named; `name` is how a caller names an entry to go on behind it.
    ///
    /// The entries need an order that stays the same while some come and go, and going on must not
    /// need the entry that was named: it may be gone.
    pub fn fill(
        entries: impl IntoIterator<Item = T>,
        count: usize,
        name: impl Fn(&T) -> String,
    ) -> Self {
        let (mut taken, mut bytes) = (Vec::new(), 0);
        let mut entries = entries.into_iter().peekable();
        while let Some(entry) = entries.next_if(|entry| {
            bytes += entry.size();
            taken.is_empty() || (taken.len() < count && bytes <= MOST_BYTES)
        }) {
            taken.push(entry);
        }
        let last = taken.last().filter(|_| entries.peek().is_some());
        Self {
            next: last.map(name),
            entries: taken,
        }
    }

    /// Asks for one part after another, until the end, and gives all entries.
    pub fn all(ask: impl Fn(Option<String>) -> Result<Self, Fault>) -> Result<Vec<T>, Fault> {
        let mut all = Vec::new();
        Self::each(ask, |entry| {
            all.push(entry);
            ControlFlow::Continue(())
        })?;
        Ok(all)
    }

    /// As [`all`](Self::all), but hands over the entries, until one is enough.
    pub fn each(
        ask: impl Fn(Option<String>) -> Result<Self, Fault>,
        mut take: impl FnMut(T) -> ControlFlow<()>,
    ) -> Result<(), Fault> {
        let mut after = None;
        loop {
            let page = ask(after.clone())?;
            for entry in page.entries {
                if take(entry).is_break() {
                    return Ok(());
                }
            }
            if page.next.is_none() {
                return Ok(());
            }
            if page.next == after {
                // It would never end.
                let what = "the other plugin gives the same part of a list again";
                return Err(Fault::Failed(Error::msg(what)));
            }
            after = page.next;
        }
    }
}

impl<T: Value> Fields for Page<T> {}

impl<T: Value> Value for Page<T> {
    fn form() -> Form {
        let mut form = Part::form();
        if let Some(entries) = form.fields.1.first_mut() {
            entries.form = Vec::<T>::form();
        }
        form
    }

    fn schema() -> Data {
        let mut schema = Part::schema();
        if let Data::Fields(words) = &mut schema
            && let Some(Data::Fields(fields)) = words.get_mut("properties")
        {
            fields.insert("entries".to_owned(), Vec::<T>::schema());
        }
        schema
    }

    fn into_data(self) -> Data {
        let entries = self.entries.into_iter().map(T::into_data).collect();
        let next = self.next;
        Part { entries, next }.into_data()
    }

    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong> {
        let reader = Reader::new(data, &["entries", "next"], unknown)?;
        Ok(Self {
            entries: reader.take("entries")?,
            next: reader.take("next")?,
        })
    }

    fn size(&self) -> usize {
        32 + self.entries.size() + self.next.size()
    }
}
