//! Whoever typed a command, and what commands and argument types may ask about them.

use std::fmt::{Debug, Formatter};

use super::App;
use super::players::{KnownPlayer, NoPlayer};
use crate::files::Problem;
use crate::pos::BlockPos;

/// Who runs a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sender {
    /// The console.
    Console,
    /// A player by UUID.
    Player(u128),
    /// A command block: its world as a number of this server run, and its place.
    Block(u64, [i32; 3]),
    /// Somebody a command block, a function or the console runs commands as.
    Entity(u128),
}

/// Why a selector stands for nobody that can be told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoSelection {
    /// The sender may not use selectors.
    Denied,
    /// The server cannot read it, for this reason in its own words.
    Unreadable(String),
    /// Only the server knows it, and only while it runs a command that somebody has typed.
    NotHere,
}

/// The sender of a command and the server around them. No answer waits for a file or a world.
///
/// `soulkit-server` implements it for a real server, `soulkit::testing` for tests. Whoever
/// implements it as well has to expect new methods in every version.
pub trait Caller<A: App> {
    /// Who it is.
    fn sender(&self) -> Sender;

    /// Whether somebody typed the line at the console of the server itself, for commands that only
    /// they may use: `== Some(true)`. `Some(false)` for everything else, also for what runs as
    /// [`Sender::Console`]: RCON, scheduled tasks, functions and other plugins. `None` where the
    /// server does not tell.
    fn attended(&self) -> Option<bool> {
        None
    }

    /// Whether the sender has a permission. The console has all.
    fn may(&self, node: &str) -> bool;

    /// The block the sender's feet are in; `None` for senders without a place.
    fn position(&self) -> Option<BlockPos>;

    /// Where a player looks; `None` for all others.
    fn view(&self) -> Option<View>;

    /// The id of the world the sender is in; `None` for the console.
    fn world(&self) -> Option<String>;

    /// The loaded worlds.
    fn worlds(&self) -> Vec<WorldName>;

    /// Everybody in the game.
    fn players(&self) -> Vec<OnlinePlayer>;

    /// The player in the game with this name, in any case.
    fn player(&self, name: &str) -> Option<OnlinePlayer> {
        let mut players = self.players().into_iter();
        players.find(|player| player.name.eq_ignore_ascii_case(name))
    }

    /// The players in the game that one selector such as `@a[distance=..5]` stands for, seen from
    /// where the command runs and with the rights of the sender for selectors. Nobody is an empty
    /// list. Players who are hidden from the sender are in it, so a command that keeps them secret
    /// leaves them out. Only the types of arguments and the command itself can ask, not a job of
    /// [`Outcome::Later`](super::run::Outcome::Later).
    fn select(&self, _selector: &str) -> Result<Vec<OnlinePlayer>, NoSelection> {
        Err(NoSelection::NotHere)
    }

    /// A player by name who need not be in the game. Asks the server and, if it has never seen the
    /// player, Mojang's service, so only for [`Outcome::Later`](super::run::Outcome::Later).
    fn find_player(&self, name: &str) -> Result<KnownPlayer, NoPlayer> {
        let player = self.player(name).ok_or(NoPlayer::Unknown)?;
        Ok(player.into())
    }

    /// The name of a player who need not be in the game, if the server knows it. Does not wait.
    fn player_name(&self, id: u128) -> Option<String> {
        let mut players = self.players().into_iter();
        players
            .find(|player| player.id == id)
            .map(|player| player.name)
    }

    /// What the plugin's commands may use: the same for all of one typed line.
    fn own(&self) -> &A::Own;

    /// Which build of the plugin runs where.
    fn about(&self) -> About;

    /// Reads the texts an admin has changed again and answers with what is wrong. Touches files,
    /// so only for [`Outcome::Later`](super::run::Outcome::Later).
    fn reload_texts(&self) -> Vec<Problem>;

    /// Tells other plugins what is about to happen, as an event with this name and data, and
    /// answers whether one of them refuses it. Belongs behind all checks of the command and before
    /// its change, with no lock held: whoever hears it can call the plugin. Where nobody can be
    /// asked, nobody refuses.
    fn is_refused(&self, _event: &str, _data: &[u8]) -> bool {
        false
    }
}

