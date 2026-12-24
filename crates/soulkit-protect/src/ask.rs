//! The way from a case and its places to the answer, the cheap questions first: what lies there,
//! who is behind it, may it.
//!
//! Finding out who is behind an arrow asks the server. So that is a function, which is called
//! only if something lies there; what it finds stands in the case afterwards.

use soulkit::pos::{BlockBox, BlockPos};

use crate::{Case, Ground, Spot, Subject};

/// Whether it may happen at all of these places together, such as breaking both halves of a door.
pub fn all<G: Ground>(
    ground: &G,
    case: &mut Case,
    places: &[BlockPos],
    who: impl FnOnce() -> Subject,
) -> Result<(), G::Why> {
    spot(ground, case, places, who).map_or(Ok(()), |spot| spot.may(case, places))
}

/// Asks for each place on its own, such as for the blocks of an explosion: `stay` gets the index
/// of each one where it may not happen. An error refuses all of it.
pub fn each<G: Ground>(
    ground: &G,
    case: &mut Case,
    places: &[BlockPos],
    who: impl FnOnce() -> Subject,
    stay: impl FnMut(usize),
) -> Result<(), G::Why> {
    spot(ground, case, places, who).map_or(Ok(()), |spot| spot.sift(case, places, stay))
}

fn spot<'a, G: Ground>(
    ground: &'a G,
    case: &mut Case,
    places: &[BlockPos],
    who: impl FnOnce() -> Subject,
) -> Option<G::Spot<'a>> {
    let spot = ground.spot(case.action, around(case.from, places)?)?;
    case.subject = who();
    Some(spot)
}

/// The box around all places and where it comes from; `None` without a place.
fn around(from: Option<BlockPos>, places: &[BlockPos]) -> Option<BlockBox> {
    let (&first, rest) = places.split_first()?;
    let start = BlockBox::new(first, from.unwrap_or(first));
    let boxes = rest.iter().map(|&at| BlockBox::new(at, at));
    Some(boxes.fold(start, |all, one| all.union(&one)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{ANNA, Squares};
    use crate::{Action, What};

    #[test]
    fn nobody_is_looked_for_where_nothing_lies() {
        let mut case = Case::new(Action::Break, What::Nothing);
        let far = [BlockPos::new(5000, 64, 0)];
        let who = || panic!("asked who it is");
        assert_eq!(all(&Squares::example(), &mut case, &far, who), Ok(()));
        assert_eq!(case.subject, Subject::Unknown);
    }

    #[test]
    fn whoever_was_found_stands_in_the_case() {
        let mut case = Case::new(Action::Break, What::Nothing);
        let who = || Subject::Player(ANNA);
        let here = [BlockPos::new(5, 64, 5)];
        assert_eq!(all(&Squares::example(), &mut case, &here, who), Ok(()));
        assert_eq!(case.subject, Subject::Player(ANNA));
    }

    #[test]
    fn the_box_holds_all_places_and_the_origin() {
        let at = BlockPos::new;
        let all = around(Some(at(9, 1, 0)), &[at(3, 2, 0), at(4, 0, -7)]);
        assert_eq!(all, Some(BlockBox::new(at(3, 0, -7), at(9, 2, 0))));
        assert_eq!(around(Some(at(9, 1, 0)), &[]), None);
    }
}
