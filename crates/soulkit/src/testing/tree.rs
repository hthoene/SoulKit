//! Folders in memory that can be cut off at any change.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::folders::{Disk, FileCopy, Found, Names, Piece};

/// The number of a node in [`State::nodes`].
type NodeNo = usize;
type Entries = BTreeMap<OsString, NodeNo>;

const ROOT: NodeNo = 0;
/// A piece of a file, so small that a file in a test has several.
const PIECE: usize = 16;

/// Folders in memory, as a [`Disk`] for tests of what a crash leaves behind. Clones share them.
///
/// Each change is a step: a folder made, a piece written, a flush, a rename, something deleted. The
/// tree can stop at any of them, and it knows what was flushed by then.
///
/// ```
/// use std::io;
/// use std::path::Path;
/// use soulkit::folders;
/// use soulkit::testing::Tree;
///
/// let file = Path::new("work/1.toml");
/// Tree::new().file(file, "old").cut_everywhere(
///     |tree| folders::write(tree, file, b"new"),
///     |tree, is_done| {
///         let found = tree.content(file);
///         assert!(found == b"new" || !is_done && found == b"old");
///     },
/// );
/// ```
#[derive(Clone, Debug, Default)]
pub struct Tree(Arc<Mutex<State>>);

/// What a crash takes with it. Which of it happens depends on the system and on luck, so work has to
/// stand all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loss {
    /// The program was killed: every change is there.
    Nothing,
    /// The power was gone, and with it all that was not flushed.
    Unflushed,
    /// The power was gone: the names are there, but of the files only what was flushed.
    Contents,
}

impl Loss {
    /// All of them.
    pub const ALL: [Self; 3] = [Self::Nothing, Self::Unflushed, Self::Contents];
}

#[derive(Clone, Debug)]
struct State {
    nodes: Vec<Node>,
    /// Names that were changed and not flushed, oldest first.
    pending: Vec<Change>,
    steps: usize,
    /// So many steps are done, the next one breaks off.
    cut_after: Option<usize>,
    is_cut: bool,
    /// This step fails, once.
    fail_at: Option<(usize, ErrorKind)>,
    /// The bytes that still fit.
    room: Option<usize>,
}

/// `now` is what programs see, `kept` what was flushed.
#[derive(Clone, Debug)]
enum Node {
    Folder {
        now: Entries,
        kept: Entries,
        /// Another disk begins here.
        disk: Option<u64>,
    },
    File {
        now: Vec<u8>,
        kept: Vec<u8>,
    },
    Foreign,
}

/// One change of names: folder, name, and what is there now. A rename has two, which last together.
#[derive(Clone, Debug)]
struct Change(Vec<(NodeNo, OsString, Option<NodeNo>)>);

impl Default for State {
    fn default() -> Self {
        Self {
            nodes: vec![Node::folder()],
            pending: Vec::new(),
            steps: 0,
            cut_after: None,
            is_cut: false,
            fail_at: None,
            room: None,
        }
    }
}

impl Tree {
    /// An empty tree on one disk.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a file, flushed and without steps, and the folders above it.
    ///
    /// # Panics
    ///
    /// If something else is there, as all functions that add.
    #[must_use]
    pub fn file(self, path: impl AsRef<Path>, content: impl AsRef<[u8]>) -> Self {
        let (now, kept) = (content.as_ref().to_vec(), content.as_ref().to_vec());
        self.add(path.as_ref(), Node::File { now, kept })
    }

    /// Adds an empty folder in the same way.
    #[must_use]
    pub fn folder(self, path: impl AsRef<Path>) -> Self {
        self.add(path.as_ref(), Node::folder())
    }

    /// Adds a link, or whatever else leads outside, in the same way.
    #[must_use]
    pub fn foreign(self, path: impl AsRef<Path>) -> Self {
        self.add(path.as_ref(), Node::Foreign)
    }

