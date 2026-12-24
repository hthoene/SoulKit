//! Effects on a player of the server, and the event in which plugins talk about them.

use soulkit_protect::effect::{Effects, GameMode, Note, Stage, Time, Weather, Word};
use soulkit_server::sdk::scheduler::{run_async, run_on};
use soulkit_server::sdk::{Ctx, Owner, PlayerMut, Uuid, debug, error};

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

/// Another plugin says something. Answers whether it is taken.
pub(super) fn hear<F: Follows>(follows: &F, ctx: &Ctx<'_>, data: &[u8]) -> bool {
    let Some((player, word)) = read(data) else {
        debug!("another plugin says something about effects that is unknown here");
        return false;
    };
    let Some(online) = follows.kept().players.get(player) else {
        return false;
    };
    let stage = OnServer::new(follows, ctx, player);
    stage.resume(&online.walk.effects);
    online.walk.effects.hear(word, &stage)
}

fn write(player: u128, word: Word) -> String {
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

    /// Goes on with a note from before a crash, if one waits for this player.
    pub(super) fn resume(&self, effects: &Effects) {
        let (walks, player) = (self.follows.walks(), self.uuid.to_u128());
        if let Some(note) = walks.notes().take(player)
            && !effects.resume(note, self)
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
        let text = write(self.uuid.to_u128(), word);
        let event = self.follows.walks().event();
        self.ctx.fire(event, text.as_bytes()).unwrap_or(false)
    }

    fn note(&self, note: Note) {
        let (of, uuid) = (self.follows.clone(), self.uuid);
        let player = uuid.to_u128();
        of.walks().notes().put(player, note);
        if note.is_over {
            Notes::over_soon(of.walks(), player);
            return;
        }
        let written = run_async(move || {
            of.walks().notes().write(player);
            // Whoever has left meanwhile has got everything back already.
            let _ = run_on(Owner::of_entity(uuid), 0, move |ctx| {
                if let Some(online) = of.kept().players.get(player) {
                    online.walk.effects.noted(&OnServer::new(&of, ctx, player));
                    // A new game mode takes some of the plugin's own effects away.
                    if let Some(at) = online.walk.place() {
                        of.stays(ctx, player, Some(at));
                    }
                }
                Ok(())
            });
        });
        if let Err(error) = written {
            error!("the game mode of {} stays: {error}", self.name());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugins_understand_each_other() {
        let words = [
            Word::ModeBegins,
            Word::ModeEnds(Some(GameMode::Adventure)),
            Word::TimeEnds,
        ];
        for word in words {
            assert_eq!(read(write(7, word).as_bytes()), Some((7, word)));
        }
        assert_eq!(read(b"7 flies"), None);
        assert_eq!(read(&[0xff]), None);
    }
}
