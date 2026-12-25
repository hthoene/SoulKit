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
//!
//! What a later version no longer has stands behind the structure with the reason, a setting or a
//! whole section. A file that still has it is right, and a notice says that the line does nothing:
//!
//! ```
//! soulkit::settings! {
//!     /// Settings of the zoo.
//!     struct Zoo {
//!         /// Whether it is open.
//!         open: bool = true => soulkit::config::Switch,
//!     }
//!     gone {
//!         "lions" => "Lions feed themselves now.",
//!     }
//! }
//!
//! use soulkit::config::Section;
//!
//! let (zoo, problems) = Zoo::parse("config.toml", "open = false\n[lions]\nmeat = 5");
//! assert!(!zoo.open && problems.len() == 1 && problems[0].is_notice());
//! ```
//!
//! A table that gets other defaults or names as a whole stands behind that in `renewed`, with the
//! new `config-version` and each [former setting](Former): its name, its default, and its name now.
//! [`load`] then exchanges the table in an older file once. What an admin has set stays, the file as
//! it was is kept beside it, and a notice says so. A file without a `config-version` counts as older
//! if it names a setting that is gone, and gets the version in any case:
//!
//! ```
//! # use soulkit::config::Text;
//! soulkit::settings! {
//!     /// The look.
//!     struct Look {
//!         /// The colour of names.
//!         name: String = "white".to_owned() => Text,
//!     }
//! }
//!
//! soulkit::settings! {
//!     /// Settings of the zoo.
//!     struct Zoo {
//!         look: Look,
//!     }
//!     renewed 2 {
//!         "look" => &[("title", "\"gold\"", "name"), ("line", "\"gray\"", "")],
//!     }
//! }
//! # use soulkit::config::Section;
//! # assert_eq!(Zoo::VERSION, 2);
//! ```

mod api;
mod current;
mod look;
mod missing;
mod named;
mod reader;
mod renewed;
mod rule;
mod section;

pub use crate::files::Problem;
pub use api::{Api, ApiSettings};
pub use current::{Current, change, load, load_part, reloaded};
pub use look::Colors;
#[doc(hidden)]
pub use look::look;
pub use named::Named;
pub use reader::{Reader, mistake};
pub use renewed::{Former, Renewed};
pub use rule::{
    ChatColor, ChatStyle, Choice, Decimal, Id, List, Rule, Switch, Table, Text, Value, Whole,
};
pub use section::{Entry, Part, Section};

