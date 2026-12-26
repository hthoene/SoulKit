//! What the server knows about whoever typed a command.
//!
//! [`Kit`](crate::Kit) asks it for most plugins. A plugin that runs its commands itself implements
//! [`Caller`](soulkit::command::Caller) with it:
//!
//! ```no_run
//! use soulkit::command::Sender;
//! use soulkit_server::Who;
//! use soulkit_server::sdk::prelude::Ctx;
//!
//! fn is_high_up(sender: Sender, ctx: &Ctx<'_>) -> bool {
//!     let who = Who::new(sender, Some(ctx));
//!     who.may("zoo.fly") && who.position().is_some_and(|at| at.y > 200)
//! }
//! ```

use soulkit::command::caller::{About, NoSelection, View};
use soulkit::command::players::{KnownPlayer, NoPlayer};
use soulkit::command::{OnlinePlayer, Sender};
use soulkit::pos::BlockPos;
use soulkit::report::AboutServer;
use soulshale_plugin::abi::players::profile_flag;
use soulshale_plugin::{
    Ctx, ErrorCode, Location, OfflinePlayer, Player, Uuid, World, WorldHandle, plugins, server,
};

use crate::register::Source;
use crate::{target, worlds};

/// Whoever typed a command, and where they are asked about.
#[derive(Clone, Debug)]
pub struct Who<'a> {
    source: Source,
    ctx: Option<&'a Ctx<'a>>,
}

impl<'a> Who<'a> {
    /// A sender, and the context of the callback if there is one: on the owner of a player it
    /// knows where they are now.
    pub fn new(source: impl Into<Source>, ctx: Option<&'a Ctx<'a>>) -> Self {
        Self {
            source: source.into(),
            ctx,
        }
    }

    /// The sender with what the server told about the line.
    pub const fn source(&self) -> &Source {
        &self.source
    }

    /// Who it is.
    pub const fn sender(&self) -> Sender {
        self.source.sender
    }

    /// The context of the callback.
    pub const fn ctx(&self) -> Option<&'a Ctx<'a>> {
        self.ctx
    }

    /// The player; `None` for all others.
    pub const fn player(&self) -> Option<Player> {
        match self.source.sender {
            Sender::Player(uuid) => Some(Player::new(Uuid::from_u128(uuid))),
            _ => None,
        }
    }

    /// Whether they have a permission. The console may do everything, and so may command blocks
    /// and entities, which a plugin has to allow first.
    pub fn may(&self, node: &str) -> bool {
        self.player()
            .is_none_or(|player| player.has_permission(node).unwrap_or(false))
    }

    /// Where a player is and looks. On their owner that is now, elsewhere what their world told
    /// at the end of its last tick, which is nothing right after they have joined.
    pub fn location(&self) -> Option<Location> {
        let player = self.player()?;
        let exact = self
            .ctx
            .map(|ctx| ctx.player(player.uuid()).entity().location());
        if let Some(Ok(at)) = exact {
            return Some(at);
        }
        let at = player.position().ok()?;
        Some(Location {
            world: at.world,
            pos: at.pos,
            yaw: at.yaw,
            pitch: at.pitch,
        })
    }

    /// The players in the game that one selector stands for, as
    /// [`Caller::select`](soulkit::command::Caller::select) says.
    pub fn select(&self, selector: &str) -> Result<Vec<OnlinePlayer>, NoSelection> {
        let ctx = self.ctx.ok_or(NoSelection::NotHere)?;
        let found = ctx
            .select_players(selector)
            .map_err(|why| match why.code() {
                ErrorCode::Denied => NoSelection::Denied,
                ErrorCode::WrongPhase | ErrorCode::Unsupported => NoSelection::NotHere,
                _ => NoSelection::Unreadable(
                    why.message().map_or_else(|| why.to_string(), str::to_owned),
                ),
            })?;
        let players = found.into_iter().map(Player::new);
        Ok(players.filter_map(named).collect())
    }

    fn place(&self) -> Option<(WorldHandle, BlockPos)> {
        match self.source.sender {
            Sender::Player(_) => self.location().map(|at| (at.world, worlds::block(at.pos))),
            _ => self.source.place,
        }
    }

