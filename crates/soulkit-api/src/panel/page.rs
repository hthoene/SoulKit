//! Which pages there are, and whether they are described well.

use std::collections::{BTreeMap, BTreeSet};

use soulshale_plugin::calls::Data;

use super::block::{BUTTON, EXPORT, FIELD, IMPORT, SECTION, TABLE};
use super::{
    Block, Column, Kind, Limits, MOST_LEVELS, MOST_PATH, Mark, Most, Sequence, Shape, is_name,
};
use crate::record::short;
use crate::value::{Value, Wrong};

crate::words! {
    /// What can be done on a page.
    pub enum Verb {
        /// Values can be changed.
        Change = "change",
        /// Objects can be made.
        Make = "make",
        /// Objects can be removed.
        Remove = "remove",
    }
}

crate::words! {
    /// What a page is about.
    pub enum Holds {
        /// Values that are always there, such as settings.
        Values = "values",
        /// Objects that come and go, in a table.
        Objects = "objects",
    }
}

crate::record! {
    /// A page, as `describe` lists it.
    #[non_exhaustive]
    pub struct PageInfo {
        /// Its name, for ever.
        id: String,
        /// Its name for people.
        title: String,
        /// What it is for.
        help: Option<String>,
        /// What it is about.
        kind: Holds = Holds::Values,
        /// A picture for the menu, by a name the site knows.
        symbol: Option<String>,
        /// Pages with the same word stand together in the menu.
        group: Option<String>,
        /// Differs from the one before if the page is made of something else now.
        hash: Option<String>,
        /// What can be done on it.
        verbs: Vec<Verb> = vec![Verb::Change],
        /// How much making and removing objects gives power over.
        mark: Mark = Mark::Power,
        /// Whoever does not fulfil all these words does not see the page. An unknown one is not
        /// fulfilled.
        needs_to_see: Vec<String> = Vec::new(),
        /// Whoever does not fulfil all these words changes nothing on it.
        needs_to_change: Vec<String> = Vec::new(),
        /// Of a page with objects: they are settings as well, such as limits for each group, so that
        /// whoever saves all settings of a plugin has them, too.
        settings: bool = false,
        /// What it was called before.
        was: Vec<String> = Vec::new(),
    }
}

impl PageInfo {
    /// A page with values.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            help: None,
            kind: Holds::Values,
            symbol: None,
            group: None,
            hash: None,
            verbs: vec![Verb::Change],
            mark: Mark::Power,
            needs_to_see: Vec::new(),
            needs_to_change: Vec::new(),
            settings: false,
            was: Vec::new(),
        }
    }

    /// A page with objects.
    pub fn objects(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            kind: Holds::Objects,
            ..Self::new(id, title)
        }
    }

    /// Whether this can be done on it. A verb nobody knows cannot.
    pub fn allows(&self, verb: &Verb) -> bool {
        !matches!(verb, Verb::Other(_)) && self.verbs.contains(verb)
    }
}

crate::record! {
    /// The answer of `describe`.
    #[non_exhaustive]
    pub struct Description {
        /// The pages in the order of the menu.
        pages: Vec<PageInfo>,
        /// What the plugin understands beyond the first version.
        can: Vec<String> = Vec::new(),
        /// How much it takes in a request, if that is more than everybody does.
        limits: Option<Limits>,
        /// Pages that are gone, and why.
        gone: BTreeMap<String, String> = BTreeMap::new(),
    }
}

impl Description {
    /// These pages.
    pub const fn new(pages: Vec<PageInfo>) -> Self {
        Self {
            pages,
            can: Vec::new(),
            limits: None,
            gone: BTreeMap::new(),
        }
    }
}

crate::record! {
    /// What a new object of a page begins with: its name.
    #[non_exhaustive]
    pub struct Making {
        /// What the name is called, such as `World`.
        title: Option<String>,
        /// What it may be.
        help: Option<String>,
        /// A value of the objects whose proposals are the names there can be, by its path. It may be
        /// one that cannot be changed.
        options: Option<String>,
    }
}

impl Making {
    /// Says what the name may be.
    pub fn new(help: impl Into<String>) -> Self {
        Self {
            title: None,
            help: Some(help.into()),
            options: None,
        }
    }

    /// Calls the name something else than a name.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Names come from the proposals for this value.
    #[must_use]
    pub fn options(mut self, path: impl Into<String>) -> Self {
        self.options = Some(path.into());
        self
    }
}

crate::record! {
    /// The answer of `page`.
    #[non_exhaustive]
    pub struct PageText {
        /// What it is made of. On a page with objects that is a table, and what stands around it.
        blocks: Vec<Block>,
        /// On a page with objects: what one of them is made of.
        object: Option<Vec<Block>>,
        /// On a page with objects: what it means to remove one.
        removal: Option<String>,
        /// On a page with objects: what somebody has to know who makes one.
        making: Option<Making>,
        /// The page before without one of its values: its path, and why it is gone.
        gone: BTreeMap<String, String> = BTreeMap::new(),
    }
}

