//! The game mode a player has normally, and whether they can fly: for a plugin that says so for a
//! whole world or the whole server.
//!
//! A place of another plugin, such as a region or a plot, may have set its own for as long as the
//! player is there. It keeps that, and the player gets what is set here on leaving. Such plugins
//! are built with `soulkit-protect-server`, which listens to [`EVENT`].

use std::fmt::Display;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use soulkit::game_mode::GameMode;
use soulshale_plugin::event::{EntityDamage, Event as _};
use soulshale_plugin::{Ctx, Key, Load, Mode, Owner, PlayerMut, Priority, Result, Uuid, scheduler};

use crate::Wake;

/// The event in which plugins talk about what they set for a player: the UUID in hexadecimal
/// digits, a space, and what they say. Whoever takes it cancels it.
pub const EVENT: &str = "soulkit:effect";

/// Sets what players have normally. Clones are the same.
#[derive(Clone, Debug)]
pub struct Normal {
    event: u32,
    falling: Arc<Falling>,
}

/// Who has lost their flight in the air and has not landed yet. The handler rests as long as nobody
/// has.
#[derive(Debug, Default)]
struct Falling {
    players: Mutex<Vec<u128>>,
    wake: Mutex<Wake<()>>,
}

impl Normal {
    /// Belongs into `load`.
    pub fn new<P: Send + 'static, M: Mode<P>>(load: &mut Load<P, M>) -> Result<Self> {
        let falling = Arc::new(Falling::default());
        let (known, fall) = (Arc::clone(&falling), Key::of("minecraft:fall")?.raw());
        let landing = load
            .on::<EntityDamage>()
            .priority(Priority::LOW)
            .ignore_cancelled()
            .handle(move |_, _, event| {
                if event.damage_type() == fall && known.has(event.entity().to_u128()) {
                    event.cancel();
                }
                Ok(())
            })?;
        let mut wake = lock(&falling.wake);
        wake.add((), landing);
        wake.rest(|()| false);
        drop(wake);
        Ok(Self {
            event: load.event_kind(EVENT)?,
            falling,
        })
    }

    /// Makes this the normal game mode of a player. On their owner. If that ends their flight,
    /// their first landing does not hurt.
    pub fn set_mode(&self, ctx: &Ctx<'_>, player: Uuid, mode: GameMode) -> Result<()> {
        if self.is_taken(ctx, player, format_args!("game-mode base {}", mode.name()))? {
            return Ok(());
        }
        let player = ctx.player(player);
        let number = i64::from(mode.number());
        if player.game_mode()? == number {
            return Ok(());
        }
        self.land_softly(ctx, &player, || player.set_game_mode(number))
    }

    /// Says whether a player can normally fly in modes in which not everybody does. On their owner,
    /// and behind [`Self::set_mode`], since a new mode decides anew. If that ends their flight, their
    /// first landing does not hurt.
    pub fn set_flight(&self, ctx: &Ctx<'_>, player: Uuid, may: bool) -> Result<()> {
        if self.is_taken(ctx, player, format_args!("flight base {may}"))? {
            return Ok(());
        }
        let player = ctx.player(player);
        let mode = GameMode::of_number(player.game_mode()?);
        let may = may || mode.is_some_and(GameMode::flies);
        if player.may_fly()? == may {
            return Ok(());
        }
        self.land_softly(ctx, &player, || player.set_may_fly(may))
    }

    fn is_taken(&self, ctx: &Ctx<'_>, player: Uuid, what: impl Display) -> Result<bool> {
        let text = format!("{:032x} {what}", player.to_u128());
        ctx.fire(self.event, text.as_bytes())
    }

    /// Does something that may end the flight of a player.
    fn land_softly(
        &self,
        ctx: &Ctx<'_>,
        player: &PlayerMut<'_>,
        change: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let was_flying = player.flying()?;
        change()?;
        if was_flying && !player.flying()? {
            Fall::begin(&self.falling, player.entity().uuid()).watch(ctx, false)?;
        }
        Ok(())
    }
}

impl Falling {
    fn has(&self, player: u128) -> bool {
        lock(&self.players).contains(&player)
    }
}

/// A fall until it is over, also if the player leaves or dies meanwhile.
struct Fall {
    falling: Arc<Falling>,
    player: Uuid,
}

impl Fall {
    fn begin(falling: &Arc<Falling>, player: Uuid) -> Self {
        let mut players = lock(&falling.players);
        lock(&falling.wake).wake(|()| true);
        players.push(player.to_u128());
        Self {
            falling: Arc::clone(falling),
            player,
        }
    }

    /// Looks once a tick whether they have landed. They stand on the ground a tick before the server
    /// hurts them for it, so it ends only when they stand there for the second time.
    fn watch(self, ctx: &Ctx<'_>, was_down: bool) -> Result<()> {
        let player = ctx.player(self.player);
        let is_down = player.entity().on_ground()?;
        if is_down && was_down || player.may_fly()? {
            return Ok(());
        }
        let owner = Owner::of_entity(self.player);
        scheduler::run_on(owner, 1, move |ctx| self.watch(ctx, is_down))?;
        Ok(())
    }
}

impl Drop for Fall {
    fn drop(&mut self) {
        let mut players = lock(&self.falling.players);
        // They may have begun another one.
        if let Some(at) = players.iter().position(|one| *one == self.player.to_u128()) {
            players.swap_remove(at);
        }
        if players.is_empty() {
            lock(&self.falling.wake).rest(|()| false);
        }
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}
