//! Whole folders, however large: copy, measure, delete, rename, and know after a crash what is
//! whole.
//!
//! [`Work`] copies, measures and deletes piece by piece. Whoever does it decides where and how
//! fast: a piece has at most 8 MB, stopping means doing no further one, and [`rest`] keeps it below
//! a speed. It holds one path and one open folder for each level, and no list of the files.
//!
//! **After a crash** a folder is whole or not there if each comes and goes by a rename:
//!
//! - **Coming:** copy it to a place for unfinished things, [`rename`] it to its own place and
//!   [`flush_rename`]. What lies in the place for unfinished things after a crash is deleted.
//! - **Going:** [`rename`] it into that place, [`flush_rename`], then delete it there.
//!
//! **Nothing outside is touched.** A link in a folder is deleted as a link and never followed, and
//! copying ends at one, because the copy would not be whole or would share a file with the
//! original. The same holds for pipes, sockets and devices. This needs a folder that nobody else
//! changes meanwhile.
//!
//! ```
//! use std::time::Instant;
//! use soulkit::folders::{self, RealDisk, Work};
//!
//! # let folder = soulkit::testing::folder("folders-example");
//! # let (from, to) = (folder.join("arena"), folder.join("arena-2"));
//! # folders::write(&RealDisk, &from.join("region/r.0.0.mca"), b"blocks")?;
//! # folders::write(&RealDisk, &from.join("uid.dat"), b"7")?;
//! let part = folder.join("unfinished/1");
//! folders::make(&RealDisk, &folder.join("unfinished"))?;
//! let mut copy = Work::copy(&from, &part).leave_out(["uid.dat"]);
//! let mut began = Instant::now();
//! while let Some(written) = copy.go_on(&RealDisk)? {
//!     // Beside the tick, as everything here but the rename.
//!     std::thread::sleep(folders::rest(written, 200_000_000, began.elapsed()));
//!     began = Instant::now();
//! }
//! assert_eq!(copy.done().bytes, 6);
//! folders::rename(&RealDisk, &part, &to)?;
//! folders::flush_rename(&RealDisk, &part, &to)?;
//!
//! Work::delete(&from).run(&RealDisk)?;
//! assert_eq!(std::fs::read(to.join("region/r.0.0.mca"))?, b"blocks");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Everything goes through a [`Disk`], so that a plugin can try each step without one:
//! `testing::Tree` keeps the folders in memory and can be cut off at any change.

mod disk;
mod real;
mod steps;
#[cfg(test)]
mod tests;
mod work;

pub use disk::{Disk, FileCopy, Found, Names, Piece};
pub use real::RealDisk;
pub use steps::{can_rename, flush_rename, is_in_use, make, rename, rest, write};
pub use work::{Failure, Size, Work};
