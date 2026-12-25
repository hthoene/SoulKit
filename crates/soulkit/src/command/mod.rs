//! Commands: a description of each in one place, from which reading, usage, help, suggestions
//! and registration follow.
//!
//! First what the library has to know about the plugin, then a command with an argument type of
//! its own:
//!
//! ```
//! use soulkit::command::kind::Whole;
//! use soulkit::command::{App, Caller, Fault, Kind, Offers, Or, Outcome, Required};
//! use soulkit::message::Message;
//! use soulkit::{arguments, command};
//!
//! /// What the library has to know about the plugin.
//! pub struct Warps;
//!
//! impl App for Warps {
//!     type Own = Vec<String>; // what its commands and argument types may use
//!     type Effect = String; // what a command can want besides an answer
//! }
//!
//! pub type Command = command::Command<Warps>;
//!
//! /// The name of a warp.
//! #[derive(Clone, Copy, Debug)]
//! struct WarpName;
//!
//! impl Kind<Warps> for WarpName {
//!     type Value = String;
//!     fn parse(&self, text: &str, caller: &dyn Caller<Warps>) -> Result<String, Fault> {
//!         if caller.own().iter().any(|name| name == text) {
//!             return Ok(text.to_owned());
//!         }
//!         Err(Fault::all(text, Message::new("no-warp")))
//!     }
//!     fn suggest(&self, caller: &dyn Caller<Warps>, offers: &mut Offers<'_>) {
//!         caller.own().iter().for_each(|name| offers.add(name));
//!     }
//!     fn explain(&self) -> Message {
//!         Message::new("kind.warp")
//!     }
//! }
//!
//! arguments! {
//!     struct Input for Warps {
//!         warp: String = Required(WarpName),
//!         seconds: u32 = Or(Whole(0, 60), "3"),
//!     }
//! }
//!
//! pub const COMMAND: Command = Command::new(&["warp"], "warps.use", |given, call| {
//!     let input = Input::read(given)?;
//!     call.player()?;
//!     Ok(Outcome::Own(format!("{} in {} s", input.warp, input.seconds)))
//! })
//! .text("warp")
//! .takes(Input::PARAMS);
//!
//! assert_eq!(COMMAND.usage(), " <warp> [seconds=3]");
//! ```
//!
//! There are four layers: describing ([`Command`], [`Group`], [`arguments!`](crate::arguments),
//! [`Kind`]), reading ([`args::Reader`], [`suggest`], [`Fault`]), running ([`run`](mod@run),
//! [`help`]) and registering (in `soulkit-server`). A plugin whose commands need more than
//! [`Call`] offers gives them a handler type of its own with [`Command::with`] and runs them
//! itself.

pub mod args;
pub mod caller;
pub mod confirm;
pub mod direction;
pub mod fault;
pub mod help;
pub mod kind;
pub mod line;
pub mod page;
pub mod players;
#[cfg(feature = "config")]
pub mod preset;
pub mod run;
pub mod spec;
pub mod suggest;

pub use args::{
    Before, Flag, Ignored, LongEither, LongSetting, LongSwitch, Many, Optional, Or, Reader,
    Required, Setting, Switch,
};
pub use caller::{About, Caller, OnlinePlayer, Sender};
pub use fault::Fault;
pub use kind::Kind;
pub use line::Brackets;
#[cfg(feature = "config")]
pub use preset::Preset;
pub use run::{Answer, Call, Failure, Job, Outcome, Run};
pub use spec::{Command, Commands, Group};
pub use suggest::Offers;

/// A plugin, as its commands and argument types see it.
pub trait App: Sized + 'static {
    /// What the plugin's commands and argument types may use, made once per typed line, when it
    /// is first asked for.
    type Own: 'static;

    /// What a command can want besides an answer.
    type Effect: Send + 'static;

    /// Which brackets keep spaces together; by default only quotes do.
    const BRACKETS: Brackets = Brackets::Plain;

    /// Whether a sender other than players and the console is served. Their permissions are not
    /// asked, so an admin should have a say in it.
    fn serves(_sender: Sender, _own: &Self::Own) -> bool {
        false
    }
}

/// Declares the arguments of a command, `struct Input for MyPlugin { name: Type = Form, … }`:
/// the structure, its description `PARAMS` for [`Command::takes`] and `read`, which fills it.
///
/// The forms are [`Required`], [`Optional`], [`Or`], [`Preset`], [`Many`], [`Switch`], [`Setting`],
/// [`LongSwitch`], [`LongSetting`], [`LongEither`], [`Ignored`] and [`Before`], which stands in front of the command; what they take is a [`Kind`].
///
/// ```
/// use soulkit::arguments;
/// use soulkit::command::kind::{PAGE, Whole, Word};
/// use soulkit::command::{App, Or, Required, Setting, Switch};
///
/// struct Zoo;
/// impl App for Zoo {
///     type Own = ();
///     type Effect = ();
/// }
///
/// arguments! {
///     struct Input for Zoo {
///         animal: String = Required(Word),
///         count: u32 = Or(Whole(1, 100), "1"),
///         page: Option<usize> = Setting('p', PAGE),
///         quiet: bool = Switch('q'),
///     }
/// }
/// assert_eq!(Input::PARAMS.len(), 4);
/// ```
#[macro_export]
macro_rules! arguments {
    ($(#[$meta:meta])* $vis:vis struct $name:ident for $app:ty {
        $($field:ident: $out:ty = $form:expr),* $(,)?
    }) => {
        $(#[$meta])*
        #[derive(Debug)]
        $vis struct $name { $($vis $field: $out),* }

        $(#[$meta])*
        impl $name {
            $vis const PARAMS: &'static [$crate::command::args::Param<$app>] = &[$(
                $crate::command::args::Param { name: stringify!($field), shape: &$form }
            ),*];

            $vis fn read(
                given: &mut $crate::command::args::Reader<'_, $app>,
            ) -> ::std::result::Result<Self, $crate::command::Fault> {
                ::std::result::Result::Ok(Self { $($field: given.next(&$form)?),* })
            }
        }
    };
}

/// Declares the modules of an area and lists the `COMMAND` of each as `COMMANDS`:
/// `area! { Command: help, reload, version }`, with the plugin's type of commands in front.
///
/// ```
/// # mod zoo {
/// # pub struct Zoo;
/// # impl soulkit::command::App for Zoo { type Own = (); type Effect = (); }
/// type Command = soulkit::command::Command<Zoo>;
///
/// // Without modules here; `area! { Command: feed, wash }` needs feed.rs and wash.rs.
/// soulkit::area! { Command: }
/// # }
/// assert!(zoo::COMMANDS.is_empty());
/// ```
#[macro_export]
macro_rules! area {
    ($command:ty: $($name:ident),* $(,)?) => {
        $(mod $name;)*

        /// The commands of this area.
        pub const COMMANDS: &[&$command] = &[$(&$name::COMMAND),*];
    };
}

/// The plugin of the library's own tests.
#[cfg(test)]
pub(crate) mod bare {
    use super::{App, Brackets, Sender};

    /// A plugin with a word of its own that allows command blocks if that word is `blocks`.
    #[derive(Debug)]
    pub struct Bare;

    impl App for Bare {
        type Own = &'static str;
        type Effect = u32;

        const BRACKETS: Brackets = Brackets::Together;

        fn serves(_: Sender, own: &&'static str) -> bool {
            *own == "blocks"
        }
    }
}
