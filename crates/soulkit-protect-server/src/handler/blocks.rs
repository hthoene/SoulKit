//! Blocks changed by players: broken, placed, taken or poured with a bucket, grown with bone meal.

use std::fmt::Debug;

use soulkit_protect::{Action, BlockState, Case, What};
use soulkit_server::sdk::abi::events::bucket_action;
use soulkit_server::sdk::event::{
    BlockBreak, BlockFertilize, BlockPlace, BucketEvent, PlayerBlockEvent, PlayerBucket,
};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result};

use super::read::{block, held, named, what_is_at};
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
    })?;
    handlers.add::<PlayerBucket>(Topic::Bucket, bucket)?;
    handlers.add::<BlockFertilize>(Topic::Fertilize, fertilize)
}

/// The event names one block. The other half of a door or a bed comes and goes with it.
fn change<P: Protects>(
    protects: &P,
    ctx: &Ctx<'_>,
    event: &mut PlayerBlockEvent<'_>,
    action: Action,
) {
    let state = BlockState(event.state());
    let places = protects.kept().catalog().halves(state, block(event.pos()));
    let case = Case::new(action, What::Block(state));
    let (world, player) = (event.world(), event.player());
    refuse::player(protects, ctx, event, world, case, places.as_slice(), player);
}

fn bucket<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut BucketEvent<'_>) {
    let (world, at) = (event.world(), event.pos());
    let case = if event.action() == bucket_action::FILL {
        Case::new(Action::Break, what_is_at(ctx, world, at))
    } else {
        let catalog = protects.kept().catalog();
        let fluid = catalog.fluid(held(&catalog, event.bucket()));
        Case::new(Action::Place, What::Block(fluid))
    };
    let player = event.player();
    refuse::player(protects, ctx, event, world, case, &[block(at)], player);
}

/// Dispensers have been asked before.
fn fertilize<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut PlayerBlockEvent<'_>) {
    let Some(player) = named(event.player()) else {
        return;
    };
    let state = BlockState(event.state());
    let catalog = protects.kept().catalog();
    let case = Case::new(catalog.fertilized(state), What::Block(state));
    let places = catalog.halves(state, block(event.pos()));
    drop(catalog);
    let world = event.world();
    refuse::player(protects, ctx, event, world, case, places.as_slice(), player);
}
