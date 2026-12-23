//! What hurting a being is, what explodes, and which beings change blocks.

use super::blocks::property;
use crate::{Action, Blast, Mob, Shot, Thing};

/// What kind of being something is, as far as hurting it goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Harm {
    /// A player.
    Player,
    /// A peaceful being, tame or not.
    Animal,
    /// A villager or a wandering trader.
    Villager,
    /// A monster or a bat.
    Monster,
    /// An armour stand or a figure like it.
    ArmorStand,
    /// An end crystal.
    Crystal,
    /// A frame.
    Frame,
    /// A painting.
    Painting,
    /// A cushion.
    Cushion,
    /// A boat or minecart.
    Vehicle,
    /// Something shot or thrown.
    Shot,
    /// Anything else, such as an item that lies around: nobody protects it.
    #[default]
    Nothing,
}

/// What the game says a type of being is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Life {
    /// A monster, or a being like the bat that nobody minds.
    Monster,
    /// Any other being.
    Creature,
    /// No being at all: a boat, an arrow.
    Nothing,
}

/// The beings of each kind; the game itself knows the others by their [`Life`]. If one is in
/// several, the first one counts.
pub(super) const HARM: &[(Harm, &[&str])] = &[
    (Harm::Player, &["player"]),
    (Harm::Villager, &["villager", "wandering_trader"]),
    // The game does not count golems among its creatures.
    (
        Harm::Animal,
        &["iron_golem", "snow_golem", "copper_golem", "allay"],
    ),
    (Harm::ArmorStand, &["armor_stand", "mannequin"]),
    (Harm::Crystal, &["end_crystal"]),
    (Harm::Frame, &["item_frame", "glow_item_frame"]),
    (Harm::Painting, &["painting"]),
    (Harm::Cushion, &["cushion"]),
    (Harm::Vehicle, &["#boat", "minecart", "*_minecart"]),
    (
        Harm::Shot,
        &["#arrows", "#impact_projectiles", "fishing_bobber"],
    ),
];

/// What explodes, by the being that does.
pub(super) const BLASTS: &[(Blast, &[&str])] = &[
    (Blast::Creeper, &["creeper"]),
    (Blast::Tnt, &["tnt", "tnt_minecart", "sulfur_cube"]),
    (Blast::Fireball, &["fireball"]),
    (Blast::WitherSkull, &["wither_skull"]),
    (Blast::Wither, &["wither"]),
    (Blast::Dragon, &["ender_dragon"]),
    (Blast::Breeze, &["breeze_wind_charge"]),
    (Blast::WindCharge, &["wind_charge"]),
    (Blast::Crystal, &["end_crystal"]),
];

/// Beings whose changes to blocks have a name of their own.
pub(super) const MOBS: &[(Mob, &[&str])] = &[
    (Mob::Enderman, &["enderman"]),
    (Mob::Ravager, &["ravager"]),
    (Mob::Wither, &["wither"]),
];

/// Rockets from a crossbow, which hurt with a flag of their own.
pub(super) const FIREWORK: &str = "firework_rocket";
/// The damage of explosions.
pub(super) const EXPLODES: &str = "#is_explosion";

impl Harm {
    pub(super) const fn of(life: Life) -> Self {
        match life {
            Life::Monster => Self::Monster,
            Life::Creature => Self::Animal,
            Life::Nothing => Self::Nothing,
        }
    }

    /// What hurting such a being is; `None` if nobody minds. `is_tame` is asked only for animals.
    pub fn hurt(self, is_tame: impl FnOnce() -> bool) -> Option<Action> {
        Some(match self {
            Self::Player => Action::HurtPlayer,
            Self::Animal if is_tame() => Action::HurtTamed,
            Self::Animal => Action::HurtAnimal,
            Self::Villager => Action::HurtVillager,
            Self::Monster => Action::HurtMonster,
            Self::ArmorStand => Action::HurtArmorStand,
            Self::Crystal => Action::HurtCrystal,
            Self::Vehicle => Action::HurtVehicle,
            Self::Frame | Self::Painting | Self::Cushion => Action::BreakHanging,
            Self::Shot | Self::Nothing => return None,
        })
    }

    /// Which thing it is that [`Action::DestroyThing`] is about, if it is one.
    pub const fn thing(self) -> Option<Thing> {
        match self {
            Self::ArmorStand => Some(Thing::ArmorStand),
            Self::Frame => Some(Thing::Frame),
            Self::Painting => Some(Thing::Painting),
            _ => None,
        }
    }

    /// Whether it is a being with a life of its own, which can appear somewhere.
    pub const fn is_alive(self) -> bool {
        matches!(self, Self::Animal | Self::Villager | Self::Monster)
    }
}

