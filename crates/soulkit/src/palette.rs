//! Which colour each [`Tone`] has in the chat. A plugin gives its palette in one place; messages
//! only ever name a tone.
//!
//! ```
//! use soulkit::message::Tone;
//! use soulkit::palette::{Color, Palette};
//!
//! const PALETTE: Palette = Palette::new()
//!     .with(Tone::Plain, Some(Color::Green))
//!     .with(Tone::Error, Some(Color::Rgb(0xff_55_00)));
//!
//! assert_eq!(PALETTE.color(Tone::Error).unwrap().to_string(), "#ff5500");
//! assert_eq!("green".parse(), Ok(Color::Green));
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

/// A text that names no colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotColor;

/// The colours of a plugin's messages. A tone without one looks like the message around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette([Option<Color>; Tone::COUNT]);

impl Palette {
    /// Without any colour.
    pub const fn new() -> Self {
        Self([None; Tone::COUNT])
    }

    /// The same palette with another colour for a tone.
    #[must_use]
    pub const fn with(mut self, tone: Tone, color: Option<Color>) -> Self {
        self.0[tone as usize] = color;
        self
    }

    /// The colour of a tone.
    pub const fn color(&self, tone: Tone) -> Option<Color> {
        self.0[tone as usize]
    }
}

impl Default for Palette {
    /// What a plugin has that gives none: mistakes, hints, and one colour for all that stands out.
    fn default() -> Self {
        let palette = Self::new()
            .with(Tone::Error, Some(Color::Red))
            .with(Tone::Marked, Some(Color::Red))
            .with(Tone::Quiet, Some(Color::Gray));
        [Tone::Accent, Tone::Command, Tone::Heading]
            .into_iter()
            .fold(palette, |palette, tone| {
                palette.with(tone, Some(Color::Aqua))
            })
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
