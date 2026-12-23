//! Blocks changed by players.

use std::fmt::Debug;

use soulkit::pos::BlockPos;
use soulkit_protect::{Action, BlockState, Case, Subject, What};
use soulkit_server::sdk::event::{BlockBreak, BlockPlace, PlayerBlockEvent};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result};

use super::{Handlers, Topic};
use crate::{Protects, refuse};

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: Copy + Debug + From<Topic>,
{
    handlers.add::<BlockBreak>(Topic::Break, |protects, ctx, event| {
        change(protects, ctx, event, Action::Break);
    })?;
    handlers.add::<BlockPlace>(Topic::Place, |protects, ctx, event| {
        change(protects, ctx, event, Action::Place);
    })
}

/// The event names one block. The other half of a door or a bed comes and goes with it.
fn change<P: Protects>(
    protects: &P,
    ctx: &Ctx<'_>,
    event: &mut PlayerBlockEvent<'_>,
    action: Action,
) {
    let at = event.pos();
    let block = BlockState(event.state());
    let catalog = protects.kept().catalog();
    let places = catalog.halves(block, BlockPos::new(at.x, at.y, at.z));
    drop(catalog);
    let case = Case::new(action, What::Block(block));
    let (world, player) = (event.world(), event.player().to_u128());
    let who = || Subject::Player(player);
    refuse::all(protects, ctx, event, world, case, places.as_slice(), who);
}
