//! Taking up and dropping items, and fishing.

use std::fmt::Debug;

use soulkit_protect::{Action, Case, Subject, What};
use soulkit_server::sdk::abi::events::fish_state;
use soulkit_server::sdk::event::{
    EntityPickupItem, Event, FishEvent, PickupArrowEvent, PickupEvent, PlayerDropItem, PlayerFish,
    PlayerItemEvent, PlayerPickupArrow,
};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result, Uuid};
use soulkit_server::worlds;

use super::{Handlers, Topic};
use crate::{Protects, refuse};

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: Copy + Debug + From<Topic>,
{
    // It comes again each tick as long as somebody stands on a refused item.
    handlers.add::<EntityPickupItem>(Topic::PickUp, |protects, ctx, event| {
        item(protects, ctx, event, Action::PickUp, PickupEvent::entity);
    })?;
    handlers.add::<PlayerPickupArrow>(Topic::PickUp, |protects, ctx, event| {
        item(
            protects,
            ctx,
            event,
            Action::PickUp,
            PickupArrowEvent::player,
        );
    })?;
    handlers.add::<PlayerDropItem>(Topic::Drop, |protects, ctx, event| {
        item(protects, ctx, event, Action::Drop, PlayerItemEvent::player);
    })?;
    handlers.add::<PlayerFish>(Topic::Fish, fish)
}

/// Somebody who winds in the line has caught nothing, and a being on the hook is hurt.
fn fish<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut FishEvent<'_>) {
    let where_is = match event.state() {
        fish_state::FISHING => event.player(),
        fish_state::CAUGHT_FISH => event.hook(),
        _ => return,
    };
    let Ok(at) = ctx.entity(where_is).location() else {
        return;
    };
    let (case, places) = (
        Case::new(Action::Fish, What::Nothing),
        [worlds::block(at.pos)],
    );
    let player = event.player();
    refuse::player(protects, ctx, event, at.world, case, &places, player);
}

/// Asked where the one stands who does it.
fn item<'e, P: Protects, E: Event<'e>>(
    protects: &P,
    ctx: &Ctx<'_>,
    event: &mut E,
    action: Action,
    who: impl FnOnce(&E) -> Uuid,
) {
    let who = who(event);
    // Whoever is gone takes nothing.
    let Ok(at) = ctx.entity(who).location() else {
        return;
    };
    let (place, player) = (worlds::block(at.pos), who.to_u128());
    let case = Case::new(action, What::Nothing);
    let who = || {
        if protects.kept().players.is_online(player) {
            Subject::Player(player)
        } else {
            Subject::Place(place)
        }
    };
    refuse::all(protects, ctx, event, at.world, case, &[place], who);
}
