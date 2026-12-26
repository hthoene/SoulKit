//! One small file with data of the whole plugin.

use std::fmt;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::rest::{self, Rest};
use super::{Record, name_file};
use crate::files::{self, Kept, Problem, mark};
use crate::message::{Message, Tone};

/// One record of the whole plugin, such as all warps: in memory, and in a file that a crash,
/// damage and somebody's edits do no harm to. `PluginData` of `soulkit-server` saves it by itself;
/// this is the part without a server, for tests and for whoever changes it only with
/// [`change_now`](Self::change_now).
///
/// ```
/// use soulkit::records::{OneRecord, Record};
///
/// /// How many visitors there were.
/// #[derive(Clone, Default)]
/// struct Visitors(u32);
///
/// // Most plugins derive this with serde: `serde_json::from_str` and `to_string_pretty`.
/// impl Record for Visitors {
///     fn read(json: &str) -> Result<Self, String> {
///         json.parse().map(Self).map_err(|_| "not a number".to_owned())
///     }
///     fn write(&self) -> Result<String, String> {
///         Ok(self.0.to_string())
///     }
/// }
///
/// # let folder = soulkit::testing::folder("one-record-example");
/// let path = folder.join("visitors.json");
/// let (visitors, problem) = OneRecord::<Visitors>::open(&path);
/// assert_eq!(problem, None);
/// visitors.change(|visitors| visitors.0 += 1); // for the tick
/// assert_eq!(visitors.get().0, 1);
/// visitors.save()?; // beside it
/// visitors.change_now(|visitors| visitors.0 += 1)?; // is in the file afterwards
/// assert_eq!(std::fs::read(&path)?, b"2");
/// # Ok::<(), std::io::Error>(())
/// ```
///
/// Each change writes the whole file, and one while somebody still looks at the data copies all of
/// it. So this is for up to some thousand entries.
pub struct OneRecord<T> {
    path: PathBuf,
    /// Held while the file is read or written, and always taken before the state.
    file: Mutex<OnDisk>,
    state: Mutex<State<T>>,
}

/// What is known of the file.
struct OnDisk {
    kept: Kept,
    /// What it holds of a later version.
    rest: Option<Rest>,
    /// Stands for the record it holds, as this version writes it.
    record: Option<u64>,
}

struct State<T> {
    record: Arc<T>,
    /// How often it has changed, and up to which change it is in the file.
    changes: u64,
    saved: u64,
}

impl<T: Record> OneRecord<T> {
    /// Reads the file; without one the record is the default. So it is if something is wrong, which
    /// the answer says: a damaged file is put aside, one that cannot be read stays and is never
    /// written over. Touches files.
    pub fn open(path: impl Into<PathBuf>) -> (Self, Option<Problem>) {
        let path = path.into();
        let kept = Kept::new(&path);
        let read = kept.read();
        // For a file that has to stay: whoever has not read it cannot write it.
        let unread = |error: &io::Error| {
            let what = Message::new("common.record.unread").arg(error.to_string());
            (Kept::new(&path), Some(what))
        };
        let (mut record, mut rest) = (T::default(), None);
        let mut json = record.write().ok();
        let (kept, what) = match read {
            Ok(None) => (kept, None),
            Err(error) => unread(&error),
            Ok(Some(content)) => match parse(&content) {
                Ok(read) => {
                    (record, rest) = (read.0, read.1);
                    json = Some(read.2);
                    (kept, None)
                }
                Err(error) => match files::put_aside(&path) {
                    Ok(aside) => {
                        let what = Message::new("common.record.damaged");
                        (kept, Some(what.arg(error).arg(name(&aside))))
                    }
                    Err(error) => unread(&error),
                },
            },
        };
        let problem = what.map(|what| Problem::of(name(&path), what));
        let file = OnDisk {
            kept,
            rest,
            record: json.map(|json| mark(json.as_bytes())),
        };
        let state = State {
            record: Arc::new(record),
            changes: 0,
            saved: 0,
        };
        let (file, state) = (Mutex::new(file), Mutex::new(state));
        (Self { path, file, state }, problem)
    }

    /// The record as it is now. Never waits for the file.
    pub fn get(&self) -> Arc<T> {
        Arc::clone(&self.state().record)
    }

    /// Changes the record, to be [saved](Self::save) later. Never waits for the file. `change` must
    /// neither call into the server nor ask for this record.
    pub fn change<R>(&self, change: impl FnOnce(&mut T) -> R) -> R {
        let mut state = self.state();
        state.changes += 1;
        // Copies only if somebody still looks at the one before.
        change(Arc::make_mut(&mut state.record))
    }

    /// Changes the record and answers once that is on the disk. After an error, which names the
    /// file, nothing has changed. If another change comes in between, `change` runs once more on
    /// top of it, so it does nothing else; whoever finds a reason against the change answers it
    /// before changing anything. As for [`change`](Self::change), it must neither call into the
    /// server nor ask for this record. Touches files.
    pub fn change_now<R>(&self, change: impl Fn(&mut T) -> R) -> io::Result<R> {
        let mut file = self.file();
        let (before, changes) = self.now();
        let mut next = T::clone(&before);
        drop(before);
        let answer = change(&mut next);
        if self.put(&mut file, &next)?
            && let Some(folder) = self.path.parent()
        {
            // The new file is in its place and cannot be taken back. Without this, a power cut in
            // the next seconds could still bring the old one back, a crash of the server cannot.
            let _ = files::flush(folder);
        }
        let mut state = self.state();
        state.changes += 1;
        if state.changes == changes + 1 {
            state.record = Arc::new(next);
            state.saved = state.changes;
            return Ok(answer);
        }
        // The file has this change, and the others follow with the next saving.
        Ok(change(Arc::make_mut(&mut state.record)))
    }