    /// Adds an empty folder on another disk, with a number from 1, in the same way.
    #[must_use]
    pub fn disk(self, path: impl AsRef<Path>, number: u64) -> Self {
        let node = Node::Folder {
            now: Entries::new(),
            kept: Entries::new(),
            disk: Some(number),
        };
        self.add(path.as_ref(), node)
    }

    /// Lets only so many more bytes fit.
    #[must_use]
    pub fn room(self, bytes: usize) -> Self {
        self.state().room = Some(bytes);
        self
    }

    /// Stops after so many steps: the next change breaks off, a file is half written then, and
    /// nothing works any more until [`restart`](Self::restart).
    #[must_use]
    pub fn cut_after(self, steps: usize) -> Self {
        self.state().cut_after = Some(steps);
        self
    }

    /// Lets the step with this number, from 1, fail and all others work.
    #[must_use]
    pub fn fail_at(self, step: usize, why: ErrorKind) -> Self {
        self.state().fail_at = Some((step, why));
        self
    }

    /// The number of steps since the start.
    pub fn steps(&self) -> usize {
        self.state().steps
    }

    /// Whether it has stopped at a cut.
    pub fn is_cut(&self) -> bool {
        self.state().is_cut
    }

    /// What the next start finds after a crash now, as a tree of its own without cut and failure.
    /// This one stays as it is.
    #[must_use]
    pub fn restart(&self, loss: Loss) -> Self {
        let mut state = self.state().clone();
        for node in &mut state.nodes {
            match (node, loss) {
                (Node::Folder { now, kept, .. }, Loss::Unflushed) => now.clone_from(kept),
                (Node::Folder { now, kept, .. }, _) => kept.clone_from(now),
                (Node::File { now, kept }, Loss::Nothing) => kept.clone_from(now),
                (Node::File { now, kept }, _) => now.clone_from(kept),
                (Node::Foreign, _) => {}
            }
        }
        state.pending.clear();
        state.steps = 0;
        state.cut_after = None;
        state.is_cut = false;
        state.fail_at = None;
        Self(Arc::new(Mutex::new(state)))
    }

    /// Does the work again and again on a tree like this one, cut off after no step, after one, and
    /// so on until it gets to its end. Each time `check` gets what the next start finds, for every
    /// [`Loss`], and whether the work had said that it is done. The work must do the same each time.
    ///
    /// # Panics
    ///
    /// If the work fails without a cut.
    #[allow(clippy::panic, reason = "work that fails shall end the test")]
    pub fn cut_everywhere<E: std::fmt::Display>(
        &self,
        work: impl Fn(&Self) -> Result<(), E>,
        check: impl Fn(&Self, bool),
    ) {
        for steps in 0.. {
            let tree = self.restart(Loss::Nothing).cut_after(steps);
            let done = work(&tree);
            for loss in Loss::ALL {
                check(&tree.restart(loss), done.is_ok());
            }
            match done {
                _ if tree.is_cut() => {}
                Ok(()) => return,
                Err(error) => panic!("the work fails by itself after {steps} steps: {error}"),
            }
        }
    }

    /// Whether something is there.
    pub fn has(&self, path: impl AsRef<Path>) -> bool {
        self.state().find(path.as_ref()).is_ok()
    }

    /// The content of a file.
    ///
    /// # Panics
    ///
    /// If there is no file.
    #[allow(clippy::panic, reason = "a missing file shall end the test")]
    pub fn content(&self, path: impl AsRef<Path>) -> Vec<u8> {
        let (state, path) = (self.state(), path.as_ref());
        match state.find(path).map(|no| &state.nodes[no]) {
            Ok(Node::File { now, .. }) => now.clone(),
            _ => panic!("{} is no file", path.display()),
        }
    }

