//! The small steps between the long ones.

use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::time::Duration;

use super::disk::Disk;

/// Renames a file or folder to a place where nothing is: one call without data, which may be done
/// where nothing may wait. [`flush_rename`] belongs behind it.
///
/// - [`CrossesDevices`](ErrorKind::CrossesDevices): the places lie on different disks. Nothing is
///   copied instead.
/// - [`AlreadyExists`](ErrorKind::AlreadyExists): something is there.
/// - [`is_in_use`]: on Windows, worth another try.
///
/// A link is renamed itself. One with a relative path leads elsewhere from its new place.
pub fn rename(disk: &dyn Disk, from: &Path, to: &Path) -> io::Result<()> {
    // Some systems put a folder in the place of an empty one.
    if disk.look(to)?.is_some() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    disk.rename(from, to)
}

/// Makes a rename last without power, too. After a crash it can be done again for a rename that is
/// found done.
pub fn flush_rename(disk: &dyn Disk, from: &Path, to: &Path) -> io::Result<()> {
    disk.flush(above(to))?;
    match disk.flush(above(from)) {
        // Then the old name cannot come back either.
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// Whether folders can be renamed from one place to another, so whether both lie on the same disk.
/// Tries it with an empty folder: `from` and `to` are two paths for it where nothing is, in folders
/// that are there. What an earlier try has left behind does not matter.
pub fn can_rename(disk: &dyn Disk, from: &Path, to: &Path) -> io::Result<bool> {
    for left in [from, to] {
        if disk.look(left)?.is_some() {
            disk.remove_folder(left)?;
        }
    }
    disk.make_folder(from)?;
    match disk.rename(from, to) {
        Ok(()) => disk.remove_folder(to).map(|()| true),
        Err(error) => {
            disk.remove_folder(from)?;
            if error.kind() == ErrorKind::CrossesDevices {
                Ok(false)
            } else {
                Err(error)
            }
        }
    }
}

/// Makes a folder and those above it that are missing, and flushes them.
pub fn make(disk: &dyn Disk, folder: &Path) -> io::Result<()> {
    let mut missing = Vec::new();
    for folder in folder.ancestors() {
        if folder.as_os_str().is_empty() || disk.look(folder)?.is_some() {
            break;
        }
        missing.push(folder);
    }
    for folder in missing.into_iter().rev() {
        match disk.make_folder(folder) {
            // Somebody else was faster.
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            made => made?,
        }
        disk.flush(above(folder))?;
    }
    Ok(())
}

/// Writes a small file and makes its folder, as [`files::write`](crate::files::write) does: after a
/// crash the old one is there or the whole new one. When this answers, it is the new one, without
/// power, too, so what the file announces may begin. A crash can leave `<name>.part` behind, which
/// the next call replaces. Two calls for the same file must not overlap.
pub fn write(disk: &dyn Disk, file: &Path, content: &[u8]) -> io::Result<()> {
    make(disk, above(file))?;
    let mut part = OsString::from(file);
    part.push(".part");
    let part = Path::new(&part);
    let done = disk
        .create(part, content)
        .and_then(|()| disk.rename(part, file));
    if let Err(error) = done {
        // What stays behind is replaced by the next one.
        let _ = disk.remove_file(part);
        return Err(error);
    }
    disk.flush(above(file))
}

/// Whether a program has a file open that keeps Windows from renaming or deleting. That can pass.
pub fn is_in_use(error: &io::Error) -> bool {
    // Access denied, which is what it says about a folder with such a file; sharing violation; lock
    // violation.
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// How long to rest after a piece of so many bytes that `took` so long, for at most `per_second`
/// bytes in a second; 0: no limit.
///
/// ```
/// use std::time::Duration;
/// use soulkit::folders::rest;
///
/// let took = Duration::from_millis(10);
/// assert_eq!(rest(8_000_000, 200_000_000, took), Duration::from_millis(30));
/// assert_eq!(rest(8_000_000, 0, took), Duration::ZERO);
/// ```
pub fn rest(bytes: u64, per_second: u64, took: Duration) -> Duration {
    if per_second == 0 {
        return Duration::ZERO;
    }
    let nanos = u128::from(bytes) * 1_000_000_000 / u128::from(per_second);
    let due = Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX));
    due.saturating_sub(took)
}

/// The folder that holds a path.
pub(super) fn above(path: &Path) -> &Path {
    match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    }
}
