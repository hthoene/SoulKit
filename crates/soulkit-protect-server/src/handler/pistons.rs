//! Pistons.
//!
//! A sticky piston names no blocks when it pulls, so only its own place and that of its head are
//! asked then.

use soulkit_protect::{Action, Case, Few, Subject, What};
use soulkit_server::sdk::event::{BlockPiston, PistonEvent};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result};

use super::read::{beside, block, state_at};
use super::{Handlers, IsTopic, Topic};
use crate::{Protects, refuse};

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: IsTopic,
{
    handlers.add::<BlockPiston>(Topic::Piston, moves)
}

/// Every block is asked for where it is and where it goes. What it breaks is asked for as well.
fn moves<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut PistonEvent<'_>) {
    let ahead = beside(event.facing());
    let (world, piston) = (event.world(), block(event.pos()));
    let mut places = Few::<_, 32>::filled(piston);
    let step = if event.extending() {
        ahead
    } else {
        // Its head goes, or whatever stands there if an edit has left it without one.
        places.push(piston.offset(ahead));
        ahead.map(|part| -part)
    };
    for &moved in event.moved() {
        let old = block(moved);
        places.push(old);
        places.push(old.offset(step));
    }
    for &broken in event.broken() {
        let at = block(broken);
        places.push(at);
        // The other half of a door breaks with it.
        if let Some(state) = state_at(ctx, world, at) {
            let halves = protects.kept().catalog().halves(state, at);
            for &half in halves.as_slice().iter().filter(|&&half| half != at) {
                places.push(half);
            }
        }
    }
    if places.is_empty() {
        places.push(piston);
    }
    let case = Case::new(Action::PushBlock, What::Nothing).from(piston);
    let who = || Subject::Place(piston);
    refuse::all(protects, ctx, event, world, case, places.as_slice(), who);
}
