//! Blocks that give items away, and in which direction.

use crate::BlockState;

use super::blocks::property;

/// A block that gives items away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    /// Uses, places or shoots what it holds.
    Dispenser,
    /// Drops it, or puts it into a container.
    Dropper,
    /// Puts it into a container, and takes more from the one above.
    Hopper,
    /// Drops what it made, or puts it into a container.
    Crafter,
    /// Swaps its disc for the next one in the chest above it.
    Jukebox,
}

/// All states of such blocks, ascending, each with the step to the block in front.
#[derive(Clone, Debug, Default)]
pub(super) struct Machines(Vec<(BlockState, Machine, [i32; 3])>);

impl Machines {
    /// Takes the next state in if it is one of them.
    pub(super) fn read(&mut self, state: BlockState, name: &str, properties: &str) {
        let machine = match name {
            "minecraft:dispenser" => Machine::Dispenser,
            "minecraft:dropper" => Machine::Dropper,
            "minecraft:hopper" => Machine::Hopper,
            "minecraft:crafter" => Machine::Crafter,
            "minecraft:jukebox" => Machine::Jukebox,
            _ => return,
        };
        let front = property(properties, "facing").or_else(|| {
            let orientation = property(properties, "orientation")?;
            orientation.split('_').next()
        });
        let front = match front {
            Some("up") => [0, 1, 0],
            None if machine == Machine::Jukebox => [0, 1, 0],
            Some("down") => [0, -1, 0],
            Some("north") => [0, 0, -1],
            Some("east") => [1, 0, 0],
            Some("south") => [0, 0, 1],
            Some("west") => [-1, 0, 0],
            _ => return,
        };
        self.0.push((state, machine, front));
    }

    #[inline]
    pub(super) fn get(&self, state: BlockState) -> Option<(Machine, [i32; 3])> {
        let place = self.0.binary_search_by_key(&state.0, |one| one.0.0).ok()?;
        self.0
            .get(place)
            .map(|&(_, machine, front)| (machine, front))
    }
}
