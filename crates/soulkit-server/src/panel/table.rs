//! A page with objects of a plugin.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, PoisonError, RwLock};

use soulkit::message::Message;
use soulkit_api::panel::{
    At, Block, CHOSEN, Change, Changed, Choice, Column, Counts, List, Making, Mark, Noun, Options,
    PageInfo, PageText, Press, Pressed, Proposals, Read, Row, Rows, Sequence, Shape, Stamped,
    UNSAVED, Values, Verb,
};
use soulkit_api::{Fields, Reason, Refused, Unknown, Value as _};
use soulshale_plugin::calls::Data;

use super::files::{Buttons, Export, Import};
use super::find::{Ask, Found};
use super::pages::in_background;
use super::picked::{self, Picked};
use super::speech::{no, no_object, told};
use super::step::{Ready, Rules, Step, held};
use super::values::{
    Extras, FULL, Shared, cut, help, made_of, not_allowed, shorten, title, typed, unsaved,
};
use super::{Applied, Asker, Did, How, No, Page};
use crate::soon::{Pass, Passed, Soon};

/// Things of a plugin that come and go, such as warps. The plugin keeps them as it likes; here it
/// says how they are listed, read and changed.
pub trait Objects: Send + Sync + 'static {
    /// One of them, a [`record!`](soulkit_api::record) with the values a page shows. Its fields are
    /// the paths, for ever. It holds everything that must not get lost: a removal that has to be
    /// taken back makes the object again from it. What nobody shall change gets
    /// [`Mark::Locked`].
    type Object: Fields + Clone + Send + Sync + 'static;

    /// Those that are asked for. Usually `ask.find(…)` with all of them, from the state in memory.
    /// Whoever does without heeds everything in [`Ask::list`], also `skip`.
    fn list(&self, ask: &Ask) -> Found<Self::Object>;

    /// The one with this name.
    fn get(&self, name: &str) -> Option<Self::Object>;

    /// Changes them, all or nothing; see [`Step`] for how. Before a request with several pages is
    /// carried out, each is asked whether it would work. Then nothing has changed yet: a rule that
    /// looks at objects of another page, such as whether a category exists, asks
    /// [`Step::earlier`] as well.
    fn apply(&self, step: &mut Step<Self::Object>) -> Result<(), No>;

    /// What writes them. It is asked after each change, and the answer says "saved" once it has
    /// done its work. `None`: each change is on the disk as soon as [`apply`](Self::apply) is over.
    fn saving(&self) -> Option<&Soon>;

    /// Whether looking at them and changing them reads or writes files. Then neither ever happens on
    /// a tick.
    fn touches_files(&self) -> bool {
        false
    }

    /// The name of a new object, if it is not simply the one somebody has typed, such as one with
    /// the world in front. `None`: it is.
    fn name_new(&self, typed: &str, values: &BTreeMap<String, Data>) -> Option<String> {
        let _ = (typed, values);
        None
    }

    /// What there is to say of an object beside its own values.
    fn beside(&self, name: &str) -> Beside {
        let _ = name;
        Beside::default()
    }

    /// Whether somebody may look at them at all. Without this it is the panel that decides, which
    /// asks its people for that in any case.
    fn may_see(&self, who: &Asker) -> bool {
        let _ = who;
        true
    }

    /// Whether somebody may look at this one, on a page they [may see](Self::may_see).
    /// [`list`](Self::list) leaves those out by itself that [`Ask::who`] may not read.
    fn may_read(&self, who: &Asker, name: &str) -> bool {
        let _ = (who, name);
        true
    }

    /// Why an object that was changed is not on the disk although [`saving`](Self::saving) has done
    /// its work, such as when somebody has edited the file by hand and it is left alone. Asked once
    /// for each change; the answer is then `unsaved` and not "saved".
    fn unsaved(&self, name: &str) -> Option<String> {
        let _ = name;
        None
    }

    /// The name for people, if that is another one.
    fn title(&self, name: &str, object: &Self::Object) -> Option<String> {
        let _ = (name, object);
        None
    }

    /// More about it for people, such as where it is.
    fn help(&self, name: &str, object: &Self::Object) -> Option<String> {
        let _ = (name, object);
        None
    }
}

