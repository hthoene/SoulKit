//! The warps and the settings.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use soulkit::config::{Api, Current, Named, Whole};
use soulkit::files::{self, Kept, Problem};
use soulkit::message::Message;
use soulkit::pos::BlockPos;
use soulkit::records::Record;
use soulkit::settings;
use soulkit_api::By;
use soulkit_api::panel::News;
use soulkit_server::api::Extensions;
use soulkit_server::panel::Pages;
use soulkit_server::travel::Travel as Journeys;
use soulkit_server::{PlayerData, Soon, Wait, players};
use warps_api::Kinds;

use crate::api::KnownKinds;

const WAIT: Wait = Wait {
    quiet: Duration::from_secs(1),
    most: Duration::from_secs(10),
};

settings! {
    /// How players travel to a warp that does not say otherwise.
    pub struct Travel {
        /// Seconds players have to stand still before they travel.
        delay_seconds: u32 = 0 => Whole(0, 60); mark(normal),
    }
}

settings! {
    /// Settings of Warps. `/warps reload` reads them again.
    pub struct Settings {
        /// Warps there may be at most.
        most_warps: u32 = 100 => Whole(1, 10_000); mark(normal),
        defaults: Travel,
        /// A section for each warp that differs from [defaults], such as [warps.home].
        /// `/editwarp home delay 3` writes one.
        warps: Named<Travel> => defaults,
        api: Api,
    }
}

/// Where a warp leads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub world: String,
    pub at: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// The UUID of the player who has set it or got it.
    #[serde(default)]
    pub owner: Option<String>,
    /// The UUIDs of those who may use it besides the owner; without a list everybody.
    #[serde(default)]
    pub guests: Option<BTreeSet<String>>,
    /// What kind of place it is, if the plugin that made it has said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

impl Place {
    /// Whether a player may travel there.
    pub fn admits(&self, player: u128) -> bool {
        let id = uuid(player);
        let is_guest = |guests: &BTreeSet<String>| guests.contains(&id);
        self.owner.as_ref() == Some(&id) || self.guests.as_ref().is_none_or(is_guest)
    }

    /// Whether somebody in this block stands on it.
    pub fn is_in(&self, world: &str, at: BlockPos) -> bool {
        let middle = [at.x, at.y, at.z].map(|n| f64::from(n) + 0.5);
        let mut pairs = self.at.into_iter().zip(middle);
        self.world == world && pairs.all(|(at, middle)| (at - middle).abs() <= 0.5)
    }
}

/// A UUID as `warps.json` has it, since a number of that size is none in JSON.
pub fn uuid(player: u128) -> String {
    format!("{player:032x}")
}

/// What the plugin remembers of a player, in the game or not.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Traveller {
    /// The warp a `/warp` without a name leads to.
    pub favourite: Option<String>,
}

impl Record for Traveller {
    fn read(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|error| error.to_string())
    }

    fn write(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|error| error.to_string())
    }
}

type Places = BTreeMap<String, Place>;

/// What all commands share.
#[derive(Debug)]
pub struct State {
    pub settings: Arc<Current<Settings>>,
    /// Asked after each change of the warps.
    pub saving: Soon,
    /// A file for each player in the folder `players`.
    pub travellers: PlayerData<Traveller>,
    /// Who is on the way to a warp.
    pub travel: Journeys,
    /// The kinds of places other plugins add, and who is asked for them. Empty without a server.
    pub kinds: Arc<KnownKinds>,
    pub added: OnceLock<Extensions<Kinds>>,
    /// Hears of changes by commands. Empty without a server.
    pub pages: OnceLock<Pages>,
    places: Arc<Mutex<Places>>,
}

impl State {
    /// Reads settings and warps from the plugin's folder. Touches files.
    pub fn open(folder: &Path) -> (Self, Vec<Problem>) {
        let (settings, mut problems) = Current::open(folder.join("config.toml"));
        let path = folder.join("warps.json");
        let file = Kept::new(&path);
        let (places, problem) = read(&path, &file);
        problems.extend(problem);
        let places = Arc::new(Mutex::new(places));
        let saved = Arc::clone(&places);
        let state = Self {
            settings: Arc::new(settings),
            saving: Soon::new("warps.json", WAIT, move || save(&file, &saved)),
            travellers: PlayerData::new("warps", folder.join("players"), players::WAIT),
            travel: Journeys::new(),
            kinds: Arc::default(),
            added: OnceLock::new(),
            pages: OnceLock::new(),
            places,
        };
        (state, problems)
    }

    /// Saves soon, and tells a panel, after somebody has changed this warp.
    pub fn changed(&self, warp: &str, by: By) {
        self.saving.ask();
        let mut news = News::new("warps");
        news.object = Some(warp.to_owned());
        self.tell(news, by);
    }

    /// Tells a panel that the settings may be others.
    pub fn settings_changed(&self, by: By) {
        self.tell(News::new("settings"), by);
    }

    fn tell(&self, mut news: News, by: By) {
        if let Some(pages) = self.pages.get() {
            news.by = Some(by);
            pages.changed(news);
        }
    }

    /// The warps, for a moment.
    pub fn places(&self) -> MutexGuard<'_, Places> {
        self.places.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The warps of a file. One that is damaged is put aside, since the next saving would replace
/// what can still be repaired by hand.
fn read(path: &Path, file: &Kept) -> (Places, Option<Problem>) {
    let failed = |error| (Places::new(), Some(Problem::failed("warps.json", &error)));
    let text = match file.read() {
        Ok(Some(text)) => text,
        Ok(None) => return (Places::new(), None),
        Err(error) => return failed(error),
    };
    let error = match serde_json::from_slice(&text) {
        Ok(places) => return (places, None),
        Err(error) => error,
    };
    match files::put_aside(path) {
        Ok(aside) => {
            let name = aside.file_name().unwrap_or_default().to_string_lossy();
            let what = Message::new("store.damaged")
                .arg(error.to_string())
                .arg(name.into_owned());
            (Places::new(), Some(Problem::of("warps.json", what)))
        }
        Err(error) => failed(error),
    }
}

fn save(file: &Kept, places: &Mutex<Places>) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(&*places.lock().unwrap_or_else(PoisonError::into_inner))?;
    file.write(&json)
}
