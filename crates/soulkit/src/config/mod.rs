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
//! Behind a rule, after a semicolon, a setting can say more about itself, for pages and programs
//! that show settings, and for the reference of a plugin:
//!
//! ```
//! use soulkit::config::{Counts, Mark, Section, Shape, Shown, Text, Whole};
//!
//! soulkit::settings! {
//!     /// Settings of the zoo.
//!     struct Zoo {
//!         /// Animals at once.
//!         animals: i64 = 10 => Whole(-1, i64::MAX); title "Most animals" none(-1) mark(normal),
//!         /// Memory for their names.
//!         memory: u32 = 64 => Whole(1, 1024); unit "MB" restart mark(careful),
//!         /// The password of the back door.
//!         password: String = "meow".to_owned() => Text; secret mark(power),
//!     }
//! }
//!
//! let parts = Zoo::default().parts("");
//! let [animals, memory, password] = &parts[0].entries[..] else { panic!() };
//! assert_eq!(animals.shape, Shape::whole(-1, i64::MAX));
//! assert_eq!((animals.none(), animals.marks.mark), (Some("-1"), Some(Mark::Normal)));
//! assert_eq!((memory.marks.unit, memory.marks.counts), (Some("MB"), Counts::Restart));
//! assert!(matches!(password.shown(), Shown::Secret { is_set: true, .. }));
//! ```
//!
//! [`Marks`] has all of them. A `restart` setting keeps its value in [`Current`] until the next
//! start, whatever the file says. A `secret` one stands only in the file: it is in no message, no
//! comparison and no reference.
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
mod apply;
mod current;
mod look;
mod missing;
mod named;
mod own;
mod plain;
mod reader;
mod renewed;
mod rule;
mod section;
mod shape;

pub use crate::files::Problem;
pub use api::{Api, ApiSettings};
pub use apply::{Applied, NotApplied, Setting};
pub use current::{Current, Difference, change, changed_text, load, load_part, reloaded};
pub use look::Colors;
#[doc(hidden)]
pub use look::look;
pub use named::Named;
pub use own::Own;
pub use plain::Plain;
pub use reader::{Reader, mistake};
pub use renewed::{Former, Renewed};
#[cfg(feature = "testing")]
pub(crate) use rule::bare_or_quoted;
pub use rule::{
    ChatColor, ChatStyle, Choice, Decimal, Id, LanguageName, List, MiniText, Rule, Span, Switch,
    Table, Text, Value, Whole,
};
pub use section::{Entry, Part, Section};
#[doc(hidden)]
pub use shape::Hidden;
pub use shape::{Counts, Mark, Marks, Shape, Shown};

