//! One small file with data of the whole plugin, such as all warps: in memory for the tick, saved
//! soon after a change. What belongs to a player is for [`PlayerData`](crate::PlayerData).
//!
//! ```no_run
//! use soulkit::records::Record;
//! use soulkit_server::PluginData;
//! use soulkit_server::sdk::{self, data_dir, prelude::*};
//!
//! /// How often anybody has sneaked.
//! #[derive(Clone, Default)]
//! struct Sneaks(u64);
//!
//! // Most plugins derive this with serde: `serde_json::from_str` and `to_string_pretty`.
//! impl Record for Sneaks {
//!     fn read(json: &str) -> std::result::Result<Self, String> {
//!         json.parse().map(Self).map_err(|_| "not a number".to_owned())
//!     }
//!     fn write(&self) -> std::result::Result<String, String> {
//!         Ok(self.0.to_string())
//!     }
//! }
//!
//! struct Counter(PluginData<Sneaks>);
//!
//! impl Plugin for Counter {
//!     fn load(load: &mut Load<Self>) -> Result<Self> {
//!         load.on::<event::PlayerToggleSneak>().handle(|counter, _, _| {
//!             counter.0.change(|sneaks| sneaks.0 += 1);
//!             Ok(())
//!         })?;
//!         let file = data_dir()?.join("sneaks.json");
//!         Ok(Self(PluginData::open("counter", file)))
//!     }
//!     fn disable(&mut self, _: &Ctx<'_>) -> Result<()> {
//!         self.0.finish();
//!         Ok(())
//!     }
//! }
//!
//! sdk::export_plugin!(Counter);
//! # fn main() {}
//! ```

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use soulkit::files::Problem;
use soulkit::records::{OneRecord, Record};

use crate::{Soon, Texts, players};

/// The data of the plugin, see the example of the [module](self). Clones share it.
///
/// - **For the tick** are [`get`](Self::get) and [`change`](Self::change): they never wait for the
///   file. A crash costs at most the changes of the last five seconds, see [`players::WAIT`].
/// - **The file is whole at any moment.** A damaged one is put aside and the data is the default;
///   one that cannot be read stays as it is and is never written over. The console says so.
/// - **What a later version has written** and this one does not know stays, see [`Record`].
/// - **An edit by hand** while the server runs is not written over: the console names it, and
///   [`reload`](Self::reload) takes it over.
///
/// Each change writes the whole file, and one while somebody still looks at the data copies all of
/// it. So this is for up to some thousand entries.
pub struct PluginData<T> {
    plugin: &'static str,
    record: Arc<OneRecord<T>>,
    saving: Soon,
}

impl<T: Record> PluginData<T> {
    /// Reads the file; without one the data is the default. The id is that of the plugin, for the
    /// console. Belongs into `load`, since it touches files.
    pub fn open(plugin: &'static str, path: impl Into<PathBuf>) -> Self {
        let (record, problem) = OneRecord::open(path);
        let record = Arc::new(record);
        let saved = Arc::clone(&record);
        let what = "the data of the plugin";
        let this = Self {
            plugin,
            record,
            saving: Soon::new(what, players::WAIT, move || saved.save()),
        };
        this.log(problem);
        this
    }

    /// The data as it is now.
    pub fn get(&self) -> Arc<T> {
        self.record.get()
    }

    /// Changes the data and saves it soon. `change` must neither call into the server nor ask for
    /// this data.
    pub fn change<R>(&self, change: impl FnOnce(&mut T) -> R) -> R {
        let done = self.record.change(change);
        self.saving.ask();
        done
    }

    /// Changes the data and answers once that is on the disk. After an error, which names the
    /// file, nothing has changed. If another change comes in between, `change` runs once more on
    /// top of it, so it does nothing else; whoever finds a reason against the change answers it
    /// before changing anything. It must neither call into the server nor ask for this data.
    /// Touches files, so only off the tick, such as in `Outcome::later` of a command.
    pub fn change_now<R>(&self, change: impl Fn(&mut T) -> R) -> io::Result<R> {
        let done = self.record.change_now(change);
        if self.record.is_due() {
            self.saving.ask();
        }
        done
    }

    /// Takes over what somebody has edited in the file, for the command that reads the settings
    /// again; the answer belongs into its own, beside the problems of the settings. If the file
    /// cannot be read, everything stays as it is. Touches files, so only off the tick.
    pub fn reload(&self) -> Option<Problem> {
        self.record.reload()
    }

    /// Saves what is not saved yet. If that fails, it goes into a file beside it, which the console
    /// names. Belongs into `disable`, after the last change.
    pub fn finish(&self) {
        self.saving.finish();
        self.log(self.record.finish());
    }

    /// What saves the data, for the pages of a [panel](crate::panel) and for whoever wants to know
    /// when a change is on the disk.
    pub const fn saving(&self) -> &Soon {
        &self.saving
    }

    fn log(&self, problem: Option<Problem>) {
        if let Some(problem) = problem {
            Texts::new(self.plugin).log(&[problem]);
        }
    }
}

impl<T> Clone for PluginData<T> {
    fn clone(&self) -> Self {
        Self {
            plugin: self.plugin,
            record: Arc::clone(&self.record),
            saving: self.saving.clone(),
        }
    }
}

impl<T> fmt::Debug for PluginData<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PluginData").field(&self.record).finish()
    }
}
