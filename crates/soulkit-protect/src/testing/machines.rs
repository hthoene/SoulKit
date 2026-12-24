//! Situations with machines and nature, at the places of the other tables.

use soulkit::pos::BlockPos;

use super::situations::{PLAYER, Situation, at};
use crate::{Action, Subject};

const fn place(x: i32) -> Subject {
    Subject::Place(at(x))
}

/// Hoppers, dispensers, falling blocks, fluids and trees. A piston is among
/// [`BLOCKS`](super::BLOCKS).
pub const MACHINES: &[Situation] = &[
    Situation::new(
        "a hopper takes from a chest at home",
        Action::MoveItem,
        place(4),
        &[at(5)],
    ),
    Situation::new(
        "a hopper takes from a chest next door",
        Action::MoveItem,
        place(4),
        &[at(25)],
    ),
    Situation::new(
        "a hopper in between takes from a chest at home",
        Action::MoveItem,
        place(16),
        &[at(15)],
    ),
    Situation::new(
        "a hopper far away takes from a chest there",
        Action::MoveItem,
        place(5000),
        &[at(5001)],
    ),
    Situation::new(
        "a hopper minecart takes from a chest at home",
        Action::MoveItem,
        Subject::Unknown,
        &[at(5)],
    ),
    Situation::new(
        "a dispenser places water over the edge",
        Action::Place,
        place(15),
        &[at(16)],
    ),
    Situation::new(
        "a dispenser launches a boat at home",
        Action::PlaceVehicle,
        place(4),
        &[at(5)],
    ),
    Situation::new(
        "a dispenser lights TNT next door",
        Action::LightTnt,
        place(4),
        &[at(20)],
    ),
    Situation::new(
        "a dispenser bursts a wind charge at home",
        Action::BurstWind,
        place(4),
        &[at(5)],
    ),
    Situation::new(
        "sand from home lands at home",
        Action::Land,
        place(4),
        &[at(4)],
    )
    .from(4),
    Situation::new(
        "sand from in between lands at home",
        Action::Land,
        place(16),
        &[at(15)],
    )
    .from(16),
    Situation::new(
        "sand from home lands in between",
        Action::Land,
        place(15),
        &[at(16)],
    )
    .from(15),
    Situation::new(
        "sand from nowhere lands at home",
        Action::Land,
        Subject::Unknown,
        &[at(4)],
    ),
    Situation::new("water flows at home", Action::FlowWater, place(4), &[at(5)]).from(4),
    Situation::new(
        "water flows from in between into a home",
        Action::FlowWater,
        place(16),
        &[at(15)],
    )
    .from(16),
    Situation::new(
        "lava flows from home to next door",
        Action::FlowLava,
        place(4),
        &[at(20)],
    )
    .from(4),
    Situation::new(
        "a tree grows at home",
        Action::GrowTree,
        place(5),
        &[at(4), at(5), at(6)],
    ),
    Situation::new(
        "a tree grows over the edge",
        Action::GrowTree,
        PLAYER,
        &[at(14), at(15), at(16)],
    )
    .from(14)
    .each(),
    Situation::new(
        "a tree that nobody fertilized grows to next door",
        Action::GrowTree,
        place(14),
        &[at(14), at(15), at(16), at(20)],
    )
    .from(14)
    .each(),
    Situation::new(
        "bone meal lets grass grow over the edge",
        Action::FertilizeGround,
        PLAYER,
        &[at(15), at(16), at(20)],
    )
    .from(14)
    .each(),
    Situation::new(
        "a dispenser lets grass grow over the edge",
        Action::FertilizeGround,
        place(16),
        &[at(15), at(16), at(20)],
    )
    .from(16)
    .each(),
];

const HOME: &[BlockPos] = &[at(5)];
const BETWEEN: &[BlockPos] = &[at(17)];
const FAR: &[BlockPos] = &[at(5000)];

const fn nature(name: &'static str, action: Action, places: &'static [BlockPos]) -> Situation {
    Situation::new(name, action, Subject::Unknown, places)
}

/// What happens without anybody, each on its own.
pub const NATURE: &[Situation] = &[
    nature("lava hardens", Action::HardenLava, HOME),
    nature("concrete hardens", Action::HardenConcrete, HOME),
    nature("fire spreads", Action::SpreadFire, HOME),
    nature("fire spreads in between", Action::SpreadFire, BETWEEN),
    nature("fire spreads far away", Action::SpreadFire, FAR),
    nature("a block burns away", Action::Burn, HOME),
    nature("lava lights a fire", Action::LightByLava, HOME),
    nature("lightning lights a fire", Action::LightByLightning, HOME),
    nature("wheat grows", Action::GrowCrop, HOME),
    nature("kelp grows", Action::GrowKelp, HOME),
    nature("vines grow", Action::GrowVine, HOME),
    nature("vines grow in between", Action::GrowVine, BETWEEN),
    nature("dripstone grows", Action::GrowRock, HOME),
    nature("grass spreads", Action::SpreadGrass, HOME),
    nature("mycelium spreads", Action::SpreadMycelium, HOME),
    nature("mushrooms spread", Action::SpreadMushroom, HOME),
    nature("sculk spreads", Action::SpreadSculk, HOME),
    nature("snow settles", Action::SettleSnow, HOME),
    nature("snow melts", Action::MeltSnow, HOME),
    nature("water freezes", Action::FreezeWater, HOME),
    nature("ice melts", Action::MeltIce, HOME),
    nature("water freezes underfoot", Action::FreezeUnderfoot, HOME),
    nature("frosted ice melts", Action::MeltFrostedIce, HOME),
    nature("a snow golem leaves snow", Action::TrailSnow, HOME),
    nature("leaves decay", Action::DecayLeaves, HOME),
    nature("copper weathers", Action::WeatherCopper, HOME),
    nature("coral dries", Action::DryCoral, HOME),
    nature("farmland dries", Action::DryFarmland, HOME),
    nature("farmland gets wet", Action::MoistenFarmland, HOME),
];