    /// Everything below a folder with its path there: files with their content, folders and what is
    /// foreign with `None`. Empty if the folder is missing.
    pub fn below(&self, folder: impl AsRef<Path>) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        let state = self.state();
        let mut found = BTreeMap::new();
        let mut open: Vec<_> = state.find(folder.as_ref()).into_iter().collect();
        let mut paths = vec![PathBuf::new()];
        while let (Some(no), Some(path)) = (open.pop(), paths.pop()) {
            let Node::Folder { now, .. } = &state.nodes[no] else {
                continue;
            };
            for (name, &no) in now {
                let content = match &state.nodes[no] {
                    Node::File { now, .. } => Some(now.clone()),
                    Node::Folder { .. } | Node::Foreign => None,
                };
                found.insert(path.join(name), content);
                open.push(no);
                paths.push(path.join(name));
            }
        }
        found
    }

    #[allow(clippy::panic, reason = "a wrong tree shall end the test")]
    fn add(self, path: &Path, node: Node) -> Self {
        let mut state = self.state();
        let names: Vec<_> = names(path).map(OsStr::to_owned).collect();
        let mut folder = ROOT;
        let mut node = Some(node);
        for (depth, name) in names.iter().enumerate() {
            let is_last = depth + 1 == names.len();
            let next = state.nodes.len();
            let Node::Folder { now, kept, .. } = &mut state.nodes[folder] else {
                panic!("{} leads through no folder", path.display());
            };
            if let Some(&there) = now.get(name) {
                assert!(!is_last, "{} is there already", path.display());
                folder = there;
                continue;
            }
            now.insert(name.clone(), next);
            kept.insert(name.clone(), next);
            let new = if is_last { node.take() } else { None };
            state.nodes.push(new.unwrap_or_else(Node::folder));
            folder = next;
        }
        drop(state);
        self
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The state for a call that changes nothing.
    fn reading(&self) -> io::Result<MutexGuard<'_, State>> {
        let state = self.state();
        if state.is_cut { Err(cut()) } else { Ok(state) }
    }
}

impl Disk for Tree {
    fn look(&self, path: &Path) -> io::Result<Option<Found>> {
        let state = self.reading()?;
        let (no, disk) = match state.find_with_disk(path) {
            Ok(found) => found,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(Some(match &state.nodes[no] {
            Node::Folder { .. } => Found::Folder { disk },
            Node::File { now, .. } => Found::File {
                bytes: now.len() as u64,
            },
            Node::Foreign => Found::Foreign,
        }))
    }

    fn real(&self, path: &Path) -> io::Result<PathBuf> {
        self.reading()?.find(path)?;
        Ok(names(path).collect())
    }

    fn names(&self, folder: &Path) -> io::Result<Names> {
        let mut state = self.reading()?;
        let no = state.find(folder)?;
        let names: Vec<_> = state.entries(no)?.keys().cloned().map(Ok).collect();
        Ok(Box::new(names.into_iter()))
    }

    fn read(&self, file: &Path) -> io::Result<Vec<u8>> {
        let mut state = self.reading()?;
        let no = state.find(file)?;
        Ok(state.file(no)?.0.clone())
    }

    fn create(&self, file: &Path, content: &[u8]) -> io::Result<()> {
        let mut state = self.reading()?;
        let no = match state.find(file) {
            Ok(no) => {
                let old = std::mem::take(state.file(no)?.0).len();
                state.free(old);
                no
            }
            Err(_) => state.put(file, Node::empty_file())?,
        };
        state.write(no, content)?;
        state.step()?;
        let (now, kept) = state.file(no)?;
        kept.clone_from(now);
        Ok(())
    }

    fn copy(&self, from: &Path, to: &Path) -> io::Result<Box<dyn FileCopy>> {
        let mut state = self.reading()?;
        let no = state.find(from)?;
        let left = state.file(no)?.0.clone();
        let to = state.put(to, Node::empty_file())?;
        drop(state);
        let tree = self.clone();
        Ok(Box::new(TreeCopy { tree, left, to }))
    }

    fn make_folder(&self, folder: &Path) -> io::Result<()> {
        self.reading()?.put(folder, Node::folder()).map(|_| ())
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let mut state = self.reading()?;
        let node = state.find(from)?;
        let (old, new) = (state.place(from)?, state.place(to)?);
        if old.disk != new.disk {
            return Err(ErrorKind::CrossesDevices.into());
        }
        if let Ok(there) = state.find(to) {
            // As a file does with a file. A folder in the place of another one is a mistake.
            state.file(there)?;
            state.file(node)?;
        }
        state.step()?;
        let change = [
            (old.folder, old.name, None),
            (new.folder, new.name, Some(node)),
        ];
        state.change(change.into())
    }

    fn flush(&self, folder: &Path) -> io::Result<()> {
        let mut state = self.reading()?;
        let no = state.find(folder)?;
        state.entries(no)?;
        state.step()?;
        state.flush(no);
        Ok(())
    }

    fn remove_file(&self, file: &Path) -> io::Result<()> {
        let mut state = self.reading()?;
        let no = state.find(file)?;
        let bytes = match &state.nodes[no] {
            Node::File { now, .. } => now.len(),
            Node::Foreign => 0,
            Node::Folder { .. } => return Err(ErrorKind::IsADirectory.into()),
        };
        state.remove(file)?;
        state.free(bytes);
        Ok(())
    }

    fn remove_folder(&self, folder: &Path) -> io::Result<()> {
        let mut state = self.reading()?;
        let no = state.find(folder)?;
        if !state.entries(no)?.is_empty() {
            return Err(ErrorKind::DirectoryNotEmpty.into());
        }
        state.remove(folder)
    }
}

/// Where a name stands.
struct Place {
    folder: NodeNo,
    name: OsString,
    disk: u64,
}

impl State {
    fn find(&self, path: &Path) -> io::Result<NodeNo> {
        self.find_with_disk(path).map(|(no, _)| no)
    }

