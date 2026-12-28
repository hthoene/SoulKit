//! Files into a plugin and out of it: [`Import`] and [`Export`] as buttons of a page.
//!
//! What comes in is hostile. It lies in a folder of its own under a name of our own until it is
//! whole and its checksum is right; only then the plugin reads it, and says what it would do. It is
//! gone as soon as that is done, given up, an hour old, or the plugin stops. All of it happens beside
//! the tick.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, Read as _, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use soulkit::message::Message;
use soulkit_api::panel::{Block, Mark, Pressed, Preview};
use soulkit_api::{Reason, Refused};

use super::Asker;
use super::speech::no;

mod bounds;
mod store;
#[cfg(test)]
mod tests;

pub use bounds::{Bounded, Bounds, plain_name};
pub use store::Files;
pub(super) use store::{PATIENCE, spawn};

use store::Temp;

type Reads = dyn Fn(&Upload) -> Result<Plan, Refused> + Send + Sync;
type Writes = dyn Fn(&mut Download<'_>) -> Result<(), Refused> + Send + Sync;
type Run = dyn FnOnce(&Upload) -> Result<Pressed, Refused> + Send;

/// A button that takes a file. The plugin reads it and says what it would do; that happens only
/// once a person has agreed.
///
/// ```
/// use std::sync::{Arc, Mutex};
/// use soulkit_api::panel::{Mark, Pressed};
/// use soulkit_server::panel::{Import, Plan};
///
/// let names = Arc::new(Mutex::new(Vec::new()));
/// Import::new("names", "Import names", ["txt"], 1 << 20, move |file| {
///     let new: Vec<String> = file.text()?.lines().map(str::to_owned).collect();
///     let names = Arc::clone(&names);
///     Ok(Plan::new(format!("{} names", new.len()), move |_| {
///         *names.lock().map_err(|_| soulkit_api::Refused::not_found("list"))? = new;
///         Ok(Pressed::text("The names are there."))
///     }))
/// })
/// .mark(Mark::Careful);
/// ```
#[must_use = "it belongs on a page"]
pub struct Import {
    block: Block,
    reads: Arc<Reads>,
}

/// A button that gives a file.
///
/// ```
/// use std::io::Write as _;
/// use soulkit_api::panel::Mark;
/// use soulkit_server::panel::Export;
///
/// Export::new("names", "Export names", "names.txt", |file| {
///     for name in ["Ada", "Max"] {
///         file.line(name)?;
///     }
///     Ok(())
/// })
/// .mark(Mark::Normal);
/// ```
#[must_use = "it belongs on a page"]
pub struct Export {
    block: Block,
    name: String,
    writes: Arc<Writes>,
}

impl Import {
    /// `kinds` are the endings it may have, in small letters and without a dot, `most` how many bytes.
    /// `reads` looks into a file that is whole, away from the tick, and changes nothing.
    pub fn new(
        id: &str,
        title: &str,
        kinds: impl IntoIterator<Item = &'static str>,
        most: u64,
        reads: impl Fn(&Upload) -> Result<Plan, Refused> + Send + Sync + 'static,
    ) -> Self {
        Self {
            block: Block::import(id, title, kinds, most),
            reads: Arc::new(reads),
        }
    }

    /// How much power a file gives; without that it is [`Mark::Power`]. A [plan](Plan::mark) can say
    /// more about one file.
    pub fn mark(self, mark: Mark) -> Self {
        self.block(|block| block.mark(mark))
    }

    /// Several files can be chosen at once. Each is read and agreed to for itself.
    pub fn several(self) -> Self {
        self.block(|block| block.with("several", true))
    }

    /// Says more on the page, such as a help.
    pub fn block(mut self, more: impl FnOnce(Block) -> Block) -> Self {
        self.block = more(self.block);
        self
    }
}

impl Export {
    /// `name` is how the file is called, and `writes` makes it, away from the tick.
    pub fn new(
        id: &str,
        title: &str,
        name: &str,
        writes: impl Fn(&mut Download<'_>) -> Result<(), Refused> + Send + Sync + 'static,
    ) -> Self {
        Self {
            block: Block::export(id, title),
            name: name.to_owned(),
            writes: Arc::new(writes),
        }
    }

    /// How much what is in it matters; without that it is [`Mark::Power`].
    pub fn mark(self, mark: Mark) -> Self {
        self.block(|block| block.mark(mark))
    }

    /// Says more on the page, such as a help.
    pub fn block(mut self, more: impl FnOnce(Block) -> Block) -> Self {
        self.block = more(self.block);
        self
    }
}

/// What a file would do, and how. Nothing has happened yet.
#[must_use = "nothing happens without it"]
pub struct Plan {
    preview: Preview,
    run: Box<Run>,
}

impl Plan {
    /// `text` says what would happen in one sentence, such as "212 prices, 30 change"; `run` does it
    /// once a person has agreed. Time has passed by then, so it looks again whether it still can.
    pub fn new(
        text: impl Into<String>,
        run: impl FnOnce(&Upload) -> Result<Pressed, Refused> + Send + 'static,
    ) -> Self {
        Self {
            preview: Preview::new(text),
            run: Box::new(run),
        }
    }

    /// Says more: what is unknown, what changes, and everything in the file that does more than one
    /// would think.
    pub fn blocks(mut self, blocks: Vec<Block>) -> Self {
        self.preview.blocks = Some(blocks);
        self
    }

    /// This file gives more power than others, such as one with commands in it.
    pub fn mark(mut self, mark: Mark) -> Self {
        self.preview.mark = Some(mark);
        self
    }
}

/// A file that has come in whole.
#[derive(Clone, Debug)]
pub struct Upload {
    name: String,
    bytes: u64,
    object: Option<String>,
    who: Asker,
    temp: Arc<Temp>,
}

impl Upload {
    /// What it is called where it comes from. Only to show it: never a path, never part of one.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// A name for a file of the plugin's own made of it, as [`plain_name`] says.
    pub fn plain_name(&self) -> Option<String> {
        plain_name(&self.name)
    }

    /// How many bytes it has.
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The object whose page it was given to.
    pub fn object(&self) -> Option<&str> {
        self.object.as_deref()
    }

    /// Who has sent it.
    pub const fn who(&self) -> &Asker {
        &self.who
    }

    /// Where it lies for now. It is deleted by itself; what shall stay is copied.
    pub fn path(&self) -> &Path {
        self.temp.path()
    }

    /// Reads it from the beginning. If it is packed, only with [`Bounds`].
    pub fn open(&self) -> Result<BufReader<File>, Refused> {
        let file = File::open(self.path());
        Ok(BufReader::new(file.map_err(|why| self.unreadable(why))?))
    }

    /// All of it as text.
    pub fn text(&self) -> Result<String, Refused> {
        let mut text = String::new();
        let read = self.open()?.read_to_string(&mut text);
        read.map_err(|why| self.unreadable(why))?;
        // Spreadsheets put this in front of it.
        Ok(match text.strip_prefix('\u{feff}') {
            Some(rest) => rest.to_owned(),
            None => text,
        })
    }

    /// The refusal of a file that is not what it should be.
    #[allow(clippy::unused_self, reason = "it is about this file")]
    pub fn unreadable(&self, why: impl fmt::Display) -> Refused {
        let message = Message::new("common.panel.file.unreadable").arg(why.to_string());
        no(Reason::Invalid, &message)
    }
}

/// A file on its way out. It is written to like any other.
pub struct Download<'a> {
    file: &'a mut dyn Write,
    object: Option<&'a str>,
    who: &'a Asker,
}

impl Download<'_> {
    /// The object whose page it is asked for on.
    pub const fn object(&self) -> Option<&str> {
        self.object
    }

    /// Who wants to have it.
    pub const fn who(&self) -> &Asker {
        self.who
    }

    /// Writes a line of text.
    pub fn line(&mut self, text: &str) -> Result<(), Refused> {
        writeln!(self, "{text}").map_err(|why| unwritten(&why))
    }
}

