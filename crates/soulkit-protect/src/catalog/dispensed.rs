//! What a dispenser does with an item at the block in front of it.

use super::Held;
use crate::Action;

/// What it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Dispensed {
    /// Always the same.
    Does(Action),
    /// This, as if somebody clicked the block with it, but only on a block with which that is so.
    /// Any other one is as good as none, and the item drops.
    Uses(Held, Action),
    /// This, unless there is only air or a fluid.
    Changes(Action),
}

use Dispensed::{Changes, Does, Uses};

/// A step of an item that says itself what a dispenser does with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// It does this.
    Is(Dispensed),
    /// It shoots the item.
    Shoots,
}

/// Steps that are missing here do nothing to a block, or have an event of their own.
const STEPS: &[(&str, Step)] = &[
    ("place_block", Step::Is(Does(Action::Place))),
    ("empty_bucket", Step::Is(Does(Action::Place))),
    (
        "spawn_golem_from_carved_pumpkin",
        Step::Is(Does(Action::Place)),
    ),
    (
        "spawn_wither_from_wither_skeleton_skull",
        Step::Is(Does(Action::Place)),
    ),
    ("fill_bucket", Step::Is(Does(Action::Break))),
    ("ignite", Step::Is(Does(Action::Light))),
    ("spawn_tnt", Step::Is(Does(Action::LightTnt))),
    ("grow_plant", Step::Is(Does(Action::Fertilize))),
    ("place_boat", Step::Is(Does(Action::PlaceVehicle))),
    ("place_minecart", Step::Is(Does(Action::PlaceVehicle))),
    ("place_armor_stand", Step::Is(Does(Action::PlaceThing))),
    ("spawn_mob", Step::Is(Does(Action::SpawnBeing))),
    ("shear", Step::Is(Uses(Held::Shears, Action::ShearBlock))),
    (
        "fill_bottle",
        Step::Is(Uses(Held::Bottle, Action::UseBlock)),
    ),
    (
        "charge_respawn_anchor",
        Step::Is(Uses(Held::Other, Action::UseAnchor)),
    ),
    (
        "convert_to_mud",
        Step::Is(Uses(Held::Potion, Action::Rework)),
    ),
    ("transform_block", Step::Is(Changes(Action::Rework))),
    ("shoot_projectile", Step::Shoots),
];

/// The known steps in a list of them, written as SNBT or JSON. Other lists with a `type` inside
/// share no names with them.
pub(super) fn steps(list: &str) -> impl Iterator<Item = Step> {
    list.split("type").skip(1).filter_map(|rest| {
        let after = rest.trim_start_matches(['"', '\'']).trim_start();
        let value = after.strip_prefix(':')?.trim_start();
        let value = value.trim_start_matches(['"', '\'']);
        let name = value.split(['"', '\'', ',', '}']).next()?.trim();
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        STEPS
            .iter()
            .find(|(step, _)| *step == name)
            .map(|&(_, step)| step)
    })
}

/// Items that are in no row are dropped or shot. What shot things do is asked where they hit.
pub(super) const ROWS: &[(Dispensed, &[&str])] = &[
    (
        Does(Action::Place),
        &[
            "water_bucket",
            "lava_bucket",
            "powder_snow_bucket",
            "cod_bucket",
            "salmon_bucket",
            "tropical_fish_bucket",
            "pufferfish_bucket",
            "axolotl_bucket",
            "tadpole_bucket",
            "sulfur_cube_bucket",
            "#shulker_boxes",
            "carved_pumpkin",
            "wither_skeleton_skull",
        ],
    ),
    (Does(Action::Break), &["bucket"]),
    (Does(Action::Light), &["#creeper_igniters"]),
    (Does(Action::LightTnt), &["tnt"]),
    (Does(Action::Fertilize), &["bone_meal"]),
    (Does(Action::BurstWind), &["wind_charge"]),
    (
        Does(Action::PlaceVehicle),
        &["#boats", "minecart", "*_minecart"],
    ),
    (Does(Action::PlaceThing), &["armor_stand"]),
    (Does(Action::SpawnBeing), &["*_spawn_egg"]),
    (Uses(Held::Shears, Action::ShearBlock), &["shears"]),
    (Uses(Held::Bottle, Action::UseBlock), &["glass_bottle"]),
    (Uses(Held::Wax, Action::Rework), &["honeycomb"]),
    (Uses(Held::Potion, Action::Rework), &["potion"]),
    (Uses(Held::Other, Action::UseAnchor), &["glowstone"]),
];