/// What there is to say of an object beside the values it has itself.
#[derive(Clone, Debug, Default)]
pub struct Beside {
    /// What holds where it has no value of its own: that [comes from above](soulkit_api::panel::Origin::Above).
    pub above: BTreeMap<String, Data>,
    /// Values that are in force although the object has others, or none, because somebody has edited
    /// the file: these count after a reload. `None`: nothing of its own is in force there.
    pub live: BTreeMap<String, Option<Data>>,
    /// What follows from other values, such as a size. A list can still be sorted by it. It has a
    /// block with [`Mark::Locked`], and is no part of the object, or taking back a change would not
    /// find the object as it was.
    pub derived: BTreeMap<String, Data>,
}

/// A value that is worked out of an object.
type Compute<O> = Box<dyn Fn(&str, &O) -> Data + Send + Sync>;
type Does = Box<dyn Fn(&Press, &Asker) -> Result<Did, No> + Send + Sync>;

/// How the page of an object is made while the plugin runs.
struct Build {
    state: Box<dyn Fn() -> u64 + Send + Sync>,
    blocks: Box<dyn Fn() -> Vec<Block> + Send + Sync>,
}

/// A page with the objects of a plugin: a table of all, and the values of each. What a value may
/// be, its name and explanation come from the fields of the [`record!`](soulkit_api::record).
///
/// ```no_run
/// # fn table<Z: soulkit_server::panel::Objects>(zoo: std::sync::Arc<Z>) {
/// use soulkit_api::panel::{Mark, Noun, Shape};
/// use soulkit_server::panel::Table;
///
/// Table::new("animals", "Animals", zoo)
///     .noun(Noun::new("animal", "animals"), "No animals yet.")
///     .columns(["kind", "weight"])
///     .mark(&Mark::Normal, ["kind", "weight"])
///     .field("weight", |block| block.with("shape", Shape::whole(1, 9000)).unit("kg"))
///     .can_make(Mark::Careful)
///     .can_remove("It leaves the zoo for ever.");
/// # }
/// ```
#[must_use = "a table belongs into a `Panel`"]
pub struct Table<T: Objects> {
    objects: Arc<T>,
    info: PageInfo,
    fields: Vec<Block>,
    build: Option<Build>,
    columns: Vec<String>,
    searched: Vec<String>,
    filters: Vec<String>,
    order: Option<Sequence>,
    noun: Option<(Noun, String)>,
    removal: Option<String>,
    making: Option<Making>,
    extras: Extras,
    does: BTreeMap<String, Does>,
    chosen: Vec<(Block, picked::Run<T::Object>)>,
    computed: Vec<(Block, Compute<T::Object>)>,
}

impl<T: Objects> fmt::Debug for Table<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Table").field(&self.info).finish()
    }
}

impl<T: Objects> Table<T> {
    /// A page with this name for ever, and this title for people.
    pub fn new(id: &str, title: &str, objects: Arc<T>) -> Self {
        Self {
            objects,
            info: PageInfo::objects(id, title),
            fields: fields::<T::Object>(),
            build: None,
            columns: Vec::new(),
            searched: Vec::new(),
            filters: Vec::new(),
            order: None,
            noun: None,
            removal: None,
            making: None,
            extras: Extras::default(),
            does: BTreeMap::new(),
            chosen: Vec::new(),
            computed: Vec::new(),
        }
    }

    /// Makes the page of an object by hand: with sections, with paths that have dots, and with values
    /// that are only known while the plugin runs, such as those other plugins add. The object is then
    /// no [`record!`](soulkit_api::record) but a type with a [`Value`](soulkit_api::Value) of its own,
    /// whose fields are the paths; it reads what the blocks have checked. `state` is a cheap number
    /// that is another one when `blocks` would answer something else. Neither is called before
    /// somebody asks for the pages.
    ///
    /// What belongs to a value is said in its block, also that it has [`options`](Block::options);
    /// [`mark`](Self::mark) and [`field`](Self::field) are for a record.
    pub fn object(
        mut self,
        state: impl Fn() -> u64 + Send + Sync + 'static,
        blocks: impl Fn() -> Vec<Block> + Send + Sync + 'static,
    ) -> Self {
        self.build = Some(Build {
            state: Box::new(state),
            blocks: Box::new(blocks),
        });
        self
    }

    /// Changes what the menu says of the page.
    pub fn info(mut self, change: impl FnOnce(&mut PageInfo)) -> Self {
        change(&mut self.info);
        self
    }

