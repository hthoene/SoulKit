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
}

use Dispensed::{Does, Uses};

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
