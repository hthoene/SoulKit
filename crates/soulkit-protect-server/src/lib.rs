//! Asks a plugin that protects places before something happens on a Soulshale server, and
//! prevents what it refuses. What counts as which action and who is behind it is decided here and
//! in `soulkit-protect`; the plugin says what is permitted.
//!
//! | Module | For |
//! |---|---|
//! | [`protects`] | what the plugin gives and is told |
//! | [`handler`] | the events, one file per topic |
//!
//! ```no_run
//! use soulkit::pos::BlockPos;
//! use soulkit_protect::{Case, Ground};
//! use soulkit_protect_server::{Protects, handler};
//! use soulkit_server::sdk::prelude::*;
//! use soulkit_server::sdk::{Concurrent, WorldHandle};
//! # use soulkit::pos::BlockBox;
//! # use soulkit_protect::{Action, Spot};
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
//! }
//!
//! impl Protects for Fortress {
//!     type Why = ();
//!     type Ground<'a> = Rules;
//!
//!     fn ground<R>(&self, _: WorldHandle, ask: impl FnOnce(&Rules) -> R) -> Option<R> {
//!         Some(ask(&self.rules))
//!     }
//!     fn overrule(&self, _: u128, _: &Case, _: ()) -> bool {
//!         false
//!     }
//!     fn refused(&self, _: &Ctx<'_>, _: &Case, _: &[BlockPos], _: ()) {}
//! }
//!
//! impl ConcurrentPlugin for Fortress {
//!     fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
//!         handler::register(load)?;
//!         Ok(Self { rules: Rules })
//!     }
//! }
//! ```

#![forbid(unsafe_code)]

pub mod handler;
pub mod protects;

pub use protects::Protects;
