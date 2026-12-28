//! Pages of a plugin for a panel: the interface `<id>:panel` that [`docs/panel.md`](https://github.com/hthoene/SoulKit/blob/main/docs/panel.md) describes,
//! made of the settings and the objects a plugin has anyway.
//!
//! | | For |
//! |---|---|
//! | [`Panel`] | the pages of a plugin, tied together |
//! | [`Settings`] | a page made of a [`settings!`](soulkit::settings) |
//! | [`Sections`] | a page with settings under names an admin chooses, such as limits for each group |
//! | [`Table`], [`Objects`], [`Step`] | a page with things that come and go |
//! | [`Did`], [`Panel::works`] | buttons of a thing, and work of them that goes on |
//! | [`Picked`] | several objects somebody has chosen for one button |
//! | [`OwnValues`] | settings that fall back on others, as such things |
//! | [`Import`], [`Export`], [`Bounds`] | buttons for files, and what is needed to read hostile ones |
//! | [`Pages`] | what is offered to other plugins, and to a test |
//!
//! Versions, conflicts, all or nothing, repeated requests, secrets, "saved" only once it is on the
//! disk: all of that is done here. A plugin that has no panel carries none of it, and one that has
//! does nothing until somebody asks: only then its pages are put together.
//!
//! The plugin should be a [concurrent](soulshale_plugin::ConcurrentPlugin) one: a serialized one
//! does nothing else while the server runs a function of it in the background.
//!
//! ```no_run
//! # soulkit::settings! {
//! #     /// Settings.
//! #     struct Zoo {
//! #         /// Animals at once.
//! #         animals: u32 = 10 => soulkit::config::Whole(1, 100),
//! #         api: soulkit::config::Api,
//! #     }
//! # }
//! use std::sync::Arc;
//! use soulkit::config::Current;
//! use soulkit_server::api::Gate;
//! use soulkit_server::panel::{Pages, Panel, Settings};
//! use soulkit_server::sdk::{Concurrent, ConcurrentPlugin, Load, Result, data_dir};
//!
//! struct ZooPlugin {
//!     pages: Pages,
//! }
//!
//! impl ConcurrentPlugin for ZooPlugin {
//!     fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
//!         let (settings, _) = Current::<Zoo>::open(data_dir()?.join("config.toml"));
//!         let settings = Arc::new(settings);
//!         let pages = Panel::new("zoo")
//!             .settings(Settings::new("settings", "Settings", &settings))
//!             .pages();
//!         let gate = Gate::new(move || settings.get(), |settings| &settings.api);
//!         pages.offer(load, &gate)?;
//!         Ok(Self { pages })
//!     }
//! }
//! // In a crate of its own: soulkit_server::sdk::export_plugin!(concurrent ZooPlugin);
//! ```

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use soulkit::config::Section;
use soulkit::message::Message;
use soulkit_api::panel::{
    Asks, Change, Changed, Counts, List, Options, Order, PageInfo, PageText, Person, Press,
    Pressed, Progress, Proposals, Read, Rows, Values,
};
use soulkit_api::{By, Refused};

use soulshale_plugin::calls::PluginKind;

use crate::soon::Pass;

mod earlier;
mod files;
mod find;
mod own;
mod pages;
mod picked;
mod requests;
mod sections;
mod settings;
mod speech;
mod step;
mod table;
#[cfg(test)]
mod tests;
mod values;

pub use files::{
    Bounded, Bounds, Buttons, Download, Export, Files, Import, Plan, Upload, plain_name,
};
pub use find::{Ask, Found};
pub use own::OwnValues;
pub use pages::Pages;
pub use picked::Picked;
pub use sections::Sections;
pub use settings::Settings;
pub(crate) use speech::language;
pub use speech::told;
pub use step::{Ready, Step};
pub use table::{Beside, Objects, Table};

use earlier::Earlier;
use values::{Plugin, Shared};

/// Why something is not done. Nothing has changed.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum No {
    /// It is refused.
    Refused(Refused),
    /// A person should agree to this first.
    Ask(String),
}

impl From<Refused> for No {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused)
    }
}

/// What a [button of an object](Table::does) has done.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Did {
    /// All of it.
    Done(Pressed),
    /// It has begun and goes on by itself. From now on [`Panel::works`] says how far it is.
    Begun,
}

impl From<Pressed> for Did {
    fn from(pressed: Pressed) -> Self {
        Self::Done(pressed)
    }
}

/// Who asks: a plugin, and whoever it does that for.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Asker {
    /// The plugin that calls. The server vouches for it.
    pub plugin: String,
    /// What kind of plugin that is.
    pub kind: PluginKind,
    /// The person, by the word of that plugin.
    pub person: Person,
}

impl Asker {
    pub(crate) const fn new(plugin: String, kind: PluginKind, person: Person) -> Self {
        Self {
            plugin,
            kind,
            person,
        }
    }

    /// As it is told to whoever asks who has changed something: the player, or else the plugin.
    pub fn by(&self) -> By {
        match self.person.player {
            Some(player) if self.person.kind == Asks::Player => By::player(player),
            _ => By::plugin(&*self.plugin),
        }
    }
}

/// The pages of a plugin, in the order of the menu.
#[must_use = "nothing is offered without `pages`"]
pub struct Panel {
    id: String,
    shared: Shared,
    plugin: Plugin,
    pages: Vec<Box<dyn Page>>,
    works: Option<Works>,
    files: Vec<(String, Buttons)>,
    folder: Option<PathBuf>,
}

impl fmt::Debug for Panel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let pages = self.pages.iter().map(|page| &page.info().id);
        f.debug_list().entries(pages).finish()
    }
}

