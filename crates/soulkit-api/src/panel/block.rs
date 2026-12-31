//! What a page is made of.

use std::collections::BTreeMap;

use soulkit::message::Message;
use soulkit::texts;
use soulshale_plugin::calls::Data;

use super::shape::ELSE;
#[cfg(test)]
use super::shape::Property;
use super::{Choice, Counts, MOST_LEVELS, Mark, Shape};
use crate::value::{Form, Unknown, Value, Wrong, kind};

/// A part of a page: a value that can be changed, a table, a text, or several of them together.
///
/// It holds everything that was sent, also what this version does not know, and hands it on
/// unchanged. What this version has no function for is said with [`with`](Self::with).
///
/// ```
/// use soulkit_api::panel::{Block, Mark, Shape};
///
/// let delay = Block::field("travel.delay-seconds", "Delay", Shape::whole(0, 60))
///     .help("Seconds between typing the command and the teleport.")
///     .unit("seconds")
///     .default(3)
///     .mark(Mark::Normal);
/// let travel = Block::section("travel", "Travel", [delay]);
/// assert_eq!(travel.blocks()[0].path(), Some("travel.delay-seconds"));
///
/// // Whoever does not know this kind draws a plain field: path and shape say enough.
/// let slider = Block::new("slider", "speed")
///     .with("path", "speed".to_owned())
///     .with("shape", Shape::whole(0, 9));
/// let drawn = slider.drawn(|kind| ["field", "section"].contains(&kind)).unwrap();
/// assert_eq!((drawn.kind(), drawn.path()), ("field", Some("speed")));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Block(BTreeMap<String, Data>);

const KIND: &str = "kind";
const ID: &str = "id";
const BLOCKS: &str = "blocks";
const PATH: &str = "path";
const SHAPE: &str = "shape";
const SEE: &str = "needs-to-see";
const CHANGE: &str = "needs-to-change";
/// The word for [`Block::needs_to_change`] that nobody ever fulfils. So a value can be
/// [`Mark::Private`] and yet not be changed here.
pub const NOBODY: &str = "nobody";
/// The kinds every side knows.
pub(super) const FIELD: &str = "field";
pub(super) const SECTION: &str = "section";
pub(super) const FLAGS: &str = "flags";
pub(super) const TABLE: &str = "table";
pub(super) const BUTTON: &str = "button";
pub(super) const IMPORT: &str = "import";
pub(super) const EXPORT: &str = "export";
const KINDS_OF_FILES: &str = "kinds";
const MOST: &str = "most";
const CHOSEN: &str = "chosen";
const ASKS: &str = "asks";
const WITH: &str = "with";

/// What each block can say, and then the kinds of the first version: name, form, and whether it is
/// needed.
#[cfg(test)]
pub(super) const EVERY: &[Property] = &[
    (ID, "a name", true),
    (KIND, "a word", true),
    ("title", "a text", false),
    ("help", "a text", false),
    ("mark", "a word", false),
    (SEE, "a list of words", false),
    (CHANGE, "a list of words", false),
    ("when", "a condition", false),
    (ELSE, "a block", false),
    ("was", "a list of paths or names", false),
];

#[cfg(test)]
const VALUE: &[Property] = &[
    (PATH, "a path", true),
    (SHAPE, "a shape", true),
    ("default", "a value", false),
    ("counts", "a word", false),
    ("unit", "a text", false),
    ("none", "a value", false),
    ("none-title", "a text", false),
    ("secret", "`true` or `false`", false),
    ("optional", "`true` or `false`", false),
    ("above-title", "a text", false),
    ("options", "`true` or `false`", false),
    (WITH, "a list of paths", false),
    ("size", "a word", false),
];

