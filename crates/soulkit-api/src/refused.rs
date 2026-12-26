//! A no that belongs to the matter, and all the ways a call can go wrong.

use std::collections::BTreeMap;
use std::fmt::{self, Display};

use soulshale_plugin::calls::Data;
use soulshale_plugin::{Error, ErrorCode};

use crate::value::{Unknown, Value, Wrong};

/// The field by which a refusal is known.
const REFUSED: &str = "refused";
const TEXT: &str = "text";

crate::words! {
    /// Why something was refused. A plugin can have words of its own beside these, as
    /// [`Other`](Self::Other).
    pub enum Reason {
        /// There is no such thing; `what` names it.
        NotFound = "not-found",
        /// The name is taken.
        Exists = "exists",
        /// A value is not as the caller has seen it; [`Refused::conflicts`] names each one.
        Conflict = "conflict",
        /// The world is not loaded.
        NotLoaded = "not-loaded",
        /// A text cannot be read; `at` is the place in it.
        Unreadable = "unreadable",
        /// A limit of the settings; `limit` is its value.
        Limit = "limit",
        /// Another plugin has cancelled the event before it.
        RefusedByPlugin = "refused-by-plugin",
        /// The data have a mistake and are locked until somebody has corrected it.
        Closed = "closed",
        /// The player has to be in the game for this.
        Offline = "offline",
        /// The operator has switched this off, or shut the calling plugin out.
        Off = "off",
        /// The plugin is about to stop.
        Stopping = "stopping",
        /// There is something in the request this version does not know or cannot read; `field`
        /// names it.
        NotUnderstood = "not-understood",
        /// A value is not allowed.
        Invalid = "invalid",
        /// Whoever asks may not do this.
        NotAllowed = "not-allowed",
        /// It is at work on something else. The same can be asked for again.
        Busy = "busy",
        /// It could not be written to the disk, and so it was not done.
        NotSaved = "not-saved",
    }
}

/// The other plugin has said no, and nothing has changed.
///
/// ```
/// use soulkit_api::{Reason, Refused};
///
/// let full = Refused::new(Reason::Limit, "the zoo has room for 40 animals").with("limit", 40);
/// assert_eq!(full.get::<u32>("limit"), Some(40));
/// // A word of the plugin's own.
/// let asleep = Refused::new("asleep".into(), "the lion sleeps");
/// assert_eq!(asleep.reason.word(), "asleep");
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    /// Why. Enough to choose a text for a player.
    pub reason: Reason,
    /// One English sentence for a log.
    pub text: String,
    more: BTreeMap<String, Data>,
}

impl Refused {
    /// A refusal.
    pub fn new(reason: Reason, text: impl Into<String>) -> Self {
        Self {
            reason,
            text: text.into(),
            more: BTreeMap::new(),
        }
    }

    /// There is no such thing.
    pub fn not_found(what: &str) -> Self {
        Self::new(Reason::NotFound, format!("there is no {what}")).with("what", what.to_owned())
    }

    /// Says more in a field.
    #[must_use]
    pub fn with(mut self, field: &str, value: impl Value) -> Self {
        self.more.insert(field.to_owned(), value.into_data());
        self
    }

    /// What it says more in a field; `None` if it says nothing there that this type can hold.
    pub fn get<T: Value>(&self, field: &str) -> Option<T> {
        T::read(self.more.get(field)?, Unknown::Skipped).ok()
    }

    pub(crate) fn into_data(self) -> Data {
        let mut fields = self.more;
        fields.insert(REFUSED.to_owned(), self.reason.into_data());
        fields.insert(TEXT.to_owned(), Data::Text(self.text));
        Data::Fields(fields)
    }

    /// The refusal in an answer, if it is one.
    pub(crate) fn find(answer: &Data) -> Option<Self> {
        let Data::Fields(fields) = answer else {
            return None;
        };
        let reason = Reason::read(fields.get(REFUSED)?, Unknown::Skipped).ok()?;
        let text = fields.get(TEXT);
        let text = text.and_then(|text| String::read(text, Unknown::Skipped).ok());
        let more = fields.iter();
        let more = more.filter(|(name, _)| !matches!(name.as_str(), REFUSED | TEXT));
        Some(Self {
            reason,
            text: text.unwrap_or_default(),
            more: more
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
        })
    }
}

impl Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "refused ({}): {}", self.reason.word(), self.text)
    }
}

/// Why a call has no answer.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Fault {
    /// The plugin is not there, does not run, or is older than needed, as the text says. Nothing has
    /// happened.
    Missing(String),
    /// It has said no, and nothing has changed.
    Refused(Refused),
    /// The call itself was wrong or did not get through. The
    /// [code](soulshale_plugin::calls#when-a-call-fails) says whether something can have happened.
    /// A mistake in the request comes as `Other`, with the name of the field in its text.
    Failed(Error),
}

impl Fault {
    /// The refusal, if it is one.
    pub fn refused(&self) -> Option<&Refused> {
        match self {
            Self::Refused(refused) => Some(refused),
            _ => None,
        }
    }

    /// Whether something can have happened all the same. Then do not call again, but ask.
    pub fn is_unclear(&self) -> bool {
        matches!(self, Self::Failed(error) if error.code() == ErrorCode::Unclear)
    }

    /// What the server says of a call that has no answer.
    pub(crate) fn of(error: Error) -> Self {
        match (error.code(), error.message()) {
            (ErrorCode::NotFound | ErrorCode::Disabled, Some(text)) => {
                Self::Missing(text.to_owned())
            }
            (ErrorCode::NotFound | ErrorCode::Disabled, None) => {
                Self::Missing("the other plugin is not there".to_owned())
            }
            _ => Self::Failed(error),
        }
    }
}

impl Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(text) => f.write_str(text),
            Self::Refused(refused) => refused.fmt(f),
            Self::Failed(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Fault {}

impl From<Refused> for Fault {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused)
    }
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

impl From<Wrong> for Fault {
    fn from(wrong: Wrong) -> Self {
        Self::Failed(wrong.into())
    }
}

impl From<Fault> for Error {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Missing(text) => Self::new(ErrorCode::NotFound, text),
            Fault::Refused(refused) => Self::msg(refused.to_string()),
            Fault::Failed(error) => error,
        }
    }
}
