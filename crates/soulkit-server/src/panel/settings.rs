//! A page with the settings of a plugin.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, OnceLock};

use soulkit::config::{self, Current, Entry, NotApplied, Part, Plain, Section, Setting, Shown};
use soulkit::files::Problem;
use soulkit::message::Message;
use soulkit_api::panel::{
    At, Block, Change, Changed, Choice, Counts, List, Mark, Options, Origin, PageInfo, PageText,
    Press, Pressed, Proposals, Read, Rows, Shape, Stamped, UNSAVED, Values,
};
use soulkit_api::{Reason, Refused, Version};
use soulshale_plugin::calls::Data;

use super::files::{Buttons, Export, Import};
use super::speech::{no, told};
use super::values::{
    Extras, Shared, Wrongs, cut, help, made_of, not_allowed, title, unsaved, unwritten,
};
use super::{Applied, Asker, Did, How, No, Page};

/// Id, title, and the sections in it with their titles.
type Group = (String, String, Vec<(String, String)>);
type Custom = Box<dyn Fn(Block) -> Block + Send + Sync>;
/// A value that is worked out of the settings.
type Compute<S> = Box<dyn Fn(&S) -> Data + Send + Sync>;
type Check<S> = Box<dyn Fn(&S) -> Vec<Problem> + Send + Sync>;

/// A page with all settings of a plugin. Names, ranges, explanations, defaults and marks come from
/// [`settings!`](soulkit::settings), so there is nothing more to write. Sections of a
/// [`Named`](config::Named) are not on it; they have a page of their own, [`Sections`](super::Sections).
///
/// ```
/// # let folder = soulkit::testing::folder("panel-settings-example");
/// use std::sync::Arc;
/// use soulkit::config::{Current, Whole};
/// use soulkit_api::panel::testing::Trial;
/// use soulkit_server::panel::{Panel, Settings};
///
/// soulkit::settings! {
///     /// Settings of the zoo.
///     struct Zoo {
///         /// Animals at once.
///         animals: u32 = 10 => Whole(1, 100); mark(normal),
///     }
/// }
///
/// let (settings, _) = Current::<Zoo>::open(folder.join("config.toml"));
/// let settings = Arc::new(settings);
/// let panel = Panel::new("zoo").settings(Settings::new("settings", "Settings", &settings));
/// assert_eq!(Trial::new(&panel.pages()).run().values, 1);
/// assert_eq!(settings.get().animals, 10);
/// ```
#[must_use = "a page belongs into a `Panel`"]
pub struct Settings<S> {
    info: PageInfo,
    current: Arc<Current<S>>,
    groups: Vec<Group>,
    custom: Vec<(String, Custom)>,
    extras: Extras,
    computed: Vec<(Block, Compute<S>)>,
    check: Option<Check<S>>,
}

impl<S> fmt::Debug for Settings<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Settings").field(&self.info).finish()
    }
}

impl<S: Section> Settings<S> {
    /// A page with this name for ever, and this title for people.
    pub fn new(id: &str, title: &str, current: &Arc<Current<S>>) -> Self {
        let mut info = PageInfo::new(id, title);
        info.help = Some(help(S::ABOUT));
        Self {
            info,
            current: Arc::clone(current),
            groups: Vec::new(),
            custom: Vec::new(),
            extras: Extras::default(),
            computed: Vec::new(),
            check: None,
        }
    }

    /// Changes what the menu says of the page.
    pub fn info(mut self, change: impl FnOnce(&mut PageInfo)) -> Self {
        change(&mut self.info);
        self
    }

