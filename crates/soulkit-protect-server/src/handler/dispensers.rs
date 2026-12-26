//! What dispensers do with the block and the beings in front of them.

use soulkit::pos::BlockBox;
use soulkit_protect::catalog::{Kind, Machine};
use soulkit_protect::{Action, Being, BlockState, Case, Subject, What};
use soulkit_server::sdk::event::{
    BlockDispense, BlockDispenseArmor, BlockShearEntity, DispenseEntityEvent, DispenseEvent,
    Event as _,
};
use soulkit_server::sdk::{Ctx, ItemStack, Result, registry_entry};
use soulkit_server::worlds;

use super::read::{block, state_at};
use super::{Handlers, IsTopic, Topic};
use crate::{Holds, Protects, refuse};

/// The component and the registry of this name.
const BEHAVIOR: &str = "minecraft:dispense_behavior";

pub(super) fn register<P, T, L>(handlers: &mut Handlers<'_, P, T, L>) -> Result<()>
where
    P: Protects,
    T: IsTopic,
    L: Holds<P>,
{
    handlers.add::<BlockDispense>(Topic::Dispense, dispenses)?;
    handlers.add::<BlockDispenseArmor>(Topic::Dispense, dresses)?;
    handlers.add::<BlockShearEntity>(Topic::Dispense, dresses)
}

/// What it only drops or shoots is not asked for.
fn dispenses<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut DispenseEvent<'_>) {
    let catalog = protects.kept().catalog();
    let Some((Machine::Dispenser, front)) = catalog.machine(BlockState(event.state())) else {
        return;
    };
    let (world, dispenser) = (event.world(), block(event.pos()));
    let front = dispenser.offset(front);
    let state = state_at(ctx, world, front).unwrap_or_default();
    let Ok(item) = event.item().kind() else {
        return;
    };
    let all: Vec<_> = {
        // An item that says itself what happens to it leaves its usual ways.
        let own = || behavior(&event.item().to_owned().ok()?);
        let is_near = refuse::is_asked(protects, world, Action::Place, BlockBox::new(front, front));
        match is_near.then(own).flatten() {
            Some(own) => catalog.dispensed_by(&own, item.raw(), state).collect(),
            None => catalog.dispensed(item.raw(), state).into_iter().collect(),
        }
    };
    let fertilized = catalog.fertilized(state);
    drop(catalog);
    for action in all {
        // What grows of it is asked in `growth`.
        let action = match action {
            Action::Fertilize => fertilized,
            action => action,
        };
        let case = Case::new(action, What::Block(state)).from(dispenser);
        let who = || Subject::Place(dispenser);
        refuse::all(protects, ctx, event, world, case, &[front], who);
        if event.is_cancelled() {
            return;
        }
    }
}

/// What a dispenser does with an item that says so itself, step by step.
fn behavior(item: &ItemStack) -> Option<String> {
    let own = item.component(BEHAVIOR).ok()?;
    let name = own.trim_matches(['"', '\'']);
    if name.starts_with(['[', '{']) {
        return Some(own);
    }
    registry_entry(BEHAVIOR, &with_namespace(name)).ok()
}

fn with_namespace(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

/// A being is dressed, saddled or shorn.
fn dresses<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut DispenseEntityEvent<'_>) {
    let (world, dispenser) = (event.world(), block(event.pos()));
    let being = ctx.entity(event.entity());
    let (Ok(at), Ok(number)) = (being.location(), being.kind()) else {
        return;
    };
    let target = Being::new(
        &protects.kept().catalog(),
        number.raw(),
        being.uuid().to_u128(),
    );
    let action = match target.kind {
        // Whoever stands there gets something, which harms nobody.
        Kind::Player => return,
        Kind::ArmorStand => Action::ChangeArmorStand,
        _ => Action::UseBeing,
    };
    let target = target.tamed(being.tamed().unwrap_or(false));
    let case = Case::new(action, What::Being(target)).from(dispenser);
    let who = || Subject::Place(dispenser);
    let at = worlds::block(at.pos);
    refuse::all(protects, ctx, event, world, case, &[at], who);
}
