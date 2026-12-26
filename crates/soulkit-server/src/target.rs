//! The only place that knows native from WASM. The compiler decides, so a build holds nothing
//! of the other one.
//!
//! ```
//! use soulkit_server::by_target;
//!
//! /// Bytes of memory for copies.
//! const MEMORY: usize = by_target(256 << 20, 32 << 20);
//! assert_eq!(MEMORY, 256 << 20);
//! ```

use std::path::{Path, PathBuf};
use std::thread::available_parallelism;
use std::time::Duration;

pub(crate) const IS_WASM: bool = cfg!(target_arch = "wasm32");

/// The first value in the native build, the second one in the WASM build.
pub const fn by_target<T: Copy>(native: T, wasm: T) -> T {
    if IS_WASM { wasm } else { native }
}

/// The build's format, as shown to players.
pub const FORMAT: &str = by_target("native", "WASM");

/// How long a background worker goes on before the server gets a turn; without one it never
/// stops for that. While a WASM plugin works, the worlds wait for it.
pub(crate) const SLICE: Option<Duration> = by_target(None, Some(Duration::from_millis(2)));

/// Whether players get suggestions from the event, which runs off the tick and knows where a
/// text belongs. A WASM plugin gets the event only after an admin has allowed it.
pub(crate) const SUGGEST_BY_EVENT: bool = by_target(true, false);

/// How long the background waits for an answer of the server's thread. `None`: it cannot wait,
/// because the sandbox runs one call at a time.
pub(crate) const PATIENCE: Option<Duration> = by_target(Some(Duration::from_secs(5)), None);

/// How many workers there are if so many are wanted. The sandbox runs one call at a time, so
/// more than one would wait for each other.
pub const fn workers(wanted: usize) -> usize {
    by_target(wanted, 1)
}

/// Half of the cores, at most eight; the server needs the others. In the sandbox one.
pub fn default_workers() -> usize {
    workers(available_parallelism().map_or(1, |cores| (cores.get() / 2).clamp(1, 8)))
}

/// Whether the plugin has a right that an admin has to grant the WASM build, such as
/// `commands.watch`. The native build has them all.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const fn granted(_: &str) -> bool {
    true
}

// It also links the plugin interface into the component.
#[cfg(target_arch = "wasm32")]
pub(crate) use soulshale_wasm_guest::granted;

/// The folder of all plugins, from the folder of this one. The sandbox shows only the folders in it
/// for which there is a grant, see [`grants`](crate::grants).
pub fn plugins_folder(own: &Path) -> Option<PathBuf> {
    if IS_WASM {
        Some(PathBuf::from("/plugins"))
    } else {
        own.parent().map(Path::to_owned)
    }
}
