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
            Action::UseWorkstation => Ok(()),
            Action::Break
            | Action::Place
            | Action::Operate
            | Action::OpenContainer
            | Action::UseAnvil
            | Action::AdjustBlock
            | Action::PutOutCandle
            | Action::EditSign
            | Action::TurnStatue
            | Action::Sleep
            | Action::UseAnchor
            | Action::UseBlock
            | Action::PressPlate
            | Action::CrossTripwire
            | Action::SetOffSensor
            | Action::TiltDripleaf
            | Action::LightOre
            | Action::Trample => match case.subject {
                Subject::Player(player) if self.owners.get(&square) == Some(&player) => Ok(()),
                Subject::Place(block) => reaches(block),
                Subject::Player(_) | Subject::Unknown => Err(Why::NotYours),
            },
            Action::PushBlock | Action::Explode => reaches(case.from.unwrap_or(place)),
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
    use crate::testing::{BLOCKS, USING, answers};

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
            ]
            .map(|(name, answer)| (name, answer.to_owned()))
        );
    }
}