#[cfg(test)]
pub(super) const KINDS: &[(&str, &[Property])] = &[
    (
        SECTION,
        &[
            (BLOCKS, "a list of blocks", true),
            ("folded", "`true` or `false`", false),
        ],
    ),
    (
        FLAGS,
        &[
            (BLOCKS, "a list of blocks", true),
            ("noun", "a noun", false),
        ],
    ),
    (FIELD, VALUE),
    ("long-text", VALUE),
    ("code", VALUE),
    ("slider", VALUE),
    ("three-way", VALUE),
    (
        TABLE,
        &[
            ("columns", "a list of columns", true),
            ("sort", "a list of sortings", false),
            ("order", "a sequence", false),
            ("filters", "a list of paths", false),
            ("noun", "a noun", false),
            ("empty", "a text", false),
            (CHOSEN, "a list of buttons", false),
        ],
    ),
    (
        BUTTON,
        &[
            (BLOCKS, "a list of fields that are asked for first", false),
            (ASKS, "`true` or `false`", false),
        ],
    ),
    (
        IMPORT,
        &[
            (KINDS_OF_FILES, "a list of endings", true),
            (MOST, "a number of bytes", true),
            ("several", "`true` or `false`", false),
        ],
    ),
    (EXPORT, &[]),
    ("text", &[("text", "a text", true)]),
    (
        "notice",
        &[("text", "a text", true), ("tone", "a word", false)],
    ),
    ("facts", &[("facts", "a list of choices", true)]),
    ("link", &[("to", "an address", true)]),
];

crate::words! {
    /// How much room a value needs. It is only a hint for whoever draws the page.
    pub enum Size {
        /// A few letters, such as a number.
        Short = "short",
        /// Half of the width, so that two stand side by side.
        Half = "half",
        /// The whole width.
        Full = "full",
    }
}

crate::record! {
    /// A column of a table.
    #[non_exhaustive]
    pub struct Column {
        /// The value it shows, by its path in the object.
        path: String,
        /// Its head.
        title: String,
        /// What its values may be.
        shape: Shape,
        /// What a number counts.
        unit: Option<String>,
        /// Whether the table can be sorted by it.
        sort: bool = false,
        /// Whether the search looks into it.
        search: bool = false,
        /// Whether its values can be changed in the row.
        edit: bool = false,
        /// Whether it stays on a narrow screen.
        narrow: bool = false,
    }
}

impl Column {
    /// A column that only shows.
    pub fn new(path: impl Into<String>, title: impl Into<String>, shape: Shape) -> Self {
        Self {
            path: path.into(),
            title: title.into(),
            shape,
            unit: None,
            sort: false,
            search: false,
            edit: false,
            narrow: false,
        }
    }
}

crate::record! {
    /// What the objects of a table are called.
    #[non_exhaustive]
    pub struct Noun {
        /// One of them, such as `warp`.
        one: String,
        /// Many of them, such as `warps`.
        many: String,
    }
}

impl Noun {
    /// The word for one and for many.
    pub fn new(one: impl Into<String>, many: impl Into<String>) -> Self {
        Self {
            one: one.into(),
            many: many.into(),
        }
    }
}

crate::record! {
    /// An order people give to the objects of a table: by a number each of them has.
    #[non_exhaustive]
    pub struct Sequence {
        /// The value with the number; the lowest comes first.
        path: String,
        /// The value that says which of them belong together, each with an order of its own, such as
        /// a category.
        within: Option<String>,
    }
}

impl Sequence {
    /// By this number, all in one order.
    pub fn by(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            within: None,
        }
    }

    /// With an order of its own for each of these values.
    #[must_use]
    pub fn within(mut self, path: impl Into<String>) -> Self {
        self.within = Some(path.into());
        self
    }
}

/// When a block is shown. It only hides what does not matter just now, and is no protection: a
/// condition this version does not know hides nothing.
///
/// ```
/// use soulkit_api::panel::When;
/// use soulkit_api::sdk::data;
///
/// let when = When::is("kind", ["door", "gate"]).and(!When::is("open", [true]));
/// let now = |path: &str| (path == "kind").then(|| data!("gate"));
/// assert!(when.holds(now));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct When(Data);

