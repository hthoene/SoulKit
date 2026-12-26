//! Everything that hurts somebody or something. What it means is decided in `hurting`.

use std::fmt::Debug;
use std::time::Instant;

use soulkit::pos::BlockBox;
use soulkit_protect::catalog::{Harm, is_harmful_effect, is_harmful_potion};
use soulkit_protect::{Action, Case, Subject, What};
use soulkit_server::sdk::abi::events::{
    combust_cause, fish_state, gameplay_action, hanging_cause, knockback_cause, transform_reason,
};
use soulkit_server::sdk::event::{
    ActionEvent, AreaEffectCloudApply, CombustEvent, EntityCombust, EntityDamage,
    EntityDamageEvent, EntityTransform, Event as _, FishEvent, GameplayAction, InteractEntityEvent,
    PlayerAttackEntity, PlayerFish, PotionSplash, PotionSplashEvent, TransformEvent, VehicleDamage,
    VehicleDamageEvent,
};
use soulkit_server::sdk::nbt::{Compound, Nbt};
use soulkit_server::sdk::{Ctx, Result, Uuid, Vec3, WorldHandle, raw};
use soulkit_server::worlds;

use super::hurting::{Hit, is_refused};
use super::{Handlers, Topic};
use crate::recent::Stab;
use crate::{Holds, Protects, Refusal, behind, refuse};

pub(super) fn register<P, T, L>(handlers: &mut Handlers<'_, P, T, L>) -> Result<()>
where
    P: Protects,
    T: Copy + Debug + From<Topic>,
    L: Holds<P>,
{
    handlers.add::<PlayerAttackEntity>(Topic::Hurt, stab)?;
    handlers.add::<EntityDamage>(Topic::Hurt, damage)?;
    handlers.add::<EntityCombust>(Topic::Hurt, ignite)?;
    handlers.add::<VehicleDamage>(Topic::Hurt, damage_vehicle)?;
    handlers.add::<PlayerFish>(Topic::Hurt, fish)?;
    handlers.add::<AreaEffectCloudApply>(Topic::Hurt, |protects, ctx, event| {
        poison(protects, ctx, event);
    })?;
    handlers.add::<PotionSplash>(Topic::Hurt, splash)?;
    handlers.add::<GameplayAction>(Topic::Hurt, |protects, ctx, event| match event.action() {
        gameplay_action::HANGING_BREAK => break_hanging(protects, ctx, event),
        gameplay_action::LINGERING_SPLASH => linger(protects, ctx, event),
        gameplay_action::KNOCKBACK => push(protects, ctx, event),
        _ => {}
    })?;
    handlers.add::<EntityTransform>(Topic::Hurt, strike)
}

/// Whether a player attacks with a spear, or another item that jabs or charges like one. Its hits
/// push and unseat also whom they do not hurt, so refusing the damage is not enough: cancel this
/// event, [`PlayerAttackEntity`]. It comes for each target.
pub fn is_stab(event: &InteractEntityEvent<'_>) -> bool {
    let item = event.item();
    let has = |component| raw::items::component(item.handle(), component).is_ok();
    !item.is_empty() && (has("minecraft:piercing_weapon") || has("minecraft:kinetic_weapon"))
}

/// All other attacks are asked about with their damage. What reacts to a stab by itself, such as a
/// frame, has events that say more.
fn stab<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut InteractEntityEvent<'_>) {
    if !event.will_attack() || !is_stab(event) {
        return;
    }
    let (player, victim) = (event.player(), event.entity());
    let Some(hit) = hit(ctx, victim, player, player) else {
        return;
    };
    if is_refused(protects, ctx, hit) {
        event.cancel();
    } else {
        let stab = Stab::new(player.to_u128(), victim.to_u128(), Instant::now());
        protects.kept().stabs.push(stab);
    }
}

/// Whether [`stab`] has asked already about this damage.
fn is_asked<P: Protects>(protects: &P, attacker: Uuid, victim: Uuid) -> bool {
    let stabs = &protects.kept().stabs;
    stabs.has(attacker.to_u128(), victim.to_u128(), Instant::now())
}

