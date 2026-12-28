//! What several handlers read from events and from the server.

use soulkit::pos::BlockPos;
use soulkit_protect::catalog::Held;
use soulkit_protect::{BlockState, Catalog, What};
use soulkit_server::sdk::abi::{face, worlds::query_limits};
use soulkit_server::sdk::event::ItemRef;
use soulkit_server::sdk::{self, Ctx, Key, Result, Uuid, WorldHandle};

/// The server's block as the shared parts know it.
pub(super) const fn block(at: sdk::BlockPos) -> BlockPos {
    BlockPos::new(at.x, at.y, at.z)
}

/// The way to the block on this side.
pub(super) const fn beside(side: u32) -> [i32; 3] {
    match side {
        face::DOWN => [0, -1, 0],
        face::UP => [0, 1, 0],
        face::NORTH => [0, 0, -1],
        face::SOUTH => [0, 0, 1],
        face::WEST => [-1, 0, 0],
        face::EAST => [1, 0, 0],
        _ => [0, 0, 0],
    }
}

/// The block that lies somewhere. If the server does not say it, the question is asked all the
/// same, only not about this very block.
pub(super) fn what_is_at(ctx: &Ctx<'_>, world: WorldHandle, at: sdk::BlockPos) -> What {
    let state = ctx.world(world).block(at);
    state.map_or(What::Nothing, |state| What::Block(BlockState(state.0)))
}

/// What an event says is in the hand.
pub(super) fn held(catalog: &Catalog, item: ItemRef<'_>) -> Held {
    held_kind(catalog, (!item.is_empty()).then(|| item.kind()))
}

/// The same from the item's type; `None` for an empty hand.
pub(super) fn held_kind(catalog: &Catalog, item: Option<Result<Key>>) -> Held {
    item.map_or(Held::Nothing, |kind| {
        kind.map_or(Held::Other, |kind| catalog.held(kind.raw()))
    })
}

/// The player an event names, if any.
pub(super) fn named(player: Uuid) -> Option<Uuid> {
    (player.to_u128() != 0).then_some(player)
}

/// The block at a place; `None` if the server does not say it, as where nothing is loaded.
pub(crate) fn state_at(ctx: &Ctx<'_>, world: WorldHandle, at: BlockPos) -> Option<BlockState> {
    let at = sdk::BlockPos {
        x: at.x,
        y: at.y,
        z: at.z,
    };
    let state = ctx.world(world).block(at).ok()?;
    Some(BlockState(state.0))
}

/// The blocks at many places, in their order; the default where nothing is loaded.
pub(super) fn states_at(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    places: &[sdk::BlockPos],
) -> Vec<BlockState> {
    let world = ctx.world(world);
    let known = |state: sdk::BlockState| {
        if state == sdk::BlockState::NONE {
            BlockState::default()
        } else {
            BlockState(state.0)
        }
    };
    let mut states = Vec::with_capacity(places.len());
    for some in places.chunks(query_limits::MAX_STATES_AT as usize) {
        match world.blocks_at(some) {
            Ok(found) => states.extend(found.into_iter().map(known)),
            Err(_) => states.resize(states.len() + some.len(), BlockState::default()),
        }
    }
    states
}
