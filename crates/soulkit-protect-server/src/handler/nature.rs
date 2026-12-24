//! What nobody does: fluids, fire, growing, forming, fading. All of these come often, so they ask
//! nothing of the server.

use soulkit_protect::{Action, BlockState, Case, Subject, What};
use soulkit_server::sdk::abi::events::ignite_cause;
use soulkit_server::sdk::event::{
    BlockBurn, BlockChangeEvent, BlockFade, BlockFluidFlow, BlockForm, BlockGrow, BlockIgnite,
    BlockSpread, EntityBlockForm, EntityBlockFormEvent, FluidFlowEvent, IgniteEvent, LeavesDecay,
    MoistureChange,
};
use soulkit_server::sdk::{Ctx, Result};
use soulkit_server::worlds;

use super::read::block;
use super::{Handlers, IsTopic, Topic};
use crate::{Holds, Protects, refuse};

pub(super) fn register<P, T, L>(handlers: &mut Handlers<'_, P, T, L>) -> Result<()>
where
    P: Protects,
    T: IsTopic,
    L: Holds<P>,
{
    handlers.add::<BlockFluidFlow>(Topic::Flow, flows)?;
    handlers.add::<BlockIgnite>(Topic::Ignite, ignites)?;
    handlers.add::<BlockBurn>(Topic::Burn, |protects, ctx, event| {
        fades(protects, ctx, event, Some(Action::Burn));
    })?;
    handlers.add::<BlockGrow>(Topic::Grow, appears)?;
    handlers.add::<BlockSpread>(Topic::Spread, appears)?;
    handlers.add::<BlockForm>(Topic::Form, appears)?;
    handlers.add::<BlockFade>(Topic::Fade, |protects, ctx, event| {
        let old = BlockState(event.old_state());
        let action = protects.kept().catalog().vanishes(old);
        fades(protects, ctx, event, action);
    })?;
    handlers.add::<LeavesDecay>(Topic::Decay, |protects, ctx, event| {
        fades(protects, ctx, event, Some(Action::DecayLeaves));
    })?;
    handlers.add::<MoistureChange>(Topic::Moisten, |protects, ctx, event| {
        fades(protects, ctx, event, Some(Action::MoistenFarmland));
    })?;
    handlers.add::<EntityBlockForm>(Topic::Trail, trails)
}

fn flows<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut FluidFlowEvent<'_>) {
    let action = protects
        .kept()
        .catalog()
        .flows(BlockState(event.new_state()));
    let Some(action) = action else {
        return;
    };
    let (world, from, to) = (event.world(), block(event.from()), block(event.pos()));
    let case = Case::new(action, What::Block(BlockState(event.old_state()))).from(from);
    let who = || Subject::Place(from);
    refuse::all(protects, ctx, event, world, case, &[to], who);
}

/// Fire that a player lights, or that comes by itself. That of explosions is asked with them.
fn ignites<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut IgniteEvent<'_>) {
    let player = event.player();
    let (action, subject) = if player.is_nil() {
        let action = match event.cause() {
            ignite_cause::LAVA => Action::LightByLava,
            ignite_cause::LIGHTNING => Action::LightByLightning,
            ignite_cause::SPREAD => Action::SpreadFire,
            _ => return,
        };
        (action, Subject::Unknown)
    } else {
        (Action::Light, Subject::Player(player.to_u128()))
    };
    let (world, at) = (event.world(), block(event.pos()));
    let mut case = Case::new(action, What::Nothing);
    case.from = event.has_source().then(|| block(event.source()));
    refuse::all(protects, ctx, event, world, case, &[at], || subject);
}

/// A new block, or one that has grown. What spreads comes from the block it spreads from, all else
/// from its own place.
fn appears<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut BlockChangeEvent<'_>) {
    let new = BlockState(event.new_state());
    let Some(action) = protects.kept().catalog().appears(new) else {
        return;
    };
    let (world, at, from) = (
        event.world(),
        block(event.pos()),
        block(event.source()),
    );
    let case = Case::new(action, What::Block(new)).from(from);
    let who = || Subject::Place(from);
    refuse::all(protects, ctx, event, world, case, &[at], who);
}

/// A block that is there becomes another one, or none. What burns does so because of a fire beside
/// it.
fn fades<P: Protects>(
    protects: &P,
    ctx: &Ctx<'_>,
    event: &mut BlockChangeEvent<'_>,
    action: Option<Action>,
) {
    let Some(action) = action else {
        return;
    };
    let (world, at) = (event.world(), block(event.pos()));
    let case = Case::new(action, What::Block(BlockState(event.old_state())))
        .from(block(event.source()));
    refuse::all(protects, ctx, event, world, case, &[at], || {
        Subject::Unknown
    });
}

/// Snow below a snow golem, and ice below whoever freezes water by walking.
fn trails<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut EntityBlockFormEvent<'_>) {
    let new = BlockState(event.new_state());
    let action = match protects.kept().catalog().appears(new) {
        Some(Action::SettleSnow) => Action::TrailSnow,
        Some(Action::FreezeUnderfoot) => Action::FreezeUnderfoot,
        _ => return,
    };
    let being = event.entity();
    let who = || {
        let player = being.to_u128();
        if protects.kept().players.is_online(player) {
            return Subject::Player(player);
        }
        let at = ctx.entity(being).location();
        at.map_or(Subject::Unknown, |at| Subject::Place(worlds::block(at.pos)))
    };
    let (world, at) = (event.world(), block(event.pos()));
    let case = Case::new(action, What::Block(new));
    refuse::all(protects, ctx, event, world, case, &[at], who);
}
