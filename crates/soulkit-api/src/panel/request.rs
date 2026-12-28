//! What is asked, and who asks.

use std::collections::BTreeMap;

use soulshale_plugin::Uuid;
use soulshale_plugin::calls::Data;

use crate::refused::{Reason, Refused};
use crate::value::{Unknown, Value, Wrong};
use crate::versions::{Version, Versions};

const BY: &str = "_by";
const CAN: &str = "_can";
/// The hint with the [language](Asked::language) for texts.
pub const LANGUAGE: &str = "_language";
const LIMITS: &str = "_limits";

crate::words! {
    /// What kind of somebody asks.
    pub enum Asks {
        /// A player, who may be out of the game by now.
        Player = "player",
        /// Whoever sits at the console.
        Console = "console",
        /// Somebody without an account of the game, whom somebody has let in.
        Guest = "guest",
        /// A program.
        Agent = "agent",
    }
}

crate::record! {
    /// Who asks, by the word of the plugin that calls. The server vouches only for that plugin.
    #[non_exhaustive]
    pub struct Person {
        /// What kind of somebody. A word nobody knows is a guest.
        kind: Asks = Asks::Guest,
        /// The name people know them by.
        name: Option<String>,
        /// The player.
        player: Option<Uuid>,
        /// Who has let them in, or has agreed.
        r#for: Option<String>,
    }
}

impl Person {
    /// Somebody of this kind.
    pub const fn new(kind: Asks) -> Self {
        Self {
            kind,
            name: None,
            player: None,
            r#for: None,
        }
    }

    /// A player.
    pub fn player(player: Uuid, name: impl Into<String>) -> Self {
        Self {
            name: Some(name.into()),
            player: Some(player),
            ..Self::new(Asks::Player)
        }
    }
}

crate::record! {
    /// How much a side takes. What it does not name is as much as every side has to take, and a
    /// smaller number than that counts as that.
    #[non_exhaustive]
    pub struct Limits {
        /// Pages of a plugin: 64.
        pages: Option<u32>,
        /// Blocks of a page: 400.
        blocks: Option<u32>,
        /// Bytes of a page: 262,144.
        page_bytes: Option<u32>,
        /// Changes in one request: 100.
        changes: Option<u32>,
        /// Bytes of a request: 262,144.
        request_bytes: Option<u32>,
        /// Rows in one answer: 100.
        rows: Option<u32>,
        /// Proposals in one answer: 50.
        options: Option<u32>,
    }
}

/// How much a side takes in the end.
///
/// The [default](Self::default) is what every side takes, for ever.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Most {
    /// Pages of a plugin.
    pub pages: usize,
    /// Blocks of a page.
    pub blocks: usize,
    /// Bytes of a page.
    pub page_bytes: usize,
    /// Changes in one request.
    pub changes: usize,
    /// Bytes of a request.
    pub request_bytes: usize,
    /// Rows in one answer.
    pub rows: usize,
    /// Proposals in one answer.
    pub options: usize,
}

impl Default for Most {
    fn default() -> Self {
        Self {
            pages: 64,
            blocks: 400,
            page_bytes: 256 << 10,
            changes: 100,
            request_bytes: 256 << 10,
            rows: 100,
            options: 50,
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::new()
    }
}

impl Limits {
    /// As much as every side has to take.
    pub const fn new() -> Self {
        Self {
            pages: None,
            blocks: None,
            page_bytes: None,
            changes: None,
            request_bytes: None,
            rows: None,
            options: None,
        }
    }

    /// The numbers that count.
    pub fn most(&self) -> Most {
        let more =
            |named: Option<u32>, all: usize| all.max(named.map_or(0, |named| named as usize));
        let all = Most::default();
        Most {
            pages: more(self.pages, all.pages),
            blocks: more(self.blocks, all.blocks),
            page_bytes: more(self.page_bytes, all.page_bytes),
            changes: more(self.changes, all.changes),
            request_bytes: more(self.request_bytes, all.request_bytes),
            rows: more(self.rows, all.rows),
            options: more(self.options, all.options),
        }
    }
}

/// What a request says besides what is wanted: who asks, and what they understand. Whoever does not
/// know such a hint passes over it.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Asked {
    /// Who asks.
    pub by: Person,
    /// What the asking side understands beyond the first version.
    pub can: Vec<String>,
    /// The language for texts, such as `de`; otherwise English.
    pub language: Option<String>,
    /// How much it takes.
    pub limits: Limits,
}

