//! Which versions of the interface can be read, and how long their answers may take.

use std::time::Duration;

/// The version of a plugin's pages that can be read, as [`readable`] finds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Readable {
    /// The one the plugin offers.
    pub offered: (u32, u32),
    /// The one to look for, with `PluginApi::new` or `PluginApi::named`. The server finds nothing
    /// older than what is looked for, so it is not the newest one this library knows.
    pub look_for: (u32, u32),
}

/// Which of the versions a plugin offers of its pages to read: `None` if there is none this library
/// understands. That is 0.2 and every 1.x, since 1.0 is 0.2 with additions and so is what follows.
/// Of several the newest one counts.
///
/// ```
/// use soulkit_api::panel::readable;
///
/// // A plugin may offer the draft 0.2 beside 1.x, for panels that know nothing else.
/// let found = readable([(0, 2), (1, 7)]).unwrap();
/// assert_eq!((found.offered, found.look_for), ((1, 7), (1, 0)));
/// assert!(readable([(2, 0)]).is_none());
/// ```
pub fn readable(offered: impl IntoIterator<Item = (u32, u32)>) -> Option<Readable> {
    let look_for = |offered| match offered {
        (0, 2) => Some((0, 2)),
        (1, _) => Some((1, 0)),
        _ => None,
    };
    let all = offered.into_iter();
    let all = all.filter_map(|offered| {
        let look_for = look_for(offered)?;
        Some(Readable { offered, look_for })
    });
    all.max_by_key(|one| one.offered)
}

/// How long whoever asks waits at least for the answer of this function. An owner that needs more
/// answers `order` to `apply` and `do`, and `busy` to anything else.
pub fn patience(function: &str) -> Duration {
    Duration::from_secs(match function {
        "describe" => 1,
        "apply" | "do" => 30,
        _ => 5,
    })
}

/// How long an owner keeps a file nobody has asked for since.
pub const FILE_KEPT: Duration = Duration::from_hours(1);
