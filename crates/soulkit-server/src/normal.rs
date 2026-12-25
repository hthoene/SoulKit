//! The game mode a player has normally, and whether they can fly: for a plugin that says so for a
//! whole world or the whole server.
//!
//! A place of another plugin, such as a region or a plot, may have set its own for as long as the
//! player is there. It keeps that, and the player gets what is set here on leaving. Such plugins
//! are built with `soulkit-protect-server`, which listens to [`EVENT`].

use std::fmt::Display;

use soulkit::game_mode::GameMode;
use soulshale_plugin::{Ctx, Load, Mode, PlayerMut, Result, Uuid};

/// The event in which plugins talk about what they set for a player: the UUID in hexadecimal
/// digits, a space, and what they say. Whoever takes it cancels it.
pub const EVENT: &str = "soulkit:effect";

/// Far more than anybody can fall in a world.
const SOFT: f64 = -100_000.0;

/// Sets what players have normally.
#[derive(Clone, Copy, Debug)]
pub struct Normal(u32);

impl Normal {
    /// Belongs into `load`.
    pub fn new<P: Send + 'static, M: Mode<P>>(load: &mut Load<P, M>) -> Result<Self> {
        load.event_kind(EVENT).map(Self)
    }

    /// Makes this the normal game mode of a player. On their owner. If that ends their flight,
    /// their first landing does not hurt.
    pub fn set_mode(self, ctx: &Ctx<'_>, player: Uuid, mode: GameMode) -> Result<()> {
        if self.is_taken(ctx, player, format_args!("game-mode base {}", mode.name()))? {
            return Ok(());
        }
        let player = ctx.player(player);
        let number = i64::from(mode.number());
        if player.game_mode()? == number {
            return Ok(());
        }
        land_softly(&player, || player.set_game_mode(number))
    }

    /// Says whether a player can normally fly in modes in which not everybody does. On their owner,
    /// and behind [`Self::set_mode`], since a new mode decides anew. If that ends their flight, their
    /// first landing does not hurt.
    pub fn set_flight(self, ctx: &Ctx<'_>, player: Uuid, may: bool) -> Result<()> {
        if self.is_taken(ctx, player, format_args!("flight base {may}"))? {
            return Ok(());
        }
        let player = ctx.player(player);
        let mode = GameMode::of_number(player.game_mode()?);
        let may = may || mode.is_some_and(GameMode::flies);
        if player.may_fly()? == may {
            return Ok(());
        }
        land_softly(&player, || player.set_may_fly(may))
    }

    fn is_taken(self, ctx: &Ctx<'_>, player: Uuid, what: impl Display) -> Result<bool> {
        let text = format!("{:032x} {what}", player.to_u128());
        ctx.fire(self.0, text.as_bytes())
    }
}

/// Does something that may end the flight of a player.
fn land_softly(player: &PlayerMut<'_>, change: impl FnOnce() -> Result<()>) -> Result<()> {
    let was_flying = player.flying()?;
    change()?;
    if was_flying && !player.flying()? {
        player.entity().set_fall_distance(SOFT)?;
    }
    Ok(())
}
