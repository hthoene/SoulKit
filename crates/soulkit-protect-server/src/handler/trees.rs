//! Trees, huge mushrooms and huge fungi.
//!
//! The event names only the sapling, not the blocks to come. So a tree grows only if it may
//! everywhere it could possibly reach.

use soulkit::pos::BlockPos;
use soulkit_protect::{Action, BlockState, Case, Subject, What};
use soulkit_server::sdk::event::{StructureGrow, StructureGrowEvent};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result};

use super::read::{block, state_at};
use super::{Handlers, IsTopic, Topic};
use crate::{Protects, refuse};

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: IsTopic,
{
    handlers.add::<StructureGrow>(Topic::GrowTree, grows)
}

fn grows<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut StructureGrowEvent<'_>) {
    let (world, at) = (event.world(), block(event.pos()));
    let sapling = BlockState(event.state());
    let catalog = protects.kept().catalog();
    let is_same = |place| {
        let block = state_at(ctx, world, place);
        block.is_some_and(|block| catalog.is_same_sapling(sapling, block))
    };
    let Some(reach) = catalog.tree(sapling, || is_one_of_four(at, is_same)) else {
        return;
    };
    drop(catalog);
    let player = event.player();
    let who = || {
        if player.is_nil() {
            Subject::Place(at)
        } else {
            Subject::Player(player.to_u128())
        }
    };
    let case = Case::new(Action::GrowTree, What::Block(sapling));
    let area = (reach.around(at), at);
    refuse::whole(protects, ctx, event, world, case, area, who);
}

/// Whether a block stands with three others of its kind in a square.
fn is_one_of_four(at: BlockPos, is_same: impl Fn(BlockPos) -> bool) -> bool {
    [[1, 1], [1, -1], [-1, 1], [-1, -1]]
        .into_iter()
        .any(|[x, z]| {
            let others = [[x, 0, 0], [0, 0, z], [x, 0, z]];
            others.into_iter().all(|step| is_same(at.offset(step)))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_saplings_make_a_square_in_every_direction() {
        let square = |x, z| (0..2).contains(&x) && (0..2).contains(&z);
        let row = |x, z| z == 0 && (0..4).contains(&x);
        let is_one = |x, z, shape: fn(i32, i32) -> bool| {
            is_one_of_four(BlockPos::new(x, 64, z), |at| shape(at.x, at.z))
        };
        for (x, z) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            assert!(is_one(x, z, square));
        }
        assert!(!is_one(1, 0, row));
    }
}
