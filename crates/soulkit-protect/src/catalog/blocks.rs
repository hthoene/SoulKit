//! What reacts to a click, an item or a step, and where the other half of a block is.

use soulkit::pos::BlockPos;

use super::Held;
use crate::Action;

/// Blocks that all react in the same way.
pub(super) struct Row {
    /// Names or tags, also with a property as in `campfire[lit=true]`. If a block is in several
    /// rows, the first one counts.
    pub blocks: &'static [&'static str],
    /// A right click with a certain item, also while sneaking.
    with: &'static [(Held, Action)],
    /// A right click with any other item; without it as with an empty hand.
    given: Option<Action>,
    /// A right click.
    click: Option<Action>,
    /// A left click that does something before the block breaks.
    hit: Option<Action>,
    /// Stepping on it or into it.
    step: Option<Action>,
}

const NOTHING: Row = Row {
    blocks: &[],
    with: &[],
    given: None,
    click: None,
    hit: None,
    step: None,
};

const fn click(action: Action, blocks: &'static [&'static str]) -> Row {
    Row {
        blocks,
        click: Some(action),
        ..NOTHING
    }
}

const fn step(action: Action, blocks: &'static [&'static str]) -> Row {
    Row {
        blocks,
        step: Some(action),
        ..NOTHING
    }
}

const fn with(items: &'static [(Held, Action)], blocks: &'static [&'static str]) -> Row {
    Row {
        blocks,
        with: items,
        ..NOTHING
    }
}

/// What does not react by itself is in none of them. What tools make of a block stands in
/// [`WORKED`].
pub(super) const ROWS: &[Row] = &[
    click(
        Action::Operate,
        &[
            "#doors",
            "#trapdoors",
            "#fence_gates",
            "#buttons",
            "lever",
            "bell",
            "enchanting_table",
            "lectern[has_book=true]",
        ],
    ),
    with(&[(Held::Book, Action::PutBook)], &["lectern"]),
    click(
        Action::UseWorkstation,
        &[
            "crafting_table",
            "loom",
            "stonecutter",
            "smithing_table",
            "cartography_table",
            "grindstone",
            "lodestone",
        ],
    ),
    click(Action::OpenEnderChest, &["ender_chest"]),
    click(
        Action::OpenContainer,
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
    click(Action::UseAnvil, &["#anvil"]),
    click(
        Action::AdjustBlock,
        &["repeater", "comparator", "cake", "#flower_pots"],
    ),
    Row {
        hit: Some(Action::AdjustBlock),
        ..click(Action::AdjustBlock, &["dragon_egg"])
    },
    Row {
        with: &[(Held::Lighter, Action::LightCandle)],
        ..click(Action::AdjustBlock, &["#candle_cakes"])
    },
    with(
        &[(Held::Nothing, Action::PutOutCandle)],
        &["#candles[lit=true]"],
    ),
    with(&[(Held::Lighter, Action::LightCandle)], &["#candles"]),
    Row {
        with: &[(Held::Dye, Action::DyeSign), (Held::Wax, Action::DyeSign)],
        ..click(Action::EditSign, &["#all_signs"])
    },
    click(Action::TurnStatue, &["#copper_golem_statues"]),
    click(Action::Sleep, &["#beds", "straw_bed"]),
    click(Action::UseAnchor, &["respawn_anchor"]),
    click(
        Action::UseBlock,
        &[
            "beacon",
            "note_block",
            "daylight_detector",
            "redstone_wire",
            "composter[level=8]",
            "sweet_berry_bush[age=2]",
            "sweet_berry_bush[age=3]",
            "vault",
            "command_block",
            "chain_command_block",
            "repeating_command_block",
            "structure_block",
            "jigsaw",
        ],
    ),
    Row {
        given: Some(Action::FillComposter),
        blocks: &["composter"],
        ..NOTHING
    },
    Row {
        with: &[
            (Held::Bucket, Action::EmptyCauldron),
            (Held::Water, Action::FillCauldron),
            (Held::Lava, Action::FillCauldron),
            (Held::PowderSnow, Action::FillCauldron),
        ],
        given: Some(Action::UseBlock),
        blocks: &["#cauldrons"],
        ..NOTHING
    },
    Row {
        with: &[(Held::Shovel, Action::PutOutCampfire)],
        given: Some(Action::UseBlock),
        blocks: &["#campfires[lit=true]"],
        ..NOTHING
    },
    Row {
        with: &[(Held::Lighter, Action::Light)],
        given: Some(Action::UseBlock),
        blocks: &["#campfires"],
        ..NOTHING
    },
    Row {
        with: &[(Held::Shears, Action::ShearBlock)],
        ..click(Action::UseBlock, &["#cave_vines[berries=true]"])
    },
    with(
        &[(Held::Shears, Action::ShearBlock)],
        &[
            "pumpkin",
            "#cave_vines",
            "weeping_vines",
            "twisting_vines",
            "kelp",
        ],
    ),
    with(
        &[
            (Held::Shears, Action::ShearBlock),
            (Held::Bottle, Action::UseBlock),
        ],
        &["#beehives"],
    ),
    with(
        &[(Held::Brush, Action::UseBlock)],
        &["suspicious_sand", "suspicious_gravel"],
    ),
    with(
        &[(Held::Eye, Action::FillPortalFrame)],
        &["end_portal_frame[eye=false]"],
    ),
    with(&[(Held::Lighter, Action::LightTnt)], &["tnt"]),
    step(Action::PressPlate, &["#pressure_plates"]),
    step(Action::CrossTripwire, &["tripwire"]),
    step(
        Action::SetOffSensor,
        &["sculk_sensor", "calibrated_sculk_sensor", "sculk_shrieker"],
    ),
    step(Action::TiltDripleaf, &["big_dripleaf"]),
    Row {
        step: Some(Action::LightOre),
        ..click(Action::LightOre, &["#redstone_ores"])
    },
    step(
        Action::Trample,
        &["farmland", "turtle_egg", "sniffer_egg", "brittle_ice"],
    ),
];

/// What becomes of a block with a tool: another block. Axes and honeycomb are missing here, since
/// the names say it, see [`Class::of`].
pub(super) const WORKED: &[(Held, &[&str])] = &[
    (
        Held::Hoe,
        &["#turns_into_farmland", "coarse_dirt", "rooted_dirt"],
    ),
    (Held::Shovel, &["#turns_into_dirt_path"]),
    (Held::Potion, &["#convertible_to_mud"]),
];

/// The tools that make another block of one, each with a bit of a class.
const TOOLS: [Held; 5] = [Held::Hoe, Held::Shovel, Held::Potion, Held::Axe, Held::Wax];

/// What only the ground is: bone meal lets something grow on it instead of growing itself.
pub(super) const GROUND: &[&str] = &[
    "#grass_blocks",
    "#moss_blocks",
    "#nylium",
    "netherrack",
    "#dirt",
    "#sand",
    "gravel",
    "clay",
    "water",
];

/// A row, a side, the tools and whether it is ground, in one number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Class(u16);

/// The lowest bits are the number of a row, beginning with one.
const ROW_BITS: u32 = 6;
/// Behind them the number of a side, beginning with one.
const SIDE_BITS: u32 = 3;
const TOOLS_FROM: u32 = ROW_BITS + SIDE_BITS;
const GROUND_BIT: u16 = 1 << 15;
const _: () = assert!(ROWS.len() < 1 << ROW_BITS && SIDES.len() < 1 << SIDE_BITS);
const _: () = assert!(TOOLS_FROM as usize + TOOLS.len() <= 15);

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

impl Class {
    /// Something in this row, counted from one; 0 for none. `properties` is what stands in the
    /// brackets of a state.
    pub(super) fn new(row: usize, properties: &str) -> Self {
        Self(u16::try_from(row | other_half(properties) << ROW_BITS).unwrap_or_default())
    }

    /// The same, but `held` makes another block of it.
    pub(super) fn worked_with(self, held: Held) -> Self {
        Self(self.0 | tool(held))
    }

    /// The same as ground for bone meal.
    pub(super) const fn ground(self) -> Self {
        Self(self.0 | GROUND_BIT)
    }

    /// Both together.
    pub(super) const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline]
    pub(super) const fn is_ground(self) -> bool {
        self.0 & GROUND_BIT != 0
    }

    #[inline]
    fn row(self) -> Option<&'static Row> {
        let number = usize::from(self.0 & ((1 << ROW_BITS) - 1));
        ROWS.get(number.checked_sub(1)?)
    }

    pub(super) fn clicked(self, held: Held, sneaks: impl FnOnce() -> bool) -> Option<Action> {
        let row = self.row();
        let with = row.and_then(|row| row.with.iter().find(|with| with.0 == held));
        if let Some(&(_, action)) = with {
            return Some(action);
        }
        let itself = row.and_then(|row| match held {
            Held::Nothing => row.click,
            _ => row.given.or(row.click),
        });
        if itself.is_some() && !sneaks() {
            return itself;
        }
        match held {
            Held::SpawnEgg => return Some(Action::SpawnBeing),
            Held::Cushion => return Some(Action::PlaceThing),
            _ => {}
        }
        (self.0 & tool(held) != 0).then_some(Action::Rework)
    }

    #[inline]
    pub(super) fn hit(self) -> Option<Action> {
        self.row()?.hit
    }

    #[inline]
    pub(super) fn stepped(self) -> Option<Action> {
        self.row()?.step
    }

    #[inline]
    pub(super) fn halves(self, at: BlockPos) -> Halves {
        let side = usize::from(self.0 >> ROW_BITS & ((1 << SIDE_BITS) - 1));
        let other = side.checked_sub(1).and_then(|side| SIDES.get(side));
        Halves {
            places: [at, other.map_or(at, |&side| at.offset(side))],
            count: 1 + usize::from(other.is_some()),
        }
    }
}