/// Declares settings: a structure whose fields are settings, `name: Type = default => Rule`, or
/// sections, `name: Type` with a type that was declared the same way. `name: Named<Type> => other`
/// are sections with names an admin chooses; what they do not say is as in the section `other`,
/// see [`Named`](crate::config::Named).
///
/// The key of a setting is the name of the field with hyphens, or with `#[underscores]` between
/// the comment and the structure exactly the name of the field: for files whose names admins know
/// from elsewhere. That holds for the fields of this structure, not for those of its sections.
/// The comment above a field stands in the
/// file too, and the one above the structure above its section. See [`config`](mod@crate::config)
/// for an example, also of `gone { "key" => "Why." }` for settings the structure no longer has, and
/// [`config::Section`](crate::config::Section) for what the structure can do.
#[macro_export]
macro_rules! settings {
    ($(#[doc = $about:literal])* #[underscores] $vis:vis struct $name:ident { $($fields:tt)* }
        $(gone { $($gone:tt)* })? $(renewed $version:literal { $($renewed:tt)* })?
    ) => {
        $crate::__settings!(key_as_written; $(#[doc = $about])* $vis struct $name { $($fields)* }
            { $($($gone)*)? } $($version { $($renewed)* })?);
    };
    ($(#[doc = $about:literal])* $vis:vis struct $name:ident { $($fields:tt)* }
        $(gone { $($gone:tt)* })? $(renewed $version:literal { $($renewed:tt)* })?
    ) => {
        $crate::__settings!(key; $(#[doc = $about])* $vis struct $name { $($fields)* }
            { $($($gone)*)? } $($version { $($renewed)* })?);
    };
}

/// [`settings!`] with the function that makes the keys.
#[doc(hidden)]
#[macro_export]
macro_rules! __settings {
    ($key:ident; $(#[doc = $about:literal])* $vis:vis struct $name:ident {
        $($(#[doc = $doc:literal])*
            $field:ident: $type:ty $(= $default:expr => $rule:expr)? $(=> $base:ident)?),*
        $(,)?
    } { $($gone:literal => $why:literal),* $(,)? }
        $($version:literal { $($table:literal => $former:expr),* $(,)? })?
    ) => {
        $(#[doc = $about])*
        #[derive(Clone, Debug, PartialEq)]
        #[allow(
            missing_docs,
            clippy::doc_markdown,
            clippy::struct_excessive_bools,
            reason = "a section is described at its type, its comments stand in a file, and switches \
                      are independent"
        )]
        $vis struct $name { $($(#[doc = $doc])* $vis $field: $type),* }

        impl ::std::default::Default for $name {
            fn default() -> Self {
                Self { $($field: $crate::__setting!(default $type $(, $default)?)),* }
            }
        }

        impl $crate::config::Section for $name {
            const ABOUT: &'static str = concat!($($about, "\n"),*);
            $(
                const VERSION: u32 = $version;
                const RENEWED: &'static [$crate::config::Renewed] = &[$($crate::config::Renewed {
                    table: $table,
                    former: $former,
                }),*];
            )?

            fn read(&mut self, reader: &mut $crate::config::Reader<'_>, path: &str) {
                $(reader.gone(&$crate::config::key_as_written(path, $gone), $why);)*
                $($crate::__setting!(read $key self, reader, path, $field $(, $rule)? $(; $base)?);)*
                // Behind the sections they fall back on, wherever those stand.
                $($crate::__setting!(over $key self, reader, path, $field $(, $rule)? $(; $base)?);)*
            }

            fn parts(&self, path: &str) -> ::std::vec::Vec<$crate::config::Part> {
                #[allow(unused_mut, reason = "sections alone have no entries")]
                let mut entries = ::std::vec::Vec::new();
                $($crate::__setting!(
                    entry $key self, entries, $field, concat!($($doc, "\n"),*) $(, $rule)? $(; $base)?
                );)*
                #[allow(unused_mut, reason = "without sections there is one part")]
                let mut parts = ::std::vec![$crate::config::Part::new(path, Self::ABOUT, entries)];
                $($crate::__setting!(
                    part $key self, parts, path, $field, concat!($($doc, "\n"),*) $(, $rule)? $(; $base)?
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
    (read $key:ident $self:ident, $reader:ident, $path:ident, $field:ident, $rule:expr) => {
        $reader.read(
            &$crate::config::$key($path, stringify!($field)),
            &mut $self.$field,
            &$rule,
        )
    };
    (read $key:ident $self:ident, $reader:ident, $path:ident, $field:ident) => {
        $crate::config::Section::read(
            &mut $self.$field,
            $reader,
            &$crate::config::$key($path, stringify!($field)),
        )
    };
    (read $key:ident $self:ident, $reader:ident, $path:ident, $field:ident; $base:ident) => {};
    (over $key:ident $self:ident, $reader:ident, $path:ident, $field:ident $(, $rule:expr)?) => {};
    (over $key:ident $self:ident, $reader:ident, $path:ident, $field:ident; $base:ident) => {
        $crate::config::Named::fall_back_on(&mut $self.$field, &$self.$base);
        $crate::config::Section::read(
            &mut $self.$field,
            $reader,
            &$crate::config::$key($path, stringify!($field)),
        )
    };
    (entry $key:ident $self:ident, $entries:ident, $field:ident, $about:expr, $rule:expr) => {
        $entries.push($crate::config::Entry::named(
            $crate::config::$key("", stringify!($field)),
            $about,
            $crate::config::Rule::write(&$rule, &$self.$field),
        ))
    };
    (entry $key:ident $self:ident, $entries:ident, $field:ident, $about:expr $(; $base:ident)?) => {};
    (part $key:ident $self:ident, $parts:ident, $path:ident, $field:ident, $about:expr, $rule:expr) => {};
    (part $key:ident $self:ident, $parts:ident, $path:ident, $field:ident, $about:expr; $base:ident) => {
        $parts.extend($crate::config::Named::parts_about(
            &$self.$field,
            &$crate::config::$key($path, stringify!($field)),
            $about,
        ))
    };
    (part $key:ident $self:ident, $parts:ident, $path:ident, $field:ident, $about:expr) => {
        $parts.extend($crate::config::Section::parts(
            &$self.$field,
            &$crate::config::$key($path, stringify!($field)),
        ))
    };
}

/// The key of a field below a section; the path of the whole file is empty.
#[doc(hidden)]
pub fn key(path: &str, field: &str) -> String {
    key_as_written(path, &field.replace('_', "-"))
}

/// The same for a field whose name is the key as it is.
#[doc(hidden)]
pub fn key_as_written(path: &str, field: &str) -> String {
    let name = field.strip_prefix("r#").unwrap_or(field);
    section::below(path, name)
}
