//! Items that go from one container to another: hoppers, droppers, crafters, copper golems, jukeboxes.

use soulkit::pos::{BlockBox, BlockPos};
use soulkit_protect::catalog::{Held, Machine};
use soulkit_protect::{Action, Case, Subject, What};
use soulkit_server::sdk::event::{
    ContainerPickupEvent, CrafterCraft, CrafterCraftEvent, Event as _, InventoryMoveItem,
    InventoryPickupItem, ItemMoveEvent,
};
use soulkit_server::sdk::{Ctx, Result, WorldHandle};
use soulkit_server::worlds;

use super::read::{block, state_at};
use super::{Handlers, IsTopic, Topic};
use crate::{Holds, Protects, Refusal, refuse};

pub(super) fn register<P, T, L>(handlers: &mut Handlers<'_, P, T, L>) -> Result<()>
where
    P: Protects,
    T: IsTopic,
    L: Holds<P>,
{
    handlers.add::<InventoryMoveItem>(Topic::MoveItem, moves)?;
    handlers.add::<InventoryMoveItem>(Topic::CarryItem, carries)?;
    handlers.add::<InventoryMoveItem>(Topic::SwapDisc, swaps)?;
    handlers.add::<InventoryPickupItem>(Topic::TakeItem, takes_up)?;
    handlers.add::<CrafterCraft>(Topic::MoveItem, crafts)
}

/// Asked is whoever moves the item at the container it reaches into.
fn moves<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ItemMoveEvent<'_>) {
    if !event.entity().is_nil() {
        return;
    }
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
    let places = places.as_slice();
    let Some(why) = refuse::check(protects, world, &mut case, places, who) else {
        return;
    };
    // Looked at last, since nearly all items may go where they go.
    if machine.is_some_and(|at| is_jukebox(protects, ctx, world, at)) {
        return;
    }
    event.cancel();
    let refusal = Refusal {
        world,
        case: &case,
        places,
        why,
    };
    refuse::report(protects, ctx, &refusal);
}

/// Whether `swaps` is about it.
fn is_jukebox<P: Protects>(protects: &P, ctx: &Ctx<'_>, world: WorldHandle, at: BlockPos) -> bool {
    let machine =
        state_at(ctx, world, at).and_then(|state| protects.kept().catalog().machine(state));
    matches!(machine, Some((Machine::Jukebox, _)))
}

/// A jukebox moves two discs, one in each direction. Refusing one of them stops both.
fn swaps<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ItemMoveEvent<'_>) {
    if !event.entity().is_nil() || !event.minecart().is_nil() {
        return;
    }
    let world = event.world();
    let (chest, jukebox) = if event.pushed() {
        (event.to(), event.from())
    } else {
        (event.from(), event.to())
    };
    let (chest, jukebox) = (worlds::block(chest), worlds::block(jukebox));
    if jukebox.offset([0, 1, 0]) != chest {
        return;
    }
    let around = BlockBox::new(chest, chest).grown(1);
    if !refuse::is_asked(protects, world, Action::SwapDisc, around)
        || !is_jukebox(protects, ctx, world, jukebox)
    {
        return;
    }
    let state = state_at(ctx, world, chest).unwrap_or_default();
    let case = Case::new(Action::SwapDisc, What::Block(state)).from(jukebox);
    let places = protects.kept().catalog().halves(state, chest);
    let who = || Subject::Place(jukebox);
    refuse::all(protects, ctx, event, world, case, places.as_slice(), who);
}

/// A copper golem belongs to where it was made: there somebody has let it loose.
fn carries<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ItemMoveEvent<'_>) {
    let golem = event.entity();
    if golem.is_nil() {
        return;
    }
    let world = event.world();
    let (chest, golems) = if event.pushed() {
        (event.to(), event.from())
    } else {
        (event.from(), event.to())
    };
    let chest = worlds::block(chest);
    let around = BlockBox::new(chest, chest).grown(1);
    if !refuse::is_asked(protects, world, Action::CarryItem, around) {
        return;
    }
    let state = state_at(ctx, world, chest).unwrap_or_default();
    let who = || {
        let origin = ctx.entity(golem).origin().ok().flatten();
        Subject::Place(worlds::block(origin.unwrap_or(golems)))
    };
    let case = Case::new(Action::CarryItem, What::Block(state));
    let places = protects.kept().catalog().halves(state, chest);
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

/// A crafter puts what it made into the container in front of it. Without one it drops it, and it
/// would drop it there, too, if only the move was refused. So it does not craft at all.
fn crafts<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut CrafterCraftEvent<'_>) {
    let (world, crafter) = (event.world(), block(event.pos()));
    let around = BlockBox::new(crafter, crafter).grown(2);
    if !refuse::is_asked(protects, world, Action::MoveItem, around) {
        return;
    }
    let catalog = protects.kept().catalog();
    let machine = state_at(ctx, world, crafter).and_then(|state| catalog.machine(state));
    let Some((_, front)) = machine else {
        return;
    };
    let front = crafter.offset(front);
    let state = state_at(ctx, world, front).unwrap_or_default();
    if catalog.clicked(state, Held::Other, || false) != Some(Action::OpenContainer) {
        return;
    }
    let places = catalog.halves(state, front);
    drop(catalog);
    let case = Case::new(Action::MoveItem, What::Block(state)).from(crafter);
    let who = || Subject::Place(crafter);
    refuse::all(protects, ctx, event, world, case, places.as_slice(), who);
}
