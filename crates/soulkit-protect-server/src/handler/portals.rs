//! Portals: made by travellers, lit by fire, and on the way through.

use std::cell::Cell;
use std::fmt::Debug;

use soulkit::pos::BlockPos;
use soulkit_protect::{Action, Case, Gate, Subject, What};
use soulkit_server::sdk::abi::events::portal_kind;
use soulkit_server::sdk::event::{
    BlockIgnite, EntityPortalEnter, PortalCreate, PortalCreateEvent, PortalEvent,
};
use soulkit_server::sdk::{Ctx, Result, Uuid, WorldHandle};
use soulkit_server::worlds;

use super::read::{block, named};
use super::{Handlers, Topic};
use crate::{Holds, Protects, behind, refuse};

/// A fire somebody lights: who, and where.
type Lit = (Uuid, WorldHandle, BlockPos);

thread_local! {
    /// The fire a player has just lit. The portal it makes comes during the same call and names
    /// nobody.
    static LIT: Cell<Option<Lit>> = const { Cell::new(None) };
}

pub(super) fn register<P, T, L>(handlers: &mut Handlers<'_, P, T, L>) -> Result<()>
where
    P: Protects,
    T: Copy + Debug + From<Topic>,
    L: Holds<P>,
{
    handlers.add::<PortalCreate>(Topic::Portal, make)?;
    handlers.add::<BlockIgnite>(Topic::LightPortal, |_, _, event| {
        let lit = |player| (player, event.world(), block(event.pos()));
        LIT.set(named(event.player()).map(lit));
    })?;
    handlers.add::<PortalCreate>(Topic::LightPortal, light)?;
    handlers.add::<EntityPortalEnter>(Topic::EnterPortal, enter)
}

fn blocks(event: &PortalCreateEvent<'_>) -> Vec<BlockPos> {
    event.blocks().iter().copied().map(block).collect()
}

fn make<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut PortalCreateEvent<'_>) {
    let traveller = event.entity();
    if traveller.is_nil() || event.kind() != portal_kind::NETHER {
        return;
    }
    let (world, places) = (event.world(), blocks(event));
    let case = Case::new(Action::MakePortal, What::Nothing);
    let who = || behind::being(protects, ctx, world, traveller);
    refuse::all(protects, ctx, event, world, case, &places, who);
}

fn light<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut PortalCreateEvent<'_>) {
    if !event.entity().is_nil() || event.kind() != portal_kind::NETHER {
        return;
    }
    let (world, places) = (event.world(), blocks(event));
    let case = Case::new(Action::LightPortal, What::Nothing);
    let lit = LIT.take();
    let who = || match lit {
        Some((player, there, at))
            if worlds::number(there) == worlds::number(world) && places.contains(&at) =>
        {
            Subject::Player(player.to_u128())
        }
        _ => Subject::Unknown,
    };
    refuse::all(protects, ctx, event, world, case, &places, who);
}

/// Comes at each tick for each block of the portal somebody touches.
fn enter<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut PortalEvent<'_>) {
    let gate = match event.portal() {
        portal_kind::NETHER => Gate::Nether,
        portal_kind::END => Gate::End,
        portal_kind::END_GATEWAY => Gate::Gateway,
        _ => return,
    };
    let (being, to) = (event.entity(), event.to());
    let case = Case::new(Action::EnterPortal(gate), What::Nothing);
    let places = [worlds::block(to.pos)];
    let who = || behind::being(protects, ctx, to.world, being);
    refuse::all(protects, ctx, event, to.world, case, &places, who);
}
