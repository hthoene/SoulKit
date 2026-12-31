//! What is answered.

use std::collections::BTreeMap;

use soulshale_plugin::calls::Data;
use soulshale_plugin::{Error, ErrorCode, Result as SdkResult};

use super::{Choice, Counts};
use crate::refused::{Fault, Reason, Refused};
use crate::value::{Unknown, Value, Wrong};
use crate::versions::{By, Version};

const DONE: &str = "done";
const CHECKED: &str = "checked";
const ORDER: &str = "order";
const ASK: &str = "ask";
const CONFIRM: &str = "confirm";
const TEXT: &str = "text";
const AT: &str = "at";

crate::words! {
    /// Where a value comes from, if it was not set here.
    pub enum Origin {
        /// Nobody has set it.
        Default = "default",
        /// It is as in what this falls back on, and not there itself: its version is `none`.
        Above = "above",
    }
}

crate::words! {
    /// What is special about a value just now.
    pub enum State {
        /// It counts and will be on the disk in a moment.
        Saving = "saving",
        /// It counts but could not be written; `text` says why.
        NotSaved = "not-saved",
    }
}

crate::record! {
    /// A value as its owner has it. Missing are the values of secrets, those that are too long for
    /// the answer, and those that are not there, which have the version `none`.
    #[non_exhaustive]
    pub struct Stamped {
        /// What is in force.
        value: Option<Data>,
        /// Which one it is. A change names it.
        version: Version,
        /// What the file has, if that is something else. Not of a secret.
        stored: Option<Data>,
        /// When what the file has counts, if that is not now. Of a secret as well.
        counts: Option<Counts>,
        /// Where it comes from.
        from: Option<Origin>,
        /// What is special about it.
        state: Option<State>,
        /// More about that, for people.
        text: Option<String>,
        /// Of a secret: whether there is one in force.
        set: Option<bool>,
        /// Of a secret: whether the file has one, as long as that is something else than what is in
        /// force. `counts` says when it counts.
        set_stored: Option<bool>,
        /// Of a value that is too long: its bytes. It is never sent back.
        long: Option<u64>,
    }
}

impl Stamped {
    /// A value with its version.
    pub fn new(value: impl Into<Data>, version: Version) -> Self {
        Self {
            value: Some(value.into()),
            version,
            ..Self::missing()
        }
    }

    /// A value that is not there.
    pub fn missing() -> Self {
        Self {
            value: None,
            version: Version::none(),
            stored: None,
            counts: None,
            from: None,
            state: None,
            text: None,
            set: None,
            set_stored: None,
            long: None,
        }
    }

    /// A value that is not there itself, but as in what this falls back on.
    pub fn above(value: impl Into<Data>) -> Self {
        Self {
            value: Some(value.into()),
            from: Some(Origin::Above),
            ..Self::missing()
        }
    }

    /// A secret. Its version must not help to guess it.
    pub fn secret(is_set: bool, version: Version) -> Self {
        Self {
            version,
            set: Some(is_set),
            ..Self::missing()
        }
    }

    /// Whether the value is known, so that a new one can be based on it. A secret can be set as well.
    pub fn is_known(&self) -> bool {
        self.value.is_some() || self.set.is_some() || self.version == Version::none()
    }
}

crate::record! {
    /// The answer of `read`.
    #[non_exhaustive]
    pub struct Values {
        /// The values by their paths.
        values: BTreeMap<String, Stamped>,
        /// The version of the whole object, which `remove` names.
        version: Option<Version>,
        /// Where to go on, if this is not all.
        next: Option<String>,
        /// The name of the object for people.
        title: Option<String>,
        /// More about it.
        help: Option<String>,
    }
}

impl Values {
    /// All values.
    pub const fn new(values: BTreeMap<String, Stamped>) -> Self {
        Self {
            values,
            version: None,
            next: None,
            title: None,
            help: None,
        }
    }
}

crate::record! {
    /// One object of a list.
    #[non_exhaustive]
    pub struct Row {
        /// Its name for the plugin.
        object: String,
        /// Its name for people, if that is another one.
        title: Option<String>,
        /// More about it.
        help: Option<String>,
        /// Its values by their paths, as `read` gives them.
        values: BTreeMap<String, Stamped>,
        /// The version of the whole object, which `remove` names.
        version: Option<Version>,
    }
}