impl When {
    /// A value of the page is one of these.
    pub fn is<V: Into<Data>>(path: impl Into<String>, values: impl IntoIterator<Item = V>) -> Self {
        let values = values.into_iter().map(Into::into).collect();
        let path = Data::Text(path.into());
        Self(Data::Fields(BTreeMap::from([
            (FIELD.to_owned(), path),
            ("is".to_owned(), Data::List(values)),
        ])))
    }

    fn one(name: &str, data: Data) -> Self {
        Self(Data::Fields(BTreeMap::from([(name.to_owned(), data)])))
    }

    /// Both hold.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self::one("all", Data::List(vec![self.0, other.0]))
    }

    /// One of them holds, or both.
    #[must_use]
    pub fn or(self, other: Self) -> Self {
        Self::one("any", Data::List(vec![self.0, other.0]))
    }

    /// Whether it holds; `now` gives the values of the page as they stand there.
    pub fn holds(&self, now: impl Fn(&str) -> Option<Data>) -> bool {
        holds(&self.0, &now, 0).unwrap_or(true)
    }
}

impl std::ops::Not for When {
    type Output = Self;

    fn not(self) -> Self {
        Self::one("not", self.0)
    }
}

/// `None`: nobody here can tell.
fn holds(when: &Data, now: &dyn Fn(&str) -> Option<Data>, level: usize) -> Option<bool> {
    let Data::Fields(fields) = when else {
        return None;
    };
    if level > MOST_LEVELS {
        return None;
    }
    let is = |name: &str| fields.get(name);
    match (fields.len(), is("not"), is("all"), is("any")) {
        (1, Some(when), None, None) => holds(when, now, level + 1).map(|holds| !holds),
        (1, None, Some(Data::List(all)), None) => {
            let mut all: Vec<_> = all.iter().map(|when| holds(when, now, level + 1)).collect();
            all.sort_unstable();
            // One that does not hold is enough, whatever the others are.
            if all.contains(&Some(false)) {
                Some(false)
            } else {
                all.first().copied().unwrap_or(Some(true))
            }
        }
        (1, None, None, Some(Data::List(any))) => {
            let mut any: Vec<_> = any.iter().map(|when| holds(when, now, level + 1)).collect();
            any.sort_unstable();
            if any.contains(&Some(true)) {
                Some(true)
            } else {
                any.first().copied().unwrap_or(Some(false))
            }
        }
        (2, ..) => match (is(FIELD), is("is")) {
            (Some(Data::Text(path)), Some(Data::List(values))) => {
                Some(now(path).is_some_and(|value| values.contains(&value)))
            }
            _ => None,
        },
        _ => None,
    }
}

impl Value for When {
    fn form() -> Form {
        Form::new("a condition")
    }

    fn into_data(self) -> Data {
        self.0
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        Ok(Self(data.clone()))
    }

    fn size(&self) -> usize {
        self.0.size()
    }
}

crate::record! {
    /// Where a link leads. Always fields and never one text, since the name of an object can contain
    /// every sign.
    #[non_exhaustive]
    pub struct Address {
        /// The plugin; missing: this one.
        plugin: Option<String>,
        /// The page.
        page: String,
        /// One object of it.
        object: Option<String>,
        /// A block on it.
        block: Option<String>,
    }
}

impl Address {
    /// A page of this plugin.
    pub fn page(page: impl Into<String>) -> Self {
        Self {
            plugin: None,
            page: page.into(),
            object: None,
            block: None,
        }
    }

    /// One object of it.
    #[must_use]
    pub fn object(mut self, object: impl Into<String>) -> Self {
        self.object = Some(object.into());
        self
    }

    /// The page with this name of another plugin.
    #[must_use]
    pub fn of(mut self, plugin: impl Into<String>) -> Self {
        self.plugin = Some(plugin.into());
        self
    }
}

impl Block {
    /// A block of any kind, also one this version does not know.
    pub fn new(kind: impl Into<String>, id: impl Into<String>) -> Self {
        let words = [(KIND, kind.into()), (ID, id.into())];
        Self(
            words
                .map(|(name, word)| (name.to_owned(), Data::Text(word)))
                .into(),
        )
    }

