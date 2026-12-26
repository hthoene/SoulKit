//! A small file for each player, with data the plugin defines: for players in the game and for
//! those who are not. For one file of the whole plugin there is [`OneRecord`].
//!
//! Functions that touch files say so; they belong into the background. All others are for the
//! tick and never wait for a file. `soulkit-server` calls them when players come and leave, see
//! its module `players`; most plugins need only that and [`record!`](crate::record).
//!
//! ```
//! use serde::{Deserialize, Serialize};
//! use soulkit::records::Records;
//!
//! /// Which doors a player can open.
//! #[derive(Clone, Default, Serialize, Deserialize)]
//! #[serde(default)]
//! struct Doors {
//!     open: u32,
//! }
//! soulkit::record!(Doors);
//!
//! # let folder = soulkit::testing::folder("records-example");
//! let anna = 1;
//! let doors = Records::<Doors>::new(folder.join("doors"), |problem| eprintln!("{problem:?}"));
//! // She is not in the game, so the file is written at once and nothing stays in memory.
//! doors.change_any(anna, |doors| doors.open += 2)?;
//! assert_eq!(doors.count(), 0);
//!
//! doors.join(anna);
//! assert!(doors.get(anna).is_none()); // her file has not been read yet
//! doors.load(anna)?;
//! assert_eq!(doors.get(anna).unwrap().open, 2);
//! doors.change(anna, |doors| doors.open += 1);
//! doors.leave(anna);
//! while doors.save_next()? {}
//! assert_eq!(doors.count(), 0);
//! # Ok::<(), std::io::Error>(())
//! ```

mod one;
#[cfg(test)]
mod one_tests;
mod rest;
#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockWriteGuard};

pub use self::one::OneRecord;
pub use self::rest::Rest;
use crate::files::{self, Problem};
use crate::message::Message;
use crate::uuid;

/// Players who are not in the game and whose data is in memory, at most: those being read and
/// written, and those whose files cannot be written. Beyond it nobody else's is read.
const MOST_ABSENT: usize = 1024;

/// What a plugin keeps in a file, for each player or once. Without a file it is the default.
///
/// For a type with serde's `Serialize` and `Deserialize`, [`record!`](crate::record) writes this.
///
/// The text is JSON, as a rule an object with a field for each thing. Fields a later version of
/// the plugin has written stay in the file, also within objects; `read` has to accept them, as
/// serde does unless told otherwise, and to accept that a field is missing. Within lists only what
/// the plugin itself keeps stays, so things that may get more fields later are better kept by name.
/// If `read` refuses its own data together with such fields, they go: that happens to a field with
/// a new name whose old one is still accepted.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not say how it is saved",
    note = "derive serde's `Serialize` and `Deserialize` for it and write `soulkit::record!({Self});`"
)]
pub trait Record: Clone + Default + Send + Sync + 'static {
    /// Fields of the object that earlier versions have written and this one does not, such as
    /// after renaming one. All others `read` does not know count as those of a later version.
    const OLD: &'static [&'static str] = &[];

    /// Reads what [`write`](Self::write) has written; the error says why it cannot be read.
    fn read(json: &str) -> Result<Self, String>;

    /// The data as JSON.
    fn write(&self) -> Result<String, String>;
}

