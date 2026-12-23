//! Settings from a TOML file, each described in one place.
//!
//! [`settings!`](crate::settings) makes the structure, its defaults, the reading with key and line
//! of each mistake, and the text of the file with a comment above each setting:
//!
//! ```
//! use soulkit::config::{Choice, Section, Whole};
//! use soulkit::settings;
//!
//! #[derive(Clone, Copy, Debug, PartialEq)]
//! pub enum Who {
//!     Everybody,
//!     Nobody,
//! }
//!
//! settings! {
//!     /// How players travel.
//!     pub struct Travel {
//!         /// Seconds between typing the command and the teleport.
//!         /// 0 means at once.
//!         delay_seconds: u32 = 3 => Whole(0, 60),
//!         /// Who may travel between worlds.
//!         between_worlds: Who = Who::Everybody
//!             => Choice(&[("everybody", Who::Everybody), ("nobody", Who::Nobody)]),
//!     }
//! }
//!
//! settings! {
//!     /// Settings of the plugin.
//!     pub struct Settings {
//!         travel: Travel,
//!         /// Warps a player may have.
//!         most_warps: u32 = 10 => Whole(1, 1000),
//!     }
//! }
//!
//! let text = "most-warps = 20\n[travel]\ndelay-seconds = 90";
//! let (settings, problems) = Settings::parse("config.toml", text);
//! // A wrong value keeps its default and is reported with its line.
//! assert_eq!((settings.most_warps, settings.travel.delay_seconds), (20, 3));
//! assert_eq!((problems[0].line, problems[0].key.as_str()), (Some(3), "travel.delay-seconds"));
//!
//! assert!(Settings::default().text().contains("\n# Warps a player may have.\nmost-warps = 10\n"));
//! ```
//!
//! [`Current`] holds the settings in force and reads the file again. Settings that come with a later
//! version of the plugin are added to the file an admin has; see [`load`]. [`change`] writes other values into it.

mod current;
mod missing;
mod named;
mod reader;
mod rule;
mod section;

pub use crate::files::Problem;
pub use current::{Current, change, load, load_part, reloaded};
pub use named::Named;
pub use reader::Reader;
pub use rule::{
    ChatColor, ChatStyle, Choice, Decimal, Id, List, Rule, Switch, Table, Text, Value, Whole,
};
pub use section::{Entry, Part, Section};

/// Declares settings: a structure whose fields are settings, `name: Type = default => Rule`, or
/// sections, `name: Type` with a type that was declared the same way. `name: Named<Type> => other`
/// are sections with names an admin chooses; what they do not say is as in the section `other`,
/// see [`Named`](crate::config::Named).
///
/// The key of a setting is the name of the field with hyphens. The comment above it stands in the
/// file too, and the one above the structure above its section. See [`config`](mod@crate::config)
/// for an example and [`config::Section`](crate::config::Section) for what the structure can do.
#[macro_export]
macro_rules! settings {
    ($(#[doc = $about:literal])* $vis:vis struct $name:ident {
        $($(#[doc = $doc:literal])*
            $field:ident: $type:ty $(= $default:expr => $rule:expr)? $(=> $base:ident)?),*
        $(,)?
    }) => {
        $(#[doc = $about])*
        #[derive(Clone, Debug, PartialEq)]
        #[allow(
            missing_docs,
            clippy::struct_excessive_bools,
            reason = "a section is described at its type, and switches are independent"
        )]
        $vis struct $name { $($(#[doc = $doc])* $vis $field: $type),* }

        impl ::std::default::Default for $name {
            fn default() -> Self {
                Self { $($field: $crate::__setting!(default $type $(, $default)?)),* }
            }
        }

        impl $crate::config::Section for $name {
            const ABOUT: &'static str = concat!($($about, "\n"),*);

            fn read(&mut self, reader: &mut $crate::config::Reader<'_>, path: &str) {
                $($crate::__setting!(read self, reader, path, $field $(, $rule)? $(; $base)?);)*
                // Behind the sections they fall back on, wherever those stand.
                $($crate::__setting!(over self, reader, path, $field $(, $rule)? $(; $base)?);)*
            }

            fn parts(&self, path: &str) -> ::std::vec::Vec<$crate::config::Part> {
                #[allow(unused_mut, reason = "sections alone have no entries")]
                let mut entries = ::std::vec::Vec::new();
                $($crate::__setting!(
                    entry self, entries, $field, concat!($($doc, "\n"),*) $(, $rule)? $(; $base)?
                );)*
                #[allow(unused_mut, reason = "without sections there is one part")]
                let mut parts = ::std::vec![$crate::config::Part::new(path, Self::ABOUT, entries)];
                $($crate::__setting!(
                    part self, parts, path, $field, concat!($($doc, "\n"),*) $(, $rule)? $(; $base)?
                );)*
                parts
            }
        }
    };
}

/// One field of [`settings!`]: with a rule it is a setting, without one a section, with a base
/// sections with free names.
#[doc(hidden)]
#[macro_export]
macro_rules! __setting {
    (default $type:ty, $default:expr) => {
        $default
    };
    (default $type:ty) => {
        <$type as ::std::default::Default>::default()
    };
    (read $self:ident, $reader:ident, $path:ident, $field:ident, $rule:expr) => {
        $reader.read(
            &$crate::config::key($path, stringify!($field)),
            &mut $self.$field,
            &$rule,
        )
    };
    (read $self:ident, $reader:ident, $path:ident, $field:ident) => {
        $crate::config::Section::read(
            &mut $self.$field,
            $reader,
            &$crate::config::key($path, stringify!($field)),
        )
    };
    (read $self:ident, $reader:ident, $path:ident, $field:ident; $base:ident) => {};
    (over $self:ident, $reader:ident, $path:ident, $field:ident $(, $rule:expr)?) => {};
    (over $self:ident, $reader:ident, $path:ident, $field:ident; $base:ident) => {
        $crate::config::Named::fall_back_on(&mut $self.$field, &$self.$base);
        $crate::config::Section::read(
            &mut $self.$field,
            $reader,
            &$crate::config::key($path, stringify!($field)),
        )
    };
    (entry $self:ident, $entries:ident, $field:ident, $about:expr, $rule:expr) => {
        $entries.push($crate::config::Entry::new(
            stringify!($field),
            $about,
            $crate::config::Rule::write(&$rule, &$self.$field),
        ))
    };
    (entry $self:ident, $entries:ident, $field:ident, $about:expr $(; $base:ident)?) => {};
    (part $self:ident, $parts:ident, $path:ident, $field:ident, $about:expr, $rule:expr) => {};
    (part $self:ident, $parts:ident, $path:ident, $field:ident, $about:expr; $base:ident) => {
        $parts.extend($crate::config::Named::parts_about(
            &$self.$field,
            &$crate::config::key($path, stringify!($field)),
            $about,
        ))
    };
    (part $self:ident, $parts:ident, $path:ident, $field:ident, $about:expr) => {
        $parts.extend($crate::config::Section::parts(
            &$self.$field,
            &$crate::config::key($path, stringify!($field)),
        ))
    };
}

/// The key of a field below a section; the path of the whole file is empty.
#[doc(hidden)]
pub fn key(path: &str, field: &str) -> String {
    let name = field.replace('_', "-");
    if path.is_empty() {
        name
    } else {
        format!("{path}.{name}")
    }
}
