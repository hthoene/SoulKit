//! Blocks changed by players: broken, placed, taken or poured with a bucket, grown with bone meal.

use soulkit::pos::BlockPos;
use soulkit_protect::catalog::Held;
use soulkit_protect::{Action, BlockState, Case, Subject, What};
use soulkit_server::sdk::abi::events::bucket_action;
use soulkit_server::sdk::event::{
    BlockBreak, BlockFertilize, BlockPlace, BucketEvent, Event as _, PlayerBlockEvent, PlayerBucket,
};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result};

use super::read::{block, held, named, what_is_at};
use super::{Handlers, IsTopic, Topic};
use crate::{Protects, refuse};

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: IsTopic,
{
    handlers.add::<BlockBreak>(Topic::Break, |protects, ctx, event| {
        change(protects, ctx, event, [Action::Break, Action::SplitChest]);
    })?;
    handlers.add::<BlockPlace>(Topic::Place, |protects, ctx, event| {
        // Lighting something has questions of its own, which other handlers ask.
        if held(&protects.kept().catalog(), event.item()) == Held::Lighter {
            return;
        }
        change(protects, ctx, event, [Action::Place, Action::JoinChest]);
    })?;
    handlers.add::<PlayerBucket>(Topic::Bucket, bucket)?;
    handlers.add::<BlockFertilize>(Topic::Fertilize, fertilize)
}

/// The event names one block. The other half of a door or a bed comes and goes with it. That of a
/// double chest stays, so it is a question of its own: the second of the two actions.
fn change<P: Protects>(
    protects: &P,
    ctx: &Ctx<'_>,
    event: &mut PlayerBlockEvent<'_>,
    [action, chest]: [Action; 2],
) {
    let state = BlockState(event.state());
    let catalog = protects.kept().catalog();
    let places = catalog.halves(state, block(event.pos()));
    let is_container = catalog.is_container(state);
    drop(catalog);
    let (world, player) = (event.world(), event.player());
    let what = What::Block(state);
    let mut ask = |action, places: &[BlockPos]| {
        let case = Case::new(action, what);
        refuse::player(protects, ctx, event, world, case, places, player);
        !event.is_cancelled()
    };
    match places.as_slice() {
        [own, other] if is_container => {
            let _ = ask(action, &[*own]) && ask(chest, &[*other]);
        }
        both => {
            ask(action, both);
        }
    }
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
    // The event does not name what grows, so all of it may as soon as it may everywhere.
    if let Some(reach) = catalog.fertile(state) {
        drop(catalog);
        let at = block(event.pos());
        let who = || Subject::Player(player.to_u128());
        let world = event.world();
        refuse::whole(
            protects,
            ctx,
            event,
            world,
            case,
            (reach.around(at), at),
            who,
        );
        return;
    }
    let places = catalog.halves(state, block(event.pos()));
    drop(catalog);
    let world = event.world();
    refuse::player(protects, ctx, event, world, case, places.as_slice(), player);
}
