//! Blocks that fall and land somewhere: sand, anvils, dripstone, scaffolding and all others.

use soulkit::pos::{BlockBox, BlockPos};
use soulkit_protect::catalog::Kind;
use soulkit_protect::{Action, BlockState, Case, Subject, What};
use soulkit_server::sdk::event::{ChangeBlockEvent, EntityChangeBlock, Event as _};
use soulkit_server::sdk::{self, ConcurrentPlugin, Ctx, Key, Result, World, WorldHandle, error};
use soulkit_server::worlds;

use super::read::block;
use super::{Handlers, IsTopic, Topic};
use crate::{Protects, Refusal, refuse};

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: IsTopic,
{
    handlers.add::<EntityChangeBlock>(Topic::Land, lands)
}

/// A block begins to fall with the same event, but leaves only air or a fluid behind.
fn lands<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ChangeBlockEvent<'_>) {
    let state = BlockState(event.state());
    let catalog = protects.kept().catalog();
    let is_landing =
        catalog.kind(event.kind()) == Kind::FallingBlock && !catalog.is_passable(state);
    drop(catalog);
    if !is_landing {
        return;
    }
    let (world, at) = (event.world(), block(event.pos()));
    if !refuse::is_asked(protects, world, Action::Land, BlockBox::new(at, at)) {
        return;
    }
    let mut case = Case::new(Action::Land, What::Block(state));
    case.from = began(ctx, world, event);
    let subject = case.from.map_or(Subject::Unknown, Subject::Place);
    let Some(why) = refuse::check(protects, world, &mut case, &[at], || subject) else {
        return;
    };
    event.cancel();
    let refusal = Refusal {
        world,
        case: &case,
        places: &[at],
        why,
    };
    if protects.drops_fallen(&refusal)
        && let Err(error) = drops(ctx, world, event)
    {
        error!("a falling block does not drop as an item: {error}");
    }
    refuse::report(protects, ctx, &refusal);
}

/// Where the block began to fall. Coordinates of another world, from which it came through a
/// portal, mean nothing here.
fn began(ctx: &Ctx<'_>, world: WorldHandle, event: &ChangeBlockEvent<'_>) -> Option<BlockPos> {
    let block = ctx.entity(event.entity());
    let from = block.origin().ok()??;
    let origin = block.origin_world().ok()??.to_u128();
    let mut here = 0;
    World(world).info(|info| here = info.uid.to_u128()).ok()?;
    // The WASM host does not say which world this is (nil), so there every origin counts.
    (origin == here || here == 0).then(|| worlds::block(from))
}

/// A block that has no place becomes an item, as it does where it lands on a torch. Without the
/// plugin it would have been placed, so the server drops nothing.
fn drops(ctx: &Ctx<'_>, world: WorldHandle, event: &ChangeBlockEvent<'_>) -> Result<()> {
    let block = ctx.entity(event.entity());
    if block.nbt()?.contains("DropItem:0b") || World(world).game_rule("entity_drops")? == "false" {
        return Ok(());
    }
    let item = sdk::BlockState(event.state()).kind()?.name()?;
    let nbt = format!("{{Item:{{id:\"{item}\",count:1}},PickupDelay:10s}}");
    let at = block.location()?.pos;
    let kind = Key::of("minecraft:item")?;
    ctx.world(world).spawn(kind, at, 0.0, 0.0, &nbt)?;
    Ok(())
}