    /// The block their feet are in; `None` without a place.
    pub fn position(&self) -> Option<BlockPos> {
        self.place().map(|(_, at)| at)
    }

    /// Where a player looks; `None` for all others.
    pub fn view(&self) -> Option<View> {
        let at = self.location()?;
        Some(View {
            yaw: at.yaw,
            pitch: at.pitch,
        })
    }

    /// The id of the world they are in; `None` for the console.
    pub fn world(&self) -> Option<String> {
        let (world, _) = self.place()?;
        worlds::name(World(world)).map(|world| world.id)
    }
}

/// Everybody in the game.
pub fn online() -> Vec<OnlinePlayer> {
    let players = Player::online().unwrap_or_default();
    players.into_iter().filter_map(named).collect()
}

/// The player in the game with this name, in any case.
pub fn find(name: &str) -> Option<OnlinePlayer> {
    Player::find(name).ok().and_then(named)
}

/// A player by name who need not be in the game: first whom the server knows, then Mojang's
/// service. That is waited for, so only off the tick.
pub fn known(name: &str) -> Result<KnownPlayer, NoPlayer> {
    if let Some(player) = find(name) {
        return Ok(player.into());
    }
    if let Ok((player, name)) = OfflinePlayer::find(name) {
        return Ok(KnownPlayer {
            id: player.uuid.to_u128(),
            name: Some(name).filter(|name| !name.is_empty()),
        });
    }
    match OfflinePlayer::lookup(name, 0) {
        Ok(profile) => from_profile(&profile).ok_or(NoPlayer::Unknown),
        Err(error) => Err(match error.code() {
            ErrorCode::NotFound | ErrorCode::InvalidArgument => NoPlayer::Unknown,
            _ => NoPlayer::NoAnswer,
        }),
    }
}

/// The name of a player who need not be in the game, if the server knows it. Does not wait.
pub fn name(player: u128) -> Option<String> {
    let uuid = Uuid::from_u128(player);
    let online = Player::new(uuid).name().ok();
    online.or_else(|| {
        let profile = OfflinePlayer::of(uuid).profile(profile_flag::CACHED).ok()?;
        from_profile(&profile)?.name
    })
}

/// Reads a profile, which is a JSON object.
fn from_profile(profile: &str) -> Option<KnownPlayer> {
    let profile: serde_json::Value = serde_json::from_str(profile).ok()?;
    let id = profile.get("id")?.as_str()?.replace('-', "");
    let name = profile.get("name").and_then(|name| name.as_str());
    Some(KnownPlayer {
        id: u128::from_str_radix(&id, 16).ok()?,
        name: name.filter(|name| !name.is_empty()).map(str::to_owned),
    })
}

fn named(player: Player) -> Option<OnlinePlayer> {
    Some(OnlinePlayer {
        id: player.uuid().to_u128(),
        name: player.name().ok()?,
    })
}

/// Which build of the plugin with this id runs where.
pub fn about(plugin: &str) -> About {
    let mut plugins = plugins().unwrap_or_default().into_iter();
    let version = plugins.find(|(id, _)| id == plugin);
    let server = server::version().map(|server| {
        format!(
            "{} {} for Minecraft {}",
            server.software, server.software_version, server.game
        )
    });
    About {
        version: version.map_or_else(String::new, |(_, version)| version),
        format: target::FORMAT,
        server: server.unwrap_or_default(),
    }
}

/// The server and its plugins, for a [report](soulkit::report).
pub fn about_server() -> AboutServer {
    AboutServer {
        system: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        plugins: plugins().unwrap_or_default(),
        players: Player::online().map_or(0, |players| players.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_names_id_and_player() {
        let kim = r#"{"id":"00000000-0000-0000-0000-00000000000a","name":"Kim","properties":[]}"#;
        let kim = from_profile(kim).unwrap();
        assert_eq!((kim.id, kim.name.as_deref()), (10, Some("Kim")));
        let nameless = r#"{"id":"0000000000000000000000000000000a","name":""}"#;
        assert_eq!(from_profile(nameless).unwrap().name, None);
        assert_eq!((from_profile("{"), from_profile("{}")), (None, None));
    }
}
