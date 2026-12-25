//! Copying, measuring and deleting, piece by piece.

use std::fmt;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::disk::{Disk, FileCopy, Found, Names};
use super::steps::above;

/// The bytes of a file that are copied at once: large enough for the full speed of a disk, small
/// enough to stop soon.
const PIECE: u64 = 8_000_000;
/// Folders in folders. Each holds one open, and a system allows about a thousand.
const DEEPEST: usize = 64;

/// Long work on a folder, which its owner does piece by piece. Giving it up means dropping it:
/// what it has done stays, so a part of a copy has to be deleted.
#[derive(Debug)]
pub struct Work {
    task: Task,
    root: PathBuf,
    /// The disk of the root.
    disk: u64,
    leave_out: Vec<PathBuf>,
    open: Vec<Open>,
    file: Option<Copying>,
    done: Size,
    state: State,
}

#[derive(Debug)]
enum Task {
    Copy { to: PathBuf },
    Size,
    Delete,
}

#[derive(Clone, Copy, Debug)]
enum State {
    Fresh,
    Begun,
    Over,
    Failed,
}

/// A folder whose content is on its way.
struct Open {
    /// Below the root.
    path: PathBuf,
    names: Names,
    /// Something in it was deleted since `names` began.
    has_changed: bool,
}

impl fmt::Debug for Open {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Open").field(&self.path).finish()
    }
}

#[derive(Debug)]
struct Copying {
    to: PathBuf,
    copy: Box<dyn FileCopy>,
}

/// How much was copied, found or deleted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    /// Files.
    pub files: u64,
    /// The bytes in them.
    pub bytes: u64,
    /// Links, pipes, sockets and devices. With one of them a folder cannot be copied.
    pub foreign: u64,
}

/// Why work has stopped.
#[derive(Debug)]
pub enum Failure {
    /// The disk refused, for example because it is [full](ErrorKind::StorageFull).
    Disk {
        /// What it was about.
        path: PathBuf,
        /// The reason.
        error: io::Error,
    },
    /// This leads out of the folder: a link, a pipe, a socket or a device while copying, a folder
    /// on another disk while deleting. It was not touched.
    Foreign {
        /// Where it lies.
        path: PathBuf,
    },
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disk { path, error } => write!(f, "{}: {error}", path.display()),
            Self::Foreign { path } => write!(f, "{}: leads out of the folder", path.display()),
        }
    }
}

impl std::error::Error for Failure {}

/// Adds the path to an error.
fn at(path: &Path) -> impl FnOnce(io::Error) -> Failure {
    move |error| Failure::Disk {
        path: path.to_owned(),
        error,
    }
}

impl Work {
    /// Copies a folder to a place where nothing is, in a folder that is there. If `from` is a link,
    /// what it leads to is copied. New files belong to the server, with its usual permissions.
    ///
    /// Everything in the copy is flushed when the work is over. Its own name is not: a
    /// [`rename`](super::rename()) comes after it.
    pub fn copy(from: &Path, to: &Path) -> Self {
        Self::new(Task::Copy { to: to.to_owned() }, from)
    }

    /// Measures a folder; [`done`](Self::done) has the result. Files that go meanwhile do not
    /// matter. If `folder` is a link, what it leads to is measured.
    pub fn size(folder: &Path) -> Self {
        Self::new(Task::Size, folder)
    }

    /// Deletes a folder, a file or a link. Nothing there is as good, so after a crash or a failure
    /// the same can be done again. As long as it is not over, a part is still there.
    pub fn delete(path: &Path) -> Self {
        Self::new(Task::Delete, path)
    }

    fn new(task: Task, root: &Path) -> Self {
        Self {
            task,
            root: root.to_owned(),
            disk: 0,
            leave_out: Vec::new(),
            open: Vec::new(),
            file: None,
            done: Size::default(),
            state: State::Fresh,
        }
    }

    /// Skips these paths below the folder, with everything in them.
    #[must_use]
    pub fn leave_out<P: Into<PathBuf>>(mut self, paths: impl IntoIterator<Item = P>) -> Self {
        self.leave_out.extend(paths.into_iter().map(Into::into));
        self
    }

    /// Does the next piece: one file or folder, or a part of a large file. Answers how many bytes it
    /// has written, for [`rest`](super::rest); `None` once everything is done. After a failure the
    /// work cannot go on.
    pub fn go_on(&mut self, disk: &dyn Disk) -> Result<Option<u64>, Failure> {
        let done = match self.state {
            State::Over => return Ok(None),
            // Going on would leave out what has failed.
            State::Failed => Err(at(&self.root)(io::Error::other("has failed before"))),
            State::Fresh => self.begin(disk).map(|()| Some(0)),
            State::Begun => self.next(disk),
        };
        self.state = match done {
            Ok(Some(_)) => State::Begun,
            Ok(None) => State::Over,
            Err(_) => State::Failed,
        };
        done
    }

    /// Does all the pieces.
    pub fn run(mut self, disk: &dyn Disk) -> Result<Size, Failure> {
        while self.go_on(disk)?.is_some() {}
        Ok(self.done)
    }

    /// What is done by now.
    pub const fn done(&self) -> Size {
        self.done
    }