    /// Puts sections that belong together under one title, so that people find them among many. Each
    /// is named by its key, with its own title. They stand in the order of the file, and sections in no
    /// group behind all groups. `id` is for ever.
    pub fn group<'t>(
        mut self,
        id: &str,
        title: &str,
        sections: impl IntoIterator<Item = (&'t str, &'t str)>,
    ) -> Self {
        let own = |(path, title): (&str, &str)| (path.to_owned(), title.to_owned());
        let sections = sections.into_iter().map(own).collect();
        self.groups
            .push((id.to_owned(), title.to_owned(), sections));
        self
    }

    /// Says more about a setting than `settings!` can.
    pub fn field(
        mut self,
        key: &str,
        more: impl Fn(Block) -> Block + Send + Sync + 'static,
    ) -> Self {
        self.custom.push((key.to_owned(), Box::new(more)));
        self
    }

    /// Proposes values. Off the tick or on it, so from memory.
    pub fn options(
        mut self,
        key: &str,
        propose: impl Fn(&Options) -> Vec<Choice> + Send + Sync + 'static,
    ) -> Self {
        self.extras
            .options
            .insert(key.to_owned(), Box::new(propose));
        self.field(key, Block::options)
    }

    /// Refuses settings that hold only together with something else, such as with other files, as
    /// [`Current::reload_with`] does: `check` gets them as they would be, before anything is written,
    /// and answers what is wrong then. It must not change them itself.
    pub fn check(mut self, check: impl Fn(&S) -> Vec<Problem> + Send + Sync + 'static) -> Self {
        self.check = Some(Box::new(check));
        self
    }

    /// Adds something in front of the settings that has no value, such as a text.
    pub fn block(mut self, block: Block) -> Self {
        self.extras.blocks.push(block);
        self
    }

    /// Adds a [button](Block::button). `run` answers at once, off the tick or on it.
    pub fn button(
        mut self,
        block: Block,
        run: impl Fn(&Press) -> Result<Pressed, No> + Send + Sync + 'static,
    ) -> Self {
        self.extras.button(block, Box::new(run));
        self
    }

    /// Adds a value behind the settings that is worked out of those with the keys `needs`, such as how
    /// much memory they take. Nobody can change it. While somebody types another value into one of
    /// these, a panel can ask what it would be: `make` gets the settings as they would be then. It
    /// answers from memory, at any time, and changes nothing.
    pub fn computed(
        mut self,
        block: Block,
        needs: &[&str],
        make: impl Fn(&S) -> Data + Send + Sync + 'static,
    ) -> Self {
        self.computed.push((made_of(block, needs), Box::new(make)));
        self
    }

    /// Adds a button that takes a [file](Import).
    pub fn import(mut self, import: Import) -> Self {
        self.extras.import(import);
        self
    }

    /// Adds a button that gives a [file](Export).
    pub fn export(mut self, export: Export) -> Self {
        self.extras.export(export);
        self
    }

    /// The buttons for files and the page they are on.
    pub(super) fn files(&mut self) -> (String, Buttons) {
        let files = std::mem::take(&mut self.extras.files);
        (self.info.id.clone(), files)
    }

    pub(super) fn page(self, shared: Shared) -> Box<dyn Page> {
        Box::new(SettingsPage {
            defaults: OnceLock::new(),
            info: self.info,
            current: self.current,
            groups: self.groups,
            custom: self.custom,
            extras: self.extras,
            computed: self.computed,
            check: self.check,
            shared,
        })
    }
}

/// All settings with their whole keys.
pub(super) fn keys(parts: &[Part]) -> Vec<(String, Entry)> {
    let of = |part: &Part| -> Vec<_> {
        let entries = part.entries.iter();
        entries
            .map(|entry| (part.key(entry), entry.clone()))
            .collect()
    };
    parts.iter().flat_map(of).collect()
}

/// Whether this belongs to a section whose name an admin has chosen, which is an object of a page
/// of [`Sections`](super::Sections).
fn is_named(key: &str, parts: &[Part]) -> bool {
    let mut named = parts.iter().filter(|part| part.is_listed);
    named.any(|part| is_within(key, &part.path))
}

/// Whether a key is that of a table or stands below it.
fn is_within(key: &str, table: &str) -> bool {
    let below = key.strip_prefix(table);
    below.is_some_and(|below| below.is_empty() || below.starts_with('.'))
}

struct SettingsPage<S> {
    info: PageInfo,
    current: Arc<Current<S>>,
    /// As TOML, from the first question on.
    defaults: OnceLock<BTreeMap<String, String>>,
    groups: Vec<Group>,
    custom: Vec<(String, Custom)>,
    extras: Extras,
    computed: Vec<(Block, Compute<S>)>,
    check: Option<Check<S>>,
    shared: Shared,
}