    /// Whether there are changes that are not in the file.
    pub fn is_due(&self) -> bool {
        self.state().is_due()
    }

    /// Writes the file if there are changes, unless somebody has edited it since: then it has to be
    /// [read again](Self::reload) first. After an error, which names the file, the changes are
    /// still due. Touches files.
    pub fn save(&self) -> io::Result<()> {
        let mut file = self.file();
        if !self.is_due() {
            return Ok(());
        }
        let (record, changes) = self.now();
        self.put(&mut file, &record)?;
        self.state().saved = changes;
        Ok(())
    }

    /// Saves for the last time. If that fails, the changes go into a file beside it, and the answer
    /// says where they are. Touches files.
    pub fn finish(&self) -> Option<Problem> {
        let error = self.save().err()?;
        let file = self.file();
        let put = files::free(&self.path, ".unsaved")
            .and_then(|beside| put_beside(&file, &*self.get(), &beside).map(|()| beside));
        let what = match put {
            Ok(beside) => Message::new("common.record.unsaved").arg(name(&beside)),
            Err(_) => Message::new("common.record.lost"),
        };
        Some(Problem::of(name(&self.path), what.arg(error.to_string())))
    }

    /// Reads the file again if somebody has edited it, for the command that reads the settings
    /// again. Then the file counts; changes that were not in it yet go into a file beside it, which
    /// a [notice](Problem::is_notice) names. If it cannot be read, everything stays as it is.
    /// Touches files.
    pub fn reload(&self) -> Option<Problem> {
        let mut file = self.file();
        match self.take(&mut file) {
            Ok(beside) => beside.map(|beside| {
                let what = Message::new("common.record.were-unsaved").arg(name(&beside));
                Problem::of(name(&self.path), what.tone(Tone::Quiet))
            }),
            Err(error) => {
                // Until it has been read, nothing may write over it.
                file.kept = Kept::new(&self.path);
                let what = Message::new("common.record.kept").arg(error);
                Some(Problem::of(name(&self.path), what))
            }
        }
    }

    /// Takes over an edited file, and answers where the changes are that it did not have yet.
    fn take(&self, file: &mut OnDisk) -> Result<Option<PathBuf>, String> {
        let say = |error: io::Error| error.to_string();
        if !file.kept.is_edited().map_err(say)? {
            return Ok(None);
        }
        let Some(content) = file.kept.read().map_err(say)? else {
            return Ok(None);
        };
        let (record, rest, json) = parse::<T>(&content)?;
        let (record, mut beside) = (Arc::new(record), None);
        loop {
            let (now, changes) = self.now();
            if self.is_due() {
                let path = match beside.take() {
                    Some(path) => path,
                    None => files::free(&self.path, ".unsaved").map_err(say)?,
                };
                put_beside(file, &*now, &path).map_err(say)?;
                beside = Some(path);
            }
            let mut state = self.state();
            // Otherwise there was one more change, which the file beside it needs as well.
            if state.changes == changes {
                state.record = record;
                state.changes += 1;
                state.saved = state.changes;
                break;
            }
        }
        (file.rest, file.record) = (rest, Some(mark(json.as_bytes())));
        Ok(beside)
    }

    /// Writes a record into the file, unless it holds the same already. Answers whether it did.
    fn put(&self, file: &mut OnDisk, record: &T) -> io::Result<bool> {
        let named = |error| name_file(&name(&self.path), &error);
        let json = record.write().map_err(invalid).map_err(named)?;
        let new = Some(mark(json.as_bytes()));
        if new == file.record {
            return Ok(false);
        }
        let whole = with_rest(file.rest.as_ref(), &json).map_err(named)?;
        file.kept.write(whole.as_bytes()).map_err(named)?;
        file.record = new;
        if file.rest.is_some() {
            // What belonged to something that is gone must not come back with its name.
            file.rest = Rest::of(&whole, &json, &[])
                .map_err(invalid)
                .map_err(named)?;
        }
        Ok(true)
    }

    /// The record and the number of its last change.
    fn now(&self) -> (Arc<T>, u64) {
        let state = self.state();
        (Arc::clone(&state.record), state.changes)
    }
}

impl<T> OneRecord<T> {
    fn file(&self) -> MutexGuard<'_, OnDisk> {
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T> State<T> {
    const fn is_due(&self) -> bool {
        self.changes != self.saved
    }
}

impl<T> fmt::Debug for OneRecord<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OneRecord")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

fn parse<T: Record>(content: &[u8]) -> Result<(T, Option<Rest>, String), String> {
    let text = str::from_utf8(content).map_err(|error| error.to_string())?;
    rest::read(text)
}

fn put_beside<T: Record>(file: &OnDisk, record: &T, path: &Path) -> io::Result<()> {
    let json = record.write().map_err(invalid)?;
    files::write(path, with_rest(file.rest.as_ref(), &json)?.as_bytes())
}

fn with_rest(rest: Option<&Rest>, json: &str) -> io::Result<String> {
    let whole = rest.map_or_else(|| Ok(json.to_owned()), |rest| rest.add_to(json));
    whole.map_err(invalid)
}

fn invalid(error: String) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, error)
}

/// A file as an admin finds it.
fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}
