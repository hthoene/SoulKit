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

use std::thread::available_parallelism;

// Links the plugin interface into the component.
#[cfg(target_arch = "wasm32")]
use soulshale_wasm_guest as _;

const IS_WASM: bool = cfg!(target_arch = "wasm32");

/// The first value in the native build, the second one in the WASM build.
pub const fn by_target<T: Copy>(native: T, wasm: T) -> T {
    if IS_WASM { wasm } else { native }
}

/// The build's format, as shown to players.
pub const FORMAT: &str = by_target("native", "WASM");

/// How many jobs a worker does before the server gets a turn. While a WASM plugin works, the
/// worlds wait for it.
pub(crate) const JOBS_PER_CALL: usize = by_target(usize::MAX, 1);

/// Whether players get suggestions from the event, which runs off the tick and knows where a
/// text belongs. A WASM plugin gets the event only after an admin has allowed it.
pub(crate) const SUGGEST_BY_EVENT: bool = by_target(true, false);

/// How many workers there are if so many are wanted. The sandbox runs one call at a time, so
/// more than one would wait for each other.
pub const fn workers(wanted: usize) -> usize {
    by_target(wanted, 1)
}

/// Half of the cores, at most eight; the server needs the others. In the sandbox one.
pub fn default_workers() -> usize {
    workers(available_parallelism().map_or(1, |cores| (cores.get() / 2).clamp(1, 8)))
}
