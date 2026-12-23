//! What every plugin with commands needs and what works without a server: positions, texts for
//! players, safe files.
//!
//! Nothing here knows Soulshale, a clock or a thread, so all of it is tested without a server.
//! `soulkit-server` connects it to one.
//!
//! | Module | For |
//! |---|---|
//! | [`pos`] | positions of blocks, sections and chunks, boxes of blocks |
//! | [`polygon`] | which columns of blocks lie inside a polygon |
//! | [`message`] | texts for players with arguments, colours and clicks |
//! | [`texts`] | the library's own texts and those an admin has changed |
//! | [`files`] | files that survive a crash |
//! | `testing` | help for tests, with the feature `testing` |

#![forbid(unsafe_code)]

pub mod files;
pub mod message;
pub mod polygon;
pub mod pos;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod texts;
