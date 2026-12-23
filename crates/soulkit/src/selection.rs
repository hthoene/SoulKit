//! What a player has selected, as a short text that plugins hand to each other.
//!
//! The plugin that keeps selections answers with the text of a [`Selection`], empty for none, and
//! takes a [`Request`] to set one. Plugins that only want an area need no version in common with
//! it, and no `unsafe`.
//!
//! | Text | Means |
//! |---|---|
//! | `cuboid <world> x,y,z x,y,z` | a box between two corners in any order |
//! | `poly2d <world> min-y max-y x,z x,z x,z ...` | a polygon between two heights |
//! | `other <kind>` | a shape that is neither |
//! | nothing | nothing is selected |
//!
//! Parts are separated by one space. In names, spaces, control characters and `%` are written as
//! in URLs: `%20`. The ids of worlds have none of them.
//!
//! ```
//! use soulkit::pos::BlockPos;
//! use soulkit::selection::{Area, Request, Selection};
//!
//! let text = "cuboid minecraft:overworld 1,64,-3 9,70,4";
//! let selection: Selection = text.parse().unwrap();
//! let Selection::Area { world, area: Area::Cuboid(corners) } = &selection else {
//!     panic!("a box");
//! };
//! assert_eq!((world.as_str(), corners[0]), ("minecraft:overworld", BlockPos::new(1, 64, -3)));
//! assert_eq!(selection.to_string(), text);
//!
//! let request = Request { player: 7, selection: Some(selection) };
//! assert_eq!(
//!     request.to_string(),
//!     format!("00000000-0000-0000-0000-000000000007 {text}"),
//! );
//! ```

use std::fmt::{self, Write as _};
use std::str::{FromStr, Split};

use crate::pos::BlockPos;

/// The most corners of a polygon in a text; one with more is broken.
pub const MAX_CORNERS: usize = 4096;

/// Fewer have no area.
const MIN_CORNERS: usize = 3;

const CUBOID: &str = "cuboid";
const POLYGON: &str = "poly2d";
const OTHER: &str = "other";

/// What somebody has selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    /// An area in the world with this id.
    Area {
        /// The id of the world.
        world: String,
        /// The blocks.
        area: Area,
    },
    /// A shape no text describes, by the name of its kind.
    Other(String),
}

/// Blocks a text can describe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Area {
    /// The box between two corners, in the order they were chosen in.
    Cuboid([BlockPos; 2]),
    /// The columns of a [polygon](crate::polygon) between two heights.
    Polygon {
        /// The lowest and the highest block.
        heights: [i32; 2],
        /// x and z of each corner, in order. A text has 3 to [`MAX_CORNERS`].
        corners: Vec<[i32; 2]>,
    },
}

/// Asks the plugin that keeps selections to set one: the UUID of the player, a space and the text
/// of the selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// The UUID of the player.
    pub player: u128,
    /// What shall be selected; `None` for nothing.
    pub selection: Option<Selection>,
}

/// A text that is no selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broken;

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the text describes no selection")
    }
}

impl std::error::Error for Broken {}

/// A name without spaces.
struct Escaped<'a>(&'a str);

impl fmt::Display for Escaped<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for c in self.0.chars() {
            if c == '%' || c.is_whitespace() || c.is_control() {
                for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                    write!(f, "%{byte:02X}")?;
                }
            } else {
                f.write_char(c)?;
            }
        }
        Ok(())
    }
}

/// The name that was [`Escaped`].
fn unescaped(text: &str) -> Result<String, Broken> {
    let mut pieces = text.split('%');
    let mut name = pieces.next().unwrap_or_default().as_bytes().to_vec();
    for piece in pieces {
        let (byte, rest) = piece.split_at_checked(2).ok_or(Broken)?;
        if !byte.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return Err(Broken);
        }
        name.push(u8::from_str_radix(byte, 16).map_err(|_| Broken)?);
        name.extend_from_slice(rest.as_bytes());
    }
    let name = String::from_utf8(name).map_err(|_| Broken)?;
    if name.is_empty() {
        Err(Broken)
    } else {
        Ok(name)
    }
}

