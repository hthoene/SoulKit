//! Which action using a block is, and where its other half is.
//!
//! The blocks of each action stand in one list, by name or by Minecraft's tags. When the server has
//! started, one byte per block state is made from it, so a handler finds out with one look.
//!
//! ```
//! use soulkit::pos::BlockPos;
//! use soulkit_protect::catalog::Catalog;
//! use soulkit_protect::{Action, BlockState};
//!
//! // The server's states in the order of their numbers, and what is in a tag.
//! let states = ["minecraft:stone", "minecraft:oak_door[facing=north,half=lower,open=false]"];
//! let tag = |tag: &str| (tag == "minecraft:doors").then(|| vec!["minecraft:oak_door".to_owned()]);
//! let (catalog, _) = Catalog::new(states, tag);
//!
//! assert_eq!(catalog.used(BlockState(0)), None);
//! assert_eq!(catalog.used(BlockState(1)), Some(Action::Operate));
//! let door = BlockPos::new(3, 64, 3);
//! let both = catalog.halves(BlockState(1), door);
//! assert_eq!(both.as_slice(), [door, BlockPos::new(3, 65, 3)]);
//! ```

use std::collections::HashMap;

use soulkit::pos::BlockPos;

use crate::{Action, BlockState};

/// How somebody uses a block.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Click,
    Step,
    Both,
}

/// The blocks of one action.
struct Row {
    action: Action,
    way: Way,
    /// Names; with `#` in front those of a tag.
    blocks: &'static [&'static str],
}

const fn row(action: Action, way: Way, blocks: &'static [&'static str]) -> Row {
    Row {
        action,
        way,
        blocks,
    }
}

/// What reacts to a click with an empty hand, or to a step. A block that is in none of them does
/// not react by itself. If one is in several, the first one counts.
const ROWS: &[Row] = &[
    row(
        Action::Operate,
        Way::Click,
        &[
            "#doors",
            "#trapdoors",
            "#fence_gates",
            "#buttons",
            "lever",
            "bell",
            "enchanting_table",
            "lectern",
        ],
    ),
    row(
        Action::UseWorkstation,
        Way::Click,
        &[
            "crafting_table",
            "loom",
            "stonecutter",
            "smithing_table",
            "cartography_table",
            "grindstone",
            "ender_chest",
            "lodestone",
        ],
    ),
    row(
        Action::OpenContainer,
        Way::Click,
        &[
            "chest",
            "trapped_chest",
            "#copper_chests",
            "barrel",
            "#shulker_boxes",
            "furnace",
            "blast_furnace",
            "smoker",
            "hopper",
            "dispenser",
            "dropper",
            "brewing_stand",
            "crafter",
            "decorated_pot",
            "chiseled_bookshelf",
            "#wooden_shelves",
            "jukebox",
        ],
    ),
    row(Action::UseAnvil, Way::Click, &["#anvil"]),
    row(
        Action::AdjustBlock,
        Way::Click,
        &[
            "repeater",
            "comparator",
            "dragon_egg",
            "cake",
            "#candle_cakes",
            "#flower_pots",
        ],
    ),
    row(Action::PutOutCandle, Way::Click, &["#candles"]),
    row(Action::EditSign, Way::Click, &["#all_signs"]),
    row(Action::TurnStatue, Way::Click, &["#copper_golem_statues"]),
    row(Action::Sleep, Way::Click, &["#beds"]),
    row(Action::UseAnchor, Way::Click, &["respawn_anchor"]),
    row(
        Action::UseBlock,
        Way::Click,
        &[
            "beacon",
            "note_block",
            "daylight_detector",
            "composter",
            "sweet_berry_bush",
            "cave_vines",
            "cave_vines_plant",
            "vault",
            "command_block",
            "chain_command_block",
            "repeating_command_block",
            "structure_block",
            "jigsaw",
        ],
    ),
    row(Action::PressPlate, Way::Step, &["#pressure_plates"]),
    row(Action::CrossTripwire, Way::Step, &["tripwire"]),
    row(
        Action::SetOffSensor,
        Way::Step,
        &["sculk_sensor", "calibrated_sculk_sensor", "sculk_shrieker"],
    ),
    row(Action::TiltDripleaf, Way::Step, &["big_dripleaf"]),
    row(
        Action::LightOre,
        Way::Both,
        &["redstone_ore", "deepslate_redstone_ore"],
    ),
    row(
        Action::Trample,
        Way::Step,
        &["farmland", "turtle_egg", "sniffer_egg"],
    ),
];

