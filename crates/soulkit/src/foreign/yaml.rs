//! YAML piece by piece, each with its line. Nothing but the present piece is in memory, except what
//! a file wants to use again under another name.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use saphyr_parser::{Event, Parser, ScalarStyle, ScanError, Span, StrInput, Tag};

use crate::message::Message;

/// How deep lists and maps may lie in each other.
const MAX_DEPTH: usize = 64;

/// Pieces a file may repeat by names (`*name`), so that a short one cannot grow without end.
const MAX_REPEATED: usize = 1_000_000;

/// Bytes of a key. Beyond 1,024 characters YAML does not find it again.
const MAX_KEY: usize = 1000;

/// Why a file cannot be used, and in which line.
#[derive(Debug)]
pub struct Damage {
    /// The line, counted from 1; 0 if there is none.
    pub line: usize,
    /// What is wrong there.
    pub what: Message,
}

/// A piece of a file.
#[derive(Clone, Debug)]
pub enum Piece<'a> {
    /// A single value or a key.
    Text(Text<'a>),
    /// The beginning of a list.
    List,
    /// The beginning of a map, whose keys and values take turns.
    Map,
    /// Of a list or a map.
    End,
}

/// A single value, as text.
#[derive(Clone, Debug)]
pub struct Text<'a> {
    /// The text without quotes.
    pub content: Cow<'a, str>,
    /// Whether it stands there without quotes.
    is_plain: bool,
    tag: Option<Box<str>>,
}

/// A piece and its line.
pub type Placed<'a> = (Piece<'a>, usize);

/// A value with everything in it.
pub type Node<'a> = Vec<Placed<'a>>;

/// Reads a file from its beginning to its end.
///
/// ```
/// use soulkit::foreign::yaml::{Piece, Yaml};
///
/// let mut yaml = Yaml::new("size: 42\nblocks: [stone, dirt]\n");
/// assert!(matches!(yaml.begin(), Ok(Some((Piece::Map, 1)))));
/// let (key, line) = yaml.key().ok().flatten().unwrap();
/// assert_eq!((&*key.content, line), ("size", 1));
/// ```
pub struct Yaml<'a> {
    parser: Parser<'a, StrInput<'a>>,
    /// Values with a name, by the parser's number for it.
    named: HashMap<usize, Rc<Node<'a>>>,
    /// Values that are gone through once more, and how far.
    repeats: Vec<(Rc<Node<'a>>, usize)>,
    repeated: usize,
    depth: usize,
}

impl fmt::Debug for Yaml<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Yaml").finish_non_exhaustive()
    }
}

impl Damage {
    /// With a text that needs no arguments.
    pub fn new(line: usize, key: &'static str) -> Self {
        Self {
            line,
            what: Message::new(key),
        }
    }
}

impl From<ScanError> for Damage {
    fn from(error: ScanError) -> Self {
        Self {
            line: error.marker().line(),
            what: Message::new("common.config.syntax").arg(error.info().to_owned()),
        }
    }
}

impl Text<'_> {
    /// Whether it says that there is nothing.
    pub fn is_nothing(&self) -> bool {
        self.is_plain
            && self.tag.is_none()
            && matches!(&*self.content, "" | "~" | "null" | "Null" | "NULL")
    }

    /// Whether it stands there without quotes, so that it can be a number or a word with a meaning.
    pub const fn is_plain(&self) -> bool {
        self.is_plain && self.tag.is_none()
    }

    /// Its type as the file gives it, such as `!!str`.
    pub fn tag(&self) -> Option<&str> {
        self.tag.as_deref()
    }
}

impl<'a> Yaml<'a> {
    /// Nothing is read before [`Self::begin`].
    pub fn new(text: &'a str) -> Self {
        Self {
            parser: Parser::new_from_str(text),
            named: HashMap::new(),
            repeats: Vec::new(),
            repeated: 0,
            depth: 0,
        }
    }

