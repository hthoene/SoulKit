//! For tests: small rules of another kind than any plugin has, and tables of situations that run
//! with any rules.

mod doors;
mod machines;
mod situations;
mod squares;

pub use doors::Doors;
pub use machines::{MACHINES, NATURE};
pub use situations::{BLOCKS, How, Situation, USING, answers};
pub use squares::{ANNA, BEN, Squares, Why};
