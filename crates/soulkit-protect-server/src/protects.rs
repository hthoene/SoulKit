//! What a plugin that protects places gives and is told.

use std::time::Duration;

use soulkit::pos::BlockPos;
use soulkit_protect::{Case, Ground};
use soulkit_server::sdk::{Ctx, EntityMut, Location, WorldHandle};

use crate::Kept;

/// How long nobody is told again after a refusal, unless the plugin wants it otherwise.
pub(crate) const QUIET: Duration = Duration::from_millis(500);

/// A plugin that protects places. Its main type implements this; the handlers ask it from every
/// thread that ticks a world.
pub trait Protects: Send + Sync + Sized + 'static {
    /// Why something may not be.
    type Why: Copy + Send + Sync;
    /// The rules of a world as long as a question takes.
    type Ground<'a>: Ground<Why = Self::Why>;
    /// What the plugin itself remembers of a player as long as they are online.
    type Own: Default + Send + Sync;

    /// What is kept for the plugin: it holds one from `load` on.
    fn kept(&self) -> &Kept<Self>;

    /// Runs `ask` on a world's ground. `None`: nothing is protected in this world. `ask` can call
    /// the server, so no lock is held meanwhile.
    fn ground<R>(&self, world: WorldHandle, ask: impl FnOnce(&Self::Ground<'_>) -> R) -> Option<R>;

    /// Whether the player with this UUID may do it all the same: by a permission, or because
    /// another plugin says so. Asked only after a refusal and only for players.
    fn overrule(&self, player: u128, refusal: &Refusal<'_, Self::Why>) -> bool;

    /// Whether another plugin permits a hit that is about to be refused, asked for players who hurt
    /// each other. The place to ask others with an event.
    fn is_let(&self, _: &Ctx<'_>, _: &Refusal<'_, Self::Why>) -> bool {
        false
    }

    /// It has been prevented, by whomever. The place for side effects other than a message.
    fn refused(&self, _: &Ctx<'_>, _: &Refusal<'_, Self::Why>) {}

    /// Whether a falling block that may not land drops as an item. Otherwise it disappears.
    fn drops_fallen(&self, _: &Refusal<'_, Self::Why>) -> bool {
        true
    }

    /// The place a being belongs to, and in which world, when nobody is behind it. That is where it
    /// is, unless the plugin wants it otherwise. `None`: nobody knows.
    fn place_of(&self, being: &EntityMut<'_>) -> Option<Location> {
        being.location().ok()
    }

    /// Whether the player is to be told. `last` is what they were told last. Never asked for
    /// [silent](soulkit_protect::Action::is_silent) actions.
    fn tells(&self, _: &Refusal<'_, Self::Why>, last: Option<Told<Self::Why>>) -> bool {
        last.is_none_or(|last| last.ago >= QUIET)
    }

    /// Tells the player who tried it why it was prevented.
    fn tell(&self, ctx: &Ctx<'_>, player: u128, refusal: &Refusal<'_, Self::Why>);
}

/// Something that may not happen.
#[derive(Clone, Copy, Debug)]
pub struct Refusal<'a, W> {
    /// In which world.
    pub world: WorldHandle,
    /// What, and who is behind it.
    pub case: &'a Case,
    /// Where: all places that were asked for together.
    pub places: &'a [BlockPos],
    /// Why not.
    pub why: W,
}

/// What a player was told last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Told<W> {
    /// Why something was prevented.
    pub why: W,
    /// How long ago it was.
    pub ago: Duration,
}
