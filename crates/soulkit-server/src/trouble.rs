//! What went wrong last, for a [report](soulkit::report). The library notes its own errors down; a
//! plugin adds those it writes to the log.
//!
//! ```
//! use soulkit_server::trouble;
//!
//! if let Err(error) = std::fs::read("no-such-folder/homes.json") {
//!     trouble::note("reading homes", &error);
//! }
//! let mut report = String::new();
//! trouble::last().write(&mut report);
//! assert!(report.contains("what = \"reading homes\"\nkind = \"NotFound\"\n"));
//! ```

use std::io;
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use soulkit::files::Problem;
use soulkit::message::Content;
use soulkit::report::Troubles;
use soulshale_plugin::Error;

static TROUBLES: Mutex<Troubles> = Mutex::new(Troubles::new());

/// An error that can say what kind it is without its text, which can hold names and paths.
pub trait Kind {
    /// The kind, such as `NotFound`.
    fn kind(&self) -> String;
}

impl Kind for Error {
    fn kind(&self) -> String {
        format!("{:?}", self.code())
    }
}

impl Kind for io::Error {
    fn kind(&self) -> String {
        format!("{:?}", self.kind())
    }
}

impl Kind for Problem {
    fn kind(&self) -> String {
        match &self.what.content {
            Content::Key(key, _) => key.to_string(),
            _ => "text".to_owned(),
        }
    }
}

/// For errors without a kind: whatever else is known of them, in the plugin's own words.
impl Kind for &'static str {
    fn kind(&self) -> String {
        (*self).to_owned()
    }
}

/// Notes an error down; the log is the caller's. `what` names what did not work and stands in the
/// report. From any thread.
pub fn note(what: &'static str, error: &impl Kind) {
    let (kind, now) = (error.kind(), SystemTime::now());
    let mut troubles = TROUBLES.lock().unwrap_or_else(PoisonError::into_inner);
    troubles.note(what, kind, now);
}

/// What went wrong last.
pub fn last() -> Troubles {
    let troubles = TROUBLES.lock().unwrap_or_else(PoisonError::into_inner);
    troubles.clone()
}