/// The bit of a tool; 0 if it makes nothing of any block.
fn tool(held: Held) -> u16 {
    let number = TOOLS.iter().position(|&tool| tool == held);
    number.map_or(0, |number| 1 << (TOOLS_FROM as usize + number))
}

/// What an axe and honeycomb do to a block, which Minecraft's names tell: `is_known` says whether
/// there is a block of this name. Without the namespace.
pub(super) fn by_name(name: &str, is_known: impl Fn(&str) -> bool) -> Class {
    const SCRAPED: [&str; 4] = ["waxed_", "exposed_", "weathered_", "oxidized_"];
    let mut class = Class::default();
    if SCRAPED.iter().any(|stage| name.starts_with(stage)) || is_known(&format!("stripped_{name}"))
    {
        class = class.worked_with(Held::Axe);
    }
    if is_known(&format!("waxed_{name}")) {
        class = class.worked_with(Held::Wax);
    }
    class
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

/// The value of a property.
pub(super) fn property<'a>(properties: &'a str, name: &str) -> Option<&'a str> {
    let mut all = properties.trim_end_matches(']').split(',');
    all.find_map(|property| property.strip_prefix(name)?.strip_prefix('='))
}

/// The side the other half is on, beginning with one; 0 without another half.
fn other_half(properties: &str) -> usize {
    let find = |name| property(properties, name);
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
    side.map_or(0, |side| side + 1)
}
