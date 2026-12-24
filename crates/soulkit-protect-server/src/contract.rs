//! Answers other plugins, such as world editors, that ask the server whether a player may do
//! something somewhere: the protection contract of `soulshale.services`.
//!
//! The server asks its providers by priority until one of them permits or refuses. So a plugin
//! that permits hides every one below it, and one that only ever refuses can stand above all
//! others. Both is said once, in [`Contract::new`].
//!
//! As long as nothing is protected the plugin is no provider, and whoever asks costs nothing.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

use soulkit::pos::BlockPos;
use soulkit_protect::catalog::{Harm, Kind};
use soulkit_protect::{Action, Being, Case, Ground, Spot as _, Subject, What};
use soulkit_server::sdk::services::{
    self, Action as Asked, Protection, ProtectionProvider, ServicePriority,
};
use soulkit_server::sdk::{self, Uuid, World, WorldHandle, warn};

use crate::{Kept, Protects, Refusal};

/// Why something may not be, in the words of the plugin.
type Why<A> = <<A as Answers>::Plugin as Protects>::Why;

/// What answers for a plugin that protects places. A handle on the plugin's state, because the
/// server asks from any thread and outside of every event.
pub trait Answers: Clone + Send + Sync + 'static {
    /// The plugin.
    type Plugin: Protects;

    /// What is kept for the plugin.
    fn kept(&self) -> &Kept<Self::Plugin>;

    /// As [`Protects::ground`].
    fn ground<R>(
        &self,
        world: WorldHandle,
        ask: impl FnOnce(&<Self::Plugin as Protects>::Ground<'_>) -> R,
    ) -> Option<R>;

    /// As [`Protects::overrule`].
    fn overrule(&self, player: u128, refusal: &Refusal<'_, Why<Self>>) -> bool;

    /// Whether a player may come to a place, from wherever. By default nobody is kept out.
    fn may_enter(&self, _player: u128, _world: WorldHandle, _at: BlockPos) -> bool {
        true
    }
}

/// What it means when a plugin has nothing against something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Yes {
    /// It is permitted, and nobody else is asked.
    Allowed,
    /// The plugin only ever refuses: the next one is asked.
    NoOpinion,
}

/// A plugin as provider of the contract. Belongs behind each change of what is protected, one
/// thread at a time, as [`Follow`](soulkit_protect::Follow) does it.
#[derive(Debug)]
pub struct Contract<A> {
    answers: A,
    priority: ServicePriority,
    yes: Yes,
    is_registered: AtomicBool,
    /// Whether the console knows that nobody gets answers.
    is_told: AtomicBool,
}

impl<A: Answers> Contract<A> {
    /// Not registered yet. With [`Yes::Allowed`] the priority should not be the highest, which
    /// belongs to plugins that only refuse.
    pub const fn new(answers: A, priority: ServicePriority, yes: Yes) -> Self {
        Self {
            answers,
            priority,
            yes,
            is_registered: AtomicBool::new(false),
            is_told: AtomicBool::new(false),
        }
    }

    /// Something is about to be protected: from now on the plugin is asked.
    pub fn wake(&self) {
        if self.is_registered.load(Ordering::Relaxed) {
            return;
        }
        let provider = Provider {
            answers: self.answers.clone(),
            yes: self.yes,
        };
        match services::register_protection(self.priority, provider) {
            Ok(()) => self.is_registered.store(true, Ordering::Relaxed),
            // It is tried again with the next change, but said only once.
            Err(error) if !self.is_told.swap(true, Ordering::Relaxed) => warn!(
                "other plugins that ask what is protected, such as world editors, get no answer: {error}"
            ),
            Err(_) => {}
        }
    }

    /// Nothing is protected any more: nobody has to ask.
    pub fn rest(&self) {
        if !self.is_registered.swap(false, Ordering::Relaxed) {
            return;
        }
        if let Err(error) = services::unregister_protection() {
            // Asked all the same, the answer is that nothing is protected.
            warn!("other plugins ask on although nothing is protected: {error}");
        }
    }
}

struct Provider<A> {
    answers: A,
    yes: Yes,
}

impl<A> fmt::Debug for Provider<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Provider")
            .field("yes", &self.yes)
            .finish_non_exhaustive()
    }
}

impl<A: Answers> ProtectionProvider for Provider<A> {
    fn check(
        &self,
        player: Option<Uuid>,
        action: Asked,
        world: World,
        pos: sdk::BlockPos,
    ) -> Protection {
        let at = BlockPos::new(pos.x, pos.y, pos.z);
        let player = player.map(Uuid::to_u128);
        answer(&self.answers, self.yes, player, action, world.0, at)
    }
}

fn answer<A: Answers>(
    answers: &A,
    yes: Yes,
    player: Option<u128>,
    asked: Asked,
    world: WorldHandle,
    at: BlockPos,
) -> Protection {
    let is_online = |player| answers.kept().players.is_online(player);
    let Some(mut case) = case(asked, player, is_online) else {
        let is_kept_out = matches!(asked, Asked::Enter)
            && player.is_some_and(|player| !answers.may_enter(player, world, at));
        return if is_kept_out {
            Protection::Deny
        } else {
            Protection::Abstain
        };
    };
    case.subject = player.map_or(Subject::Unknown, Subject::Player);
    let here = soulkit::pos::BlockBox::new(at, at);
    let said = answers.ground(world, |ground| {
        ground.spot(case.action, here)?.answer(&case, at)
    });
    let is_overruled = |why| {
        let refusal = Refusal {
            world,
            case: &case,
            places: &[at],
            why,
        };
        player.is_some_and(|player| answers.overrule(player, &refusal))
    };
    match said.flatten() {
        None => Protection::Abstain,
        Some(Err(why)) if !is_overruled(why) => Protection::Deny,
        Some(_) => match yes {
            Yes::Allowed => Protection::Allow,
            Yes::NoOpinion => Protection::Abstain,
        },
    }
}

