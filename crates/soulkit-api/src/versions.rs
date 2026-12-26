//! Versions of values, so that two callers who change the same thing do not overwrite each other
//! unnoticed, and whether a change is on the disk.
//!
//! 1. Whoever reads a thing asks for the [versions](Versions) of its values as well.
//! 2. A change says of each value it has seen which version that was. If one is another by now,
//!    nothing changes, and the refusal [names each such value](Refused::conflicts).
//! 3. The answer to a change gives the new versions. With them one asks [whether they are on the
//!    disk](Stored), also after either plugin was loaded anew.
//!
//! The plugin makes versions of the content, with `version` of `soulkit-server`. So they need no
//! room, stay the same over a restart and see edits of a file by hand. Whoever changes a value and
//! back again gives it the version it had, which does no harm.

use std::collections::BTreeMap;
use std::fmt::{self, Display};

use soulshale_plugin::Uuid;
use soulshale_plugin::calls::Data;

use crate::record::short;
use crate::refused::{Reason, Refused};
use crate::value::{Form, Unknown, Value, Wrong};

/// How many letters a version has at most.
const MOST_LETTERS: usize = 64;

/// Which one of its contents a value has. Two are compared; only the plugin that has made one knows
/// more about it.
///
/// ```
/// use soulkit_api::{Unknown, Value, Version};
/// use soulshale_plugin::data;
///
/// let seen = Version::read(&data!("5891b5b522d5df086d0ff0b1"), Unknown::Refused)?;
/// assert_ne!(seen, Version::none());
/// assert_eq!(Version::none().as_str(), "none");
/// # Ok::<(), soulkit_api::Wrong>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(String);

/// The versions of the values of one thing, by their names, such as `flags.pvp`. What is not in it is
/// not there, which is the version `none`.
pub type Versions = BTreeMap<String, Version>;

impl Version {
    /// That of a value that is not there. It is the same in every plugin.
    pub fn none() -> Self {
        Self("none".to_owned())
    }

    /// That of a content whose checksum begins with these bytes.
    pub fn of_sum(sum: [u8; 12]) -> Self {
        let digit = |half: u8| char::from_digit(half.into(), 16).unwrap_or_default();
        let digits = sum.iter().flat_map(|byte| [byte >> 4, byte & 15]);
        Self(digits.map(digit).collect())
    }

    /// The text that is sent.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::str::FromStr for Version {
    type Err = Wrong;

    fn from_str(text: &str) -> Result<Self, Wrong> {
        if text.is_empty() || text.chars().nth(MOST_LETTERS).is_some() {
            let what = format!(
                "a version has 1 to {MOST_LETTERS} letters, not {}",
                short(text)
            );
            return Err(Wrong::new(what));
        }
        Ok(Self(text.to_owned()))
    }
}

impl Value for Version {
    fn form() -> Form {
        Form::new("a version as text")
    }

    fn into_data(self) -> Data {
        Data::Text(self.0)
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        crate::value::text(data, "a version")?.parse()
    }

    fn size(&self) -> usize {
        5 + self.0.len()
    }
}

crate::words! {
    /// What kind of somebody has changed something.
    pub enum Who {
        /// Another plugin, through the interface; `id` is that of the plugin.
        Plugin = "plugin",
        /// A player with a command or in a panel; `id` is their UUID.
        Player = "player",
        /// The console, a command block or a function.
        Console = "console",
        /// Somebody has edited the file, and it was read again.
        File = "file",
    }
}

crate::record! {
    /// Who has changed something.
    #[non_exhaustive]
    pub struct By {
        /// What kind of somebody.
        kind: Who,
        /// Which one.
        id: Option<String>,
    }
}

impl PartialEq for By {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.id == other.id
    }
}

impl Eq for By {}

impl By {
    /// The plugin with this id.
    pub fn plugin(id: impl Into<String>) -> Self {
        Self {
            kind: Who::Plugin,
            id: Some(id.into()),
        }
    }

    /// A player.
    pub fn player(player: Uuid) -> Self {
        Self {
            kind: Who::Player,
            id: Some(soulkit::uuid::write(player.to_u128())),
        }
    }

    /// The console, a command block or a function.
    pub const fn console() -> Self {
        Self {
            kind: Who::Console,
            id: None,
        }
    }

    /// Somebody who has edited the file.
    pub const fn file() -> Self {
        Self {
            kind: Who::File,
            id: None,
        }
    }
}

crate::record! {
    /// A value that is not as the caller has seen it.
    #[non_exhaustive]
    pub struct Conflict {
        /// Which change it is about, from 0 on, if the call has several.
        index: Option<u32>,
        /// The name of the value, as the caller has written it.
        field: String,
        /// What it is now. Missing if it is not there, and if it is too long for the answer.
        value: Option<Data>,
        /// Its version now, `none` if it is not there.
        version: Version,
        /// Who has changed it last, if that is known.
        by: Option<By>,
    }
}

impl Conflict {
    /// A value that is not there any more, until something else is said.
    pub fn new(field: impl Into<String>) -> Self {
        Self {
            index: None,
            field: field.into(),
            value: None,
            version: Version::none(),
            by: None,
        }
    }

