//! Items that go from one container to another: hoppers, droppers, crafters.

use soulkit::pos::{BlockBox, BlockPos};
use soulkit_protect::catalog::{Held, Machine};
use soulkit_protect::{Action, BlockState, Case, Subject, What};
use soulkit_server::sdk::event::{
    ContainerPickupEvent, CrafterCraft, CrafterCraftEvent, Event as _, InventoryMoveItem,
    InventoryPickupItem, ItemMoveEvent,
};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result, WorldHandle};
use soulkit_server::worlds;

use super::read::{block, state_at};
use super::{Handlers, IsTopic, Topic};
use crate::{Protects, Refusal, refuse};

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: IsTopic,
{
    handlers.add::<InventoryMoveItem>(Topic::MoveItem, moves)?;
    handlers.add::<InventoryPickupItem>(Topic::TakeItem, takes_up)?;
    handlers.add::<CrafterCraft>(Topic::MoveItem, crafts)
}

/// A machine and the container it reaches into.
type Reach = (Subject, BlockPos);

/// Between two hoppers both can be the one who moves the item, which the event does not say. So it
/// is refused only if neither may.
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
    let state = |at| state_at(ctx, world, at).unwrap_or_default();
    let states = (state(from), state(to));
    let reaches = if event.minecart().is_nil() {
        reaches(protects, (from, states.0), (to, states.1))
    } else {
        [Some((Subject::Unknown, from)), None]
    };
    let mut refused = [None; 2];
    for (reach, refused) in reaches.iter().zip(&mut refused) {
        let Some((subject, container)) = *reach else {
            continue;
        };
        let state = if container == from {
            states.0
        } else {
            states.1
        };
        let case = Case::new(Action::MoveItem, What::Block(state));
        *refused = check(protects, world, case, subject, container);
        if refused.is_none() {
            return;
        }
    }
    event.cancel();
    for (case, container, why) in refused.into_iter().flatten() {
        let refusal = Refusal {
            world,
            case: &case,
            places: &[container],
            why,
        };
        refuse::report(protects, ctx, &refusal);
    }
}

/// Who can have moved an item between two blocks: the one that gives it away, and a hopper that
/// takes it from above.
fn reaches<P: Protects>(
    protects: &P,
    (from, giving): (BlockPos, BlockState),
    (to, taking): (BlockPos, BlockState),
) -> [Option<Reach>; 2] {
    let catalog = protects.kept().catalog();
    let is_part = |block, at, of: BlockPos| catalog.halves(block, at).as_slice().contains(&of);
    let gives = catalog
        .machine(giving)
        .is_some_and(|(_, front)| is_part(taking, to, from.offset(front)));
    let takes = catalog
        .machine(taking)
        .is_some_and(|(machine, _)| machine == Machine::Hopper)
        && is_part(giving, from, to.offset([0, 1, 0]));
    [
        // Whatever else moves items stands where they come from.
        (gives || !takes).then_some((Subject::Place(from), to)),
        takes.then_some((Subject::Place(to), from)),
    ]
}

fn check<P: Protects>(
    protects: &P,
    world: WorldHandle,
    mut case: Case,
    subject: Subject,
    container: BlockPos,
) -> Option<(Case, BlockPos, P::Why)> {
    if let Subject::Place(machine) = subject {
        case.from = Some(machine);
    }
    let What::Block(state) = case.what else {
        return None;
    };
    let places = protects.kept().catalog().halves(state, container);
    let why = refuse::check(protects, world, &mut case, places.as_slice(), || subject)?;
    Some((case, container, why))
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

/// A crafter puts what it made into the container in front of it. Without one it drops it.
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
