//! What plugins send each other, for both sides: for a plugin that offers something to others, and
//! for the small crate by which others use it.
//!
//! Plugins call functions of each other through the server, with named fields. The SDK does the
//! calling and the format; here is what each such interface needs besides:
//!
//! | | For |
//! |---|---|
//! | [`record!`], [`words!`] | requests, answers and events: each described once, read and written by both sides |
//! | [`Function`], [`Api`] | the functions of a plugin, and calling them |
//! | [`Offer`] | offering them |
//! | [`Refused`], [`Fault`] | a no that belongs to the matter, and all the ways a call can go wrong |
//! | [`Shape`], [`Section`], [`Places`] | areas and blocks |
//! | [`Page`] | long lists in parts |
//! | [`Version`], [`Conflicts`], [`Stored`] | changes that do not overwrite those of others unnoticed, and whether they are [on the disk](versions) |
//! | [`Orders`] | what takes longer than a call |
//! | [`extension`] | adding something to another plugin |
//! | [`tools`] | functions for AI agents and other programs, with a description they can read |
//! | [`panel`] | pages by which people change a plugin in the browser, a draft |
//! | [`Event`] | events, with fields or with lines of `key=value` |
//! | `testing` | the page that describes an interface, with the feature `testing` |
//!
//! The types for positions and UUIDs are those of the SDK, which comes along as [`sdk`]. Worlds are
//! texts, `minecraft:overworld`; [`world_id`] tells that of a loaded one.
//!
//! Nothing here runs by itself, and what a plugin does not use is not in its library.

#![forbid(unsafe_code)]

mod api;
mod events;
pub mod extension;
mod function;
mod offer;
pub mod orders;
mod pages;
pub mod panel;
#[doc(hidden)]
pub mod record;
mod refused;
pub mod section;
mod shape;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
pub mod tools;
mod value;
pub mod versions;

pub use api::Api;
pub use events::{Event, Heard, Lines};
pub use function::{Access, Function};
pub use offer::{Called, Offer, Threading, Watch};
pub use orders::{Orders, Outcome, Taken};
pub use pages::Page;
pub use refused::{Fault, Reason, Refused};
pub use section::{Places, Section};
pub use shape::Shape;
pub use soulshale_plugin as sdk;
pub use value::{Bytes, Field, Fields, Form, Shown, Unknown, Value, Wrong, world_id};
pub use versions::{By, Conflict, Conflicts, Stored, Version, Versions, Who};
