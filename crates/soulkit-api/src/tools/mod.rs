//! Functions for AI agents and other programs that read what a function is for before they call it.
//!
//! A plugin offers an interface `<its id>:tools`: a function `describe` that lists the others with a
//! text and a JSON Schema, and those functions. Whoever wants to can read it. [`docs/tools.md`](https://github.com/hthoene/SoulKit/blob/main/docs/tools.md) holds
//! the agreement, for plugins in any language; here is the Rust side of it.
//!
//! | | For |
//! |---|---|
//! | [`Tools`], [`Tool`], [`Instead`], [`Caller`], [`Progress`] | the plugin that offers functions |
//! | [`Resource`], [`Prompt`], [`Kind`], [`Feed`] | what it can offer beside them: things to read, ready-made tasks, events |
//! | [`Offered`], [`call_later`], [`follow_later`], [`news_later`], [`Answer`], [`By`] | the one that reads and calls them |
//! | [`Schema`], [`json`] | what a function takes and answers, and the way from JSON and back |
//!
//! ```no_run
//! use soulkit_api::record;
//! use soulkit_api::tools::{Tool, Tools};
//! use soulshale_plugin::prelude::*;
//!
//! record! {
//!     /// What an animal is asked for.
//!     pub struct Animal {
//!         /// Its name, for example `lion`.
//!         name: String,
//!     }
//! }
//! record! {
//!     /// How hungry it is.
//!     pub struct Hunger {
//!         /// From 0 to 10; missing if there is no such animal.
//!         hunger: Option<u32>,
//!     }
//! }
//!
//! struct Zoo;
//!
//! impl Plugin for Zoo {
//!     fn load(load: &mut Load<Self>) -> Result<Self> {
//!         Tools::new(load, "zoo")
//!             .add(Tool::read("hunger", "How hungry an animal is."), |_, _, animal: Animal| {
//!                 Ok(Hunger { hunger: (animal.name == "lion").then_some(9) })
//!             })
//!             .register()?;
//!         Ok(Self)
//!     }
//! }
//! # fn main() {}
//! ```

use soulshale_plugin::calls::Data;
use soulshale_plugin::{BlockPos, Ctx, Error, ErrorCode, Owner, Result as SdkResult, Uuid};

use crate::api::Api;
use crate::function::Access;
use crate::refused::{Fault, Refused};
use crate::value::{Fields, Unknown, Value, Wrong};
use more::HAPPENED;
use order::ORDER;

pub mod json;
mod more;
mod offer;
mod offered;
mod order;
mod schema;
#[cfg(test)]
mod tests;

pub use more::{
    Blank, Feed, Happened, Kind, MOST_BLANKS, MOST_EVENT, MOST_MORE, MOST_PROMPT, News, Prompt,
    Resource, news_later,
};
pub use offer::Tools;
pub use offered::{LeftOut, Offered};
pub use order::{End, Follow, MOST_ORDER, Progress, follow_later};
pub use schema::{Schema, WorldName};

/// What stands behind the `:` in the name of the interface.
pub const NAME: &str = "tools";

/// The version of the agreement, which is that of the interface.
pub const VERSION: (u32, u32) = (1, 4);

/// How many functions a plugin can have.
pub const MOST_TOOLS: usize = 128;

/// How many bytes the whole description has at most.
pub const MOST_BYTES: usize = 64 * 1024;

/// How many letters the name of a function has at most.
pub const MOST_NAME: usize = 40;

/// How many letters a title has at most.
pub const MOST_TITLE: usize = 64;

/// How many letters the text of a function has at most.
pub const MOST_TEXT: usize = 600;

/// How many letters a guide has at most.
pub const MOST_GUIDE: usize = 4000;

/// The field of a request that says who asks.
const BY: &str = "_by";
/// The field of [`BY`] with the bounds of later versions, each under its word in [`Tool::heeds`].
const BOUNDS: &str = "bounds";
/// The field in which readers let an agent say for which player it asks.
pub const FOR: &str = "for";
/// The field by which a question is known, and what stands in it.
const ASK: (&str, &str) = ("ask", "confirm");
const TEXT: &str = "text";

crate::words! {
    /// What a function does to the server.
    pub enum Class {
        /// It changes nothing.
        Read = "read",
        /// It changes something that can be undone, or does little harm.
        Change = "change",
        /// It destroys something, stops something or gives power.
        Danger = "danger",
    }
}

crate::words! {
    /// Something a call can be bound to, by the field of `_by` that says it.
    pub enum Bound {
        /// The rights of a player.
        Player = "player",
        /// An area.
        Area = "area",
        /// A number of blocks.
        Blocks = "blocks",
    }
}

impl Class {
    /// The class that counts: a word nobody knows is a danger.
    #[must_use]
    pub fn known(self) -> Self {
        match self {
            Self::Other(_) => Self::Danger,
            known => known,
        }
    }
}