/// Declares settings: a structure whose fields are settings, `name: Type = default => Rule`, or
/// sections, `name: Type` with a type that was declared the same way. `name: Named<Type> => other`
/// are sections with names an admin chooses; what they do not say is as in the section `other`,
/// see [`Named`](crate::config::Named).
///
/// Behind a rule can stand marks, `=> Rule; restart unit "seconds"`: `title "…"`, `unit "…"`,
/// `none(value)`, `restart`, `reload`, `secret` and `mark(normal)`, `careful`, `power`, `private`
/// or `locked`. See [`Marks`](crate::config::Marks).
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
            $field:ident: $type:ty $(= $default:expr => $rule:expr
                $(; $($mark:ident $(($($arg:tt)*))? $($text:literal)?)+)?)? $(=> $base:ident)?),*
        $(,)?
    } { $($gone:literal => $why:literal),* $(,)? }
        $($version:literal { $($table:literal => $former:expr),* $(,)? })?
    ) => {
        $(#[doc = $about])*
        #[derive(Clone, PartialEq)]
        #[allow(
            missing_docs,
            clippy::doc_markdown,
            clippy::struct_excessive_bools,
            reason = "a section is described at its type, its comments stand in a file, and switches \
                      are independent"
        )]
        $vis struct $name { $($(#[doc = $doc])* $vis $field: $type),* }

        impl ::std::fmt::Debug for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.debug_struct(::std::stringify!($name))
                    $(.field(
                        $crate::config::field_name(::std::stringify!($field)),
                        $crate::__setting!(debug self, $field
                            $($(, { $($mark $(($($arg)*))? $($text)?)+ })?)?),
                    ))*
                    .finish()
            }
        }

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
                $($crate::__setting!(read $key self, reader, path, $field
                    $(, $rule $(; { $($mark $(($($arg)*))? $($text)?)+ })?)? $(; $base)?);)*
                // Behind the sections they fall back on, wherever those stand.
                $($crate::__setting!(over $key self, reader, path, $field $(, $rule)? $(; $base)?);)*
            }

            #[allow(
                unused_mut,
                unused_variables,
                clippy::float_cmp,
                reason = "most settings count at once, and any other number is another setting"
            )]
            fn hold(&mut self, live: &Self) -> bool {
                let mut is_held = false;
                $($crate::__setting!(hold self, live, is_held, $field
                    $(, $rule $(; { $($mark $(($($arg)*))? $($text)?)+ })?)? $(; $base)?);)*
                is_held
            }

            fn parts(&self, path: &str) -> ::std::vec::Vec<$crate::config::Part> {
                #[allow(unused_mut, reason = "sections alone have no entries")]
                let mut entries = ::std::vec::Vec::new();
                $($crate::__setting!(
                    entry $key self, entries, $field, concat!($($doc, "\n"),*)
                    $(, $rule $(; { $($mark $(($($arg)*))? $($text)?)+ })?)? $(; $base)?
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
    (read $key:ident $self:ident, $reader:ident, $path:ident, $field:ident, $rule:expr;
        { $($marks:tt)+ }
    ) => {
        if $crate::__has_mark!(secret: $($marks)+) {
            $reader.read_secret(
                &$crate::config::$key($path, stringify!($field)),
                &mut $self.$field,
                &$rule,
            );
        } else {
            $crate::__setting!(read $key $self, $reader, $path, $field, $rule);
        }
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
    (debug $self:ident, $field:ident) => {
        &$self.$field
    };
    (debug $self:ident, $field:ident, { $($marks:tt)+ }) => {
        if $crate::__has_mark!(secret: $($marks)+) {
            &$crate::config::Hidden as &dyn ::std::fmt::Debug
        } else {
            &$self.$field
        }
    };
    (hold $self:ident, $live:ident, $is_held:ident, $field:ident, $rule:expr) => {};
    (hold $self:ident, $live:ident, $is_held:ident, $field:ident, $rule:expr;
        { $($marks:tt)+ }
    ) => {
        if $crate::__has_mark!(restart: $($marks)+) && $self.$field != $live.$field {
            ::std::clone::Clone::clone_from(&mut $self.$field, &$live.$field);
            $is_held = true;
        }
    };
    (hold $self:ident, $live:ident, $is_held:ident, $field:ident $(; $base:ident)?) => {
        $is_held |= $crate::config::Section::hold(&mut $self.$field, &$live.$field);
    };
    (over $key:ident $self:ident, $reader:ident, $path:ident, $field:ident; $base:ident) => {
        $crate::config::Named::fall_back_on(&mut $self.$field, &$self.$base);
        $crate::config::Section::read(
            &mut $self.$field,
            $reader,
            &$crate::config::$key($path, stringify!($field)),
        )
    };
    (entry $key:ident $self:ident, $entries:ident, $field:ident, $about:expr, $rule:expr
        $(; { $($marks:tt)+ })?
    ) => {{
        let rule = &$rule;
        $crate::config::fits(&$self.$field, rule);
        let entry = $crate::config::Entry::named(
            $crate::config::$key("", stringify!($field)),
            $about,
            $crate::config::Rule::write(rule, &$self.$field),
        )
        .with_shape($crate::config::Rule::shape(rule));
        $(
            let mut marks = $crate::config::Marks::NONE;
            $crate::__marks!(marks, rule; $($marks)+);
            let entry = entry.with_marks(marks);
        )?
        $entries.push(entry);
    }};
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

/// Says in words of its own that a setting has a rule for something else.
#[doc(hidden)]
pub const fn fits<T, R: Rule<Value: Is<T>>>(_: &T, _: &R) {}

/// The type itself.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "a setting of type `{T}` has a rule for `{Self}`",
    note = "settings take the rules in `soulkit::config`, such as `config::Whole`; those in \
            `soulkit::command::kind`, such as `kind::Whole`, are for `arguments!`"
)]
pub trait Is<T> {}

impl<T> Is<T> for T {}

/// The name of a field, also of one like `r#type`.
#[doc(hidden)]
pub fn field_name(field: &'static str) -> &'static str {
    field.strip_prefix("r#").unwrap_or(field)
}

/// The key of a field below a section; the path of the whole file is empty.
#[doc(hidden)]
pub fn key(path: &str, field: &str) -> String {
    key_as_written(path, &field.replace('_', "-"))
}

/// The same for a field whose name is the key as it is.
#[doc(hidden)]
pub fn key_as_written(path: &str, field: &str) -> String {
    section::below(path, field.strip_prefix("r#").unwrap_or(field))
}
