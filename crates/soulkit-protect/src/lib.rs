//! For plugins that protect places: what is done there, by whom, and the question whether it may
//! be. Everything that can be decided without a server.
//!
//! | Module | For |
//! |---|---|
//! | [`action`] | what can be done |
//! | [`catalog`] | which action a click on a block or being is, and where the other half of a block is |
//! | [`cause`] | who is behind an arrow, burning TNT, a mob |
//! | [`case`] | one thing that is about to happen: action, subject, what it is about |
//! | [`effect`] | what a place does with a player who is there, and how it is taken back |
//! | [`ground`] | what a plugin implements to answer |
//! | [`ask`] | the way from a case and its places to the answer |
//! | [`few`] | a short list without memory of its own, for the places of a question |
//!
//! A plugin implements [`Ground`] for its rules, `soulkit-protect-server` asks them:
//!
//! ```
//! use soulkit::pos::{BlockBox, BlockPos};
//! use soulkit_protect::{Action, Case, Ground, Spot, Subject, What, ask};
//!
//! /// Protects everything below a height from everybody.
//! struct Bedrock(i32);
//!
//! /// Why not: here there is only one reason.
//! #[derive(Clone, Copy, Debug, PartialEq)]
//! struct TooDeep;
//!
//! impl Ground for Bedrock {
//!     type Why = TooDeep;
//!     type Spot<'a> = &'a Self;
//!
//!     fn spot(&self, _: Action, within: BlockBox) -> Option<&Self> {
//!         (within.min().y < self.0).then_some(self)
//!     }
//! }
//!
//! impl Spot for &Bedrock {
//!     type Why = TooDeep;
//!
//!     fn may(&self, _: &Case, places: &[BlockPos]) -> Result<(), TooDeep> {
//!         if places.iter().any(|at| at.y < self.0) { Err(TooDeep) } else { Ok(()) }
//!     }
//!
//!     fn sift(&self, _: &Case, places: &[BlockPos], mut stay: impl FnMut(usize)) -> Result<(), TooDeep> {
//!         let deep = places.iter().enumerate().filter(|(_, at)| at.y < self.0);
//!         deep.for_each(|(index, _)| stay(index));
//!         Ok(())
//!     }
//! }
//!
//! let mut case = Case::new(Action::Break, What::Nothing);
//! let place = BlockPos::new(0, -60, 0);
//! let answer = ask::all(&Bedrock(-50), &mut case, &[place], || Subject::Player(1));
//! assert_eq!(answer, Err(TooDeep));
//! ```

#![forbid(unsafe_code)]

pub mod action;
pub mod ask;
pub mod case;
pub mod catalog;
pub mod cause;
pub mod effect;
pub mod few;
pub mod ground;
#[cfg(feature = "testing")]
pub mod testing;

pub use action::{Action, Blast, Gate, Mob, Origin, Shot, Thing};
pub use case::{Being, BlockState, Case, Subject, What};
pub use catalog::Catalog;
pub use few::Few;
pub use ground::{Ground, Spot};
// The state of a plugin, which it had from here before the library shared it with all.
pub use soulkit::state::{self, Follow, State};