/// A sender for whom something else counts as what the plugin's commands may use, such as the
/// state of another moment.
///
/// ```
/// use soulkit::command::caller::{Caller, WithOwn};
/// # use soulkit::command::App;
/// # use soulkit::testing::Somebody;
/// # struct Zoo;
/// # impl App for Zoo { type Own = u32; type Effect = (); }
///
/// let anna = Somebody::<Zoo>::player(1);
/// let later = WithOwn { caller: &anna, own: 2 };
/// assert_eq!((later.own(), later.sender()), (&2, anna.sender()));
/// ```
pub struct WithOwn<'a, A: App> {
    /// The sender.
    pub caller: &'a dyn Caller<A>,
    /// What the plugin's commands may use.
    pub own: A::Own,
}

impl<A: App> Debug for WithOwn<'_, A> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WithOwn")
            .field("sender", &self.caller.sender())
            .finish_non_exhaustive()
    }
}

impl<A: App> Caller<A> for WithOwn<'_, A> {
    fn sender(&self) -> Sender {
        self.caller.sender()
    }

    fn attended(&self) -> Option<bool> {
        self.caller.attended()
    }

    fn may(&self, node: &str) -> bool {
        self.caller.may(node)
    }

    fn position(&self) -> Option<BlockPos> {
        self.caller.position()
    }

    fn view(&self) -> Option<View> {
        self.caller.view()
    }

    fn world(&self) -> Option<String> {
        self.caller.world()
    }

    fn worlds(&self) -> Vec<WorldName> {
        self.caller.worlds()
    }

    fn players(&self) -> Vec<OnlinePlayer> {
        self.caller.players()
    }

    fn player(&self, name: &str) -> Option<OnlinePlayer> {
        self.caller.player(name)
    }

    fn select(&self, selector: &str) -> Result<Vec<OnlinePlayer>, NoSelection> {
        self.caller.select(selector)
    }

    fn find_player(&self, name: &str) -> Result<KnownPlayer, NoPlayer> {
        self.caller.find_player(name)
    }

    fn player_name(&self, id: u128) -> Option<String> {
        self.caller.player_name(id)
    }

    fn own(&self) -> &A::Own {
        &self.own
    }

    fn about(&self) -> About {
        self.caller.about()
    }

    fn reload_texts(&self) -> Vec<Problem> {
        self.caller.reload_texts()
    }

    fn is_refused(&self, event: &str, data: &[u8]) -> bool {
        self.caller.is_refused(event, data)
    }
}

/// Where a player looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Degrees around the vertical axis: 0 south, 90 west.
    pub yaw: f32,
    /// Degrees from the horizon: -90 up, 90 down.
    pub pitch: f32,
}

impl View {
    /// The direction as a vector of length 1.
    pub fn vector(self) -> [f64; 3] {
        let (yaw, pitch) = (
            f64::from(self.yaw).to_radians(),
            f64::from(self.pitch).to_radians(),
        );
        [
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        ]
    }
}

/// The names of a world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldName {
    /// The id of its dimension, such as `minecraft:overworld`.
    pub id: String,
    /// The name of its folder, or the path to it where a server gives that.
    pub folder: String,
}

