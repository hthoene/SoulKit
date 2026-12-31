//! Explosions.
//!
//! The server names all blocks, asks the handlers, hurts the beings, breaks the blocks and lights the
//! fires last. So what an explosion was and who is behind it is remembered for the damage and the
//! fires.
//!
//! The ender dragon breaks what it flies through with the same event, but nothing explodes then.

use std::cell::LazyCell;
use std::fmt::Debug;

use soulkit::pos::{BlockBox, BlockPos};
use soulkit_protect::{Action, Blast, BlockState, Case, Subject, What};
use soulkit_server::sdk::abi::events::ignite_cause;
use soulkit_server::sdk::abi::{block_state, worlds::explode_flag};
use soulkit_server::sdk::event::{
    BlockIgnite, EntityExplode, Event as _, ExplodeEvent, IgniteEvent,
};
use soulkit_server::sdk::{Ctx, Key, Result, WorldHandle};
use soulkit_server::worlds;

use super::read::{block, state_at, states_at};
use super::{Handlers, Topic};
use crate::recent::Past;
use crate::{Holds, Protects, Refusal, behind, refuse};

pub(super) fn register<P, T, L>(handlers: &mut Handlers<'_, P, T, L>) -> Result<()>
where
    P: Protects,
    T: Copy + Debug + From<Topic>,
    L: Holds<P>,
{
    handlers.add::<EntityExplode>(Topic::Explosion, explode)?;
    handlers.add::<BlockIgnite>(Topic::Explosion, lights)
}

fn explode<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ExplodeEvent<'_>) {
    let (world, source) = (event.world(), event.source());
    let kind = (!source.is_nil()).then(|| ctx.entity(source).kind());
    let blast = match kind {
        Some(Ok(kind)) => protects.kept().catalog().blast(kind.raw()),
        _ => Blast::Other,
    };
    let is_harmless = event.flags() & (explode_flag::BREAK_BLOCKS | explode_flag::FIRE) == 0
        && event.source_state() == block_state::NONE;
    let blast = match blast {
        Blast::Other if is_harmless => Blast::Gust,
        blast => blast,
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
        // It can have been lit inside a being that is nobody's own, by nobody known.
        let is_inside = |kind: Key| protects.kept().catalog().harm(kind.raw()).is_alive();
        if blast == Blast::Tnt
            && kind.is_some_and(|kind| kind.is_ok_and(is_inside))
            && !matches!(ctx.entity(source).owner(), Ok(Some(_)))
        {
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
    // The dragon comes up to three times a tick, neither hurts with it nor lights fires.
    if blast != Blast::Dragon {
        protects.kept().blasts.push(Past {
            world,
            source: source.to_u128(),
            blast,
            center,
            subject,
        });
    }
    let mut case = Case::new(Action::Explode(blast), What::Nothing).from(center);
    let blocks = event.blocks();
    let mut places: Vec<_> = blocks.iter().copied().map(block).collect();
    if places.is_empty() {
        // In water it breaks nothing, but it can still be refused.
        places.push(center);
    }
    let states = LazyCell::new(|| {
        if blocks.is_empty() {
            return vec![state_at(ctx, world, center).unwrap_or_default()];
        }
        states_at(ctx, world, blocks)
    });
    let candles = if matches!(blast, Blast::Breeze | Blast::WindCharge | Blast::Gust) {
        candles(protects, &states)
    } else {
        Vec::new()
    };
    let destroy = event.destroy();
    let mut goes = places.len();
    let mut stay = |index: usize| {
        let before = destroy.get_mut(index).map(std::mem::take);
        if before != Some(0) {
            goes = goes.saturating_sub(1);
        }
    };
    let mut refused = if candles.is_empty() {
        refuse::each(protects, world, &mut case, &places, || subject, &mut stay)
    } else {
        let wind = (candles.as_slice(), places.as_slice(), states.as_slice());
        blow(protects, world, &mut case, wind, subject, &mut stay)
    };
    if refused.is_none() {
        let (owners, halves) = other_halves(protects, &places, &states);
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
    } else if goes == 0 {
        // Where it may break nothing at all, it lights nothing either.
        event.set_flags(event.flags() & !explode_flag::FIRE);
    }
}

/// Each fire of an explosion is asked as the blocks were. One that was not asked about has nothing
/// protected in its reach.
fn lights<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut IgniteEvent<'_>) {
    if event.cause() != ignite_cause::EXPLOSION {
        return;
    }
    let (world, at, source) = (event.world(), block(event.pos()), event.entity().to_u128());
    let is_it = |past: &Past| {
        worlds::number(past.world) == worlds::number(world)
            && past.source == source
            // Beds and respawn anchors have no name.
            && (source != 0 || is_near(past.center, at))
    };
    let Some(past) = protects.kept().blasts.find(is_it) else {
        return;
    };
    let case = Case::new(Action::Explode(past.blast), What::Nothing).from(past.center);
    refuse::all(protects, ctx, event, world, case, &[at], || past.subject);
}

/// Whether a bed that explodes at one place can light a fire at the other.
fn is_near(center: BlockPos, fire: BlockPos) -> bool {
    BlockBox::new(center, center).grown(16).contains(fire)
}

/// Asks for what wind moves, and then for each candle it puts out, which stands in the case.
fn blow<P: Protects>(
    protects: &P,
    world: WorldHandle,
    case: &mut Case,
    (candles, places, states): (&[usize], &[BlockPos], &[BlockState]),
    subject: Subject,
    stay: &mut impl FnMut(usize),
) -> Option<P::Why> {
    let others = (0..places.len()).filter(|index| !candles.contains(index));
    let (owners, others): (Vec<_>, Vec<_>) = others.map(|index| (index, places[index])).unzip();
    let who = || subject;
    let stay_other = |index: usize| stay(owners[index]);
    let mut refused = refuse::each(protects, world, case, &others, who, stay_other);
    for &index in candles {
        if refused.is_some() {
            break;
        }
        case.what = What::Block(states[index]);
        let at = &places[index..=index];
        refused = refuse::each(protects, world, case, at, who, |_| stay(index));
    }
    case.what = What::Nothing;
    refused
}

/// Which of the blocks are candles. Wind puts them out, everything else it moves.
fn candles<P: Protects>(protects: &P, states: &[BlockState]) -> Vec<usize> {
    let catalog = protects.kept().catalog();
    let states = states.iter().enumerate();
    let candles = states.filter(|&(_, &state)| catalog.is_candle(state));
    candles.map(|(index, _)| index).collect()
}

/// Where the other halves of doors, beds and tall plants are, which go when one half does, with the
/// index of the block each belongs to. The other half of a double chest stays.
fn other_halves<P: Protects>(
    protects: &P,
    blocks: &[BlockPos],
    states: &[BlockState],
) -> (Vec<usize>, Vec<BlockPos>) {
    let catalog = protects.kept().catalog();
    let mut found = (Vec::new(), Vec::new());
    for (index, (&at, &state)) in blocks.iter().zip(states).enumerate() {
        if let [_, other] = catalog.halves(state, at).as_slice()
            && !catalog.is_container(state)
        {
            found.0.push(index);
            found.1.push(*other);
        }
    }
    found
}

/// How far an explosion hurts and breaks: beings to twice its radius. The dragon's has none, and its
/// blocks lie around its wings and head.
fn reach(event: &ExplodeEvent<'_>, center: BlockPos) -> BlockBox {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a radius has two digits at most"
    )]
    let far = (event.radius() * 2.0).ceil() as u32 + 1;
    let around = BlockBox::new(center, center).grown(far);
    let blocks = event.blocks().iter().copied().map(block);
    blocks.fold(around, |all, at| all.union(&BlockBox::new(at, at)))
}
