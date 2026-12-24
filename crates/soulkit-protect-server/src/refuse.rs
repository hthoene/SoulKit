//! From a question to an event that does not happen. Also for a plugin's own handlers.

use std::time::Instant;

use soulkit::pos::{BlockBox, BlockPos};
use soulkit_protect::{Action, Case, Ground as _, Subject, ask};
use soulkit_server::sdk::event::Event;
use soulkit_server::sdk::{Ctx, Uuid, WorldHandle};

use crate::{Protects, Refusal};

/// Cancels the event unless it may happen at all of these places together. `who` is asked only
/// if something is protected there.
#[inline]
pub fn all<'e, P: Protects>(
    protects: &P,
    ctx: &Ctx<'_>,
    event: &mut impl Event<'e>,
    world: WorldHandle,
    case: Case,
    places: &[BlockPos],
    who: impl FnOnce() -> Subject,
) {
    by(protects, ctx, world, case, places, who, || event.cancel());
}

/// The same for an event that is not cancelled as a whole: `prevent` changes what of it happens.
#[inline]
pub fn by<P: Protects>(
    protects: &P,
    ctx: &Ctx<'_>,
    world: WorldHandle,
    mut case: Case,
    places: &[BlockPos],
    who: impl FnOnce() -> Subject,
    prevent: impl FnOnce(),
) {
    if let Some(why) = check(protects, world, &mut case, places, who) {
        prevent();
        let refusal = Refusal {
            world,
            case: &case,
            places,
            why,
        };
        report(protects, ctx, &refusal);
    }
}

/// The same for something a player does with their own hands.
#[inline]
pub fn player<'e, P: Protects>(
    protects: &P,
    ctx: &Ctx<'_>,
    event: &mut impl Event<'e>,
    world: WorldHandle,
    case: Case,
    places: &[BlockPos],
    player: Uuid,
) {
    let who = || Subject::Player(player.to_u128());
    all(protects, ctx, event, world, case, places, who);
}

/// Cancels the event unless it may happen everywhere in this box. `at` is what counts as its place
/// for whoever is told.
pub fn whole<'e, P: Protects>(
    protects: &P,
    ctx: &Ctx<'_>,
    event: &mut impl Event<'e>,
    world: WorldHandle,
    mut case: Case,
    (within, at): (BlockBox, BlockPos),
    who: impl FnOnce() -> Subject,
) {
    let answer = protects.ground(world, |ground| ask::whole(ground, &mut case, within, who));
    if let Some(why) = refused(protects, world, &case, &[at], answer) {
        event.cancel();
        let refusal = Refusal {
            world,
            case: &case,
            places: &[at],
            why,
        };
        report(protects, ctx, &refusal);
    }
}

/// Whether something has a say in this action in a box. For handlers that have to find out more
/// from the server before they can ask.
#[inline]
pub fn is_asked<P: Protects>(
    protects: &P,
    world: WorldHandle,
    action: Action,
    within: BlockBox,
) -> bool {
    let is_asked = |ground: &P::Ground<'_>| ground.spot(action, within).is_some();
    protects.ground(world, is_asked).unwrap_or(false)
}

/// Asks for each place on its own, as [`ask::each`] does: `stay` gets the index of each one where
/// it may not happen. The answer is why all of it may not happen, or `None`. Whether a player may
/// do it all the same is asked for the first of the places that stay, and holds for all of them.
pub fn each<P: Protects>(
    protects: &P,
    world: WorldHandle,
    case: &mut Case,
    places: &[BlockPos],
    who: impl FnOnce() -> Subject,
    stay: impl FnMut(usize),
) -> Option<P::Why> {
    let mut stays = Vec::new();
    let answer = protects.ground(world, |ground| {
        ask::each(ground, case, places, who, |index| stays.push(index))
    });
    if let Some(why) = refused(protects, world, case, places, answer) {
        return Some(why);
    }
    let subject = case.subject;
    let mut is_overruled = || {
        let Some(first) = stays.first().and_then(|&index| places.get(index..=index)) else {
            return false;
        };
        let is_refused = |ground: &P::Ground<'_>| ask::all(ground, case, first, || subject);
        let answer = protects.ground(world, is_refused);
        // What is kept although nothing refuses this place alone stays for other reasons.
        matches!(answer, Some(Err(_))) && refused(protects, world, case, first, answer).is_none()
    };
    if !matches!(subject, Subject::Player(_)) || !is_overruled() {
        stays.into_iter().for_each(stay);
    }
    None
}

/// Why it may not happen at these places; `None` if it may.
#[inline]
pub fn check<P: Protects>(
    protects: &P,
    world: WorldHandle,
    case: &mut Case,
    places: &[BlockPos],
    who: impl FnOnce() -> Subject,
) -> Option<P::Why> {
    let answer = protects.ground(world, |ground| ask::all(ground, case, places, who));
    refused(protects, world, case, places, answer)
}