    fn find_with_disk(&self, path: &Path) -> io::Result<(NodeNo, u64)> {
        let (mut no, mut on) = (ROOT, 0);
        for name in names(path) {
            let Node::Folder { now, .. } = &self.nodes[no] else {
                return Err(ErrorKind::NotADirectory.into());
            };
            no = *now.get(name).ok_or(ErrorKind::NotFound)?;
            if let Node::Folder {
                disk: Some(disk), ..
            } = self.nodes[no]
            {
                on = disk;
            }
        }
        Ok((no, on))
    }

    fn place(&self, path: &Path) -> io::Result<Place> {
        let name = path.file_name().ok_or(ErrorKind::InvalidInput)?.to_owned();
        let (folder, disk) = self.find_with_disk(path.parent().unwrap_or(Path::new("")))?;
        Ok(Place { folder, name, disk })
    }

    fn entries(&mut self, no: NodeNo) -> io::Result<&mut Entries> {
        match &mut self.nodes[no] {
            Node::Folder { now, .. } => Ok(now),
            Node::File { .. } | Node::Foreign => Err(ErrorKind::NotADirectory.into()),
        }
    }

    /// What a file holds now, and what of it was flushed.
    fn file(&mut self, no: NodeNo) -> io::Result<(&mut Vec<u8>, &mut Vec<u8>)> {
        match &mut self.nodes[no] {
            Node::File { now, kept } => Ok((now, kept)),
            Node::Folder { .. } => Err(ErrorKind::IsADirectory.into()),
            Node::Foreign => Err(ErrorKind::InvalidInput.into()),
        }
    }

    /// Counts a step, or breaks off.
    fn step(&mut self) -> io::Result<()> {
        if self.cut_after == Some(self.steps) {
            self.is_cut = true;
            return Err(cut());
        }
        self.steps += 1;
        match self.fail_at {
            Some((step, why)) if step == self.steps => Err(why.into()),
            _ => Ok(()),
        }
    }

    /// Adds something where nothing is.
    fn put(&mut self, path: &Path, node: Node) -> io::Result<NodeNo> {
        let place = self.place(path)?;
        if self.entries(place.folder)?.contains_key(&place.name) {
            return Err(ErrorKind::AlreadyExists.into());
        }
        self.step()?;
        let no = self.nodes.len();
        self.nodes.push(node);
        self.change(vec![(place.folder, place.name, Some(no))])?;
        Ok(no)
    }