    /// What it is now, with its version.
    #[must_use]
    pub fn now(self, value: Data, version: Version) -> Self {
        let value = Some(value);
        Self {
            value,
            version,
            ..self
        }
    }
}

/// So many bytes a refusal takes for values, and as many again for the names of further ones. The
/// server lets twice as much through.
const MOST_BYTES: usize = 256 * 1024;

/// The refusal of a change whose caller has seen other values.
///
/// ```
/// use soulkit_api::{By, Conflict, Conflicts, Reason, Version};
/// use soulshale_plugin::calls::Data;
///
/// let mut conflicts = Conflicts::default();
/// let now = Version::of_sum([7; 12]);
/// let mut one = Conflict::new("flags.pvp").now(Data::from("deny"), now);
/// one.by = Some(By::plugin("arena"));
/// conflicts.add(one);
/// let refused = conflicts.refused("somebody has changed the region meanwhile");
///
/// assert_eq!(refused.reason, Reason::Conflict);
/// assert_eq!(refused.get::<String>("field").as_deref(), Some("flags.pvp"));
/// assert_eq!(refused.conflicts()[0].by, Some(By::plugin("arena")));
/// ```
#[derive(Clone, Debug, Default)]
pub struct Conflicts {
    all: Vec<Conflict>,
    bytes: usize,
    left_out: u32,
}

impl Conflicts {
    /// One more. Beyond 256 KiB they come without their values, beyond 512 KiB they are only counted.
    pub fn add(&mut self, mut conflict: Conflict) {
        if self.bytes + conflict.size() > MOST_BYTES {
            conflict.value = None;
        }
        let bytes = self.bytes + conflict.size();
        if bytes > 2 * MOST_BYTES {
            self.left_out = self.left_out.saturating_add(1);
        } else {
            self.bytes = bytes;
            self.all.push(conflict);
        }
    }

    /// The answer: `conflict` with all of them in `conflicts`, `index` and `field` of the first one,
    /// and in `left-out` how many did not fit.
    pub fn refused(self, text: impl Into<String>) -> Refused {
        let mut refused = Refused::new(Reason::Conflict, text);
        if let Some(first) = self.all.first() {
            if let Some(index) = first.index {
                refused = refused.with("index", index);
            }
            refused = refused.with("field", first.field.clone());
        }
        if self.left_out > 0 {
            refused = refused.with("left-out", self.left_out);
        }
        refused.with(CONFLICTS, self.all)
    }
}

const CONFLICTS: &str = "conflicts";

impl Refused {
    /// The values that are not as the caller has seen them, if that is [why](Reason::Conflict).
    pub fn conflicts(&self) -> Vec<Conflict> {
        self.get(CONFLICTS).unwrap_or_default()
    }
}

crate::words! {
    /// Whether values are on the disk. Their versions say which values are meant.
    pub enum Stored {
        /// They are on the disk.
        Saved = "saved",
        /// They count and will be written in a moment.
        Waiting = "waiting",
        /// They count, but could not be written. It is tried again.
        Failed = "failed",
        /// They do not count any more: somebody has changed them since, or the server has crashed before
        /// they were written.
        Different = "different",
    }
}

impl Stored {
    /// From whether the values count now, whether the file has them, and whether the last attempt to
    /// write it has failed.
    pub const fn of(counts: bool, is_in_file: bool, has_failed: bool) -> Self {
        match (counts, is_in_file, has_failed) {
            (false, _, _) => Self::Different,
            (true, true, _) => Self::Saved,
            (true, false, true) => Self::Failed,
            (true, false, false) => Self::Waiting,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soulshale_plugin::data;

    #[test]
    fn versions_are_short_texts() {
        let read = |text: &str| Version::read(&data!(text), Unknown::Refused);
        assert_eq!(read("none"), Ok(Version::none()));
        assert_eq!(Version::of_sum([0x0f; 12]).as_str(), "0f".repeat(12));
        assert!(read(&"x".repeat(64)).is_ok());
        assert!(read(&"x".repeat(65)).is_err() && read("").is_err());
    }

    #[test]
    fn many_conflicts_still_fit_into_an_answer() {
        let mut conflicts = Conflicts::default();
        for index in 0..20_000 {
            let long = Data::Text("x".repeat(1000));
            let mut one = Conflict::new("flags.greeting").now(long, Version::of_sum([1; 12]));
            one.index = Some(index);
            conflicts.add(one);
        }
        let refused = conflicts.refused("changed");
        let named = refused.conflicts();
        assert!(named[0].value.is_some() && named.last().unwrap().value.is_none());
        assert_eq!(named.last().unwrap().version, Version::of_sum([1; 12]));
        let left_out: u32 = refused.get("left-out").unwrap();
        assert_eq!(named.len() + left_out as usize, 20_000);
        assert_eq!(refused.get::<u32>("index"), Some(0));
        assert!(refused.into_data().encode().unwrap().len() < 600 * 1024);
    }

    #[test]
    fn what_counts_can_be_asked_after_a_crash() {
        assert_eq!(Stored::of(true, true, true), Stored::Saved);
        assert_eq!(Stored::of(true, false, false), Stored::Waiting);
        assert_eq!(Stored::of(true, false, true), Stored::Failed);
        assert_eq!(Stored::of(false, true, false), Stored::Different);
    }
}