impl Default for Asked {
    fn default() -> Self {
        Self::by(Person::new(Asks::Guest))
    }
}

impl Asked {
    /// Somebody asks, and understands the first version.
    pub fn by(by: Person) -> Self {
        Self {
            by,
            can: Vec::new(),
            language: None,
            limits: Limits::new(),
        }
    }

    /// Understands this, too.
    #[must_use]
    pub fn and_can(mut self, ability: impl Into<String>) -> Self {
        self.can.push(ability.into());
        self
    }

    /// Whether the asking side understands something beyond the first version. Only then an answer
    /// may be of a kind that came with it.
    pub fn can(&self, ability: &str) -> bool {
        self.can.iter().any(|can| can == ability)
    }

    /// The request with the hints.
    pub fn sign(&self, request: impl Value) -> Data {
        let mut request = request.into_data();
        if let Data::Fields(fields) = &mut request {
            let mut hint = |name: &str, value: Data| fields.insert(name.to_owned(), value);
            hint(BY, self.by.clone().into_data());
            hint(CAN, self.can.clone().into_data());
            if let Some(language) = &self.language {
                hint(LANGUAGE, language.clone().into());
            }
            hint(LIMITS, self.limits.clone().into_data());
        }
        request
    }

    /// Takes the hints out of a request. One that cannot be read counts as missing.
    pub fn split(request: &Data) -> (Self, Data) {
        fn hint<T: Value>(request: &Data, name: &str) -> Option<T> {
            T::read(request.field(name)?, Unknown::Skipped).ok()
        }
        let mut by = hint(request, BY).unwrap_or_else(|| Person::new(Asks::Guest));
        if matches!(by.kind, Asks::Other(_)) {
            by.kind = Asks::Guest;
        }
        let asked = Self {
            by,
            can: hint(request, CAN).unwrap_or_default(),
            language: hint(request, LANGUAGE),
            limits: hint(request, LIMITS).unwrap_or_else(Limits::new),
        };
        let mut request = request.clone();
        if let Data::Fields(fields) = &mut request {
            fields.retain(|name, _| !name.starts_with('_'));
        }
        (asked, request)
    }

    /// Reads a request whole or not at all: with anything unknown in it, it is refused.
    pub fn read<Q: Value>(request: &Data) -> Result<(Self, Q), Refused> {
        let (asked, request) = Self::split(request);
        let read = Q::read(&request, Unknown::Refused);
        Ok((asked, read.map_err(|wrong| not_understood(&wrong))?))
    }
}

/// The refusal of a request with something in it that this side does not know or cannot read.
pub fn not_understood(wrong: &Wrong) -> Refused {
    let refused = Refused::new(Reason::NotUnderstood, wrong.to_string());
    refused.with("field", wrong.field().to_owned())
}

crate::record! {
    /// Which page is wanted.
    pub struct PageAsk {
        /// Its name.
        page: String,
    }
}

crate::record! {
    /// Which values are wanted.
    #[non_exhaustive]
    pub struct Read {
        /// The page.
        page: String,
        /// The object, on a page that has some.
        object: Option<String>,
        /// Only these; missing: all.
        paths: Option<Vec<String>>,
        /// Go on here: `next` of the answer before.
        after: Option<String>,
        /// Values as somebody has typed them and not saved; nothing for one that is not there. What
        /// the owner works out of them is answered as it would be then, and nothing of it is kept.
        /// Only for an owner that can [`unsaved-1`](super::UNSAVED).
        with: Option<BTreeMap<String, Data>>,
    }
}

impl Read {
    /// All values of a page, or of one of its objects.
    pub fn new(page: impl Into<String>, object: Option<&str>) -> Self {
        Self {
            page: page.into(),
            object: object.map(str::to_owned),
            paths: None,
            after: None,
            with: None,
        }
    }
}

crate::record! {
    /// A condition for the objects of a list. All that it says have to hold.
    #[non_exhaustive]
    pub struct Where {
        /// The value it is about.
        path: String,
        /// It is one of these.
        is: Option<Vec<Data>>,
        /// It is a number and not less.
        from: Option<f64>,
        /// It is a number and not more.
        to: Option<f64>,
    }
}

