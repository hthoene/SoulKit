//! The warps and the settings.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};
use soulkit::config::{Api, Current, Named, Whole};
use soulkit::files::Problem;
use soulkit::pos::BlockPos;
use soulkit::{message_settings, record, settings};
use soulkit_api::By;
use soulkit_api::panel::News;
use soulkit_server::api::Extensions;
use soulkit_server::panel::Pages;
use soulkit_server::travel::Travel as Journeys;
use soulkit_server::{PlayerData, PluginData, Texts, players};
use warps_api::Kinds;

use crate::api::KnownKinds;

settings! {
    /// How players travel to a warp that does not say otherwise.
    pub struct Travel {
        /// Seconds players have to stand still before they travel.
        delay_seconds: u32 = 0 => Whole(0, 60); mark(normal),
    }
}

message_settings! {
    /// Messages to players.
    pub struct Messages for "Warps" {}
}

settings! {
    /// Settings of Warps. `/warps reload` reads them again.
    pub struct Settings {
        /// Warps there may be at most.
        most_warps: u32 = 100 => Whole(1, 10_000); mark(normal),
        defaults: Travel,
        /// A section for each warp that differs from [defaults], such as [warps.home].
        /// `/editwarp home delay 3s` writes one.
        warps: Named<Travel> => defaults,
        messages: Messages,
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
record!(Traveller);

/// All warps by their names.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Places(pub BTreeMap<String, Place>);
// In lines, since an admin may edit them.
record!(Places; lines);

/// What all commands share.
#[derive(Debug)]
pub struct State {
    pub settings: Arc<Current<Settings>>,
    /// The file `warps.json`.
    pub warps: PluginData<Places>,
    /// A file for each player in the folder `players`.
    pub travellers: PlayerData<Traveller>,
    /// Who is on the way to a warp.
    pub travel: Journeys,
    /// The kinds of places other plugins add, and who is asked for them. Empty without a server.
    pub kinds: Arc<KnownKinds>,
    pub added: OnceLock<Extensions<Kinds>>,
    /// Hears of changes by commands. Empty without a server.
    pub pages: OnceLock<Pages>,
    /// Shows messages as the settings say. Empty without a server.
    pub texts: OnceLock<Arc<Texts>>,
}

impl State {
    /// Reads settings and warps from the plugin's folder. Touches files.
    pub fn open(folder: &Path) -> (Self, Vec<Problem>) {
        let (settings, problems) = Current::open(folder.join("config.toml"));
        let state = Self {
            settings: Arc::new(settings),
            warps: PluginData::open("warps", folder.join("warps.json")),
            travellers: PlayerData::new("warps", folder.join("players"), players::WAIT),
            travel: Journeys::new(),
            kinds: Arc::default(),
            added: OnceLock::new(),
            pages: OnceLock::new(),
            texts: OnceLock::new(),
        };
        (state, problems)
    }

    /// Tells a panel after somebody has changed this warp.
    pub fn changed(&self, warp: &str, by: By) {
        let mut news = News::new("warps");
        news.object = Some(warp.to_owned());
        self.tell(news, by);
    }

    /// Takes over what the settings say about messages.
    pub fn use_messages(&self) {
        if let Some(texts) = self.texts.get() {
            let settings = self.settings.get();
            texts.use_name(&settings.messages.prefix);
            texts.use_default_language(&settings.messages.default_language);
        }
    }

    /// Uses settings that may be others now, and tells a panel.
    pub fn settings_changed(&self, by: By) {
        self.use_messages();
        self.tell(News::new("settings"), by);
    }

    fn tell(&self, mut news: News, by: By) {
        if let Some(pages) = self.pages.get() {
            news.by = Some(by);
            pages.changed(news);
        }
    }

    /// The warps as they are now.
    pub fn places(&self) -> Arc<Places> {
        self.warps.get()
    }
}