impl Row {
    /// An object with its values.
    pub fn new(object: impl Into<String>, values: BTreeMap<String, Stamped>) -> Self {
        Self {
            object: object.into(),
            title: None,
            help: None,
            values,
            version: None,
        }
    }
}

crate::record! {
    /// The answer of `list`.
    #[non_exhaustive]
    pub struct Rows {
        /// The objects.
        rows: Vec<Row>,
        /// Where to go on, if there are more.
        next: Option<String>,
        /// How many there are in all, if that is known.
        total: Option<u64>,
        /// There are more than `total`.
        more: bool = false,
    }
}

impl Rows {
    /// These objects.
    pub const fn new(rows: Vec<Row>) -> Self {
        Self {
            rows,
            next: None,
            total: None,
            more: false,
        }
    }
}

crate::record! {
    /// The answer of `options`.
    #[non_exhaustive]
    pub struct Proposals {
        /// The proposals.
        options: Vec<Choice>,
        /// There are more; typing more finds them.
        more: bool = false,
    }
}

impl Proposals {
    /// These and no more.
    pub const fn new(options: Vec<Choice>) -> Self {
        Self {
            options,
            more: false,
        }
    }
}

crate::record! {
    /// What a change has done.
    #[non_exhaustive]
    pub struct Changed {
        /// The page.
        page: String,
        /// The object; of a new one the name it has got.
        object: Option<String>,
        /// The values that were named, as they are now. Empty for an object that is gone.
        values: BTreeMap<String, Stamped>,
        /// What they were, without secrets and without what was not there.
        before: BTreeMap<String, Data>,
        /// The version of the whole object now, `none` if it is gone.
        version: Option<Version>,
    }
}

impl Changed {
    /// Nothing yet.
    pub fn new(page: impl Into<String>, object: Option<String>) -> Self {
        Self {
            page: page.into(),
            object,
            values: BTreeMap::new(),
            before: BTreeMap::new(),
            version: None,
        }
    }
}

crate::record! {
    /// What a change would do.
    #[non_exhaustive]
    pub struct Would {
        /// The page.
        page: String,
        /// The object.
        object: Option<String>,
        /// The values that would not count at once, and when they would.
        counts: BTreeMap<String, Counts> = BTreeMap::new(),
    }
}

impl Would {
    /// It would count at once.
    pub fn new(page: impl Into<String>, object: Option<String>) -> Self {
        Self {
            page: page.into(),
            object,
            counts: BTreeMap::new(),
        }
    }
}

crate::record! {
    /// What a button has done. All of it is for whoever has pressed it.
    #[non_exhaustive]
    pub struct Pressed {
        /// A sentence.
        text: Option<String>,
        /// Values for fields of the page, as proposals: nothing of it is saved.
        values: Option<BTreeMap<String, Data>>,
        /// Where to go now.
        link: Option<super::Address>,
        /// Blocks to show below the button.
        blocks: Option<Vec<super::Block>>,
        /// Of a button for chosen objects: what has become of each, in the order of the request.
        objects: Option<Vec<Each>>,
    }
}

crate::record! {
    /// What a button has done to one of several objects.
    #[non_exhaustive]
    pub struct Each {
        /// Its name.
        object: String,
        /// Why nothing was done to it. Missing: it was done.
        refused: Option<Reason>,
        /// The same for people, or what there is to say of what was done.
        text: Option<String>,
        /// The version of the whole object now, `none` if it is gone.
        version: Option<Version>,
    }
}

impl Each {
    /// It was done to this one.
    pub fn done(object: impl Into<String>) -> Self {
        Self {
            object: object.into(),
            refused: None,
            text: None,
            version: None,
        }
    }

    /// Nothing was done to this one.
    pub fn refused(object: impl Into<String>, why: Refused) -> Self {
        Self {
            refused: Some(why.reason),
            text: Some(why.text),
            ..Self::done(object)
        }
    }
}

impl Pressed {
    /// Says something.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            values: None,
            link: None,
            blocks: None,
            objects: None,
        }
    }
}