    /// The beginning of the file's only value; `None` if it has none.
    pub fn begin(&mut self) -> Result<Option<Placed<'a>>, Damage> {
        loop {
            match self.event()? {
                (Event::StreamStart | Event::DocumentStart(_) | Event::Nothing, _) => {}
                (Event::StreamEnd | Event::DocumentEnd, _) => return Ok(None),
                event => return self.piece(event).map(Some),
            }
        }
    }

    /// Makes sure that nothing follows.
    pub fn finish(&mut self) -> Result<(), Damage> {
        loop {
            match self.event()? {
                (Event::DocumentEnd | Event::Nothing, _) => {}
                (Event::StreamEnd, _) => return Ok(()),
                (_, line) => return Err(Damage::new(line, "common.yaml.several")),
            }
        }
    }

    /// The next piece within a list or a map.
    pub fn next_piece(&mut self) -> Result<Placed<'a>, Damage> {
        while let Some((node, at)) = self.repeats.last_mut() {
            if let Some(piece) = node.get(*at) {
                *at += 1;
                let piece = piece.clone();
                self.count(&piece)?;
                return Ok(piece);
            }
            self.repeats.pop();
        }
        let event = self.event()?;
        self.piece(event)
    }

    /// The next key of a map with its line; `None` at the end of the map.
    pub fn key(&mut self) -> Result<Option<(Text<'a>, usize)>, Damage> {
        match self.next_piece()? {
            (Piece::Text(key), line) => check_key(&key, line).map(|()| Some((key, line))),
            (Piece::End, _) => Ok(None),
            (_, line) => Err(Damage::new(line, "common.yaml.not-key")),
        }
    }

    /// Everything that belongs to the value beginning with this piece.
    pub fn node(&mut self, first: Placed<'a>) -> Result<Node<'a>, Damage> {
        let mut depth = 0;
        let mut node = Vec::new();
        let mut piece = first;
        loop {
            match piece.0 {
                Piece::Text(_) => {}
                Piece::List | Piece::Map => depth += 1,
                Piece::End => depth -= 1,
            }
            node.push(piece);
            if depth == 0 {
                return Ok(node);
            }
            piece = self.next_piece()?;
        }
    }

    fn event(&mut self) -> Result<(Event<'a>, usize), Damage> {
        match self.parser.next_event() {
            Some(event) => {
                let (event, Span { start, .. }) = event?;
                Ok((event, start.line()))
            }
            None => Ok((Event::StreamEnd, 0)),
        }
    }

    /// Turns an event into a piece. A value with a name is read as a whole to be found again.
    fn piece(&mut self, (event, line): (Event<'a>, usize)) -> Result<Placed<'a>, Damage> {
        let (piece, name) = match event {
            Event::Scalar(text, style, name, tag) => {
                let text = Text {
                    content: text,
                    is_plain: style == ScalarStyle::Plain,
                    tag: tag.map(|tag| written(&tag)),
                };
                (Piece::Text(text), name)
            }
            Event::SequenceStart(name, _) => (Piece::List, name),
            Event::MappingStart(name, _) => (Piece::Map, name),
            Event::SequenceEnd | Event::MappingEnd => (Piece::End, 0),
            Event::Alias(name) => {
                // Unknown while the value it names is still being read, so it cannot hold itself.
                let node = self.named.get(&name).cloned();
                let node = node.ok_or_else(|| Damage::new(line, "common.yaml.not-named"))?;
                self.repeat(node, line)?;
                return self.next_piece();
            }
            _ => return Err(Damage::new(line, "common.yaml.several")),
        };
        let first = (piece, line);
        self.count(&first)?;
        if name == 0 {
            return Ok(first);
        }
        let node = Rc::new(self.node(first)?);
        self.named.insert(name, Rc::clone(&node));
        self.repeat(node, line)?;
        self.next_piece()
    }

    /// Goes through a value once more before reading on.
    fn repeat(&mut self, node: Rc<Node<'a>>, line: usize) -> Result<(), Damage> {
        self.repeated += node.len();
        if self.repeated > MAX_REPEATED {
            return Err(Damage::new(line, "common.yaml.too-many-repeats"));
        }
        self.repeats.push((node, 0));
        Ok(())
    }

    fn count(&mut self, (piece, line): &Placed<'a>) -> Result<(), Damage> {
        match piece {
            Piece::Text(_) => {}
            Piece::List | Piece::Map => self.depth += 1,
            Piece::End => self.depth = self.depth.saturating_sub(1),
        }
        if self.depth > MAX_DEPTH {
            return Err(Damage::new(*line, "common.yaml.too-deep"));
        }
        Ok(())
    }
}

/// `<<` would add values from elsewhere in the file. Nobody would notice that they are missing.
fn check_key(key: &Text<'_>, line: usize) -> Result<(), Damage> {
    if key.is_plain && key.content == "<<" {
        return Err(Damage::new(line, "common.yaml.merge"));
    }
    if key.content.len() > MAX_KEY {
        return Err(Damage::new(line, "common.yaml.long-key"));
    }
    Ok(())
}

fn written(tag: &Tag) -> Box<str> {
    if tag.is_yaml_core_schema() {
        format!("!!{}", tag.suffix).into()
    } else {
        format!("!<{}{}>", tag.handle, tag.suffix).into()
    }
}