    /// How much power these values give. One without a mark counts as [`Mark::Power`].
    pub fn mark(self, mark: &Mark, paths: impl IntoIterator<Item = &'static str>) -> Self {
        let marked = |this: Self, path| this.field(path, |block| block.mark(mark.clone()));
        paths.into_iter().fold(self, marked)
    }

    /// Says more about a value: a unit, another shape or title. A name that is none of the values
    /// is reported in the log.
    pub fn field(mut self, path: &str, more: impl FnOnce(Block) -> Block) -> Self {
        let mut fields = self.fields.iter_mut();
        if let Some(block) = fields.find(|block| block.path() == Some(path)) {
            *block = more(block.clone());
        } else {
            let page = &self.info.id;
            soulshale_plugin::error!("the objects of the page {page} have no value {path}");
        }
        self
    }

    /// The values the table shows, in this order; it can be sorted by each. Without this all.
    pub fn columns(mut self, paths: impl IntoIterator<Item = &'static str>) -> Self {
        self.columns = paths.into_iter().map(str::to_owned).collect();
        self
    }

    /// The values the search looks into, besides the name.
    pub fn searched(mut self, paths: impl IntoIterator<Item = &'static str>) -> Self {
        self.searched = paths.into_iter().map(str::to_owned).collect();
        self
    }

    /// The values the table can be filtered by.
    pub fn filters(mut self, paths: impl IntoIterator<Item = &'static str>) -> Self {
        self.filters = paths.into_iter().map(str::to_owned).collect();
        self
    }

    /// The objects have an order: by this number, the lowest first, and if `within` names a value,
    /// with an order of its own for each of these, such as a category. A panel can let people move
    /// them then, which changes both values. Without another wish [`Ask::find`] lists them so.
    pub fn order(mut self, path: &str, within: Option<&str>) -> Self {
        let order = Sequence::by(path);
        self.order = Some(match within {
            Some(within) => order.within(within),
            None => order,
        });
        self
    }

    /// What the objects are called, and what stands there without any.
    pub fn noun(mut self, noun: Noun, empty: &str) -> Self {
        self.noun = Some((noun, empty.to_owned()));
        self
    }

    /// New ones can be made; how much power that gives, which holds for removing as well.
    pub fn can_make(mut self, mark: Mark) -> Self {
        self.info.verbs.push(Verb::Make);
        self.info.mark = mark;
        self
    }

    /// What somebody has to know who makes one: how the name is called, and what it may be.
    pub fn making(mut self, making: Making) -> Self {
        self.making = Some(making);
        self
    }

    /// They can be removed, and what that means.
    pub fn can_remove(mut self, meaning: &str) -> Self {
        self.info.verbs.push(Verb::Remove);
        self.removal = Some(meaning.to_owned());
        self
    }

    /// Proposes values. Off the tick or on it, so from memory.
    pub fn options(
        mut self,
        path: &str,
        propose: impl Fn(&Options) -> Vec<Choice> + Send + Sync + 'static,
    ) -> Self {
        self.extras
            .options
            .insert(path.to_owned(), Box::new(propose));
        if self.build.is_some() {
            return self;
        }
        self.field(path, Block::options)
    }

    /// Adds something beside the table that has no value, such as a text.
    pub fn block(mut self, block: Block) -> Self {
        self.extras.blocks.push(block);
        self
    }

    /// Adds a [button](Block::button). `run` answers at once, off the tick or on it; the object is
    /// in the request if one is open.
    pub fn button(
        mut self,
        block: Block,
        run: impl Fn(&Press) -> Result<Pressed, No> + Send + Sync + 'static,
    ) -> Self {
        self.extras.button(block, Box::new(run));
        self
    }

    /// Carries out a [button](Block::button) that stands on the page of an [object](Self::object), by
    /// its id, or beside the table, put there with [`block`](Self::block). In the first case the object
    /// is in the request, in the second there is none. `run` is never called on a tick, so it can wait and read
    /// files. It answers [`No::Ask`] as long as [`Press::asked`] is not set and somebody should agree
    /// first, and [`Did::Begun`] for work that goes on, which it notes with [`Press::id`].
    pub fn does(
        mut self,
        button: &str,
        run: impl Fn(&Press, &Asker) -> Result<Did, No> + Send + Sync + 'static,
    ) -> Self {
        self.does.insert(button.to_owned(), Box::new(run));
        self
    }

