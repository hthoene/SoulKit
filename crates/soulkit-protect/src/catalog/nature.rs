//! What grows, forms, melts and flows by itself, and how far a tree can reach.

use soulkit::pos::{BlockBox, BlockPos};

use crate::Action;

/// Blocks of one kind.
#[derive(Default)]
pub(super) struct Row {
    /// Names, tags, or what they begin or end with.
    pub blocks: &'static [&'static str],
    /// What it is when such a block comes into being or grows.
    pub appears: Option<Action>,
    /// What it is when it becomes something else.
    pub vanishes: Option<Action>,
    /// What it is when it flows somewhere.
    pub flows: Option<Action>,
    /// Whether something falls through it.
    pub is_passable: bool,
    /// The trees that a sapling becomes: alone, and as one of four.
    pub trees: Option<[Reach; 2]>,
}

/// How far something can reach from the block where it begins, in blocks: a tree from its sapling,
/// bone meal from the ground it is used on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach {
    /// In all four directions.
    pub side: i32,
    /// Above the block.
    pub up: i32,
    /// Below it.
    pub down: i32,
}

impl Reach {
    /// The box it can reach from this block.
    pub fn around(self, block: BlockPos) -> BlockBox {
        let Self { side, up, down } = self;
        let low = block.offset([-side, -down, -side]);
        BlockBox::new(low, block.offset([side, up, side]))
    }
}

/// Bone meal on the ground wanders seven steps to the side and as many up or down.
pub(super) const FERTILE: Reach = reach(7, 8, 7);

const NOTHING: Row = Row {
    blocks: &[],
    appears: None,
    vanishes: None,
    flows: None,
    is_passable: false,
    trees: None,
};

const fn grows(action: Action, blocks: &'static [&'static str]) -> Row {
    Row {
        blocks,
        appears: Some(action),
        ..NOTHING
    }
}

const fn vanishes(action: Action, blocks: &'static [&'static str]) -> Row {
    Row {
        blocks,
        vanishes: Some(action),
        ..NOTHING
    }
}

const fn reach(side: i32, up: i32, down: i32) -> Reach {
    Reach { side, up, down }
}

/// Four of these saplings make no other tree than one.
const fn tree(reach: Reach, blocks: &'static [&'static str]) -> Row {
    trees([reach, reach], blocks)
}

const fn trees(trees: [Reach; 2], blocks: &'static [&'static str]) -> Row {
    Row {
        blocks,
        trees: Some(trees),
        ..NOTHING
    }
}

/// If a block is in several rows, the first one counts. Every sapling that needs three more has a
/// row of its own.
pub(super) const ROWS: &[Row] = &[
    Row {
        blocks: &["#air"],
        is_passable: true,
        ..NOTHING
    },
    Row {
        blocks: &["water", "bubble_column"],
        flows: Some(Action::FlowWater),
        is_passable: true,
        ..NOTHING
    },
    Row {
        blocks: &["lava"],
        flows: Some(Action::FlowLava),
        is_passable: true,
        ..NOTHING
    },
    grows(
        Action::GrowCrop,
        &[
            "#crops",
            "attached_melon_stem",
            "attached_pumpkin_stem",
            "melon",
            "pumpkin",
            "torchflower",
            "sugar_cane",
            "cactus",
            "cactus_flower",
            "bamboo",
            "bamboo_sapling",
            "sweet_berry_bush",
            "cocoa",
            "nether_wart",
            "chorus_plant",
            "chorus_flower",
        ],
    ),
    grows(Action::GrowKelp, &["kelp", "kelp_plant"]),
    grows(
        Action::GrowVine,
        &[
            "vine",
            "#cave_vines",
            "weeping_vines",
            "weeping_vines_plant",
            "twisting_vines",
            "twisting_vines_plant",
        ],
    ),
    grows(
        Action::GrowRock,
        &["#speleothems", "*_amethyst_bud", "amethyst_cluster"],
    ),
    grows(Action::SpreadGrass, &["grass_block"]),
    grows(Action::SpreadMycelium, &["mycelium"]),
    Row {
        trees: Some([reach(4, 14, 1); 2]),
        ..grows(Action::SpreadMushroom, &["brown_mushroom", "red_mushroom"])
    },
    grows(
        Action::SpreadSculk,
        &["sculk", "sculk_vein", "sculk_sensor", "sculk_shrieker"],
    ),
    Row {
        vanishes: Some(Action::MeltSnow),
        ..grows(Action::SettleSnow, &["snow"])
    },
    Row {
        vanishes: Some(Action::MeltIce),
        ..grows(Action::FreezeWater, &["ice", "brittle_ice"])
    },
    Row {
        vanishes: Some(Action::MeltFrostedIce),
        ..grows(Action::FreezeUnderfoot, &["frosted_ice"])
    },
    grows(
        Action::HardenLava,
        &["stone", "cobblestone", "obsidian", "basalt"],
    ),
    grows(Action::HardenConcrete, &["#concrete"]),
    grows(
        Action::WeatherCopper,
        &["exposed_*", "weathered_*", "oxidized_*"],
    ),
    grows(Action::LeaveCobwebs, &["cobweb"]),
    vanishes(
        Action::DryCoral,
        &["#corals", "#wall_corals", "#coral_blocks"],
    ),
    vanishes(Action::DryFarmland, &["farmland"]),
    tree(reach(8, 20, 1), &["oak_sapling"]),
    tree(reach(3, 11, 1), &["birch_sapling"]),
    trees([reach(4, 12, 1), reach(9, 34, 5)], &["spruce_sapling"]),
    trees([reach(3, 16, 1), reach(11, 36, 2)], &["jungle_sapling"]),
    tree(reach(8, 13, 1), &["acacia_sapling"]),
    tree(reach(10, 15, 1), &["cherry_sapling"]),
    tree(reach(8, 14, 2), &["dark_oak_sapling"]),
    tree(reach(8, 14, 2), &["pale_oak_sapling"]),
    tree(reach(12, 32, 18), &["mangrove_propagule"]),
    tree(reach(10, 24, 1), &["poplar_sapling"]),
    tree(reach(6, 12, 1), &["azalea", "flowering_azalea"]),
    tree(reach(5, 30, 1), &["crimson_fungus", "warped_fungus"]),
];
