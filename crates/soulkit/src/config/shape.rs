//! What a program can know about a setting without its rule: what is allowed, what it gives power
//! over, when it counts. A page for settings can be made from that.

use std::borrow::Cow;
use std::fmt::{Debug, Formatter};

/// What a [`Rule`](super::Rule) allows. A value outside of it is refused by
/// [`Rule::read`](super::Rule::read), which always has the last word.
///
/// ```
/// use soulkit::config::{List, Rule, Shape, Whole};
///
/// let shape = List(Whole(1_u8, 9), 3).shape();
/// assert_eq!(shape, Shape::list(Shape::whole(1, 9), 3));
/// ```
///
/// A later version can have more kinds, and say more about one. So they are made with the functions
/// here, and read with `..` behind the fields.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Shape {
    /// `true` or `false`.
    Switch,
    /// A whole number, both ends included.
    #[non_exhaustive]
    Whole {
        /// The lowest.
        from: i64,
        /// The highest.
        to: i64,
    },
    /// A number, both ends included.
    #[non_exhaustive]
    Decimal {
        /// The lowest.
        from: f64,
        /// The highest.
        to: f64,
    },
    /// Any text of this length, counted in characters.
    #[non_exhaustive]
    Text {
        /// The fewest characters.
        least: usize,
        /// The most, if there is a limit.
        most: Option<usize>,
        /// How colours are written in it, if it can have some: `minimessage` for `<gold>Name`,
        /// `legacy` for `&6Name`.
        markup: Option<&'static str>,
    },
    /// One of these words.
    #[non_exhaustive]
    Word {
        /// All of them.
        words: Vec<Cow<'static, str>>,
    },
    /// The id of something in the game.
    Id,
    /// A colour of the chat: a name of the game, `#rrggbb`, or `none`.
    Color,
    /// The same with ` bold` behind it or not.
    Style,
    /// A list.
    #[non_exhaustive]
    List {
        /// What each value may be.
        of: Box<Shape>,
        /// The most values.
        most: usize,
    },
    /// Values with names an admin chooses.
    #[non_exhaustive]
    Table {
        /// What each value may be.
        of: Box<Shape>,
        /// The most entries.
        most: usize,
    },
    /// A length of time as text, such as `3d12h`. How short and long it may be only the rule knows.
    Span,
    /// Only the rule knows. A program treats the value as the text that stands in the file, and
    /// lets [`Rule::read`](super::Rule::read) check it.
    Checked,
}

// The ends of a range are never NaN: nothing would be allowed.
impl Eq for Shape {}

impl Shape {
    /// A text without a limit.
    pub const TEXT: Self = Self::Text {
        least: 0,
        most: None,
        markup: None,
    };

    /// A whole number between two others, both included.
    pub const fn whole(from: i64, to: i64) -> Self {
        Self::Whole { from, to }
    }

    /// A number between two others, both included.
    pub const fn decimal(from: f64, to: f64) -> Self {
        Self::Decimal { from, to }
    }

    /// A text with so many characters.
    pub const fn text(least: usize, most: Option<usize>) -> Self {
        Self::Text {
            least,
            most,
            markup: None,
        }
    }

    /// A text with colours, written like this: `minimessage`, `legacy` or another way with a name.
    pub const fn markup(markup: &'static str) -> Self {
        Self::Text {
            least: 0,
            most: None,
            markup: Some(markup),
        }
    }

    /// One of these words.
    pub fn words<W: Into<Cow<'static, str>>>(words: impl IntoIterator<Item = W>) -> Self {
        Self::Word {
            words: words.into_iter().map(Into::into).collect(),
        }
    }

    /// A list with at most so many values.
    pub fn list(of: Self, most: usize) -> Self {
        let of = Box::new(of);
        Self::List { of, most }
    }

    /// At most so many values with names an admin chooses.
    pub fn table(of: Self, most: usize) -> Self {
        let of = Box::new(of);
        Self::Table { of, most }
    }

    /// The value, as TOML, that means "none" for everything of this shape. What a single setting
    /// has for that stands in [`Marks::none`].
    pub const fn none(&self) -> Option<&'static str> {
        match self {
            Self::Color | Self::Style => Some("\"none\""),
            _ => None,
        }
    }
}

/// How much a setting gives power over. A program that lets somebody change settings asks for more
/// the more it is; a setting without a mark counts as [`Power`](Self::Power) for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mark {
    /// Harmless, or easy to take back.
    Normal,
    /// Can hurt many, or cannot be taken back.
    Careful,
    /// Can give rights, run commands, load or name files, or open the server to others.
    Power,
    /// Tells something about people.
    Private,
    /// Only to be changed in the file.
    Locked,
}

/// When a new value counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Counts {
    /// As soon as it is in the settings in force.
    #[default]
    Now,
    /// After the plugin's command that reads the files again.
    Reload,
    /// After the next start. [`Current`](super::Current) keeps the value from before until then.
    Restart,
}

impl Counts {
    /// A sentence for the file and the reference; empty if there is nothing to say.
    pub const fn note(self) -> &'static str {
        match self {
            Self::Now => "",
            Self::Reload => "Counts after a reload.",
            Self::Restart => "Counts after a restart.",
        }
    }
}