impl WorldName {
    /// What servers call the world, from all worlds: by its folder, or by the last part of its id
    /// if it lies among the dimensions of the default world. Those that belong to the default
    /// world itself get the usual endings. An id has no capital letters, so names from one have
    /// none either. Two worlds can have the same name.
    ///
    /// ```
    /// use soulkit::command::caller::WorldName;
    ///
    /// let world = |id: &str, folder: &str| WorldName { id: id.into(), folder: folder.into() };
    /// let all = [world("minecraft:overworld", "world")];
    /// let name = |id, folder| world(id, folder).usual(&all);
    /// assert_eq!(name("minecraft:overworld", "world"), "world");
    /// assert_eq!(name("minecraft:the_nether", "world"), "world_nether");
    /// assert_eq!(name("minecraft:the_end", "world"), "world_the_end");
    /// assert_eq!(name("minecraft:plots", "Plots"), "Plots");
    /// assert_eq!(name("minecraft:plots", "world/dimensions/minecraft/plots"), "plots");
    /// assert_eq!(name("sky:islands", "world/dimensions/sky/islands"), "world_sky_islands");
    /// ```
    pub fn usual(&self, all: &[Self]) -> String {
        let (space, path) = self.id.split_once(':').unwrap_or(("minecraft", &self.id));
        let own = |default: &str| match (space, path) {
            ("minecraft", "overworld") => default.to_owned(),
            ("minecraft", "the_nether") => format!("{default}_nether"),
            ("minecraft", "the_end") => format!("{default}_the_end"),
            _ => format!("{default}_{space}_{}", path.replace('/', "_")),
        };
        // Windows separates with the other one.
        let folder = self.folder.replace('\\', "/");
        if let Some(default) = folder.strip_suffix(&format!("/dimensions/{space}/{path}")) {
            // Only a world beside the default one has such a folder and an id of the game's.
            return if space == "minecraft" {
                path.to_owned()
            } else {
                own(default)
            };
        }
        let mut all = all.iter();
        let default = all.find(|world| world.id == "minecraft:overworld");
        if default.is_some_and(|default| default.folder == self.folder) {
            own(&self.folder)
        } else {
            self.folder.clone()
        }
    }

    /// The world with this id, with or without `minecraft:`, or else with this usual name; for
    /// that upper and lower case do not matter.
    pub fn find<'a>(all: &'a [Self], name: &str) -> Option<&'a Self> {
        let has_id =
            |world: &&Self| world.id == name || world.id.strip_prefix("minecraft:") == Some(name);
        let has_name = |world: &&Self| world.usual(all).eq_ignore_ascii_case(name);
        all.iter()
            .find(has_id)
            .or_else(|| all.iter().find(has_name))
    }
}

/// A player in the game.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct OnlinePlayer {
    /// The UUID.
    pub id: u128,
    /// The name.
    pub name: String,
}

impl From<OnlinePlayer> for KnownPlayer {
    fn from(player: OnlinePlayer) -> Self {
        Self {
            id: player.id,
            name: Some(player.name),
        }
    }
}

/// Which build of a plugin runs on which server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    /// The plugin's version.
    pub version: String,
    /// The build's format: native or WASM.
    pub format: &'static str,
    /// Name and version of the server.
    pub server: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_points_where_the_player_looks() {
        let rounded = |yaw, pitch| View { yaw, pitch }.vector().map(|n| n.round() + 0.0);
        assert_eq!(rounded(0.0, 0.0), [0.0, 0.0, 1.0]);
        assert_eq!(rounded(90.0, 0.0), [-1.0, 0.0, 0.0]);
        assert_eq!(rounded(45.0, -90.0), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn worlds_have_the_names_servers_know() {
        let world = |id: &str, folder: &str| WorldName {
            id: id.to_owned(),
            folder: folder.to_owned(),
        };
        let all = [
            ("minecraft:overworld", "main", "main"),
            ("minecraft:the_nether", "main", "main_nether"),
            ("minecraft:the_end", "main", "main_the_end"),
            ("minecraft:caves", "main", "main_minecraft_caves"),
            (
                "minecraft:extra",
                "main/dimensions/minecraft/extra",
                "extra",
            ),
            (
                "minecraft:plots",
                r"main\dimensions\minecraft\plots",
                "plots",
            ),
            ("minecraft:old", "Old", "Old"),
            ("minecraft:a/b", "main/dimensions/minecraft/a/b", "a/b"),
            ("sky:a/b", "main/dimensions/sky/a/b", "main_sky_a_b"),
            ("minecraft:beyond", "elsewhere/beyond", "elsewhere/beyond"),
        ];
        let worlds = all.map(|(id, folder, _)| world(id, folder));
        assert_eq!(
            worlds.each_ref().map(|world| world.usual(&worlds)),
            all.map(|(.., name)| name)
        );

        let find = |name| WorldName::find(&worlds, name).map(|world| &*world.id);
        assert_eq!(find("the_nether"), Some("minecraft:the_nether"));
        assert_eq!(find("Main_Nether"), Some("minecraft:the_nether"));
        assert_eq!(find("Extra"), Some("minecraft:extra"));
        assert_eq!(find("sky:a/b"), Some("sky:a/b"));
        assert_eq!(find("nowhere"), None);
    }
}