    /// Adds a [button](Block::button) to the table for all objects somebody has chosen in it, pressed
    /// once for all of them. `run` is never called on a tick, and it is done to some even if not to
    /// all: [`Picked`] says how. What has become of each is answered by itself, and
    /// [`saving`](Objects::saving) is asked. As with [`does`](Self::does) it can ask somebody first,
    /// and begin work that goes on.
    ///
    /// ```no_run
    /// # use std::collections::BTreeMap;
    /// # use std::sync::{Arc, Mutex, PoisonError};
    /// # use soulkit_api::panel::{Block, Mark, Pressed};
    /// # use soulkit_server::panel::{Objects, Table};
    /// # soulkit_api::record! {
    /// #     struct Animal { weight: u32 }
    /// # }
    /// # fn table<Z: Objects<Object = Animal>>(
    /// #     table: Table<Z>, all: Arc<Mutex<BTreeMap<String, Animal>>>,
    /// # ) -> Table<Z> {
    /// table.for_chosen(Block::button("feed", "Feed").mark(Mark::Normal), move |picked| {
    ///     let mut all = all.lock().unwrap_or_else(PoisonError::into_inner);
    ///     let fed = picked.compare(|name| all.get(name).cloned());
    ///     let count = fed.len();
    ///     for (name, mut animal) in fed {
    ///         animal.weight += 1;
    ///         all.insert(name, animal);
    ///     }
    ///     Ok(Pressed::text(format!("{count} are fed.")).into())
    /// })
    /// # }
    /// ```
    pub fn for_chosen(
        mut self,
        block: Block,
        run: impl Fn(&mut Picked<'_, T::Object>) -> Result<Did, No> + Send + Sync + 'static,
    ) -> Self {
        self.chosen.push((block, Box::new(run)));
        self
    }

    /// Adds a value that is worked out of the values `needs` of an object, such as a size of two
    /// corners. Nobody can change it. While somebody types another value into one of these, a panel can
    /// ask what it would be: `make` gets the name and the object as it would be then. It answers from
    /// memory, at any time, and changes nothing. In a list it is only worked out as one of the
    /// [`columns`](Self::columns), and nothing is sorted by it.
    pub fn computed(
        mut self,
        block: Block,
        needs: &[&str],
        make: impl Fn(&str, &T::Object) -> Data + Send + Sync + 'static,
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
        Box::new(TablePage {
            made: RwLock::default(),
            table: self,
            shared,
        })
    }

    /// What works out this value.
    fn compute(&self, path: &str) -> Option<&Compute<T::Object>> {
        let mut computed = self.computed.iter();
        let one = computed.find(|(block, _)| block.path() == Some(path));
        one.map(|(_, make)| make)
    }

    /// The page with these blocks for an object.
    fn made(&self, shared: Shared, state: u64, mut object: Vec<Block>) -> Made {
        let mut all: Vec<_> = object.iter().flat_map(Block::values).collect();
        let mut columns = self.columns.clone();
        if columns.is_empty() {
            let shown = all.iter().filter(|block| !block.is_secret());
            columns = shown
                .filter_map(|block| Some(block.path()?.to_owned()))
                .collect();
        }
        for (block, _) in &self.computed {
            all.push(block.clone());
            object.push(block.clone());
        }
        let is_computed = |path: &String| self.compute(path).is_some();
        let named = all
            .into_iter()
            .filter_map(|block| Some((block.path()?.to_owned(), block)));
        let fields: BTreeMap<_, _> = named.collect();
        let column = |path: &String| {
            let block = fields.get(path)?;
            let title = block.get("title").unwrap_or_else(|| title(path));
            let mut column = Column::new(&**path, title, block.shape()?);
            column.sort = !is_computed(path);
            column.search = self.searched.contains(path);
            column.unit = block.get("unit");
            Some(column)
        };
        let mut table = Block::table("all", columns.iter().filter_map(column));
        if !self.filters.is_empty() {
            table = table.filters(self.filters.clone());
        }
        if let Some(order) = &self.order {
            table = table.order(order.clone());
        }
        if let Some((noun, empty)) = &self.noun {
            table = table.noun(noun.clone(), &**empty);
        }
        if !self.chosen.is_empty() {
            table = table.for_chosen(self.chosen.iter().map(|(button, _)| button.clone()));
        }
        // Who moves objects needs these of each row, also if they are no columns.
        let order = self.order.iter();
        let order = order.flat_map(|order| order.within.iter().chain([&order.path]));
        for path in order.filter(|path| fields.contains_key(*path)) {
            if !columns.contains(path) {
                columns.push(path.clone());
            }
        }
        let mut blocks = self.extras.blocks.clone();
        blocks.push(table);
        let mut text = PageText::new(blocks);
        (text.object, text.removal) = (Some(object), self.removal.clone());
        text.making.clone_from(&self.making);
        let rules = Rules {
            info: self.info.clone(),
            fields,
            shared,
        };
        Made {
            state,
            rules: Arc::new(rules),
            text,
            columns,
        }
    }
}

/// A block for each field of a record, in their order.
fn fields<O: Fields>() -> Vec<Block> {
    let schema = O::schema();
    let of = |name: &str| schema.field("properties").and_then(|all| all.field(name));
    let Some(Data::Fields(shapes)) = schema.field("properties") else {
        return Vec::new();
    };
    let whole = Shape::of::<O>();
    let soulkit_api::panel::Kind::Record { fields: parts, .. } = whole.kind() else {
        return Vec::new();
    };
    let mut names: Vec<_> = O::form()
        .fields
        .1
        .into_iter()
        .map(|field| field.name.to_owned())
        .collect();
    // A record written by hand may say less in its form.
    names.extend(
        shapes
            .keys()
            .filter(|name| !O::form().fields.1.iter().any(|f| f.name == **name))
            .cloned(),
    );
    let block = |name: String| {
        let part = parts.iter().find(|part| part.name == name)?;
        let mut block = Block::field(&*name, title(&name), part.shape.clone());
        if let Some(Data::Text(about)) = of(&name).and_then(|schema| schema.field("description")) {
            block = block.help(help(about));
        }
        match &part.default {
            Some(Data::Null) => block = block.optional(),
            Some(default) => block = block.default(default.clone()),
            None if part.optional => block = block.optional(),
            None => {}
        }
        Some(block)
    };
    names.into_iter().filter_map(block).collect()
}

/// When a new value counts, if not at once.
fn counts(block: &Block) -> Option<Counts> {
    let counts = block.get("counts");
    counts.filter(|counts| *counts != Counts::Now)
}

/// What a page says and holds, as long as its values are the same ones.
struct Made {
    state: u64,
    rules: Arc<Rules>,
    text: PageText,
    columns: Vec<String>,
}

struct TablePage<T: Objects> {
    table: Table<T>,
    /// Empty until somebody asks: most of the memory of a page is in it.
    made: RwLock<Option<Arc<Made>>>,
    shared: Shared,
}

impl<T: Objects> TablePage<T> {
    fn made(&self) -> Arc<Made> {
        let build = self.table.build.as_ref();
        let state = build.map_or(0, |build| (build.state)());
        let made = Option::clone(&self.made.read().unwrap_or_else(PoisonError::into_inner));
        if let Some(made) = made.filter(|made| made.state == state) {
            return made;
        }
        let blocks = build.map_or_else(|| self.table.fields.clone(), |build| (build.blocks)());
        let made = Arc::new(self.table.made(self.shared.clone(), state, blocks));
        *self.made.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&made));
        made
    }

    fn verify(&self, who: &Asker) -> Result<(), Refused> {
        let refused = || no(Reason::NotAllowed, &Message::new("common.panel.not-seen"));
        self.table
            .objects
            .may_see(who)
            .then_some(())
            .ok_or_else(refused)
    }
}

