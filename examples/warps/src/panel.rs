//! The pages for a panel: the settings, and the warps in a table.

use std::sync::Arc;

use soulkit::uuid;
use soulkit_api::panel::{Choice, Mark, Noun, Shape};
use soulkit_api::{Reason, Refused, record};
use soulkit_server::panel::{Ask, Found, No, Objects, Pages, Panel, Settings, Step, Table};
use soulkit_server::sdk::Uuid;
use soulkit_server::{Soon, worlds};

use crate::state::{self, Place, State};

record! {
    /// A warp as the panel shows it, with everything that must not get lost when one is changed.
    pub struct Warp {
        /// The world it is in.
        world: String,
        /// How far east.
        x: f64,
        /// How high.
        y: f64,
        /// How far south.
        z: f64,
        /// Where players look on arrival: 0 is south, 90 west.
        yaw: f64 = 0.0,
        /// How far down they look: 90 is straight down.
        pitch: f64 = 0.0,
        /// The player it belongs to.
        owner: Option<Uuid>,
        /// The players who may use it besides the owner. Without this list everybody may.
        guests: Option<Vec<Uuid>>,
        /// What kind of place it is, for other plugins.
        kind: Option<String>,
    }
}

impl From<&Place> for Warp {
    fn from(place: &Place) -> Self {
        let player = |id: &String| uuid::read(id).map(Uuid::from_u128);
        let guests = place.guests.as_ref();
        let [x, y, z] = place.at;
        Self {
            world: place.world.clone(),
            x,
            y,
            z,
            yaw: place.yaw.into(),
            pitch: place.pitch.into(),
            owner: place.owner.as_ref().and_then(player),
            guests: guests.map(|all| all.iter().filter_map(player).collect()),
            kind: place.kind.clone(),
        }
    }
}

impl From<Warp> for Place {
    #[allow(clippy::cast_possible_truncation, reason = "a direction needs no more")]
    fn from(warp: Warp) -> Self {
        let id = |player: Uuid| state::uuid(player.to_u128());
        let guests = warp.guests;
        Self {
            world: warp.world,
            at: [warp.x, warp.y, warp.z],
            yaw: warp.yaw as f32,
            pitch: warp.pitch as f32,
            owner: warp.owner.map(id),
            guests: guests.map(|all| all.into_iter().map(id).collect()),
            kind: warp.kind,
        }
    }
}

impl Objects for State {
    type Object = Warp;

    fn list(&self, ask: &Ask) -> Found<Warp> {
        let places = self.places();
        let all = places.0.iter();
        ask.find(all.map(|(name, place)| (name.clone(), place.into())))
    }

    fn get(&self, name: &str) -> Option<Warp> {
        self.places().0.get(name).map(Warp::from)
    }

    fn apply(&self, step: &mut Step<Warp>) -> Result<(), No> {
        let most = self.settings.get().most_warps;
        self.warps.change(|all| {
            let places = &mut all.0;
            step.compare(|name| places.get(name).map(Warp::from))?;
            // A rule of the plugin's own: as many warps as /setwarp allows.
            let wanted = step.wanted().iter();
            let new = wanted.filter(|warp| warp.before.is_none()).count();
            if new > 0 && places.len() + new > most as usize {
                let text = format!("there may be {most} warps");
                return Err(Refused::new(Reason::Limit, text).with("limit", most).into());
            }
            for warp in step.take() {
                match warp.after {
                    Some(after) => places.insert(warp.name, after.into()),
                    None => places.remove(&warp.name),
                };
            }
            Ok(())
        })
    }

    fn saving(&self) -> &Soon {
        self.warps.saving()
    }
}

/// The pages of the plugin.
pub fn pages(state: &Arc<State>) -> Pages {
    let warps = Table::new("warps", "Warps", Arc::clone(state))
        .noun(
            Noun::new("warp", "warps"),
            "No warps yet. /setwarp makes one.",
        )
        .columns(["world", "x", "y", "z", "owner"])
        .searched(["world"])
        .filters(["world"])
        .mark(&Mark::Normal, ["world", "x", "y", "z", "yaw", "pitch"])
        .mark(&Mark::Careful, ["owner", "guests", "kind"])
        .field("yaw", |block| block.unit("°"))
        .field("pitch", |block| {
            block.unit("°").with("shape", Shape::decimal(-90.0, 90.0))
        })
        .field("guests", |block| block.none_title("Everybody"))
        .options("world", |_| {
            let names = worlds::all().into_iter().map(|world| world.id);
            names.map(Choice::new).collect()
        })
        .can_make(Mark::Normal)
        .can_remove("Nobody can travel there any more.");
    let changed = Arc::clone(state);
    let settings = Settings::new("settings", "Settings", &state.settings);
    Panel::new("warps")
        .table(warps)
        .settings(settings.then(move || changed.use_messages()))
        .pages()
}

#[cfg(test)]
mod tests {
    use crate::state::Places;
    use soulkit::testing::folder;
    use soulkit_api::panel::testing::Trial;

    use super::*;

    #[test]
    fn a_panel_can_change_warps_and_settings() {
        let state = Arc::new(State::open(&folder("warps-panel")).0);
        let home = Place {
            world: "minecraft:overworld".to_owned(),
            at: [0.5, 64.0, 0.5],
            yaw: 12.5,
            pitch: 0.0,
            owner: Some(state::uuid(7)),
            guests: None,
            kind: Some("shop".to_owned()),
        };
        let set = |all: &mut Places| all.0.insert("home".to_owned(), home.clone());
        state.warps.change(set);
        let pages = pages(&state);
        let tried = Trial::new(&pages).settled(|| state.warps.finish()).run();
        assert_eq!(tried.pages, 2);
        assert!(tried.values >= 2 && tried.objects > 0, "{tried:?}");
        // All of it was put back, also what no page has changed.
        assert_eq!(state.places().0.get("home"), Some(&home));
    }
}
