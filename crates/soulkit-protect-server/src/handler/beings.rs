//! What beings do that are no players: appearing, changing blocks, rolling away, coming through
//! portals. And what shots do to blocks.

use std::fmt::Debug;

use soulkit::pos::BlockBox;
use soulkit_protect::catalog::{Harm, shoots};
use soulkit_protect::{Action, Being, BlockState, Case, Origin, Shot, Subject, What};
use soulkit_server::sdk::abi::events::{gameplay_action, spawn_reason};
use soulkit_server::sdk::event::{
    ActionEvent, ChangeBlockEvent, EntityChangeBlock, EntitySpawn, EntitySpawnEvent,
    GameplayAction, PortalCreate, PortalCreateEvent, PreCreatureSpawn, PreSpawnEvent,
    ProjectileHit, ProjectileHitEvent, VehicleCollisionEvent, VehicleEntityCollision, VehicleMove,
    VehicleMoveEvent,
};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result, Vec3, raw};
use soulkit_server::worlds;

use super::read::block;
use super::{Handlers, Topic};
use crate::{Protects, Refusal, behind, refuse};

/// The state of air, on every server.
const AIR: u32 = 0;

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: Copy + Debug + From<Topic>,
{
    handlers.add::<PreCreatureSpawn>(Topic::Appear, attempt)?;
    handlers.add::<EntitySpawn>(Topic::Appear, appear)?;
    handlers.add::<EntityChangeBlock>(Topic::ChangeBlock, change)?;
    handlers.add::<ProjectileHit>(Topic::Shoot, shoot)?;
    handlers.add::<GameplayAction>(Topic::Shoot, touch)?;
    handlers.add::<VehicleMove>(Topic::Roll, roll)?;
    handlers.add::<VehicleEntityCollision>(Topic::Push, push)?;
    handlers.add::<PortalCreate>(Topic::Portal, make_portal)
}

/// Before the server makes the being at all, which is cheaper.
fn attempt<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut PreSpawnEvent<'_>) {
    let origin = match event.reason() {
        spawn_reason::SPAWNER => Origin::Spawner,
        _ => Origin::Nature,
    };
    let (number, at) = (event.kind(), event.at());
    let being = Being {
        kind: protects.kept().catalog().kind(number),
        number,
        id: 0,
    };
    let case = Case::new(Action::Appear(origin), What::Being(being));
    let places = [worlds::block(at.pos)];
    refuse::all(protects, ctx, event, at.world, case, &places, || {
        Subject::Unknown
    });
}

fn appear<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut EntitySpawnEvent<'_>) {
    let number = event.kind();
    let catalog = protects.kept().catalog();
    if !catalog.harm(number).is_alive() {
        return;
    }
    let kind = catalog.kind(number);
    drop(catalog);
    let origin = match event.reason() {
        // The first two have been asked already. The others have been there before, as another
        // being or in another world.
        spawn_reason::NATURAL
        | spawn_reason::SPAWNER
        | spawn_reason::CONVERSION
        | spawn_reason::DIMENSION_TRAVEL => return,
        spawn_reason::TRIAL_SPAWNER => Origin::Spawner,
        spawn_reason::BREEDING => Origin::Breeding,
        spawn_reason::SPAWN_ITEM_USE | spawn_reason::BUCKET => Origin::Egg,
        spawn_reason::DISPENSER => Origin::Dispenser,
        spawn_reason::COMMAND | spawn_reason::PLUGIN => Origin::Plugin,
        _ => Origin::Nature,
    };
    let (id, at) = (event.entity(), event.at());
    let is_tame = ctx.entity(id).tamed().unwrap_or(false);
    let origin = if is_tame { Origin::Tame } else { origin };
    let being = What::Being(Being {
        kind,
        number,
        id: id.to_u128(),
    });
    let case = Case::new(Action::Appear(origin), being);
    let places = [worlds::block(at.pos)];
    refuse::all(protects, ctx, event, at.world, case, &places, || {
        Subject::Unknown
    });
}

/// Falling blocks have a handler of their own, and players for all but the cobwebs they leave.
fn change<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ChangeBlockEvent<'_>) {
    let (number, being) = (event.kind(), event.entity());
    let new = event.state();
    let (harm, is_web) = {
        let catalog = protects.kept().catalog();
        let is_web = catalog.appears(BlockState(new)) == Some(Action::LeaveCobwebs);
        (catalog.harm(number), is_web)
    };
    let is_web = is_web && (harm == Harm::Player || harm.is_alive());
    if !is_web && harm != Harm::Shot && !harm.is_alive() {
        return;
    }
    let (world, at) = (event.world(), block(event.pos()));
    let Ok(old) = ctx.world(world).block(event.pos()) else {
        return;
    };
    let old = BlockState(old.0);
    let catalog = protects.kept().catalog();
    let mob = || {
        let text = raw::blocks::state_text(old.0).unwrap_or_default();
        catalog.mob(number, &text)
    };
    let action = if is_web {
        Action::LeaveCobwebs
    } else if harm == Harm::Shot {
        Action::Shoot(Shot::Breaks)
    } else if catalog.stepped(old) == Some(Action::Trample) && new != AIR {
        Action::Trample
    } else if new == AIR {
        Action::MobBreaks(mob())
    } else if old.0 == AIR {
        Action::MobPlaces(mob())
    } else {
        Action::MobChanges(mob())
    };
    let what = if is_web || old.0 == AIR {
        BlockState(new)
    } else {
        old
    };
    let halves = catalog.halves(old, at);
    drop(catalog);
    let case = Case::new(action, What::Block(what));
    let who = || behind::being(protects, ctx, world, being);
    refuse::all(protects, ctx, event, world, case, halves.as_slice(), who);
}

