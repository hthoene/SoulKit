//! Answers other plugins, such as world editors, that ask the server whether a player may do
//! something somewhere: the protection contract of `soulshale.services`.
//!
//! The server asks its providers by priority until one of them permits or refuses. So a plugin
//! that permits hides every one below it, and one that only ever refuses can stand above all
//! others. Both is said once, in [`Contract::new`].
//!
//! Whoever asks can name the block or the kind of being it is about. Then the question is the one our
//! own events ask: a chest is no door and a monster no animal. The world is not read for it.
//!
//! Tools that change many blocks ask for a whole box, see [`Answers::edit`]. There a plugin can be
//! stricter than with hands.
//!
//! As long as nothing is protected the plugin is no provider, and whoever asks costs nothing.

mod area;
mod asked;

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

pub use area::{Area, Edit, Parts, by_block};
use soulkit::pos::{BlockBox, BlockPos};
use soulkit_protect::{Action, Case, Ground, Spot as _, Subject, What};
use soulkit_server::grants::Grant;
use soulkit_server::sdk::services::{
    self, Action as Asked, AreaBlocks, AreaProtection, AreaProtectionProvider, Protection,
    ProtectionProvider, ServicePriority,
};
use soulkit_server::sdk::{self, Uuid, World, WorldHandle, warn};

use self::asked::Named;
use crate::handler::of_halves;
use crate::{Kept, Protects, Refusal};

/// What the WASM build needs before it can answer. A plugin tells the console of it with
/// [`tell_missing`](soulkit_server::grants::tell_missing).
pub const GRANT: Grant = Grant {
    name: "services.provide",
    without: "common.without.protection",
};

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

    /// Whether a tool may change a box for a player, asked before edits of any size. A plugin can
    /// refuse here what it permits with hands, but must never permit what it refuses there.
    /// Without `parts` nobody wants to know where a [mixed](Area::Mixed) answer holds, so it can
    /// end at the first difference.
    ///
    /// By default as with hands, each block for itself. A plugin that knows the borders of what it
    /// protects answers much faster.
    fn edit(&self, edit: &Edit, parts: Option<Parts<'_>>) -> Area {
        by_block(self, edit, parts)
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
        if self.is_registered.load(Ordering::Relaxed) || GRANT.is_missing() {
            return;
        }
        let provider = Provider {
            answers: self.answers.clone(),
            yes: self.yes,
        };
        match services::register_area_protection(self.priority, provider) {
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
        self.check_subject(player, action, services::Subject::new(), world, pos)
    }

    fn check_subject(
        &self,
        player: Option<Uuid>,
        action: Asked,
        subject: services::Subject,
        world: World,
        pos: sdk::BlockPos,
    ) -> Protection {
        let question = Question {
            player: player.map(Uuid::to_u128),
            asked: action,
            named: subject.into(),
            world: world.0,
            at: BlockPos::new(pos.x, pos.y, pos.z),
        };
        question.answer(&self.answers, self.yes)
    }
}

impl<A: Answers> AreaProtectionProvider for Provider<A> {
    fn check_area(
        &self,
        player: Option<Uuid>,
        action: Asked,
        world: World,
        area: sdk::BlockBox,
        blocks: Option<&mut AreaBlocks<'_>>,
    ) -> AreaProtection {
        let action = match action {
            Asked::Place => Action::Place,
            Asked::Break => Action::Break,
            // The server asks for nothing else.
            _ => return AreaProtection::Abstain,
        };
        let [min, max] = [area.min, area.max].map(|at| BlockPos::new(at.x, at.y, at.z));
        let edit = Edit {
            player: player.map(Uuid::to_u128),
            action,
            world: world.0,
            within: BlockBox::new(min, max),
        };
        let yes = self.yes;
        let area = match blocks {
            None => self.answers.edit(&edit, None),
            Some(blocks) => {
                let mut part = |part: BlockBox, may| {
                    let [min, max] = [part.min(), part.max()].map(|at| {
                        let (x, y, z) = (at.x, at.y, at.z);
                        sdk::BlockPos { x, y, z }
                    });
                    let part = sdk::BlockBox { min, max };
                    match may {
                        Some(false) => blocks.deny(part),
                        Some(true) if yes == Yes::Allowed => blocks.allow(part),
                        _ => blocks.abstain(part),
                    }
                };
                self.answers.edit(&edit, Some(&mut part))
            }
        };
        match area {
            Area::Allowed if yes == Yes::Allowed => AreaProtection::Allow,
            Area::Allowed | Area::Open => AreaProtection::Abstain,
            Area::Refused => AreaProtection::Deny,
            Area::Mixed => AreaProtection::Mixed,
        }
    }
}

/// A question about one place.
#[derive(Clone, Copy, Debug)]
struct Question {
    player: Option<u128>,
    asked: Asked,
    named: Named,
    world: WorldHandle,
    at: BlockPos,
}

