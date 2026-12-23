//! Files that survive a crash, and what is wrong in a file somebody has edited.
//!
//! ```
//! # let folder = soulkit::testing::folder("files-example");
//! let path = folder.join("homes/anna.json");
//! soulkit::files::write(&path, b"{}")?;
//! assert_eq!(std::fs::read(&path)?, b"{}");
//! # Ok::<(), std::io::Error>(())
//! ```

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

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

    /// The problem as one line.
    pub fn message(&self) -> Message {
        let place = match self.line {
            Some(line) => format!("{}:{line}", self.file),
            None => self.file.clone(),
        };
        let mut parts = vec![Message::text(place).tone(Tone::Accent), Message::text(": ")];
        if !self.key.is_empty() {
            parts.push(Message::text(format!("{}: ", self.key)));
        }
        parts.push(self.what.clone());
        Message::join(parts)
    }
}

/// Writes a file and makes its folder. Whenever the server or the machine stops meanwhile, either
/// the old file is there or the whole new one. Two calls for the same file must not overlap.
pub fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let part = beside(path, ".part");
    let mut file = File::create(&part)?;
    file.write_all(content)?;
    // Otherwise the name could reach the disk before the content does.
    file.sync_all()?;
    drop(file);
    fs::rename(part, path)
}

/// Puts a damaged file aside, so that a new one can take its place and nothing is lost. Answers
/// where it is now. Files put aside earlier stay.
pub fn put_aside(path: &Path) -> io::Result<PathBuf> {
    let mut to = beside(path, ".damaged");
    let mut number = 1;
    while to.try_exists()? {
        number += 1;
        to = beside(path, &format!(".damaged-{number}"));
    }
    fs::rename(path, &to)?;
    Ok(to)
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
