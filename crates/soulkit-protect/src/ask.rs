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

/// So many places of a whole box are asked for at once.
const AT_ONCE: usize = 64;

/// Whether it may happen everywhere in a box, such as a tree that could grow anywhere there. That
/// takes a while for a large box, but only if something lies there.
pub fn whole<G: Ground>(
    ground: &G,
    case: &mut Case,
    within: BlockBox,
    who: impl FnOnce() -> Subject,
) -> Result<(), G::Why> {
    let around = case
        .from
        .map_or(within, |from| within.union(&BlockBox::new(from, from)));
    let Some(spot) = ground.spot(case.action, around) else {
        return Ok(());
    };
    case.subject = who();
    let (min, max) = (within.min(), within.max());
    let mut places = [min; AT_ONCE];
    let mut count = 0;
    for y in min.y..=max.y {
        for z in min.z..=max.z {
            for x in min.x..=max.x {
                places[count] = BlockPos::new(x, y, z);
                count += 1;
                if count == AT_ONCE {
                    spot.may(case, &places)?;
                    count = 0;
                }
            }
        }
    }
    spot.may(case, &places[..count])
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
    fn a_whole_box_is_asked_to_its_last_block() {
        let ask = |x| {
            let mut case = Case::new(Action::Break, What::Nothing);
            let within = BlockBox::new(BlockPos::new(0, 60, 0), BlockPos::new(x, 70, 15));
            whole(&Squares::example(), &mut case, within, || {
                Subject::Player(ANNA)
            })
        };
        assert!(ask(15).is_ok() && ask(16).is_err());
    }

    #[test]
    fn the_box_holds_all_places_and_the_origin() {
        let at = BlockPos::new;
        let all = around(Some(at(9, 1, 0)), &[at(3, 2, 0), at(4, 0, -7)]);
        assert_eq!(all, Some(BlockBox::new(at(3, 0, -7), at(9, 2, 0))));
        assert_eq!(around(Some(at(9, 1, 0)), &[]), None);
    }
}
