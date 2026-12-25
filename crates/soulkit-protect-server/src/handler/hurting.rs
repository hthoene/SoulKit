//! Hurting players, beings and things: by hand, with arrows, potions and fishing rods, by exploding.

use soulkit::pos::BlockPos;
use soulkit_protect::catalog::{Harm, Kind};
use soulkit_protect::{Action, Being, Blast, Case, Subject, What};
use soulkit_server::sdk::abi::game_mode;
use soulkit_server::sdk::{Ctx, Uuid, WorldHandle};
use soulkit_server::worlds;

use crate::recent::Past;
use crate::{Protects, Refusal, behind, refuse};

/// Something is about to be hurt.
#[derive(Clone, Copy, Debug)]
pub(super) struct Hit {
    pub world: WorldHandle,
    pub victim: Uuid,
    /// The number of the victim's type.
    pub number: u32,
    /// The player or mob that does it; nil if there is none.
    pub attacker: Uuid,
    /// What it does it with, such as the arrow, or the same once more; nil if there is nothing.
    pub direct: Uuid,
    /// Whether an explosion does it.
    pub is_blast: bool,
    /// Whether it only pushes, also those it does not hurt.
    pub is_push: bool,
}

/// A hit whose place is known.
struct There<'a, 'c, P> {
    protects: &'a P,
    ctx: &'a Ctx<'c>,
    hit: Hit,
    harm: Harm,
    being: Being,
    at: BlockPos,
    /// The explosion that does it.
    past: Option<Past>,
}

/// Whether it may not be. Then whoever tried it has been told.
pub(super) fn is_refused<P: Protects>(protects: &P, ctx: &Ctx<'_>, hit: Hit) -> bool {
    if hit.attacker.is_nil() && hit.direct.is_nil() && !hit.is_blast {
        return false;
    }
    let catalog = protects.kept().catalog();
    let being = Being::new(&catalog, hit.number, hit.victim.to_u128());
    drop(catalog);
    let harm = being.harm;
    if matches!(harm, Harm::Nothing | Harm::Shot) {
        return false;
    }
    let Ok(place) = ctx.entity(hit.victim).location() else {
        return false;
    };
    let there = There {
        protects,
        ctx,
        hit,
        harm,
        being,
        at: worlds::block(place.pos),
        past: hit
            .is_blast
            .then(|| past(protects, ctx, &hit, worlds::block(place.pos))),
    };
    if there.is_push_alone() {
        return there.is_held();
    }
    there.is_blown_up() || there.is_hurt()
}

/// The explosion behind a hit. If it was not asked about, nothing is protected near it; then the
/// hit alone says what it was, such as a rocket. `at` is where the victim is.
fn past<P: Protects>(protects: &P, ctx: &Ctx<'_>, hit: &Hit, at: BlockPos) -> Past {
    let source = hit.direct.to_u128();
    let is_it = |past: &Past| {
        worlds::number(past.world) == worlds::number(hit.world)
            && (source == 0 || past.source == source)
    };
    let kept = protects.kept();
    let known = kept.blasts.find(is_it).map(|past| match past.blast {
        // What hurts is no gust, whatever it looked like.
        Blast::Gust if !hit.is_push => Past {
            blast: Blast::Other,
            ..past
        },
        _ => past,
    });
    known.unwrap_or_else(|| {
        let direct = ctx.entity(hit.direct);
        let (kind, place) = (direct.kind(), direct.location());
        Past {
            world: hit.world,
            source,
            blast: kind.map_or(Blast::Other, |kind| kept.catalog().blast(kind.raw())),
            center: place.map_or(at, |place| worlds::block(place.pos)),
            subject: Subject::Unknown,
        }
    })
}

/// Explosions that push and hurt nobody.
const fn is_wind(blast: Blast) -> bool {
    matches!(blast, Blast::WindCharge | Blast::Breeze | Blast::Gust)
}

impl<P: Protects> There<'_, '_, P> {
    fn is_refused(&self, mut case: Case, at: BlockPos, who: impl FnOnce() -> Subject) -> bool {
        let Self {
            protects,
            ctx,
            hit: Hit { world, .. },
            ..
        } = *self;
        let places = &[at];
        let Some(why) = refuse::check(protects, world, &mut case, places, who) else {
            return false;
        };
        let refusal = Refusal {
            world,
            case: &case,
            places,
            why,
        };
        let is_fight = matches!(
            case.action,
            Action::HurtPlayer | Action::BlowUpPlayer | Action::HurtPlayerFrom
        );
        if is_fight && protects.is_let(ctx, &refusal) {
            return false;
        }
        refuse::report(protects, ctx, &refusal);
        true
    }

    const fn case(&self, action: Action) -> Case {
        Case::new(action, What::Being(self.being))
    }

    fn is_online(&self, player: Uuid) -> bool {
        let players = &self.protects.kept().players;
        players.is_online(player.to_u128())
    }

    /// Whether the explosion may not hurt it, whoever is behind it.
    fn is_blown_up(&self) -> bool {
        let Some(past) = self.past else {
            return false;
        };
        let case = self.case(Action::HurtByBlast(past.blast)).from(past.center);
        self.is_refused(case, self.at, || past.subject)
    }