    /// Blocks that belong together.
    pub fn section(
        id: impl Into<String>,
        title: impl Into<String>,
        blocks: impl IntoIterator<Item = Self>,
    ) -> Self {
        let blocks = blocks.into_iter().map(Value::into_data).collect();
        let section = Self::new(SECTION, id).title(title);
        section.with(BLOCKS, Data::List(blocks))
    }

    /// Many values most of which are missing: only those that are there are shown, and the others can
    /// be searched and added.
    pub fn flags(
        id: impl Into<String>,
        title: impl Into<String>,
        noun: Noun,
        blocks: impl IntoIterator<Item = Self>,
    ) -> Self {
        let flags = Self::section(id, title, blocks);
        flags.with(KIND, FLAGS.to_owned()).with("noun", noun)
    }

    /// A value. The site chooses what edits it from the shape. Its path is its id as well.
    pub fn field(path: impl Into<String>, title: impl Into<String>, shape: Shape) -> Self {
        let path = path.into();
        let field = Self::new(FIELD, path.clone()).title(title);
        field.with(PATH, path).with(SHAPE, shape)
    }

    /// The objects of a page.
    pub fn table(id: impl Into<String>, columns: impl IntoIterator<Item = Column>) -> Self {
        let columns = columns.into_iter().map(Value::into_data).collect();
        Self::new(TABLE, id).with("columns", Data::List(columns))
    }

    /// An action. Its title names what happens, and the help says the effect.
    pub fn button(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self::new(BUTTON, id).title(title)
    }

    /// Of a button: without `asked` it never does anything, but always answers with a question that
    /// names all that would happen, or refuses. So a panel needs no question of its own before it,
    /// whatever the mark, and people are asked once.
    #[must_use]
    pub fn asks(self) -> Self {
        self.with(ASKS, true)
    }

    /// A button that takes a file. `kinds` are the endings it may have, in small letters and without a
    /// dot, and `most` is how many bytes. Its title names what happens, as that of a button.
    pub fn import(
        id: impl Into<String>,
        title: impl Into<String>,
        kinds: impl IntoIterator<Item = impl Into<String>>,
        most: u64,
    ) -> Self {
        let kinds: Vec<String> = kinds.into_iter().map(Into::into).collect();
        let import = Self::new(IMPORT, id).title(title);
        import.with(KINDS_OF_FILES, kinds).with(MOST, most)
    }

    /// A button that gives a file.
    pub fn export(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self::new(EXPORT, id).title(title)
    }

    /// An explanation.
    pub fn text(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new("text", id).with("text", text.into())
    }

    /// A way to another page, also to one of another plugin.
    pub fn link(id: impl Into<String>, title: impl Into<String>, to: Address) -> Self {
        Self::new("link", id).title(title).with("to", to)
    }

    /// Says one more thing.
    #[must_use]
    pub fn with(mut self, property: impl Into<String>, value: impl Value) -> Self {
        self.0.insert(property.into(), value.into_data());
        self
    }

    /// Has a name for people.
    #[must_use]
    pub fn title(self, title: impl Into<String>) -> Self {
        self.with("title", title.into())
    }

    /// Has an explanation.
    #[must_use]
    pub fn help(self, help: impl Into<String>) -> Self {
        self.with("help", help.into())
    }

    /// Says how much it gives power over. Without that it counts as [`Mark::Power`].
    #[must_use]
    pub fn mark(self, mark: Mark) -> Self {
        self.with("mark", mark)
    }

    /// Is this if nobody has set it.
    #[must_use]
    pub fn default(self, default: impl Into<Data>) -> Self {
        self.with("default", default.into())
    }

    /// Counts what the unit says.
    #[must_use]
    pub fn unit(self, unit: impl Into<String>) -> Self {
        self.with("unit", unit.into())
    }

    /// Has a value that means "none".
    #[must_use]
    pub fn none(self, none: impl Into<Data>) -> Self {
        self.with("none", none.into())
    }