impl<T: Objects> TablePage<T> {
    /// What there is to say of an object, with those values of `paths` that are worked out of it as it
    /// is, or as it would be with what somebody has typed.
    fn beside(
        &self,
        name: &str,
        object: &T::Object,
        paths: Option<&[String]>,
        typed: Option<&BTreeMap<String, Data>>,
    ) -> Result<Beside, Refused> {
        let mut beside = self.table.objects.beside(name);
        let object = &match typed {
            Some(typed) => Cow::Owned(self.typed(object, typed)?),
            None => Cow::Borrowed(object),
        };
        for (block, make) in &self.table.computed {
            let path = block.path().unwrap_or_default();
            if paths.is_none_or(|paths| paths.iter().any(|one| one == path)) {
                beside.derived.insert(path.to_owned(), make(name, object));
            }
        }
        Ok(beside)
    }

    /// The object as it would be with these values.
    fn typed(
        &self,
        object: &T::Object,
        typed: &BTreeMap<String, Data>,
    ) -> Result<T::Object, Refused> {
        let rules = Arc::clone(&self.made().rules);
        let mut fields = held(object.clone());
        for (path, value) in unsaved(typed, |path| rules.fields.get(path).cloned())? {
            // What is worked out is no part of the object.
            if self.table.compute(path).is_some() {
                continue;
            }
            match value {
                Some(value) => fields.insert(path.clone(), value.clone()),
                None => fields.remove(path),
            };
        }
        T::Object::read(&Data::Fields(fields), Unknown::Refused).map_err(|wrong| {
            let at = At::new(0).path(rules.path_of(wrong.field()));
            not_allowed().at_places(vec![at.text(told(&wrong.message()))])
        })
    }

