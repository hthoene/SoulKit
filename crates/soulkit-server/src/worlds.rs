//! Worlds and positions between the SDK and `soulkit`.

use soulkit::command::caller::WorldName;
use soulkit::pos::BlockPos;
use soulshale_plugin::{Vec3, World, WorldHandle};

/// Id and folder of a loaded world.
pub fn name(world: World) -> Option<WorldName> {
    let (id, folder) = (world.dimension().ok()?, world.folder().ok()?);
    Some(WorldName { id, folder })
}

/// The names of all loaded worlds.
pub fn all() -> Vec<WorldName> {
    let worlds = World::all().unwrap_or_default();
    worlds.into_iter().filter_map(name).collect()
}

/// What servers call a loaded world, such as `world_nether`: see [`WorldName::usual`].
pub fn usual_name(world: World) -> Option<String> {
    Some(name(world)?.usual(&all()))
}

/// The identity of a loaded world: a UUID that lies in its folder and moves with it. A new world
/// under the name of an old one has another. `None` if the world is gone or has none.
pub fn identity(world: World) -> Option<u128> {
    let mut uid = 0;
    world.info(|info| uid = info.uid.to_u128()).ok()?;
    (uid != 0).then_some(uid)
}

/// The loaded world with this id, such as `minecraft:overworld`, or with this usual name, such as
/// `world_nether`: see [`WorldName::find`].
pub fn find(name: &str) -> Option<World> {
    // With an id, as other plugins and files have it, there is no need to look at all of them, nor
    // to ask what the world is called: that takes a hundred times as long, and no folder has a colon.
    if name.contains(':')
        && let Ok(world) = World::find(name)
    {
        return Some(world);
    }
    let worlds = World::all().ok()?.into_iter();
    let named = worlds.filter_map(|world| Some((world, self::name(world)?)));
    let (worlds, names): (Vec<_>, Vec<_>) = named.unzip();
    let found = WorldName::find(&names, name)?;
    let at = names.iter().position(|name| name == found)?;
    worlds.get(at).copied()
}

/// The block a position is in.
///
/// ```
/// use soulkit::pos::BlockPos;
/// use soulkit_server::sdk::Vec3;
/// use soulkit_server::worlds;
///
/// let at = Vec3 { x: 0.5, y: 64.0, z: -0.5 };
/// assert_eq!(worlds::block(at), BlockPos::new(0, 64, -1));
/// ```
#[allow(
    clippy::cast_possible_truncation,
    reason = "a cast to a smaller number stops at its limits"
)]
pub fn block(at: Vec3) -> BlockPos {
    BlockPos::new(
        at.x.floor() as i32,
        at.y.floor() as i32,
        at.z.floor() as i32,
    )
}

/// A block as the SDK takes it.
pub const fn sdk_block(at: BlockPos) -> soulshale_plugin::BlockPos {
    soulshale_plugin::BlockPos {
        x: at.x,
        y: at.y,
        z: at.z,
    }
}

/// The number [`Sender::Block`](soulkit::command::Sender::Block) names a world by.
pub const fn number(world: WorldHandle) -> u64 {
    // `u64::from` is not const.
    (world.index as u64) << 32 | world.generation as u64
}

/// The world with such a number.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the number holds two of 32 bits"
)]
pub const fn by_number(world: u64) -> WorldHandle {
    WorldHandle {
        index: (world >> 32) as u32,
        generation: world as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worlds_come_back_from_their_numbers() {
        let world = WorldHandle {
            index: 3,
            generation: u32::MAX,
        };
        let back = by_number(number(world));
        assert_eq!((back.index, back.generation), (3, u32::MAX));
    }
}