crate::record! {
    /// A function, as `describe` lists it.
    #[non_exhaustive]
    pub struct Tool {
        /// Its name in the interface: lower-case letters, digits, `.`, `-` and `_`, beginning with a
        /// letter, at most 40.
        name: String,
        /// A name for people, at most 64 letters.
        title: Option<String>,
        /// What it does and when to use it, at most 600 letters. The first sentence should be enough
        /// to choose it.
        text: String,
        /// What it does to the server.
        class: Class = Class::Danger,
        /// The JSON Schema of the request. Missing: it takes nothing.
        input: Schema = Schema::of::<()>(),
        /// The JSON Schema of the answer. Missing: any fields.
        output: Schema = Schema::any(),
        /// Further rights the reader should ask for, by the names the reader gives them.
        needs: Vec<String> = Vec::new(),
        /// Whether the answer tells what not everybody may know.
        private: bool = false,
        /// Whether the answer holds text strangers have written, such as chat or signs.
        foreign: bool = false,
        /// Whether it can take longer than a moment: up to 30 seconds, or as an order.
        long: bool = false,
        /// Whether what it does can be undone.
        undo: bool = false,
        /// Whether it can say what it would do without doing it.
        preview: bool = false,
        /// What it keeps to if a call is bound to it. Whoever binds a call has to look here first: a
        /// function that does not know a bound passes over it.
        heeds: Vec<Bound> = Vec::new(),
    }
}

impl Tool {
    /// A function that changes nothing.
    pub fn read(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(name.into(), text.into(), Class::Read)
    }

    /// A function whose effect can be undone, or does little harm.
    pub fn change(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(name.into(), text.into(), Class::Change)
    }

    /// A function that destroys, stops or gives power.
    pub fn danger(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(name.into(), text.into(), Class::Danger)
    }

    fn new(name: String, text: String, class: Class) -> Self {
        Self {
            name,
            title: None,
            text,
            class,
            input: Schema::of::<()>(),
            output: Schema::any(),
            needs: Vec::new(),
            private: false,
            foreign: false,
            long: false,
            undo: false,
            preview: false,
            heeds: Vec::new(),
        }
    }

    /// Takes the fields of `I` and answers those of `O`. [`Tools`] does this by itself.
    #[must_use]
    pub fn of<I: Fields, O: Fields>(mut self) -> Self {
        (self.input, self.output) = (Schema::of::<I>(), Schema::of::<O>());
        self
    }

    /// Has a name for people.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Needs one more right.
    #[must_use]
    pub fn needs(mut self, right: impl Into<String>) -> Self {
        self.needs.push(right.into());
        self
    }

    /// Tells what not everybody may know. It is restricted then, even if it only reads.
    #[must_use]
    pub fn private(mut self) -> Self {
        self.private = true;
        self
    }

    /// Answers text strangers have written.
    #[must_use]
    pub fn foreign(mut self) -> Self {
        self.foreign = true;
        self
    }

    /// Can take up to 30 seconds, or goes on after that as an [order](Instead::Order).
    #[must_use]
    pub fn long(mut self) -> Self {
        self.long = true;
        self
    }

    /// Can be undone.
    #[must_use]
    pub fn undo(mut self) -> Self {
        self.undo = true;
        self
    }

    /// Can say what it would do. It has to look at [`Caller::preview`] then, so it is added with
    /// [`Tools::add_by`].
    #[must_use]
    pub fn preview(mut self) -> Self {
        self.preview = true;
        self
    }

    /// Keeps to these bounds, which [`Caller::player`], [`Caller::area`] and [`Caller::blocks`] say.
    /// It has to look at each of them, so it is added with [`Tools::add_by`]. A call with another
    /// bound is refused by itself, also with one of a later version.
    #[must_use]
    pub fn heeds(mut self, bounds: impl IntoIterator<Item = Bound>) -> Self {
        self.heeds.extend(bounds);
        self
    }

    /// Who may call it, which follows from what it does.
    pub fn access(&self) -> Access {
        match (&self.class, self.private) {
            (Class::Read, false) => Access::Open,
            (Class::Read, true) => Access::Restricted,
            _ => Access::Change,
        }
    }

    /// Says what is wrong with the description, with the name of the field.
    pub fn verify(&self) -> Result<(), Wrong> {
        self.verify_texts()?;
        self.input.verify().map_err(|w| w.within("input"))?;
        self.output.verify().map_err(|w| w.within("output"))?;
        let has = |schema: &Schema, is: &dyn Fn(&str) -> bool| {
            schema.names().find(|name| is(name)).map(str::to_owned)
        };
        if let Some(name) = has(&self.input, &|name| name.starts_with('_')) {
            let what = "names with _ in front belong to the agreement";
            return Err(Wrong::new(what).within(&name).within("input"));
        }
        if self.heeds.contains(&Bound::Player) && self.input.names().any(|name| name == FOR) {
            let what = "readers use this name to let an agent say for which player it asks";
            return Err(Wrong::new(what).within(FOR).within("input"));
        }
        if let Some(name) = has(&self.output, &|name| {
            ["refused", ASK.0, ORDER].contains(&name)
        }) {
            let what = "a refusal, a question or an order is known by this name";
            return Err(Wrong::new(what).within(&name).within("output"));
        }
        Ok(())
    }

