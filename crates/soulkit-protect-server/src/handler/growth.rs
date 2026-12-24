//! Trees, huge mushrooms, huge fungi and whatever bone meal lets grow, block by block.
//!
//! The server names all blocks before the first one changes. So something at a border grows as far
//! as it may. Whether bone meal may be used on a block at all is asked before, in `blocks` and
//! `dispensers`.

use soulkit::pos::{BlockBox, BlockPos};
use soulkit_protect::{Action, BlockState, Case, Subject, What};
use soulkit_server::sdk::event::{Event as _, GrowthBlocks, GrowthBlocksEvent};
use soulkit_server::sdk::{Ctx, Result};

use super::read::{block, named};
use super::{Handlers, IsTopic, Topic};
use crate::{Holds, Protects, Refusal, refuse};

pub(super) fn register<P, T, L>(handlers: &mut Handlers<'_, P, T, L>) -> Result<()>
where
    P: Protects,
    T: IsTopic,
    L: Holds<P>,
{
    handlers.add::<GrowthBlocks>(Topic::Growth, grows)
}

fn grows<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut GrowthBlocksEvent<'_>) {
    let (world, at) = (event.world(), block(event.pos()));
    let state = BlockState(event.state());
    let itself = BlockBox::new(at, at);
    let blocks = event.blocks();
    let within = blocks.iter().fold(itself, |all, &one| {
        all.union(&BlockBox::new(block(one), block(one)))
    });
    let is_tree = !event.feature().is_empty();
    // One plant that gets higher, such as kelp or a dripleaf: part of it would break.
    let is_column = within.min().x == within.max().x && within.min().z == within.max().z;
    if !is_tree && within == itself {
        // Only the block the bone meal is used on, which has been asked before.
        return;
    }
    let action = if is_tree {
        Action::GrowTree
    } else {
        protects.kept().catalog().fertilized(state)
    };
    if !refuse::is_asked(protects, world, action, within) {
        return;
    }
    let places: Vec<_> = blocks.iter().copied().map(block).collect();
    // For a dispenser it is the block in front of it: the event does not name its own place.
    let subject = named(event.player()).map_or(Subject::Place(at), |player| {
        Subject::Player(player.to_u128())
    });
    let mut case = Case::new(action, What::Block(state)).from(at);
    let mut stay = Vec::new();
    let who = || subject;
    let refused = refuse::each(protects, world, &mut case, &places, who, |index| {
        stay.push(index);
    });
    if let Some(why) = refused {
        event.cancel();
        let refusal = Refusal {
            world,
            case: &case,
            places: &[at],
            why,
        };
        refuse::report(protects, ctx, &refusal);
        return;
    }
    if stay.is_empty() {
        return;
    }
    let catalog = protects.kept().catalog();
    let states = event.states();
    let other_half = |index: usize| {
        let halves = catalog.halves(BlockState(*states.get(index)?), *places.get(index)?);
        let &[_, other] = halves.as_slice() else {
            return None;
        };
        places.iter().position(|&place| place == other)
    };
    let begins = keep_whole(&mut stay, &places, at, other_half);
    drop(catalog);
    if !begins || (is_column && !is_tree) {
        // A player keeps the bone meal then.
        refuse::all(protects, ctx, event, world, case, &places, who);
        return;
    }
    let keep = event.keep();
    for index in stay {
        if let Some(keep) = keep.get_mut(index) {
            *keep = 0;
        }
    }
}

/// Adds the other halves of tall plants to the blocks that stay, since half a plant would break
/// and drop. The answer is whether anything grows: not if all blocks stay, nor if the one stays
/// where it begins.
fn keep_whole(
    stay: &mut Vec<usize>,
    places: &[BlockPos],
    start: BlockPos,
    other_half: impl Fn(usize) -> Option<usize>,
) -> bool {
    let refused = stay.len();
    for number in 0..refused {
        if let Some(other) = other_half(stay[number])
            && !stay[..refused].contains(&other)
        {
            stay.push(other);
        }
    }
    let is_start = |&index: &usize| places.get(index) == Some(&start);
    stay.len() < places.len() && !stay.iter().any(is_start)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(x: i32, y: i32) -> BlockPos {
        BlockPos::new(x, y, 0)
    }

    #[test]
    fn half_a_plant_does_not_grow() {
        // Grass, a plant of two blocks, grass.
        let places = [at(0, 1), at(1, 1), at(1, 2), at(2, 1)];
        let other_half = |index| [None, Some(2), Some(1), None][index];
        let stays = |refused: &[usize]| {
            let mut stay = refused.to_vec();
            let grows = keep_whole(&mut stay, &places, at(0, 0), other_half);
            (stay, grows)
        };
        assert_eq!(stays(&[2]), (vec![2, 1], true));
        assert_eq!(stays(&[1, 2]), (vec![1, 2], true));
        assert_eq!(stays(&[0, 2, 3]), (vec![0, 2, 3, 1], false));
    }

    #[test]
    fn nothing_grows_where_it_may_not_begin() {
        let places = [at(0, 0), at(0, 1), at(1, 1)];
        let grows = |refused: usize| keep_whole(&mut vec![refused], &places, at(0, 0), |_| None);
        assert!(!grows(0) && grows(1) && grows(2));
    }
}
