//! Asks a plugin that protects places before something happens on a Soulshale server, and
//! prevents what it refuses. What counts as which action and who is behind it is decided here and
//! in `soulkit-protect`; the plugin says what is permitted.
//!
//! | Module | For |
//! |---|---|
//! | [`protects`] | what the plugin gives and is told |
//! | [`handler`] | the events, one file per topic |
//! | [`handlers`] | where they are registered, and a plugin's own |
//! | [`movement`] | who reaches another block, whether they may, and what holds for them there |
//! | [`wake`] | which handlers rest; from `soulkit-server` |
//! | [`behind`] | who is behind an arrow, burning TNT, a mob |
//! | [`refuse`] | preventing something, and what follows; also for the plugin's own handlers |
//! | [`contract`] | answering other plugins that ask the server whether something may be |
//! | [`players`] | who is online |
//! | [`kept`] | what is kept for the plugin between events |
//!
//! ```no_run
//! use soulkit_protect::Ground;
//! use soulkit_protect_server::handler::{self, Topic};
//! use soulkit_protect_server::{Kept, Protects, Refusal, Wake};
//! use soulkit_server::sdk::prelude::*;
//! use soulkit_server::sdk::{Concurrent, WorldHandle};
//! # use soulkit::pos::{BlockBox, BlockPos};
//! # use soulkit_protect::{Action, Case, Spot};
//! # struct Rules;
//! # impl Ground for Rules {
//! #     type Why = ();
//! #     type Spot<'a> = &'a Self;
//! #     fn spot(&self, _: Action, _: BlockBox) -> Option<&Self> { Some(self) }
//! # }
//! # impl Spot for &Rules {
//! #     type Why = ();
//! #     fn may(&self, _: &Case, _: &[BlockPos]) -> std::result::Result<(), ()> { Err(()) }
//! #     fn sift(&self, _: &Case, _: &[BlockPos], _: impl FnMut(usize)) -> std::result::Result<(), ()> { Err(()) }
//! # }
//!
//! struct Fortress {
//!     rules: Rules,
//!     kept: Kept<Self>,
//!     wake: Wake<Topic>,
//! }
//!
//! impl Protects for Fortress {
//!     type Why = ();
//!     type Ground<'a> = Rules;
//!     type Own = ();
//!
//!     fn kept(&self) -> &Kept<Self> {
//!         &self.kept
//!     }
//!     fn ground<R>(&self, _: WorldHandle, ask: impl FnOnce(&Rules) -> R) -> Option<R> {
//!         Some(ask(&self.rules))
//!     }
//!     fn overrule(&self, _: u128, _: &Refusal<'_, ()>) -> bool {
//!         false
//!     }
//!     fn tell(&self, _: &Ctx<'_>, player: u128, _: &Refusal<'_, ()>) {
//!         // Fails only when the player has left.
//!         let _ = Player::new(Uuid::from_u128(player)).send("Hands off!");
//!     }
//! }
//!
//! impl ConcurrentPlugin for Fortress {
//!     fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
//!         let mut wake = Wake::default();
//!         handler::register(load, &mut wake)?;
//!         Ok(Self { rules: Rules, kept: Kept::default(), wake })
//!     }
//!     fn enable(&self, _: &Ctx<'_>) -> Result<()> {
//!         self.kept.enable()?;
//!         // Here everything is protected all the time.
//!         self.wake.wake(|_| true);
//!         Ok(())
//!     }
//! }
//! ```

#![forbid(unsafe_code)]

pub mod behind;
pub mod contract;
pub mod handler;
pub mod handlers;
pub mod kept;
pub mod movement;
pub mod players;
pub mod protects;
mod recent;
pub mod refuse;

pub use contract::{Answers, Contract};
pub use handlers::{Handlers, Holds};
pub use kept::Kept;
pub use movement::Follows;
pub use protects::{Protects, Refusal, Told};
pub use soulkit_server::wake::{self, Wake};