    /// How the value that means "none" is called, such as "No limit".
    #[must_use]
    pub fn none_title(self, title: impl Into<String>) -> Self {
        self.with("none-title", title.into())
    }

    /// Is only shown while this holds.
    #[must_use]
    pub fn when(self, when: When) -> Self {
        self.with("when", when)
    }

    /// Of a table: what its objects are called, and what stands there without any.
    #[must_use]
    pub fn noun(self, noun: Noun, empty: impl Into<String>) -> Self {
        self.with("noun", noun).with("empty", empty.into())
    }

    /// Of a table: the values it can be filtered by.
    #[must_use]
    pub fn filters(self, paths: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let paths: Vec<String> = paths.into_iter().map(Into::into).collect();
        self.with("filters", paths)
    }

    /// Of a table: its objects have an order, which people may change by moving them.
    #[must_use]
    pub fn order(self, order: Sequence) -> Self {
        self.with("order", order)
    }

    /// Of a table: buttons for objects somebody has chosen in it, each pressed once for all of them,
    /// with [`Press::objects`](super::Press::objects).
    #[must_use]
    pub fn for_chosen(self, buttons: impl IntoIterator<Item = Self>) -> Self {
        let mut all = self.buttons();
        all.extend(buttons);
        self.with(CHOSEN, all)
    }

    /// Needs so much room.
    #[must_use]
    pub fn sized(self, size: Size) -> Self {
        self.with("size", size)
    }

    /// Is worked out of these values of the page, so that whoever shows it asks for it again when
    /// one of them was typed differently, with [`Read::with`](super::Read::with).
    #[must_use]
    pub fn made_of(self, paths: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let paths: Vec<String> = paths.into_iter().map(Into::into).collect();
        self.with(WITH, paths)
    }

    /// Counts later than at once.
    #[must_use]
    pub fn counts(self, counts: Counts) -> Self {
        self.with("counts", counts)
    }

    /// Is a password or the like: its value is never sent.
    #[must_use]
    pub fn secret(self) -> Self {
        self.with("secret", true)
    }

    /// May be missing: it can be taken away with `unset`.
    #[must_use]
    pub fn optional(self) -> Self {
        self.with("optional", true)
    }

    /// Without a value of its own it is as in something else, which is called this, such as "the
    /// server".
    #[must_use]
    pub fn above_title(self, title: impl Into<String>) -> Self {
        self.with("above-title", title.into())
    }

    /// Has values the plugin proposes, with the function `options`.
    #[must_use]
    pub fn options(self) -> Self {
        self.with("options", true)
    }

    /// Was called this before, so that what names it still finds it.
    #[must_use]
    pub fn was(self, former: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.with(
            "was",
            former.into_iter().map(Into::into).collect::<Vec<String>>(),
        )
    }

    /// What a side that does not know this kind draws instead. What the other one does not say is as
    /// in this one.
    #[must_use]
    pub fn or_else(self, simpler: Self) -> Self {
        self.with(ELSE, simpler)
    }

    /// Can only be seen if whoever asks fulfils this. A side that does not know the word leaves the
    /// block out. There is no such word in this version.
    #[must_use]
    pub fn needs_to_see(self, word: impl Into<String>) -> Self {
        self.requires(SEE, word.into())
    }

    /// Can only be changed if whoever asks fulfils this. A side that does not know the word lets
    /// nobody change it. There is no such word in this version.
    #[must_use]
    pub fn needs_to_change(self, word: impl Into<String>) -> Self {
        self.requires(CHANGE, word.into())
    }

    fn requires(self, list: &str, word: String) -> Self {
        let mut words = self.words(list);
        words.push(word);
        self.with(list, words)
    }

    /// Everything that was sent.
    pub const fn fields(&self) -> &BTreeMap<String, Data> {
        &self.0
    }

    /// A property, if it is there and can be read.
    pub fn get<T: Value>(&self, property: &str) -> Option<T> {
        T::read(self.0.get(property)?, Unknown::Skipped).ok()
    }

