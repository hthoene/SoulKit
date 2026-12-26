//! What other plugins can do with the warps: the functions, orders and kinds of places that
//! `warps-api` describes.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use soulkit_api::{By, Fault, Reason, Refused, Taken};
use soulkit_server::api::{Entered, Extensions, Gate, News, Orders, offer};
use soulkit_server::sdk::{Concurrent, Ctx, Load, Owner, Result, Uuid, info, scheduler, warn};
use soulkit_server::worlds;
use warps_api as api;

use crate::WarpsPlugin;
use crate::state::{Place, State};

/// What the plugin needs for others.
#[derive(Debug)]
pub struct Interface {
    gate: Gate,
    /// The names of the warps that are to come.
    openings: Orders<String, api::Done>,
}

impl Interface {
    /// Offers everything. In `load`.
    pub fn load(load: &mut Load<WarpsPlugin, Concurrent>, state: &Arc<State>) -> Result<Arc<Self>> {
        let settings = Arc::clone(&state.settings);
        let gate = Gate::new(move || settings.get(), |settings| &settings.api);
        let kinds = Arc::clone(&state.kinds);
        let added = Extensions::new("warps", api::VERSION, &gate, move |_, news| {
            kinds.hear(news);
        });
        added.listen(load)?;
        state.added.get_or_init(|| added);
        let this = Arc::new(Self {
            gate,
            openings: Orders::new(api::DONE),
        });
        let (opens, tells) = (Arc::clone(&this), Arc::clone(&this));
        offer(load, "warps", api::VERSION, &this.gate)
            .function(&api::NEAR, |this, _, _, around| {
                Ok(near(&this.state, &around))
            })
            .function(&api::SET, |this, ctx, call, warp| {
                Ok(set(&this.state, ctx, call.caller(), &warp)?)
            })
            .function(&api::OPEN, move |this, ctx, call, order| {
                opens.open(&this.state, ctx, call.caller(), order)
            })
            .function(&api::OPENING, move |_, _, call, which| {
                let known = tells.openings.state(call.caller(), which.id);
                known
                    .map(Taken::from)
                    .ok_or_else(|| Refused::not_found("order").into())
            })
            .register()?;
        Ok(this)
    }

    /// Which plugins may use this one.
    pub const fn gate(&self) -> &Gate {
        &self.gate
    }

    /// Tells the ends of all orders. In `disable`, when no task runs any more.
    pub fn finish(&self, ctx: &Ctx<'_>) {
        self.openings.finish(ctx, |open| {
            api::Done::new(open.id, open.by.to_string(), api::End::Stopped, None)
        });
    }

    fn open(
        self: &Arc<Self>,
        state: &Arc<State>,
        ctx: &Ctx<'_>,
        by: &str,
        order: api::Open,
    ) -> Result<Taken<api::Done>, Fault> {
        let api::Open { id, warp, seconds } = order;
        // First of all: a repeated call gets its answer even if the order were refused now.
        if let Some(known) = self.openings.state(by, id) {
            return Ok(known.into());
        }
        state.check(&warp)?;
        let most = self.gate.most_open_orders();
        if let Entered::Known(known) = self.openings.enter(by, id, most, warp.name.clone())? {
            return Ok(known.into());
        }
        let (this, state, plugin) = (Arc::clone(self), Arc::clone(state), by.to_owned());
        let make = move |ctx: &Ctx<'_>| {
            let made = set(&state, ctx, &plugin, &warp);
            this.end(&plugin, id, made.map_err(|refused| refused.text));
        };
        if seconds == 0 {
            make(ctx);
        } else {
            let made = scheduler::run_on(Owner::Global, u64::from(seconds) * 20, move |ctx| {
                make(ctx);
                Ok(())
            });
            if let Err(problem) = made {
                self.end(by, id, Err(problem.to_string()));
            }
        }
        Ok(self
            .openings
            .state(by, id)
            .map_or(Taken { end: None }, Taken::from))
    }

    fn end(&self, by: &str, id: Uuid, made: Result<(), String>) {
        let (end, text) = match made {
            Ok(()) => (api::End::Done, None),
            Err(text) => (api::End::Failed, Some(text)),
        };
        self.openings
            .end(by, id, api::Done::new(id, by.to_owned(), end, text));
    }
}

