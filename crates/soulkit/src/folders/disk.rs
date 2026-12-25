//! What work on folders asks of a disk.

use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// What lies at a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// A folder.
    Folder {
        /// The number of its disk; the same for all where the system does not tell.
        disk: u64,
    },
    /// A file.
    File {
        /// Its length.
        bytes: u64,
    },
    /// Something that leads elsewhere or is no file: a link, a pipe, a socket, a device.
    Foreign,
}

/// The names in a folder.
pub type Names = Box<dyn Iterator<Item = io::Result<OsString>> + Send>;

/// The calls the work is made of: [`RealDisk`](super::RealDisk), or `testing::Tree` in tests. No
/// call but [`real`](Self::real) follows a link at the end of its path.
pub trait Disk {
    /// What is there; `None` for nothing.
    fn look(&self, path: &Path) -> io::Result<Option<Found>>;

    /// The path without links in it. It has to be there.
    fn real(&self, path: &Path) -> io::Result<PathBuf>;

    /// What a folder holds, in any order.
    fn names(&self, folder: &Path) -> io::Result<Names>;

    /// The content of a small file.
    fn read(&self, file: &Path) -> io::Result<Vec<u8>>;

    /// Writes a small file and flushes its content. It replaces one that is there, but not in one
    /// step: that is [`write`](super::write).
    fn create(&self, file: &Path, content: &[u8]) -> io::Result<()>;

    /// Begins to copy a file to a place where nothing is.
    fn copy(&self, from: &Path, to: &Path) -> io::Result<Box<dyn FileCopy>>;

    /// Makes one folder where nothing is.
    fn make_folder(&self, folder: &Path) -> io::Result<()>;

    /// Renames a file or folder. A file replaces a file.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;

    /// Flushes which names a folder holds: after that new, renamed and deleted ones stay so
    /// without power, too.
    fn flush(&self, folder: &Path) -> io::Result<()>;

    /// Deletes a file, or a link and not what it leads to.
    fn remove_file(&self, file: &Path) -> io::Result<()>;

    /// Deletes an empty folder.
    fn remove_folder(&self, folder: &Path) -> io::Result<()>;
}

/// A file that is being copied.
pub trait FileCopy: fmt::Debug + Send {
    /// Copies the next bytes, at most so many. 0 bytes: that was all.
    fn piece(&mut self, at_most: u64) -> io::Result<Piece>;

    /// Flushes the content of the copy.
    fn finish(&mut self) -> io::Result<()>;
}

/// What was copied of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    /// So many bytes.
    pub bytes: u64,
    /// Both files share them on the disk, so nothing was written.
    pub is_shared: bool,
}