impl PageText {
    /// A page with values.
    pub const fn new(blocks: Vec<Block>) -> Self {
        Self {
            blocks,
            object: None,
            removal: None,
            making: None,
            gone: BTreeMap::new(),
        }
    }

    /// The blocks that have a value, by its path; on a page with objects those of an object.
    pub fn values(&self) -> BTreeMap<String, Block> {
        let blocks = self.object.as_ref().unwrap_or(&self.blocks);
        let values = blocks.iter().flat_map(Block::values);
        let named = values.filter_map(|block| Some((block.path()?.to_owned(), block)));
        named.collect()
    }
}

/// What is wrong with a description. For the owner a reason to correct it; a reader leaves out the
/// pages it is about.
pub fn verify(description: &Description, takes: &Limits) -> Result<(), Wrong> {
    let most = takes.most().pages;
    let pages = &description.pages;
    if pages.len() > most {
        let what = format!("{} pages, at most {most}", pages.len());
        return Err(Wrong::new(what).within("pages"));
    }
    let mut ids = BTreeSet::new();
    for page in pages {
        let wrong = |what: &str| Err(Wrong::new(what).within(&short(&page.id)));
        if !is_name(&page.id) {
            return wrong("a name has 1 to 64 of a-z, 0-9, dots, - and _");
        }
        if !ids.insert(&page.id) {
            return wrong("another page has this name");
        }
        if page.title.trim().is_empty() {
            return wrong("it has no title");
        }
    }
    Ok(())
}

/// What is wrong with a page.
pub fn verify_page(page: &PageText, takes: &Limits) -> Result<(), Wrong> {
    let Most {
        blocks: most_blocks,
        page_bytes: most_bytes,
        ..
    } = takes.most();
    let bytes = page.size();
    if bytes > most_bytes {
        return Err(Wrong::new(format!(
            "it has {bytes} bytes, at most {most_bytes}"
        )));
    }
    let mut count = 0;
    for (name, blocks) in [
        ("blocks", Some(&page.blocks)),
        ("object", page.object.as_ref()),
    ] {
        let mut seen = Seen::default();
        for block in blocks.into_iter().flatten() {
            seen.verify(block, 1).map_err(|wrong| wrong.within(name))?;
        }
        count += seen.ids.len();
    }
    if page.object.is_some() {
        verify_orders(page)?;
    }
    if count > most_blocks {
        return Err(Wrong::new(format!("{count} blocks, at most {most_blocks}")));
    }
    Ok(())
}

/// Whether each order of a table is by a number its objects have.
fn verify_orders(page: &PageText) -> Result<(), Wrong> {
    let values = page.values();
    let tables = page.blocks.iter().filter(|block| block.kind() == TABLE);
    for table in tables.filter(|table| table.fields().contains_key("order")) {
        let wrong = |what: String| Wrong::new(what).within("order").within(&short(table.id()));
        let order = table.get::<Sequence>("order");
        let Sequence { path, within } = order.ok_or_else(|| wrong("it has no path".to_owned()))?;
        let shape = values.get(&path).and_then(Block::shape);
        let kind = shape.map(|shape| shape.kind());
        if !matches!(kind, Some(Kind::Whole { .. } | Kind::Decimal { .. })) {
            return Err(wrong(format!(
                "{} is no number of the objects",
                short(&path)
            )));
        }
        if let Some(within) = within.filter(|within| !values.contains_key(within)) {
            return Err(wrong(format!("the objects have no {}", short(&within))));
        }
    }
    Ok(())
}

/// What a page has had so far.
#[derive(Default)]
struct Seen {
    ids: BTreeSet<String>,
    paths: BTreeSet<String>,
}

impl Seen {
    fn verify(&mut self, block: &Block, level: usize) -> Result<(), Wrong> {
        let named = |wrong: Wrong| wrong.within(&short(block.id()));
        self.verify_one(block).map_err(named)?;
        let blocks = block.blocks();
        let sent = match block.fields().get("blocks") {
            None => 0,
            Some(Data::List(all)) => all.len(),
            Some(_) => return Err(named(Wrong::new("its blocks are no list"))),
        };
        if sent != blocks.len() {
            return Err(named(Wrong::new("one of its blocks cannot be read")));
        }
        if level >= MOST_LEVELS && !blocks.is_empty() {
            let what = format!("blocks lie at most {MOST_LEVELS} deep");
            return Err(named(Wrong::new(what)));
        }
        let buttons = block.buttons();
        match block.fields().get("chosen") {
            None => {}
            Some(Data::List(all)) if all.len() == buttons.len() => {}
            Some(_) => {
                let what = "one of its buttons for chosen objects cannot be read";
                return Err(named(Wrong::new(what)));
            }
        }
        let inner = blocks.iter().chain(&buttons);
        inner
            .into_iter()
            .try_for_each(|block| self.verify(block, level + 1).map_err(named))
    }

