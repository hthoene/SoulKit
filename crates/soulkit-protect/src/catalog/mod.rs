//! What blocks, items and beings mean for a protection: which action it is to use them, and where
//! the other half of a block is.
//!
//! | File | For |
//! |---|---|
//! | `blocks` | what reacts to a click, an item or a step |
//! | `held` | what is in a hand |
//! | `beings` | what a click on a being is |
//! | `harm` | what hurting a being is, what explodes, which beings change blocks |
//! | `nature` | what grows, melts and flows by itself, and how far trees reach |
//! | `machines` | hoppers, dispensers and the like, and where they give things |
//! | `dispensed` | what a dispenser does with an item |
//! | `read` | [`Source`]: names, tags and numbers of a server, and [`Catalog::new`] |
//!
//! The lists name blocks, items and beings, or better Minecraft's tags. When the server has
//! started, three bytes per block state and some small tables are made from them, so a handler finds
//! out with one look.
//!
//! ```
//! use soulkit::pos::BlockPos;
//! use soulkit_protect::catalog::{Held, Life, Source};
//! use soulkit_protect::{Action, BlockState, Catalog};
//!
//! /// A server with two blocks and one tag.
//! struct Small;
//!
//! const STATES: [&str; 2] =
//!     ["minecraft:stone", "minecraft:oak_door[facing=north,half=lower,open=false]"];
//!
//! impl Source for Small {
//!     fn states(&self) -> impl Iterator<Item = String> {
//!         STATES.into_iter().map(str::to_owned)
//!     }
//!     fn names(&self, _: &str) -> Vec<String> {
//!         vec!["minecraft:stone".to_owned(), "minecraft:oak_door".to_owned()]
//!     }
//!     fn tag(&self, _: &str, tag: &str) -> Option<Vec<String>> {
//!         (tag == "minecraft:doors").then(|| vec!["minecraft:oak_door".to_owned()])
//!     }
//!     fn key(&self, _: &str) -> Option<u32> {
//!         None
//!     }
//!     fn life(&self, _: &str) -> Life {
//!         Life::Nothing
//!     }
//! }
//!
//! let (catalog, _) = Catalog::new(&Small);
//! let stands = || false;
//! assert_eq!(catalog.clicked(BlockState(0), Held::Nothing, stands), None);
//! assert_eq!(catalog.clicked(BlockState(1), Held::Nothing, stands), Some(Action::Operate));
//! let door = BlockPos::new(3, 64, 3);
//! let both = catalog.halves(BlockState(1), door);
//! assert_eq!(both.as_slice(), [door, BlockPos::new(3, 65, 3)]);
//! ```

mod beings;
mod blocks;
mod dispensed;
mod harm;
mod held;
mod machines;
mod nature;
mod read;

pub use beings::{Kind, Look};
pub use blocks::Halves;
pub use harm::{Harm, Life, is_harmful_effect, is_harmful_potion, shoots};
pub use held::Held;
pub use machines::Machine;
pub use nature::Reach;
pub use read::{Catalog, Source};