/// Exactly `N` numbers with commas between them.
fn numbers<const N: usize>(text: &str) -> Result<[i32; N], Broken> {
    let mut all = [0; N];
    let mut parts = text.split(',');
    for number in &mut all {
        let part = parts.next().ok_or(Broken)?;
        *number = part.parse().map_err(|_| Broken)?;
    }
    parts.next().is_none().then_some(all).ok_or(Broken)
}

fn block(text: &str) -> Result<BlockPos, Broken> {
    numbers(text).map(|[x, y, z]| BlockPos::new(x, y, z))
}

impl fmt::Display for Selection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (world, area) = match self {
            Self::Other(kind) => return write!(f, "{OTHER} {}", Escaped(kind)),
            Self::Area { world, area } => (Escaped(world), area),
        };
        match area {
            Area::Cuboid(corners) => {
                write!(f, "{CUBOID} {world}")?;
                corners
                    .iter()
                    .try_for_each(|at| write!(f, " {},{},{}", at.x, at.y, at.z))
            }
            Area::Polygon { heights, corners } => {
                write!(f, "{POLYGON} {world} {} {}", heights[0], heights[1])?;
                corners.iter().try_for_each(|[x, z]| write!(f, " {x},{z}"))
            }
        }
    }
}

impl Area {
    fn read(kind: &str, parts: &mut Split<'_, char>) -> Result<Self, Broken> {
        let mut next = || parts.next().ok_or(Broken);
        match kind {
            CUBOID => Ok(Self::Cuboid([block(next()?)?, block(next()?)?])),
            POLYGON => {
                let ([a], [b]) = (numbers(next()?)?, numbers(next()?)?);
                let corners = parts.take(MAX_CORNERS).map(numbers);
                let corners: Vec<_> = corners.collect::<Result<_, _>>()?;
                if corners.len() < MIN_CORNERS {
                    return Err(Broken);
                }
                Ok(Self::Polygon {
                    heights: [a.min(b), a.max(b)],
                    corners,
                })
            }
            _ => Err(Broken),
        }
    }
}

impl FromStr for Selection {
    type Err = Broken;

    /// Reads the text of a selection. The empty text is none, see [`read`].
    fn from_str(text: &str) -> Result<Self, Broken> {
        let mut parts = text.split(' ');
        let kind = parts.next().ok_or(Broken)?;
        let name = unescaped(parts.next().ok_or(Broken)?)?;
        let selection = if kind == OTHER {
            Self::Other(name)
        } else {
            let area = Area::read(kind, &mut parts)?;
            Self::Area { world: name, area }
        };
        parts.next().is_none().then_some(selection).ok_or(Broken)
    }
}

/// Reads the answer to the question for a selection: `None` for the empty text, which says that
/// nothing is selected.
///
/// ```
/// use soulkit::selection::{Broken, read};
///
/// assert_eq!(read(""), Ok(None));
/// assert_eq!(read("cuboid"), Err(Broken));
/// ```
pub fn read(text: &str) -> Result<Option<Selection>, Broken> {
    if text.is_empty() {
        return Ok(None);
    }
    text.parse().map(Some)
}

impl fmt::Display for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let id = format!("{:032x}", self.player);
        for (index, digit) in id.chars().enumerate() {
            if matches!(index, 8 | 12 | 16 | 20) {
                f.write_char('-')?;
            }
            f.write_char(digit)?;
        }
        f.write_char(' ')?;
        self.selection.iter().try_for_each(|one| one.fmt(f))
    }
}

impl FromStr for Request {
    type Err = Broken;

