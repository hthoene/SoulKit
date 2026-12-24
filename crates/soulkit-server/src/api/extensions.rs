//! What other plugins add to this one.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use soulkit_api::extension::{Description, check, describe, name};
use soulkit_api::{Api, Fault};
use soulshale_plugin::calls::apis;
use soulshale_plugin::{
    Ctx, Error, ErrorCode, Load, Mode, Owner, Result, error, event, scheduler, warn,
};

use super::Gate;

use crate::trouble;

/// What has changed with the plugins that add something.
#[derive(Clone, Debug)]
pub enum News<D> {
    /// A plugin adds this, in place of what it has added before.
    Came {
        /// Its id.
        plugin: Arc<str>,
        /// To call more functions of it. Works again after the plugin was loaded anew.
        api: &'static Api,
        /// What it adds.
        adds: D,
    },
    /// A plugin that has added something is gone, or was shut out by the operator.
    Gone {
        /// Its id.
        plugin: Arc<str>,
    },
}

type Hears<D> = dyn Fn(&Ctx<'_>, News<D>) + Send + Sync;

/// Finds the plugins that add something to this one, whichever starts first and whichever is loaded
/// anew. Clones share it.
///
/// ```no_run
/// # use soulkit_api::{extension::Description, record};
/// # use soulkit_server::api::{Extensions, Gate, News};
/// # use soulkit_server::sdk::prelude::*;
/// # record! {
/// #     /// Animals for the zoo.
/// #     pub struct Animals {
/// #         /// Their kinds.
/// #         kinds: Vec<String>,
/// #     }
/// # }
/// # impl Description for Animals {
/// #     fn names(&self) -> Vec<&str> {
/// #         self.kinds.iter().map(String::as_str).collect()
/// #     }
/// # }
/// struct Zoo {
///     animals: Extensions<Animals>,
/// }
///
/// impl Plugin for Zoo {
///     fn load(load: &mut Load<Self>) -> Result<Self> {
///         # let settings = std::sync::Arc::new(soulkit::config::Api::default());
///         # let gate = Gate::new(move || settings.clone(), |api| api);
///         let animals = Extensions::new("zoo", (1, 0), &gate, |_, news: News<Animals>| match news {
///             News::Came { plugin, adds, .. } => info(&plugin, adds.kinds.len()),
///             News::Gone { plugin } => info(&plugin, 0),
///         });
///         animals.listen(load)?;
///         Ok(Self { animals })
///     }
///
///     fn enable(&mut self, ctx: &Ctx<'_>) -> Result<()> {
///         self.animals.look(ctx);
///         Ok(())
///     }
/// }
/// # fn info(_: &str, _: usize) {}
/// # fn main() {}
/// ```
///
/// News come one after the other, on the global owner. What a plugin adds twice, or two plugins
/// add under the same name, is up to whoever hears them.
pub struct Extensions<D>(Arc<Shared<D>>);

struct Shared<D> {
    /// The id of this plugin.
    to: &'static str,
    version: (u32, u32),
    gate: Gate,
    hears: Box<Hears<D>>,
    found: Mutex<Found>,
}

impl<D> Clone for Extensions<D> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<D> fmt::Debug for Extensions<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Extensions").field(&self.0.to).finish()
    }
}