    fn verify_one(&mut self, block: &Block) -> Result<(), Wrong> {
        let id = block.id();
        if id.is_empty() || id.chars().count() > MOST_PATH {
            return Err(Wrong::new(format!("an id has 1 to {MOST_PATH} letters")));
        }
        if !self.ids.insert(id.to_owned()) {
            return Err(Wrong::new("another block has this id"));
        }
        match block.kind() {
            SECTION if !block.fields().contains_key("blocks") => {
                return Err(Wrong::new("a section has blocks"));
            }
            FIELD if block.path().is_none() || block.shape().is_none() => {
                return Err(Wrong::new("a field has a path and a shape"));
            }
            TABLE => {
                let columns = block.get::<Vec<Column>>("columns");
                let columns = columns.ok_or_else(|| Wrong::new("a table has columns"))?;
                for column in columns {
                    verify_shape(&column.shape, 1).map_err(|w| w.within(&short(&column.path)))?;
                }
            }
            BUTTON | IMPORT | EXPORT if block.fields().get("title").is_none() => {
                return Err(Wrong::new("a button has a title, which says what happens"));
            }
            IMPORT => {
                let kinds: Vec<String> = block.get("kinds").unwrap_or_default();
                if kinds.is_empty() || !kinds.iter().all(|kind| is_name(kind)) {
                    let what = "it says which kinds of files it takes, such as csv";
                    return Err(Wrong::new(what).within("kinds"));
                }
                if block.get::<u64>("most").is_none_or(|most| most == 0) {
                    let what = "it says how many bytes a file has at most";
                    return Err(Wrong::new(what).within("most"));
                }
            }
            _ => {}
        }
        let Some(path) = block.path() else {
            return Ok(());
        };
        if path.is_empty() || path.chars().count() > MOST_PATH {
            return Err(Wrong::new(format!("a path has 1 to {MOST_PATH} letters")));
        }
        if !self.paths.insert(path.to_owned()) {
            return Err(Wrong::new("another block has this path"));
        }
        let shape = block.shape().ok_or_else(|| Wrong::new("it has no shape"))?;
        verify_shape(&shape, 1).map_err(|wrong| wrong.within("shape"))?;
        if let Some(default) = block.fields().get("default") {
            if block.is_secret() {
                return Err(Wrong::new("nobody is told the default of a secret"));
            }
            block
                .check(default)
                .map_err(|wrong| wrong.within("default"))?;
        }
        Ok(())
    }
}

fn verify_shape(shape: &Shape, level: usize) -> Result<(), Wrong> {
    if level > MOST_LEVELS {
        return Err(Wrong::new(format!("shapes lie at most {MOST_LEVELS} deep")));
    }
    if shape.fields().get("secret").is_some() {
        return Err(Wrong::new(
            "only a value with a path of its own can be secret",
        ));
    }
    let empty = || Err(Wrong::new("nothing fits it"));
    match shape.kind() {
        Kind::Whole { from, to } if from > to => empty(),
        // Also if one of them is no number.
        Kind::Decimal { from, to, .. }
            if from.partial_cmp(&to).is_none_or(std::cmp::Ordering::is_gt) =>
        {
            empty()
        }
        Kind::Text { least, most, .. } if most.is_some_and(|most| most < least) => empty(),
        Kind::Word { words } if words.is_empty() => empty(),
        Kind::List { of, .. } | Kind::Map { of, .. } if of.name().is_empty() => {
            Err(Wrong::new("it is missing").within("of"))
        }
        Kind::List { of, .. } | Kind::Map { of, .. } => {
            verify_shape(&of, level + 1).map_err(|wrong| wrong.within("of"))
        }
        Kind::Record { fields } => {
            let mut names = BTreeSet::new();
            fields.iter().try_for_each(|part| {
                let checked = if names.insert(&part.name) {
                    verify_shape(&part.shape, level + 1)
                } else {
                    Err(Wrong::new("another field has this name"))
                };
                checked.map_err(|wrong| wrong.within(&short(&part.name)))
            })
        }
        Kind::Other(_) if shape.fields().contains_key(super::shape::ELSE) => {
            let simpler = shape.usable();
            simpler.map_or(Ok(()), |simpler| verify_shape(&simpler, level + 1))
        }
        _ => Ok(()),
    }
}