impl Panel {
    /// No pages yet. `id` is that of the plugin.
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            shared: Shared::default(),
            plugin: Plugin::default(),
            pages: Vec::new(),
            works: None,
            files: Vec::new(),
            folder: None,
        }
    }

    /// Runs after each change of settings, beside the tick: what the plugin does after reading them
    /// again.
    pub fn then(mut self, then: impl Fn() + Send + Sync + 'static) -> Self {
        self.plugin.then = Some(Box::new(then));
        self
    }

    /// Writes messages as text for whoever asks: `texts.for_panel(message)`. Without it only the
    /// English texts of `SoulKit` are known.
    pub fn words(mut self, words: impl Fn(&Message) -> String + Send + Sync + 'static) -> Self {
        self.plugin.words = Some(Box::new(words));
        self
    }

    /// Says how far the work is that a [button](Table::does) has begun: `works(plugin, order)` with
    /// the plugin that has pressed it and the number of that request, `None` if there is no such
    /// work. The plugin keeps the work with that number, also over a crash, and its end for a while:
    /// until then the same request is never carried out twice. An end without an
    /// [`answer`](Progress::answer) gets one from its text. Work that heeds
    /// [`cancel`](Order::cancel) says so with [`can_stop`](Progress::can_stop); no other is offered to
    /// be stopped.
    pub fn works(
        mut self,
        works: impl Fn(&str, &Order) -> Option<Progress> + Send + Sync + 'static,
    ) -> Self {
        self.works = Some(Box::new(works));
        self
    }

    /// Adds a page with settings.
    pub fn settings<S: Section>(mut self, mut page: Settings<S>) -> Self {
        self.files.push(page.files());
        self.pages.push(page.page(self.shared.clone()));
        self
    }

    /// Adds a page with objects.
    pub fn table<T: Objects>(mut self, mut page: Table<T>) -> Self {
        self.files.push(page.files());
        self.pages.push(page.page(self.shared.clone()));
        self
    }

    /// Where [files](Import) lie that are on their way, for a test. Otherwise that is `.files` in the
    /// folder of the plugin.
    pub fn folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.folder = Some(folder.into());
        self
    }

    /// The pages, ready to be offered.
    pub fn pages(self) -> Pages {
        let _ = self.shared.plugin.set(self.plugin);
        let files = Files::new(self.files, self.folder);
        Pages::new(self.id, self.shared, self.pages, self.works, files)
    }
}

/// How something is to be done.
#[allow(
    clippy::struct_excessive_bools,
    reason = "they have nothing to do with each other"
)]
#[derive(Clone, Copy, Debug)]
struct How<'a> {
    who: &'a Asker,
    /// Only look whether it would work.
    is_dry: bool,
    /// A person has said yes.
    is_agreed: bool,
    /// Somebody looks at it until it is saved.
    is_waited_for: bool,
    /// No files.
    is_on_tick: bool,
    /// What the changes before these would make. Only while nothing is carried out.
    earlier: Option<&'a Earlier>,
}

impl<'a> How<'a> {
    const fn new(who: &'a Asker) -> Self {
        Self {
            earlier: None,
            who,
            is_dry: false,
            is_agreed: false,
            is_waited_for: false,
            is_on_tick: false,
        }
    }
}

/// Says in the end why something is not on the disk after all.
type Unsaved = Box<dyn FnOnce() -> Option<String> + Send>;
type Works = Box<dyn Fn(&str, &Order) -> Option<Progress> + Send + Sync>;
type Undo = Box<dyn FnOnce() -> bool + Send>;

/// What a page has done.
struct Applied {
    /// One for each change, in their order.
    done: Vec<Changed>,
    /// What counts later, in the same order; empty: nothing.
    counts: Vec<std::collections::BTreeMap<String, Counts>>,
    /// If it is only looked at: what the page would hold.
    planned: Option<earlier::Planned>,
    /// Takes it back. Answers whether that went well.
    undo: Option<Undo>,
    /// What has to be written yet.
    passes: Vec<Pass>,
    /// Asked once all of that is written.
    unsaved: Vec<Unsaved>,
}

impl Applied {
    const fn new(done: Vec<Changed>) -> Self {
        Self {
            done,
            counts: Vec::new(),
            planned: None,
            undo: None,
            passes: Vec::new(),
            unsaved: Vec::new(),
        }
    }
}

/// A page, whatever it is about.
trait Page: Send + Sync {
    fn info(&self) -> &PageInfo;
    fn text(&self) -> PageText;
    /// Whether it needs `list`, `options` or `do`.
    fn has(&self, function: &str) -> bool;
    /// Whether changing it does. Then that never happens on a tick.
    fn touches_files(&self) -> bool;
    /// Whether looking at it does, and it knows no way without. Then nobody can on a tick.
    fn only_from_files(&self) -> bool {
        false
    }
    /// Whether it needs this ability.
    fn can(&self, ability: &str) -> bool;
    /// Whether this is a button for several objects.
    fn is_for_chosen(&self, button: &str) -> bool {
        let _ = button;
        false
    }
    fn read(&self, read: &Read, how: How<'_>) -> Result<Values, Refused>;
    /// At most `most` rows.
    fn list(&self, list: List, most: usize, who: &Asker) -> Result<Rows, Refused>;
    fn options(&self, options: &Options, who: &Asker) -> Result<Proposals, Refused>;
    fn press(&self, press: &Press, how: How<'_>) -> Result<Did, No>;
    /// What has to be written yet, if a button, or somebody else a moment ago, has asked for it.
    fn pending(&self) -> Option<Pass> {
        None
    }
    /// All of the changes or none, each with its place in the request.
    fn apply(&self, changes: Vec<(usize, Change)>, how: How<'_>) -> Result<Applied, No>;
}

/// The pages as `Arc`, for work in the background.
type All = Arc<[Box<dyn Page>]>;