    /// Presses a button for the objects somebody has chosen.
    fn chosen(
        &self,
        press: &Press,
        how: How<'_>,
        (block, run): &(Block, picked::Run<T::Object>),
    ) -> Result<Did, No> {
        if how.is_on_tick {
            return Err(in_background().into());
        }
        typed(block, press)?;
        let (made, objects) = (self.made(), &self.table.objects);
        let may_read = |name: &str| objects.may_read(how.who, name);
        let mut picked = Picked::new(press, how.who, &made.rules, may_read)?;
        let did = run(&mut picked)?;
        let Some(each) = picked.end(|name| objects.get(name)) else {
            let (id, page) = (block.id(), &self.table.info.id);
            soulshale_plugin::error!("the button {id} on the page {page} compares nothing");
            return Err(no(Reason::Closed, &Message::new("common.panel.mistake")).into());
        };
        let is_done = each.iter().any(|one| one.refused.is_none());
        if let Some(saving) = objects.saving().filter(|_| is_done) {
            saving.ask();
        }
        Ok(match did {
            Did::Done(mut pressed) => {
                pressed.objects = Some(each);
                Did::Done(pressed)
            }
            did @ Did::Begun => did,
        })
    }

    fn button_for_chosen(&self, id: &str) -> Option<&(Block, picked::Run<T::Object>)> {
        self.table.chosen.iter().find(|(block, _)| block.id() == id)
    }

    /// Presses a button on the page of an object, or beside the table.
    fn does(&self, press: &Press, how: How<'_>, run: &Does) -> Result<Did, No> {
        if how.is_on_tick {
            return Err(in_background().into());
        }
        let made = self.made();
        let find = |blocks: &[Block]| blocks.iter().find_map(|block| button(block, &press.button));
        if let Some(button) = find(&made.text.blocks) {
            if press.object.is_some() {
                let text = "this button is for the whole page and not for an object";
                return Err(Refused::new(Reason::Invalid, text).into());
            }
            typed(&button, press)?;
            return run(press, how.who);
        }
        let button = made.text.object.as_deref().and_then(find);
        let button = button.ok_or_else(|| Refused::not_found("such button"))?;
        let name = press.object.as_deref();
        let name =
            name.ok_or_else(|| Refused::new(Reason::Invalid, "it does not say which object"))?;
        let objects = &self.table.objects;
        if objects.get(name).is_none() || !objects.may_read(how.who, name) {
            return Err(no_object(name).into());
        }
        typed(&button, press)?;
        run(press, how.who)
    }
}

/// The button with this id, wherever it stands.
fn button(block: &Block, id: &str) -> Option<Block> {
    if block.kind() == "button" {
        return (block.id() == id).then(|| block.clone());
    }
    block.blocks().iter().find_map(|block| button(block, id))
}

impl Made {
    fn stamp(&self, path: &str, block: &Block, own: Option<&Data>, beside: &Beside) -> Stamped {
        let own = own.or_else(|| beside.derived.get(path));
        let above = beside.above.get(path);
        let mut stamped = self.rules.shared.stamp(block, own);
        if block.is_secret() {
            self.settle(&mut stamped, path, block, beside);
            return stamped;
        }
        if let (None, Some(above)) = (own, above) {
            stamped = Stamped::above(above.clone());
        }
        if let Some(live) = beside.live.get(path) {
            stamped.stored = stamped.value.take();
            stamped.value = live.as_ref().or(above).cloned();
            stamped.counts = Some(counts(block).unwrap_or(Counts::Reload));
        }
        stamped
    }

