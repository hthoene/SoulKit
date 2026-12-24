//! Items that go from one container to another: hoppers, droppers, crafters.

use soulkit::pos::BlockBox;
use soulkit_protect::{Action, Case, Subject, What};
use soulkit_server::sdk::event::{
    ContainerPickupEvent, InventoryMoveItem, InventoryPickupItem, ItemMoveEvent,
};
use soulkit_server::sdk::{Ctx, Result};
use soulkit_server::worlds;

use super::read::state_at;
use super::{Handlers, IsTopic, Topic};
use crate::{Holds, Protects, refuse};

pub(super) fn register<P, T, L>(handlers: &mut Handlers<'_, P, T, L>) -> Result<()>
where
    P: Protects,
    T: IsTopic,
    L: Holds<P>,
{
    handlers.add::<InventoryMoveItem>(Topic::MoveItem, moves)?;
    handlers.add::<InventoryPickupItem>(Topic::TakeItem, takes_up)
}

/// Asked is whoever moves the item at the container it reaches into.
fn moves<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ItemMoveEvent<'_>) {
    let world = event.world();
    let (from, to) = (worlds::block(event.from()), worlds::block(event.to()));
    let is_asked = |at| {
        let around = BlockBox::new(at, at).grown(1);
        refuse::is_asked(protects, world, Action::MoveItem, around)
    };
    if !is_asked(from) && !is_asked(to) {
        return;
    }
    let (machine, container) = if !event.minecart().is_nil() {
        (None, from)
    } else if event.pushed() {
        (Some(from), to)
    } else {
        (Some(to), from)
    };
    let state = state_at(ctx, world, container).unwrap_or_default();
    let mut case = Case::new(Action::MoveItem, What::Block(state));
    case.from = machine;
    let who = || machine.map_or(Subject::Unknown, Subject::Place);
    let places = protects.kept().catalog().halves(state, container);
    refuse::all(protects, ctx, event, world, case, places.as_slice(), who);
}

fn takes_up<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ContainerPickupEvent<'_>) {
    let Ok(item) = ctx.entity(event.entity()).location() else {
        return;
    };
    let (world, hopper) = (event.world(), worlds::block(event.pos()));
    let case = Case::new(Action::TakeItem, What::Nothing).from(hopper);
    let who = || Subject::Place(hopper);
    let item = worlds::block(item.pos);
    refuse::all(protects, ctx, event, world, case, &[item], who);
}
