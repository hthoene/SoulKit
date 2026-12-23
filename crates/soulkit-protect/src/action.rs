//! What can be done.

/// Everything a player or a thing can do that a plugin may want to answer differently.
///
/// An action is as fine as the finest plugin needs it and never says what permits it. Plugins
/// decide with one `match` over all of them, without an arm for the rest: with a new action none
/// of them compiles until it says what the action means there. That is why this enum is not
/// `#[non_exhaustive]`, and why a new one is a breaking change.
///
/// Which blocks belong to an action stands in the [`catalog`](crate::catalog).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// Breaking a block.
    Break,
    /// Placing a block.
    Place,
    /// Using a door, gate, trapdoor, button, lever, bell or enchanting table, or reading a book on
    /// a lectern.
    Operate,
    /// Using a crafting table, a loom and the like, or the own ender chest: it changes nothing
    /// there.
    UseWorkstation,
    /// Opening what holds items, putting something in or taking it out.
    OpenContainer,
    /// Using an anvil, which wears out.
    UseAnvil,
    /// Turning a repeater or comparator, touching a dragon egg, eating a cake, filling or
    /// emptying a flower pot.
    AdjustBlock,
    /// Putting out a candle with the hand.
    PutOutCandle,
    /// Writing on a sign.
    EditSign,
    /// Turning a copper golem's statue.
    TurnStatue,
    /// Sleeping in a bed, also where it explodes.
    Sleep,
    /// Charging or using a respawn anchor, also where it explodes.
    UseAnchor,
    /// Any other use of a block that reacts to it: a note block, a beacon, berries.
    UseBlock,
    /// Stepping on a pressure plate.
    PressPlate,
    /// Walking through a tripwire.
    CrossTripwire,
    /// Setting off a sculk sensor or shrieker by stepping on it.
    SetOffSensor,
    /// Tilting a big dripleaf.
    TiltDripleaf,
    /// Making redstone ore glow.
    LightOre,
    /// Trampling farmland, turtle eggs or sniffer eggs.
    Trample,
    /// A piston moves a block; asked for its old and its new place.
    PushBlock,
    /// An explosion destroys a block.
    Explode,
}

impl Action {
    /// Whether it happens to players without their doing much for it, so that they are not told
    /// when it is refused.
    pub const fn is_silent(self) -> bool {
        matches!(
            self,
            Self::PressPlate
                | Self::CrossTripwire
                | Self::SetOffSensor
                | Self::TiltDripleaf
                | Self::LightOre
                | Self::Trample
        )
    }
}
