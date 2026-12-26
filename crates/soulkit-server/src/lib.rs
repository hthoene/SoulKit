//! Connects a plugin built with `soulkit` to a Soulshale server, the same way for the native
//! build and for WASM.
//!
//! | Module | For |
//! |---|---|
//! | [`kit`] | a plugin's commands, texts and data tied together: all that most plugins need |
//! | [`register`] | names, permissions and suggestions alone, for a plugin that runs its commands itself |
//! | [`texts`] | messages as the server takes them, and the texts an admin has changed |
//! | [`background`] | a stream of jobs off the tick, urgent ones first |
//! | [`api`] | functions for other plugins, their orders, and what they add |
//! | [`panel`] | settings and objects as pages, for a panel in the browser and for programs |
//! | [`clock`] | the date and the time of day where the server is |
//! | [`grants`] | what the WASM build may only with a grant of the admin |
//! | [`permission_sets`] | one permission that brings a player many others |
//! | [`data`] | data of the whole plugin, in memory and as one file |
//! | [`soon`] | saving once for many changes |
//! | [`normal`] | the game mode somebody has normally, and whether they can fly |
//! | [`players`] | data for each player, in memory and as files |
//! | [`price`] | players pay with items or money, and get back what comes to nothing |
//! | [`travel`] | taking players somewhere without a tick that waits for a chunk |
//! | [`trouble`] | what went wrong last, for a report |
//! | [`wake`] | handlers that rest while nobody needs them |
//! | [`who`] | what the server knows about whoever typed a command |
//! | [`worlds`] | worlds and positions between the SDK and `soulkit` |
//! | [`target`] | the difference between native and WASM |
//!
//! It hands the SDK on as [`sdk`], so that a plugin names one version only: that of SoulKit.
//!
//! ```no_run
//! use soulkit::command::{App, Command, Commands};
//! use soulkit::message::Message;
//! use soulkit_server::sdk::{self, prelude::*};
//! use soulkit_server::{Act, Kit};
//!
//! struct Hello;
//!
//! impl App for Hello {
//!     type Own = ();
//!     type Effect = Act;
//! }
//!
//! const HELLO: soulkit::command::Command<Hello> =
//!     soulkit::command::Command::new(&["hello"], "hello.use", |_, _| {
//!         Ok(Message::new("hello.answer").into())
//!     })
//!     .text("hello");
//! const COMMANDS: Commands<Hello> = &[&[&HELLO]];
//!
//! struct HelloPlugin;
//!
//! impl Plugin for HelloPlugin {
//!     fn load(load: &mut Load<Self>) -> Result<Self> {
//!         let kit = Kit::new("hello", COMMANDS, |_| ());
//!         kit.load(load)?;
//!         Ok(Self)
//!     }
//! }
//!
//! sdk::export_plugin!(HelloPlugin);
//! # fn main() {}
//! ```

#![forbid(unsafe_code)]

pub mod api;
pub mod background;
pub mod clock;
pub mod data;
pub mod drops;
mod fillers;
pub mod grants;
pub mod kit;
mod locales;
pub mod normal;
pub mod panel;
pub mod permission_sets;
pub mod players;
pub mod price;
pub mod register;
mod rendered;
mod repeats;
pub mod soon;
pub mod target;
pub mod texts;
pub mod travel;
pub mod trouble;
pub mod wake;
pub mod who;
pub mod worlds;

/// The plugin in the README has to compile.
#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
struct Readme;

pub use background::Background;
pub use data::PluginData;
pub use kit::{Act, Ask, Here, Kit, Reply, act};
pub use normal::Normal;
pub use permission_sets::{PermissionSet, PermissionSets};
pub use players::PlayerData;
pub use price::{Paid, Till};
pub use soon::{Soon, Wait};
pub use soulshale_plugin as sdk;
pub use target::by_target;
pub use texts::Texts;
pub use travel::Travel;
pub use wake::Wake;
pub use who::Who;