impl Where {
    /// Nothing about this value yet.
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            is: None,
            from: None,
            to: None,
        }
    }

    /// The value is this one.
    pub fn is(path: impl Into<String>, value: impl Into<Data>) -> Self {
        Self {
            is: Some(vec![value.into()]),
            ..Self::new(path)
        }
    }
}

crate::record! {
    /// One of the values a list is sorted by.
    #[non_exhaustive]
    pub struct Sort {
        /// By this value.
        path: String,
        /// The largest first.
        down: bool = false,
    }
}

impl PartialEq for Sort {
    fn eq(&self, other: &Self) -> bool {
        (&self.path, self.down) == (&other.path, other.down)
    }
}

impl Sort {
    /// By this value, the smallest first.
    pub fn by(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            down: false,
        }
    }
}

crate::record! {
    /// Which objects of a page are wanted.
    #[non_exhaustive]
    pub struct List {
        /// The page.
        page: String,
        /// So many at most; missing: as many as the owner likes.
        count: Option<u32>,
        /// Go on here: `next` of the answer before.
        after: Option<String>,
        /// Pass over so many, counted from there. Only for an owner that can
        /// [`jump-1`](super::JUMP).
        skip: Option<u32>,
        /// Only those with this in a value that is searched.
        search: Option<String>,
        /// Only those for which all of this holds.
        r#where: Vec<Where> = Vec::new(),
        /// Sorted by the first of these, those that are equal there by the next one, and so on;
        /// missing: in the order of the owner.
        sort: Vec<Sort> = Vec::new(),
        /// Only these values of each; missing: those of the columns.
        paths: Option<Vec<String>>,
    }
}

impl PartialEq for Where {
    fn eq(&self, other: &Self) -> bool {
        self.clone().into_data() == other.clone().into_data()
    }
}

impl List {
    /// All of a page.
    pub fn new(page: impl Into<String>) -> Self {
        Self {
            page: page.into(),
            count: None,
            after: None,
            skip: None,
            search: None,
            r#where: Vec::new(),
            sort: Vec::new(),
            paths: None,
        }
    }
}

crate::record! {
    /// Which proposals are wanted for a value.
    #[non_exhaustive]
    pub struct Options {
        /// The page.
        page: String,
        /// The object, on a page that has some.
        object: Option<String>,
        /// The value.
        path: String,
        /// What was typed so far.
        text: Option<String>,
        /// Other values of the page as they stand there, since the proposals may depend on them.
        with: Option<BTreeMap<String, Data>>,
        /// So many at most.
        count: Option<u32>,
    }
}

impl Options {
    /// Proposals for a value.
    pub fn new(page: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            page: page.into(),
            object: None,
            path: path.into(),
            text: None,
            with: None,
            count: None,
        }
    }
}

crate::record! {
    /// A new value, and which one it replaces.
    pub struct Set {
        /// The new one.
        value: Data,
        /// The version of the one that was seen; `none` if there was none.
        version: Version,
    }
}

crate::record! {
    /// One change. It changes values of something that is there, or it has `make`, or `remove`.
    #[non_exhaustive]
    pub struct Change {
        /// The page.
        page: String,
        /// The object, on a page that has some. With `make` its name, unless the owner gives it one.
        object: Option<String>,
        /// New values by their paths.
        set: Option<BTreeMap<String, Set>>,
        /// Values that shall not be there any more, each with the version that was seen.
        unset: Option<Versions>,
        /// What comes into a list that is a set, such as members. It needs no version.
        add: Option<BTreeMap<String, Vec<Data>>>,
        /// What goes out of such a list.
        take: Option<BTreeMap<String, Vec<Data>>>,
        /// A new object with these values. There must be none with its name.
        make: Option<BTreeMap<String, Data>>,
        /// The object goes. This is the version of the whole that was seen.
        remove: Option<Version>,
    }
}

impl Change {
    /// Nothing yet, for something on this page.
    pub fn on(page: impl Into<String>, object: Option<&str>) -> Self {
        Self {
            page: page.into(),
            object: object.map(str::to_owned),
            set: None,
            unset: None,
            add: None,
            take: None,
            make: None,
            remove: None,
        }
    }