fn shape(of: &config::Shape) -> Shape {
    match of {
        config::Shape::Switch => Shape::yes_no(),
        config::Shape::Whole { from, to, .. } => Shape::whole(*from, *to),
        config::Shape::Decimal { from, to, .. } => Shape::decimal(*from, *to),
        config::Shape::Text {
            least,
            most,
            markup,
            ..
        } => {
            let text = Shape::text(*least, *most);
            markup.map_or_else(|| text.clone(), |markup| text.clone().markup(markup))
        }
        config::Shape::Word { words, .. } => {
            Shape::word(words.iter().map(|word| Choice::new(&**word)))
        }
        config::Shape::Id => Shape::id(None),
        config::Shape::Color => Shape::color(false),
        config::Shape::Style => Shape::color(true),
        config::Shape::List { of, most, .. } => Shape::list(shape(of), *most),
        config::Shape::Table { of, most, .. } => Shape::map(shape(of), *most),
        // A length of time, and what a later version of the settings knows.
        _ => Shape::checked(),
    }
}

/// Whether the page has the value as it stands in the file.
fn is_checked(shape: &config::Shape) -> bool {
    match shape {
        // Its text without the quotes.
        config::Shape::Span => false,
        config::Shape::List { of, .. } | config::Shape::Table { of, .. } => {
            **of == config::Shape::Span || is_checked(of)
        }
        shape => self::shape(shape).name() == "checked",
    }
}

fn data(plain: Plain) -> Option<Data> {
    Some(match plain {
        Plain::Switch(is) => is.into(),
        Plain::Whole(number) => Data::Int(number),
        Plain::Decimal(number) => number.into(),
        Plain::Text(text) => text.into(),
        Plain::List(all) => Data::List(all.into_iter().map(data).collect::<Option<_>>()?),
        Plain::Table(all) => {
            let one = |(name, one)| Some((name, data(one)?));
            Data::Fields(all.into_iter().map(one).collect::<Option<_>>()?)
        }
        _ => return None,
    })
}

/// A value of the file as the page has it. What only its rule knows stays as it stands there.
pub(super) fn from_toml(shape: &config::Shape, toml: &str) -> Data {
    let known = if is_checked(shape) {
        None
    } else {
        Plain::read(toml).and_then(data)
    };
    known.unwrap_or_else(|| toml.into())
}

fn plain(value: &Data) -> Option<Plain> {
    Some(match value {
        Data::Bool(is) => Plain::Switch(*is),
        Data::Int(number) => Plain::Whole(*number),
        Data::Float(number) => Plain::Decimal(*number),
        Data::Text(text) => Plain::Text(text.clone()),
        Data::List(all) => Plain::List(all.iter().map(plain).collect::<Option<_>>()?),
        Data::Fields(all) => {
            let one = |(name, one): (&String, &Data)| Some((name.clone(), plain(one)?));
            Plain::Table(all.iter().map(one).collect::<Option<_>>()?)
        }
        _ => return None,
    })
}

pub(super) fn to_toml(shape: &config::Shape, value: &Data) -> Option<String> {
    match value {
        // As it was sent, and so that no value can be more than one.
        Data::Text(toml) if is_checked(shape) => Some(toml.clone()),
        value => plain(value).map(|plain| plain.write()),
    }
}

/// What a setting says of itself, without its default.
pub(super) fn block(key: &str, entry: &Entry) -> Block {
    let marks = &entry.marks;
    let name = marks
        .title
        .map_or_else(|| title(&entry.name), str::to_owned);
    let shape = if is_checked(&entry.shape) {
        Shape::checked()
    } else {
        shape(&entry.shape)
    };
    let mut block = Block::field(key, name, shape).help(help(entry.about));
    // Without one it stays without one, and counts as power.
    block = match marks.mark {
        Some(config::Mark::Normal) => block.mark(Mark::Normal),
        Some(config::Mark::Careful) => block.mark(Mark::Careful),
        Some(config::Mark::Private) => block.mark(Mark::Private),
        Some(config::Mark::Locked) => block.mark(Mark::Locked),
        _ => block,
    };
    if let Some(unit) = marks.unit {
        block = block.unit(unit);
    }
    if let Some(none) = entry.none() {
        block = block.none(from_toml(&entry.shape, none));
    }
    if let Some(counts) = counts(entry) {
        block = block.counts(counts);
    }
    if marks.is_secret {
        block = block.secret();
    }
    block
}