/// Makes a type with serde's `Serialize` and `Deserialize` a [`Record`](crate::records::Record).
///
/// The type has to accept that a field is missing, so `#[serde(default)]` belongs to it. Behind a
/// semicolon can stand `lines`, for a file that people read and edit, and then `old` with the
/// [fields of earlier versions](crate::records::Record::OLD).
///
/// ```
/// use serde::{Deserialize, Serialize};
/// use soulkit::records::Record;
///
/// #[derive(Clone, Default, Serialize, Deserialize)]
/// #[serde(default)]
/// struct Score {
///     best: u32,
/// }
/// soulkit::record!(Score);
///
/// #[derive(Clone, Default, Serialize, Deserialize)]
/// #[serde(default)]
/// struct Prices {
///     #[serde(alias = "wood")]
///     planks: u32,
/// }
/// soulkit::record!(Prices; lines old("wood"));
///
/// assert_eq!(Score { best: 6 }.write()?, r#"{"best":6}"#);
/// assert_eq!(Prices::read(r#"{"wood":3}"#)?.write()?, "{\n  \"planks\": 3\n}");
/// # Ok::<(), String>(())
/// ```
#[macro_export]
macro_rules! record {
    ($record:ty) => {
        $crate::record!(@ $record, to_string, []);
    };
    ($record:ty; lines $(old($($old:literal),+ $(,)?))?) => {
        $crate::record!(@ $record, to_string_pretty, [$($($old),+)?]);
    };
    ($record:ty; old($($old:literal),+ $(,)?)) => {
        $crate::record!(@ $record, to_string, [$($old),+]);
    };
    (@ $record:ty, $write:ident, [$($old:literal),*]) => {
        impl $crate::records::Record for $record {
            const OLD: &'static [&'static str] = &[$($old),*];

            fn read(
                json: &str,
            ) -> ::std::result::Result<Self, ::std::string::String> {
                $crate::__json::from_str(json).map_err(|error| ::std::string::ToString::to_string(&error))
            }

            fn write(&self) -> ::std::result::Result<::std::string::String, ::std::string::String> {
                $crate::__json::$write(self).map_err(|error| ::std::string::ToString::to_string(&error))
            }
        }
    };
}

/// The records of all players: in memory of those in the game, on disk of all.
pub struct Records<T> {
    folder: PathBuf,
    slots: RwLock<HashMap<u128, Arc<Slot<T>>>>,
    due: Mutex<Due>,
    report: Box<dyn Fn(Problem) + Send + Sync>,
}

/// Whose record has to be saved or forgotten.
#[derive(Default)]
struct Due {
    players: BTreeSet<u128>,
    /// Those that could not be written since the last round began, and the first reason.
    failed: BTreeSet<u128>,
    error: Option<io::Error>,
}

/// The place of one record. Locked in this order: the file, the map of all, the state,
/// what is due.
struct Slot<T> {
    player: u128,
    /// Held while the file is read or written, so that this happens in order. What it holds of
    /// a later version.
    file: Mutex<Option<Rest>>,
    state: Mutex<State<T>>,
}

struct State<T> {
    record: Arc<T>,
    stage: Stage,
    is_online: bool,
}

/// How a record relates to its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The file has not been read, or cannot be. Until then there is no record.
    Unread,
    /// Both are the same.
    Same,
    /// The record is newer.
    Changed,
    /// Saved and no longer among the others; whoever still holds it has to look again.
    Gone,
}

