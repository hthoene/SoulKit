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

use soulkit::command::caller::{About, View};
use soulkit::command::{OnlinePlayer, Sender};
use soulkit::pos::BlockPos;
use soulshale_plugin::{Ctx, Location, Player, Uuid, World, WorldHandle, plugins, server};

use crate::register::Source;
use crate::{target, worlds};

/// Whoever typed a command, and where they are asked about.
#[derive(Clone, Copy, Debug)]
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
    pub const fn source(&self) -> Source {
        self.source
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