impl<S: Section> SettingsPage<S> {
    fn default_of(&self, key: &str) -> Option<&String> {
        let all = self.defaults.get_or_init(|| {
            let defaults = keys(&S::default().parts("")).into_iter();
            defaults.map(|(key, entry)| (key, entry.value)).collect()
        });
        all.get(key)
    }

    fn block(&self, key: &str, entry: &Entry) -> Block {
        let mut block = block(key, entry);
        if !entry.marks.is_secret
            && let Some(default) = self.default_of(key)
        {
            block = block.default(from_toml(&entry.shape, default));
        }
        let custom = self.custom.iter().filter(|(of, _)| of == key);
        custom.fold(block, |block, (_, more)| more(block))
    }

    /// Without those of sections whose names an admin chooses.
    fn own(&self, mut all: Vec<Setting>) -> Vec<Setting> {
        let parts = self.current.get().parts("");
        all.retain(|one| !is_named(&one.key, &parts));
        all
    }

    fn data(entry: &Entry) -> Data {
        from_toml(&entry.shape, &entry.value)
    }

    fn version(&self, setting: &Setting) -> Version {
        let is_secret = setting.entry().is_some_and(|entry| entry.marks.is_secret);
        let (live, stored) = (setting.live.as_ref(), setting.stored.as_ref());
        let both = [live, stored].map(|entry| entry.map_or(Data::Null, Self::data));
        let [live, _] = &both;
        // So whoever has not seen an edit by hand cannot write over it.
        let value = if setting.is_same() {
            live.clone()
        } else {
            Data::List(both.into())
        };
        self.shared.version(Some(&value), is_secret)
    }

    fn stamp(&self, setting: &Setting) -> Stamped {
        let version = self.version(setting);
        // Written by hand: as soon as it is read.
        let counts = || setting.entry().and_then(counts).unwrap_or(Counts::Reload);
        let later = (!setting.is_same()).then(counts);
        if let Some(Shown::Secret { .. }) = setting.entry().map(Entry::shown) {
            let is_set = |entry: &Option<Entry>| {
                let shown = entry.as_ref().map(Entry::shown);
                matches!(shown, Some(Shown::Secret { is_set: true, .. }))
            };
            let mut stamped = Stamped::secret(is_set(&setting.live), version);
            stamped.set_stored = later.as_ref().map(|_| is_set(&setting.stored));
            stamped.counts = later;
            return stamped;
        }
        let mut stamped = Stamped::missing();
        stamped.counts = later;
        stamped.version = version;
        stamped.value = setting.live.as_ref().map(Self::data);
        if !setting.is_same() {
            stamped.stored = setting.stored.as_ref().map(Self::data);
        }
        let live = setting.live.as_ref().map(|entry| &entry.value);
        if setting.is_same() && live.is_some() && live == self.default_of(&setting.key) {
            stamped.from = Some(Origin::Default);
        }
        stamped
    }