impl<D: Description> Extensions<D> {
    /// For the plugin `to`, which is this one, with the version of the description it understands.
    pub fn new(
        to: &'static str,
        version: (u32, u32),
        gate: &Gate,
        hears: impl Fn(&Ctx<'_>, News<D>) + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Shared {
            to,
            version,
            gate: gate.clone(),
            hears: Box::new(hears),
            found: Mutex::default(),
        }))
    }

    /// Hears from now on which plugins come and go. In `load`.
    pub fn listen<P: Send + 'static, M: Mode<P>>(&self, load: &mut Load<P, M>) -> Result<()> {
        let this = self.clone();
        load.on::<event::PluginApiAdded>()
            .handle(move |_, _, api| {
                let version = (api.major(), api.minor());
                if let Some(plugin) = this.0.adds(api.name(), api.plugin()) {
                    this.soon(&plugin, move |this, ctx, plugin| {
                        this.came(ctx, plugin, version);
                    });
                }
                Ok(())
            })?;
        let this = self.clone();
        load.on::<event::PluginApiRemoved>()
            .handle(move |_, _, api| {
                let is_ours = api.major() == this.0.version.0;
                if let Some(plugin) = this.0.adds(api.name(), api.plugin()).filter(|_| is_ours) {
                    this.soon(&plugin, Self::gone);
                }
                Ok(())
            })?;
        Ok(())
    }

    /// Asks the plugins that are there already, and has their answers before it returns. Asks again
    /// whoever gave no good answer, for the operator may have allowed it meanwhile. In
    /// `enable`, and by [`look_soon`](Self::look_soon) after the settings have changed.
    pub fn look(&self, ctx: &Ctx<'_>) {
        let there = match apis() {
            Ok(there) => there,
            Err(problem) => {
                trouble::note("asking what other plugins add", &problem);
                error!("what other plugins add is not known: {problem}");
                return;
            }
        };
        let there: Vec<_> = there
            .into_iter()
            .filter_map(|api| Some((self.0.adds(&api.name, &api.plugin)?, api.version)))
            .collect();
        let is_ours = |(plugin, version): &&(Arc<str>, (u32, u32))| {
            version.0 == self.0.version.0 && self.0.gate.lets(plugin)
        };
        let ours = there.iter().filter(is_ours);
        let still: BTreeSet<_> = ours.map(|(plugin, _)| Arc::clone(plugin)).collect();
        // Not in the head of the loop, which would hold the lock until its end.
        let gone = self.0.found().others(&still);
        for plugin in gone {
            self.gone(ctx, &plugin);
        }
        for (plugin, version) in there {
            let is_known = self.0.found().is_settled(&plugin);
            if is_known || !self.fits(&plugin, version) {
                continue;
            }
            let (ticket, api) = self.0.ask(&plugin);
            match api.call(ctx, &describe::<D>(), ()) {
                // It is in the middle of something.
                Err(Fault::Failed(busy)) if busy.code() == ErrorCode::Busy => {
                    self.ask_later(ctx, &plugin, (ticket, api));
                }
                answer => self.heard(ctx, &plugin, (ticket, api), answer),
            }
        }
    }

    /// [`look`](Self::look) in a task. After the settings have changed, from any thread.
    pub fn look_soon(&self) {
        let this = self.clone();
        let task = scheduler::run_on(Owner::Global, 0, move |ctx| {
            this.look(ctx);
            Ok(())
        });
        if let Err(problem) = task {
            trouble::note("asking what other plugins add", &problem);
            error!("what other plugins add is not asked: {problem}");
        }
    }

    /// Does something on the global owner, so that all news are in one order.
    fn soon(
        &self,
        plugin: &Arc<str>,
        what: impl FnOnce(&Self, &Ctx<'_>, &Arc<str>) + Send + 'static,
    ) {
        let (this, about) = (self.clone(), Arc::clone(plugin));
        let task = scheduler::run_on(Owner::Global, 0, move |ctx| {
            what(&this, ctx, &about);
            Ok(())
        });
        self.report(plugin, task.map(|_| ()));
    }

    fn report(&self, plugin: &str, result: Result<()>) {
        if let Err(problem) = result {
            let to = self.0.to;
            trouble::note("asking what other plugins add", &problem);
            warn!("what {plugin} adds to {to} is not known: {problem}");
        }
    }

    /// Whether this plugin wants to know what another one adds.
    fn fits(&self, plugin: &str, version: (u32, u32)) -> bool {
        let (major, minor) = self.0.version;
        if version.0 != major {
            let (there, to) = (version.0, self.0.to);
            trouble::note("asking what other plugins add", &"another version");
            warn!("{plugin} adds something to {to} with version {there}.x, not {major}.{minor}");
            return false;
        }
        self.0.gate.lets(plugin)
    }

    /// A plugin offers what it adds, for the first time or anew.
    fn came(&self, ctx: &Ctx<'_>, plugin: &Arc<str>, version: (u32, u32)) {
        if self.fits(plugin, version) {
            let asked = self.0.ask(plugin);
            self.ask_later(ctx, plugin, asked);
        }
    }

    /// Its `enable` may still be running, so the question comes in a task of its own.
    fn ask_later(&self, ctx: &Ctx<'_>, plugin: &Arc<str>, (ticket, api): (u64, &'static Api)) {
        let (this, about) = (self.clone(), Arc::clone(plugin));
        let asked = api.call_later(Owner::Global, &describe::<D>(), (), move |ctx, answer| {
            this.heard(ctx, &about, (ticket, api), answer);
            Ok(())
        });
        if let Err(fault) = asked {
            self.heard(ctx, plugin, (ticket, api), Err(fault));
        }
    }

    fn heard(
        &self,
        ctx: &Ctx<'_>,
        plugin: &Arc<str>,
        (ticket, api): (u64, &'static Api),
        answer: std::result::Result<D, Fault>,
    ) {
        let answer = answer.and_then(|adds| {
            let checked = check(&adds).map_err(Error::msg);
            checked.map(|()| adds).map_err(Fault::from)
        });
        let step = self.0.found().heard(plugin, ticket, answer.is_ok());
        if step == Step::Stale {
            return;
        }
        let plugin = Arc::clone(plugin);
        match answer {
            Ok(adds) => (self.0.hears)(ctx, News::Came { plugin, api, adds }),
            Err(fault) => {
                // Whoever is gone again needs no line in the log.
                if !matches!(fault, Fault::Missing(_)) {
                    self.report(&plugin, Err(fault.into()));
                }
                if step == Step::Gone {
                    (self.0.hears)(ctx, News::Gone { plugin });
                }
            }
        }
    }

    fn gone(&self, ctx: &Ctx<'_>, plugin: &Arc<str>) {
        let was_told = self.0.found().gone(plugin);
        if was_told {
            let plugin = Arc::clone(plugin);
            (self.0.hears)(ctx, News::Gone { plugin });
        }
    }
}

