//! Who is behind a being: from an arrow to whoever shot it, from TNT to whoever lit it, from a wolf
//! to its owner. Asks the server, so only where the answer matters.

use soulkit::pos::BlockPos;
use soulkit_protect::Subject;
use soulkit_protect::catalog::{Harm, Machine};
use soulkit_protect::cause::{Behind, first};
use soulkit_server::sdk::nbt::Compound;
use soulkit_server::sdk::{Ctx, EntityMut, Uuid, Vec3, WorldHandle, raw};
use soulkit_server::worlds;

use crate::Protects;
use crate::handler::state_at;

/// Where the game writes down to whom something belongs.
const OWNERS: [&str; 2] = ["Owner", "owner"];

/// Who is behind a being that does something in this world: whoever shot, lit or tamed it, the
/// player a mob hunts, or else the place it belongs to. A place in another world is nobody's.
pub fn being<P: Protects>(protects: &P, ctx: &Ctx<'_>, world: WorldHandle, being: Uuid) -> Subject {
    let start = Behind::Being(being.to_u128());
    first(start, |being| behind(protects, ctx, world, being))
}

/// The player to whom a being belongs or who has lit it. Not the one it hunts.
pub fn master<P: Protects>(protects: &P, ctx: &Ctx<'_>, being: Uuid) -> Option<u128> {
    let subject = first(Behind::Being(being.to_u128()), |id| {
        if protects.kept().players.is_online(id) {
            return Behind::Player(id);
        }
        let being = ctx.entity(Uuid::from_u128(id));
        owner(protects, ctx, &being).unwrap_or(Behind::Nobody)
    });
    match subject {
        Subject::Player(player) => Some(player),
        _ => None,
    }
}

fn behind<P: Protects>(protects: &P, ctx: &Ctx<'_>, world: WorldHandle, id: u128) -> Behind {
    let players = &protects.kept().players;
    if players.is_online(id) {
        return Behind::Player(id);
    }
    let being = ctx.entity(Uuid::from_u128(id));
    if let Some(owner) = owner(protects, ctx, &being) {
        return owner;
    }
    let is_alive = is_alive(protects, &being);
    if is_alive
        && let Ok(Some(target)) = being.target()
        && players.is_online(target.to_u128())
    {
        return Behind::Player(target.to_u128());
    }
    let place = if is_alive {
        protects.place_of(&being).map(|at| (at.world, at.pos))
    } else {
        // What was shot or lit has come from somewhere, and is still in the same world.
        let origin = being.origin().ok().flatten();
        origin.and_then(|origin| Some((being.location().ok()?.world, origin)))
    };
    match place {
        Some((there, at)) if worlds::number(there) == worlds::number(world) => {
            let machine = if is_alive {
                None
            } else {
                dispenser(protects, ctx, world, at)
            };
            Behind::Place(machine.unwrap_or_else(|| worlds::block(at)))
        }
        _ => Behind::Nobody,
    }
}

/// The dispenser that has shot something from here: it starts in the block in front of it, which can
/// lie beyond a border.
fn dispenser<P: Protects>(
    protects: &P,
    ctx: &Ctx<'_>,
    world: WorldHandle,
    from: Vec3,
) -> Option<BlockPos> {
    let front = worlds::block(from);
    let back = nearest_side(front, from);
    let machine = front.offset(back);
    let state = state_at(ctx, world, machine)?;
    let faces = protects.kept().catalog().machine(state);
    (faces == Some((Machine::Dispenser, back.map(|step| -step)))).then_some(machine)
}

/// The step from a block to the neighbour that is nearest to a point in it.
fn nearest_side(block: BlockPos, point: Vec3) -> [i32; 3] {
    let off = [
        point.x - f64::from(block.x) - 0.5,
        point.y - f64::from(block.y) - 0.5,
        point.z - f64::from(block.z) - 0.5,
    ];
    let mut step = [0; 3];
    let far = (0..3).max_by(|&a, &b| off[a].abs().total_cmp(&off[b].abs()));
    if let Some(axis) = far {
        step[axis] = if off[axis] < 0.0 { -1 } else { 1 };
    }
    step
}

fn is_alive<P: Protects>(protects: &P, being: &EntityMut<'_>) -> bool {
    let harm = |kind: soulkit_server::sdk::Key| protects.kept().catalog().harm(kind.raw());
    being.kind().map(harm).is_ok_and(Harm::is_alive)
}

/// Whoever the game says a being belongs to, or who has lit it. A lit creeper is on its own.
fn owner<P: Protects>(protects: &P, ctx: &Ctx<'_>, being: &EntityMut<'_>) -> Option<Behind> {
    let kind = being.kind().ok()?.raw();
    let catalog = protects.kept().catalog();
    let is_alive = catalog.harm(kind).is_alive();
    drop(catalog);
    if is_alive && !being.tamed().unwrap_or(false) {
        return None;
    }
    let owner = read_owner(ctx, being.uuid())?.to_u128();
    // Only players tame, so it is one, whether online or not.
    Some(if is_alive {
        Behind::Player(owner)
    } else {
        Behind::Being(owner)
    })
}

/// Takes some microseconds, because the server writes down the whole being.
fn read_owner(ctx: &Ctx<'_>, being: Uuid) -> Option<Uuid> {
    let bytes = raw::entities::nbt_bytes(ctx, being).ok()?;
    let nbt = Compound::from_bytes(&bytes).ok()?;
    OWNERS.iter().find_map(|name| nbt.get(name)?.as_uuid())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dispenser_is_found_behind_where_its_shot_starts() {
        let front = BlockPos {
            x: -1,
            y: 64,
            z: 10,
        };
        // As dispensers do it: 0.7 from their middle, a little higher.
        for (x, y, z, back) in [
            (-0.8, 64.6, 10.5, [-1, 0, 0]),
            (-0.2, 64.6, 10.5, [1, 0, 0]),
            (-0.5, 64.3, 10.5, [0, -1, 0]),
            (-0.5, 64.9, 10.5, [0, 1, 0]),
            (-0.5, 64.6, 10.2, [0, 0, -1]),
            (-0.5, 64.6, 10.8, [0, 0, 1]),
        ] {
            assert_eq!(nearest_side(front, Vec3 { x, y, z }), back, "{x} {y} {z}");
        }
    }
}