    /// Says of a secret whether there is one in force, and whether the file has one and when that
    /// counts. `stamped` is as in the file.
    fn settle(&self, stamped: &mut Stamped, path: &str, block: &Block, beside: &Beside) {
        if let Some(live) = beside.live.get(path) {
            let above = beside.above.get(path);
            let is_set = |own| self.rules.shared.stamp(block, own).set;
            stamped.set_stored = if stamped.set == Some(true) {
                stamped.set
            } else {
                is_set(above)
            };
            stamped.set = is_set(live.as_ref().or(above));
            stamped.counts = Some(counts(block).unwrap_or(Counts::Reload));
        }
    }

    /// These values of an object, or all of them.
    fn stamped<O: Fields>(
        &self,
        object: O,
        beside: &Beside,
        paths: Option<&[String]>,
    ) -> (BTreeMap<String, Stamped>, soulkit_api::Version) {
        let held = held(object);
        let fields = self.rules.fields.iter();
        let fields = fields.filter(|(path, _)| paths.is_none_or(|paths| paths.contains(path)));
        let values = fields.map(|(path, block)| {
            (
                path.clone(),
                self.stamp(path, block, held.get(path), beside),
            )
        });
        (values.collect(), self.rules.whole(&held))
    }
}

impl<T: Objects> Page for TablePage<T> {
    fn info(&self) -> &PageInfo {
        &self.table.info
    }

    fn text(&self) -> PageText {
        self.made().text.clone()
    }

    fn has(&self, function: &str) -> bool {
        match function {
            "list" => true,
            "options" => !self.table.extras.options.is_empty(),
            _ => {
                let table = &self.table;
                table.extras.has_buttons() || !table.does.is_empty() || !table.chosen.is_empty()
            }
        }
    }

    fn can(&self, ability: &str) -> bool {
        match ability {
            CHOSEN => !self.table.chosen.is_empty(),
            UNSAVED => !self.table.computed.is_empty(),
            _ => false,
        }
    }

    fn is_for_chosen(&self, button: &str) -> bool {
        self.button_for_chosen(button).is_some()
    }

    fn touches_files(&self) -> bool {
        self.table.objects.touches_files()
    }

    fn only_from_files(&self) -> bool {
        self.touches_files()
    }

    fn read(&self, read: &Read, how: How<'_>) -> Result<Values, Refused> {
        self.verify(how.who)?;
        let objects = &self.table.objects;
        let name = read.object.as_deref();
        let name =
            name.ok_or_else(|| Refused::new(Reason::Invalid, "it does not say which object"))?;
        let object = objects
            .get(name)
            .filter(|_| objects.may_read(how.who, name));
        let object = object.ok_or_else(|| no_object(name))?;
        let (title, help) = (objects.title(name, &object), objects.help(name, &object));
        let beside = self.beside(name, &object, read.paths.as_deref(), read.with.as_ref())?;
        let (values, version) = self.made().stamped(object, &beside, None);
        let mut values = cut(values, read.paths.as_deref(), read.after.as_deref())?;
        (values.version, values.title, values.help) = (Some(version), title, help);
        Ok(values)
    }

    fn list(&self, list: List, most: usize, who: &Asker) -> Result<Rows, Refused> {
        self.verify(who)?;
        let (made, objects) = (self.made(), &self.table.objects);
        let paths = list.paths.clone().unwrap_or_else(|| made.columns.clone());
        if let Some(path) = paths
            .iter()
            .find(|path| !made.rules.fields.contains_key(*path))
        {
            return Err(Refused::not_found(&format!("value {path}")));
        }
        let most = list
            .count
            .map_or(most, |count| (count as usize).clamp(1, most));
        let ask = Ask {
            list,
            most,
            who: who.clone(),
            searched: self.table.searched.clone(),
            order: self.table.order.clone(),
            rules: Arc::clone(&made.rules),
        };
        ask.verify()?;
        let Found {
            objects: found,
            next,
            total,
        } = objects.list(&ask);
        // All of them have to fit into one answer.
        let share = FULL / (found.len() * paths.len()).max(1);
        let row = |(name, object): (String, T::Object)| {
            let (title, help) = (objects.title(&name, &object), objects.help(&name, &object));
            let beside = self.beside(&name, &object, Some(&paths), None)?;
            let (mut values, version) = made.stamped(object, &beside, Some(&paths));
            for value in values.values_mut() {
                shorten(value, share);
            }
            let mut row = Row::new(name, values);
            (row.title, row.help, row.version) = (title, help, Some(version));
            Ok(row)
        };
        let found: Result<Vec<_>, Refused> = found.into_iter().map(row).collect();
        let mut rows = Rows::new(found?);
        (rows.next, rows.total) = (next, total);
        Ok(rows)
    }