    fn begin(&mut self, disk: &dyn Disk) -> Result<(), Failure> {
        let wrong = |path: &Path, what| {
            let error = io::Error::new(ErrorKind::InvalidInput, what);
            Err(at(path)(error))
        };
        match &self.task {
            Task::Copy { to } => {
                self.root = disk.real(&self.root).map_err(at(&self.root))?;
                let above = disk.real(above(to)).map_err(at(to))?;
                if above.starts_with(&self.root) {
                    return wrong(to, "lies in the folder to copy");
                }
            }
            Task::Size => self.root = disk.real(&self.root).map_err(at(&self.root))?,
            Task::Delete if self.root.file_name().is_none() => {
                return wrong(&self.root, "has no name to delete");
            }
            Task::Delete => {}
        }
        self.visit(PathBuf::new(), disk)
    }

    fn next(&mut self, disk: &dyn Disk) -> Result<Option<u64>, Failure> {
        if let Some(Copying { to, copy }) = &mut self.file {
            let piece = copy.piece(PIECE).map_err(at(to))?;
            self.done.bytes += piece.bytes;
            if piece.bytes == 0 {
                copy.finish().map_err(at(to))?;
                self.done.files += 1;
                self.file = None;
            }
            return Ok(Some(if piece.is_shared { 0 } else { piece.bytes }));
        }
        let Some(open) = self.open.last_mut() else {
            return self.end(disk).map(|()| None);
        };
        match open.names.next() {
            Some(name) => {
                let name = name.map_err(at(&below(&self.root, &open.path)))?;
                let path = open.path.join(name);
                if !self.leave_out.contains(&path) {
                    self.visit(path, disk)?;
                }
            }
            None => self.leave(disk)?,
        }
        Ok(Some(0))
    }

    /// Deals with one file, or opens one folder.
    fn visit(&mut self, path: PathBuf, disk: &dyn Disk) -> Result<(), Failure> {
        let from = below(&self.root, &path);
        let Some(found) = disk.look(&from).map_err(at(&from))? else {
            return match self.task {
                Task::Copy { .. } => Err(at(&from)(ErrorKind::NotFound.into())),
                Task::Size | Task::Delete => Ok(()),
            };
        };
        match (found, &self.task) {
            (Found::Folder { disk: number }, task) => {
                if self.open.is_empty() {
                    self.disk = number;
                }
                if self.open.len() == DEEPEST {
                    let error = io::Error::new(ErrorKind::InvalidInput, "too many folders deep");
                    return Err(at(&from)(error));
                }
                match task {
                    Task::Copy { to } => {
                        let to = below(to, &path);
                        disk.make_folder(&to).map_err(at(&to))?;
                    }
                    Task::Delete if number != self.disk => {
                        return Err(Failure::Foreign { path: from });
                    }
                    Task::Size | Task::Delete => {}
                }
                let names = disk.names(&from).map_err(at(&from))?;
                self.open.push(Open {
                    path,
                    names,
                    has_changed: false,
                });
            }
            (Found::File { .. }, Task::Copy { to }) => {
                let to = below(to, &path);
                let copy = disk.copy(&from, &to).map_err(at(&to))?;
                self.file = Some(Copying { to, copy });
            }
            (Found::Foreign, Task::Copy { .. }) => return Err(Failure::Foreign { path: from }),
            (Found::File { .. } | Found::Foreign, task) => {
                if matches!(task, Task::Delete) {
                    gone(disk.remove_file(&from)).map_err(at(&from))?;
                    self.has_changed();
                }
                if let Found::File { bytes } = found {
                    self.done.files += 1;
                    self.done.bytes += bytes;
                } else {
                    self.done.foreign += 1;
                }
            }
        }
        Ok(())
    }

    /// Closes a folder whose content is done.
    fn leave(&mut self, disk: &dyn Disk) -> Result<(), Failure> {
        let Some(mut open) = self.open.pop() else {
            return Ok(());
        };
        match &self.task {
            Task::Copy { to } => {
                let to = below(to, &open.path);
                disk.flush(&to).map_err(at(&to))
            }
            Task::Size => Ok(()),
            Task::Delete => {
                let path = below(&self.root, &open.path);
                match gone(disk.remove_folder(&path)) {
                    // Some systems skip names when others are deleted while they are listed.
                    Err(error)
                        if error.kind() == ErrorKind::DirectoryNotEmpty && open.has_changed =>
                    {
                        open.names = disk.names(&path).map_err(at(&path))?;
                        open.has_changed = false;
                        self.open.push(open);
                        Ok(())
                    }
                    done => {
                        self.has_changed();
                        done.map_err(at(&path))
                    }
                }
            }
        }
    }

    fn end(&self, disk: &dyn Disk) -> Result<(), Failure> {
        match self.task {
            Task::Delete => gone(disk.flush(above(&self.root))).map_err(at(&self.root)),
            Task::Copy { .. } | Task::Size => Ok(()),
        }
    }

    fn has_changed(&mut self) {
        if let Some(open) = self.open.last_mut() {
            open.has_changed = true;
        }
    }
}

/// A path below the root; an empty one is the root itself, without a slash at its end, which would
/// lead through a link.
fn below(root: &Path, path: &Path) -> PathBuf {
    if path.as_os_str().is_empty() {
        root.to_owned()
    } else {
        root.join(path)
    }
}

/// What is not there needs no deleting.
fn gone(done: io::Result<()>) -> io::Result<()> {
    match done {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        done => done,
    }
}