    /// Whether an explosion pushes a player whom it does not hurt.
    fn is_push_alone(&self) -> bool {
        let Some(past) = self.past.filter(|_| self.hit.is_push) else {
            return false;
        };
        let is_creative = || {
            let mode = self.ctx.player(self.hit.victim).game_mode();
            mode.is_ok_and(|mode| mode == i64::from(game_mode::CREATIVE))
        };
        self.harm == Harm::Player && (is_wind(past.blast) || is_creative())
    }

    /// Whether such a player may not be pushed.
    fn is_held(&self) -> bool {
        let Some(past) = self.past else {
            return false;
        };
        let case = self.case(Action::PushByBlast(past.blast)).from(past.center);
        self.is_refused(case, self.at, || past.subject)
            || self.player().is_some_and(|by| self.is_hurt_by(by))
    }

    fn is_hurt(&self) -> bool {
        if self.harm == Harm::Player {
            return self.is_player_hurt();
        }
        let is_tame = || {
            let being = self.ctx.entity(self.hit.victim);
            being.tamed().unwrap_or(false)
        };
        let Some(mut action) = self.harm.hurt(is_tame) else {
            return false;
        };
        let mut subject = None;
        if let Some(thing) = self.harm.thing() {
            if !self.is_asked(action) && !self.is_asked(Action::DestroyThing(thing)) {
                return false;
            }
            let who = self.who();
            subject = Some(who);
            if !matches!(who, Subject::Player(_)) {
                action = Action::DestroyThing(thing);
            }
        }
        let who = || subject.unwrap_or_else(|| self.who());
        self.is_refused(self.case(action), self.at, who) || self.is_shot_by_firework(who)
    }

    fn is_asked(&self, action: Action) -> bool {
        let at = soulkit::pos::BlockBox::new(self.at, self.at);
        refuse::is_asked(self.protects, self.hit.world, action, at)
    }

    fn is_firework(&self) -> bool {
        let kind = self.ctx.entity(self.hit.direct).kind();
        let catalog = self.protects.kept().catalog();
        kind.is_ok_and(|kind| catalog.is_firework(kind.raw()))
    }

    fn is_shot_by_firework(&self, who: impl FnOnce() -> Subject) -> bool {
        self.is_firework() && self.is_refused(self.case(Action::HurtByFirework), self.at, who)
    }

    /// Who hurts something that is no player.
    fn who(&self) -> Subject {
        let Hit {
            world,
            attacker,
            direct,
            ..
        } = self.hit;
        if self.is_online(attacker) {
            return Subject::Player(attacker.to_u128());
        }
        if let Some(past) = self.past {
            return past.subject;
        }
        let being = if attacker.is_nil() { direct } else { attacker };
        behind::being(self.protects, self.ctx, world, being)
    }

    fn is_player_hurt(&self) -> bool {
        let Some(player) = self.player() else {
            let Some(mob) = self.mob() else {
                return false;
            };
            // Whoever is hurt counts: a safe place can be safe for some people only.
            let victim = || Subject::Player(self.being.id);
            let case = Case::new(Action::MobHurtsPlayer, What::Being(mob));
            return self.is_refused(case, self.at, victim);
        };
        self.is_hurt_by(player)
    }

    /// Whether this player may not hurt or push the one it is about.
    fn is_hurt_by(&self, player: u128) -> bool {
        if player == self.being.id {
            return false;
        }
        let who = || Subject::Player(player);
        let is_blown_up = self.past.is_some_and(|past| !is_wind(past.blast)) && !self.is_firework();
        let action = if is_blown_up {
            Action::BlowUpPlayer
        } else {
            Action::HurtPlayer
        };
        if self.is_refused(self.case(action), self.at, who) {
            return true;
        }
        let from = self.ctx.entity(Uuid::from_u128(player)).location();
        // Whoever has left or is in another world shoots out of no place here.
        let from = from
            .ok()
            .filter(|from| worlds::number(from.world) == worlds::number(self.hit.world));
        from.is_some_and(|from| {
            let from = worlds::block(from.pos);
            self.is_refused(self.case(Action::HurtPlayerFrom), from, who)
        }) || self.is_shot_by_firework(who)
    }

    /// The player who hurts another one: with their own hands, with something they have shot or
    /// lit, or by a tame being. Whom a mob hunts has nothing to do with it.
    fn player(&self) -> Option<u128> {
        let Hit {
            attacker, direct, ..
        } = self.hit;
        if self.is_online(attacker) {
            return Some(attacker.to_u128());
        }
        let master = |being: Uuid| {
            let being = (!being.is_nil()).then_some(being)?;
            behind::master(self.protects, self.ctx, being)
        };
        let lit = || match self.past {
            Some(past) if past.blast != Blast::Creeper && self.mob().is_none() => {
                match past.subject {
                    Subject::Player(player) => Some(player),
                    _ => None,
                }
            }
            _ => None,
        };
        master(attacker).or_else(|| master(direct)).or_else(lit)
    }

    /// The mob that hurts a player.
    fn mob(&self) -> Option<Being> {
        let catalog = self.protects.kept().catalog();
        [self.hit.attacker, self.hit.direct]
            .into_iter()
            .find_map(|id| {
                let number = self.ctx.entity(id).kind().ok()?.raw();
                let mob = Being::new(&catalog, number, id.to_u128());
                mob.harm.is_alive().then_some(Being {
                    kind: Kind::Other,
                    ..mob
                })
            })
    }
}