/// What something shot or thrown does to the block it hits, written as in
/// `minecraft:campfire[lit=false]`; `None` if nothing. `burns` says whether the shot does.
/// What bursts beside the block is asked for when that happens.
pub fn shoots(block: &str, burns: impl FnOnce() -> bool) -> Option<Action> {
    let (name, properties) = block.split_once('[').unwrap_or((block, ""));
    let name = name.strip_prefix("minecraft:")?;
    Some(match name {
        "target" | "bell" => Action::Shoot(Shot::Operates),
        "decorated_pot" | "chorus_flower" | "pointed_dripstone" => Action::Shoot(Shot::Breaks),
        "big_dripleaf" => Action::TiltDripleaf,
        "tnt" => return burns().then_some(Action::LightTnt),
        _ => {
            let is_out = property(properties, "lit") == Some("false");
            let burns_well = ["campfire", "candle", "candle_cake"];
            let is_light = is_out && burns_well.iter().any(|end| name.ends_with(end));
            return (is_light && burns()).then_some(Action::Shoot(Shot::Lights));
        }
    })
}

/// Potions that harm whoever they hit, without `long_` and `strong_`.
const POTIONS: [&str; 10] = [
    "harming",
    "infested",
    "oozing",
    "poison",
    "slow_falling",
    "slowness",
    "turtle_master",
    "weakness",
    "weaving",
    "wind_charged",
];
/// Effects that harm.
const EFFECTS: [&str; 18] = [
    "bad_omen",
    "blindness",
    "darkness",
    "hunger",
    "infested",
    "instant_damage",
    "levitation",
    "mining_fatigue",
    "nausea",
    "oozing",
    "poison",
    "slow_falling",
    "slowness",
    "unluck",
    "weakness",
    "weaving",
    "wind_charged",
    "wither",
];

/// Whether a potion of this name, such as `minecraft:strong_poison`, harms whom it hits.
pub fn is_harmful_potion(name: &str) -> bool {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let kind = ["long_", "strong_"]
        .iter()
        .find_map(|word| name.strip_prefix(word));
    POTIONS.contains(&kind.unwrap_or(name))
}

/// Whether an effect of this name, such as `minecraft:wither`, harms whoever has it.
pub fn is_harmful_effect(name: &str) -> bool {
    EFFECTS.contains(&name.strip_prefix("minecraft:").unwrap_or(name))
}

/// Whether a block written like that is a door that opens.
pub(super) fn is_door(block: &str) -> bool {
    let name = block.split('[').next().unwrap_or(block);
    name.ends_with("_door")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_does_something_to_few_blocks() {
        let shoots = |block: &str, burns| shoots(&format!("minecraft:{block}"), || burns);
        let shot = |shot| Some(Action::Shoot(shot));
        for (block, cold, burning) in [
            ("stone", None, None),
            ("tnt[unstable=false]", None, Some(Action::LightTnt)),
            (
                "target[power=0]",
                shot(Shot::Operates),
                shot(Shot::Operates),
            ),
            (
                "chorus_flower[age=5]",
                shot(Shot::Breaks),
                shot(Shot::Breaks),
            ),
            ("red_candle[candles=1,lit=false]", None, shot(Shot::Lights)),
            ("soul_campfire[lit=true]", None, None),
            ("furnace[facing=north,lit=false]", None, None),
        ] {
            assert_eq!(
                [shoots(block, false), shoots(block, true)],
                [cold, burning],
                "{block}"
            );
        }
    }

    #[test]
    fn some_potions_harm() {
        for (name, harms) in [
            ("minecraft:strong_harming", true),
            ("minecraft:long_poison", true),
            ("minecraft:turtle_master", true),
            ("minecraft:long_swiftness", false),
            ("minecraft:water", false),
        ] {
            assert_eq!(is_harmful_potion(name), harms, "{name}");
        }
        assert!(is_harmful_effect("minecraft:wither") && !is_harmful_effect("minecraft:luck"));
    }

    #[test]
    fn hurting_depends_on_the_kind_of_being() {
        let hurt = |harm: Harm, is_tame| harm.hurt(|| is_tame);
        assert_eq!(hurt(Harm::Animal, true), Some(Action::HurtTamed));
        assert_eq!(hurt(Harm::Animal, false), Some(Action::HurtAnimal));
        assert_eq!(hurt(Harm::Monster, true), Some(Action::HurtMonster));
        assert_eq!(hurt(Harm::Nothing, false), None);
        assert!(is_door("minecraft:oak_door[half=lower]") && !is_door("minecraft:oak_trapdoor"));
    }
}
