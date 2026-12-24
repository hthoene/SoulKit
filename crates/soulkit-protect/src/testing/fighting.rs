//! Fighting, explosions, beings and vehicles.

use super::BEN;
use super::situations::{PLAYER, Situation, at};
use crate::{Action, Blast, Mob, Origin, Shot, Subject, Thing};

/// A creature that stands at Anna's.
const HERE: Subject = Subject::Place(at(3));

/// Fighting, explosions, beings and vehicles, at the same places as [`BLOCKS`](super::BLOCKS).
pub const FIGHTING: &[Situation] = &[
    Situation::new(
        "a player hits another at home",
        Action::HurtPlayer,
        PLAYER,
        &[at(5)],
    ),
    Situation::next_door("a player hits another next door", Action::HurtPlayer),
    Situation::next_door(
        "a player hits another from next door",
        Action::HurtPlayerFrom,
    ),
    Situation::next_door("a player hits an animal next door", Action::HurtAnimal),
    Situation::next_door("a player hits a tame animal next door", Action::HurtTamed),
    Situation::next_door("a player hits a villager next door", Action::HurtVillager),
    Situation::next_door("a player hits a monster next door", Action::HurtMonster),
    Situation::next_door(
        "a player hits an armour stand next door",
        Action::HurtArmorStand,
    ),
    Situation::next_door(
        "a player hits an end crystal next door",
        Action::HurtCrystal,
    ),
    Situation::next_door("a player hits a boat next door", Action::HurtVehicle),
    Situation::next_door("a player walks into a boat next door", Action::PushVehicle),
    Situation::next_door(
        "a player's firework hurts somebody next door",
        Action::HurtByFirework,
    ),
    Situation::next_door("a player throws a potion next door", Action::SplashPotion),
    Situation::next_door(
        "a player shoots at a pot next door",
        Action::Shoot(Shot::Breaks),
    ),
    Situation::next_door(
        "a player shoots at a bell next door",
        Action::Shoot(Shot::Operates),
    ),
    Situation::next_door(
        "a player lights a candle with an arrow next door",
        Action::Shoot(Shot::Lights),
    ),
    Situation::next_door("a player makes a portal next door", Action::MakePortal),
    Situation::next_door("a player fishes next door", Action::Fish),
    Situation::next_door(
        "a dying player leaves cobwebs next door",
        Action::LeaveCobwebs,
    ),
    Situation::new(
        "a mob hurts a player at home",
        Action::MobHurtsPlayer,
        HERE,
        &[at(5)],
    ),
    Situation::new(
        "a wolf bites a sheep at home",
        Action::HurtAnimal,
        HERE,
        &[at(5)],
    ),
    Situation::new(
        "a wolf bites a sheep next door",
        Action::HurtAnimal,
        HERE,
        &[at(20)],
    ),
    Situation::new(
        "a creeper hurts a sheep over the edge",
        Action::HurtByBlast(Blast::Creeper),
        HERE,
        &[at(20)],
    )
    .from(14),
    Situation::new(
        "a creeper explodes near the edge",
        Action::Explode(Blast::Creeper),
        HERE,
        &[at(15), at(16), at(20)],
    )
    .from(14)
    .each(),
    Situation::new(
        "a creeper that hunts Ben explodes there",
        Action::Explode(Blast::Creeper),
        Subject::Player(BEN),
        &[at(15), at(16), at(20)],
    )
    .from(14)
    .each(),
    Situation::new(
        "a mob appears at home",
        Action::Appear(Origin::Nature),
        Subject::Unknown,
        &[at(5)],
    ),
    Situation::new(
        "an enderman takes a block at home",
        Action::MobBreaks(Mob::Enderman),
        HERE,
        &[at(4)],
    ),
    Situation::new(
        "a sheep eats grass at home",
        Action::MobChanges(Mob::Other),
        HERE,
        &[at(4)],
    ),
    Situation::new(
        "an enderman next door puts a block here",
        Action::MobPlaces(Mob::Enderman),
        Subject::Place(at(25)),
        &[at(4)],
    ),
    Situation::new(
        "a skeleton shoots a painting next door",
        Action::DestroyThing(Thing::Painting),
        HERE,
        &[at(20)],
    ),
    Situation::new(
        "an empty minecart rolls over the edge",
        Action::RollVehicle,
        Subject::Unknown,
        &[at(16)],
    )
    .from(15),
];
