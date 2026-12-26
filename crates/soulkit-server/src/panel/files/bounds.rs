//! Reading what somebody has packed, and names somebody has given.

use std::cell::Cell;
use std::io::{self, Read};

use soulkit::message::Message;
use soulkit_api::{Reason, Refused};

use super::super::speech::{no, told};

/// How much a packed file may turn into. A small one can become endless, so whoever unpacks counts:
/// bytes with [`read`](Self::read), what is in an archive with [`entry`](Self::entry), and what lies
/// in each other with [`deeper`](Self::deeper). Nothing of an archive is ever written to a path that
/// stands in it.
///
/// ```
/// use std::io::Read as _;
/// use soulkit_server::panel::Bounds;
///
/// let bounds = Bounds::new(1000);
/// // Around whatever unpacks, such as a `GzDecoder`.
/// let mut endless = bounds.read(std::io::repeat(0));
/// assert!(endless.read_to_end(&mut Vec::new()).is_err());
/// ```
#[derive(Clone, Debug)]
pub struct Bounds {
    bytes: Cell<u64>,
    entries: Cell<u32>,
    depth: Cell<u32>,
}

impl Bounds {
    /// At most so many bytes in all, 10,000 entries, 16 deep.
    pub const fn new(bytes: u64) -> Self {
        Self {
            bytes: Cell::new(bytes),
            entries: Cell::new(10_000),
            depth: Cell::new(16),
        }
    }

    /// At most so many entries in all.
    #[must_use]
    pub fn entries(self, most: u32) -> Self {
        self.entries.set(most);
        self
    }

    /// At most so deep in each other.
    #[must_use]
    pub fn depth(self, most: u32) -> Self {
        self.depth.set(most);
        self
    }

    /// Reads from this, and fails once there is more than all that is read so may have.
    pub const fn read<R: Read>(&self, unpacks: R) -> Bounded<'_, R> {
        Bounded {
            bounds: self,
            unpacks,
        }
    }

    /// There is one more entry.
    pub fn entry(&self) -> Result<(), Refused> {
        let left = self.entries.get().checked_sub(1);
        self.entries
            .set(left.ok_or_else(|| too("common.panel.file.many-entries"))?);
        Ok(())
    }

    /// Looks into something that lies in something else.
    pub fn deeper<T>(&self, look: impl FnOnce() -> Result<T, Refused>) -> Result<T, Refused> {
        let left = self.depth.get();
        let below = left
            .checked_sub(1)
            .ok_or_else(|| too("common.panel.file.too-deep"))?;
        self.depth.set(below);
        let seen = look();
        self.depth.set(left);
        seen
    }
}

fn too(key: &'static str) -> Refused {
    no(Reason::Limit, &Message::new(key))
}

/// Something that is read within [`Bounds`].
#[derive(Debug)]
pub struct Bounded<'a, R> {
    bounds: &'a Bounds,
    unpacks: R,
}

impl<R: Read> Read for Bounded<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.unpacks.read(buffer)?;
        let bytes = u64::try_from(count).unwrap_or(u64::MAX);
        let left = self.bounds.bytes.get().checked_sub(bytes);
        self.bounds.bytes.set(
            left.ok_or_else(|| {
                io::Error::other(told(&Message::new("common.panel.file.too-long")))
            })?,
        );
        Ok(count)
    }
}

/// How many letters a plain name has at most.
const MOST_NAME: usize = 100;
/// Devices of Windows, whatever their ending is.
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

/// Signs that turn what stands around them, so that a name looks like another one.
pub(super) const fn turns(letter: char) -> bool {
    matches!(letter, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// A name a file can have on every system, made of what somebody has typed: without folders, hidden
/// files, devices and signs with a meaning. `None`: nothing is left of it. Whether there is such a
/// file already is for whoever writes it.
///
/// ```
/// use soulkit_server::panel::plain_name;
///
/// assert_eq!(plain_name("../../ops.json").as_deref(), Some("ops.json"));
/// assert_eq!(plain_name("C:\\my: castle?.schem").as_deref(), Some("my_ castle_.schem"));
/// assert_eq!(plain_name("con.txt"), None);
/// ```
pub fn plain_name(typed: &str) -> Option<String> {
    let last = typed.rsplit(['/', '\\']).next().unwrap_or_default();
    let letters = last.chars().filter(|c| !c.is_control() && !turns(*c));
    let plain = |c: char| if "<>:\"|?*".contains(c) { '_' } else { c };
    let name: String = letters.map(plain).collect();
    let name = name.trim_start_matches(['.', ' ']);
    // The ending stays if the name is too long.
    let (start, ending) = name
        .rfind('.')
        .filter(|at| name.len() - at <= 16)
        .map_or((name, ""), |at| name.split_at(at));
    let most = MOST_NAME - ending.chars().count();
    let name = start.chars().take(most).collect::<String>() + ending;
    let name = name.trim_end_matches(['.', ' ']);
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_lowercase();
    let numbered = stem
        .strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"));
    let is_numbered = numbered.is_some_and(|rest| {
        let mut rest = rest.chars();
        let is_number = |c: char| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³');
        rest.next().is_some_and(is_number) && rest.next().is_none()
    });
    let is_device = DEVICES.contains(&&*stem) || is_numbered;
    (!name.is_empty() && !is_device).then(|| name.to_owned())
}
