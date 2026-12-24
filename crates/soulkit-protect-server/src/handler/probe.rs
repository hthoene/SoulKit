//! What a player would be asked for if they did something, without doing it: the same questions
//! as the handlers have, for a plugin that explains its answers.

use soulkit::pos::BlockPos;
use soulkit_protect::catalog::Held;
use soulkit_protect::{Action, Being, BlockState, Case, Catalog, Subject, What};
use soulkit_server::sdk::abi::data::block_type_flag;
use soulkit_server::sdk::{self, Ctx, ItemStack, Key, Result, Uuid, WorldHandle, block_type, raw};
use soulkit_server::worlds;

use super::read::{beside, held_kind, state_at};
use super::{blocks, using};

/// What somebody could do to what they see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    /// Breaking a block.
    Break,
    /// Placing the block in the main hand against another one; without one, some block.
    Place,
    /// A right click with what is in the main hand.
    Use,
    /// Hitting a being.
    Hurt,
}

/// What it is done to.
#[derive(Clone, Copy, Debug)]
pub enum Target {
    /// A block, and the side of it.
    Block(BlockPos, u32),
    /// A being.
    Being(Uuid),
}

/// What would be asked, and for which places together.
#[derive(Clone, Debug)]
pub struct Question {
    /// What, and that this player does it.
    pub case: Case,
    /// Where.
    pub places: Vec<BlockPos>,
}

/// The questions about it, one after the other; none if nobody minds or the target does not fit.
/// Belongs to where the target is. A player who is elsewhere counts as one with empty hands.
pub fn questions(
    ctx: &Ctx<'_>,
    catalog: &Catalog,
    player: Uuid,
    deed: Deed,
    (target, world): (Target, WorldHandle),
) -> Vec<Question> {
    let mut asked = match (target, deed) {
        (Target::Block(at, side), _) => about_block(ctx, catalog, player, deed, (at, side, world)),
        (Target::Being(being), Deed::Use) => {
            let (held, _) = held(ctx, catalog, player);
            let click = using::clicked_being(ctx, catalog, being, player, held);
            let click = click.map(|(case, _, at)| question(case, &[at]));
            click.into_iter().collect()
        }
        (Target::Being(being), Deed::Hurt) => hurt(ctx, catalog, player, (being, world)),
        (Target::Being(_), _) => Vec::new(),
    };
    for question in &mut asked {
        question.case.subject = Subject::Player(player.to_u128());
    }
    asked
}

fn question(case: Case, places: &[BlockPos]) -> Question {
    let places = places.to_vec();
    Question { case, places }
}

/// What the player has in the main hand.
fn held(ctx: &Ctx<'_>, catalog: &Catalog, player: Uuid) -> (Held, Result<ItemStack>) {
    let item = ctx.entity(player).slot(using::MAIN_HAND);
    let known = item.as_ref().ok().filter(|item| !item.is_empty());
    (held_kind(catalog, known.map(ItemStack::kind)), item)
}

/// The block a player has in the main hand.
fn in_hand(ctx: &Ctx<'_>, player: Uuid) -> Option<BlockState> {
    let item = ctx.entity(player).slot(using::MAIN_HAND).ok()?;
    let name = item.kind().and_then(Key::name).ok()?;
    let block = sdk::BlockState::parse(&name).ok()?;
    (!item.is_empty()).then_some(BlockState(block.0))
}

fn about_block(
    ctx: &Ctx<'_>,
    catalog: &Catalog,
    player: Uuid,
    deed: Deed,
    (at, side, world): (BlockPos, u32, WorldHandle),
) -> Vec<Question> {
    let Some(state) = state_at(ctx, world, at) else {
        return Vec::new();
    };
    let what = What::Block(state);
    let halves = catalog.halves(state, at);
    let halves = halves.as_slice();
    match deed {
        Deed::Break => {
            let actions = [Action::Break, Action::SplitChest];
            let asked = blocks::of_halves(halves, catalog.is_container(state), actions);
            let asked = asked.into_iter().filter(|(_, places)| !places.is_empty());
            asked
                .map(|(action, places)| question(Case::new(action, what), places))
                .collect()
        }
        Deed::Place => {
            // Grass gives way to the block instead of holding it.
            let gives_way = is_replaceable(state);
            let at = if gives_way {
                at
            } else {
                at.offset(beside(side))
            };
            let what = in_hand(ctx, player).map_or(What::Nothing, What::Block);
            vec![question(Case::new(Action::Place, what), &[at])]
        }
        Deed::Use => {
            let (held, item) = held(ctx, catalog, player);
            let is_water = || item.as_ref().is_ok_and(using::is_water);
            let action = using::clicked(ctx, catalog, state, player, (held, &is_water));
            let around = [at.offset(beside(side)), at];
            let ask = |action| {
                let places = using::places(action, halves, &around);
                question(Case::new(action, what), places)
            };
            action.map(ask).into_iter().collect()
        }
        Deed::Hurt => Vec::new(),
    }
}

/// Whether another block can take the place of this one.
fn is_replaceable(state: BlockState) -> bool {
    let name = raw::blocks::state_text(state.0).unwrap_or_default();
    let name = name.split('[').next().unwrap_or_default();
    let about = Key::of(name).and_then(block_type);
    about.is_ok_and(|about| about.flags & block_type_flag::REPLACEABLE != 0)
}

/// Between players the place of the one who hits is a question of its own.
fn hurt(
    ctx: &Ctx<'_>,
    catalog: &Catalog,
    player: Uuid,
    (id, world): (Uuid, WorldHandle),
) -> Vec<Question> {
    let being = ctx.entity(id);
    let (Ok(number), Ok(place)) = (being.kind(), being.location()) else {
        return Vec::new();
    };
    let number = number.raw();
    let is_tame = || being.tamed().unwrap_or(false);
    let Some(action) = catalog.harm(number).hurt(is_tame) else {
        return Vec::new();
    };
    let what = What::Being(Being::new(catalog, number, id.to_u128()));
    let mut asked = vec![question(
        Case::new(action, what),
        &[worlds::block(place.pos)],
    )];
    if action == Action::HurtPlayer
        && let Ok(from) = ctx.entity(player).location()
        && worlds::number(from.world) == worlds::number(world)
    {
        let case = Case::new(Action::HurtPlayerFrom, what);
        asked.push(question(case, &[worlds::block(from.pos)]));
    }
    asked
}
