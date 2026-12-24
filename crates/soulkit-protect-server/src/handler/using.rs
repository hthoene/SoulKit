//! Players using, hitting and stepping on blocks, and clicking beings.
//!
//! A click is decided when it begins: for most blocks and beings no other event follows. What
//! places a block, a boat or a fluid is asked for then, and not here.
//!
//! Of a right click on a block only the block is refused. The item in the hand does nothing to it
//! either, but may be used in the air: whoever clicks a strange chest can go on eating.

use std::sync::Arc;

use soulkit::pos::BlockPos;
use soulkit_protect::catalog::{Held, Kind, Look};
use soulkit_protect::{Action, Being, BlockState, Case, Catalog, Subject, What};
use soulkit_server::sdk::abi::events::{interact, menu_flag};
use soulkit_server::sdk::event::{
    Event as _, InteractEntityEvent, InteractEvent, InventoryOpen, LecternEvent, LecternTake,
    MenuEvent, PickItemEvent, PlayerInteract, PlayerInteractEntity, PlayerPickBlock,
};
use soulkit_server::sdk::{Ctx, ItemStack, Result, Uuid, WorldHandle};
use soulkit_server::worlds;

use super::read::{beside, block, held, what_is_at};
use super::{Handlers, IsTopic, Topic, things};
use crate::{Holds, Protects, refuse};

pub(super) const MAIN_HAND: &str = "weapon.mainhand";
const OFF_HAND: &str = "weapon.offhand";
/// Where a saddle or a harness is.
const SADDLES: [&str; 2] = ["saddle", "armor.body"];
/// The menu of a trader, also for somebody who sits in a boat.
const TRADING: &str = "minecraft:merchant";

pub(super) fn register<P, T, L>(handlers: &mut Handlers<'_, P, T, L>) -> Result<()>
where
    P: Protects,
    T: IsTopic,
    L: Holds<P>,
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
    ) || event.refuses_block()
    {
        return;
    }
    let (state, player) = (BlockState(event.state()), event.player());
    let (world, at) = (event.world(), block(event.pos()));
    let catalog = protects.kept().catalog();
    let action = match kind {
        interact::LEFT_CLICK_BLOCK => catalog.hit(state),
        interact::PHYSICAL => catalog.stepped(state),
        _ => {
            let item = event.item();
            let is_water = || item.to_owned().is_ok_and(|item| is_water(&item));
            clicked(
                ctx,
                &catalog,
                state,
                player,
                (held(&catalog, item), &is_water),
            )
        }
    };
    let Some(action) = action else {
        return;
    };
    let halves = catalog.halves(state, at);
    drop(catalog);
    let around = [at.offset(beside(event.face())), at];
    let places = places(action, halves.as_slice(), &around);
    let case = Case::new(action, What::Block(state));
    let who = || Subject::Player(player.to_u128());
    let prevent = || {
        if kind == interact::USE_ON_BLOCK {
            event.refuse_block();
        } else {
            event.cancel();
        }
    };
    refuse::by(protects, ctx, world, case, places, who, prevent);
}

/// What a right click on a block is. Whether a bottle holds water is asked only for bottles.
pub(super) fn clicked(
    ctx: &Ctx<'_>,
    catalog: &Catalog,
    state: BlockState,
    player: Uuid,
    (held, is_water): (Held, &dyn Fn() -> bool),
) -> Option<Action> {
    let held = match held {
        Held::Potion if !is_water() => Held::Other,
        held => held,
    };
    catalog.clicked(state, held, || sneaks_with_item(ctx, player, held))
}

/// Where a click is asked for. What comes out of an egg stands beside the block, or in it if it is
/// only grass.
pub(super) const fn places<'a>(
    action: Action,
    halves: &'a [BlockPos],
    around: &'a [BlockPos],
) -> &'a [BlockPos] {
    match action {
        Action::SpawnBeing | Action::PlaceThing => around,
        _ => halves,
    }
}

/// A player who sneaks with something in one of the hands does not use the block. In doubt the
/// block is used.
fn sneaks_with_item(ctx: &Ctx<'_>, player: Uuid, held: Held) -> bool {
    let entity = ctx.entity(player);
    let has = |hand| entity.slot(hand).is_ok_and(|item| !item.is_empty());
    entity.sneaking().unwrap_or(false) && (held != Held::Nothing || has(MAIN_HAND) || has(OFF_HAND))
}

/// Whether a bottle holds nothing but water: only that turns earth into mud.
pub(super) fn is_water(bottle: &ItemStack) -> bool {
    let potion = bottle.component("minecraft:potion_contents");
    potion.is_ok_and(|potion| potion.contains("\"minecraft:water\""))
}

fn use_being<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut InteractEntityEvent<'_>) {
    let (id, player) = (event.entity(), event.player());
    let catalog = Arc::clone(&protects.kept().catalog());
    let held = held(&catalog, event.item());
    let Some((case, world, at)) = clicked_being(ctx, &catalog, id, player, held) else {
        return;
    };
    refuse::player(protects, ctx, event, world, case, &[at], player);
}

/// What a right click on a being is, and where; `None` if nobody minds.
pub(super) fn clicked_being(
    ctx: &Ctx<'_>,
    catalog: &Catalog,
    id: Uuid,
    player: Uuid,
    held: Held,
) -> Option<(Case, WorldHandle, BlockPos)> {
    let being = ctx.entity(id);
    // Whoever is gone in this moment is not clicked either.
    let number = being.kind().ok()?;
    let kind = catalog.kind(number.raw());
    let look = |look| match look {
        Look::Sneaks => ctx.entity(player).sneaking().unwrap_or(false),
        Look::IsRidden => being.passengers().is_ok_and(|all| !all.is_empty()),
        Look::IsSaddled => {
            let has = |slot| being.slot(slot).is_ok_and(|item| !item.is_empty());
            SADDLES.into_iter().any(has)
        }
    };
    let action = kind.clicked(held, look)?;
    let place = being.location().ok()?;
    let is_tame = being.tamed().unwrap_or(false);
    let being = Being::new(catalog, number.raw(), id.to_u128()).tamed(is_tame);
    let case = Case::new(action, What::Being(being));
    Some((case, place.world, worlds::block(place.pos)))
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
    let being = Being::new(&protects.kept().catalog(), number.raw(), id.to_u128());
    if !matches!(being.kind, Kind::Steed | Kind::Saddled | Kind::ChestBoat) {
        return;
    }
    let being = being.tamed(mount.tamed().unwrap_or(false));
    let case = Case::new(Action::OpenContainer, What::Being(being));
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
