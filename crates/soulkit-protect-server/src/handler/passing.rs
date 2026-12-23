//! What players do to blocks by only being there. Plates and the like are in `using`.

use std::fmt::Debug;

use soulkit_protect::{Action, BlockState, Case, Subject, What};
use soulkit_server::sdk::abi::events::cauldron_reason;
use soulkit_server::sdk::event::{
    CauldronEvent, CauldronLevelChange, ChangeBlockEvent, EntityChangeBlock,
};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result, Uuid};

use super::read::{block, what_is_at};
use super::{Handlers, Topic};
use crate::{Protects, refuse};

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: Copy + Debug + From<Topic>,
{
    handlers.add::<CauldronLevelChange>(Topic::Pass, cauldron)?;
    handlers.add::<EntityChangeBlock>(Topic::Pass, change)
}

fn is_player<P: Protects>(protects: &P, entity: Uuid) -> bool {
    protects.kept().players.is_online(entity.to_u128())
}

fn cauldron<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut CauldronEvent<'_>) {
    if event.reason() != cauldron_reason::EXTINGUISH {
        return;
    }
    let entity = event.entity();
    let who = if is_player(protects, entity) {
        Subject::Player(entity.to_u128())
    } else {
        // Often the event names nobody. Then nothing uses up protected water, which harms no
        // member: the fire goes out all the same.
        Subject::Unknown
    };
    let what = What::Block(BlockState(event.old_state()));
    let (world, at) = (event.world(), [block(event.pos())]);
    let case = Case::new(Action::PutOutSelf, what);
    refuse::all(protects, ctx, event, world, case, &at, || who);
}

/// Of players it tells only of powder snow that melts around a burning one, and of blocks that
/// break under their feet.
fn change<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ChangeBlockEvent<'_>) {
    let player = event.entity();
    if !is_player(protects, player) {
        return;
    }
    let world = event.world();
    let what = what_is_at(ctx, world, event.pos());
    let stepped = match what {
        What::Block(state) => protects.kept().catalog().stepped(state),
        _ => None,
    };
    let case = Case::new(stepped.unwrap_or(Action::PutOutSelf), what);
    let at = [block(event.pos())];
    refuse::player(protects, ctx, event, world, case, &at, player);
}
