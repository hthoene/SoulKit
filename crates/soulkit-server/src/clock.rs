//! The date and the time of day where the server is: in the time zone `schedule.timezone` of its
//! settings, else that of the system. The sandbox of the WASM build has no time zone of its own, so
//! both builds ask the server.

use std::time::{SystemTime, UNIX_EPOCH};

use soulkit::moment::Moment;
use soulshale_plugin::server;

/// How many seconds the server's clock is ahead of UTC at a time, given in milliseconds since 1970.
/// 0 in `load`, where the server does not say it yet.
pub fn offset(unix_ms: i64) -> i32 {
    server::utc_offset(unix_ms).unwrap_or(0)
}

/// What calendar and clock of the server show at a time. From any thread, not in `load`.
pub fn moment(time: SystemTime) -> Moment {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let ms = i64::try_from(since.as_millis()).unwrap_or(i64::MAX);
    Moment::of((ms / 1000).saturating_add(offset(ms).into()))
}
