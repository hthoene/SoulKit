//! Players on vehicles and living beings, and in beds, which take them to where they are.
//!
//! What a player steers asks before each step. Minecarts and drifting boats tell of a step only
//! when it is done, so a refused one is undone.

use std::fmt::Debug;

use soulkit::pos::BlockPos;
use soulkit_server::sdk::event::{
    Event as _, PlayerBedEnter, PlayersCarried, PlayersCarriedEvent, VehicleEnter, VehicleSteer,
    VehicleSteerEvent,
};
use soulkit_server::sdk::{
    Concurrent, ConcurrentPlugin, Ctx, Load, Location, Priority, Result, Uuid, Vec3,
};
use soulkit_server::worlds;

use super::settle::{settle, settle_soon};
use super::{Follows, Place, Step, Topic, Way, may};
use crate::Wake;
use crate::handler::state_at;

/// How many beings can sit on each other before nobody looks any further.
const TOWER: usize = 32;
/// Whoever would fall this far or farther is not made to get off.
const DEEP: i32 = 3;
/// How far a seat moves at most when its vehicle only turns.
const TURN: f64 = 2.0;

pub(super) fn register<P, F, T>(
    load: &mut Load<P, Concurrent>,
    wake: &mut Wake<T>,
    follows: fn(&P) -> &F,
) -> Result<()>
where
    P: ConcurrentPlugin,
    F: Follows,
    T: Copy + Debug + From<Topic>,
{
    // Whoever the plugin itself puts on something may be there.
    let on = load.on::<VehicleEnter>();
    let on = on.priority(Priority::LOW).ignore_cancelled().skip_own();
    let subscription = on.handle(move |plugin, ctx, event| {
        let (follows, player) = (follows(plugin), event.passenger().to_u128());
        let Some(online) = follows.kept().players.get(player) else {
            return Ok(());
        };
        let from = Place::of(&ctx.entity(event.passenger()).location()?);
        let seat = location(ctx, event.vehicle())?;
        let to = Place::of(&seat);
        if from == to || may(follows, ctx, player, &Step::new(from, to, Way::Ride)) {
            online.walk.sit(seat);
            settle_soon(follows, player, Way::Ride)
        } else {
            event.cancel();
            Ok(())
        }
    })?;
    wake.add(Topic::Ride.into(), subscription);

    let on = load.on::<PlayerBedEnter>();
    let on = on.priority(Priority::LOW).ignore_cancelled();
    let subscription = on.handle(move |plugin, ctx, event| {
        let (follows, player) = (follows(plugin), event.player().to_u128());
        let from = Place::of(&ctx.entity(event.player()).location()?);
        let (world, bed) = (event.world(), event.pos());
        let block = BlockPos::new(bed.x, bed.y, bed.z);
        let step = Step::new(from, Place { world, block }, Way::Ride);
        if from == step.to || may(follows, ctx, player, &step) {
            settle_soon(follows, player, Way::Ride)
        } else {
            event.cancel();
            Ok(())
        }
    })?;
    wake.add(Topic::Ride.into(), subscription);

    let on = load.on::<VehicleSteer>();
    let on = on.priority(Priority::LOW).ignore_cancelled();
    let subscription = on.handle(move |plugin, ctx, event| {
        steer(follows(plugin), ctx, event);
        Ok(())
    })?;
    wake.add(Topic::Steer.into(), subscription);

    let subscription = load
        .on::<PlayersCarried>()
        .handle(move |plugin, ctx, event| {
            carried(follows(plugin), ctx, event);
            Ok(())
        })?;
    wake.add(Topic::Ride.into(), subscription);
    Ok(())
}

/// Nobody on it moves if one of them may not. Whoever that is gets off, so that the others can go
/// on, unless they would fall.
fn steer<F: Follows>(follows: &F, ctx: &Ctx<'_>, event: &mut VehicleSteerEvent<'_>) {
    let old = event.from();
    let (from, to) = (Place::of(&old), Place::of(&event.to()));
    if from == to {
        return;
    }
    let step = Step::new(from, to, Way::Ride);
    let mut refused = riders(follows, ctx, event.vehicle());
    refused.retain(|player| !may(follows, ctx, player.to_u128(), &step));
    if refused.is_empty() {
        return;
    }
    event.cancel();
    if !is_deep(follows, ctx, from) {
        for player in refused {
            get_off(follows, ctx, player, &old);
        }
    }
}

/// Takes a player off who may not go on from here.
fn get_off<F: Follows>(follows: &F, ctx: &Ctx<'_>, player: Uuid, here: &Location) {
    let being = ctx.entity(player);
    // Fails only when they have got off already.
    if being.dismount().is_err() {
        return;
    }
    // The server puts them down beside the vehicle, which can be where they may not go. A WASM
    // build does not hear of it, because it is the plugin's own call.
    let Ok(at) = being.location() else {
        return;
    };
    let (from, to) = (Place::of(here), Place::of(&at));
    let step = Step::new(from, to, Way::Ride);
    if from != to && !may(follows, ctx, player.to_u128(), &step) {
        let _ = being.teleport(here);
    }
}

