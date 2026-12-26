//! Squares with one owner each, and paths between them that belong to nobody.

use std::collections::BTreeMap;

use soulkit::pos::{BlockBox, BlockPos};

use crate::{Action, Case, Ground, Spot, Subject};

/// The UUID of the player `Anna`.
pub const ANNA: u128 = 1;
/// The UUID of the player `Ben`.
pub const BEN: u128 = 2;

/// Blocks along the edge of a square.
const EDGE: i32 = 16;
/// The same with the path behind it.
const STEP: i32 = EDGE + 4;

/// Rules for trying out what asks them: only its owner changes a square, and nothing reaches from
/// one into another. Outside of their area they have no say.
#[derive(Clone, Debug)]
pub struct Squares {
    area: BlockBox,
    owners: BTreeMap<[i32; 2], u128>,
}

/// Why the squares refuse something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It is on a path or comes from one.
    Path,
    /// The square belongs to somebody else or to nobody.
    NotYours,
    /// It comes from another square or from outside.
    Crosses,
}

/// What is at a block of the area.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lot {
    Path,
    Square([i32; 2]),
}

impl Squares {
    /// Squares in an area. The first one begins at 0, 0, the next one 20 blocks further; the
    /// owners stand beside the numbers of their squares along x and z.
    pub fn new(area: BlockBox, owners: impl IntoIterator<Item = ([i32; 2], u128)>) -> Self {
        Self {
            area,
            owners: owners.into_iter().collect(),
        }
    }

    /// Those of the tables of situations: 0, 0 to 15, 15 is Anna's, 20, 0 to 35, 15 is Ben's, and
    /// the area ends 1000 blocks from the middle.
    pub fn example() -> Self {
        let area = BlockBox::new(
            BlockPos::new(-1000, -64, -1000),
            BlockPos::new(1000, 319, 1000),
        );
        Self::new(area, [([0, 0], ANNA), ([1, 0], BEN)])
    }

    /// `None` outside of the area.
    fn lot(&self, at: BlockPos) -> Option<Lot> {
        let is_path = [at.x, at.z].iter().any(|n| n.rem_euclid(STEP) >= EDGE);
        self.area.contains(at).then_some(if is_path {
            Lot::Path
        } else {
            Lot::Square([at.x, at.z].map(|n| n.div_euclid(STEP)))
        })
    }

    fn check(&self, case: &Case, place: BlockPos) -> Result<(), Why> {
        let square = match self.lot(place) {
            None => return Ok(()),
            Some(Lot::Path) => return Err(Why::Path),
            Some(Lot::Square(square)) => square,
        };
        let reaches = |from| {
            if self.lot(from) == Some(Lot::Square(square)) {
                Ok(())
            } else {
                Err(Why::Crosses)
            }
        };
        match case.action {
            Action::Break
            | Action::Place
            | Action::Light
            | Action::LightTnt
            | Action::Fertilize
            | Action::FertilizeGround
            | Action::Rework
            | Action::ShearBlock
            | Action::Operate
            | Action::OpenContainer
            | Action::UseAnvil
            | Action::AdjustBlock
            | Action::PutOutCandle
            | Action::LightCandle
            | Action::PutOutCampfire
            | Action::EditSign
            | Action::DyeSign
            | Action::PutBook
            | Action::TakeBook
            | Action::FillCauldron
            | Action::EmptyCauldron
            | Action::FillComposter
            | Action::FillPortalFrame
            | Action::TurnStatue
            | Action::Sleep
            | Action::UseAnchor
            | Action::UseBlock
            | Action::CopyBlock
            | Action::PressPlate
            | Action::PickUp
            | Action::Drop
            | Action::Fish
            | Action::CrossTripwire
            | Action::SetOffSensor
            | Action::TiltDripleaf
            | Action::LightOre
            | Action::Trample
            | Action::PutOutSelf
            | Action::JoinChest
            | Action::SplitChest
            | Action::SpawnBeing
            | Action::SpawnInFluid
            | Action::UseBeing
            | Action::LightCreeper
            | Action::GiveToAllay
            | Action::Mount
            | Action::OpenMinecart
            | Action::UseInteraction
            | Action::ChangeArmorStand
            | Action::TurnFrame
            | Action::ChangeFrame
            | Action::UseKnot
            | Action::BreakHanging
            | Action::PlaceThing
            | Action::PlaceVehicle
            | Action::PushVehicle
            | Action::HurtPlayer
            | Action::BlowUpPlayer
            | Action::PushWithMace
            | Action::HurtAnimal
            | Action::HurtTamed
            | Action::HurtVillager
            | Action::HurtArmorStand
            | Action::HurtCrystal
            | Action::HurtVehicle
            | Action::HurtByFirework
            | Action::MobBreaks(_)
            | Action::MobPlaces(_)
            | Action::MobChanges(_)
            | Action::LeaveCobwebs
            | Action::DestroyThing(_)
            | Action::Shoot(_)
            | Action::MakePortal
            | Action::LightPortal
            | Action::MoveItem
            | Action::TakeItem
            | Action::CarryItem
            | Action::SwapDisc
            | Action::SoakUp
            | Action::Land
            | Action::BurstWind
            | Action::FlowWater
            | Action::FlowLava
            | Action::JumpEgg
            | Action::GrowTree => match case.subject {
                Subject::Player(player) if self.owners.get(&square) == Some(&player) => Ok(()),
                Subject::Place(block) => reaches(block),
                Subject::Player(_) | Subject::Unknown => Err(Why::NotYours),
            },
            // Everybody may do the first ones. The others say neither where they come from nor who
            // is behind them.
            Action::UseWorkstation
            | Action::OpenEnderChest
            | Action::EnterPortal(_)
            | Action::Trade
            | Action::HurtPlayerFrom
            | Action::HurtMonster
            | Action::MobHurtsPlayer
            | Action::SplashPotion
            | Action::Appear(_)
            | Action::HardenLava
            | Action::HardenConcrete
            | Action::SpreadFire
            | Action::Burn
            | Action::LightByLava
            | Action::LightByLightning
            | Action::GrowCrop
            | Action::GrowKelp
            | Action::GrowVine
            | Action::GrowRock
            | Action::SpreadGrass
            | Action::SpreadMycelium
            | Action::SpreadMushroom
            | Action::SpreadSculk
            | Action::SettleSnow
            | Action::MeltSnow
            | Action::FreezeWater
            | Action::MeltIce
            | Action::FreezeUnderfoot
            | Action::MeltFrostedIce
            | Action::TrailSnow
            | Action::DecayLeaves
            | Action::WeatherCopper
            | Action::DryCoral
            | Action::DryFarmland
            | Action::MoistenFarmland => Ok(()),
            Action::PushBlock
            | Action::Explode(_)
            | Action::HurtByBlast(_)
            | Action::PushByBlast(_)
            | Action::RollVehicle => reaches(case.from.unwrap_or(place)),
        }
    }
}