impl<T> Slot<T> {
    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn file(&self) -> MutexGuard<'_, Option<Rest>> {
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T: Record> Records<T> {
    /// No records yet; each has a file in `folder`, named after the UUID. `report` is told which
    /// files are damaged.
    pub fn new(folder: PathBuf, report: impl Fn(Problem) + Send + Sync + 'static) -> Self {
        Self {
            folder,
            slots: RwLock::default(),
            due: Mutex::default(),
            report: Box::new(report),
        }
    }

    /// The record of a player in the game as it is now; `None` for all others and until it is
    /// [loaded](Self::load).
    pub fn get(&self, player: u128) -> Option<Arc<T>> {
        let slot = self.slot(player)?;
        let state = slot.state();
        state.is_there().then(|| Arc::clone(&state.record))
    }

    /// Changes the record of a player in the game, to be [saved](Self::save_next) later; `None`
    /// if [`get`](Self::get) has none. `change` must neither call into
    /// the server nor ask for another record.
    pub fn change<R>(&self, player: u128, change: impl FnOnce(&mut T) -> R) -> Option<R> {
        let slot = self.slot(player)?;
        let mut state = slot.state();
        state
            .is_there()
            .then(|| self.edit(&mut state, player, change))
    }

    /// The record of any player, in the game or not. After an error, which names the file, it is
    /// not known. Touches files.
    pub fn get_any(&self, player: u128) -> io::Result<Arc<T>> {
        self.with_any(player, |state| Arc::clone(&state.record))
    }

    /// Changes the record of any player. For one who is not in the game it is written before this
    /// returns; if that fails, it stays in memory and [`is_due`](Self::is_due). After an error,
    /// which names the file, nothing has changed. `change` must neither call into
    /// the server nor ask for another record. Touches
    /// files.
    pub fn change_any<R>(&self, player: u128, change: impl FnOnce(&mut T) -> R) -> io::Result<R> {
        self.with_any(player, |state| self.edit(state, player, change))
    }

    /// A player comes: [`load`](Self::load) has to follow.
    pub fn join(&self, player: u128) {
        let mut slots = self.slots();
        // Who is among them is not gone, and nobody can go meanwhile.
        let slot = slots.entry(player).or_insert_with(|| Slot::new(player));
        slot.state().is_online = true;
    }

    /// Reads the file of a player who has come, unless they have left again or it has been read.
    /// A damaged file is put aside and the record is the default. After an error, which names the
    /// file, there is no record, so that the next attempt finds the file as it was. Touches files.
    pub fn load(&self, player: u128) -> io::Result<()> {
        match self.slot(player) {
            Some(slot) => self.read(&slot),
            None => Ok(()),
        }
    }

    /// Notes that a player has left; the record can be used until it is [saved](Self::save_next).
    pub fn leave(&self, player: u128) {
        if let Some(slot) = self.slot(player) {
            slot.state().is_online = false;
            self.due().players.insert(player);
        }
    }

    /// Notes that everybody has left, for the end of the plugin.
    pub fn leave_all(&self) {
        let players: Vec<u128> = self.slots().keys().copied().collect();
        for player in players {
            self.leave(player);
        }
    }

    /// Whether there is something for [`save_next`](Self::save_next).
    pub fn is_due(&self) -> bool {
        let due = self.due();
        !due.players.is_empty() || !due.failed.is_empty()
    }

    /// Writes one record that has changed, forgets it if its player has left, and answers whether
    /// there are more. What cannot be written does not hold up the others: the error comes at the
    /// end of the round, names the first file, and all that failed are due again. Touches files.
    pub fn save_next(&self) -> io::Result<bool> {
        let player = self.due().players.pop_first();
        if let Some(slot) = player.and_then(|player| self.slot(player))
            && let Err(error) = self.save(&slot)
        {
            let mut due = self.due();
            due.failed.insert(slot.player);
            due.error.get_or_insert(error);
        }
        let mut due = self.due();
        if !due.players.is_empty() {
            return Ok(true);
        }
        due.players = std::mem::take(&mut due.failed);
        due.error.take().map_or(Ok(false), Err)
    }

    /// How many records are in memory.
    pub fn count(&self) -> usize {
        self.slots
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    fn slot(&self, player: u128) -> Option<Arc<Slot<T>>> {
        let slots = self.slots.read().unwrap_or_else(PoisonError::into_inner);
        slots.get(&player).cloned()
    }

    fn slots(&self) -> RwLockWriteGuard<'_, HashMap<u128, Arc<Slot<T>>>> {
        self.slots.write().unwrap_or_else(PoisonError::into_inner)
    }

    fn due(&self) -> MutexGuard<'_, Due> {
        self.due.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn edit<R>(&self, state: &mut State<T>, player: u128, change: impl FnOnce(&mut T) -> R) -> R {
        if state.stage != Stage::Changed {
            state.stage = Stage::Changed;
            self.due().players.insert(player);
        }
        // Copies only if somebody still looks at the one before.
        change(Arc::make_mut(&mut state.record))
    }

    /// Reads the record if nobody has, uses it, and lets it go if its player is not in the game.
    fn with_any<R>(&self, player: u128, work: impl FnOnce(&mut State<T>) -> R) -> io::Result<R> {
        loop {
            let slot = self.slot_of_any(player)?;
            let read = self.read(&slot);
            let mut state = slot.state();
            if state.stage == Stage::Gone {
                // Saved and forgotten just now.
                continue;
            }
            let done = read.map(|()| work(&mut state));
            let is_absent = !state.is_online;
            drop(state);
            if is_absent && self.save(&slot).is_err() {
                // Whoever saves next says so, if it fails again.
                self.due().players.insert(player);
            }
            return done;
        }
    }

    fn slot_of_any(&self, player: u128) -> io::Result<Arc<Slot<T>>> {
        if let Some(slot) = self.slot(player) {
            return Ok(slot);
        }
        let mut slots = self.slots();
        if slots.len() >= MOST_ABSENT && !slots.contains_key(&player) {
            let absent = slots.values().filter(|slot| !slot.state().is_online);
            if absent.count() >= MOST_ABSENT {
                return Err(io::Error::other(format!(
                    "{}: too many other files wait to be written",
                    self.name(player)
                )));
            }
        }
        let slot = slots.entry(player).or_insert_with(|| Slot::new(player));
        Ok(Arc::clone(slot))
    }

    /// The file as an admin finds it.
    fn name(&self, player: u128) -> String {
        let folder = self.folder.file_name().unwrap_or_default();
        format!("{}/{}.json", folder.to_string_lossy(), uuid::write(player))
    }

    fn path(&self, player: u128) -> PathBuf {
        self.folder.join(format!("{}.json", uuid::write(player)))
    }

    /// Reads the file if that has not happened yet.
    fn read(&self, slot: &Slot<T>) -> io::Result<()> {
        let mut file = slot.file();
        if slot.state().stage != Stage::Unread {
            return Ok(());
        }
        let named = |error| name_file(&self.name(slot.player), &error);
        let (record, rest, problem) = self.open(slot.player).map_err(named)?;
        *file = rest;
        let mut state = slot.state();
        state.record = Arc::new(record);
        state.stage = Stage::Same;
        drop((state, file));
        if let Some(problem) = problem {
            (self.report)(problem);
        }
        Ok(())
    }

    /// What a file holds, what of it is from a later version, and what was wrong with it.
    fn open(&self, player: u128) -> io::Result<(T, Option<Rest>, Option<Problem>)> {
        let path = self.path(player);
        let content = match fs::read(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok((T::default(), None, None));
            }
            content => content?,
        };
        let text = str::from_utf8(&content).map_err(|error| error.to_string());
        let error = match text.and_then(rest::read::<T>) {
            Ok((record, rest, _)) => return Ok((record, rest, None)),
            Err(error) => error,
        };
        let aside = files::put_aside(&path)?;
        let aside = aside.file_name().unwrap_or_default().to_string_lossy();
        let what = Message::new("common.records.damaged")
            .arg(error)
            .arg(aside.into_owned());
        let problem = Problem::of(self.name(player), what);
        Ok((T::default(), None, Some(problem)))
    }