impl Question {
    fn answer<A: Answers>(&self, answers: &A, yes: Yes) -> Protection {
        let &Self {
            player,
            asked,
            named,
            world,
            at,
        } = self;
        if matches!(asked, Asked::Enter) {
            let is_kept_out = |player| !answers.may_enter(player, world, at);
            return match player {
                Some(player) if is_kept_out(player) => Protection::Deny,
                _ => Protection::Abstain,
            };
        }
        let kept = answers.kept();
        let is_online = |player| kept.players.is_online(player);
        let catalog = kept.catalog();
        let Some(mut case) = asked::case(&catalog, asked, named, player, is_online) else {
            return Protection::Abstain;
        };
        let block = match case.what {
            What::Block(state) => Some((catalog.halves(state, at), catalog.is_container(state))),
            _ => None,
        };
        drop(catalog);
        case.subject = player.map_or(Subject::Unknown, Subject::Player);
        let Some((halves, is_container)) = block else {
            return self.judge(answers, yes, &case, &[at]);
        };
        let halves = halves.as_slice();
        // A chest beside this one stays where it is when this one comes or goes.
        let beside = match case.action {
            Action::Break => Action::SplitChest,
            Action::Place => Action::JoinChest,
            _ => return self.judge(answers, yes, &case, halves),
        };
        let [(_, own), (_, other)] = of_halves(halves, is_container, [case.action, beside]);
        let said = self.judge(answers, yes, &case, own);
        case.action = beside;
        if said != Protection::Deny
            && !other.is_empty()
            && self.judge(answers, yes, &case, other) == Protection::Deny
        {
            return Protection::Deny;
        }
        said
    }

    /// The answer for all of these places together. Where the plugin has no say in one of them,
    /// others may have, so it says yes only for all.
    fn judge<A: Answers>(
        &self,
        answers: &A,
        yes: Yes,
        case: &Case,
        places: &[BlockPos],
    ) -> Protection {
        let world = self.world;
        let is_overruled = |why| {
            let refusal = Refusal {
                world,
                case,
                places,
                why,
            };
            let overrules = |player| answers.overrule(player, &refusal);
            self.player.is_some_and(overrules)
        };
        let said = answers.ground(world, |ground| {
            let (&first, rest) = places.split_first()?;
            let first = BlockBox::new(first, first);
            let within = rest
                .iter()
                .fold(first, |all, &at| all.union(&BlockBox::new(at, at)));
            let spot = ground.spot(case.action, within)?;
            let mut has_say = true;
            for &at in places {
                match spot.answer(case, at) {
                    Some(Err(why)) => return Some(Err(why)),
                    said => has_say &= said.is_some(),
                }
            }
            has_say.then_some(Ok(()))
        });
        match said.flatten() {
            None => Protection::Abstain,
            Some(Err(why)) if !is_overruled(why) => Protection::Deny,
            Some(_) => match yes {
                Yes::Allowed => Protection::Allow,
                Yes::NoOpinion => Protection::Abstain,
            },
        }
    }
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
            let question = Question {
                player,
                asked,
                named: Named::default(),
                world,
                at,
            };
            [Yes::Allowed, Yes::NoOpinion].map(|yes| question.answer(&town, yes))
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

    /// The pieces cover each block once and say what the same question for the block alone gets.
    #[test]
    fn a_box_is_answered_like_its_blocks() {
        use Area::{Allowed, Mixed, Open, Refused};
        let town = Town(Arc::new((Squares::example(), Kept::default())));
        let mut seen = Vec::new();
        for (player, [from, to]) in [
            (Some(ANNA), [2, 9]),
            (Some(BEN), [2, 9]),
            (Some(BEN), [12, 23]),
            (Some(MAYOR), [12, 23]),
            (None, [12, 23]),
            (Some(ANNA), [995, 1004]),
            (Some(ANNA), [5000, 5003]),
        ] {
            let edit = Edit {
                player,
                action: Action::Place,
                world: WorldHandle {
                    index: 0,
                    generation: 0,
                },
                within: BlockBox::new(BlockPos::new(from, 63, 14), BlockPos::new(to, 64, 17)),
            };
            let mut pieces = Vec::new();
            let area = town.edit(&edit, Some(&mut |piece, may| pieces.push((piece, may))));
            assert_eq!(town.edit(&edit, None), area);
            for x in from..=to {
                for (y, z) in [(63, 14), (63, 17), (64, 14), (64, 16)] {
                    let at = BlockPos::new(x, y, z);
                    let alone = Question {
                        player,
                        asked: Asked::Place,
                        named: Named::default(),
                        world: edit.world,
                        at,
                    };
                    let alone = alone.answer(&town, Yes::Allowed);
                    let expected = match alone {
                        Protection::Abstain => None,
                        alone => Some(alone == Protection::Allow),
                    };
                    let found = pieces.iter().filter(|(piece, _)| piece.contains(at));
                    let found: Vec<_> = found.map(|(_, may)| *may).collect();
                    // Where nothing lies there is nothing to tell.
                    let is_told = found == [expected] || (found.is_empty() && area == Area::Open);
                    assert!(is_told, "{player:?} {at:?}: {found:?}, {alone:?}");
                }
            }
            seen.push(area);
        }
        assert_eq!(seen, [Mixed, Refused, Mixed, Allowed, Refused, Mixed, Open]);
    }
}