crate::record! {
    /// A place in a request that a refusal is about.
    #[non_exhaustive]
    pub struct At {
        /// Which change, from 0 on.
        change: u32,
        /// The value.
        path: Option<String>,
        /// What is wrong, for people.
        text: Option<String>,
        /// In a conflict: what it is now. Missing if it is not there, secret or too long.
        value: Option<Data>,
        /// In a conflict: its version now.
        version: Option<Version>,
        /// In a conflict: who has changed it last, if that is known.
        by: Option<By>,
    }
}

impl At {
    /// A change.
    pub fn new(change: usize) -> Self {
        Self {
            change: u32::try_from(change).unwrap_or(u32::MAX),
            path: None,
            text: None,
            value: None,
            version: None,
            by: None,
        }
    }

    /// One value of it.
    #[must_use]
    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Says what is wrong.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// The version the value has now.
    #[must_use]
    pub fn now(mut self, value: Option<Data>, version: Version) -> Self {
        (self.value, self.version) = (value, Some(version));
        self
    }
}

/// So many bytes of places a refusal has at most; the others are only counted, in `left-out`.
pub(super) const MOST_PLACES: usize = 256 << 10;

impl Refused {
    /// Names the places in the request it is about. What does not fit is counted in `left-out`.
    #[must_use]
    pub fn at_places(self, places: Vec<At>) -> Self {
        let all = places.len();
        let mut bytes = 0;
        let mut places = places;
        places.retain(|place| {
            bytes += place.size();
            bytes <= MOST_PLACES
        });
        let left = u32::try_from(all - places.len()).unwrap_or(u32::MAX);
        let refused = self.with(AT, places);
        if left > 0 {
            refused.with("left-out", left)
        } else {
            refused
        }
    }

    /// The places in the request it is about. One that cannot be read is left out.
    pub fn places(&self) -> Vec<At> {
        let Some(Data::List(all)) = self.get::<Data>(AT) else {
            return Vec::new();
        };
        let read = |one| At::read(one, Unknown::Skipped).ok();
        all.iter().filter_map(read).collect()
    }
}

/// What became of `apply`, `check` or `do`, if it was not refused.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Outcome<T> {
    /// It is done and counts.
    #[non_exhaustive]
    Done {
        /// What was done.
        done: T,
        /// Whether it is on the disk. If not, `order` says when it is.
        saved: bool,
    },
    /// It goes on. `order` says how far it is, by this id.
    Order(String),
    /// Nothing has happened: a person should agree to this first. Then the same again with `asked`.
    Ask(String),
    /// The answer is of a kind this version does not know. It may have happened: never ask for the
    /// same again, but ask `order`, or read and compare.
    Unclear,
}

impl<T: Value> Outcome<T> {
    /// It is done.
    pub const fn done(done: T, saved: bool) -> Self {
        Self::Done { done, saved }
    }

    /// The answer as it is sent; one that is [unclear](Self::Unclear) says nothing that is known.
    pub fn into_data(self) -> Data {
        let fields = match self {
            Self::Done { done, saved } => {
                vec![(DONE, done.into_data()), ("saved", saved.into())]
            }
            Self::Order(id) => vec![(ORDER, id.into())],
            Self::Ask(text) => vec![(ASK, CONFIRM.into()), (TEXT, text.into())],
            Self::Unclear => vec![("unclear", true.into())],
        };
        let fields = fields.into_iter();
        Data::Fields(
            fields
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
        )
    }

    /// Reads what came back. A refusal is a [`Fault::Refused`]: nothing has happened. So is a question
    /// this version cannot put to anybody.
    pub fn read(answer: SdkResult<Data>) -> Result<Self, Fault> {
        let answer = answer.map_err(Fault::of)?;
        // This order is part of the interface, for an answer that has several.
        if let Some(refused) = refusal(&answer) {
            return Err(refused.into());
        }
        let text = |name| match answer.field(name) {
            Some(Data::Text(text)) => text.clone(),
            _ => String::new(),
        };
        if answer.field(ASK).is_some() {
            return if text(ASK) == CONFIRM {
                Ok(Self::Ask(text(TEXT)))
            } else {
                Err(Refused::new(text(ASK).as_str().into(), text(TEXT)).into())
            };
        }
        if let Some(Data::Text(id)) = answer.field(ORDER) {
            return Ok(Self::Order(id.clone()));
        }
        let done = answer
            .field(DONE)
            .map(|done| T::read(done, Unknown::Skipped));
        Ok(match done {
            // Not to be found out means not on the disk.
            Some(Ok(done)) => Self::done(done, answer.field("saved") == Some(&Data::Bool(true))),
            _ => Self::Unclear,
        })
    }
}

