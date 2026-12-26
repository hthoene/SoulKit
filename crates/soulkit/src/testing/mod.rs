//! What the tests of a plugin need again and again: a sender, texts in English, an empty folder,
//! folders in memory that can be cut off, repeatable random numbers, checks over all commands, settings and translations, and a page that describes them.
//!
//! It belongs into the `dev-dependencies`, with the feature `testing`. Everything here panics when
//! something is wrong, as tests do.

#[cfg(feature = "commands")]
#[allow(clippy::panic, reason = "a wrong command or text shall end the test")]
mod commands;
#[allow(clippy::panic, reason = "a wrong translation shall end the test")]
mod languages;
#[cfg(feature = "commands")]
#[allow(clippy::panic, reason = "a page out of date shall end the test")]
mod reference;
#[cfg(feature = "config")]
mod settings;
#[cfg(feature = "folders")]
mod tree;

use std::path::PathBuf;

#[cfg(all(test, feature = "commands"))]
pub(crate) use commands::keys_in_code;
#[cfg(feature = "commands")]
pub use commands::{
    English, Plugins, Somebody, Typed, agree, check_commands, check_random_lines, complete_line,
    type_line,
};
pub use languages::check_languages;
#[cfg(feature = "commands")]
pub use reference::{Reference, code};
#[cfg(feature = "config")]
pub use settings::check_settings;
#[cfg(all(test, feature = "config"))]
pub(crate) use settings::samples;
#[cfg(feature = "folders")]
pub use tree::{Loss, Tree};

/// A small generator of random numbers (`SplitMix64`): the same seed gives the same numbers.
///
/// ```
/// use soulkit::testing::Rng;
///
/// let (mut one, mut other) = (Rng::new(7), Rng::new(7));
/// assert_eq!(one.next_u64(), other.next_u64());
/// assert!(one.below(6) < 6);
/// ```
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    /// A generator that starts from `seed`.
    pub const fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The next number.
    pub const fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut n = self.0;
        n = (n ^ n >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        n = (n ^ n >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        n ^ n >> 31
    }

    /// A number below `end`, 0 for an `end` of 0.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the product's top half is below `end`"
    )]
    pub const fn below(&mut self, end: u32) -> u32 {
        (((self.next_u64() >> 32) * end as u64) >> 32) as u32
    }

    /// One of some values; `None` if there are none.
    pub fn pick<'a, T>(&mut self, values: &'a [T]) -> Option<&'a T> {
        let end = u32::try_from(values.len()).unwrap_or(u32::MAX);
        values.get(self.below(end) as usize)
    }
}

/// A new empty folder with this name, for one test. Names have to differ within a crate.
///
/// # Panics
///
/// If the folder cannot be made.
#[allow(clippy::expect_used, reason = "a test cannot go on without its folder")]
pub fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("soulkit-test-{}-{name}", std::process::id()));
    if folder.exists() {
        std::fs::remove_dir_all(&folder).expect("the folder of an earlier test can be deleted");
    }
    std::fs::create_dir_all(&folder).expect("a folder for tests can be made");
    folder
}
