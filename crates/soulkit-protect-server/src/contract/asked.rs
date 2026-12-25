//! What a question of another plugin is about, in the terms of our own events.

use soulkit_protect::catalog::{Harm, Kind};
use soulkit_protect::{Action, Being, BlockState, Case, Catalog, What};
use soulkit_server::sdk::services::{Action as Asked, Subject};
use soulkit_server::sdk::{Key, Uuid};

/// What the other plugin names besides the place. It knows, or nobody does: the world cannot be
/// read here.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Named {
    /// The block that is used, broken or to be placed.
    pub block: Option<BlockState>,
    /// The number of the type of the being that is hit or used.
    pub being: Option<u32>,
    /// Its UUID, or 0.
    pub id: u128,
}

impl From<Subject> for Named {
    fn from(subject: Subject) -> Self {
        Self {
            block: subject.state.map(|state| BlockState(state.0)),
            being: subject.entity_type.map(Key::raw),
            id: subject.entity.map_or(0, Uuid::to_u128),
        }
    }
}

/// The case of a question; `None` for coming in, and for what nobody protects, such as hurting
/// oneself or an arrow. Without a name a block counts as a door and a being as an animal.
pub(super) fn case(
    catalog: &Catalog,
    asked: Asked,
    named: Named,
    player: Option<u128>,
    is_online: impl Fn(u128) -> bool,
) -> Option<Case> {
    let block = named.block.map_or(What::Nothing, What::Block);
    let being = |id| named.being.map(|number| Being::new(catalog, number, id));
    Some(match asked {
        Asked::Place => Case::new(Action::Place, block),
        Asked::Break => Case::new(Action::Break, block),
        Asked::Interact => {
            if let Some(being) = being(named.id) {
                return Some(Case::new(used(being)?, What::Being(being)));
            }
            let action = named.block.and_then(|block| catalog.used(block));
            Case::new(action.unwrap_or(Action::Operate), block)
        }
        Asked::Damage(victim) => {
            let id = victim.to_u128();
            if player == Some(id) {
                return None;
            }
            let known = being(id);
            let action = match known {
                _ if is_online(id) => Action::HurtPlayer,
                Some(being) => hurt(being, player.is_some())?,
                None => Action::HurtAnimal,
            };
            let being = known.unwrap_or(Being {
                kind: Kind::Other,
                harm: Harm::Nothing,
                is_tame: false,
                number: 0,
                id,
            });
            Case::new(action, What::Being(being))
        }
        // Of what later versions of the server ask about nothing is known, so nothing is said.
        _ => return None,
    })
}

/// What using a being is. Whether a frame is empty nobody says, so it is asked as if the item in it
/// changes.
fn used(being: Being) -> Option<Action> {
    match being.harm {
        Harm::Frame => Some(Action::ChangeFrame),
        _ => being.kind.used(),
    }
}

/// What hurting a being is. Whether it is tame nobody says.
fn hurt(being: Being, is_by_player: bool) -> Option<Action> {
    match being.harm.thing() {
        Some(thing) if !is_by_player => Some(Action::DestroyThing(thing)),
        _ => being.harm.hurt(|| false),
    }
}

#[cfg(test)]
mod tests {
    use soulkit_protect::Thing;
    use soulkit_protect::catalog::{Life, Source};
    use soulkit_protect::testing::{ANNA, BEN};

    use super::*;

    /// A server with a few blocks and beings.
    struct Few;

    const BLOCKS: [&str; 5] = ["stone", "chest", "lever", "composter[level=0]", "tripwire"];
    const BEINGS: [&str; 9] = [
        "player",
        "cow",
        "zombie",
        "villager",
        "minecart",
        "chest_minecart",
        "item_frame",
        "painting",
        "arrow",
    ];

    fn full(names: &[&str]) -> impl Iterator<Item = String> {
        names.iter().map(|name| format!("minecraft:{name}"))
    }

    impl Source for Few {
        fn states(&self) -> impl Iterator<Item = String> {
            full(&BLOCKS)
        }

        fn names(&self, registry: &str) -> Vec<String> {
            let names = |all| full(all).map(|name| name.split('[').next().unwrap_or("").to_owned());
            match registry {
                "minecraft:block" => names(&BLOCKS).collect(),
                _ => names(&BEINGS).collect(),
            }
        }

        fn tag(&self, _: &str, tag: &str) -> Option<Vec<String>> {
            (tag == "minecraft:arrows").then(|| full(&["arrow"]).collect())
        }

        fn key(&self, name: &str) -> Option<u32> {
            full(&BEINGS)
                .zip(1..)
                .find(|(one, _)| one == name)
                .map(|(_, key)| key)
        }

        fn life(&self, being: &str) -> Life {
            match being {
                "minecraft:cow" | "minecraft:villager" => Life::Creature,
                "minecraft:zombie" => Life::Monster,
                _ => Life::Nothing,
            }
        }
    }

    fn block(name: &str) -> Named {
        let state = full(&BLOCKS).position(|one| one[10..].starts_with(name));
        Named {
            block: state.map(|state| BlockState(u32::try_from(state).unwrap())),
            ..Named::default()
        }
    }

    fn being(name: &str) -> Named {
        Named {
            being: Few.key(&format!("minecraft:{name}")),
            ..Named::default()
        }
    }

    #[test]
    fn what_is_named_is_asked_like_our_own_events() {
        let catalog = Catalog::new(&Few).0;
        let action = |asked, named, player| {
            case(&catalog, asked, named, player, |id| id == ANNA).map(|case| case.action)
        };
        let nothing = Named::default();
        for (named, expected) in [
            (nothing, Some(Action::Operate)),
            (block("stone"), Some(Action::Operate)),
            (block("chest"), Some(Action::OpenContainer)),
            (block("lever"), Some(Action::Operate)),
            (block("composter"), Some(Action::FillComposter)),
            (block("tripwire"), Some(Action::CrossTripwire)),
            (being("cow"), Some(Action::UseBeing)),
            (being("villager"), Some(Action::Trade)),
            (being("minecart"), Some(Action::Mount)),
            (being("chest_minecart"), Some(Action::OpenMinecart)),
            (being("item_frame"), Some(Action::ChangeFrame)),
            (being("painting"), None),
            (being("player"), None),
        ] {
            assert_eq!(
                action(Asked::Interact, named, Some(BEN)),
                expected,
                "{named:?}"
            );
        }
        let hits = |victim| Asked::Damage(Uuid::from_u128(victim));
        for (victim, named, expected) in [
            (ANNA, nothing, Some(Action::HurtPlayer)),
            (ANNA, being("cow"), Some(Action::HurtPlayer)),
            (BEN, nothing, None),
            (9, nothing, Some(Action::HurtAnimal)),
            (9, being("player"), Some(Action::HurtPlayer)),
            (9, being("cow"), Some(Action::HurtAnimal)),
            (9, being("zombie"), Some(Action::HurtMonster)),
            (9, being("villager"), Some(Action::HurtVillager)),
            (9, being("minecart"), Some(Action::HurtVehicle)),
            (9, being("item_frame"), Some(Action::BreakHanging)),
            (9, being("arrow"), None),
        ] {
            assert_eq!(
                action(hits(victim), named, Some(BEN)),
                expected,
                "{named:?}"
            );
        }
        let frame = action(hits(9), being("item_frame"), None);
        assert_eq!(frame, Some(Action::DestroyThing(Thing::Frame)));
        let placed = case(&catalog, Asked::Place, block("chest"), None, |_| false).unwrap();
        assert_eq!(placed.what, What::Block(BlockState(1)));
    }
}