/// The players on a vehicle, also on those who sit on it.
fn riders<F: Follows>(follows: &F, ctx: &Ctx<'_>, vehicle: Uuid) -> Vec<Uuid> {
    let players = &follows.kept().players;
    let mut all = ctx.entity(vehicle).passengers().unwrap_or_default();
    let mut next = 0;
    while next < all.len() && all.len() < TOWER {
        all.extend(ctx.entity(all[next]).passengers().unwrap_or_default());
        next += 1;
    }
    all.retain(|being| players.is_online(being.to_u128()));
    all
}

/// Whether there is only air for some blocks below.
fn is_deep<F: Follows>(follows: &F, ctx: &Ctx<'_>, at: Place) -> bool {
    let catalog = follows.kept().catalog();
    (1..=DEEP).all(|down| {
        let state = state_at(ctx, at.world, at.block.offset([0, -down, 0]));
        state.is_some_and(|state| catalog.is_passable(state) && catalog.flows(state).is_none())
    })
}

/// Comes each tick with everybody whose vehicle moved. Steps that were steered are asked once more,
/// because they look like all others here.
fn carried<F: Follows>(follows: &F, ctx: &Ctx<'_>, event: &PlayersCarriedEvent<'_>) {
    let players = &follows.kept().players;
    let is_followed = follows.walks().is_followed();
    let mut is_crossing = false;
    for one in event.moves() {
        let player = one.player.to_u128();
        let Some(online) = players.get(player) else {
            continue;
        };
        let vehicle = ctx.entity(one.root);
        // Whoever has got off is teleported, which has an event of its own.
        let Ok(at) = vehicle.location() else {
            continue;
        };
        let before = before(online.walk.seat(), at, one.from, one.to);
        let (from, to) = (Place::of(&before), Place::of(&at));
        if from == to {
            online.walk.sit(at);
            is_crossing |= is_followed && online.walk.place() != Some(to);
            continue;
        }
        is_crossing = true;
        if !may(follows, ctx, player, &Step::new(from, to, Way::Ride)) {
            // Fails only when the vehicle has gone meanwhile.
            let _ = vehicle.set_velocity(Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            });
            let _ = vehicle.teleport(&before);
            // Now that the vehicle is back, the player gets off outside.
            get_off(follows, ctx, one.player, &before);
        }
    }
    if !is_crossing {
        return;
    }
    // Only now it is certain which vehicles were not put back because of somebody else.
    for one in event.moves() {
        let player = one.player.to_u128();
        let (Some(online), Ok(at)) = (players.get(player), ctx.entity(one.root).location()) else {
            continue;
        };
        online.walk.sit(at);
        let to = Place::of(&at);
        if online.walk.place() != Some(to) {
            let (from, way) = (None, Way::Ride);
            settle(follows, ctx, player, Step { from, to, way });
        }
    }
}

/// Where a vehicle was before it took a player from one place to the other. What is remembered
/// counts, because a seat moves as well when the vehicle turns; unless the vehicle was somewhere
/// else, or nobody listened meanwhile.
fn before(seat: Option<Location>, at: Location, from: Vec3, to: Vec3) -> Location {
    let pos = Vec3 {
        x: at.pos.x - (to.x - from.x),
        y: at.pos.y - (to.y - from.y),
        z: at.pos.z - (to.z - from.z),
    };
    let is_near = |seat: &Location| {
        let off = [seat.pos.x - pos.x, seat.pos.y - pos.y, seat.pos.z - pos.z];
        worlds::number(seat.world) == worlds::number(at.world)
            && off.iter().map(|off| off * off).sum::<f64>() < TURN * TURN
    };
    seat.filter(is_near).unwrap_or(Location { pos, ..at })
}

/// Where somebody is: at the lowest vehicle below them, if there is one.
pub(super) fn location(ctx: &Ctx<'_>, being: Uuid) -> Result<Location> {
    let mut lowest = being;
    for _ in 0..TOWER {
        match ctx.entity(lowest).vehicle() {
            Ok(Some(vehicle)) => lowest = vehicle,
            _ => break,
        }
    }
    ctx.entity(lowest).location()
}

#[cfg(test)]
mod tests {
    use soulkit_server::sdk::WorldHandle;

    use super::*;

    const fn at(index: u32, x: f64) -> Location {
        let world = WorldHandle {
            index,
            generation: 0,
        };
        Location {
            world,
            pos: spot(x),
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    const fn spot(x: f64) -> Vec3 {
        Vec3 { x, y: 64.0, z: 0.0 }
    }

    /// The boat has gone from 9.9 to 10.1 and turned, so that the seat behind went the other way.
    #[test]
    fn a_vehicle_was_where_it_was_seen_and_else_where_its_rider_says() {
        let was = |seat| before(seat, at(0, 10.1), spot(9.5), spot(9.4)).pos.x;
        assert!((was(Some(at(0, 9.9))) - 9.9).abs() < 1e-9);
        for stale in [None, Some(at(0, 50.0)), Some(at(1, 9.9))] {
            assert!((was(stale) - 10.2).abs() < 1e-9);
        }
    }
}
