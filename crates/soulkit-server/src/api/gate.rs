//! Who may call the functions of the plugin.

use std::fmt;
use std::sync::Arc;

use soulkit::config::ApiSettings;
use soulkit_api::{Access, Called, Offer, Reason, Refused, Shown, Threading, Watch};
use soulshale_plugin::{Load, info};

/// What the section `[api]` of the settings says at the moment. Clones share it.
#[derive(Clone)]
pub struct Gate(Arc<dyn Says>);

impl fmt::Debug for Gate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Gate")
    }
}

/// The settings in force, whatever type they have.
trait Says: Send + Sync {
    fn refuses(&self, plugin: &str) -> Option<&'static str>;
    fn most_open_orders(&self) -> usize;
    fn logs_changes(&self) -> bool;
}

/// All settings of a plugin, and where the section is.
struct Picked<F, S, A> {
    now: F,
    api: fn(&S) -> &A,
}

impl<S, A: ApiSettings, F: Fn() -> Arc<S> + Send + Sync> Says for Picked<F, S, A> {
    fn refuses(&self, plugin: &str) -> Option<&'static str> {
        let settings = (self.now)();
        let api = (self.api)(&settings);
        if !api.is_enabled() {
            Some("the operator has switched this off")
        } else if api.denies(plugin) {
            Some("the operator has shut this plugin out")
        } else {
            None
        }
    }

    fn most_open_orders(&self) -> usize {
        (self.api)(&(self.now)()).most_open_orders()
    }

    fn logs_changes(&self) -> bool {
        (self.api)(&(self.now)()).logs_changes()
    }
}

impl Gate {
    /// `now` gives the settings in force, `api` the section in them. They are asked for each call, so
    /// a reload counts at once.
    pub fn new<S: 'static, A: ApiSettings>(
        now: impl Fn() -> Arc<S> + Send + Sync + 'static,
        api: fn(&S) -> &A,
    ) -> Self {
        Self(Arc::new(Picked { now, api }))
    }

    /// Whether the plugin with this id may use this one, and add something to it.
    pub fn lets(&self, plugin: &str) -> bool {
        self.0.refuses(plugin).is_none()
    }

    /// How many orders of a plugin may be open.
    pub fn most_open_orders(&self) -> usize {
        self.0.most_open_orders()
    }

    /// Whether changes by other plugins are written into the log.
    pub(crate) fn logs_changes(&self) -> bool {
        self.0.logs_changes()
    }
}

impl Watch for Gate {
    fn before(&self, call: &Called<'_>) -> Result<(), Refused> {
        let why = self.0.refuses(call.by);
        why.map_or(Ok(()), |why| Err(Refused::new(Reason::Off, why)))
    }

    fn after(&self, call: &Called<'_>) {
        if call.access == Access::Change && self.0.logs_changes() {
            let (by, function, request) = (call.by, call.function, Shown(call.request));
            info!("the plugin {by} has called {function} {request}");
        }
    }
}

/// Offers functions that heed the settings. In `load`. The name is the plugin's id, and the version
/// that of the interface, not of the plugin.
pub fn offer<'l, P: Send + 'static, M: Threading<P>>(
    load: &'l mut Load<P, M>,
    name: &str,
    version: (u32, u32),
    gate: &Gate,
) -> Offer<'l, P, M> {
    Offer::new(load, name, version).watched(gate.clone())
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::{Mutex, PoisonError};

    use soulkit::config::Api;

    use super::*;

    /// A gate, and its settings to change them.
    pub(in crate::api) fn gate() -> (Gate, Arc<Mutex<Arc<Api>>>) {
        let settings = Arc::new(Mutex::new(Arc::new(Api::default())));
        let now = Arc::clone(&settings);
        let now = move || Arc::clone(&now.lock().unwrap_or_else(PoisonError::into_inner));
        (Gate::new(now, |api| api), settings)
    }

    #[test]
    fn it_follows_the_settings() {
        let (gate, settings) = gate();
        assert!(gate.lets("jobs") && gate.most_open_orders() == 64);
        *settings.lock().unwrap() = Arc::new(Api {
            denied_plugins: vec!["thief".to_owned()],
            max_open_orders: 2,
            ..Api::default()
        });
        assert!(gate.lets("jobs") && !gate.lets("thief") && gate.most_open_orders() == 2);
        *settings.lock().unwrap() = Arc::new(Api {
            enabled: false,
            ..Api::default()
        });
        assert!(!gate.lets("jobs"));
    }
}