    /// Which of these values are others by now than whoever names them has seen.
    fn compare<'w>(
        &self,
        seen: impl IntoIterator<Item = (&'w Seen, &'w Setting)>,
        wrongs: &mut Wrongs,
    ) {
        for (one, now) in seen {
            let version = self.version(now);
            if version == one.version {
                continue;
            }
            let stands = now.stored.as_ref().or(now.live.as_ref());
            let shown = stands
                .filter(|entry| !entry.marks.is_secret)
                .map(Self::data);
            let by = self.shared.last(&self.info.id, None, Some(&one.key));
            wrongs.conflict(At::new(one.index).path(&*one.key).now(shown, version), by);
        }
    }

    /// The settings a request names, as TOML, each with its place in it.
    fn wanted(&self, changes: &[(usize, Change)]) -> Result<Vec<Wanted>, Refused> {
        let known = self.own(self.current.settings_in_memory()).into_iter();
        let known: BTreeMap<_, _> = known.filter_map(|one| Some((one.key, one.live?))).collect();
        let mut wanted: Vec<Wanted> = Vec::new();
        let mut wrongs = Wrongs::default();
        let mut all_seen = Vec::new();
        for (index, change) in changes {
            let only_set =
                change.make.is_none() && change.remove.is_none() && change.object.is_none();
            if !only_set {
                let text = "settings are always there: nothing can be made or removed";
                return Err(Refused::new(Reason::Invalid, text).at_places(vec![At::new(*index)]));
            }
            let others = change.unset.iter().flatten().map(|(path, _)| path);
            let lists = change
                .add
                .iter()
                .chain(&change.take)
                .flatten()
                .map(|(path, _)| path);
            for path in others.chain(lists) {
                wrongs.invalid(At::new(*index).path(path).text("it can only be set"));
            }
            for (path, set) in change.set.iter().flatten() {
                let at = At::new(*index).path(path);
                let is_computed = |(block, _): &(Block, _)| block.path() == Some(path);
                if self.computed.iter().any(is_computed) {
                    wrongs.invalid(at.text(told(&Message::new("common.panel.derived"))));
                    continue;
                }
                let Some(entry) = known.get(path) else {
                    let refused = Refused::not_found(&format!("setting {path}"));
                    return Err(refused.at_places(vec![at]));
                };
                let seen = Seen {
                    index: *index,
                    version: set.version.clone(),
                    key: path.clone(),
                };
                all_seen.push(seen.clone());
                let block = self.block(path, entry);
                if block.is_locked() {
                    wrongs.invalid(at.text(told(&Message::new("common.panel.only-file"))));
                    continue;
                }
                let toml = to_toml(&entry.shape, &set.value);
                match (block.check_own(&set.value), toml) {
                    (Err(wrong), _) => wrongs.invalid(at.text(told(&wrong.message()))),
                    (_, None) => {
                        wrongs.invalid(at.text(told(&Message::new("common.panel.not-for-file"))));
                    }
                    (_, Some(toml)) => wanted.push(Wanted { seen, toml }),
                }
            }
        }
        if !wrongs.is_empty() {
            // Whoever has seen something old hears that first, and not what is wrong with the rest.
            let now = self.current.settings();
            let now = now.map_or_else(|_| self.current.settings_in_memory(), |(all, _)| all);
            let seen = all_seen.iter().filter_map(|seen| {
                let now = now.iter().find(|one| one.key == seen.key)?;
                Some((seen, now))
            });
            self.compare(seen, &mut wrongs);
        }
        wrongs.end()?;
        Ok(wanted)
    }

    /// Works out what is asked for, of the settings as they are or as they would be.
    fn compute(&self, read: &Read, values: &mut BTreeMap<String, Stamped>) -> Result<(), Refused> {
        let settings = match &read.with {
            Some(typed) => Arc::new(self.typed(typed)?),
            None => self.current.get(),
        };
        for (block, make) in &self.computed {
            let path = block.path().unwrap_or_default();
            let paths = read.paths.as_ref();
            if paths.is_none_or(|paths| paths.iter().any(|one| one == path)) {
                let value = make(&settings);
                values.insert(path.to_owned(), self.shared.stamp(block, Some(&value)));
            }
        }
        Ok(())
    }

    /// The settings as they would be with these values.
    fn typed(&self, typed: &BTreeMap<String, Data>) -> Result<S, Refused> {
        let known = self.own(self.current.settings_in_memory()).into_iter();
        let known: BTreeMap<_, _> = known.filter_map(|one| Some((one.key, one.live?))).collect();
        let computed = |path: &str| {
            let mut computed = self.computed.iter().map(|(block, _)| block);
            computed.find(|block| block.path() == Some(path)).cloned()
        };
        let block = |path: &str| {
            let entry = known.get(path).map(|entry| self.block(path, entry));
            entry.or_else(|| computed(path))
        };
        let typed = unsaved(typed, block)?
            .into_iter()
            .filter_map(|(path, value)| {
                let toml = to_toml(&known.get(path)?.shape, value?)?;
                Some((path.clone(), toml))
            });
        let settings = self.current.preview(&typed.collect::<Vec<_>>());
        settings.ok_or_else(not_allowed)
    }

    /// The refusal of values that are not allowed.
    fn invalid(problems: &[Problem], wanted: &[Wanted]) -> Refused {
        let mut wrongs = Wrongs::default();
        for problem in problems {
            // It can be about one entry of a value.
            let mut wanted = wanted.iter().map(|one| &one.seen);
            let one = wanted.find(|one| is_within(&problem.key, &one.key));
            let (index, key) = one.map_or((0, &problem.key), |one| (one.index, &one.key));
            let at = At::new(index).path(&**key);
            wrongs.invalid(at.text(told(&problem.what)));
        }
        wrongs.end().err().unwrap_or_else(not_allowed)
    }

    fn refused(why: NotApplied<Refused>, wanted: &[Wanted]) -> Refused {
        match why {
            NotApplied::Refused(refused) => refused,
            NotApplied::Unknown(key) => Refused::not_found(&format!("setting {key}")),
            NotApplied::Wrong(problems) => Self::invalid(&problems, wanted),
            NotApplied::File(problems) => unwritten(&problems),
            _ => no(
                Reason::NotSaved,
                &Message::new("common.panel.settings-fixed"),
            ),
        }
    }
}

