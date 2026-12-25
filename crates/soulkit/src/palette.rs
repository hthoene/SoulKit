//! Which colour each [`Tone`] has in the chat. The default is the one look of all plugins, so a plugin only
//! hands on what an admin has set, see [`color_settings!`](crate::color_settings). Messages only ever
//! name a tone.
//!
//! ```
//! use soulkit::message::Tone;
//! use soulkit::palette::{Color, Palette, Style};
//!
//! const PALETTE: Palette = Palette::STANDARD.with(Tone::Error, Some(Color::Rgb(0xff_55_00)));
//!
//! assert_eq!(PALETTE.color(Tone::Error).unwrap().to_string(), "#ff5500");
//! assert_eq!(PALETTE.color(Tone::Accent), Some(Color::SOULSHALE));
//! assert_eq!("green".parse(), Ok(Color::Green));
//! assert!(Style::of(Color::Red).bold().is_bold);
//! ```

use std::fmt::{Display, Formatter};
use std::str::FromStr;

use crate::message::Tone;

macro_rules! colors {
    ($($(#[doc = $doc:literal])* $color:ident = $name:literal),* $(,)?) => {
        /// A colour of the chat.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Color {
            $($(#[doc = $doc])* $color,)*
            /// Any other, as `0xrrggbb`.
            Rgb(u32),
        }

        impl Color {
            /// The names of the game's own colours.
            pub const NAMES: &'static [&'static str] = &[$($name),*];
        }

        impl Display for Color {
            /// As the game writes it: `dark_red` or `#ffaa00`.
            fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
                match self {
                    $(Self::$color => f.write_str($name),)*
                    Self::Rgb(rgb) => write!(f, "#{:06x}", rgb & 0xff_ff_ff),
                }
            }
        }

        impl FromStr for Color {
            type Err = NotColor;

            fn from_str(text: &str) -> Result<Self, NotColor> {
                match text {
                    $($name => Ok(Self::$color),)*
                    _ => text
                        .strip_prefix('#')
                        .filter(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
                        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                        .map(Self::Rgb)
                        .ok_or(NotColor),
                }
            }
        }
    };
}

colors! {
    /// `#000000`
    Black = "black",
    /// `#0000aa`
    DarkBlue = "dark_blue",
    /// `#00aa00`
    DarkGreen = "dark_green",
    /// `#00aaaa`
    DarkAqua = "dark_aqua",
    /// `#aa0000`
    DarkRed = "dark_red",
    /// `#aa00aa`
    DarkPurple = "dark_purple",
    /// `#ffaa00`
    Gold = "gold",
    /// `#aaaaaa`
    Gray = "gray",
    /// `#555555`
    DarkGray = "dark_gray",
    /// `#5555ff`
    Blue = "blue",
    /// `#55ff55`
    Green = "green",
    /// `#55ffff`
    Aqua = "aqua",
    /// `#ff5555`
    Red = "red",
    /// `#ff55ff`
    LightPurple = "light_purple",
    /// `#ffff55`
    Yellow = "yellow",
    /// `#ffffff`
    White = "white",
}

impl Color {
    /// The gold of Soulshale.
    pub const SOULSHALE: Self = Self::Rgb(0xe6_b0_4a);
}

/// A text that names no colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotColor;

/// How a tone looks. Without a colour and not bold it looks like the message around it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// The colour; `None` is that of the message around it.
    pub color: Option<Color>,
    /// Whether it is bold.
    pub is_bold: bool,
}

impl Style {
    /// As the message around it.
    pub const NONE: Self = Self {
        color: None,
        is_bold: false,
    };

    /// In a colour, not bold.
    pub const fn of(color: Color) -> Self {
        Self {
            color: Some(color),
            is_bold: false,
        }
    }

    /// The same, but bold.
    #[must_use]
    pub const fn bold(mut self) -> Self {
        self.is_bold = true;
        self
    }
}

/// How a plugin's messages look, by their tone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette([Style; Tone::COUNT]);

impl Palette {
    /// Without any colour.
    pub const fn new() -> Self {
        Self([Style::NONE; Tone::COUNT])
    }

    /// The same palette with another colour for a tone.
    #[must_use]
    pub const fn with(self, tone: Tone, color: Option<Color>) -> Self {
        let is_bold = false;
        self.with_style(tone, Style { color, is_bold })
    }

    /// The same palette with another look for a tone.
    #[must_use]
    pub const fn with_style(mut self, tone: Tone, style: Style) -> Self {
        self.0[tone as usize] = style;
        self
    }

    /// The colour of a tone.
    pub const fn color(&self, tone: Tone) -> Option<Color> {
        self.style(tone).color
    }

    /// The look of a tone.
    pub const fn style(&self, tone: Tone) -> Style {
        self.0[tone as usize]
    }
}

impl Palette {
    /// The look of all plugins, as `docs/chat-design.md` describes it.
    pub const STANDARD: Self = Self::new()
        .with(Tone::Plain, Some(Color::Gray))
        .with(Tone::Quiet, Some(Color::Gray))
        .with(Tone::Error, Some(Color::Red))
        .with(Tone::Marked, Some(Color::Red))
        .with(Tone::Accent, Some(Color::SOULSHALE))
        .with(Tone::Command, Some(Color::SOULSHALE))
        .with(Tone::Heading, Some(Color::White))
        .with(Tone::Value, Some(Color::White))
        .with(Tone::Line, Some(Color::DarkGray));
}

impl Default for Palette {
    fn default() -> Self {
        Self::STANDARD
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_read_as_they_are_written() {
        for &name in Color::NAMES {
            assert_eq!(name.parse::<Color>().unwrap().to_string(), name);
        }
        assert_eq!("#00Ff0a".parse(), Ok(Color::Rgb(0x00_ff_0a)));
        assert_eq!(Color::Rgb(0x00_ff_0a).to_string(), "#00ff0a");
        for wrong in ["", "Gold", "#fff", "#+12345", "#gggggg", "00ff00", "#ééé"] {
            assert_eq!(wrong.parse::<Color>(), Err(NotColor), "{wrong}");
        }
    }

    #[test]
    fn every_tone_has_a_place_of_its_own() {
        let palette = Palette::new().with(Tone::Line, Some(Color::Gold));
        assert_eq!(palette.color(Tone::Line), Some(Color::Gold));
        assert_eq!(palette.with(Tone::Line, None), Palette::new());
    }
}