    fn text_of(&self, property: &str) -> Option<&str> {
        match self.0.get(property) {
            Some(Data::Text(text)) => Some(text),
            _ => None,
        }
    }

    /// Of a list that cannot be read nothing is known, which is what an unknown word means as well.
    fn words(&self, list: &str) -> Vec<String> {
        match self.0.get(list) {
            None => Vec::new(),
            Some(_) => self.get(list).unwrap_or_else(|| vec![String::new()]),
        }
    }

    /// Its kind.
    pub fn kind(&self) -> &str {
        self.text_of(KIND).unwrap_or_default()
    }

    /// Its name on the page.
    pub fn id(&self) -> &str {
        self.text_of(ID).unwrap_or_default()
    }

    /// The value it is for.
    pub fn path(&self) -> Option<&str> {
        self.text_of(PATH)
    }

    /// What that value may be.
    pub fn shape(&self) -> Option<Shape> {
        self.get(SHAPE)
    }

    /// The blocks in it.
    pub fn blocks(&self) -> Vec<Self> {
        let Some(Data::List(all)) = self.0.get(BLOCKS) else {
            return Vec::new();
        };
        let read = |one| Self::read(one, Unknown::Skipped).ok();
        all.iter().filter_map(read).collect()
    }

    /// Of a table: the buttons for [chosen objects](Self::for_chosen).
    pub fn buttons(&self) -> Vec<Self> {
        let Some(Data::List(all)) = self.0.get(CHOSEN) else {
            return Vec::new();
        };
        let read = |one| Self::read(one, Unknown::Skipped).ok();
        all.iter().filter_map(read).collect()
    }

    /// The values it is [made of](Self::made_of).
    pub fn needs(&self) -> Vec<String> {
        self.get(WITH).unwrap_or_default()
    }

    /// How much it gives power over; without a word, or with an unknown one, [`Mark::Power`].
    pub fn power(&self) -> Mark {
        self.get::<Mark>("mark").unwrap_or(Mark::Power).known()
    }

    /// Whether it takes files.
    pub fn is_import(&self) -> bool {
        self.kind() == IMPORT
    }

    /// Whether it gives a file.
    pub fn is_export(&self) -> bool {
        self.kind() == EXPORT
    }

    /// Of a block that takes files: whether it takes one with this name and size, as far as can be
    /// said before anybody has seen what is in it. The answer is a sentence for people.
    pub fn takes(&self, name: &str, bytes: u64) -> Result<(), String> {
        self.check_file(name, bytes)
            .map_err(|why| why.render(&|key| texts::own(key).map(str::to_owned)))
    }

    /// The same with a message, which has translations.
    pub fn check_file(&self, name: &str, bytes: u64) -> Result<(), Message> {
        let kinds: Vec<String> = self.get(KINDS_OF_FILES).unwrap_or_default();
        let name = name.to_ascii_lowercase();
        let has = |kind: &String| {
            let before = name.strip_suffix(kind.as_str());
            before.is_some_and(|before| before.len() > 1 && before.ends_with('.'))
        };
        if !kinds.iter().any(has) {
            return Err(Message::new("common.panel.file.kinds").arg(kinds.join(", ")));
        }
        if bytes == 0 {
            return Err(Message::new("common.panel.file.empty"));
        }
        match self.get::<u64>(MOST).unwrap_or(0) {
            most if bytes > most => {
                let message = Message::new("common.panel.file.too-large").arg(bytes.to_string());
                Err(message.arg(most.to_string()))
            }
            _ => Ok(()),
        }
    }

    /// Whether its value is never sent. If that cannot be read, it is.
    pub fn is_secret(&self) -> bool {
        self.0
            .get("secret")
            .is_some_and(|is| *is != Data::Bool(false))
    }

    /// Whether its value may be missing.
    pub fn is_optional(&self) -> bool {
        self.0.get("optional") == Some(&Data::Bool(true))
    }

