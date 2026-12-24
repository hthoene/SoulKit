//! A server with many blocks, for measuring.

use crate::catalog::{Life, Source};

/// So many states of blocks, one in eight of them half a door, and nothing else.
#[derive(Clone, Copy, Debug)]
pub struct Doors(pub u32);

const DOOR: &str = "minecraft:oak_door";

impl Source for Doors {
    fn states(&self) -> impl Iterator<Item = String> {
        (0..self.0).map(|number| match number % 8 {
            0 => {
                let half = ["lower", "upper"][number as usize / 8 % 2];
                format!("{DOOR}[facing=north,half={half},hinge=left,open=false]")
            }
            _ => format!("minecraft:stone_{}[axis=y,lit=false]", number / 8),
        })
    }

    fn names(&self, _: &str) -> Vec<String> {
        vec![DOOR.to_owned()]
    }

    fn tag(&self, _: &str, tag: &str) -> Option<Vec<String>> {
        (tag == "minecraft:doors").then(|| vec![DOOR.to_owned()])
    }

    fn key(&self, _: &str) -> Option<u32> {
        None
    }

    fn life(&self, _: &str) -> Life {
        Life::Nothing
    }
}