impl Ground for Squares {
    type Why = Why;
    type Spot<'a> = &'a Self;

    fn spot(&self, _: Action, within: BlockBox) -> Option<&Self> {
        self.area.intersection(&within).map(|_| self)
    }
}

impl Spot for &Squares {
    type Why = Why;

    fn may(&self, case: &Case, places: &[BlockPos]) -> Result<(), Why> {
        places.iter().try_for_each(|&at| self.check(case, at))
    }

    fn sift(
        &self,
        case: &Case,
        places: &[BlockPos],
        mut stay: impl FnMut(usize),
    ) -> Result<(), Why> {
        if case.from.and_then(|from| self.lot(from)) == Some(Lot::Path) {
            return Err(Why::Path);
        }
        for (index, &at) in places.iter().enumerate() {
            if self.check(case, at).is_err() {
                stay(index);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{BLOCKS, FIGHTING, MACHINES, NATURE, USING, answers};

    #[test]
    fn blocks() {
        let squares = Squares::example();
        assert_eq!(
            answers(&squares, BLOCKS),
            [
                ("a player breaks a block at home", "yes"),
                ("a player breaks a block next door", "no: NotYours"),
                ("a player breaks a block in between", "no: Path"),
                ("a player breaks a block far away", "yes"),
                ("a player places a bed over the edge", "no: Path"),
                ("a block breaks one at home", "yes"),
                ("a block breaks one next door", "no: Crosses"),
                ("nobody known breaks a block", "no: NotYours"),
                ("a piston pushes at home", "yes"),
                ("a piston pushes over the edge", "no: Path"),
                ("a piston far away pushes", "yes"),
                ("an explosion near the edge", "all but 2, 3"),
                ("an explosion in between", "no: Path"),
            ]
            .map(|(name, answer)| (name, answer.to_owned()))
        );
    }
    #[test]
    fn using() {
        let squares = Squares::example();
        assert_eq!(
            answers(&squares, USING),
            [
                ("a player opens a chest at home", "yes"),
                ("a player opens a chest next door", "no: NotYours"),
                ("a player opens a chest far away", "yes"),
                ("a player opens a double chest over the edge", "no: Path"),
                ("a player uses a crafting table next door", "yes"),
                ("a player steps on a plate next door", "no: NotYours"),
                ("a player presses a button next door", "no: NotYours"),
                (
                    "a player walks through a tripwire next door",
                    "no: NotYours"
                ),
                ("a player sets off a sensor next door", "no: NotYours"),
                (
                    "a burning player goes out in powder snow next door",
                    "no: NotYours"
                ),
                ("a player lights a candle next door", "no: NotYours"),
                ("a player puts out a candle next door", "no: NotYours"),
                ("a player lights a campfire next door", "no: NotYours"),
                ("a player puts out a campfire next door", "no: NotYours"),
                ("a player uses bone meal on wheat next door", "no: NotYours"),
                ("a player uses bone meal on grass next door", "no: NotYours"),
                ("a player tills next door", "no: NotYours"),
                ("a player writes on a sign next door", "no: NotYours"),
                ("a player dyes a sign next door", "no: NotYours"),
                (
                    "a player takes the book of a lectern next door",
                    "no: NotYours"
                ),
                (
                    "a player copies a chest with its contents next door",
                    "no: NotYours"
                ),
                (
                    "a player turns what is in a frame next door",
                    "no: NotYours"
                ),
                ("a player breaks a frame next door", "no: NotYours"),
                (
                    "a player takes a lead off its knot next door",
                    "no: NotYours"
                ),
                ("a player clicks an interaction next door", "no: NotYours"),
                ("a player trades next door", "yes"),
                ("a player mounts a horse next door", "no: NotYours"),
                ("a player dresses an armour stand next door", "no: NotYours"),
                ("a player places an armour stand next door", "no: NotYours"),
                ("a player places a boat next door", "no: NotYours"),
            ]
            .map(|(name, answer)| (name, answer.to_owned()))
        );
    }

    #[test]
    fn machines() {
        let squares = Squares::example();
        assert_eq!(
            answers(&squares, MACHINES),
            [
                ("a hopper takes from a chest at home", "yes"),
                ("a hopper takes from a chest next door", "no: Crosses"),
                (
                    "a hopper in between takes from a chest at home",
                    "no: Crosses"
                ),
                ("a hopper far away takes from a chest there", "yes"),
                (
                    "a hopper minecart takes from a chest at home",
                    "no: NotYours"
                ),
                ("a dispenser places water over the edge", "no: Path"),
                ("a dispenser launches a boat at home", "yes"),
                ("a dispenser lights TNT next door", "no: Crosses"),
                ("a dispenser bursts a wind charge at home", "yes"),
                ("sand from home lands at home", "yes"),
                ("sand from in between lands at home", "no: Crosses"),
                ("sand from home lands in between", "no: Path"),
                ("sand from nowhere lands at home", "no: NotYours"),
                ("water flows at home", "yes"),
                ("water flows from in between into a home", "no: Crosses"),
                ("lava flows from home to next door", "no: Crosses"),
                ("a tree grows at home", "yes"),
                ("a tree grows over the edge", "all but 2"),
                (
                    "a tree that nobody fertilized grows to next door",
                    "all but 2, 3",
                ),
                ("bone meal lets grass grow over the edge", "all but 1, 2"),
                ("a dispenser lets grass grow over the edge", "no: Path",),
            ]
            .map(|(name, answer)| (name, answer.to_owned()))
        );
    }

    #[test]
    fn fighting() {
        let answers = answers(&Squares::example(), FIGHTING).into_iter();
        let refused: Vec<_> = answers.filter(|(_, answer)| answer != "yes").collect();
        assert_eq!(
            refused,
            [
                ("a player hits another next door", "no: NotYours"),
                ("a player hits an animal next door", "no: NotYours"),
                ("a player hits a tame animal next door", "no: NotYours"),
                ("a player hits a villager next door", "no: NotYours"),
                ("a player hits an armour stand next door", "no: NotYours"),
                ("a player hits an end crystal next door", "no: NotYours"),
                ("a player hits a boat next door", "no: NotYours"),
                ("a player walks into a boat next door", "no: NotYours"),
                (
                    "a player's firework hurts somebody next door",
                    "no: NotYours"
                ),
                ("a player shoots at a pot next door", "no: NotYours"),
                ("a player shoots at a bell next door", "no: NotYours"),
                (
                    "a player lights a candle with an arrow next door",
                    "no: NotYours"
                ),
                ("a player makes a portal next door", "no: NotYours"),
                ("a player fishes next door", "no: NotYours"),
                ("a dying player leaves cobwebs next door", "no: NotYours"),
                ("a wolf bites a sheep next door", "no: Crosses"),
                ("a creeper hurts a sheep over the edge", "no: Crosses"),
                ("a creeper explodes near the edge", "all but 1, 2"),
                ("a creeper that hunts Ben explodes there", "all but 1, 2"),
                ("an enderman next door puts a block here", "no: Crosses"),
                ("a skeleton shoots a painting next door", "no: Crosses"),
                ("an empty minecart rolls over the edge", "no: Path"),
            ]
            .map(|(name, answer)| (name, answer.to_owned()))
        );
    }

    /// What has no source cannot be judged by where it comes from.
    #[test]
    fn nature() {
        let squares = Squares::example();
        for (name, answer) in answers(&squares, NATURE) {
            let is_between = name.ends_with("in between");
            assert_eq!(
                answer,
                if is_between { "no: Path" } else { "yes" },
                "{name}"
            );
        }
    }
}