    fn remove(&mut self, path: &Path) -> io::Result<()> {
        let place = self.place(path)?;
        self.step()?;
        self.change(vec![(place.folder, place.name, None)])
    }

    fn change(&mut self, names: Vec<(NodeNo, OsString, Option<NodeNo>)>) -> io::Result<()> {
        for (folder, name, node) in &names {
            set(self.entries(*folder)?, name, *node);
        }
        self.pending.push(Change(names));
        Ok(())
    }

    /// Adds to a file. A cut, a failure or a full disk leaves half of it.
    fn write(&mut self, no: NodeNo, content: &[u8]) -> io::Result<()> {
        let fits = self.room.is_none_or(|room| content.len() <= room);
        let done = self.step().and(if fits {
            Ok(())
        } else {
            Err(ErrorKind::StorageFull.into())
        });
        let mut written = content.len();
        if done.is_err() {
            written = self.room.unwrap_or(written).min(written / 2);
        }
        if let Some(room) = &mut self.room {
            *room -= written;
        }
        self.file(no)?.0.extend_from_slice(&content[..written]);
        done
    }

    fn free(&mut self, bytes: usize) {
        if let Some(room) = &mut self.room {
            *room += bytes;
        }
    }

    /// Makes the names in a folder last. With a rename the names in its other folder last as well,
    /// up to that moment: no system keeps half a rename.
    fn flush(&mut self, folder: NodeNo) {
        let mut folders = vec![folder];
        let (mut lasting, mut waiting) = (Vec::new(), Vec::new());
        for change in std::mem::take(&mut self.pending).into_iter().rev() {
            if change.0.iter().any(|(no, ..)| folders.contains(no)) {
                folders.extend(change.0.iter().map(|(no, ..)| *no));
                lasting.push(change);
            } else {
                waiting.push(change);
            }
        }
        waiting.reverse();
        self.pending = waiting;
        for (folder, name, node) in lasting.into_iter().rev().flat_map(|change| change.0) {
            if let Node::Folder { kept, .. } = &mut self.nodes[folder] {
                set(kept, &name, node);
            }
        }
    }
}

impl Node {
    const fn folder() -> Self {
        Self::Folder {
            now: Entries::new(),
            kept: Entries::new(),
            disk: None,
        }
    }

    const fn empty_file() -> Self {
        Self::File {
            now: Vec::new(),
            kept: Vec::new(),
        }
    }
}

#[derive(Debug)]
struct TreeCopy {
    tree: Tree,
    left: Vec<u8>,
    to: NodeNo,
}

impl FileCopy for TreeCopy {
    fn piece(&mut self, at_most: u64) -> io::Result<Piece> {
        let at_most = usize::try_from(at_most).unwrap_or(PIECE).min(PIECE);
        let bytes = self.left.len().min(at_most);
        if bytes > 0 {
            let piece: Vec<_> = self.left.drain(..bytes).collect();
            self.tree.reading()?.write(self.to, &piece)?;
        }
        Ok(Piece {
            bytes: bytes as u64,
            is_shared: false,
        })
    }

    fn finish(&mut self) -> io::Result<()> {
        let mut state = self.tree.reading()?;
        state.step()?;
        let (now, kept) = state.file(self.to)?;
        kept.clone_from(now);
        Ok(())
    }
}

/// The names a path consists of. All paths begin at the root of the tree.
fn names(path: &Path) -> impl Iterator<Item = &OsStr> {
    path.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name),
        _ => None,
    })
}

fn set(entries: &mut Entries, name: &OsStr, node: Option<NodeNo>) {
    match node {
        Some(node) => entries.insert(name.to_owned(), node),
        None => entries.remove(name),
    };
}

fn cut() -> io::Error {
    io::Error::other("the tree was cut off")
}
