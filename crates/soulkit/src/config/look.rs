//! What an operator decides about the look of messages: the same settings in every plugin.

/// Declares the settings of the section `[colors]`: one colour per kind of text, the same in every
/// plugin, and behind them what this plugin has besides, written as for
/// [`settings!`](crate::settings). `palette` gives them to `Texts::use_palette`.
///
/// ```
/// use soulkit::config::{ChatStyle, Section};
/// use soulkit::message::Tone;
/// use soulkit::palette::{Color, Style};
/// use soulkit::{color_settings, settings};
///
/// color_settings! {
///     /// The colours of messages and signs.
///     pub struct Colors {
///         /// The id on a sign.
///         sign_id: Style = Style::of(Color::Gray) => ChatStyle,
///     }
/// }
///
/// settings! {
///     /// Settings of the zoo.
///     pub struct Settings {
///         colors: Colors,
///     }
/// }
///
/// let (settings, _) = Settings::parse("config.toml", "[colors]\nvalue = \"aqua\"");
/// assert_eq!(settings.colors.palette().color(Tone::Value), Some(Color::Aqua));
/// ```
///
/// [`Colors`] is the section for a plugin that has nothing besides.
#[macro_export]
macro_rules! color_settings {
    ($(#[doc = $about:literal])* $vis:vis struct $name:ident { $($more:tt)* }) => {
        $crate::settings! {
            $(#[doc = $about])*
            /// Each is black, dark_blue, dark_green, dark_aqua, dark_red, dark_purple, gold, gray,
            /// dark_gray, blue, green, aqua, red, light_purple, yellow, white, any other as "#ffaa00", or
            /// "none" for the colour of the text around it. With " bold" behind it the text is bold.
            $vis struct $name {
                /// Texts.
                text: $crate::palette::Style = $crate::config::look($crate::message::Tone::Plain)
                    => $crate::config::ChatStyle; mark(normal),
                /// Hints, and the way out behind a refusal.
                hint: $crate::palette::Style = $crate::config::look($crate::message::Tone::Quiet)
                    => $crate::config::ChatStyle; mark(normal),
                /// Values in texts: numbers, names, places.
                value: $crate::palette::Style = $crate::config::look($crate::message::Tone::Value)
                    => $crate::config::ChatStyle; mark(normal),
                /// Titles of lists.
                heading: $crate::palette::Style = $crate::config::look($crate::message::Tone::Heading)
                    => $crate::config::ChatStyle; mark(normal),
                /// The name in front of messages, and entries of lists that can be clicked.
                name: $crate::palette::Style = $crate::config::look($crate::message::Tone::Accent)
                    => $crate::config::ChatStyle; mark(normal),
                /// Commands and words to type or click.
                command: $crate::palette::Style = $crate::config::look($crate::message::Tone::Command)
                    => $crate::config::ChatStyle; mark(normal),
                /// What separates parts: the sign behind the name, dots, arrows beside pages.
                separator: $crate::palette::Style = $crate::config::look($crate::message::Tone::Line)
                    => $crate::config::ChatStyle; mark(normal),
                /// Refusals and mistakes. The faulty word is underlined as well.
                error: $crate::palette::Style = $crate::config::look($crate::message::Tone::Error)
                    => $crate::config::ChatStyle; mark(normal),
                $($more)*
            }
        }

        impl $name {
            /// Which tone has which colour.
            pub const fn palette(&self) -> $crate::palette::Palette {
                $crate::palette::Palette::new()
                    .with_style($crate::message::Tone::Plain, self.text)
                    .with_style($crate::message::Tone::Quiet, self.hint)
                    .with_style($crate::message::Tone::Value, self.value)
                    .with_style($crate::message::Tone::Heading, self.heading)
                    .with_style($crate::message::Tone::Accent, self.name)
                    .with_style($crate::message::Tone::Command, self.command)
                    .with_style($crate::message::Tone::Line, self.separator)
                    .with_style($crate::message::Tone::Error, self.error)
                    .with_style($crate::message::Tone::Marked, self.error)
            }
        }
    };
}

/// Declares the settings of the section `[messages]`: the name in front of messages, whose default
/// stands behind `for`, the language of players whose own has no texts, and behind them what this plugin has besides, written as for
/// [`settings!`](crate::settings). `prefix` goes to `Texts::use_name` and `default_language` to
/// `Texts::use_default_language`, at the start and after each reload.
///
/// ```
/// use soulkit::config::{Section, Whole};
/// use soulkit::{message_settings, settings};
///
/// message_settings! {
///     pub struct Messages for "Zoo" {
///         /// Seconds until the same line comes again.
///         repeat_after: u32 = 5 => Whole(0, 60),
///     }
/// }
///
/// settings! {
///     /// Settings of the zoo.
///     pub struct Settings {
///         messages: Messages,
///     }
/// }
///
/// assert_eq!(Settings::default().messages.prefix, "Zoo");
/// ```
#[macro_export]
macro_rules! message_settings {
    ($(#[doc = $about:literal])* $vis:vis struct $name:ident for $plugin:literal { $($more:tt)* }) => {
        $crate::settings! {
            $(#[doc = $about])*
            $vis struct $name {
                /// The name in front of messages to players; its colours are in the section "colors". Or
                /// a whole beginning with colours of its own, such as "<gold>Name</gold> <gray>:". "":
                /// none.
                prefix: ::std::string::String = ::std::borrow::ToOwned::to_owned($plugin)
                    => $crate::config::MiniText; mark(normal),
                /// What players read whose own language has no texts, as its file is called: "de".
                default_language: ::std::string::String = ::std::borrow::ToOwned::to_owned("en_us")
                    => $crate::config::LanguageName; mark(normal),
                $($more)*
            }
        }
    };
}

/// The look of a tone in all plugins.
#[doc(hidden)]
pub const fn look(tone: crate::message::Tone) -> crate::palette::Style {
    crate::palette::Palette::STANDARD.style(tone)
}

color_settings! {
    /// The colours of messages.
    pub struct Colors {}
}
