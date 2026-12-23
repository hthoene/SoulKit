//! The warps and the settings.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{fs, io};

use serde::{Deserialize, Serialize};
use soulkit::config::{Current, Whole};
use soulkit::files::{self, Problem};
use soulkit::message::Message;
use soulkit::settings;
use soulkit_server::{Soon, Wait};

const WAIT: Wait = Wait {
    quiet: Duration::from_secs(1),
    most: Duration::from_secs(10),
};

settings! {
    /// Settings of Warps. `/warps reload` reads them again.
    pub struct Settings {
        /// Seconds between typing /warp and the teleport.
        delay_seconds: u32 = 0 => Whole(0, 60),
        /// Warps there may be at most.
        most_warps: u32 = 100 => Whole(1, 10_000),
    }
}

/// Where a warp leads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub world: String,
    pub at: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
}

type Places = BTreeMap<String, Place>;

/// What all commands share.
#[derive(Debug)]
pub struct State {
    pub settings: Current<Settings>,
    /// Asked after each change of the warps.
    pub saving: Soon,
    places: Arc<Mutex<Places>>,
}

impl State {
    /// Reads settings and warps from the plugin's folder. Touches files.
    pub fn open(folder: &Path) -> (Self, Vec<Problem>) {
        let (settings, mut problems) = Current::open(folder.join("config.toml"));
        let file = folder.join("warps.json");
        let (places, problem) = read(&file);
        problems.extend(problem);
        let places = Arc::new(Mutex::new(places));
        let saved = Arc::clone(&places);
        let state = Self {
            settings,
            saving: Soon::new("warps.json", WAIT, move || save(&file, &saved)),
            places,
        };
        (state, problems)
    }

    /// The warps, for a moment.
    pub fn places(&self) -> MutexGuard<'_, Places> {
        self.places.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The warps of a file. One that is damaged is put aside, since the next saving would replace
/// what can still be repaired by hand.
fn read(file: &Path) -> (Places, Option<Problem>) {
    let failed = |error| (Places::new(), Some(Problem::failed("warps.json", &error)));
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return (Places::new(), None),
        Err(error) => return failed(error),
    };
    let error = match serde_json::from_str(&text) {
        Ok(places) => return (places, None),
        Err(error) => error,
    };
    match files::put_aside(file) {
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

fn save(file: &Path, places: &Mutex<Places>) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(&*places.lock().unwrap_or_else(PoisonError::into_inner))?;
    files::write(file, &json)
}
