//! Files that survive a crash, and what is wrong in a file somebody has edited.
//!
//! ```
//! # let folder = soulkit::testing::folder("files-example");
//! let path = folder.join("homes/anna.json");
//! soulkit::files::write(&path, b"{}")?;
//! assert_eq!(std::fs::read(&path)?, b"{}");
//! # Ok::<(), std::io::Error>(())
//! ```

use std::collections::hash_map::DefaultHasher;
use std::ffi::OsString;
use std::fs::{self, File};
use std::hash::Hasher as _;
use std::io::{self, BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::message::{Message, Tone};

/// Something wrong in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The file, as an admin finds it.
    pub file: String,
    /// The line, from 1; `None` if it concerns the whole file.
    pub line: Option<usize>,
    /// The key; empty if there is none.
    pub key: String,
    /// What is wrong.
    pub what: Message,
}

impl Problem {
    /// A problem of the whole file.
    pub fn of(file: impl Into<String>, what: Message) -> Self {
        Self {
            file: file.into(),
            line: None,
            key: String::new(),
            what,
        }
    }

    /// A file that cannot be read or written.
    pub fn failed(file: impl Into<String>, error: &io::Error) -> Self {
        let what = Message::new("common.config.unreadable").arg(error.to_string());
        Self::of(file, what)
    }

    /// Whether it is nothing wrong but something to know, such as which settings were added to the
    /// file. What such a one says is [quiet](Tone::Quiet).
    pub fn is_notice(&self) -> bool {
        self.what.tone == Tone::Quiet
    }

    /// The problem as one line.
    pub fn message(&self) -> Message {
        let place = match self.line {
            Some(line) => format!("{}:{line}", self.file),
            None => self.file.clone(),
        };
        let mut parts = vec![Message::text(place).tone(Tone::Value), Message::text(": ")];
        if !self.key.is_empty() {
            parts.push(Message::text(format!("{}: ", self.key)));
        }
        parts.push(self.what.clone());
        let tone = if self.is_notice() {
            Tone::Quiet
        } else {
            Tone::Error
        };
        Message::join(parts).tone(tone)
    }
}

/// Writes a file and makes its folder. Whenever the server or the machine stops meanwhile, either
/// the old file is there or the whole new one. Two calls for the same file must not overlap.
pub fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut new = NewFile::beside(path)?;
    new.write_all(content)?;
    new.finish()?.put(path)
}

/// A file that is written piece by piece beside the one it will replace. Until [`Finished::put`]
/// the old one stays; a new one that is dropped before is deleted.
///
/// ```
/// use std::io::Write as _;
/// use soulkit::files::NewFile;
///
/// # let folder = soulkit::testing::folder("new-file-example");
/// let path = folder.join("numbers.txt");
/// let mut new = NewFile::beside(&path)?;
/// for number in 0..1000 {
///     writeln!(new, "{number}")?;
/// }
/// let new = new.finish()?;
/// // The last moment to look at the old file.
/// assert!(!path.exists());
/// new.put(&path)?;
/// assert!(path.exists());
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Debug)]
pub struct NewFile {
    // Closed before the part is deleted, which not every system allows for an open file.
    file: BufWriter<File>,
    part: Part,
}

/// A whole new file on the disk that is not yet in its place.
#[derive(Debug)]
pub struct Finished(Part);

/// Deleted when dropped, unless it has got its place.
#[derive(Debug)]
struct Part(PathBuf);

impl NewFile {
    /// Begins a new version of a file and makes its folder. Two for the same file must not
    /// overlap.
    pub fn beside(path: &Path) -> io::Result<Self> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let part = beside(path, ".part");
        let file = BufWriter::new(File::create(&part)?);
        let part = Part(part);
        Ok(Self { file, part })
    }

    /// Brings everything to the disk.
    pub fn finish(self) -> io::Result<Finished> {
        // On a failure the file closes before the part is deleted.
        let Self { part, mut file } = self;
        file.flush()?;
        // Otherwise the name could reach the disk before the content does.
        file.get_ref().sync_all()?;
        Ok(Finished(part))
    }
}

impl io::Write for NewFile {
    fn write(&mut self, content: &[u8]) -> io::Result<usize> {
        self.file.write(content)
    }