/// A setting that is to be another one.
struct Wanted {
    seen: Seen,
    toml: String,
}

/// A setting somebody has seen, by the place in the request.
#[derive(Clone)]
struct Seen {
    index: usize,
    version: Version,
    key: String,
}

/// When a new value counts, if not at once.
const fn counts(entry: &Entry) -> Option<Counts> {
    match entry.marks.counts {
        config::Counts::Reload => Some(Counts::Reload),
        config::Counts::Restart => Some(Counts::Restart),
        _ => None,
    }
}

impl<S: Section> Page for SettingsPage<S> {
    fn info(&self) -> &PageInfo {
        &self.info
    }

    fn text(&self) -> PageText {
        let mut blocks = self.extras.blocks.clone();
        let parts = self.current.get().parts("");
        let mut groups: Vec<Vec<Block>> = self.groups.iter().map(|_| Vec::new()).collect();
        for part in parts.iter().filter(|part| !is_named(&part.path, &parts)) {
            let entries = part.entries.iter();
            let fields = entries.map(|entry| self.block(&part.key(entry), entry));
            if part.path.is_empty() {
                blocks.extend(fields);
                continue;
            }
            if part.entries.is_empty() {
                continue;
            }
            let mut place = None;
            let mut name = title(part.path.rsplit('.').next().unwrap_or_default());
            for (group, (.., sections)) in groups.iter_mut().zip(&self.groups) {
                let mut sections = sections.iter();
                let is_in = |(path, _): &&(String, String)| is_within(&part.path, path);
                if let Some((path, title)) = sections.find(is_in) {
                    if *path == part.path {
                        name.clone_from(title);
                    }
                    place = Some(group);
                    break;
                }
            }
            let section = Block::section(&*part.path, name, fields).help(help(part.about));
            place.unwrap_or(&mut blocks).push(section);
        }
        let groups = self.groups.iter().zip(groups);
        let filled = groups.filter(|(_, sections)| !sections.is_empty());
        let group = filled.map(|((id, title, _), sections)| {
            Block::section(format!("group-{id}"), &**title, sections)
        });
        let group: Vec<_> = group.collect();
        // What nobody has put into a group stands behind them.
        let first = self.extras.blocks.len()
            + parts
                .iter()
                .filter(|part| part.path.is_empty())
                .map(|part| part.entries.len())
                .sum::<usize>();
        blocks.splice(first..first, group);
        blocks.extend(self.computed.iter().map(|(block, _)| block.clone()));
        PageText::new(blocks)
    }

    fn has(&self, function: &str) -> bool {
        match function {
            "list" => false,
            "options" => !self.extras.options.is_empty(),
            _ => self.extras.has_buttons(),
        }
    }

    fn touches_files(&self) -> bool {
        true
    }

    fn can(&self, ability: &str) -> bool {
        ability == UNSAVED && !self.computed.is_empty()
    }