    /// Sets a value whose version was this one.
    #[must_use]
    pub fn set(mut self, path: impl Into<String>, value: impl Into<Data>, seen: Version) -> Self {
        let set = Set {
            value: value.into(),
            version: seen,
        };
        self.set.get_or_insert_default().insert(path.into(), set);
        self
    }

    /// Takes a value away whose version was this one.
    #[must_use]
    pub fn unset(mut self, path: impl Into<String>, seen: Version) -> Self {
        self.unset.get_or_insert_default().insert(path.into(), seen);
        self
    }

    /// Makes the object with these values.
    #[must_use]
    pub fn make(mut self, values: BTreeMap<String, Data>) -> Self {
        self.make = Some(values);
        self
    }

    /// Removes the object, whose version was this one.
    #[must_use]
    pub fn remove(mut self, seen: Version) -> Self {
        self.remove = Some(seen);
        self
    }

    /// Whether it is exactly one of the three kinds.
    pub fn verify(&self) -> Result<(), Wrong> {
        let has_values =
            self.set.is_some() || self.unset.is_some() || self.add.is_some() || self.take.is_some();
        let kinds = [has_values, self.make.is_some(), self.remove.is_some()];
        match kinds.into_iter().filter(|has| *has).count() {
            1 => Ok(()),
            _ => Err(Wrong::new(
                "it either changes values, or has make, or remove",
            )),
        }
    }
}

crate::record! {
    /// Changes that happen all or not at all.
    #[non_exhaustive]
    pub struct Apply {
        /// The number of this request, 1 to 64 letters the asking side makes up and uses once.
        id: String,
        /// The changes, one after the other.
        changes: Vec<Change>,
        /// Whether a person has agreed to exactly this, after the owner has asked for it.
        asked: bool = false,
    }
}

impl Apply {
    /// These changes, under a number that was never used before.
    pub fn new(id: impl Into<String>, changes: Vec<Change>) -> Self {
        Self {
            id: id.into(),
            changes,
            asked: false,
        }
    }
}

crate::record! {
    /// Changes that shall only be looked at.
    pub struct Check {
        /// The changes, as `apply` would get them.
        changes: Vec<Change>,
    }
}

crate::record! {
    /// What became of a request.
    #[non_exhaustive]
    pub struct Order {
        /// Its number.
        id: String,
        /// It shall stop, if it can.
        cancel: bool = false,
    }
}

impl Order {
    /// The request with this number.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            cancel: false,
        }
    }
}

crate::record! {
    /// One of the objects somebody has chosen, as they have seen it.
    pub struct Chosen {
        /// Its name.
        object: String,
        /// The version of the whole that was seen.
        version: Version,
    }
}

crate::record! {
    /// A button is pressed.
    #[non_exhaustive]
    pub struct Press {
        /// The number of this request, as for [`Apply`].
        id: String,
        /// The page.
        page: String,
        /// The object, on a page that has some.
        object: Option<String>,
        /// The button.
        button: String,
        /// What was typed into its fields.
        values: BTreeMap<String, Data> = BTreeMap::new(),
        /// Whether a person has agreed to exactly this, after the owner has asked for it.
        asked: bool = false,
        /// Of a block of the kind `import`: the number of the file whose preview somebody has seen
        /// and agreed to. Only for an owner that can [`file-1`](super::FILES).
        file: Option<String>,
        /// Of a button [for chosen objects](super::Block::for_chosen): at least one, and at most as
        /// many as a request has changes. Only for an owner that can [`chosen-1`](super::CHOSEN).
        objects: Option<Vec<Chosen>>,
    }
}

impl Press {
    /// A button of a page.
    pub fn new(id: impl Into<String>, page: impl Into<String>, button: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            page: page.into(),
            object: None,
            button: button.into(),
            values: BTreeMap::new(),
            asked: false,
            file: None,
            objects: None,
        }
    }

    /// Does it to these objects, each with the version that was seen.
    #[must_use]
    pub fn objects(mut self, all: impl IntoIterator<Item = (impl Into<String>, Version)>) -> Self {
        let one = |(object, version): (_, Version)| Chosen {
            object: Into::into(object),
            version,
        };
        self.objects = Some(all.into_iter().map(one).collect());
        self
    }

    /// Does what this file would do, whose preview was seen.
    #[must_use]
    pub fn file(mut self, id: impl Into<String>) -> Self {
        self.file = Some(id.into());
        self
    }
}
