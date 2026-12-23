//! Blocks changed by players.

use soulkit::pos::BlockPos;
use soulkit_protect::{Action, BlockState, Case, Subject, What};
use soulkit_server::sdk::event::{BlockBreak, PlayerBlockEvent};
use soulkit_server::sdk::{Concurrent, ConcurrentPlugin, Ctx, Event, Load, Priority, Result};

use crate::Protects;
use crate::protects::refusal;

pub(super) fn register<P>(load: &mut Load<P, Concurrent>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
{
    load.on::<BlockBreak>()
        .priority(Priority::LOW)
        .ignore_cancelled()
        .handle(|protects, ctx, event| {
            break_block(protects, ctx, event);
            Ok(())
        })?;
    Ok(())
}

fn break_block<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut PlayerBlockEvent<'_>) {
    let at = event.pos();
    let places = [BlockPos::new(at.x, at.y, at.z)];
    let mut case = Case::new(Action::Break, What::Block(BlockState(event.state())));
    let who = || Subject::Player(event.player().to_u128());
    if let Some(why) = refusal(protects, event.world(), &mut case, &places, who) {
        event.cancel();
        protects.refused(ctx, &case, &places, why);
    }
}