    fn verify_texts(&self) -> Result<(), Wrong> {
        is_name(&self.name).map_err(|w| w.within("name"))?;
        if [crate::extension::DESCRIBE, ORDER, HAPPENED].contains(&self.name.as_str()) {
            let what =
                "the functions of the agreement itself are called describe, order and happened";
            return Err(Wrong::new(what).within("name"));
        }
        is_text(&self.text, MOST_TEXT).map_err(|w| w.within("text"))?;
        let title = self.title.as_deref();
        title.map_or(Ok(()), |title| {
            is_text(title, MOST_TITLE).map_err(|w| w.within("title"))
        })
    }

    fn plain_name(&self) -> String {
        plain_name(&self.name)
    }
}

/// Whether functions and what stands beside them can be called like this.
fn is_name(name: &str) -> Result<(), Wrong> {
    let is_letter =
        |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_');
    let is_name = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.len() <= MOST_NAME
        && name.chars().all(is_letter);
    is_name.then_some(()).ok_or_else(|| {
        Wrong::new(format!(
            "it has at most {MOST_NAME} lower-case letters, digits, dots, - and _, and begins with a \
             letter"
        ))
    })
}

/// A name as agents see it, for whom `.`, `-` and `_` are the same.
fn plain_name(name: &str) -> String {
    name.replace(['.', '-'], "_")
}

/// Whether there is a text, and not too much of it.
fn is_text(text: &str, most: usize) -> Result<(), Wrong> {
    if text.trim().is_empty() {
        return Err(Wrong::new("it is empty"));
    }
    match text.chars().count() {
        count if count > most => Err(Wrong::new(format!(
            "it has {count} letters, at most {most}"
        ))),
        _ => Ok(()),
    }
}

crate::record! {
    /// What `describe` answers. What a later version adds is passed over.
    struct Description {
        /// The functions, at most 128.
        tools: Vec<Tool>,
        /// How they work together, at most 4000 letters.
        guide: Option<String>,
        /// What can be read by an address, at most 32.
        resources: Vec<Resource> = Vec::new(),
        /// Ready-made tasks, at most 32.
        prompts: Vec<Prompt> = Vec::new(),
        /// The kinds of events, at most 32.
        events: Vec<Kind> = Vec::new(),
    }
}

crate::record! {
    /// A box of blocks in a world.
    pub struct Area {
        /// The id of the world.
        world: String,
        /// One corner.
        from: BlockPos,
        /// The opposite corner. Both belong to it.
        to: BlockPos,
    }
}

crate::record! {
    /// Who has asked for a call, and what it is bound to: the field `_by` of a request.
    pub struct By {
        /// The agent, by the name people know it by.
        agent: Option<String>,
        /// Whether a person has agreed to exactly this request.
        confirmed: bool = false,
        /// Whether the function shall only say what it would do.
        preview: bool = false,
        /// The player for whom the agent asks. They are in the game and have allowed it. Only for a
        /// function that [heeds](Tool::heeds) it, as the next two.
        player: Option<Uuid>,
        /// Nothing outside of this may change.
        area: Option<Area>,
        /// No more blocks may change.
        blocks: Option<u64>,
    }
}

impl By {
    /// This agent, bound to nothing.
    pub const fn agent(name: Option<String>) -> Self {
        Self {
            agent: name,
            confirmed: false,
            preview: false,
            player: None,
            area: None,
            blocks: None,
        }
    }
}

/// Who calls a function, for [`Tools::add_by`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Caller<'a> {
    /// The id of the plugin that calls, for which the server vouches.
    pub plugin: &'a str,
    /// The agent behind it, by the word of that plugin.
    pub agent: Option<String>,
    /// Whether a person has agreed to exactly this request, by the word of that plugin.
    pub confirmed: bool,
    /// Whether the function shall only say what it would do. Never set for a function without
    /// [`Tool::preview`], which refuses such a call by itself.
    pub preview: bool,
    /// The player for whom the agent asks, by the word of that plugin: they are in the game and have
    /// allowed it. The call may do what they may do themself and nothing more, and nothing that only
    /// a right of an operator lets them do. Never set for a function that does not
    /// [heed](Tool::heeds) it, as the next two.
    pub player: Option<Uuid>,
    /// Nothing outside of this may change.
    pub area: Option<Area>,
    /// No more blocks may change. [`Progress::blocks`] says how many have.
    pub blocks: Option<u64>,
}

