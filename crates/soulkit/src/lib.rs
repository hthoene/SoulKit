//! What every plugin with commands needs and what works without a server: positions, texts for
//! players, safe files.
//!
//! Nothing here knows Soulshale, a clock or a thread, so all of it is tested without a server.
//! `soulkit-server` connects it to one.
//!
//! | Module | For |
//! |---|---|
//! | [`pos`] | positions of blocks, sections and chunks, boxes of blocks |
//! | [`place`] | where somebody can arrive: room, something to stand on, nothing that hurts |
//! | [`polygon`] | which columns of blocks lie inside a polygon |
//! | [`selection`] | what a player has selected, as a text between plugins |
//! | [`span`] | lengths of time as people type them, `3d12h` |
//! | `command` | describing, reading, running and explaining commands, with the feature `commands` |
//! | `config` | settings from a TOML file, with the feature `config` |
//! | `foreign` | settings of another plugin in YAML, for those that take its files over, with the feature `foreign` |
//! | [`game_mode`] | the game modes |
//! | [`language`] | how languages count and write numbers |
//! | [`message`] | texts for players with arguments, colours and clicks |
//! | [`moment`] | a time as date and clock, for files and logs |
//! | [`palette`] | which colour each kind of message has |
//! | [`texts`] | the library's own texts and those an admin has changed |
//! | [`files`] | files that survive a crash |
//! | `folders` | copying, measuring, renaming and deleting whole folders, with the feature `folders` |
//! | [`price`] | what something costs, in items or money, and payments that survive a crash |
//! | [`records`] | small files with data of the plugin: one for each player, one for the plugin as a whole |
//! | `report` | a file for whoever helps with a problem, without names, with the features `commands` and `config` |
//! | `state` | a state that is read without a lock and replaced as a whole, with the feature `state` |
//! | [`marks`] | what stands between backticks in a language file, and the reason of a refusal |
//! | [`uuid`] | UUIDs as texts |
//! | `testing` | help for tests, with the feature `testing` |

#![forbid(unsafe_code)]

/// For what [`record!`] writes into a plugin.
#[doc(hidden)]
pub use serde_json as __json;

#[cfg(feature = "commands")]
pub mod command;
#[cfg(feature = "config")]
pub mod config;
pub mod files;
#[cfg(feature = "folders")]
pub mod folders;
#[cfg(feature = "foreign")]
pub mod foreign;
pub mod game_mode;
pub mod language;
pub mod map_color;
pub mod marks;
pub mod message;
pub mod moment;
pub mod palette;
pub mod place;
pub mod polygon;
pub mod pos;
pub mod price;
pub mod records;
#[cfg(all(feature = "commands", feature = "config"))]
pub mod report;
pub mod selection;
pub mod span;
#[cfg(feature = "state")]
pub mod state;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod texts;
pub mod uuid;