fn damage<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut EntityDamageEvent<'_>) {
    let kept = protects.kept();
    let catalog = kept.catalog();
    let (attacker, direct) = (event.attacker(), event.direct());
    let harm = catalog.harm(event.kind());
    let is_blast = catalog.is_blast(event.damage_type());
    drop(catalog);
    // What a player does to a frame or cushion with their hands has events that say more.
    let is_by_hand =
        attacker.to_u128() == direct.to_u128() && kept.players.is_online(attacker.to_u128());
    if is_by_hand && matches!(harm, Harm::Frame | Harm::Painting | Harm::Cushion) {
        return;
    }
    let (world, victim) = (event.world(), event.entity());
    let hit = Hit {
        world,
        victim,
        number: event.kind(),
        attacker,
        direct,
        is_blast,
        is_push: false,
    };
    let is_asked = is_by_hand && is_asked(protects, attacker, victim);
    if !is_asked && is_refused(protects, ctx, hit) {
        event.cancel();
    } else if harm == Harm::Crystal && !(attacker.is_nil() && direct.is_nil()) {
        let who = shooter(protects, ctx, world, attacker, direct);
        kept.crystals.push((victim.to_u128(), who));
    }
}

/// Explosions and maces push also those they do not hurt. All other pushes follow damage.
fn push<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ActionEvent<'_>) {
    let is_blast = match event.cause() {
        knockback_cause::EXPLOSION => true,
        knockback_cause::PUSH => false,
        _ => return,
    };
    let direct = event.other();
    let Vec3 { x, y, z } = event.to().pos;
    if x.abs() + y.abs() + z.abs() <= 0.0 {
        return;
    }
    let attacker = if is_blast { event.holder() } else { direct };
    let Some(hit) = hit(ctx, event.entity(), attacker, direct) else {
        return;
    };
    let hit = Hit {
        is_blast,
        is_push: true,
        ..hit
    };
    if (is_blast || is_smash_asked(protects, ctx, hit)) && is_refused(protects, ctx, hit) {
        event.cancel();
    }
}

/// Whether something has a say in whom the smash of a mace pushes, where they are or where whoever
/// smashes is.
fn is_smash_asked<P: Protects>(protects: &P, ctx: &Ctx<'_>, hit: Hit) -> bool {
    let place = |being| {
        let at = ctx.entity(being).location();
        at.map(|at| worlds::block(at.pos))
    };
    let Ok(victim) = place(hit.victim) else {
        return false;
    };
    let within = BlockBox::new(victim, place(hit.attacker).unwrap_or(victim));
    refuse::is_asked(protects, hit.world, Action::PushWithMace, within)
}

/// Lightning makes another being of one: a witch of a villager.
fn strike<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut TransformEvent<'_>) {
    let thrower = event.thrower();
    if event.reason() != transform_reason::LIGHTNING || thrower.is_nil() {
        return;
    }
    if let Some(hit) = hit(ctx, event.entity(), thrower, event.lightning())
        && is_refused(protects, ctx, hit)
    {
        event.cancel();
    }
}

/// Whoever shot, or who is behind what was shot.
fn shooter<P: Protects>(
    protects: &P,
    ctx: &Ctx<'_>,
    world: WorldHandle,
    shooter: Uuid,
    shot: Uuid,
) -> Subject {
    let being = if shooter.is_nil() { shot } else { shooter };
    behind::being(protects, ctx, world, being)
}

/// The event names only the arrow that burns.
fn ignite<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut CombustEvent<'_>) {
    if event.cause() != combust_cause::ENTITY {
        return;
    }
    let victim = event.entity();
    let Ok(place) = ctx.entity(victim).location() else {
        return;
    };
    let hit = Hit {
        world: place.world,
        victim,
        number: event.kind(),
        attacker: Uuid::NIL,
        direct: event.combuster(),
        is_blast: false,
        is_push: false,
    };
    if is_refused(protects, ctx, hit) {
        event.cancel();
    }
}

/// The event names at most whoever is behind an explosion, not what has exploded, but that has
/// just been.
fn damage_vehicle<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut VehicleDamageEvent<'_>) {
    let is_blast = protects.kept().catalog().is_blast(event.damage_type());
    let attacker = event.attacker();
    if !is_blast && is_asked(protects, attacker, event.vehicle()) {
        return;
    }
    let direct = if is_blast { Uuid::NIL } else { attacker };
    if let Some(hit) = hit(ctx, event.vehicle(), attacker, direct)
        && is_refused(protects, ctx, Hit { is_blast, ..hit })
    {
        event.cancel();
    }
}