impl<D> Shared<D> {
    fn found(&self) -> MutexGuard<'_, Found> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The plugin that adds something with this interface, if it is one for that.
    fn adds(&self, api: &str, plugin: &str) -> Option<Arc<str>> {
        (api.strip_prefix(plugin)?.strip_prefix(':')? == self.to).then(|| plugin.into())
    }

    /// The number of a new question to a plugin, and how to ask it.
    fn ask(&self, plugin: &Arc<str>) -> (u64, &'static Api) {
        let mut found = self.found();
        let api = *found.apis.entry(Arc::clone(plugin)).or_insert_with(|| {
            // Once for each plugin until the server stops, and there are not many.
            let name: &'static str = Box::leak(name(plugin, self.to).into_boxed_str());
            Box::leak(Box::new(Api::new(name, (self.version.0, 0))))
        });
        (found.ask(plugin), api)
    }
}

/// Who adds something, without the server.
#[derive(Debug, Default)]
struct Found {
    questions: u64,
    by_plugin: BTreeMap<Arc<str>, Known>,
    apis: BTreeMap<Arc<str>, &'static Api>,
}

#[derive(Clone, Copy, Debug)]
struct Known {
    /// The last question. Answers to earlier ones no longer count.
    question: u64,
    /// Whether the answer is still to come.
    is_open: bool,
    /// Whether it was told what the plugin adds.
    is_told: bool,
}

/// What follows from an answer.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// The plugin has gone or come anew meanwhile.
    Stale,
    /// Tell what it adds.
    Came,
    /// It adds nothing, and nobody has heard of it.
    Nothing,
    /// It adds nothing any more.
    Gone,
}

impl Found {
    fn ask(&mut self, plugin: &Arc<str>) -> u64 {
        self.questions += 1;
        let question = self.questions;
        let is_told = self.by_plugin.get(plugin).is_some_and(|k| k.is_told);
        let known = Known {
            question,
            is_open: true,
            is_told,
        };
        self.by_plugin.insert(Arc::clone(plugin), known);
        question
    }

    fn heard(&mut self, plugin: &str, question: u64, is_good: bool) -> Step {
        let known = self.by_plugin.get_mut(plugin);
        let Some(known) = known.filter(|known| known.question == question) else {
            return Step::Stale;
        };
        known.is_open = false;
        match (std::mem::replace(&mut known.is_told, is_good), is_good) {
            (_, true) => Step::Came,
            (true, false) => Step::Gone,
            (false, false) => Step::Nothing,
        }
    }

