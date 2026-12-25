//! A page with objects of a plugin.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use soulkit_api::panel::{
    Block, Change, Choice, Column, List, Mark, Noun, Options, PageInfo, PageText, Press, Pressed,
    Proposals, Read, Row, Rows, Shape, Stamped, Values, Verb,
};
use soulkit_api::{Fields, Reason, Refused};
use soulshale_plugin::calls::Data;

use super::find::{Ask, Found};
use super::step::{Ready, Rules, Step, held};
use super::values::{Extras, FULL, Shared, cut, help, shorten, title};
use super::{Applied, How, No, Page};
use crate::soon::{Pass, Passed, Soon};

/// Things of a plugin that come and go, such as warps. The plugin keeps them as it likes; here it
/// says how they are listed, read and changed.
pub trait Objects: Send + Sync + 'static {
    /// One of them, a [`record!`](soulkit_api::record) with the values a page shows. Its fields are
    /// the paths, for ever. It holds everything that must not get lost: a removal that has to be
    /// taken back makes the object again from it. What nobody shall change gets
    /// [`Mark::Locked`].
    type Object: Fields + Clone + Send + 'static;

    /// Those that are asked for. Usually `ask.find(…)` with all of them, from the state in memory.
    /// Whoever does without heeds everything in [`Ask::list`], also `skip`.
    fn list(&self, ask: &Ask) -> Found<Self::Object>;

    /// The one with this name.
    fn get(&self, name: &str) -> Option<Self::Object>;

    /// Changes them, all or nothing; see [`Step`] for how.
    fn apply(&self, step: &mut Step<Self::Object>) -> Result<(), No>;

    /// What writes them. It is asked after each change, and the answer says "saved" once it has
    /// done its work.
    fn saving(&self) -> &Soon;

    /// The name for people, if that is another one.
    fn title(&self, name: &str, object: &Self::Object) -> Option<String> {
        let _ = (name, object);
        None
    }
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
    columns: Vec<String>,
    searched: Vec<String>,
    filters: Vec<String>,
    noun: Option<(Noun, String)>,
    removal: Option<String>,
    extras: Extras,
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
            columns: Vec::new(),
            searched: Vec::new(),
            filters: Vec::new(),
            noun: None,
            removal: None,
            extras: Extras::default(),
        }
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

    pub(super) fn page(self, shared: Shared) -> Box<dyn Page> {
        let fields = self
            .fields
            .iter()
            .filter_map(|block| Some((block.path()?.to_owned(), block.clone())));
        let fields: BTreeMap<_, _> = fields.collect();
        let mut columns = self.columns;
        if columns.is_empty() {
            let shown = self.fields.iter().filter(|block| !block.is_secret());
            columns = shown
                .filter_map(|block| Some(block.path()?.to_owned()))
                .collect();
        }
        let column = |path: &String| {
            let block = fields.get(path)?;
            let title = block.get("title").unwrap_or_else(|| title(path));
            let mut column = Column::new(&**path, title, block.shape()?);
            column.sort = true;
            column.search = self.searched.contains(path);
            column.unit = block.get("unit");
            Some(column)
        };
        let mut table = Block::table("all", columns.iter().filter_map(column));
        if !self.filters.is_empty() {
            table = table.filters(self.filters);
        }
        if let Some((noun, empty)) = self.noun {
            table = table.noun(noun, empty);
        }
        let mut blocks = self.extras.blocks.clone();
        blocks.push(table);
        let mut text = PageText::new(blocks);
        (text.object, text.removal) = (Some(self.fields), self.removal);
        let rules = Rules {
            info: self.info,
            fields,
            shared,
        };
        Box::new(TablePage {
            objects: self.objects,
            rules: Arc::new(rules),
            text,
            columns,
            searched: self.searched,
            extras: self.extras,
        })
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

struct TablePage<T: Objects> {
    objects: Arc<T>,
    rules: Arc<Rules>,
    text: PageText,
    columns: Vec<String>,
    searched: Vec<String>,
    extras: Extras,
}

impl<T: Objects> TablePage<T> {
    fn stamped(&self, object: T::Object) -> (BTreeMap<String, Stamped>, soulkit_api::Version) {
        let held = held(object);
        let fields = self.rules.fields.iter();
        let values = fields
            .map(|(path, block)| (path.clone(), self.rules.shared.stamp(block, held.get(path))));
        (values.collect(), self.rules.whole(&held))
    }
}

impl<T: Objects> Page for TablePage<T> {
    fn info(&self) -> &PageInfo {
        &self.rules.info
    }

    fn text(&self) -> PageText {
        self.text.clone()
    }

    fn has(&self, function: &str) -> bool {
        match function {
            "list" => true,
            "options" => !self.extras.options.is_empty(),
            _ => self.extras.has_buttons(),
        }
    }

    fn touches_files(&self) -> bool {
        false
    }

    fn read(&self, read: &Read, _: How) -> Result<Values, Refused> {
        let name = read.object.as_deref();
        let name =
            name.ok_or_else(|| Refused::new(Reason::Invalid, "it does not say which object"))?;
        let object = self.objects.get(name);
        let object = object.ok_or_else(|| Refused::not_found(&format!("object {name}")))?;
        let title = self.objects.title(name, &object);
        let (values, version) = self.stamped(object);
        let mut values = cut(values, read.paths.as_deref(), read.after.as_deref())?;
        (values.version, values.title) = (Some(version), title);
        Ok(values)
    }

    fn list(&self, list: List, most: usize) -> Result<Rows, Refused> {
        let paths = list.paths.clone().unwrap_or_else(|| self.columns.clone());
        if let Some(path) = paths
            .iter()
            .find(|path| !self.rules.fields.contains_key(*path))
        {
            return Err(Refused::not_found(&format!("value {path}")));
        }
        let most = list
            .count
            .map_or(most, |count| (count as usize).clamp(1, most));
        let ask = Ask {
            list,
            most,
            searched: self.searched.clone(),
            rules: Arc::clone(&self.rules),
        };
        ask.verify()?;
        let Found {
            objects,
            next,
            total,
        } = self.objects.list(&ask);
        // All of them have to fit into one answer.
        let share = FULL / (objects.len() * paths.len()).max(1);
        let row = |(name, object): (String, T::Object)| {
            let title = self.objects.title(&name, &object);
            let (mut values, version) = self.stamped(object);
            values.retain(|path, _| paths.contains(path));
            for value in values.values_mut() {
                shorten(value, share);
            }
            let mut row = Row::new(name, values);
            (row.title, row.version) = (title, Some(version));
            row
        };
        let mut rows = Rows::new(objects.into_iter().map(row).collect());
        (rows.next, rows.total) = (next, total);
        Ok(rows)
    }

    fn options(&self, options: &Options) -> Result<Proposals, Refused> {
        self.extras.propose(options)
    }

    fn press(&self, press: &Press) -> Result<(Pressed, Vec<Pass>), No> {
        let pressed = self.extras.press(press)?;
        // Only if the button, or somebody else a moment ago, has asked for it.
        Ok((
            pressed,
            self.objects.saving().pending().into_iter().collect(),
        ))
    }

    fn apply(&self, changes: Vec<(usize, Change)>, how: How) -> Result<Applied, No> {
        let rules = Arc::clone(&self.rules);
        let mut step = Step::new(changes, rules, how.is_dry, how.is_agreed);
        let mut ready: Vec<Ready<T::Object>> = Vec::new();
        self.objects.apply(&mut step)?;
        if !how.is_dry {
            // The step is over; what it was is needed for the way back.
            ready.append(&mut step.taken());
        }
        let Some(done) = step.end() else {
            let id = &self.rules.info.id;
            soulshale_plugin::error!("the page {id} has not carried out what it was asked for");
            return Err(Refused::new(Reason::Closed, "the plugin has a mistake here").into());
        };
        if how.is_dry {
            return Ok(Applied::new(done));
        }
        let pass = self.objects.saving().after();
        if how.is_waited_for {
            self.objects.saving().hurry();
        }
        let (objects, rules) = (Arc::clone(&self.objects), Arc::clone(&self.rules));
        let undo = move || {
            let mut back = Step::back(ready, rules);
            let is_back = objects.apply(&mut back).is_ok() && back.end().is_some();
            objects.saving().ask();
            is_back
        };
        let mut applied = Applied::new(done);
        applied.undo = Some(Box::new(undo));
        if pass.state() != Passed::Done {
            applied.passes.push(pass);
        }
        Ok(applied)
    }
}