/// What a question is about; `None` for coming in, and for hurting oneself, which nobody
/// protects from. The server names neither the block nor the kind of a being.
fn case(asked: Asked, player: Option<u128>, is_online: impl Fn(u128) -> bool) -> Option<Case> {
    Some(match asked {
        Asked::Place => Case::new(Action::Place, What::Nothing),
        Asked::Break => Case::new(Action::Break, What::Nothing),
        Asked::Interact => Case::new(Action::Operate, What::Nothing),
        Asked::Damage(victim) => {
            let id = victim.to_u128();
            if player == Some(id) {
                return None;
            }
            let action = if is_online(id) {
                Action::HurtPlayer
            } else {
                Action::HurtAnimal
            };
            let being = Being {
                kind: Kind::Other,
                harm: Harm::Nothing,
                is_tame: false,
                number: 0,
                id,
            };
            Case::new(action, What::Being(being))
        }
        Asked::Enter => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use soulkit_protect::testing::{ANNA, BEN, Squares, Why};
    use soulkit_server::sdk::Ctx;

    use super::*;

    const MAYOR: u128 = 3;

    /// Squares in the world 0, where the mayor may do everything. Ben may not enter.
    #[derive(Clone)]
    struct Town(Arc<(Squares, Kept<Self>)>);

    impl Protects for Town {
        type Why = Why;
        type Ground<'a> = Squares;
        type Own = ();

        fn kept(&self) -> &Kept<Self> {
            &self.0.1
        }

        fn ground<R>(&self, world: WorldHandle, ask: impl FnOnce(&Squares) -> R) -> Option<R> {
            (world.index == 0).then(|| ask(&self.0.0))
        }

        fn overrule(&self, player: u128, _: &Refusal<'_, Why>) -> bool {
            player == MAYOR
        }

        fn tell(&self, _: &Ctx<'_>, _: u128, _: &Refusal<'_, Why>) {}
    }

    impl Answers for Town {
        type Plugin = Self;

        fn kept(&self) -> &Kept<Self> {
            Protects::kept(self)
        }

        fn ground<R>(&self, world: WorldHandle, ask: impl FnOnce(&Squares) -> R) -> Option<R> {
            Protects::ground(self, world, ask)
        }

        fn overrule(&self, player: u128, refusal: &Refusal<'_, Why>) -> bool {
            Protects::overrule(self, player, refusal)
        }

        fn may_enter(&self, player: u128, _: WorldHandle, _: BlockPos) -> bool {
            player != BEN
        }
    }

    #[test]
    fn a_yes_says_what_the_plugin_means_by_it() {
        use Protection::{Abstain, Allow, Deny};
        let town = Town(Arc::new((Squares::example(), Kept::default())));
        town.0.1.players.join(ANNA, "Anna");
        let ask = |player: Option<u128>, asked, (index, x)| {
            let world = WorldHandle {
                index,
                generation: 0,
            };
            let at = BlockPos::new(x, 64, 5);
            [Yes::Allowed, Yes::NoOpinion].map(|yes| answer(&town, yes, player, asked, world, at))
        };
        let (anna, ben) = (Some(ANNA), Some(BEN));
        // Anna's square begins at 0; nothing lies far out and in the other world.
        let (hers, far, elsewhere) = ((0, 5), (0, 5000), (1, 5));
        let hurts_anna = Asked::Damage(Uuid::from_u128(ANNA));
        for (player, asked, place, expected) in [
            (anna, Asked::Break, hers, [Allow, Abstain]),
            (ben, Asked::Break, hers, [Deny, Deny]),
            (ben, Asked::Place, hers, [Deny, Deny]),
            (None, Asked::Place, hers, [Deny, Deny]),
            (Some(MAYOR), Asked::Break, hers, [Allow, Abstain]),
            (ben, Asked::Break, far, [Abstain; 2]),
            (ben, Asked::Break, elsewhere, [Abstain; 2]),
            (ben, hurts_anna, hers, [Deny, Deny]),
            (anna, hurts_anna, hers, [Abstain; 2]),
            (ben, Asked::Enter, hers, [Deny, Deny]),
            (anna, Asked::Enter, hers, [Abstain; 2]),
            (None, Asked::Enter, hers, [Abstain; 2]),
        ] {
            assert_eq!(ask(player, asked, place), expected, "{player:?} {asked:?}");
        }
    }

    #[test]
    fn a_victim_is_a_player_or_an_animal() {
        let victim = Asked::Damage(Uuid::from_u128(ANNA));
        let action = |is_online| case(victim, Some(BEN), |_| is_online).unwrap().action;
        assert_eq!(action(true), Action::HurtPlayer);
        assert_eq!(action(false), Action::HurtAnimal);
    }
}
