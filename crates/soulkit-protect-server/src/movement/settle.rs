//! What follows once somebody has reached another block.

use soulkit_protect::effect::Wants;
use soulkit_server::sdk::scheduler::{every, run_on};
use soulkit_server::sdk::{Ctx, Owner, Result, Uuid, error};
use soulkit_server::trouble;

use super::notes::Notes;
use super::stage::OnServer;
use super::{Cause, Follows, Place, Step, Way, riding};
use crate::players::Online;
use crate::protects::Protects;

/// Ticks between two looks at who is healed or fed, or gets something of the plugin's own.
const SECOND: u64 = 20;

type OnlineOf<F> =
    Online<<<F as Follows>::Plugin as Protects>::Why, <<F as Follows>::Plugin as Protects>::Own>;

/// The player has taken this step.
#[inline]
pub(super) fn settle<F: Follows>(follows: &F, ctx: &Ctx<'_>, player: u128, mut step: Step) {
    if !follows.walks().is_followed() {
        return;
    }
    let Some(online) = follows.kept().players.get(player) else {
        return;
    };
    let to = step.to;
    // Where they were seen last counts: in between nobody may have followed them.
    step.from = online.walk.reach(Some(to)).or(step.from);
    let is_same = step.way != Way::Respawn
        && step.from.is_some_and(|from| {
            from == to || from.is_beside(&to) && follows.is_same(to.world, from.block, to.block)
        });
    if !is_same {
        cross(follows, ctx, player, &online, &step);
    }
}

fn cross<F: Follows>(follows: &F, ctx: &Ctx<'_>, player: u128, online: &OnlineOf<F>, step: &Step) {
    follows.crossed(ctx, player, step);
    if step.way == Way::Respawn {
        online.walk.effects.restart();
    }
    if step.way == Way::Respawn || step.from.is_none_or(|from| !from.is_beside(&step.to)) {
        // It ends with the being that has died or left its world.
        online.walk.set_clock(None);
    }
    refresh(follows, ctx, player, online, step.to);
}

/// Applies what holds for the player at this place.
fn refresh<F: Follows>(follows: &F, ctx: &Ctx<'_>, player: u128, online: &OnlineOf<F>, at: Place) {
    let wants = follows.wants(player, at);
    let effects = &online.walk.effects;
    effects.apply(&wants, &OnServer::new(follows, ctx, player));
    follows.stays(ctx, player, Some(at));
    let has_seconds = effects.has_steps() || follows.has_seconds(player);
    if has_seconds == online.walk.has_clock() {
        return;
    }
    if !has_seconds {
        online.walk.set_clock(None);
        return;
    }
    let of = follows.clone();
    let owner = Owner::of_entity(Uuid::from_u128(player));
    let clock = every(owner, SECOND, SECOND, move |ctx| {
        if let Some(online) = of.kept().players.get(player) {
            online.walk.effects.second(&OnServer::new(&of, ctx, player));
            if let Some(at) = online.walk.place().filter(|_| of.has_seconds(player)) {
                of.second(ctx, player, at);
            }
        }
        Ok(())
    });
    match clock {
        Ok(clock) => online.walk.set_clock(Some(clock)),
        Err(error) => {
            trouble::note("doing something every second", &error);
            error!("nothing happens every second for a player: {error}");
        }
    }
}

/// The same as soon as the player has arrived where they are about to be.
pub(super) fn settle_soon<F: Follows>(follows: &F, player: u128, way: Way) -> Result<()> {
    if !follows.walks().is_followed() {
        return Ok(());
    }
    let follows = follows.clone();
    run_on(Owner::of_entity(Uuid::from_u128(player)), 0, move |ctx| {
        // Whoever has left meanwhile is nowhere.
        if let Ok(at) = riding::location(ctx, Uuid::from_u128(player)) {
            let step = Step {
                from: None,
                to: Place::of(&at),
                way,
            };
            settle(&follows, ctx, player, step);
        }
        Ok(())
    })?;
    Ok(())
}

/// Looks at everybody online, because something else holds somewhere: whoever stands still gets
/// it, too, without a word. `is_followed` says whether anything can hold anywhere; if not,
/// everything is taken back and nobody is followed any more.
///
/// Several calls at once lead to one look. Belongs behind each change of what
/// [`Follows::wants`] answers.
pub fn look<F: Follows>(follows: &F, is_followed: bool) {
    let walks = follows.walks();
    let was_followed = walks.is_followed();
    walks.follow(is_followed);
    if !is_followed && !was_followed || !walks.begin_look() {
        return;
    }
    let of = follows.clone();
    let started = run_on(Owner::Global, 0, move |_| {
        of.walks().end_look();
        for player in of.kept().players.all() {
            look_at_soon(&of, player)?;
        }
        Ok(())
    });
    if let Err(error) = started {
        walks.end_look();
        trouble::note("telling players what changed around them", &error);
        error!("players do not get what changed around them: {error}");
    }
}

/// Looks afresh what holds around one player. If they are at another place than before,
/// [`Follows::crossed`] hears of it: a plugin that has moved a player itself calls this once they
/// are there, since WASM builds do not hear of what they do.
pub fn look_at<F: Follows>(follows: &F, player: u128) {
    if let Err(error) = look_at_soon(follows, player) {
        trouble::note("telling players what changed around them", &error);
        error!("a player does not get what changed around them: {error}");
    }
}

/// Looks at a player who has joined or stands somewhere already.
pub(super) fn look_at_soon<F: Follows>(follows: &F, player: u128) -> Result<()> {
    let is_noted = follows.walks().notes().waits_for(player);
    let follows = follows.clone();
    if !is_noted && !follows.walks().is_followed() {
        let Some(online) = follows.kept().players.get(player) else {
            return Ok(());
        };
        // Whoever was followed can have effects of the plugin's own.
        let was_at = online.walk.reach(None);
        if was_at.is_none() && !online.walk.effects.has_any() {
            return Ok(());
        }
    }
    run_on(Owner::of_entity(Uuid::from_u128(player)), 0, move |ctx| {
        let Some(online) = follows.kept().players.get(player) else {
            return Ok(());
        };
        let Ok(at) = riding::location(ctx, Uuid::from_u128(player)) else {
            return Ok(());
        };
        let at = Place::of(&at);
        let is_followed = follows.walks().is_followed();
        let from = online.walk.reach(is_followed.then_some(at));
        OnServer::new(&follows, ctx, player).resume(&online.walk.effects);
        let is_same = |from: Place| {
            from == at || from.is_beside(&at) && follows.is_same(at.world, from.block, at.block)
        };
        if is_followed && from.is_some_and(|from| !is_same(from)) {
            // They have just got here, and nobody would tell any more.
            let way = Way::Teleport(Cause::Other);
            cross(&follows, ctx, player, &online, &Step { from, to: at, way });
        } else {
            refresh(&follows, ctx, player, &online, at);
        }
        Ok(())
    })?;
    Ok(())
}

/// The player leaves: gives back what they had, before the server saves them.
pub(super) fn leave<F: Follows>(follows: &F, ctx: &Ctx<'_>, player: u128) {
    give_back(follows, ctx, player);
    Notes::saved_soon(follows.walks(), player);
}

/// Gives a player back what they had.
pub(super) fn give_back<F: Follows>(follows: &F, ctx: &Ctx<'_>, player: u128) {
    let Some(online) = follows.kept().players.get(player) else {
        return;
    };
    let stage = OnServer::new(follows, ctx, player);
    stage.resume(&online.walk.effects);
    online.walk.effects.apply(&Wants::default(), &stage);
    follows.stays(ctx, player, None);
    online.walk.set_clock(None);
}
