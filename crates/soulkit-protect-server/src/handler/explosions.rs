//! Explosions.
//!
//! The server names all blocks, asks the handlers, hurts the beings and breaks the blocks last. So
//! what an explosion was and who is behind it is remembered for the damage.

use std::fmt::Debug;

use soulkit::pos::{BlockBox, BlockPos};
use soulkit_protect::{Action, Blast, Case, Subject, What};
use soulkit_server::sdk::abi::{block_state, worlds::explode_flag};
use soulkit_server::sdk::event::{EntityExplode, Event as _, ExplodeEvent};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Key, Result, WorldHandle};
use soulkit_server::worlds;

use super::read::{block, state_at};
use super::{Handlers, Topic};
use crate::recent::Past;
use crate::{Protects, Refusal, behind, refuse};

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: Copy + Debug + From<Topic>,
{
    handlers.add::<EntityExplode>(Topic::Explosion, explode)
}

fn explode<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ExplodeEvent<'_>) {
    let (world, source) = (event.world(), event.source());
    let kind = (!source.is_nil()).then(|| ctx.entity(source).kind());
    let blast = match kind {
        Some(Ok(kind)) => protects.kept().catalog().blast(kind.raw()),
        _ => Blast::Other,
    };
    let center = worlds::block(event.center());
    if !refuse::is_asked(
        protects,
        world,
        Action::Explode(blast),
        reach(event, center),
    ) {
        return;
    }
    let who = || {
        if source.is_nil() {
            // A bed or a respawn anchor; without a block it is the explosion of a plugin.
            return if event.source_state() == block_state::NONE {
                Subject::Unknown
            } else {
                Subject::Place(block(event.source_pos()))
            };
        }
        // It has been lit inside a being, and nobody says by whom.
        let is_inside = |kind: Key| protects.kept().catalog().harm(kind.raw()).is_alive();
        if blast == Blast::Tnt && kind.is_some_and(|kind| kind.is_ok_and(is_inside)) {
            return Subject::Unknown;
        }
        let crystals = &protects.kept().crystals;
        let hit = crystals.find(|(crystal, _)| *crystal == source.to_u128());
        hit.map_or_else(
            || behind::being(protects, ctx, world, source),
            |(_, subject)| subject,
        )
    };
    let subject = who();
    protects.kept().blasts.push(Past {
        world,
        source: source.to_u128(),
        blast,
        center,
        subject,
    });
    let mut case = Case::new(Action::Explode(blast), What::Nothing).from(center);
    let mut places: Vec<_> = event.blocks().iter().copied().map(block).collect();
    if places.is_empty() {
        // In water it breaks nothing, but it can still be refused.
        places.push(center);
    }
    let destroy = event.destroy();
    let mut is_whole = true;
    let mut stay = |index: usize| {
        is_whole = false;
        if let Some(destroy) = destroy.get_mut(index) {
            *destroy = 0;
        }
    };
    let mut refused = refuse::each(protects, world, &mut case, &places, || subject, &mut stay);
    if refused.is_none() {
        let (owners, halves) = other_halves(protects, ctx, world, &places);
        let stay = |index: usize| stay(owners[index]);
        if !halves.is_empty() {
            refused = refuse::each(protects, world, &mut case, &halves, || subject, stay);
        }
    }
    if let Some(why) = refused {
        event.cancel();
        let refusal = Refusal {
            world,
            case: &case,
            places: &[center],
            why,
        };
        refuse::report(protects, ctx, &refusal);
    } else if !is_whole {
        // No event tells where an explosion lights fires.
        event.set_flags(event.flags() & !explode_flag::FIRE);
    }
}

/// Where the other halves of doors, beds and tall plants are, which go when one half does, with the
/// index of the block each belongs to. The other half of a double chest stays.
fn other_halves<P: Protects>(
    protects: &P,
    ctx: &Ctx<'_>,
    world: WorldHandle,
    blocks: &[BlockPos],
) -> (Vec<usize>, Vec<BlockPos>) {
    let catalog = protects.kept().catalog();
    let mut found = (Vec::new(), Vec::new());
    for (index, &at) in blocks.iter().enumerate() {
        let state = state_at(ctx, world, at).unwrap_or_default();
        if let [_, other] = catalog.halves(state, at).as_slice()
            && !catalog.is_container(state)
        {
            found.0.push(index);
            found.1.push(*other);
        }
    }
    found
}

/// How far an explosion hurts and breaks: beings to twice its radius.
fn reach(event: &ExplodeEvent<'_>, center: BlockPos) -> BlockBox {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a radius has two digits at most"
    )]
    let far = (event.radius() * 2.0).ceil() as i32 + 1;
    BlockBox::new(
        center.offset([-far, -far, -far]),
        center.offset([far, far, far]),
    )
}