    /// Whether there is nothing to ask: it is told what the plugin adds, or soon will be.
    fn is_settled(&self, plugin: &str) -> bool {
        let known = self.by_plugin.get(plugin);
        known.is_some_and(|known| known.is_open || known.is_told)
    }

    /// Answers whether somebody has heard of it.
    fn gone(&mut self, plugin: &str) -> bool {
        self.by_plugin.remove(plugin).is_some_and(|k| k.is_told)
    }

    /// The known ones beside these.
    fn others(&self, still: &BTreeSet<Arc<str>>) -> Vec<Arc<str>> {
        let known = self.by_plugin.keys();
        known
            .filter(|plugin| !still.contains(*plugin))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(name: &str) -> Arc<str> {
        name.into()
    }

    #[test]
    fn an_interface_adds_something_if_its_name_says_so() {
        let (gate, _) = crate::api::gate::tests::gate();
        let zoo: Extensions<Kinds> = Extensions::new("zoo", (1, 0), &gate, |_, _| {});
        assert_eq!(zoo.0.adds("arctic:zoo", "arctic"), Some(plugin("arctic")));
        for (api, by) in [
            ("arctic", "arctic"),
            ("arctic:shop", "arctic"),
            ("arctic:zoos", "arctic"),
            ("zoo", "zoo"),
            ("zoo:zoo-2", "zoo"),
        ] {
            assert_eq!(zoo.0.adds(api, by), None, "{api}");
        }
        // The same way to ask, however often it is loaded anew.
        let (first, second) = (zoo.0.ask(&plugin("arctic")), zoo.0.ask(&plugin("arctic")));
        assert!(std::ptr::eq(first.1, second.1) && first.0 != second.0);
        assert_eq!(first.1.name(), "arctic:zoo");
    }

    #[test]
    fn whoever_starts_first_and_is_loaded_anew_is_found_once() {
        let (arctic, mut found) = (plugin("arctic"), Found::default());
        // It was there before this plugin, or came later: the same question.
        let first = found.ask(&arctic);
        assert_eq!(found.heard(&arctic, first, true), Step::Came);
        // It is loaded anew, and what it says then counts.
        assert!(found.gone(&arctic) && !found.gone(&arctic));
        let second = found.ask(&arctic);
        assert_eq!(found.heard(&arctic, first, true), Step::Stale);
        assert_eq!(found.heard(&arctic, second, true), Step::Came);
        // It goes before it has answered: nobody has heard of it.
        found.gone(&arctic);
        let third = found.ask(&arctic);
        assert!(!found.gone(&arctic));
        assert_eq!(found.heard(&arctic, third, true), Step::Stale);
    }

    #[test]
    fn a_description_that_fails_leaves_nothing_behind() {
        let (arctic, mut found) = (plugin("arctic"), Found::default());
        let first = found.ask(&arctic);
        assert!(found.is_settled(&arctic));
        assert_eq!(found.heard(&arctic, first, false), Step::Nothing);
        // The next look asks again.
        assert!(!found.is_settled(&arctic));
        assert!(!found.gone(&arctic));
        let (second, _) = (found.ask(&arctic), found.ask(&plugin("tropics")));
        found.heard(&arctic, second, true);
        assert!(found.is_settled(&arctic));
        // It offers something else while it runs, and that is broken.
        let third = found.ask(&arctic);
        assert_eq!(found.heard(&arctic, third, false), Step::Gone);
        assert_eq!(found.others(&[arctic].into()), [plugin("tropics")]);
    }

    soulkit_api::record! {
        /// Animals for the zoo.
        struct Kinds {
            /// Their names.
            names: Vec<String>,
        }
    }

    impl Description for Kinds {
        fn names(&self) -> Vec<&str> {
            self.names.iter().map(String::as_str).collect()
        }
    }

    #[test]
    fn too_much_and_nonsense_are_refused() {
        let kinds = |names: Vec<String>| check(&Kinds { names });
        assert_eq!(kinds(vec!["x".repeat(64); 256]), Ok(()));
        assert!(
            kinds(vec!["x".to_owned(); 257])
                .unwrap_err()
                .contains("257")
        );
        for name in [String::new(), "x".repeat(65), "a\nb".to_owned()] {
            assert!(kinds(vec![name]).unwrap_err().contains("no name"));
        }
    }
}
