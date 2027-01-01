//! Pages by which people change a plugin in the browser, or programs do.
//!
//! A plugin offers an interface `<its id>:panel` that says which values and objects it has, what
//! they may be, and changes them. Whoever wants to can read it; without a reader nothing happens.
//! [`docs/panel.md`](https://github.com/hthoene/SoulKit/blob/main/docs/panel.md) holds the agreement, for plugins in any language; here is the Rust side of it.
//!
//! **It only grows.** Every later 1.x is this one with additions, and so is 1.0 over the draft 0.2.
//!
//! | | For |
//! |---|---|
//! | [`Description`], [`PageInfo`], [`PageText`], [`Block`], [`Shape`] | what there is |
//! | [`Change`], [`Outcome`], [`Progress`], [`At`] | changing it |
//! | [`Import`], [`Export`], [`Preview`] | files into the plugin and out of it |
//! | [`Reader`], [`readable`] | the side that reads and changes: a panel, or a program for agents |
//! | [`Owner`], [`offer`] | the side that has the values. `soulkit-server::panel` does nearly all of it |
//! | `testing` | a panel that tries out an owner, with the feature `testing` |
//!
//! ```
//! use soulkit_api::panel::{Asked, Asks, Person, Reader, Shape};
//! use soulkit_api::sdk::data;
//!
//! // An owner that knows nothing but one page, as a call would reach it.
//! let shop = |function: &str, _request| Ok(match function {
//!     "describe" => data!({ "pages": vec![data!({ "id": "prices", "title": "Prices" })] }),
//!     _ => data!({ "refused": "not-found", "text": "there is nothing" }),
//! });
//! let reader = Reader::new(&shop, Asked::by(Person::new(Asks::Console)));
//! let pages = reader.describe()?.pages;
//! assert_eq!((pages.len(), &*pages[0].id), (1, "prices"));
//! assert!(reader.page("prices").unwrap_err().refused().is_some());
//! # Ok::<(), soulkit_api::Fault>(())
//! ```

use soulshale_plugin::Ctx;
use soulshale_plugin::calls::{Call, Data};

use crate::function::{Access, Function};
use crate::offer::{Offer, Threading};
use crate::refused::Refused;

mod answer;
mod block;
mod file;
mod page;
mod reader;
mod request;
mod shape;
#[cfg(feature = "testing")]
pub mod testing;
#[cfg(test)]
mod tests;
mod version;

pub use answer::{
    At, Changed, Checked, Each, End, Origin, Outcome, Pressed, Progress, Proposals, Row, Rows,
    Stamped, State, Values, Would,
};
pub use block::{Address, Block, Column, NOBODY, Noun, Sequence, Size, When};
pub use file::{Export, Given, Import, Incoming, Outgoing, Piece, Preview, Taken, Whole};
pub use page::{Description, Holds, Making, PageInfo, PageText, Verb, verify, verify_page};
pub use reader::Reader;
pub use request::{
    Apply, Asked, Asks, Change, Check, Chosen, LANGUAGE, Limits, List, Most, Options, Order,
    PageAsk, Person, Press, Read, Set, Sort, Where, not_understood,
};
pub use shape::{Kind, LEGACY, MINIMESSAGE, Part, Shape};
pub use version::{FILE_KEPT, Readable, patience, readable};

/// What stands behind the `:` in the name of the interface.
pub const NAME: &str = "panel";

/// The version of the agreement, which is that of the interface. Whoever looks for pages asks
/// [`readable`] instead.
pub const VERSION: (u32, u32) = (1, 0);

/// The draft before 1.0, which has nothing 1.0 has not. Offered beside [`VERSION`], with the same
/// functions, for panels that know nothing newer. The first version of this library after
/// 30 June 2027 no longer offers it. It stays [`readable`].
pub const DRAFT: (u32, u32) = (0, 2);

/// How deep blocks and shapes lie in each other at most.
pub const MOST_LEVELS: usize = 8;

/// How many letters the name of a page or a word has at most, and the id of a request.
pub const MOST_NAME: usize = 64;

/// How many letters a path, the id of a block, which a button is too, the name of an object and a
/// place to go on have at most.
pub const MOST_PATH: usize = 256;

/// The ability of an owner to pass over rows of a list, with [`List::skip`].
pub const JUMP: &str = "jump-1";

/// The ability to take files with [`IMPORT`] and to give some with [`EXPORT`].
pub const FILES: &str = "file-1";

/// The ability to do something to [several chosen objects](Block::for_chosen) of a table at once, with
/// [`Press::objects`].
pub const CHOSEN: &str = "chosen-1";

/// The ability to answer what would be with values nobody has saved yet, with [`Read::with`].
pub const UNSAVED: &str = "unsaved-1";

/// How many bytes a part of a file has at most.
pub const MOST_PIECE: usize = 64 << 10;

/// What a request can have that not every owner understands: the function, the field, and the
/// ability the owner has to name for it.
pub(crate) const ABILITIES: [(&str, &str, &str); 4] = [
    ("list", "skip", JUMP),
    ("do", "file", FILES),
    ("do", "objects", CHOSEN),
    ("read", "with", UNSAVED),
];

/// Says which pages there are.
pub const DESCRIBE: Function<(), Description> =
    Function::open("describe", "Which pages there are.");
/// Says what a page is made of.
pub const PAGE: Function<PageAsk, PageText> =
    Function::restricted("page", "What a page is made of.");
/// Gives the values of a page or of one object.
pub const READ: Function<Read, Values> =
    Function::restricted("read", "The values of a page or of one of its objects.");
/// Gives the objects of a page.
pub const LIST: Function<List, Rows> = Function::restricted("list", "The objects of a page.");
/// Proposes values.
pub const OPTIONS: Function<Options, Proposals> =
    Function::restricted("options", "Proposals for a value.");
