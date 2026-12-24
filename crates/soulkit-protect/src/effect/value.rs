//! What a place can hold for a player and give back afterwards, and how it is written in words
//! and notes.

use std::fmt;
use std::sync::Arc;

use super::GameMode;

/// Something of a player that comes back after a place has changed it. In the order in which it
/// is applied: a new game mode decides anew who flies.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// The game mode.
    Mode,
    /// Whether they can fly.
    Flight,
    /// How fast they walk.
    WalkSpeed,
    /// How fast they fly.
    FlySpeed,
    /// The status effect with this name, such as `minecraft:speed`.
    Status(Arc<str>),
}

/// What somebody has of a [`Kind`].
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Their game mode.
    Mode(GameMode),
    /// Whether they can fly. Where it is given back: in survival and adventure mode, since the
    /// others decide it themselves.
    Flight(bool),
    /// A speed, from -1 to 1 as the game stores it.
    Speed(f32),
    /// The layers of a status effect, the strongest first; none without the effect.
    Status(Vec<Layer>),
}

/// A status effect of one strength. The game keeps weaker ones that last longer below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layer {
    /// Its strength; 0 is level I.
    pub level: u8,
    /// How long it lasts; `None`: without an end.
    pub ticks: Option<u32>,
    /// Whether it is ambient, and what of it does not show: the bits the game's server names.
    pub flags: u32,
}

impl Layer {
    /// The bit of [`Self::flags`] for what a beacon or conduit gives again and again.
    pub const AMBIENT: u32 = 1;
    /// That for an effect without particles.
    pub const HIDES_PARTICLES: u32 = 2;

    /// Whether it lasts at least as long as the other one.
    fn outlasts(&self, other: &Self) -> bool {
        self.ticks
            .is_none_or(|own| other.ticks.is_some_and(|other| own >= other))
    }

    /// Whether nothing would be seen of the other one below it.
    fn hides(&self, other: &Self) -> bool {
        self.level >= other.level && self.outlasts(other)
    }

    fn read(text: &str) -> Option<Self> {
        let mut parts = text.split(':');
        let mut next = || parts.next();
        let level = next()?.parse().ok()?;
        let ticks = match next()? {
            "endless" => None,
            ticks => Some(ticks.parse().ok()?),
        };
        let flags = next()?.parse().ok()?;
        next().is_none().then_some(Self {
            level,
            ticks,
            flags,
        })
    }
}

/// Adds a layer to those that are there, as the game does.
pub(super) fn add(layers: &mut Vec<Layer>, new: Layer) {
    if layers.iter().any(|old| old.hides(&new)) {
        return;
    }
    layers.retain(|old| !new.hides(old));
    layers.push(new);
    layers.sort_by_key(|layer| std::cmp::Reverse(layer.level));
}

impl Kind {
    /// Reads what `Display` writes; `None` for what this version does not know.
    pub(super) fn read(text: &str) -> Option<Self> {
        Some(match text {
            "game-mode" => Self::Mode,
            "flight" => Self::Flight,
            "walk-speed" => Self::WalkSpeed,
            "fly-speed" => Self::FlySpeed,
            _ => Self::Status(text.strip_prefix("status/")?.into()),
        })
    }

    /// Reads a value of this kind.
    pub(super) fn value(&self, text: &str) -> Option<Value> {
        Some(match self {
            Self::Mode => Value::Mode(GameMode::named(text)?),
            Self::Flight => Value::Flight(text.parse().ok()?),
            Self::WalkSpeed | Self::FlySpeed => Value::Speed(text.parse().ok()?),
            Self::Status(_) if text == "none" => Value::Status(Vec::new()),
            Self::Status(_) => {
                let layers = text.split(',').map(Layer::read);
                Value::Status(layers.collect::<Option<_>>()?)
            }
        })
    }
}

/// Without spaces.
impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mode => f.write_str("game-mode"),
            Self::Flight => f.write_str("flight"),
            Self::WalkSpeed => f.write_str("walk-speed"),
            Self::FlySpeed => f.write_str("fly-speed"),
            Self::Status(name) => write!(f, "status/{name}"),
        }
    }
}

/// Without spaces.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mode(mode) => f.write_str(mode.name()),
            Self::Flight(flies) => write!(f, "{flies}"),
            Self::Speed(speed) => write!(f, "{speed}"),
            Self::Status(layers) if layers.is_empty() => f.write_str("none"),
            Self::Status(layers) => {
                for (index, layer) in layers.iter().enumerate() {
                    let comma = if index == 0 { "" } else { "," };
                    write!(f, "{comma}{}:", layer.level)?;
                    match layer.ticks {
                        Some(ticks) => write!(f, "{ticks}")?,
                        None => f.write_str("endless")?,
                    }
                    write!(f, ":{}", layer.flags)?;
                }
                Ok(())
            }
        }
    }
}

impl Value {
    /// What is left of it after so many ticks.
    #[must_use]
    pub fn after(mut self, passed: u64) -> Self {
        if let Self::Status(layers) = &mut self {
            let passed = u32::try_from(passed).unwrap_or(u32::MAX);
            layers.retain_mut(|layer| match &mut layer.ticks {
                Some(ticks) => {
                    *ticks = ticks.saturating_sub(passed);
                    *ticks > 0
                }
                None => true,
            });
        }
        self
    }

    /// Both: what somebody had before, and what they got meanwhile.
    pub(super) fn with(mut self, other: Option<Self>) -> Self {
        if let (Self::Status(layers), Some(Self::Status(more))) = (&mut self, other) {
            for layer in more {
                add(layers, layer);
            }
        }
        self
    }

    /// Whether it is what a place has set. Below a status effect that has no end others can be
    /// left.
    pub(super) fn is_set_as(&self, set: &Self) -> bool {
        match (self, set) {
            (Self::Status(one), Self::Status(other)) => one.first() == other.first(),
            _ => self == set,
        }
    }
}
