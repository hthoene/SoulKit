//! Effects on a player of the server, and the event in which plugins talk about them.

use std::sync::Arc;

use soulkit_protect::effect::{Change, Effects, GameMode, Layer, Note, Stage, Time, Weather, Word};
use soulkit_server::sdk::abi::entities::effect_flag;
use soulkit_server::sdk::abi::events::effect_cause;
use soulkit_server::sdk::event::PotionEffectEvent;
use soulkit_server::sdk::nbt::{Compound, Nbt};
use soulkit_server::sdk::scheduler::{run_async, run_on};
use soulkit_server::sdk::{Ctx, Key, Owner, PlayerMut, Uuid, debug, error, raw};
use soulkit_server::trouble;

use super::Follows;
use super::notes::Notes;

/// The event: the UUID of the player in hexadecimal digits, a space, and a [`Word`]. Whoever
/// takes it cancels it.
pub(super) const EVENT: &str = "soulkit:effect";

/// The most food there is.
const FOOD: f64 = 20.0;

/// A player online.
pub(super) struct OnServer<'a, F> {
    follows: &'a F,
    ctx: &'a Ctx<'a>,
    uuid: Uuid,
}

/// Another plugin says something, which somebody else may have taken already. Answers whether it is
/// taken now.
pub(super) fn hear<F: Follows>(follows: &F, ctx: &Ctx<'_>, data: &[u8], is_taken: bool) -> bool {
    let Some((player, word)) = read(data) else {
        debug!("another plugin says something about effects that is unknown here");
        return false;
    };
    // An earlier value is taken once, but everybody has to know whose value counts now.
    if is_taken && !matches!(word, Word::Begins(_)) {
        return false;
    }
    let Some(online) = follows.kept().players.get(player) else {
        return false;
    };
    let stage = OnServer::new(follows, ctx, player);
    stage.resume(&online.walk.effects);
    online.walk.effects.hear(word, &stage)
}

/// A status effect of somebody is about to change. Answers whether that may happen.
pub(super) fn hear_status<F: Follows>(
    follows: &F,
    ctx: &Ctx<'_>,
    event: &PotionEffectEvent<'_>,
) -> bool {
    // Nobody keeps an effect that has run out, or beyond their death.
    if matches!(
        event.cause(),
        effect_cause::DEATH | effect_cause::EXPIRATION
    ) {
        return true;
    }
    let player = event.entity().to_u128();
    let Some(online) = follows.kept().players.get(player) else {
        return true;
    };
    let effects = &online.walk.effects;
    if !effects.has_status() {
        return true;
    }
    let Ok(name) = Key::from_raw(event.effect()).name() else {
        return true;
    };
    let change = if event.has_new() {
        Change::Given(Layer {
            level: u8::try_from(event.new_amplifier()).unwrap_or(u8::MAX),
            ticks: u32::try_from(event.new_duration()).ok(),
            flags: event.new_flags(),
        })
    } else {
        Change::Taken
    };
    effects.hear_status(&name, change, &OnServer::new(follows, ctx, player))
}

/// The layers of a status effect as the server saves it, one within the other.
fn layers(effect: &Compound) -> Vec<Layer> {
    let mut layers = Vec::new();
    let mut next = Some(effect);
    while let Some(layer) = next {
        let number = |name: &str| layer.get(name).and_then(Nbt::as_i64);
        let is_on = |name: &str, otherwise: bool| number(name).map_or(otherwise, |on| on != 0);
        let shows = is_on("show_particles", true);
        let flag = |is_set: bool, bit: u32| if is_set { bit } else { 0 };
        layers.push(Layer {
            // Saved as a signed byte.
            level: u8::try_from(number("amplifier").unwrap_or(0) & 0xFF).unwrap_or(0),
            ticks: u32::try_from(number("duration").unwrap_or(0)).ok(),
            flags: flag(is_on("ambient", false), effect_flag::AMBIENT)
                | flag(!shows, effect_flag::HIDE_PARTICLES)
                | flag(!is_on("show_icon", shows), effect_flag::HIDE_ICON),
        });
        next = layer.get("hidden_effect").and_then(Nbt::as_compound);
    }
    layers
}

fn write(player: u128, word: &Word) -> String {
    format!("{player:032x} {}", word.to_text())
}

fn read(data: &[u8]) -> Option<(u128, Word)> {
    let (player, word) = std::str::from_utf8(data).ok()?.split_once(' ')?;
    Some((u128::from_str_radix(player, 16).ok()?, Word::read(word)?))
}

/// The number the server gives a game mode.
const fn number(mode: GameMode) -> i64 {
    match mode {
        GameMode::Survival => 0,
        GameMode::Creative => 1,
        GameMode::Adventure => 2,
        GameMode::Spectator => 3,
    }
}

impl<'a, F: Follows> OnServer<'a, F> {
    pub(super) fn new(follows: &'a F, ctx: &'a Ctx<'a>, player: u128) -> Self {
        let uuid = Uuid::from_u128(player);
        Self { follows, ctx, uuid }
    }

    fn player(&self) -> PlayerMut<'_> {
        self.ctx.player(self.uuid)
    }

    fn name(&self) -> String {
        let online = self.follows.kept().players.get(self.uuid.to_u128());
        online.map_or_else(String::new, |online| online.name().to_owned())
    }

    /// Goes on with notes from before a crash, if some wait for this player.
    pub(super) fn resume(&self, effects: &Effects) {
        let (walks, player) = (self.follows.walks(), self.uuid.to_u128());
        if let Some(notes) = walks.notes().take(player)
            && !effects.resume(notes, self)
        {
            Notes::saved_soon(walks, player);
        }
    }

    /// What fails here fails because the player is gone, or another plugin does not want it.
    fn tried(&self, what: &str, done: soulkit_server::sdk::Result<()>) {
        if let Err(error) = done {
            debug!("the {what} of {} stays: {error}", self.name());
        }
    }
}