/// The lower bits of a class are the number of a row, beginning with one, the upper ones that of a
/// side.
const ROW_BITS: u32 = 5;
const _: () = assert!(ROWS.len() < 1 << ROW_BITS && SIDES.len() < 1 << (8 - ROW_BITS));

/// Where the other half can be.
const SIDES: [[i32; 3]; 6] = [
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, -1],
    [1, 0, 0],
    [0, 0, 1],
    [-1, 0, 0],
];
/// The first of the sides that lie flat, in the order of a compass.
const NORTH: usize = 2;

/// What is known about the blocks of a server.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    /// A row and a side for each state.
    classes: Box<[u8]>,
}

/// The place of a block and that of its other half, if it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Halves {
    places: [BlockPos; 2],
    count: usize,
}

impl Halves {
    /// The one or two places.
    #[inline]
    pub fn as_slice(&self) -> &[BlockPos] {
        &self.places[..self.count]
    }
}

impl Catalog {
    /// Reads the server's states, written as in `minecraft:oak_log[axis=y]` and in the order of
    /// their numbers, and what is in the tags. Answers as well which blocks and tags of the lists
    /// the server does not know.
    pub fn new<S: AsRef<str>>(
        states: impl IntoIterator<Item = S>,
        tag: impl Fn(&str) -> Option<Vec<String>>,
    ) -> (Self, Vec<&'static str>) {
        let mut rows = HashMap::new();
        let mut unknown = Vec::new();
        for (row, number) in ROWS.iter().zip(1_u8..) {
            for &name in row.blocks {
                if let Some(name) = name.strip_prefix('#') {
                    match tag(&format!("minecraft:{name}")) {
                        Some(blocks) => {
                            for block in blocks {
                                rows.entry(block).or_insert((number, None));
                            }
                        }
                        None => unknown.push(name),
                    }
                } else {
                    let block = format!("minecraft:{name}");
                    rows.entry(block).or_insert((number, Some(name)));
                }
            }
        }
        let class = |state: S| {
            let state = state.as_ref();
            let (name, properties) = state.split_once('[').unwrap_or((state, ""));
            let row = rows.get_mut(name).map_or(0, |(row, is_missing)| {
                *is_missing = None;
                *row
            });
            row | other_half(properties) << ROW_BITS
        };
        let classes = states.into_iter().map(class).collect();
        unknown.extend(rows.into_values().filter_map(|(_, missing)| missing));
        (Self { classes }, unknown)
    }

    /// What a click on a block is; `None` if it does not react by itself.
    #[inline]
    pub fn used(&self, block: BlockState) -> Option<Action> {
        let row = self.row(block)?;
        (row.way != Way::Step).then_some(row.action)
    }

    /// What stepping on a block or into it is; `None` if that does nothing.
    #[inline]
    pub fn stepped(&self, block: BlockState) -> Option<Action> {
        let row = self.row(block)?;
        (row.way != Way::Click).then_some(row.action)
    }

    /// Where a block is that lies here: both halves of a door, a bed, a tall plant, a double chest.
    #[inline]
    pub fn halves(&self, block: BlockState, at: BlockPos) -> Halves {
        let side = usize::from(self.class(block) >> ROW_BITS);
        let other = side.checked_sub(1).and_then(|side| SIDES.get(side));
        Halves {
            places: [at, other.map_or(at, |&side| at.offset(side))],
            count: 1 + usize::from(other.is_some()),
        }
    }

    #[inline]
    fn row(&self, block: BlockState) -> Option<&'static Row> {
        let number = usize::from(self.class(block) & ((1 << ROW_BITS) - 1));
        ROWS.get(number.checked_sub(1)?)
    }

    #[inline]
    fn class(&self, BlockState(state): BlockState) -> u8 {
        let class = self.classes.get(state as usize);
        class.copied().unwrap_or_default()
    }
}

