//! The game modes, for every plugin that sets one.

/// How somebody plays.
///
/// ```
/// use soulkit::game_mode::GameMode;
///
/// assert_eq!(GameMode::named("creative"), Some(GameMode::Creative));
/// assert_eq!(GameMode::of_number(3), Some(GameMode::Spectator));
/// assert!(GameMode::Spectator.flies() && !GameMode::Adventure.flies());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "everybody knows them")]
pub enum GameMode {
    #[default]
    Survival,
    Creative,
    Adventure,
    Spectator,
}

impl GameMode {
    /// All of them, in the order of the numbers the game gives them.
    pub const ALL: [Self; 4] = [
        Self::Survival,
        Self::Creative,
        Self::Adventure,
        Self::Spectator,
    ];

    /// As it stands in files and commands.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Survival => "survival",
            Self::Creative => "creative",
            Self::Adventure => "adventure",
            Self::Spectator => "spectator",
        }
    }

    /// The one with this name.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }

    /// The number the game gives it.
    pub const fn number(self) -> u8 {
        self as u8
    }

    /// The one with this number.
    pub fn of_number(number: i64) -> Option<Self> {
        let is_it = |mode: &Self| i64::from(mode.number()) == number;
        Self::ALL.into_iter().find(is_it)
    }

    /// Whether everybody in it can fly.
    pub const fn flies(self) -> bool {
        matches!(self, Self::Creative | Self::Spectator)
    }
}
