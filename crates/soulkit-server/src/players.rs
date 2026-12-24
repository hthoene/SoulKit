//! Data for each player: read when they come, saved soon after a change, forgotten once they have
//! left and it is saved. That of players who are not in the game can be read and changed as well.
//!
//! ```no_run
//! use soulkit::records::Record;
//! use soulkit_server::sdk::{self, data_dir, prelude::*};
//! use soulkit_server::{PlayerData, players};
//!
//! /// How often a player has cheered.
//! #[derive(Clone, Default)]
//! struct Cheers(u32);
//!
//! // Most plugins derive this with serde: `serde_json::from_str` and `to_string`.
//! impl Record for Cheers {
//!     fn read(json: &str) -> std::result::Result<Self, String> {
//!         json.parse().map(Self).map_err(|_| "not a number".to_owned())
//!     }
//!     fn write(&self) -> std::result::Result<String, String> {
//!         Ok(self.0.to_string())
//!     }
//! }
//!
//! struct Stadium(PlayerData<Cheers>);
//!
//! impl Plugin for Stadium {
//!     fn load(load: &mut Load<Self>) -> Result<Self> {
//!         let cheers = PlayerData::new("stadium", data_dir()?.join("players"), players::WAIT);
//!         cheers.load(load)?;
//!         load.on::<event::PlayerToggleSneak>().handle(|stadium, _, event| {
//!             stadium.0.change(event.player().to_u128(), |cheers| cheers.0 += 1);
//!             Ok(())
//!         })?;
//!         Ok(Self(cheers))
//!     }
//!     fn enable(&mut self, _: &Ctx<'_>) -> Result<()> {
//!         self.0.enable()
//!     }
//!     fn disable(&mut self, _: &Ctx<'_>) -> Result<()> {
//!         self.0.finish();
//!         Ok(())
//!     }
//! }
//!
//! sdk::export_plugin!(Stadium);
//! # fn main() {}
//! ```

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use soulkit::records::{Record, Records};
use soulshale_plugin::event::{PlayerJoin, PlayerLeave};
use soulshale_plugin::{Load, Mode, Player, Priority, Result, error, scheduler};

use crate::{Soon, Texts, Wait, trouble};

/// A second after the last change, five after the first: what a crash can cost.
pub const WAIT: Wait = Wait {
    quiet: Duration::from_secs(1),
    most: Duration::from_secs(5),
};

type Loaded<T> = Box<dyn Fn(u128, Arc<T>) + Send + Sync>;

/// The data of all players, see the example of the [module](self). Clones share it.
///
/// Everything without `any` in its name is for the tick, knows the players in the game and never
/// waits for a file.
pub struct PlayerData<T> {
    records: Arc<Records<T>>,
    saving: Soon,
    loaded: Arc<OnceLock<Loaded<T>>>,
}

impl<T: Record> PlayerData<T> {
    /// Data in a folder, a file for each player. The id is that of the plugin, for the log, and
    /// `wait` says when changes are saved: [`WAIT`], unless there is a reason.
    pub fn new(plugin: &'static str, folder: PathBuf, wait: Wait) -> Self {
        let texts = Texts::new(plugin);
        let records = Records::new(folder, move |problem| texts.log(&[problem]));
        let records = Arc::new(records);
        let saved = Arc::clone(&records);
        Self {
            records,
            saving: Soon::pieces("the data of a player", wait, move || saved.save_next()),
            loaded: Arc::default(),
        }
    }

    /// Sets what is done with a player's data once it is there after they have come, such as
    /// giving back what they had switched on. Runs in the background, so they may have left again.
    /// Counts once, before `enable`.
    pub fn on_loaded(&self, loaded: impl Fn(u128, Arc<T>) + Send + Sync + 'static) {
        self.loaded.get_or_init(|| Box::new(loaded));
    }

    /// Follows players who come and leave. Belongs into `load`.
    pub fn load<P: Send + 'static, M: Mode<P>>(&self, load: &mut Load<P, M>) -> Result<()> {
        let this = self.clone();
        load.on::<PlayerJoin>()
            .priority(Priority::LOWEST)
            .handle(move |_, _, event| this.come(event.player().to_u128()))?;
        let this = self.clone();
        load.on::<PlayerLeave>().handle(move |_, _, event| {
            this.records.leave(event.player().to_u128());
            this.saving.ask();
            Ok(())
        })?;
        Ok(())
    }

    /// Reads the data of players who are there already. Belongs into `enable`.
    pub fn enable(&self) -> Result<()> {
        for player in Player::online()? {
            self.come(player.uuid().to_u128())?;
        }
        Ok(())
    }

    /// Saves everything and forgets it. Belongs into `disable`, after the last change.
    pub fn finish(&self) {
        self.records.leave_all();
        self.saving.finish();
        // Those without a change nobody has asked about, and once more what failed.
        loop {
            match self.records.save_next() {
                Ok(true) => {}
                Ok(false) => return,
                Err(e) => {
                    trouble::note("saving the data of players", &e);
                    return error!("changes to the data of players are lost: {e}");
                }
            }
        }
    }

    /// The data of a player in the game as it is now. `None` for all others, in the moment after
    /// they have come, and if their file cannot be read.
    pub fn get(&self, player: u128) -> Option<Arc<T>> {
        self.records.get(player)
    }

    /// Changes the data of a player in the game and saves it soon; `None` if [`get`](Self::get)
    /// has none. `change` must neither call into the server nor ask for the data of another player.
    pub fn change<R>(&self, player: u128, change: impl FnOnce(&mut T) -> R) -> Option<R> {
        let done = self.records.change(player, change)?;
        self.saving.ask();
        Some(done)
    }

    /// The data of any player, in the game or not. After an error, which names the file, it is not
    /// known. Touches files, so only off the tick, such as in `Outcome::later` of a command.
    pub fn get_any(&self, player: u128) -> io::Result<Arc<T>> {
        self.records.get_any(player)
    }

    /// Changes the data of any player. For one who is not in the game it is on the disk
    /// afterwards; if that fails, it is tried again and the log says so. After an error, which
    /// names the file, nothing has changed. `change` must neither call into the server nor ask for
    /// the data of another player. Touches files, so only off the tick, such as in
    /// `Outcome::later` of a command.
    pub fn change_any<R>(&self, player: u128, change: impl FnOnce(&mut T) -> R) -> io::Result<R> {
        let done = self.records.change_any(player, change)?;
        if self.records.is_due() {
            self.saving.ask();
        }
        Ok(done)
    }

    /// The records themselves, for tests without a server and for plugins that follow their
    /// players in another way.
    pub const fn records(&self) -> &Arc<Records<T>> {
        &self.records
    }

    fn come(&self, player: u128) -> Result<()> {
        self.records.join(player);
        let this = self.clone();
        scheduler::run_async(move || {
            if let Err(e) = this.records.load(player) {
                trouble::note("reading the data of a player", &e);
                error!("the data of a player is not there: {e}");
            }
            if let Some(loaded) = this.loaded.get()
                && let Some(record) = this.records.get(player)
            {
                loaded(player, record);
            }
        })?;
        Ok(())
    }
}

impl<T> Clone for PlayerData<T> {
    fn clone(&self) -> Self {
        Self {
            records: Arc::clone(&self.records),
            saving: self.saving.clone(),
            loaded: Arc::clone(&self.loaded),
        }
    }
}

impl<T> fmt::Debug for PlayerData<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PlayerData").field(&self.records).finish()
    }
}