/// Why it is refused, unless the player may do it all the same.
#[inline]
fn refused<P: Protects>(
    protects: &P,
    world: WorldHandle,
    case: &Case,
    places: &[BlockPos],
    answer: Option<Result<(), P::Why>>,
) -> Option<P::Why> {
    let why = answer?.err()?;
    let is_overruled = || {
        let Subject::Player(player) = case.subject else {
            return false;
        };
        let refusal = Refusal {
            world,
            case,
            places,
            why,
        };
        protects.overrule(player, &refusal)
    };
    (!is_overruled()).then_some(why)
}

/// What follows once something has been prevented: the plugin's side effects, and a word to the
/// player who tried it.
#[cold]
pub fn report<P: Protects>(protects: &P, ctx: &Ctx<'_>, refusal: &Refusal<'_, P::Why>) {
    protects.refused(ctx, refusal);
    if let Some(player) = told(protects, refusal, Instant::now()) {
        protects.tell(ctx, player, refusal);
    }
}

/// The player who is to be told now, and remembers that they are.
fn told<P: Protects>(protects: &P, refusal: &Refusal<'_, P::Why>, now: Instant) -> Option<u128> {
    let Subject::Player(player) = refusal.case.subject else {
        return None;
    };
    if refusal.case.action.is_silent() {
        return None;
    }
    let online = protects.kept().players.get(player)?;
    online
        .is_told(now, refusal.why, |last| protects.tells(refusal, last))
        .then_some(player)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use soulkit_protect::What;
    use soulkit_protect::testing::{ANNA, BEN, Squares, Why};

    use super::*;
    use crate::{Kept, Told};

    const MAYOR: u128 = 3;
    const WORLD: WorldHandle = WorldHandle {
        index: 0,
        generation: 0,
    };

    /// Squares in the world 0, where the mayor may do everything.
    struct Town(Squares, Kept<Self>);

    impl Protects for Town {
        type Why = Why;
        type Ground<'a> = Squares;
        type Own = ();

        fn kept(&self) -> &Kept<Self> {
            &self.1
        }

        fn ground<R>(&self, world: WorldHandle, ask: impl FnOnce(&Squares) -> R) -> Option<R> {
            (world.index == 0).then(|| ask(&self.0))
        }

        fn overrule(&self, player: u128, _: &Refusal<'_, Why>) -> bool {
            player == MAYOR
        }

        fn tell(&self, _: &Ctx<'_>, _: u128, _: &Refusal<'_, Why>) {}
    }

    fn town() -> Town {
        Town(Squares::example(), Kept::default())
    }

    /// The answer when somebody breaks a block of Anna's.
    fn breaks(index: u32, subject: Subject) -> Option<Why> {
        let world = WorldHandle { index, ..WORLD };
        let mut case = Case::new(Action::Break, What::Nothing);
        let places = [BlockPos::new(5, 64, 5)];
        check(&town(), world, &mut case, &places, || subject)
    }

    #[test]
    fn only_strangers_are_refused_and_only_where_something_is_protected() {
        assert_eq!(breaks(0, Subject::Player(ANNA)), None);
        assert_eq!(breaks(0, Subject::Player(BEN)), Some(Why::NotYours));
        assert_eq!(breaks(0, Subject::Player(MAYOR)), None);
        assert_eq!(breaks(0, Subject::Unknown), Some(Why::NotYours));
        assert_eq!(breaks(1, Subject::Player(BEN)), None);
    }

    #[test]
    fn a_player_is_told_at_most_twice_a_second_and_never_of_what_is_silent() {
        let town = town();
        let start = Instant::now();
        let told = |action, player, ms| {
            let mut case = Case::new(action, What::Nothing);
            case.subject = Subject::Player(player);
            let refusal = Refusal {
                world: WORLD,
                case: &case,
                places: &[],
                why: Why::Path,
            };
            told(&town, &refusal, start + Duration::from_millis(ms)).is_some()
        };
        assert!(!told(Action::Break, ANNA, 0), "she is not online");
        town.kept().players.join(ANNA, "Anna");
        town.kept().players.join(BEN, "Ben");
        assert!(!told(Action::PressPlate, ANNA, 0));
        assert!(told(Action::Break, ANNA, 0));
        assert!(!told(Action::Break, ANNA, 300));
        assert!(told(Action::Break, BEN, 300));
        // What was not told does not put it off.
        assert!(told(Action::Place, ANNA, 500));
        assert!(!told(Action::Place, ANNA, 999));
    }

    /// As [`Protects::tells`] can be: the same only after five seconds, something else at once.
    #[test]
    fn a_plugin_sees_what_a_player_was_told_last() {
        let tells = |now: Why| {
            move |last: Option<Told<Why>>| {
                last.is_none_or(|last| last.why != now || last.ago >= Duration::from_secs(5))
            }
        };
        let town = town();
        town.kept().players.join(ANNA, "Anna");
        let anna = town.kept().players.get(ANNA).unwrap();
        let start = Instant::now();
        let told =
            |why, seconds| anna.is_told(start + Duration::from_secs(seconds), why, tells(why));
        assert!(told(Why::Path, 0) && !told(Why::Path, 4));
        assert!(told(Why::NotYours, 4) && told(Why::Path, 4) && !told(Why::Path, 8));
        assert!(told(Why::Path, 9));
    }
}
