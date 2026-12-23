//! Sponges, which soak up water on both sides of a border.

use soulkit_protect::{Action, Case, Subject, What, ask};
use soulkit_server::sdk::event::{Event as _, SpongeAbsorb, SpongeAbsorbEvent};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result};

use super::read::block;
use super::{Handlers, IsTopic, Topic};
use crate::Protects;

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: IsTopic,
{
    handlers.add::<SpongeAbsorb>(Topic::SoakUp, soaks)
}

/// Water it may not take stays, the rest is gone.
fn soaks<P: Protects>(protects: &P, _: &Ctx<'_>, event: &mut SpongeAbsorbEvent<'_>) {
    let sponge = block(event.pos());
    let places: Vec<_> = event.blocks().iter().map(|&at| block(at)).collect();
    let mut case = Case::new(Action::SoakUp, What::Nothing).from(sponge);
    let answer = protects.ground(event.world(), |ground| {
        let who = || Subject::Place(sponge);
        ask::each(ground, &mut case, &places, who, |stays| {
            if let Some(takes) = event.keep().get_mut(stays) {
                *takes = 0;
            }
        })
    });
    if matches!(answer, Some(Err(_))) {
        event.cancel();
    }
}