/// What stands behind the rule of a setting in [`settings!`](crate::settings).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Marks {
    /// `title "…"`: a name for people; without it the key has to do.
    pub title: Option<&'static str>,
    /// `unit "…"`: what a number counts, such as `seconds`.
    pub unit: Option<&'static str>,
    /// `none(-1)`: the value that means "none", as TOML.
    pub none: Option<String>,
    /// `secret`: a password or the like. Nobody is shown the value, only whether there is one.
    pub is_secret: bool,
    /// `mark(power)`; `None` if the plugin says nothing.
    pub mark: Option<Mark>,
    /// `restart` or `reload`.
    pub counts: Counts,
}

impl Marks {
    /// Nothing said.
    pub const NONE: Self = Self {
        title: None,
        unit: None,
        none: None,
        is_secret: false,
        mark: None,
        counts: Counts::Now,
    };

    /// Only `mark(…)`, for a [`Section`](super::Section) that is written by hand.
    pub const fn of(mark: Mark) -> Self {
        Self {
            mark: Some(mark),
            ..Self::NONE
        }
    }

    /// The same with a name for people.
    #[must_use]
    pub const fn title(mut self, title: &'static str) -> Self {
        self.title = Some(title);
        self
    }

    /// The same with what a number counts.
    #[must_use]
    pub const fn unit(mut self, unit: &'static str) -> Self {
        self.unit = Some(unit);
        self
    }

    /// The same with the value that means "none", as TOML.
    #[must_use]
    pub fn none(mut self, none: impl Into<String>) -> Self {
        self.none = Some(none.into());
        self
    }

    /// The same for a password or the like.
    #[must_use]
    pub const fn secret(mut self) -> Self {
        self.is_secret = true;
        self
    }

    /// The same with when a new value counts.
    #[must_use]
    pub const fn counts(mut self, counts: Counts) -> Self {
        self.counts = counts;
        self
    }
}

/// A value as anybody may see it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Shown {
    /// As TOML.
    Value(String),
    /// That of a secret setting: only whether there is one.
    #[non_exhaustive]
    Secret {
        /// Whether it is something else than empty or "none".
        is_set: bool,
    },
    /// The setting is not there, such as in a section with a free name that does not say it.
    Missing,
}

/// Stands for a secret value where settings are printed for a programmer.
#[doc(hidden)]
pub struct Hidden;

impl Debug for Hidden {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str("(secret)")
    }
}

/// Fills [`Marks`] with what stands behind a rule in [`settings!`](crate::settings).
#[doc(hidden)]
#[macro_export]
macro_rules! __marks {
    ($marks:ident, $rule:expr;) => {};
    ($marks:ident, $rule:expr; secret $($rest:tt)*) => {
        $marks.is_secret = true;
        $crate::__marks!($marks, $rule; $($rest)*);
    };
    ($marks:ident, $rule:expr; restart $($rest:tt)*) => {
        $marks.counts = $crate::config::Counts::Restart;
        $crate::__marks!($marks, $rule; $($rest)*);
    };
    ($marks:ident, $rule:expr; reload $($rest:tt)*) => {
        $marks.counts = $crate::config::Counts::Reload;
        $crate::__marks!($marks, $rule; $($rest)*);
    };
    ($marks:ident, $rule:expr; title $title:literal $($rest:tt)*) => {
        $marks.title = ::std::option::Option::Some($title);
        $crate::__marks!($marks, $rule; $($rest)*);
    };
    ($marks:ident, $rule:expr; unit $unit:literal $($rest:tt)*) => {
        $marks.unit = ::std::option::Option::Some($unit);
        $crate::__marks!($marks, $rule; $($rest)*);
    };
    ($marks:ident, $rule:expr; none($none:expr) $($rest:tt)*) => {
        $marks.none = ::std::option::Option::Some($crate::config::Rule::write($rule, &$none));
        $crate::__marks!($marks, $rule; $($rest)*);
    };
    ($marks:ident, $rule:expr; mark($mark:ident) $($rest:tt)*) => {
        $marks.mark = ::std::option::Option::Some($crate::__mark!($mark));
        $crate::__marks!($marks, $rule; $($rest)*);
    };
    ($marks:ident, $rule:expr; $other:tt $($rest:tt)*) => {
        ::std::compile_error!(::std::concat!(
            "`", ::std::stringify!($other), "` is no mark: secret, restart, reload, title \"…\", \
             unit \"…\", none(value), mark(normal | careful | power | private | locked)"
        ));
    };
}

/// The [`Mark`] with this name.
#[doc(hidden)]
#[macro_export]
macro_rules! __mark {
    (normal) => {
        $crate::config::Mark::Normal
    };
    (careful) => {
        $crate::config::Mark::Careful
    };
    (power) => {
        $crate::config::Mark::Power
    };
    (private) => {
        $crate::config::Mark::Private
    };
    (locked) => {
        $crate::config::Mark::Locked
    };
}

/// Whether `secret` or `restart` is among the marks of a setting, known when it is compiled.
#[doc(hidden)]
#[macro_export]
macro_rules! __has_mark {
    (secret:) => {
        false
    };
    (secret: secret $($rest:tt)*) => {
        true
    };
    (secret: $other:tt $($rest:tt)*) => {
        $crate::__has_mark!(secret: $($rest)*)
    };
    (restart:) => {
        false
    };
    (restart: restart $($rest:tt)*) => {
        true
    };
    (restart: $other:tt $($rest:tt)*) => {
        $crate::__has_mark!(restart: $($rest)*)
    };
}
