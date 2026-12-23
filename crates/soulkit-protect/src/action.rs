//! What can be done.

/// Everything a player or a thing can do that a plugin may want to answer differently.
///
/// An action is as fine as the finest plugin needs it and never says what permits it. Plugins
/// decide with one `match` over all of them, without an arm for the rest: with a new action none
/// of them compiles until it says what the action means there. That is why this enum is not
/// `#[non_exhaustive]`, and why a new one is a breaking change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// Breaking a block.
    Break,
    /// Placing a block.
    Place,
    /// A piston moves a block; asked for its old and its new place.
    PushBlock,
    /// An explosion destroys a block.
    Explode,
}