fn near(state: &State, around: &api::Around) -> api::Near {
    let middle = [around.at.x, around.at.y, around.at.z].map(f64::from);
    let is_near = |place: &Place| {
        let mut pairs = place.at.into_iter().zip(middle);
        place.world == around.world
            && pairs.all(|(at, middle)| (at - middle).abs() <= f64::from(around.radius))
    };
    let places = state.places();
    let near = places.0.iter().filter(|(_, place)| is_near(place));
    api::Near::new(near.map(|(name, _)| name.clone()).collect())
}

/// Makes a warp for a plugin, unless another one is against it.
fn set(state: &State, ctx: &Ctx<'_>, by: &str, warp: &api::Warp) -> Result<(), Refused> {
    state.check(warp)?;
    // No lock is held here: whoever hears it may ask for warps.
    let is_cancelled = api::MAKING.publish(ctx, api::Making::new(by, warp));
    if is_cancelled.map_err(|problem| Refused::new(Reason::Closed, problem.to_string()))? {
        let text = format!("another plugin does not want the warp {}", warp.name);
        return Err(Refused::new(Reason::RefusedByPlugin, text));
    }
    let [x, y, z] = [warp.at.x, warp.at.y, warp.at.z].map(f64::from);
    let place = Place {
        world: warp.world.clone(),
        at: [x + 0.5, y, z + 0.5],
        yaw: 0.0,
        pitch: 0.0,
        owner: None,
        guests: None,
        kind: warp.kind.clone(),
    };
    let name = warp.name.clone();
    state.warps.change(|all| all.0.insert(name, place));
    state.changed(&warp.name, By::plugin(by));
    Ok(())
}

impl State {
    /// Whether a plugin can make this warp.
    fn check(&self, warp: &api::Warp) -> Result<(), Refused> {
        if worlds::find(&warp.world).is_none() {
            let text = format!("the world {} is not loaded", warp.world);
            return Err(Refused::new(Reason::NotLoaded, text));
        }
        if let Some(kind) = warp.kind.as_ref().filter(|kind| !self.kinds.has(kind)) {
            return Err(Refused::not_found(&format!("kind {kind}")));
        }
        let most = self.settings.get().most_warps;
        let places = self.places();
        if places.0.len() >= most as usize && !places.0.contains_key(&warp.name) {
            let text = format!("there are {most} warps already");
            return Err(Refused::new(Reason::Limit, text).with("limit", most));
        }
        Ok(())
    }
}

/// The kinds of places other plugins have added, by name: the plugin, and what players read.
#[derive(Debug, Default)]
pub struct KnownKinds(Mutex<BTreeMap<String, (Arc<str>, String)>>);

impl KnownKinds {
    fn all(&self) -> MutexGuard<'_, BTreeMap<String, (Arc<str>, String)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn has(&self, name: &str) -> bool {
        self.all().contains_key(name)
    }

    /// What players read, each with the plugin it comes from.
    pub fn labels(&self) -> Vec<(String, String)> {
        let all = self.all();
        let labels = all.values();
        labels
            .map(|(plugin, label)| (label.clone(), plugin.to_string()))
            .collect()
    }

    fn hear(&self, news: News<api::Kinds>) {
        let mut all = self.all();
        match news {
            News::Came { plugin, adds, .. } => {
                info!("{plugin} adds {} kinds of places", adds.kinds.len());
                all.retain(|_, (by, _)| *by != plugin);
                for api::Kind { name, label } in adds.kinds {
                    // It belongs to whoever came first.
                    if let Some((first, _)) = all.get(&name) {
                        warn!("the kind {name} of {plugin} is not used, {first} has one");
                    } else {
                        all.insert(name, (Arc::clone(&plugin), label));
                    }
                }
            }
            News::Gone { plugin } => {
                info!("{plugin} adds nothing any more");
                all.retain(|_, (by, _)| *by != plugin);
            }
        }
    }
}