/// Says whether changes would work. The answer is a [`Checked`].
pub const CHECK: Function<Check, ()> =
    Function::restricted("check", "Whether changes would work. Nothing happens.");
/// Changes values and objects. The answer is an [`Outcome`] with a list of [`Changed`].
pub const APPLY: Function<Apply, ()> =
    Function::change("apply", "Changes values and objects, all or nothing.");
/// Says what became of a request.
pub const ORDER: Function<Order, Progress> =
    Function::change("order", "What became of apply or do, by its number.");
/// Presses a button. The answer is an [`Outcome`] with a [`Pressed`].
pub const DO: Function<Press, ()> = Function::change("do", "Presses a button.");

/// Takes a file piece by piece, and says what it would do.
pub const IMPORT: Function<Import, Taken> = Function::change(
    "import",
    "Takes a file piece by piece, and says what it would do.",
);
/// Gives a file piece by piece.
pub const EXPORT: Function<Export, Given> =
    Function::restricted("export", "Gives a file piece by piece.");

/// What the event `<plugin>:panel-changed` is called behind the `:`.
pub const CHANGED: &str = "panel-changed";

crate::record! {
    /// The event `<plugin>:panel-changed`: values are others now, or objects have come or gone.
    #[non_exhaustive]
    pub struct News {
        /// The page.
        page: String,
        /// The object, if it is one.
        object: Option<String>,
        /// The values. Missing: anything on the page, or of the object, may be another one.
        paths: Option<Vec<String>>,
        /// Who has changed them.
        by: Option<crate::versions::By>,
    }
}

impl News {
    /// Anything on this page may be different.
    pub fn new(page: impl Into<String>) -> Self {
        Self {
            page: page.into(),
            object: None,
            paths: None,
            by: None,
        }
    }
}

crate::words! {
    /// How much something gives power over. Whoever lets people change it asks for more the more it
    /// is.
    pub enum Mark {
        /// Harmless, or easy to take back.
        Normal = "normal",
        /// Can hurt many, or cannot be taken back.
        Careful = "careful",
        /// Can give rights, run commands, load or name files, or open the server to others. So
        /// does everything without a mark.
        Power = "power",
        /// Tells something about people.
        Private = "private",
        /// Can only be changed in the file.
        Locked = "locked",
    }
}

impl Mark {
    /// The mark that counts: a word nobody knows is power.
    #[must_use]
    pub fn known(self) -> Self {
        match self {
            Self::Other(_) => Self::Power,
            known => known,
        }
    }
}

crate::words! {
    /// When a new value counts.
    pub enum Counts {
        /// At once.
        Now = "now",
        /// After the plugin has read its files again.
        Reload = "reload",
        /// After the next start of the server.
        Restart = "restart",
    }
}

crate::record! {
    /// A word somebody can choose.
    #[non_exhaustive]
    pub struct Choice {
        /// What is sent.
        value: String,
        /// What people read; missing: the same.
        title: Option<String>,
        /// What it means.
        help: Option<String>,
    }
}

impl PartialEq for Choice {
    fn eq(&self, other: &Self) -> bool {
        (&self.value, &self.title, &self.help) == (&other.value, &other.title, &other.help)
    }
}

impl Choice {
    /// A word that speaks for itself.
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            title: None,
            help: None,
        }
    }

    /// Is read by people like this.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
}

/// The side that has the values, without a server: what the functions answer. For tests, and for
/// [`offer`].
pub trait Owner: Send + Sync {
    /// The answer of a function. A refusal is an answer, too.
    fn answer(&self, function: &str, request: &Data) -> Data;

    /// Whether it has this function. `describe`, `page`, `read` and `apply` are always there.
    fn has(&self, function: &str) -> bool {
        let _ = function;
        true
    }
}

/// Everything that is offered, with who may call it.
pub(crate) const FUNCTIONS: [(&str, Access); 11] = [
    (DESCRIBE.name(), DESCRIBE.access()),
    (PAGE.name(), PAGE.access()),
    (READ.name(), READ.access()),
    (LIST.name(), LIST.access()),
    (OPTIONS.name(), OPTIONS.access()),
    (CHECK.name(), CHECK.access()),
    (APPLY.name(), APPLY.access()),
    (ORDER.name(), ORDER.access()),
    (DO.name(), DO.access()),
    (IMPORT.name(), IMPORT.access()),
    (EXPORT.name(), EXPORT.access()),
];

/// Adds the functions of the interface to an offer named `<plugin>:panel` in version [`VERSION`]. The
/// same once more in version [`DRAFT`] lets older panels read the pages.
/// `answer` gets the name of the function; `has` says which of them there are.
pub fn offer<P: Send + 'static, M: Threading<P>>(
    offer: Offer<'_, P, M>,
    has: impl Fn(&str) -> bool,
    answer: impl Fn(&str, &Ctx<'_>, &Call<'_>) -> Data + Clone + Send + Sync + 'static,
) -> Offer<'_, P, M> {
    let functions = FUNCTIONS.into_iter().filter(|(name, _)| has(name));
    functions.fold(offer, |offer, (name, access)| {
        let answer = answer.clone();
        offer.named(name, access, move |_, ctx, call| {
            Ok(answer(name, ctx, call))
        })
    })
}

/// A refusal as it is sent.
pub fn refused(refused: Refused) -> Data {
    refused.into_data()
}

/// Whether a text can be the name of a page or a word.
pub fn is_name(text: &str) -> bool {
    let is_letter = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-._".contains(&b);
    (1..=MOST_NAME).contains(&text.len()) && text.bytes().all(is_letter)
}