    /// Whether somebody may see it who fulfils all these words.
    pub fn can_be_seen(&self, fulfils: impl Fn(&str) -> bool) -> bool {
        self.words(SEE).iter().all(|word| fulfils(word))
    }

    /// Whether nobody can change it here: it has the mark for that, or needs [`NOBODY`].
    pub fn is_locked(&self) -> bool {
        self.power() == Mark::Locked || self.words(CHANGE).iter().any(|word| word == NOBODY)
    }

    /// Whether somebody may change it who fulfils all these words, as far as that depends on the
    /// block: its mark does not lock it, and this version understands its value.
    pub fn can_be_changed(&self, fulfils: impl Fn(&str) -> bool) -> bool {
        let is_known = self.shape().is_none_or(|shape| shape.usable().is_some());
        let is_open = is_known && !self.is_locked();
        is_open && self.can_be_seen(&fulfils) && self.words(CHANGE).iter().all(|word| fulfils(word))
    }

    /// The block a side draws that knows some kinds: this one, or what stands behind `else`, or a
    /// plain field or section if it says enough for that. `None`: only title and help can be shown.
    pub fn drawn(&self, knows: impl Fn(&str) -> bool) -> Option<Self> {
        let mut block = self.clone();
        for _ in 0..MOST_LEVELS {
            if knows(block.kind()) {
                return Some(block);
            }
            let Some(Data::Fields(simpler)) = block.0.remove(ELSE) else {
                break;
            };
            block.0.extend(simpler);
        }
        let kind = if block.path().is_some() && block.shape().is_some() {
            FIELD
        } else if block.0.contains_key(BLOCKS) {
            SECTION
        } else {
            return None;
        };
        let block = block.with(KIND, kind.to_owned());
        knows(kind).then_some(block)
    }

    /// Whether a value fits: the one that means "none", or one of the shape.
    pub fn check(&self, value: &Data) -> Result<(), Wrong> {
        self.checked(value, Shape::check)
    }

    /// The same for the owner of the value, as [`Shape::check_own`].
    pub fn check_own(&self, value: &Data) -> Result<(), Wrong> {
        self.checked(value, Shape::check_own)
    }

    fn checked(
        &self,
        value: &Data,
        check: impl Fn(&Shape, &Data) -> Result<(), Wrong>,
    ) -> Result<(), Wrong> {
        if self.0.get("none") == Some(value) {
            return Ok(());
        }
        self.shape().map_or(Ok(()), |shape| check(&shape, value))
    }

    /// This block and all in it that have a value, by its path.
    pub fn values(&self) -> Vec<Self> {
        let mut found = Vec::new();
        self.collect(&mut found, 0);
        found
    }

    fn collect(&self, found: &mut Vec<Self>, level: usize) {
        if self.path().is_some() {
            found.push(self.clone());
        }
        // The fields of a button are no values of the page.
        if level < MOST_LEVELS && self.kind() != BUTTON {
            for block in self.blocks() {
                block.collect(found, level + 1);
            }
        }
    }

    /// The proposals that stand on the page itself.
    pub fn choices(&self) -> Vec<Choice> {
        match self
            .shape()
            .and_then(|shape| shape.usable())
            .map(|shape| shape.kind())
        {
            Some(super::Kind::Word { words }) => words,
            _ => Vec::new(),
        }
    }
}

impl Value for Block {
    fn form() -> Form {
        Form::new("a block")
    }

    fn into_data(self) -> Data {
        Data::Fields(self.0)
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        let Data::Fields(all) = data else {
            return Err(Wrong::new(format!("it is {}, not a block", kind(data))));
        };
        let has = |name: &str| matches!(all.get(name), Some(Data::Text(_)));
        match [KIND, ID].into_iter().find(|name| !has(name)) {
            Some(name) => Err(Wrong::new("it is missing").within(name)),
            None => Ok(Self(all.clone())),
        }
    }

    fn size(&self) -> usize {
        self.clone().into_data().size()
    }
}
