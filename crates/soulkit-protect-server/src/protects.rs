//! What a plugin that protects places gives and is told.

use soulkit::pos::BlockPos;
use soulkit_protect::{Case, Ground, Subject, ask};
use soulkit_server::sdk::{Ctx, WorldHandle};

/// A plugin that protects places. Its main type implements this; the handlers ask it from every
/// thread that ticks a world.
pub trait Protects: Send + Sync + 'static {
    /// Why something may not be.
    type Why: Copy;
    /// The rules of a world as long as a question takes.
    type Ground<'a>: Ground<Why = Self::Why>;

    /// Runs `ask` on a world's ground. `None`: nothing is protected in this world. `ask` can call
    /// the server, so no lock is held meanwhile.
    fn ground<R>(&self, world: WorldHandle, ask: impl FnOnce(&Self::Ground<'_>) -> R) -> Option<R>;

    /// Whether the player with this UUID may do it all the same: by a permission, or because
    /// another plugin says so. Asked only after a refusal and only for players.
    fn overrule(&self, player: u128, case: &Case, why: Self::Why) -> bool;

    /// It has been prevented. The place for a message and side effects.
    fn refused(&self, ctx: &Ctx<'_>, case: &Case, places: &[BlockPos], why: Self::Why);
}

/// Why it may not happen at these places; `None` if it may.
pub(crate) fn refusal<P: Protects>(
    protects: &P,
    world: WorldHandle,
    case: &mut Case,
    places: &[BlockPos],
    who: impl FnOnce() -> Subject,
) -> Option<P::Why> {
    let answer = protects.ground(world, |ground| ask::all(ground, case, places, who));
    let why = answer?.err()?;
    let is_overruled =
        matches!(case.subject, Subject::Player(player) if protects.overrule(player, case, why));
    (!is_overruled).then_some(why)
}

#[cfg(test)]
mod tests {
    use soulkit_protect::testing::{ANNA, BEN, Squares, Why};
    use soulkit_protect::{Action, What};

    use super::*;

    const MAYOR: u128 = 3;

    /// Squares in the world 0, where the mayor may do everything.
    struct Town(Squares);

    impl Protects for Town {
        type Why = Why;
        type Ground<'a> = Squares;

        fn ground<R>(&self, world: WorldHandle, ask: impl FnOnce(&Squares) -> R) -> Option<R> {
            (world.index == 0).then(|| ask(&self.0))
        }

        fn overrule(&self, player: u128, _: &Case, _: Why) -> bool {
            player == MAYOR
        }

        fn refused(&self, _: &Ctx<'_>, _: &Case, _: &[BlockPos], _: Why) {}
    }

    /// The answer when somebody breaks a block of Anna's.
    fn breaks(world: u32, subject: Subject) -> Option<Why> {
        let world = WorldHandle {
            index: world,
            generation: 0,
        };
        let mut case = Case::new(Action::Break, What::Nothing);
        let places = [BlockPos::new(5, 64, 5)];
        refusal(&Town(Squares::example()), world, &mut case, &places, || {
            subject
        })
    }

    #[test]
    fn only_strangers_are_refused_and_only_where_something_is_protected() {
        assert_eq!(breaks(0, Subject::Player(ANNA)), None);
        assert_eq!(breaks(0, Subject::Player(BEN)), Some(Why::NotYours));
        assert_eq!(breaks(0, Subject::Player(MAYOR)), None);
        assert_eq!(breaks(0, Subject::Unknown), Some(Why::NotYours));
        assert_eq!(breaks(1, Subject::Player(BEN)), None);
    }
}