/// Hitting a being is damage, which comes afterwards. TNT is asked for here as well, since the event
/// about lighting it does not name an arrow that nobody has shot.
fn shoot<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ProjectileHitEvent<'_>) {
    if !event.entity().is_nil() {
        return;
    }
    let (shot, shooter) = (event.projectile(), event.shooter());
    let state = event.state();
    let Ok(text) = raw::blocks::state_text(state) else {
        return;
    };
    let burns = || ctx.entity(shot).fire_ticks().is_ok_and(|ticks| ticks > 0);
    let Some(action) = shoots(&text, burns) else {
        return;
    };
    let Ok(place) = ctx.entity(shot).location() else {
        return;
    };
    let world = place.world;
    let by = if shooter.is_nil() { shot } else { shooter };
    let case = Case::new(action, What::Block(BlockState(state)));
    let places = [block(event.pos())];
    let who = || behind::being(protects, ctx, world, by);
    refuse::all(protects, ctx, event, world, case, &places, who);
}

/// An arrow lies on a pressure plate, in a tripwire or at a wooden button. Mobs may walk where they are.
fn touch<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ActionEvent<'_>) {
    if event.action() != gameplay_action::ENTITY_INTERACT
        || protects.kept().catalog().harm(event.kind()) != Harm::Shot
    {
        return;
    }
    let shot = event.entity();
    let Ok(place) = ctx.entity(shot).location() else {
        return;
    };
    let world = place.world;
    let Ok(state) = ctx.world(world).block(event.pos()) else {
        return;
    };
    let state = BlockState(state.0);
    let stepped = protects.kept().catalog().stepped(state);
    let action = stepped.unwrap_or(Action::Shoot(Shot::Operates));
    let case = Case::new(action, What::Block(state));
    let places = [block(event.pos())];
    let who = || behind::being(protects, ctx, world, shot);
    refuse::all(protects, ctx, event, world, case, &places, who);
}

/// The step has been made when the event comes, so a vehicle that may not go on is put back.
fn roll<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut VehicleMoveEvent<'_>) {
    let (old, new) = (event.from(), event.to());
    let (from, at) = (worlds::block(old.pos), worlds::block(new.pos));
    let world = new.world;
    if from == at
        || !refuse::is_asked(
            protects,
            world,
            Action::RollVehicle,
            BlockBox::new(from, at),
        )
    {
        return;
    }
    let vehicle = ctx.entity(event.vehicle());
    if vehicle.passengers().is_ok_and(|all| !all.is_empty()) {
        return;
    }
    let Ok(kind) = vehicle.kind() else {
        return;
    };
    let being = Being {
        kind: protects.kept().catalog().kind(kind.raw()),
        number: kind.raw(),
        id: event.vehicle().to_u128(),
    };
    let mut case = Case::new(Action::RollVehicle, What::Being(being)).from(from);
    let places = &[at];
    let who = || Subject::Place(from);
    let Some(why) = refuse::check(protects, world, &mut case, places, who) else {
        return;
    };
    let still = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    // Fails only when the vehicle has gone meanwhile.
    let _ = vehicle.teleport(&old);
    let _ = vehicle.set_velocity(still);
    let refusal = Refusal {
        world,
        case: &case,
        places,
        why,
    };
    refuse::report(protects, ctx, &refusal);
}

/// Comes at each tick somebody stands in a boat or minecart.
fn push<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut VehicleCollisionEvent<'_>) {
    let player = event.entity().to_u128();
    if !protects.kept().players.is_online(player) {
        return;
    }
    let vehicle = ctx.entity(event.vehicle());
    let (Ok(kind), Ok(place)) = (vehicle.kind(), vehicle.location()) else {
        return;
    };
    let being = Being {
        kind: protects.kept().catalog().kind(kind.raw()),
        number: kind.raw(),
        id: event.vehicle().to_u128(),
    };
    let case = Case::new(Action::PushVehicle, What::Being(being));
    let places = [worlds::block(place.pos)];
    refuse::all(protects, ctx, event, place.world, case, &places, || {
        Subject::Player(player)
    });
}

/// A portal somebody lights has been asked with the fire.
fn make_portal<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut PortalCreateEvent<'_>) {
    let traveller = event.entity();
    if traveller.is_nil() {
        return;
    }
    let world = event.world();
    let places: Vec<_> = event.blocks().iter().copied().map(block).collect();
    let case = Case::new(Action::MakePortal, What::Nothing);
    let who = || behind::being(protects, ctx, world, traveller);
    refuse::all(protects, ctx, event, world, case, &places, who);
}
