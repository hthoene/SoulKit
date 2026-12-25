//! The disk of the machine.

use std::fs::{self, File};
use std::io::{self, BufWriter, ErrorKind, Read as _, Write as _};
use std::path::{Path, PathBuf};

use super::disk::{Disk, FileCopy, Found, Names, Piece};

/// Only where the system does not copy between files by itself.
const BUFFER: usize = 256 * 1024;

/// The disk of the machine.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealDisk;

impl Disk for RealDisk {
    fn look(&self, path: &Path) -> io::Result<Option<Found>> {
        let about = match fs::symlink_metadata(path) {
            Ok(about) => about,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(Some(if about.is_dir() {
            Found::Folder {
                disk: disk_of(&about),
            }
        } else if about.is_file() {
            Found::File { bytes: about.len() }
        } else {
            Found::Foreign
        }))
    }

    fn real(&self, path: &Path) -> io::Result<PathBuf> {
        fs::canonicalize(path)
    }

    fn names(&self, folder: &Path) -> io::Result<Names> {
        let entries = fs::read_dir(folder)?;
        Ok(Box::new(entries.map(|entry| Ok(entry?.file_name()))))
    }

    fn read(&self, file: &Path) -> io::Result<Vec<u8>> {
        fs::read(file)
    }

    fn create(&self, file: &Path, content: &[u8]) -> io::Result<()> {
        let mut file = File::create(file)?;
        file.write_all(content)?;
        file.sync_all()
    }

    fn copy(&self, from: &Path, to: &Path) -> io::Result<Box<dyn FileCopy>> {
        let from = File::open(from)?;
        let bytes = from.metadata()?.len();
        #[cfg(target_os = "macos")]
        if share(&from, to) {
            let to = File::open(to)?;
            return Ok(Box::new(Shared { to, bytes }));
        }
        let to = File::create_new(to)?;
        #[cfg(target_os = "linux")]
        if rustix::fs::ioctl_ficlone(&to, &from).is_ok() {
            return Ok(Box::new(Shared { to, bytes }));
        }
        let _ = bytes; // Other systems are not asked.
        let to = BufWriter::with_capacity(BUFFER, to);
        Ok(Box::new(Copied { from, to }))
    }

    fn make_folder(&self, folder: &Path) -> io::Result<()> {
        fs::create_dir(folder)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    fn flush(&self, folder: &Path) -> io::Result<()> {
        flush(folder)
    }

    fn remove_file(&self, file: &Path) -> io::Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileTypeExt as _;
            // There a link to a folder counts as a folder.
            if fs::symlink_metadata(file)?.file_type().is_symlink_dir() {
                return fs::remove_dir(file);
            }
        }
        fs::remove_file(file)
    }

    fn remove_folder(&self, folder: &Path) -> io::Result<()> {
        fs::remove_dir(folder)
    }
}

#[cfg(unix)]
fn disk_of(about: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::dev(about)
}

/// On Windows another disk within a folder is a link.
#[cfg(not(unix))]
const fn disk_of(_about: &fs::Metadata) -> u64 {
    0
}

#[cfg(not(windows))]
fn flush(folder: &Path) -> io::Result<()> {
    match File::open(folder)?.sync_all() {
        // Some disks in the network have no such call for folders.
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::InvalidInput | ErrorKind::Unsupported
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
const fn flush(_folder: &Path) -> io::Result<()> {
    Ok(())
}

/// Makes a copy that shares its content with the original, if the disk can.
#[cfg(target_os = "macos")]
fn share(from: &File, to: &Path) -> bool {
    use rustix::fs::{CWD, CloneFlags, fclonefileat};
    fclonefileat(from, CWD, to, CloneFlags::empty()).is_ok()
}

/// A copy that shared everything at once.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Debug)]
struct Shared {
    to: File,
    /// What nobody has been told of yet.
    bytes: u64,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl FileCopy for Shared {
    fn piece(&mut self, _at_most: u64) -> io::Result<Piece> {
        Ok(Piece {
            bytes: std::mem::take(&mut self.bytes),
            is_shared: true,
        })
    }

    fn finish(&mut self) -> io::Result<()> {
        self.to.sync_all()
    }
}

#[derive(Debug)]
struct Copied {
    from: File,
    to: BufWriter<File>,
}

impl FileCopy for Copied {
    fn piece(&mut self, at_most: u64) -> io::Result<Piece> {
        // On Linux this is `copy_file_range`: the bytes do not come into our memory.
        let bytes = io::copy(&mut (&self.from).take(at_most), &mut self.to)?;
        self.to.flush()?;
        Ok(Piece {
            bytes,
            is_shared: false,
        })
    }

    fn finish(&mut self) -> io::Result<()> {
        self.to.get_ref().sync_all()
    }
}
