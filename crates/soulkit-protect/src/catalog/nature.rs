//! What grows, forms, melts and flows by itself.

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
    /// What it is when it flows somewhere, or jumps there.
    pub flows: Option<Action>,
    /// Whether something falls through it.
    pub is_passable: bool,
}

const NOTHING: Row = Row {
    blocks: &[],
    appears: None,
    vanishes: None,
    flows: None,
    is_passable: false,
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

/// If a block is in several rows, the first one counts.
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
    Row {
        blocks: &["dragon_egg"],
        flows: Some(Action::JumpEgg),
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
    grows(Action::SpreadMushroom, &["brown_mushroom", "red_mushroom"]),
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
];