impl Write for Download<'_> {
    fn write(&mut self, content: &[u8]) -> io::Result<usize> {
        self.file.write(content)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn unwritten(why: &io::Error) -> Refused {
    let message = Message::new("common.panel.file.unwritten").arg(why.to_string());
    no(Reason::NotSaved, &message)
}

/// The buttons for files of one page, on their way into [`Files`].
#[derive(Debug, Default)]
pub struct Buttons {
    imports: BTreeMap<String, Import>,
    exports: BTreeMap<String, Export>,
}

impl Buttons {
    /// Takes it, and gives its block for the page.
    pub fn import(&mut self, import: Import) -> Block {
        let block = import.block.clone();
        self.imports.insert(block.id().to_owned(), import);
        block
    }

    /// Takes it, and gives its block for the page.
    pub fn export(&mut self, export: Export) -> Block {
        let block = export.block.clone();
        self.exports.insert(block.id().to_owned(), export);
        block
    }
}

macro_rules! shown {
    ($($type:ident $(<$life:lifetime>)?: |$this:ident| $what:expr;)*) => {$(
        impl fmt::Debug for $type $(<$life>)? {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let $this = self;
                f.debug_tuple(stringify!($type)).field(&$what).finish()
            }
        }
    )*};
}
shown! {
    Import: |this| this.block.id();
    Export: |this| this.block.id();
    Plan: |this| this.preview;
    Download<'_>: |this| this.object;
}

/// Where files lie that are neither done nor given up.
const FOLDER: &str = ".files";

/// The folder in that of the plugin.
fn folder() -> Result<PathBuf, Refused> {
    let folder = soulshale_plugin::data_dir();
    let folder = folder.map_err(|why| {
        let message = Message::new("common.panel.file.no-folder").arg(why.to_string());
        no(Reason::Closed, &message)
    });
    Ok(folder?.join(FOLDER))
}