/// The side the other half is on, beginning with one; 0 without another half. `properties` is
/// what stands in the brackets.
fn other_half(properties: &str) -> u8 {
    let find = |name: &str| {
        let mut all = properties.trim_end_matches(']').split(',');
        all.find_map(|property| property.strip_prefix(name)?.strip_prefix('='))
    };
    let turned = |quarters: usize| {
        let facing = match find("facing") {
            Some("north") => 0,
            Some("east") => 1,
            Some("south") => 2,
            Some("west") => 3,
            _ => return None,
        };
        Some(NORTH + (facing + quarters) % 4)
    };
    // Stairs and trapdoors have halves called top and bottom, slabs types with these names.
    let side = match (find("half"), find("part"), find("type")) {
        (Some("lower"), ..) => Some(0),
        (Some("upper"), ..) => Some(1),
        (_, Some("foot"), _) => turned(0),
        (_, Some("head"), _) => turned(2),
        (.., Some("left")) => turned(1),
        (.., Some("right")) => turned(3),
        _ => None,
    };
    side.and_then(|side| u8::try_from(side + 1).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The class of a single state.
    fn catalog(state: &str) -> Catalog {
        let tag = |tag: &str| {
            let block = match tag {
                "minecraft:doors" => "minecraft:oak_door",
                "minecraft:beds" => "minecraft:red_bed",
                "minecraft:pressure_plates" => "minecraft:stone_pressure_plate",
                _ => return None,
            };
            Some(vec![block.to_owned()])
        };
        Catalog::new([state], tag).0
    }

    #[test]
    fn clicks_and_steps_are_told_apart() {
        let both = |state: &str| {
            let catalog = catalog(state);
            (catalog.used(BlockState(0)), catalog.stepped(BlockState(0)))
        };
        let step = Action::PressPlate;
        let ore = Some(Action::LightOre);
        assert_eq!(both("minecraft:stone"), (None, None));
        assert_eq!(both("minecraft:chest"), (Some(Action::OpenContainer), None));
        assert_eq!(both("minecraft:stone_pressure_plate"), (None, Some(step)));
        assert_eq!(both("minecraft:redstone_ore[lit=false]"), (ore, ore));
    }

    #[test]
    fn other_halves() {
        let other = |state: &str| {
            let halves = catalog(state).halves(BlockState(0), BlockPos::new(0, 0, 0));
            halves.as_slice().get(1).map(|at| [at.x, at.y, at.z])
        };
        for (state, side) in [
            ("oak_door[facing=east,half=lower,open=true]", [0, 1, 0]),
            ("sunflower[half=upper]", [0, -1, 0]),
            ("red_bed[facing=south,occupied=false,part=foot]", [0, 0, 1]),
            ("red_bed[facing=south,occupied=false,part=head]", [0, 0, -1]),
            ("chest[facing=north,type=left,waterlogged=false]", [1, 0, 0]),
            (
                "chest[facing=north,type=right,waterlogged=false]",
                [-1, 0, 0],
            ),
            ("chest[facing=west,type=left,waterlogged=false]", [0, 0, -1]),
        ] {
            assert_eq!(other(&format!("minecraft:{state}")), Some(side), "{state}");
        }
        for state in [
            "stone",
            "chest[facing=north,type=single,waterlogged=false]",
            "oak_slab[type=bottom,waterlogged=true]",
            "oak_stairs[facing=north,half=top,shape=straight]",
            "piston_head[facing=north,short=false,type=normal]",
        ] {
            assert_eq!(other(&format!("minecraft:{state}")), None, "{state}");
        }
    }

    #[test]
    fn what_the_server_does_not_know_is_named() {
        let (_, unknown) = Catalog::new(["minecraft:chest"], |_| None);
        assert!(unknown.contains(&"doors") && unknown.contains(&"lever"));
        assert!(!unknown.contains(&"chest"));
    }

    #[test]
    fn a_state_from_nowhere_is_nothing_special() {
        let catalog = Catalog::default();
        let at = BlockPos::new(1, 2, 3);
        assert_eq!(catalog.used(BlockState(u32::MAX)), None);
        assert_eq!(catalog.halves(BlockState(7), at).as_slice(), [at]);
    }
}
