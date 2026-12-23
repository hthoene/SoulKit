//! Players using, hitting and stepping on blocks, and clicking beings.
//!
//! A click is decided when it begins: for most blocks and beings no other event follows. What
//! places a block, a boat or a fluid is asked for then, and not here.

use std::fmt::Debug;

use soulkit_protect::catalog::{Held, Kind, Look};
use soulkit_protect::{Action, Being, BlockState, Case, What};
use soulkit_server::sdk::abi::events::{interact, menu_flag};
use soulkit_server::sdk::event::{
    InteractEntityEvent, InteractEvent, InventoryOpen, ItemRef, LecternEvent, LecternTake,
    MenuEvent, PickItemEvent, PlayerInteract, PlayerInteractEntity, PlayerPickBlock,
};
use soulkit_server::sdk::{ConcurrentPlugin, Ctx, Result, Uuid};
use soulkit_server::worlds;

use super::read::{beside, block, held, what_is_at};
use super::{Handlers, Topic, things};
use crate::{Protects, refuse};

const MAIN_HAND: &str = "weapon.mainhand";
const OFF_HAND: &str = "weapon.offhand";
/// Where a saddle or a harness is.
const SADDLES: [&str; 2] = ["saddle", "armor.body"];
/// The menu of a trader, also for somebody who sits in a boat.
const TRADING: &str = "minecraft:merchant";

pub(super) fn register<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: Copy + Debug + From<Topic>,
{
    handlers.add::<PlayerInteract>(Topic::Use, use_block)?;
    handlers.add::<PlayerInteractEntity>(Topic::UseBeing, use_being)?;
    handlers.add::<LecternTake>(Topic::TakeBook, take_book)?;
    handlers.add::<InventoryOpen>(Topic::OpenMount, open_mount)?;
    handlers.add::<PlayerPickBlock>(Topic::Copy, copy)
}

fn use_block<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut InteractEvent<'_>) {
    let kind = event.action();
    if kind == interact::USE_ITEM {
        let is_egg = held(&protects.kept().catalog(), event.item()) == Held::SpawnEgg;
        things::holds_egg(is_egg.then(|| event.player()));
        return;
    }
    things::holds_egg(None);
    if !matches!(
        kind,
        interact::USE_ON_BLOCK | interact::LEFT_CLICK_BLOCK | interact::PHYSICAL
    ) {
        return;
    }
    let (state, player) = (BlockState(event.state()), event.player());
    let at = block(event.pos());
    let catalog = protects.kept().catalog();
    let action = match kind {
        interact::LEFT_CLICK_BLOCK => catalog.hit(state),
        interact::PHYSICAL => catalog.stepped(state),
        _ => {
            let item = event.item();
            let held = match held(&catalog, item) {
                Held::Potion if !is_water(item) => Held::Other,
                held => held,
            };
            catalog.clicked(state, held, || sneaks_with_item(ctx, player, held))
        }
    };
    let Some(action) = action else {
        return;
    };
    let halves = catalog.halves(state, at);
    drop(catalog);
    // What comes out of an egg stands beside the block, or in it if it is only grass.
    let around = [at.offset(beside(event.face())), at];
    let places = match action {
        Action::SpawnBeing | Action::PlaceThing => &around,
        _ => halves.as_slice(),
    };
    let case = Case::new(action, What::Block(state));
    let world = event.world();
    refuse::player(protects, ctx, event, world, case, places, player);
}

/// A player who sneaks with something in one of the hands does not use the block. In doubt the
/// block is used.
fn sneaks_with_item(ctx: &Ctx<'_>, player: Uuid, held: Held) -> bool {
    let entity = ctx.entity(player);
    let has = |hand| entity.slot(hand).is_ok_and(|item| !item.is_empty());
    entity.sneaking().unwrap_or(false) && (held != Held::Nothing || has(MAIN_HAND) || has(OFF_HAND))
}

/// Whether a bottle holds nothing but water: only that turns earth into mud.
fn is_water(bottle: ItemRef<'_>) -> bool {
    let potion = bottle.to_owned();
    let potion = potion.and_then(|bottle| bottle.component("minecraft:potion_contents"));
    potion.is_ok_and(|potion| potion.contains("\"minecraft:water\""))
}

fn use_being<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut InteractEntityEvent<'_>) {
    let (id, player) = (event.entity(), event.player());
    let being = ctx.entity(id);
    // Whoever is gone in this moment is not clicked either.
    let Ok(number) = being.kind() else {
        return;
    };
    let catalog = protects.kept().catalog();
    let kind = catalog.kind(number.raw());
    let held = held(&catalog, event.item());
    drop(catalog);
    let look = |look| match look {
        Look::Sneaks => ctx.entity(player).sneaking().unwrap_or(false),
        Look::IsRidden => being.passengers().is_ok_and(|all| !all.is_empty()),
        Look::IsSaddled => {
            let has = |slot| being.slot(slot).is_ok_and(|item| !item.is_empty());
            SADDLES.into_iter().any(has)
        }
    };
    let Some(action) = kind.clicked(held, look) else {
        return;
    };
    let Ok(place) = being.location() else {
        return;
    };
    let being = Being {
        kind,
        number: number.raw(),
        id: id.to_u128(),
    };
    let case = Case::new(action, What::Being(being));
    let at = [worlds::block(place.pos)];
    refuse::player(protects, ctx, event, place.world, case, &at, player);
}

/// Reading has been asked with the click, taking the book is a button in the menu.
fn take_book<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut LecternEvent<'_>) {
    let player = event.player();
    let Ok(place) = ctx.entity(player).location() else {
        return;
    };
    let at = [block(event.pos())];
    let what = what_is_at(ctx, place.world, event.pos());
    let case = Case::new(Action::TakeBook, what);
    refuse::player(protects, ctx, event, place.world, case, &at, player);
}

/// Whoever rides opens what the horse or boat carries without a click on it. All other menus
/// follow a click or name their block.
fn open_mount<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut MenuEvent<'_>) {
    let is_plugins = event.flags() & menu_flag::PLUGIN != 0;
    if event.has_pos() || is_plugins || event.menu_type() == TRADING {
        return;
    }
    let player = event.player();
    let Ok(Some(id)) = ctx.entity(player).vehicle() else {
        return;
    };
    let mount = ctx.entity(id);
    let (Ok(number), Ok(place)) = (mount.kind(), mount.location()) else {
        return;
    };
    let number = number.raw();
    let kind = protects.kept().catalog().kind(number);
    if !matches!(kind, Kind::Steed | Kind::Saddled | Kind::ChestBoat) {
        return;
    }
    let id = id.to_u128();
    let being = What::Being(Being { kind, number, id });
    let case = Case::new(Action::OpenContainer, being);
    let at = [worlds::block(place.pos)];
    refuse::player(protects, ctx, event, place.world, case, &at, player);
}

/// Without its contents a copy tells nothing.
fn copy<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut PickItemEvent<'_>) {
    if !event.include_data() {
        return;
    }
    let (world, player) = (event.world(), event.player());
    let case = Case::new(Action::CopyBlock, what_is_at(ctx, world, event.pos()));
    let at = [block(event.pos())];
    refuse::player(protects, ctx, event, world, case, &at, player);
}