    fn options(&self, options: &Options, who: &Asker) -> Result<Proposals, Refused> {
        self.verify(who)?;
        self.table.extras.propose(options)
    }

    fn press(&self, press: &Press, how: How<'_>) -> Result<Did, No> {
        self.verify(how.who)?;
        if let Some(button) = self.button_for_chosen(&press.button) {
            return self.chosen(press, how, button);
        }
        match self.table.does.get(&press.button) {
            Some(run) => self.does(press, how, run),
            None => Ok(self.table.extras.press(press)?.into()),
        }
    }

    fn pending(&self) -> Option<Pass> {
        self.table.objects.saving().and_then(Soon::pending)
    }

    fn apply(&self, mut changes: Vec<(usize, Change)>, how: How<'_>) -> Result<Applied, No> {
        self.verify(how.who)?;
        let objects = &self.table.objects;
        for (_, change) in &mut changes {
            if let Some(values) = &change.make {
                let typed = change.object.as_deref().unwrap_or_default();
                let name = objects.name_new(typed, values);
                change.object = name.or_else(|| change.object.take());
            }
        }
        let mut hidden = changes.iter().filter_map(|(_, change)| {
            let name = change.object.as_deref()?;
            (!objects.may_read(how.who, name)).then_some(name)
        });
        if let Some(name) = hidden.next() {
            return Err(no_object(name).into());
        }
        let made = self.made();
        let rules = Arc::clone(&made.rules);
        let mut step = Step::new(changes, Arc::clone(&rules), how);
        let mut ready: Vec<Ready<T::Object>> = Vec::new();
        objects.apply(&mut step)?;
        if !how.is_dry {
            // The step is over; what it was is needed for the way back.
            ready.append(&mut step.taken());
        }
        let planned = step.planned();
        let Some(mut done) = step.end() else {
            let id = &self.table.info.id;
            soulshale_plugin::error!("the page {id} has not carried out what it was asked for");
            return Err(no(Reason::Closed, &Message::new("common.panel.mistake")).into());
        };
        if how.is_dry {
            let mut applied = Applied::new(done);
            applied.planned = Some(planned);
            let later = |one: &Changed| {
                let block = |path: &String| Some((path.clone(), counts(rules.fields.get(path)?)?));
                one.values.keys().filter_map(block).collect()
            };
            applied.counts = applied.done.iter().map(later).collect();
            return Ok(applied);
        }
        for one in &mut done {
            // What has gone comes from above now, if there is anything, and some count later.
            let is_later = |path| {
                rules
                    .fields
                    .get(path)
                    .is_some_and(|block| counts(block).is_some())
            };
            let mut values = one.values.iter_mut();
            let gone = values
                .by_ref()
                .filter(|(path, now)| now.value.is_none() || is_later(*path));
            let mut gone = gone.peekable();
            if let (Some(name), Some(_)) = (&one.object, gone.peek()) {
                let beside = objects.beside(name);
                for (path, now) in gone {
                    let Some(block) = rules.fields.get(path) else {
                        continue;
                    };
                    if block.is_secret() {
                        made.settle(now, path, block, &beside);
                    } else {
                        let own = now.value.take();
                        *now = made.stamp(path, block, own.as_ref(), &beside);
                    }
                }
            }
        }
        let pass = objects.saving().map(Soon::after);
        if let Some(saving) = objects.saving().filter(|_| how.is_waited_for) {
            saving.hurry();
        }
        let names = done.iter().filter_map(|one| one.object.clone());
        let mut names: Vec<_> = names.collect();
        names.dedup();
        let asked = Arc::clone(objects);
        let unsaved = move || names.iter().find_map(|name| asked.unsaved(name));
        let (objects, who) = (Arc::clone(objects), how.who.clone());
        let undo = move || {
            let mut back = Step::back(ready, rules, &who);
            let is_back = objects.apply(&mut back).is_ok() && back.end().is_some();
            if let Some(saving) = objects.saving() {
                saving.ask();
            }
            is_back
        };
        let mut applied = Applied::new(done);
        applied.undo = Some(Box::new(undo));
        applied.unsaved.push(Box::new(unsaved));
        applied
            .passes
            .extend(pass.filter(|pass| pass.state() != Passed::Done));
        Ok(applied)
    }
}