/// The refusal in an answer. Whatever stands behind `refused`, it is one.
pub(super) fn refusal(answer: &Data) -> Option<Refused> {
    let word = answer.field("refused")?;
    Some(Refused::find(answer).unwrap_or_else(|| {
        let text = format!("the reason cannot be read: {}", crate::Shown(word));
        Refused::new("".into(), text)
    }))
}

/// What `check` answers.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Checked {
    /// It would work.
    Fine(Vec<Would>),
    /// It would work once a person has agreed to this.
    Ask(String),
    /// Nobody can say beforehand.
    Unknown,
}

impl Checked {
    /// The answer as it is sent.
    pub fn into_data(self) -> Data {
        let fields = match self {
            Self::Fine(all) => vec![(CHECKED, all.into_data())],
            Self::Ask(text) => vec![(ASK, CONFIRM.into()), (TEXT, text.into())],
            Self::Unknown => Vec::new(),
        };
        let fields = fields.into_iter();
        Data::Fields(
            fields
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
        )
    }

    /// Reads what came back.
    pub fn read(answer: SdkResult<Data>) -> Result<Self, Fault> {
        let fields = answer.clone();
        match Outcome::<Data>::read(answer)? {
            Outcome::Ask(text) => Ok(Self::Ask(text)),
            _ => Ok(match fields.map_err(Fault::of)?.field(CHECKED) {
                Some(all) => {
                    let all = Vec::<Would>::read(all, Unknown::Skipped);
                    all.map_or(Self::Unknown, Self::Fine)
                }
                None => Self::Unknown,
            }),
        }
    }
}

crate::words! {
    /// How a request has ended.
    pub enum End {
        /// All of it is done and on the disk.
        Done = "done",
        /// It counts, but is not on the disk, and nobody tries any more; `text` says why.
        Unsaved = "unsaved",
        /// It was refused, and nothing has changed.
        Refused = "refused",
        /// It has failed or was stopped, and a part may have happened. So may it with a word
        /// nobody knows.
        Failed = "failed",
    }
}

crate::record! {
    /// How far a request is.
    #[non_exhaustive]
    pub struct Progress {
        /// The share that is done, from 0 to 1, if that is known.
        share: Option<f64>,
        /// What it is doing, or why it is not done yet.
        text: Option<String>,
        /// How it has ended. Missing: it goes on.
        end: Option<End>,
        /// What the request was answered, or would have been.
        answer: Option<Data>,
        /// While it goes on, whether it would stop now if it were asked to. Missing: it would not.
        cancel: Option<bool>,
    }
}

impl Progress {
    /// It goes on.
    pub const fn going_on() -> Self {
        Self {
            share: None,
            text: None,
            end: None,
            answer: None,
            cancel: None,
        }
    }

    /// It is over.
    pub const fn over(end: End, answer: Option<Data>) -> Self {
        Self {
            share: None,
            text: None,
            end: Some(end),
            answer,
            cancel: None,
        }
    }

    /// Says more.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Says whether it would stop now, with [`Order::cancel`](super::Order::cancel). That may be
    /// another answer later. A panel offers "stop" only after `true`: without this nothing can be
    /// stopped.
    #[must_use]
    pub const fn can_stop(mut self, can: bool) -> Self {
        self.cancel = Some(can);
        self
    }
}

/// Reads an answer that is either a refusal or this.
pub(super) fn plain<A: Value>(answer: SdkResult<Data>) -> Result<A, Fault> {
    let answer = answer.map_err(Fault::of)?;
    if let Some(refused) = refusal(&answer) {
        return Err(refused.into());
    }
    A::read(&answer, Unknown::Skipped).map_err(|wrong: Wrong| {
        let text = format!("the answer cannot be read: {wrong}");
        Error::new(ErrorCode::Unclear, text).into()
    })
}
