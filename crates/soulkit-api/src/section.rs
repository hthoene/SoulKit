//! Blocks by the section, 16 x 16 x 16 of them.

use std::collections::BTreeMap;
use std::fmt;

use soulshale_plugin::BlockState;
use soulshale_plugin::calls::Data;

use crate::record::Reader;
use crate::value::{Bytes, Field, Fields, Form, Unknown, Value, Wrong};

/// Blocks of a section.
pub const BLOCKS: usize = 4096;

/// The number that stands for "leave this block as it is".
const KEEP: u16 = u16::MAX;

const PALETTE: &str = "palette";
const INDICES: &str = "blocks";

/// The place of a block in a section, each number from 0 to 15: the order of the server.
///
/// ```
/// assert_eq!(soulkit_api::section::index(1, 0, 0), 1);
/// assert_eq!(soulkit_api::section::index(0, 0, 1), 16);
/// assert_eq!(soulkit_api::section::index(15, 15, 15), 4095);
/// ```
pub const fn index(x: u8, y: u8, z: u8) -> usize {
    // Too large numbers wrap around in place of leading to a neighbour.
    ((y & 15) as usize) << 8 | ((z & 15) as usize) << 4 | (x & 15) as usize
}

/// The blocks of a section, or what each shall become; a block without a state stays as it is.
///
/// ```
/// use soulkit_api::Section;
/// use soulkit_api::section::index;
/// use soulshale_plugin::BlockState;
///
/// let (stone, dirt) = (BlockState(1), BlockState(10));
/// // Dirt above stone, and the lowest layer stays.
/// let section = Section::from_fn(|at| match at {
///     0..256 => None,
///     256..2048 => Some(stone),
///     _ => Some(dirt),
/// });
/// assert_eq!(section.get(index(3, 12, 5)), Some(dirt));
/// assert_eq!(section.get(index(3, 0, 5)), None);
/// assert!(section.has_gaps() && !Section::of(stone).has_gaps());
/// ```
///
/// As fields it is `palette`, the numbers of the block states, and `blocks`, two bytes for each
/// block with its place in the palette, the lower one first, or 65535 for a block that stays.
/// `blocks` is missing if the palette has at most one entry: then all blocks have that state, or all
/// stay. The numbers hold until the server stops, for all of its plugins.
#[derive(Clone, PartialEq, Eq)]
pub struct Section {
    palette: Vec<u32>,
    /// Empty if there is one state at most.
    indices: Vec<u8>,
}

impl fmt::Debug for Section {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Section")
            .field(PALETTE, &self.palette)
            .finish_non_exhaustive()
    }
}

impl Section {
    /// A section that is all of one state.
    pub fn of(state: BlockState) -> Self {
        Self {
            palette: vec![state.0],
            indices: Vec::new(),
        }
    }

    /// A section in which every block stays as it is.
    pub const fn unchanged() -> Self {
        Self {
            palette: Vec::new(),
            indices: Vec::new(),
        }
    }

    /// Asks for the state of each block, in the order of [`index`]; `None` leaves it as it is.
    pub fn from_fn(state: impl FnMut(usize) -> Option<BlockState>) -> Self {
        let states: Vec<Option<u32>> = (0..BLOCKS).map(state).map(|s| s.map(|s| s.0)).collect();
        let mut palette = Vec::new();
        for (at, state) in states.iter().enumerate() {
            // Neighbours are mostly the same.
            if at == 0 || states.get(at - 1) != Some(state) {
                palette.extend(*state);
            }
        }
        palette.sort_unstable();
        palette.dedup();
        let has_gaps = states.contains(&None);
        if palette.len() <= usize::from(!has_gaps) {
            return Self {
                palette,
                indices: Vec::new(),
            };
        }
        let (mut last, mut indices) = ((None, KEEP), Vec::with_capacity(2 * BLOCKS));
        for state in states {
            if state != last.0 {
                let place = state.and_then(|state| palette.binary_search(&state).ok());
                let place = place.and_then(|place| u16::try_from(place).ok());
                last = (state, place.unwrap_or(KEEP));
            }
            indices.extend(last.1.to_le_bytes());
        }
        Self { palette, indices }
    }

    /// A section from its palette and its blocks in the form of the fields; `blocks` may be empty
    /// where the field may be missing.
    pub fn from_raw(palette: Vec<u32>, blocks: Vec<u8>) -> Result<Self, Wrong> {
        let states = palette.len();
        if states > BLOCKS {
            let what = format!("{states} states for {BLOCKS} blocks");
            return Err(Wrong::new(what).within(PALETTE));
        }
        if blocks.is_empty() && states <= 1 {
            let indices = blocks;
            return Ok(Self { palette, indices });
        }
        if blocks.len() != 2 * BLOCKS {
            let what = format!("{} bytes, not {}", blocks.len(), 2 * BLOCKS);
            return Err(Wrong::new(what).within(INDICES));
        }
        let all = blocks
            .as_chunks()
            .0
            .iter()
            .map(|&at| u16::from_le_bytes(at));
        let highest = all.filter(|&at| at != KEEP).max();
        if let Some(highest) = highest.filter(|&at| usize::from(at) >= states) {
            let what = format!("place {highest} in a palette of {states}");
            return Err(Wrong::new(what).within(INDICES));
        }
        let indices = blocks;
        Ok(Self { palette, indices })
    }

