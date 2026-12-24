//! What dispensers do with the block and the beings in front of them.

use soulkit_protect::catalog::{Kind, Machine};
use soulkit_protect::{Action, Being, BlockState, Case, Subject, What};
use soulkit_server::sdk::event::{
    BlockDispense, BlockDispenseArmor, BlockShearEntity, DispenseEntityEvent, DispenseEvent,
};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result};
use soulkit_server::worlds;

use super::read::{block, state_at};
use super::{Handlers, IsTopic, Topic};
use crate::{Protects, refuse};

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: IsTopic,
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
    let item = event.item().kind();
    let Some(action) = item
        .ok()
        .and_then(|item| catalog.dispensed(item.raw(), state))
    else {
        return;
    };
    let case = |action| Case::new(action, What::Block(state)).from(dispenser);
    let who = || Subject::Place(dispenser);
    if action == Action::Fertilize
        && let Some(reach) = catalog.fertile(state)
    {
        drop(catalog);
        let case = case(Action::FertilizeGround);
        let area = (reach.around(front), front);
        refuse::whole(protects, ctx, event, world, case, area, who);
        return;
    }
    drop(catalog);
    refuse::all(protects, ctx, event, world, case(action), &[front], who);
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
