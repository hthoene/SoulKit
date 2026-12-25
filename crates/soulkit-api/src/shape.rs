//! Areas of a world.

use std::fmt::{self, Display};
use std::str::FromStr;

use soulkit::pos;
use soulkit::selection::{Area, Selection};
use soulshale_plugin::BlockPos;
use soulshale_plugin::calls::Data;

use crate::value::{Form, Unknown, Value, Wrong, schema, text};

/// Blocks of a world. Calls, events and placeholders all write it the same way:
///
/// ```
/// use soulkit_api::Shape;
///
/// let shape: Shape = "cuboid minecraft:overworld 1,64,-3 9,70,4".parse()?;
/// assert_eq!(shape.world(), Some("minecraft:overworld"));
/// assert!(matches!(shape, Shape::Cuboid { corners: [_, highest], .. } if highest.y == 70));
///
/// let shape: Shape = "poly2d minecraft:overworld 60 80 0,0 10,0 0,10".parse()?;
/// assert_eq!(shape.to_string(), "poly2d minecraft:overworld 60 80 0,0 10,0 0,10");
/// # Ok::<(), soulkit_api::Wrong>(())
/// ```
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Shape {
    /// The box between two corners in any order.
    Cuboid {
        /// The id of the world, `minecraft:overworld`.
        world: String,
        /// The corners.
        corners: [BlockPos; 2],
    },
    /// The columns of a polygon between two heights.
    Polygon {
        /// The id of the world.
        world: String,
        /// The lowest and the highest block.
        heights: [i32; 2],
        /// x and z of each corner in order, 3 to 4096.
        corners: Vec<[i32; 2]>,
    },
    /// A shape this version does not know, by its name. Only in answers.
    Other(String),
}

impl Shape {
    /// The id of the world it is in, if that is known.
    pub fn world(&self) -> Option<&str> {
        match self {
            Self::Cuboid { world, .. } | Self::Polygon { world, .. } => Some(world),
            Self::Other(_) => None,
        }
    }

    fn selection(&self) -> Selection {
        let block = |at: BlockPos| pos::BlockPos::new(at.x, at.y, at.z);
        let (world, area) = match self {
            Self::Cuboid { world, corners } => (world, Area::Cuboid(corners.map(block))),
            Self::Polygon {
                world,
                heights,
                corners,
            } => {
                let (heights, corners) = (*heights, corners.clone());
                (world, Area::Polygon { heights, corners })
            }
            Self::Other(kind) => return Selection::Other(kind.clone()),
        };
        let world = world.clone();
        Selection::Area { world, area }
    }
}

impl Display for Shape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.selection().fmt(f)
    }
}

impl FromStr for Shape {
    type Err = Wrong;

    fn from_str(text: &str) -> Result<Self, Wrong> {
        let selection = text.parse();
        let selection = selection.map_err(|_| Wrong::new("the text describes no area"))?;
        let block = |at: pos::BlockPos| BlockPos {
            x: at.x,
            y: at.y,
            z: at.z,
        };
        Ok(match selection {
            Selection::Area { world, area } => match area {
                Area::Cuboid(corners) => {
                    let corners = corners.map(block);
                    Self::Cuboid { world, corners }
                }
                Area::Polygon { heights, corners } => Self::Polygon {
                    world,
                    heights,
                    corners,
                },
            },
            Selection::Other(kind) => Self::Other(kind),
        })
    }
}

impl Value for Shape {
    fn form() -> Form {
        Form::new(
            "an area as text: `cuboid <world> x,y,z x,y,z` or `poly2d <world> min-y max-y x,z x,z x,z …`",
        )
    }

    fn schema() -> Data {
        schema([
            ("type", "string".into()),
            ("description", Self::form().text.into()),
        ])
    }

    fn into_data(self) -> Data {
        Data::Text(self.to_string())
    }

    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong> {
        let text = text(data, "an area as text")?;
        let kind = text.split(' ').next().unwrap_or_default();
        if matches!(kind, "cuboid" | "poly2d") {
            return text.parse();
        }
        if unknown == Unknown::Refused {
            let kind = crate::record::short(kind);
            let what = format!("this version does not know the area \"{kind}\"");
            return Err(Wrong::new(what));
        }
        // Later versions may have more.
        Ok(match text.parse() {
            Ok(shape) => shape,
            Err(_) => Self::Other(kind.to_owned()),
        })
    }

    fn size(&self) -> usize {
        // Three numbers with their signs and separators, or two.
        let corners = match self {
            Self::Cuboid { .. } => 2 * 36,
            Self::Polygon { corners, .. } => 24 * (corners.len() + 1),
            Self::Other(kind) => kind.len(),
        };
        // Each letter of a name can become a `%20`.
        16 + 3 * self.world().map_or(0, str::len) + corners
    }
}