/// What a function says instead of its answer. All faults of a call become one with `?` and `into`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Instead {
    /// Nothing has happened yet: a person should agree first, and this is what they are asked. The
    /// same request comes again with [`Caller::confirmed`].
    Ask(String),
    /// It has begun and goes on by itself: an order with this id, at most 64 letters long.
    /// [`Tools::orders`] says how far it is.
    Order(String),
    /// It is refused, or has failed.
    Fault(Fault),
}

impl<T: Into<Fault>> From<T> for Instead {
    fn from(fault: T) -> Self {
        Self::Fault(fault.into())
    }
}

impl Instead {
    /// What is sent.
    pub(crate) fn into_data(self) -> SdkResult<Data> {
        match self {
            Self::Ask(text) => Ok(crate::value::schema([
                (ASK.0, ASK.1.into()),
                (TEXT, text.into()),
            ])),
            Self::Order(id) => Ok(crate::value::schema([(ORDER, id.into())])),
            Self::Fault(Fault::Refused(refused)) => Ok(refused.into_data()),
            Self::Fault(fault) => Err(fault.into()),
        }
    }
}

/// What a function has said.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// It is done, and these are the fields of the answer.
    Done(Data),
    /// Nothing has happened: a person should agree to this first. Then the same request again, with
    /// [`By::confirmed`].
    Ask(String),
    /// It has begun and goes on by itself. [`follow_later`] says how far it is, by this id.
    Order(String),
}

impl Answer {
    /// Reads what came back from a call. A refusal is a [`Fault::Refused`].
    pub fn read(answer: SdkResult<Data>) -> Result<Self, Fault> {
        let answer = answer.map_err(Fault::of)?;
        if let Some(refused) = Refused::find(&answer) {
            return Err(refused.into());
        }
        let Data::Fields(fields) = &answer else {
            // The function did run.
            let what = "the answer has no fields";
            return Err(Error::new(ErrorCode::Unclear, what).into());
        };
        let text = |name| match fields.get(name) {
            Some(Data::Text(text)) => text.as_str(),
            _ => "",
        };
        Ok(if text(ASK.0) == ASK.1 {
            Self::Ask(text(TEXT).to_owned())
        } else if is_order(text(ORDER)) {
            Self::Order(text(ORDER).to_owned())
        } else {
            Self::Done(answer)
        })
    }
}

/// Whether an order can have this id.
fn is_order(id: &str) -> bool {
    !id.is_empty() && id.len() <= MOST_ORDER
}

/// Calls a function of an interface `<plugin>:tools`, from any thread. `input` is what
/// [`Schema::check`] has let through. `reply` gets the answer on `owner`, exactly once and after 30
/// seconds at the latest; after an error here it does not run.
///
/// If the answer [is unclear](Fault::is_unclear), it may have happened: do not call again.
pub fn call_later(
    api: &Api,
    owner: Owner,
    tool: &str,
    input: Data,
    by: By,
    reply: impl FnOnce(&Ctx<'_>, Result<Answer, Fault>) -> SdkResult<()> + Send + 'static,
) -> Result<(), Fault> {
    let request = signed(input, by)?;
    let reply = move |ctx: &Ctx<'_>, answer| reply(ctx, Answer::read(answer));
    let called = api.functions().call_later(owner, tool, request, reply);
    called.map_err(Fault::of)
}

/// The request with the name of who asks.
fn signed(input: Data, by: By) -> Result<Data, Wrong> {
    let Data::Fields(mut fields) = input else {
        return Err(Wrong::other("fields", &input));
    };
    fields.insert(BY.to_owned(), by.into_data());
    Ok(Data::Fields(fields))
}

/// Who asks, taken out of a request.
struct Unsigned {
    /// The request without it.
    input: Data,
    by: By,
    /// A bound of a later version, which nothing here can keep to.
    later: Option<String>,
}

/// Takes who asks out of a request. `None`: nobody has said it, and the request is as it was.
fn unsigned(request: &Data) -> Result<Option<Unsigned>, Wrong> {
    let Some(data) = request.field(BY) else {
        return Ok(None);
    };
    // What a later version says beside the bounds is only information.
    let by = By::read(data, Unknown::Skipped).map_err(|wrong| wrong.within(BY))?;
    let later = match data.field(BOUNDS) {
        None => None,
        Some(Data::Fields(bounds)) => bounds.keys().next().cloned(),
        Some(other) => return Err(Wrong::other("fields", other).within(BOUNDS).within(BY)),
    };
    let mut input = request.clone();
    if let Data::Fields(fields) = &mut input {
        fields.remove(BY);
    }
    Ok(Some(Unsigned { input, by, later }))
}