    /// The numbers of the block states in it, some of which may occur in no block.
    pub fn palette(&self) -> &[u32] {
        &self.palette
    }

    /// Two bytes for each block as in the field; empty if all are the same.
    pub fn blocks(&self) -> &[u8] {
        &self.indices
    }

    /// Palette and blocks, for [`from_raw`](Self::from_raw).
    pub fn into_raw(self) -> (Vec<u32>, Vec<u8>) {
        (self.palette, self.indices)
    }

    /// The state of a block by its [`index`]; `None` if it stays as it is, and beyond the section.
    pub fn get(&self, index: usize) -> Option<BlockState> {
        let state = if self.indices.is_empty() {
            self.palette.first().filter(|_| index < BLOCKS)
        } else {
            let place = *self.indices.as_chunks().0.get(index)?;
            // 65535 is behind every palette.
            self.palette.get(usize::from(u16::from_le_bytes(place)))
        };
        state.copied().map(BlockState)
    }

    /// Whether some blocks stay as they are.
    pub fn has_gaps(&self) -> bool {
        if self.indices.is_empty() {
            return self.palette.is_empty();
        }
        self.indices.as_chunks().0.contains(&KEEP.to_le_bytes())
    }
}

impl Fields for Section {}

impl Value for Section {
    fn form() -> Form {
        let field = |name, about, form, missing| Field {
            name,
            about,
            form,
            missing,
        };
        let mut form = Form::new("blocks of a section");
        form.fields = (
            ".".to_owned(),
            vec![
                field(
                    PALETTE,
                    "Numbers of block states, at most 4096. None: all blocks stay as they are.",
                    Vec::<u32>::form(),
                    None,
                ),
                field(
                    INDICES,
                    "8192 bytes: for each block, x first, then z, then y, its place in the palette \
                     as two bytes, the lower one first. 65535 leaves a block as it is. Missing if \
                     the palette has at most one entry, which then holds for all blocks.",
                    Bytes::form(),
                    Some(String::new()),
                ),
            ],
        );
        form
    }

    fn into_data(self) -> Data {
        let mut fields = BTreeMap::from([(PALETTE.to_owned(), self.palette.into_data())]);
        if !self.indices.is_empty() {
            fields.insert(INDICES.to_owned(), Data::Bytes(self.indices));
        }
        Data::Fields(fields)
    }

    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong> {
        let reader = Reader::new(data, &[PALETTE, INDICES], unknown)?;
        let blocks: Option<Bytes> = reader.take(INDICES)?;
        let blocks = blocks.unwrap_or_default().0;
        Self::from_raw(reader.take(PALETTE)?, blocks)
    }

    fn size(&self) -> usize {
        32 + self.palette.size() + self.indices.len()
    }
}

/// Some of the blocks of a section: 512 bytes, one bit for each block in the order of [`index`],
/// the lowest bit of a byte first.
///
/// ```
/// use soulkit_api::Places;
///
/// let mut places = Places::NONE;
/// places.insert(17);
/// assert!(places.contains(17) && !places.contains(18) && Places::ALL.contains(4095));
/// assert_eq!(places.iter().collect::<Vec<_>>(), [17]);
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Places(pub [u8; BLOCKS / 8]);

impl fmt::Debug for Places {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Places({} blocks)", self.iter().count())
    }
}

impl Places {
    /// No block.
    pub const NONE: Self = Self([0; BLOCKS / 8]);
    /// All blocks.
    pub const ALL: Self = Self([u8::MAX; BLOCKS / 8]);

    /// Whether a block is among them.
    pub fn contains(&self, index: usize) -> bool {
        let byte = self.0.get(index / 8);
        byte.is_some_and(|byte| byte >> (index % 8) & 1 == 1)
    }

    /// Adds a block; one beyond the section changes nothing.
    pub fn insert(&mut self, index: usize) {
        if let Some(byte) = self.0.get_mut(index / 8) {
            *byte |= 1 << (index % 8);
        }
    }

    /// The blocks in their order.
    pub fn iter(&self) -> impl Iterator<Item = usize> {
        let bytes = self.0.iter().enumerate().filter(|(_, byte)| **byte != 0);
        bytes.flat_map(|(at, byte)| {
            let bits = (0..8).filter(move |bit| byte >> bit & 1 == 1);
            bits.map(move |bit| 8 * at + bit)
        })
    }
}

impl Value for Places {
    fn form() -> Form {
        Form::new(
            "512 bytes: one bit for each block of a section, the lowest of a byte first; x first, \
             then z, then y",
        )
    }

    fn into_data(self) -> Data {
        Data::Bytes(self.0.to_vec())
    }

    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong> {
        let Bytes(bytes) = Bytes::read(data, unknown)?;
        let places = bytes.try_into();
        let places = places.map_err(|bytes: Vec<u8>| {
            Wrong::new(format!("{} bytes, not {}", bytes.len(), BLOCKS / 8))
        });
        places.map(Self)
    }

    fn size(&self) -> usize {
        8 + self.0.len()
    }
}
