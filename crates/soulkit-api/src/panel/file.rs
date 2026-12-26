//! Files, piece by piece into a plugin and out of it.

use super::{Block, Mark};
use crate::value::{Bytes, Wrong};

crate::record! {
    /// What somebody wants to bring in, and where.
    #[non_exhaustive]
    pub struct Incoming {
        /// The page.
        page: String,
        /// The object, on a page that has some.
        object: Option<String>,
        /// The block of the kind `import`.
        block: String,
        /// The name of the file, as it is called where it comes from. It is only a text to show, and
        /// may be anything, also a path.
        name: String,
        /// How many bytes it has.
        bytes: u64,
    }
}

impl Incoming {
    /// A file with this name and size for a block of a page.
    pub fn new(
        page: impl Into<String>,
        block: impl Into<String>,
        name: impl Into<String>,
        bytes: u64,
    ) -> Self {
        Self {
            page: page.into(),
            object: None,
            block: block.into(),
            name: name.into(),
            bytes,
        }
    }
}

crate::record! {
    /// A part of a file.
    pub struct Piece {
        /// How many bytes come before it.
        at: u64,
        /// What is in it, at most [`MOST_PIECE`](super::MOST_PIECE) bytes.
        bytes: Bytes,
    }
}

crate::record! {
    /// One step of a file on its way into a plugin: it has `begin`, or `piece`, or `checksum`, or
    /// `cancel`. Nothing changes by it; the button is what does that, with [`file`](super::Press::file).
    #[non_exhaustive]
    pub struct Import {
        /// The number of this file, 1 to 64 letters the asking side makes up and uses once.
        id: String,
        /// Whether it would be taken. Again with the same number: how much of it is there.
        begin: Option<Incoming>,
        /// The next part.
        piece: Option<Piece>,
        /// All of it was sent. This is its SHA-256 in hexadecimal digits. The same is asked again
        /// until the answer has a preview.
        checksum: Option<String>,
        /// It is not wanted any more. Of one nobody knows that is no mistake.
        cancel: bool = false,
    }
}

impl Import {
    fn none(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            begin: None,
            piece: None,
            checksum: None,
            cancel: false,
        }
    }

    /// Asks whether this file would be taken, and announces it.
    pub fn begin(id: impl Into<String>, file: Incoming) -> Self {
        Self {
            begin: Some(file),
            ..Self::none(id)
        }
    }

    /// Hands over the next part.
    pub fn piece(id: impl Into<String>, at: u64, bytes: Vec<u8>) -> Self {
        let bytes = Bytes(bytes);
        Self {
            piece: Some(Piece { at, bytes }),
            ..Self::none(id)
        }
    }

    /// Says that this was all, and asks for the preview.
    pub fn end(id: impl Into<String>, checksum: impl Into<String>) -> Self {
        Self {
            checksum: Some(checksum.into()),
            ..Self::none(id)
        }
    }

    /// Gives it up.
    pub fn cancel(id: impl Into<String>) -> Self {
        Self {
            cancel: true,
            ..Self::none(id)
        }
    }

    /// Whether it is exactly one step.
    pub fn verify(&self) -> Result<(), Wrong> {
        let steps = [
            self.begin.is_some(),
            self.piece.is_some(),
            self.checksum.is_some(),
            self.cancel,
        ];
        one_of(&steps, "it has begin, or piece, or checksum, or cancel")
    }
}

fn one_of(steps: &[bool], what: &str) -> Result<(), Wrong> {
    let is_one = steps.iter().filter(|is| **is).count() == 1;
    is_one.then_some(()).ok_or_else(|| Wrong::new(what))
}

crate::record! {
    /// What a file would do, said by the plugin that has read it. Nothing has changed yet.
    #[non_exhaustive]
    pub struct Preview {
        /// A sentence, such as "212 prices, 30 change".
        text: String,
        /// More about it.
        blocks: Option<Vec<Block>>,
        /// How much power this file gives, if that is more than its block says.
        mark: Option<Mark>,
    }
}

impl Preview {
    /// Says in one sentence what would happen.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            blocks: None,
            mark: None,
        }
    }
}

crate::record! {
    /// The answer of `import`.
    #[non_exhaustive]
    pub struct Taken {
        /// So many bytes are there. The next piece begins here, whatever was sent before.
        at: u64,
        /// What the file would do. Missing after `checksum`: the plugin still reads it.
        preview: Option<Preview>,
    }
}

impl Taken {
    /// So much is there.
    pub const fn new(at: u64) -> Self {
        Self { at, preview: None }
    }
}

crate::record! {
    /// What somebody wants to have as a file.
    #[non_exhaustive]
    pub struct Outgoing {
        /// The page.
        page: String,
        /// The object, on a page that has some.
        object: Option<String>,
        /// The block of the kind `export`.
        block: String,
    }
}

impl Outgoing {
    /// The file of a block of a page.
    pub fn new(page: impl Into<String>, block: impl Into<String>) -> Self {
        Self {
            page: page.into(),
            object: None,
            block: block.into(),
        }
    }
}

crate::record! {
    /// One step of a file on its way out of a plugin: it has `begin`, or `at`, or `cancel`.
    #[non_exhaustive]
    pub struct Export {
        /// The number of this file, as for [`Import`].
        id: String,
        /// Makes the file.
        begin: Option<Outgoing>,
        /// The part that begins after so many bytes.
        at: Option<u64>,
        /// It is not wanted any more, or was received. Of one nobody knows that is no mistake.
        cancel: bool = false,
    }
}

impl Export {
    /// Makes the file.
    pub fn begin(id: impl Into<String>, file: Outgoing) -> Self {
        Self {
            id: id.into(),
            begin: Some(file),
            at: None,
            cancel: false,
        }
    }

    /// Asks for the part that begins here.
    pub fn at(id: impl Into<String>, at: u64) -> Self {
        Self {
            id: id.into(),
            begin: None,
            at: Some(at),
            cancel: false,
        }
    }

    /// The file is not needed any more.
    pub fn cancel(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            begin: None,
            at: None,
            cancel: true,
        }
    }

    /// Whether it is exactly one step.
    pub fn verify(&self) -> Result<(), Wrong> {
        let steps = [self.begin.is_some(), self.at.is_some(), self.cancel];
        one_of(&steps, "it has begin, or at, or cancel")
    }
}

crate::record! {
    /// A file that is ready to be fetched.
    pub struct Whole {
        /// How it is called.
        name: String,
        /// How many bytes it has.
        bytes: u64,
        /// Its SHA-256 in hexadecimal digits.
        checksum: String,
    }
}

crate::record! {
    /// The answer of `export`.
    #[non_exhaustive]
    pub struct Given {
        /// The file. Missing: the plugin still makes it, and the same is asked again.
        file: Option<Whole>,
        /// The part that was asked for, at most [`MOST_PIECE`](super::MOST_PIECE) bytes. The next one
        /// begins behind it, until there are as many as the file has.
        piece: Option<Bytes>,
    }
}

impl Given {
    /// It is still being made.
    pub const fn new() -> Self {
        Self {
            file: None,
            piece: None,
        }
    }
}

impl Default for Given {
    fn default() -> Self {
        Self::new()
    }
}