    fn read(&self, read: &Read, how: How<'_>) -> Result<Values, Refused> {
        if read.object.is_some() {
            return Err(Refused::not_found("object on this page"));
        }
        let all = if how.is_on_tick {
            self.current.settings_in_memory()
        } else {
            // A file nobody can read holds nothing new.
            let read = self.current.settings();
            read.map_or_else(|_| self.current.settings_in_memory(), |(all, _)| all)
        };
        let all = self.own(all);
        let live = all.iter().filter(|one| one.live.is_some());
        let values = live.map(|one| (one.key.clone(), self.stamp(one)));
        let mut values: BTreeMap<_, _> = values.collect();
        self.compute(read, &mut values)?;
        cut(values, read.paths.as_deref(), read.after.as_deref())
    }

    fn list(&self, _: List, _: usize, _: &Asker) -> Result<Rows, Refused> {
        Err(Refused::not_found("list on this page"))
    }

    fn options(&self, options: &Options, _: &Asker) -> Result<Proposals, Refused> {
        self.extras.propose(options)
    }

    fn press(&self, press: &Press, _: How<'_>) -> Result<Did, No> {
        Ok(self.extras.press(press)?.into())
    }

    fn apply(&self, changes: Vec<(usize, Change)>, how: How<'_>) -> Result<Applied, No> {
        let wanted = self.wanted(&changes)?;
        let values = wanted
            .iter()
            .map(|one| (one.seen.key.clone(), one.toml.clone()));
        let values: Vec<_> = values.collect();
        let compare = |now: &[Setting]| {
            let mut wrongs = Wrongs::default();
            self.compare(wanted.iter().map(|one| &one.seen).zip(now), &mut wrongs);
            wrongs.end()?;
            // What is not allowed by itself is refused afterwards.
            let new = self.check.as_ref().zip(self.current.preview(&values));
            let mut wrong = new.map(|(check, new)| check(&new)).unwrap_or_default();
            wrong.retain(|problem| !problem.is_notice());
            if wrong.is_empty() {
                Ok(())
            } else {
                Err(Self::invalid(&wrong, &wanted))
            }
        };
        let applied = if how.is_dry {
            self.current.try_apply(&values, compare)
        } else {
            self.current.apply(&values, compare)
        };
        let applied = applied.map_err(|why| Self::refused(why, &wanted))?;
        let mut done = Vec::new();
        let mut later = Vec::new();
        for (index, change) in &changes {
            let mut changed = Changed::new(&*change.page, None);
            let mut counting = BTreeMap::new();
            let settings = applied.before.iter().zip(&applied.after);
            for (one, (before, after)) in wanted.iter().map(|one| &one.seen).zip(settings) {
                if one.index != *index {
                    continue;
                }
                let old = before.stored.as_ref().or(before.live.as_ref());
                if let Some(old) = old.filter(|entry| !entry.marks.is_secret) {
                    changed.before.insert(one.key.clone(), Self::data(old));
                }
                changed.values.insert(one.key.clone(), self.stamp(after));
                if let Some(counts) = after.entry().and_then(counts) {
                    counting.insert(one.key.clone(), counts);
                }
            }
            done.push(changed);
            later.push(counting);
        }
        let mut answer = Applied::new(done);
        answer.counts = later;
        if how.is_dry {
            let planned = self.current.preview(&values);
            answer.planned = planned.map(|settings| Arc::new(settings) as _);
            return Ok(answer);
        }
        if !applied.unsaved.is_empty() {
            let keys = applied.unsaved.join(", ");
            let text = told(&Message::new("common.panel.no-place").arg(keys));
            answer.unsaved.push(Box::new(move || Some(text)));
        }
        self.shared.then();
        let old = applied.before.into_iter().filter_map(|one| {
            let entry = one.stored.or(one.live)?;
            Some((one.key, entry.value))
        });
        let old: Vec<_> = old.collect();
        let (current, shared) = (Arc::clone(&self.current), self.shared.clone());
        let ours = applied.after;
        answer.undo = Some(Box::new(move || {
            let is_ours = |now: &[Setting]| if *now == *ours { Ok(()) } else { Err(()) };
            let is_back = current.apply(&old, is_ours).is_ok();
            shared.then();
            is_back
        }));
        Ok(answer)
    }
}