    /// Reads a request. The UUID may stand without hyphens, and the space may be missing if
    /// nothing follows.
    fn from_str(text: &str) -> Result<Self, Broken> {
        let (id, selection) = text.split_once(' ').unwrap_or((text, ""));
        let digits: String = id.chars().filter(|&c| c != '-').collect();
        if digits.len() != 32 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return Err(Broken);
        }
        Ok(Self {
            player: u128::from_str_radix(&digits, 16).map_err(|_| Broken)?,
            selection: read(selection)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Rng;

    fn area(world: &str, area: Area) -> Selection {
        Selection::Area {
            world: world.to_owned(),
            area,
        }
    }

    fn some() -> Vec<Selection> {
        let (low, high) = (i32::MIN, i32::MAX);
        let corners = [BlockPos::new(9, -64, 3), BlockPos::new(low, high, 0)];
        let polygon = Area::Polygon {
            heights: [-5, 7],
            corners: vec![[0, 0], [8, -1], [low, high], [0, 0]],
        };
        vec![
            area("minecraft:overworld", Area::Cuboid(corners)),
            area("my:worlds/a-b_c.d", polygon.clone()),
            area(" 100% \u{e4}\u{3000}\n\u{1f30d},", polygon),
            Selection::Other("sphere".to_owned()),
        ]
    }

    #[test]
    fn every_selection_comes_back_from_its_text() {
        for selection in some() {
            let text = selection.to_string();
            assert_eq!(read(&text), Ok(Some(selection.clone())), "{text}");
            for selection in [Some(selection), None] {
                let request = Request {
                    player: u128::MAX - 5,
                    selection,
                };
                assert_eq!(request.to_string().parse(), Ok(request));
            }
        }
        assert_eq!(some()[3].to_string(), "other sphere");
        assert_eq!(
            some()[1].to_string(),
            "poly2d my:worlds/a-b_c.d -5 7 0,0 8,-1 -2147483648,2147483647 0,0"
        );
    }

    #[test]
    fn heights_may_come_in_any_order() {
        let read = |text: &str| text.parse::<Selection>().unwrap();
        let one = read("poly2d a 9 -3 0,0 1,0 0,1");
        assert_eq!(one, read("poly2d a -3 9 0,0 1,0 0,1"));
    }

    #[test]
    fn broken_texts_are_refused() {
        let many = format!("poly2d a 0 1{}", " 0,0".repeat(MAX_CORNERS + 1));
        for text in [
            " ",
            "cuboid",
            "sphere a 0,0,0 1,1,1",
            "cuboid  0,0,0 1,1,1",
            "cuboid a 0,0,0",
            "cuboid a 0,0,0 1,1",
            "cuboid a 0,0,0 1,1,1,1",
            "cuboid a 0,0,0 1,1,1 ",
            "cuboid a 0,0,0  1,1,1",
            "cuboid a 0,0,0 1,1,2147483648",
            "cuboid a 0,0,0 1,1,1.5",
            "cuboid my world 0,0,0 1,1,1",
            "cuboid a% 0,0,0 1,1,1",
            "cuboid a%+1 0,0,0 1,1,1",
            "cuboid a%\u{20ac} 0,0,0 1,1,1",
            "cuboid a%FF 0,0,0 1,1,1",
            "poly2d a 0 1 0,0 1,0",
            "poly2d a 0 0,0 1,0 0,1",
            "other",
            "other a b",
            &many,
        ] {
            assert_eq!(read(text), Err(Broken), "{text:.60}");
        }
        for text in ["", "7", "cuboid a 0,0,0 1,1,1", "0-0-0-0-7 other a"] {
            assert_eq!(text.parse::<Request>(), Err(Broken), "{text}");
        }
    }

    #[test]
    fn damaged_texts_never_panic_and_what_is_read_stays_the_same() {
        let texts: Vec<_> = some().iter().map(Selection::to_string).collect();
        for seed in 0..20_000 {
            let mut random = Rng::new(seed);
            let mut text: Vec<char> = random.pick(&texts).unwrap().chars().collect();
            for _ in 0..=random.below(3) {
                if text.is_empty() {
                    break;
                }
                let at = random.below(u32::try_from(text.len()).unwrap()) as usize;
                match random.below(3) {
                    0 => drop(text.remove(at)),
                    1 => text.insert(
                        at,
                        *random.pick(&[' ', '%', ',', '-', '0', '\u{e4}']).unwrap(),
                    ),
                    _ => text.truncate(at),
                }
            }
            let text = String::from_iter(text);
            if let Ok(Some(selection)) = read(&text) {
                assert_eq!(
                    read(&selection.to_string()),
                    Ok(Some(selection)),
                    "seed {seed}"
                );
            }
        }
    }
}