/// A hit without an explosion on somebody whose type and world are not known yet.
fn hit(ctx: &Ctx<'_>, victim: Uuid, attacker: Uuid, direct: Uuid) -> Option<Hit> {
    let being = ctx.entity(victim);
    Some(Hit {
        world: being.location().ok()?.world,
        victim,
        number: being.kind().ok()?.raw(),
        attacker,
        direct,
        is_blast: false,
        is_push: false,
    })
}

/// Pulling somebody with a fishing rod.
fn fish<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut FishEvent<'_>) {
    if event.state() != fish_state::CAUGHT_ENTITY {
        return;
    }
    if let Some(hit) = hit(ctx, event.caught(), event.player(), event.hook())
        && is_refused(protects, ctx, hit)
    {
        event.cancel();
    }
}

fn splash<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut PotionSplashEvent<'_>) {
    if bursts(protects, ctx, event.potion(), event.shooter()) {
        poison(protects, ctx, event);
    } else {
        event.cancel();
    }
}

fn linger<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ActionEvent<'_>) {
    if !bursts(protects, ctx, event.entity(), Uuid::NIL) {
        event.cancel();
    }
}

/// Whether a potion may burst where it is.
fn bursts<P: Protects>(protects: &P, ctx: &Ctx<'_>, potion: Uuid, by: Uuid) -> bool {
    let Ok(place) = ctx.entity(potion).location() else {
        return true;
    };
    let (world, at) = (place.world, [worlds::block(place.pos)]);
    let mut case = Case::new(Action::SplashPotion, What::Nothing);
    let who = || shooter(protects, ctx, world, by, potion);
    let Some(why) = refuse::check(protects, world, &mut case, &at, who) else {
        return true;
    };
    let refusal = Refusal {
        world,
        case: &case,
        places: &at,
        why,
    };
    refuse::report(protects, ctx, &refusal);
    false
}

/// Whoever may not be harmed is left out.
fn poison<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut PotionSplashEvent<'_>) {
    let (potion, shooter, beings) = (event.potion(), event.shooter(), event.entities());
    if beings.is_empty() || !is_harmful(ctx, potion) {
        return;
    }
    for (&being, intensity) in beings.iter().zip(event.intensities()) {
        if let Some(hit) = hit(ctx, being, shooter, potion)
            && is_refused(protects, ctx, hit)
        {
            *intensity = 0.0;
        }
    }
}

/// Whether what is in a potion or a cloud harms anybody. In doubt it does.
fn is_harmful(ctx: &Ctx<'_>, potion: Uuid) -> bool {
    let Ok(bytes) = raw::entities::nbt_bytes(ctx, potion) else {
        return true;
    };
    let Ok(nbt) = Compound::from_bytes(&bytes) else {
        return true;
    };
    let within = |from: &Compound, name: &str| -> Option<Compound> {
        from.get(name)?.as_compound().cloned()
    };
    let of_item = || {
        let components = within(&within(&nbt, "Item")?, "components")?;
        within(&components, "minecraft:potion_contents")
    };
    let Some(contents) = within(&nbt, "potion_contents").or_else(of_item) else {
        return false;
    };
    let name = contents.get("potion").and_then(Nbt::as_str);
    let effects = contents.get("custom_effects").and_then(Nbt::as_list);
    let is_harmful = |effect: &Nbt| {
        let id = effect.as_compound().and_then(|effect| effect.get("id"));
        id.and_then(Nbt::as_str).is_some_and(is_harmful_effect)
    };
    name.is_some_and(is_harmful_potion) || effects.is_some_and(|all| all.iter().any(is_harmful))
}

/// A frame or painting destroyed by something other than a player's hand.
fn break_hanging<P: Protects>(protects: &P, ctx: &Ctx<'_>, event: &mut ActionEvent<'_>) {
    let (cause, by) = (event.cause(), event.other());
    // For lightning the cause is none, but there is the bolt.
    let is_struck = cause == hanging_cause::DEFAULT && !by.is_nil();
    if !matches!(cause, hanging_cause::ENTITY | hanging_cause::EXPLOSION) && !is_struck {
        return;
    }
    let is_blast = cause == hanging_cause::EXPLOSION;
    if !is_blast && protects.kept().players.is_online(by.to_u128()) {
        return;
    }
    if let Some(hit) = hit(ctx, event.entity(), by, by)
        && is_refused(protects, ctx, Hit { is_blast, ..hit })
    {
        event.cancel();
    }
}