    fn write_all(&mut self, content: &[u8]) -> io::Result<()> {
        self.file.write_all(content)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Finished {
    /// Puts it in its place, in one step, and replaces what is there. Another file of the same
    /// folder is possible, too. The new one gets the permissions of the old one.
    pub fn put(mut self, path: &Path) -> io::Result<()> {
        if let Ok(old) = fs::metadata(path) {
            // Not every system has them; the content matters more.
            let _ = fs::set_permissions(&self.0.0, old.permissions());
        }
        fs::rename(&self.0.0, path)?;
        // There is nothing left to delete.
        self.0.0 = PathBuf::new();
        Ok(())
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            // What stays behind is replaced by the next one.
            let _ = fs::remove_file(&self.0);
        }
    }
}

/// A file that a plugin writes and that somebody may edit as well. What was edited is never written
/// over: it is another file than the plugin has read or written last, and writing it is refused until
/// the plugin has [read](Self::read) it again.
///
/// ```
/// use soulkit::files::Kept;
///
/// # let folder = soulkit::testing::folder("kept-example");
/// let path = folder.join("warps.json");
/// let file = Kept::new(&path);
/// assert_eq!(file.read()?, None);
/// file.write(b"{}")?;
/// std::fs::write(&path, "{\"home\": 1}")?;
/// assert!(file.write(b"{}").is_err());
/// // The command that reads the files again.
/// assert_eq!(file.read()?.as_deref(), Some(&b"{\"home\": 1}"[..]));
/// file.write(b"{}")?;
/// # Ok::<(), std::io::Error>(())
/// ```
///
/// It reads the whole file before it writes, so it is for files of a few megabytes, beside the tick.
#[derive(Debug)]
pub struct Kept {
    path: PathBuf,
    /// Stands for the content that was last read or written; `None`: there was no file.
    known: Mutex<Option<u64>>,
}

impl Kept {
    /// The file at this path, which nobody has read yet.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            known: Mutex::new(None),
        }
    }

    /// Reads it, also what somebody has edited. `None`: there is no file.
    pub fn read(&self) -> io::Result<Option<Vec<u8>>> {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let content = content(&self.path)?;
        *known = content.as_deref().map(mark);
        Ok(content)
    }

    /// Whether somebody has edited it since it was read or written last. One that is gone is not
    /// edited, one that nobody has read yet is.
    pub fn is_edited(&self) -> io::Result<bool> {
        self.differs(*self.known.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn differs(&self, known: Option<u64>) -> io::Result<bool> {
        let now = content(&self.path)?.as_deref().map(mark);
        Ok(now.is_some() && now != known)
    }

    /// Writes it like [`write()`], unless somebody has edited it since. A file that is gone is written
    /// again.
    pub fn write(&self, content: &[u8]) -> io::Result<()> {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if self.differs(*known)? {
            let name = self.path.file_name().unwrap_or_default().to_string_lossy();
            let text = format!("somebody has edited {name}, and it has to be read again first");
            return Err(io::Error::other(text));
        }
        write(&self.path, content)?;
        *known = Some(mark(content));
        Ok(())
    }
}

fn content(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn mark(content: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(content);
    hasher.finish()
}

/// Brings the names in a folder to the disk, so that a power cut does not bring an old file back.
#[cfg(not(windows))]
pub(crate) fn flush(folder: &Path) -> io::Result<()> {
    match File::open(folder)?.sync_all() {
        // Some disks in the network have no such call for folders.
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
            ) =>
        {
            Ok(())
        }
        done => done,
    }
}

/// Windows flushes no folders. It keeps names in a journal in their order, so the next file that is
/// flushed takes them along.
#[cfg(windows)]
#[allow(clippy::unnecessary_wraps, reason = "the other systems can fail")]
pub(crate) const fn flush(_folder: &Path) -> io::Result<()> {
    Ok(())
}

/// Puts a damaged file aside, so that a new one can take its place and nothing is lost. Answers
/// where it is now. Files put aside earlier stay.
pub fn put_aside(path: &Path) -> io::Result<PathBuf> {
    aside(path, "damaged")
}

/// The same with another word behind the name.
pub(crate) fn aside(path: &Path, word: &str) -> io::Result<PathBuf> {
    let to = free(path, &format!(".{word}"))?;
    fs::rename(path, &to)?;
    Ok(to)
}

/// A name that nothing has yet: this one with `more` behind it, and a number if there are others.
pub(crate) fn free(path: &Path, more: &str) -> io::Result<PathBuf> {
    let mut to = beside(path, more);
    let mut number = 1;
    while to.try_exists()? {
        number += 1;
        to = beside(path, &format!("{more}-{number}"));
    }
    Ok(to)
}

/// A time (UTC) as part of the name of a file, such as `20260131-235959`. Names sort by time.
///
/// ```
/// use std::time::{Duration, UNIX_EPOCH};
///
/// let time = UNIX_EPOCH + Duration::from_secs(951_868_799);
/// assert_eq!(soulkit::files::time_name(time), "20000229-235959");
/// ```
pub fn time_name(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    let (mut days, second) = (seconds / 86_400, seconds % 86_400);
    let is_leap =
        |year: u64| year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    let mut year = 1970;
    // A clock beyond that is wrong anyway.
    while year < 9999 && days >= 365 + u64::from(is_leap(year)) {
        days -= 365 + u64::from(is_leap(year));
        year += 1;
    }
    let february = 28 + u64::from(is_leap(year));
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    let day = days.min(30) + 1;
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    format!("{year}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

fn beside(path: &Path, more: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(more);
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::folder;

    #[test]
    fn a_file_is_replaced_as_a_whole() {
        let folder = folder("files-write");
        let path = folder.join("a/b.json");
        write(&path, b"a long first text").unwrap();
        write(&path, b"short").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"short");
        assert_eq!(fs::read_dir(folder.join("a")).unwrap().count(), 1);
    }

    #[test]
    fn a_file_that_cannot_be_written_leaves_the_old_one() {
        let path = folder("files-blocked").join("b.json");
        write(&path, b"old").unwrap();
        fs::create_dir(beside(&path, ".part")).unwrap();
        assert!(write(&path, b"new").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old");
    }

    #[test]
    fn a_new_file_that_is_given_up_leaves_nothing_behind() {
        let folder = folder("files-dropped");
        let path = folder.join("b.json");
        write(&path, b"old").unwrap();
        for is_finished in [false, true] {
            let mut new = NewFile::beside(&path).unwrap();
            new.write_all(&vec![b'x'; 20_000]).unwrap();
            if is_finished {
                drop(new.finish().unwrap());
            }
            assert_eq!(fs::read(&path).unwrap(), b"old");
        }
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    }

    #[test]
    fn damaged_files_are_all_kept() {
        let path = folder("files-damaged").join("b.json");
        let mut places = Vec::new();
        for text in ["one", "two", "three"] {
            fs::write(&path, text).unwrap();
            places.push(put_aside(&path).unwrap());
            assert!(!path.exists());
        }
        let texts: Vec<_> = places.iter().map(|p| fs::read(p).unwrap()).collect();
        assert_eq!(texts, [b"one".to_vec(), b"two".to_vec(), b"three".to_vec()]);
        assert!(put_aside(&path).is_err());
    }
}
