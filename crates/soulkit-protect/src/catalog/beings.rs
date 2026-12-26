//! What a click on a being is.

use super::Held;
use crate::Action;

/// What kind of being something is, as far as clicking and placing it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A player.
    Player,
    /// Trades.
    Trader,
    /// A creeper.
    Creeper,
    /// An allay.
    Allay,
    /// Lets itself be given blocks, TNT among them, which can be lit inside it.
    SulfurCube,
    /// Can always be mounted, and has things of its own: a horse, a llama, a camel.
    Steed,
    /// Can be mounted only with a saddle or harness.
    Saddled,
    /// A boat without a chest.
    Boat,
    /// A minecart with a free seat.
    Seat,
    /// Only to sit on.
    Cushion,
    /// A boat with a chest.
    ChestBoat,
    /// A minecart that holds items.
    ChestMinecart,
    /// Any other minecart.
    WorkMinecart,
    /// An armour stand.
    ArmorStand,
    /// A frame or painting.
    Hanging,
    /// The knot of a lead.
    Knot,
    /// An invisible being that only notices clicks.
    Interaction,
    /// A block that falls.
    FallingBlock,
    /// Everything else.
    Other,
}

/// What a being or a player can be asked, each a call to the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Whether the player sneaks.
    Sneaks,
    /// Whether somebody sits on or in the being.
    IsRidden,
    /// Whether the being has a saddle or harness.
    IsSaddled,
}

/// The beings of each kind. If one is in several, the first one counts.
pub(super) const ROWS: &[(Kind, &[&str])] = &[
    (Kind::Player, &["player"]),
    (Kind::FallingBlock, &["falling_block"]),
    (Kind::Trader, &["villager", "wandering_trader"]),
    (Kind::Creeper, &["creeper"]),
    (Kind::Allay, &["allay"]),
    (Kind::SulfurCube, &["sulfur_cube"]),
    (
        Kind::Saddled,
        &[
            "pig",
            "strider",
            "nautilus",
            "zombie_nautilus",
            "#can_equip_harness",
        ],
    ),
    (Kind::Steed, &["#can_equip_saddle", "llama", "trader_llama"]),
    (Kind::ChestBoat, &["*_chest_boat", "*_chest_raft"]),
    (Kind::Boat, &["#boat"]),
    (Kind::Seat, &["minecart"]),
    (Kind::Cushion, &["cushion"]),
    (Kind::ChestMinecart, &["chest_minecart", "hopper_minecart"]),
    (Kind::WorkMinecart, &["*_minecart"]),
    (Kind::ArmorStand, &["armor_stand"]),
    (
        Kind::Hanging,
        &["item_frame", "glow_item_frame", "painting"],
    ),
    (Kind::Knot, &["leash_knot"]),
    (Kind::Interaction, &["interaction"]),
];

impl Kind {
    /// What a right click on such a being is; `None` if nothing happens, or if it is asked for
    /// when it does, as with frames. `look` is asked only where it matters.
    pub fn clicked(self, held: Held, look: impl Fn(Look) -> bool) -> Option<Action> {
        Some(match self {
            Self::Player | Self::Hanging => return None,
            Self::Trader => Action::Trade,
            Self::Creeper if held == Held::Lighter => Action::LightCreeper,
            Self::Allay => Action::GiveToAllay,
            Self::SulfurCube if held == Held::Lighter => Action::LightTnt,
            Self::Steed | Self::Saddled | Self::Boat | Self::ChestBoat if held == Held::Tag => {
                Action::UseBeing
            }
            Self::Steed | Self::Saddled if held == Held::Shears => Action::UseBeing,
            // A second saddle cannot be put on, so the click mounts.
            Self::Steed if held == Held::Gear && !look(Look::IsSaddled) => Action::UseBeing,
            Self::Steed if look(Look::Sneaks) => Action::OpenContainer,
            Self::Saddled if !look(Look::IsSaddled) => Action::UseBeing,
            // There is one seat; if it is taken, a click opens the chest.
            Self::ChestBoat if look(Look::Sneaks) || look(Look::IsRidden) => Action::OpenContainer,
            Self::Steed
            | Self::Saddled
            | Self::Boat
            | Self::Seat
            | Self::Cushion
            | Self::ChestBoat => Action::Mount,
            Self::ChestMinecart => Action::OpenMinecart,
            Self::ArmorStand => Action::ChangeArmorStand,
            Self::Knot => Action::UseKnot,
            Self::Interaction => Action::UseInteraction,
            Self::Creeper
            | Self::SulfurCube
            | Self::WorkMinecart
            | Self::FallingBlock
            | Self::Other => Action::UseBeing,
        })
    }

    /// What using such a being is if nobody knows what is in the hand or how things are there: a
    /// saddle counts as being on. `None` as for [`clicked`](Self::clicked).
    pub fn used(self) -> Option<Action> {
        self.clicked(Held::Nothing, |look| look == Look::IsSaddled)
    }

    /// What placing such a being is.
    pub const fn placed(self) -> Action {
        match self {
            Self::Boat
            | Self::Seat
            | Self::ChestBoat
            | Self::ChestMinecart
            | Self::WorkMinecart => Action::PlaceVehicle,
            _ => Action::PlaceThing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Action::{LightCreeper, LightTnt, Mount, OpenContainer, UseBeing};

    #[test]
    fn a_click_on_a_being_depends_on_hand_and_circumstances() {
        let with = |kind: Kind, held, true_ones: &[Look]| {
            kind.clicked(held, |look| true_ones.contains(&look))
        };
        for (kind, held, looks, action) in [
            (Kind::Creeper, Held::Lighter, &[][..], LightCreeper),
            (Kind::Creeper, Held::Gear, &[], UseBeing),
            (Kind::Steed, Held::Nothing, &[], Mount),
            (Kind::Steed, Held::Gear, &[], UseBeing),
            (Kind::Steed, Held::Nothing, &[Look::Sneaks], OpenContainer),
            (Kind::Saddled, Held::Nothing, &[], UseBeing),
            (Kind::Saddled, Held::Nothing, &[Look::IsSaddled], Mount),
            (Kind::Saddled, Held::Gear, &[], UseBeing),
            (Kind::Saddled, Held::Gear, &[Look::IsSaddled], Mount),
            (Kind::Saddled, Held::Tag, &[Look::IsSaddled], UseBeing),
            (Kind::Steed, Held::Gear, &[Look::IsSaddled], Mount),
            (Kind::Boat, Held::Tag, &[], UseBeing),
            (Kind::Boat, Held::Gear, &[], Mount),
            (Kind::SulfurCube, Held::Lighter, &[], LightTnt),
            (Kind::SulfurCube, Held::Bucket, &[], UseBeing),
            (Kind::ChestBoat, Held::Other, &[], Mount),
            (
                Kind::ChestBoat,
                Held::Other,
                &[Look::IsRidden],
                OpenContainer,
            ),
        ] {
            assert_eq!(with(kind, held, looks), Some(action), "{kind:?} {held:?}");
        }
        assert_eq!(with(Kind::Hanging, Held::Other, &[]), None);
        assert_eq!(Kind::Saddled.used(), Some(Mount));
        assert_eq!(Kind::ChestBoat.used(), Some(Mount));
        assert_eq!(Kind::Player.used(), None);
        assert_eq!(Kind::ChestBoat.placed(), Action::PlaceVehicle);
        assert_eq!(Kind::Other.placed(), Action::PlaceThing);
    }
}
