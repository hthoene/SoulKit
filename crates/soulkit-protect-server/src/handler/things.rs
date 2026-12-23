//! Frames, paintings, armour stands, boats and other things players place, change and break.

use std::cell::Cell;
use std::fmt::Debug;

use soulkit_protect::{Action, Being, Case, What};
use soulkit_server::sdk::abi::events::{gameplay_action, item_frame_action, spawn_reason};
use soulkit_server::sdk::event::{
    ActionEvent, EntitySpawn, EntitySpawnEvent, GameplayAction, ItemFrameChangeEvent,
    PlayerItemFrameChange,
};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result, Uuid};
use soulkit_server::worlds;

use super::read::{beside, block, named, what_is_at};
use super::{Handlers, Topic};
use crate::{Protects, refuse};

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: Copy + Debug + From<Topic>,
{
    handlers.add::<PlayerItemFrameChange>(Topic::Frame, frame)?;
    handlers.add::<EntitySpawn>(Topic::Hatch, hatch)?;
    handlers.add::<GameplayAction>(Topic::Thing, |protects, ctx, event| match event.action() {
        gameplay_action::HANGING_PLACE | gameplay_action::ENTITY_PLACE => {
            place(protects, ctx, event);
        }
        gameplay_action::HANGING_BREAK => break_hanging(protects, ctx, event),
        _ => {}
    })
}

thread_local! {
    /// Who has just clicked with a spawn egg without hitting a block.
    static HOLDS_EGG: Cell<Option<Uuid>> = const { Cell::new(None) };
}

/// Whose spawn egg the next being of this thread comes from. Aimed at water, the click names no
/// place, and the being that comes out during the same call names no player.
pub(super) fn holds_egg(player: Option<Uuid>) {
    HOLDS_EGG.set(player);
}

fn hatch<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut EntitySpawnEvent<'_>) {
    if event.reason() != spawn_reason::SPAWN_ITEM_USE {
        return;
    }
    let Some(player) = HOLDS_EGG.take() else {
        return;
    };
    let place = event.at();
    let being = thing(protects, event.entity(), event.kind());
    let case = Case::new(Action::SpawnInFluid, What::Being(being));
    let at = [worlds::block(place.pos)];
    refuse::player(protects, ctx, event, place.world, case, &at, player);
}

/// A thing with what the catalog says about its type.
fn thing<P: Protects>(protects: &P, id: Uuid, number: u32) -> Being {
    Being {
        kind: protects.kept().catalog().kind(number),
        number,
        id: id.to_u128(),
    }
}

fn frame<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ItemFrameChangeEvent<'_>) {
    let frame = ctx.entity(event.frame());
    let (Ok(number), Ok(place)) = (frame.kind(), frame.location()) else {
        return;
    };
    let action = match event.action() {
        item_frame_action::ROTATE => Action::TurnFrame,
        _ => Action::ChangeFrame,
    };
    let what = What::Being(thing(protects, event.frame(), number.raw()));
    let (case, player) = (Case::new(action, what), event.player());
    let at = [worlds::block(place.pos)];
    refuse::player(protects, ctx, event, place.world, case, &at, player);
}

/// The thing is not in the world yet, so it stands where the click says: beside the block, or on
/// water in it.
fn place<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ActionEvent<'_>) {
    let Some(player) = named(event.other()) else {
        return;
    };
    let Ok(from) = ctx.entity(player).location() else {
        return;
    };
    let being = thing(protects, event.entity(), event.kind());
    let case = Case::new(being.kind.placed(), What::Being(being));
    let clicked = what_is_at(ctx, from.world, event.pos());
    let floats = matches!(clicked, What::Block(state) if protects.kept().catalog().is_fluid(state));
    let side = if floats {
        [0; 3]
    } else {
        beside(event.cause())
    };
    let at = [block(event.pos()).offset(side)];
    refuse::player(protects, ctx, event, from.world, case, &at, player);
}

/// Only by the hand of a player.
fn break_hanging<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ActionEvent<'_>) {
    let player = event.other();
    if !protects.kept().players.is_online(player.to_u128()) {
        return;
    }
    let Ok(place) = ctx.entity(event.entity()).location() else {
        return;
    };
    let being = thing(protects, event.entity(), event.kind());
    let case = Case::new(Action::BreakHanging, What::Being(being));
    let at = [worlds::block(place.pos)];
    refuse::player(protects, ctx, event, place.world, case, &at, player);
}