impl<F: Follows> Stage for OnServer<'_, F> {
    fn mode(&self) -> Option<GameMode> {
        let mode = self.player().game_mode().ok()?;
        GameMode::ALL.into_iter().find(|one| number(*one) == mode)
    }

    fn set_mode(&self, mode: GameMode) {
        self.tried("game mode", self.player().set_game_mode(number(mode)));
    }

    fn may_fly(&self) -> Option<bool> {
        self.player().may_fly().ok()
    }

    fn set_may_fly(&self, may: bool) {
        self.tried("flight", self.player().set_may_fly(may));
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "the server stores it as short"
    )]
    fn walk_speed(&self) -> Option<f32> {
        Some(self.player().walk_speed().ok()? as f32)
    }

    fn set_walk_speed(&self, speed: f32) {
        let done = self.player().set_walk_speed(speed.into());
        self.tried("walking speed", done);
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "the server stores it as short"
    )]
    fn fly_speed(&self) -> Option<f32> {
        Some(self.player().fly_speed().ok()? as f32)
    }

    fn set_fly_speed(&self, speed: f32) {
        self.tried("flying speed", self.player().set_fly_speed(speed.into()));
    }

    /// Takes some microseconds, because the server writes down the whole player.
    fn status(&self) -> Option<Vec<(Arc<str>, Vec<Layer>)>> {
        let bytes = raw::entities::nbt_bytes(self.ctx, self.uuid).ok()?;
        let nbt = Compound::from_bytes(&bytes).ok()?;
        let all = nbt.get("active_effects").and_then(Nbt::as_list);
        let all = all.into_iter().flatten().filter_map(|effect| {
            let effect = effect.as_compound()?;
            Some((effect.get("id")?.as_str()?.into(), layers(effect)))
        });
        Some(all.collect())
    }

    fn set_status(&self, name: &str, layers: &[Layer]) {
        let being = self.ctx.entity(self.uuid);
        let set = || {
            let effect = Key::of(name)?;
            being.remove_effect(effect)?;
            // The game puts a stronger one over those that are there.
            for layer in layers.iter().rev() {
                let ticks = layer.ticks.map_or(-1, u32::cast_signed);
                being.add_effect(effect, ticks, layer.level.into(), layer.flags)?;
            }
            Ok(())
        };
        self.tried(name, set());
    }

    fn now(&self) -> u64 {
        self.follows.walks().now()
    }

    fn show_time(&self, time: Option<Time>) {
        let player = self.player();
        self.tried(
            "time",
            match time {
                Some(Time::Fixed(at)) => player.set_time_fixed(at.into()),
                Some(Time::Ahead(by)) => player.set_time(by.into()),
                None => player.set_time(0),
            },
        );
    }

    fn show_weather(&self, weather: Option<Weather>) {
        let weather = match weather {
            None => 0,
            Some(Weather::Clear) => 1,
            Some(Weather::Rain) => 2,
        };
        self.tried("weather", self.player().set_weather(weather));
    }

    fn health(&self) -> Option<(f64, f64)> {
        let player = self.player();
        Some((player.health().ok()?, player.max_health().ok()?))
    }

    fn set_health(&self, health: f64) {
        self.tried("health", self.player().set_health(health));
    }

    #[allow(clippy::cast_precision_loss, reason = "20 at most")]
    fn food(&self) -> Option<(f64, f64)> {
        Some((self.player().food().ok()? as f64, FOOD))
    }

    #[allow(clippy::cast_possible_truncation, reason = "20 at most")]
    fn set_food(&self, food: f64) {
        self.tried("food", self.player().set_food(food as i64));
    }

    fn say(&self, word: Word) -> bool {
        let text = write(self.uuid.to_u128(), &word);
        let event = self.follows.walks().event();
        self.ctx.fire(event, text.as_bytes()).unwrap_or(false)
    }

    fn note(&self, new: Vec<Note>, number: u32) {
        let (of, uuid) = (self.follows.clone(), self.uuid);
        let player = uuid.to_u128();
        let (is_over, waits) = (
            new.iter().any(|note| note.is_over),
            new.iter().any(|note| !note.is_over),
        );
        let walks = of.walks();
        walks.notes().put(player, new, walks.now());
        if is_over {
            Notes::over_soon(walks, player);
        }
        if !waits {
            return;
        }
        let written = run_async(move || {
            of.walks().notes().write(player, of.walks().now());
            // Whoever has left meanwhile has got everything back already.
            let _ = run_on(Owner::of_entity(uuid), 0, move |ctx| {
                if let Some(online) = of.kept().players.get(player) {
                    let stage = OnServer::new(&of, ctx, player);
                    online.walk.effects.noted(number, &stage);
                    // A new game mode takes some of the plugin's own effects away.
                    if let Some(at) = online.walk.place() {
                        of.stays(ctx, player, Some(at));
                    }
                }
                Ok(())
            });
        });
        if let Err(error) = written {
            trouble::note("giving a player what holds around them", &error);
            error!(
                "{} does not get what holds around them: {error}",
                self.name()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use soulkit_protect::effect::{Kind, Value};

    use super::*;

    #[test]
    fn plugins_understand_each_other() {
        let words = [
            Word::Begins(Kind::Flight),
            Word::Ends(Kind::Mode, Some(Value::Mode(GameMode::Adventure))),
            Word::TimeEnds,
        ];
        for word in words {
            assert_eq!(read(write(7, &word).as_bytes()), Some((7, word.clone())));
        }
        assert_eq!(read(b"7 flies"), None);
        assert_eq!(read(&[0xff]), None);
    }
}