    /// Writes a record if it has changed, and forgets that of a player who has left.
    fn save(&self, slot: &Slot<T>) -> io::Result<()> {
        let file = slot.file();
        let changed = {
            let mut state = slot.state();
            let is_changed = state.stage == Stage::Changed;
            if is_changed {
                state.stage = Stage::Same;
            }
            is_changed.then(|| Arc::clone(&state.record))
        };
        if let Some(record) = changed {
            let json = record.write().and_then(|json| match &*file {
                Some(rest) => rest.add_to(&json),
                None => Ok(json),
            });
            let written = json
                .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
                .and_then(|json| files::write(&self.path(slot.player), json.as_bytes()));
            if let Err(error) = written {
                slot.state().stage = Stage::Changed;
                return Err(name_file(&self.name(slot.player), &error));
            }
        }
        let mut slots = self.slots();
        let mut state = slot.state();
        // It may have changed again, or the player is back.
        if !state.is_online && matches!(state.stage, Stage::Unread | Stage::Same) {
            state.stage = Stage::Gone;
            slots.remove(&slot.player);
            self.due().players.remove(&slot.player);
        }
        Ok(())
    }
}

impl<T> State<T> {
    fn is_there(&self) -> bool {
        matches!(self.stage, Stage::Same | Stage::Changed)
    }
}

impl<T: Record> Slot<T> {
    fn new(player: u128) -> Arc<Self> {
        Arc::new(Self {
            player,
            file: Mutex::default(),
            state: Mutex::new(State {
                record: Arc::default(),
                stage: Stage::Unread,
                is_online: false,
            }),
        })
    }
}

impl<T> fmt::Debug for Records<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Records")
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

fn name_file(name: &str, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{name}: {error}"))
}
