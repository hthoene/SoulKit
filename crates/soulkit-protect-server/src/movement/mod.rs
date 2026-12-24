//! Who reaches another block, on foot, riding or by teleport: whether they may, what is said
//! there, and which [effects](soulkit_protect::effect) hold.
//!
//! Somebody who stays in their block costs a comparison. Whoever reaches another one is asked
//! for with [`Follows::enter`]; whether anything is different there says [`Follows::is_same`].
//! Nobody hears of players riding a living being, because the server does not tell.

mod notes;
mod settle;
mod stage;
mod walks;

use std::fmt::Debug;
use std::time::Instant;

use soulkit::pos::BlockPos;
use soulkit_protect::effect::{GameMode, Wants};
use soulkit_server::sdk::abi::events::teleport_cause;
use soulkit_server::sdk::event::{
    EntityPotionEffect, Event as _, PlayerBedEnter, PlayerChangeWorld, PlayerGameModeChange,
    PlayerJoin, PlayerLeave, PlayerMove, PlayerRespawn, PlayerTeleport, PlayersMoved, VehicleEnter,
    VehicleMove,
};
use soulkit_server::sdk::{
    Concurrent, ConcurrentPlugin, Ctx, Load, Location, Priority, Result, Vec3, WorldHandle,
};
use soulkit_server::worlds;

pub use settle::{look, look_at};
use settle::{settle, settle_soon};
use stage::OnServer;
pub(crate) use walks::Walk;
pub use walks::Walks;

use crate::protects::QUIET;
use crate::{Kept, Protects, Told, Wake};

/// Why something may not be, in the words of the plugin.
type Why<F> = <<F as Follows>::Plugin as Protects>::Why;

/// A plugin whose places decide who comes in, or do something with the players there. The type
/// that implements it is a handle on the plugin's state, because it is asked from tasks as well.
pub trait Follows: Clone + Send + Sync + 'static {
    /// The plugin.
    type Plugin: Protects;

    /// What is kept for the plugin.
    fn kept(&self) -> &Kept<Self::Plugin>;

    /// What is kept for this: it holds one from `load` on.
    fn walks(&self) -> &Walks;

    /// Whether the same holds at both blocks for everybody, so that nothing has to be compared.
    /// Asked for each player who reaches another block.
    fn is_same(&self, world: WorldHandle, from: BlockPos, to: BlockPos) -> bool;

    /// Whether the player may take this step. Asked for every step onto another block.
    fn enter(&self, ctx: &Ctx<'_>, player: u128, step: &Step)
    -> std::result::Result<(), Why<Self>>;

    /// Whether the player is to be told that they may not. `last` is what they were told last.
    fn tells(&self, _: &Step, last: Option<Told<Why<Self>>>) -> bool {
        last.is_none_or(|last| last.ago >= QUIET)
    }

    /// Tells the player why they may not take this step.
    fn tell(&self, ctx: &Ctx<'_>, player: u128, step: &Step, why: Why<Self>);

    /// What holds for the player at this place.
    fn wants(&self, player: u128, at: Place) -> Wants;

    /// The player has reached a place that is not the same: greetings and the like. Not called
    /// for whoever joins, or stands still while the rules change.
    fn crossed(&self, _: &Ctx<'_>, _: u128, _: &Step) {}

    /// What the plugin [wants](Self::wants) for the player at this place has just been applied: the
    /// place for effects of the plugin's own. Called again when something follows that had to be
    /// noted down first, and for whoever joins or stands still while the rules change, too, so what
    /// holds already has to be recognized. `None`: the player leaves, or the plugin stops.
    fn stays(&self, _: &Ctx<'_>, _: u128, _: Option<Place>) {}

    /// Whether [`Self::second`] has something to do for this player at the moment. Asked behind
    /// each [`Self::stays`] with a place that follows a step or a look.
    fn has_seconds(&self, _: u128) -> bool {
        false
    }

    /// A second has passed for a player who [has something to do](Self::has_seconds) at this
    /// place. Comes from the one task that also heals and feeds.
    fn second(&self, _: &Ctx<'_>, _: u128, _: Place) {}
}

/// A block of a world.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// The world.
    pub world: WorldHandle,
    /// The block a player's feet are in, or what they ride.
    pub block: BlockPos,
}

/// A step onto another block.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    /// Where the player was; `None` if nobody knows.
    pub from: Option<Place>,
    /// Where they come to.
    pub to: Place,
    /// How.
    pub way: Way,
}

/// How somebody reaches another block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// On their own feet, also flying, falling and swimming.
    Walk,
    /// In a boat or minecart, getting on and getting off, and into a bed.
    Ride,
    /// All at once.
    Teleport(Cause),
    /// Back to life.
    Respawn,
}

/// What teleports somebody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// A command.
    Command,
    /// A plugin.
    Plugin,
    /// An ender pearl.
    Pearl,
    /// A chorus fruit or something else that is eaten.
    Fruit,
    /// A spectator who looks for somebody.
    Spectator,
    /// A portal or gateway.
    Portal,
    /// Something else.
    Other,
}

/// What a handler is for. The plugin says which of them it needs at the moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    /// Asks before each step on foot. Needed when a step can be refused.
    Step,
    /// Asks before each teleport and hears of it. Needed for both.
    Teleport,
    /// Boats, minecarts and beds: asks and hears of it. Needed for both.
    Ride,
    /// Hears who has reached another block on foot. Needed when something can be different there.
    Moved,
    /// Hears who comes to another world, back to life or into another game mode. Needed for the
    /// same.
    Arrive,
    /// Hears of status effects that somebody gets or loses. Needed when a place gives or blocks
    /// one.
    Status,
}

impl Topic {
    /// Whether handlers of this topic are needed, if steps can be refused, if anything can be
    /// different somewhere, and if that can be a status effect.
    pub const fn is_needed(self, asks: bool, follows: bool, status: bool) -> bool {
        match self {
            Self::Step => asks,
            Self::Teleport | Self::Ride => asks || follows,
            Self::Moved | Self::Arrive => follows,
            Self::Status => status,
        }
    }
}

impl Step {
    const fn new(from: Place, to: Place, way: Way) -> Self {
        let from = Some(from);
        Self { from, to, way }
    }
}

impl PartialEq for Place {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.block == other.block && self.is_beside(other)
    }
}

impl Eq for Place {}

impl Place {
    /// Whether both are in the same world.
    #[inline]
    pub fn is_beside(&self, other: &Self) -> bool {
        let (one, other) = (self.world, other.world);
        one.index == other.index && one.generation == other.generation
    }

    fn of(at: &Location) -> Self {
        Self::at(at.world, at.pos)
    }

    fn at(world: WorldHandle, pos: Vec3) -> Self {
        let block = worlds::block(pos);
        Self { world, block }
    }
}

impl Way {
    const fn of(cause: u32) -> Self {
        Self::Teleport(match cause {
            teleport_cause::COMMAND => Cause::Command,
            teleport_cause::PLUGIN => Cause::Plugin,
            teleport_cause::ENDER_PEARL => Cause::Pearl,
            teleport_cause::CONSUMABLE => Cause::Fruit,
            teleport_cause::SPECTATE => Cause::Spectator,
            teleport_cause::END_GATEWAY
            | teleport_cause::NETHER_PORTAL
            | teleport_cause::END_PORTAL => Cause::Portal,
            teleport_cause::DISMOUNT => return Self::Ride,
            _ => Cause::Other,
        })
    }
}

/// Subscribes to everything that moves players. Belongs into `load`, after
/// [`handler::register`](crate::handler::register). What can rest goes into `wake` and rests
/// until the plugin wakes it.
pub fn register<P, F, T>(
    load: &mut Load<P, Concurrent>,
    wake: &mut Wake<T>,
    follows: fn(&P) -> &F,
) -> Result<()>
where
    P: ConcurrentPlugin,
    F: Follows,
    T: Copy + Debug + From<Topic>,
{
    let on = load.on::<PlayerMove>();
    let on = on.priority(Priority::LOW).ignore_cancelled();
    let subscription = on.handle(move |plugin, ctx, event| {
        let (from, to) = (Place::of(&event.from()), Place::of(&event.to()));
        if from != to {
            let step = Step::new(from, to, Way::Walk);
            if !may(follows(plugin), ctx, event.player().to_u128(), &step) {
                event.cancel();
            }
        }
        Ok(())
    })?;
    wake.add(Topic::Step.into(), subscription);

    let subscription = load
        .on::<PlayersMoved>()
        .handle(move |plugin, ctx, event| {
            let place = |pos| Place::at(event.world(), pos);
            for one in event.moves() {
                let (from, to) = (place(one.from), place(one.to));
                if from != to {
                    let step = Step::new(from, to, Way::Walk);
                    settle(follows(plugin), ctx, one.player.to_u128(), step);
                }
            }
            Ok(())
        })?;
    wake.add(Topic::Moved.into(), subscription);

    // Last of all, because others can still change where it leads. Also for those the plugin
    // starts itself, such as by a command.
    let on = load.on::<PlayerTeleport>();
    let on = on.priority(Priority::HIGHEST).ignore_cancelled().nested();
    let subscription = on.handle(move |plugin, ctx, event| {
        let (follows, player) = (follows(plugin), event.player().to_u128());
        let (from, to) = (Place::of(&event.from()), Place::of(&event.to()));
        let step = Step::new(from, to, Way::of(event.cause()));
        if from == to {
            return Ok(());
        }
        if may(follows, ctx, player, &step) {
            return settle_soon(follows, player, step.way);
        }
        if step.way == Way::Ride {
            // Whoever may not get off there gets off where they are. A seat is lower than the
            // ground the vehicle stands on.
            let mut seat = event.from();
            seat.pos.y = seat.pos.y.ceil();
            event.set_to(seat);
        } else {
            event.cancel();
        }
        Ok(())
    })?;
    wake.add(Topic::Teleport.into(), subscription);

    vehicles(load, wake, follows)?;

    let subscription = load
        .on::<PlayerChangeWorld>()
        .handle(move |plugin, _, event| {
            let way = Way::Teleport(Cause::Other);
            settle_soon(follows(plugin), event.player().to_u128(), way)
        })?;
    wake.add(Topic::Arrive.into(), subscription);
    let subscription = load.on::<PlayerRespawn>().handle(move |plugin, _, event| {
        settle_soon(follows(plugin), event.player().to_u128(), Way::Respawn)
    })?;
    wake.add(Topic::Arrive.into(), subscription);

    // A new game mode decides anew who flies. Also those the plugin sets, or the server warns that
    // it does not hear of them.
    let on = load.on::<PlayerGameModeChange>();
    let on = on.priority(Priority::MONITOR).ignore_cancelled().nested();
    let subscription = on.handle(move |plugin, _, event| {
        look_at(follows(plugin), event.player().to_u128());
        Ok(())
    })?;
    wake.add(Topic::Arrive.into(), subscription);
    // Last of all, because what others prevent does not count.
    let on = load.on::<EntityPotionEffect>();
    let on = on.priority(Priority::HIGHEST).ignore_cancelled().nested();
    let subscription = on.handle(move |plugin, ctx, event| {
        if !stage::hear_status(follows(plugin), ctx, event) {
            event.cancel();
        }
        Ok(())
    })?;
    wake.add(Topic::Status.into(), subscription);

    // These are rare and always heard, because notes from before a crash can wait for anybody.
    load.on::<PlayerJoin>().handle(move |plugin, _, event| {
        settle::look_at_soon(follows(plugin), event.player().to_u128())
    })?;
    load.on::<PlayerLeave>().handle(move |plugin, ctx, event| {
        settle::leave(follows(plugin), ctx, event.player().to_u128());
        Ok(())
    })?;
    load.on_custom(stage::EVENT)?
        .handle(move |plugin, ctx, event| {
            if stage::hear(follows(plugin), ctx, event.data(), event.is_cancelled()) {
                event.cancel();
            }
            Ok(())
        })?;
    wake.rest(|_| false);
    Ok(())
}

/// Vehicles and beds, which take a player to where they are. Boats and minecarts tell of a step
/// only when it is done, so a refused one is undone.
fn vehicles<P, F, T>(
    load: &mut Load<P, Concurrent>,
    wake: &mut Wake<T>,
    follows: fn(&P) -> &F,
) -> Result<()>
where
    P: ConcurrentPlugin,
    F: Follows,
    T: Copy + Debug + From<Topic>,
{
    let on = load.on::<VehicleEnter>();
    let on = on.priority(Priority::LOW).ignore_cancelled();
    let subscription = on.handle(move |plugin, ctx, event| {
        let (follows, player) = (follows(plugin), event.passenger().to_u128());
        if !follows.kept().players.is_online(player) {
            return Ok(());
        }
        let from = Place::of(&ctx.entity(event.passenger()).location()?);
        let to = Place::of(&ctx.entity(event.vehicle()).location()?);
        if from == to || may(follows, ctx, player, &Step::new(from, to, Way::Ride)) {
            settle_soon(follows, player, Way::Ride)
        } else {
            event.cancel();
            Ok(())
        }
    })?;
    wake.add(Topic::Ride.into(), subscription);

    let on = load.on::<PlayerBedEnter>();
    let on = on.priority(Priority::LOW).ignore_cancelled();
    let subscription = on.handle(move |plugin, ctx, event| {
        let (follows, player) = (follows(plugin), event.player().to_u128());
        let from = Place::of(&ctx.entity(event.player()).location()?);
        let (world, bed) = (event.world(), event.pos());
        let block = BlockPos::new(bed.x, bed.y, bed.z);
        let step = Step::new(from, Place { world, block }, Way::Ride);
        if from == step.to || may(follows, ctx, player, &step) {
            settle_soon(follows, player, Way::Ride)
        } else {
            event.cancel();
            Ok(())
        }
    })?;
    wake.add(Topic::Ride.into(), subscription);

    let subscription = load.on::<VehicleMove>().handle(move |plugin, ctx, event| {
        let (from, to) = (Place::of(&event.from()), Place::of(&event.to()));
        if from == to {
            return Ok(());
        }
        let follows = follows(plugin);
        let step = Step::new(from, to, Way::Ride);
        let vehicle = ctx.entity(event.vehicle());
        let mut is_refused = false;
        for passenger in vehicle.passengers()? {
            let player = passenger.to_u128();
            if !follows.kept().players.is_online(player) {
                continue;
            }
            if may(follows, ctx, player, &step) {
                settle(follows, ctx, player, step);
                continue;
            }
            if !is_refused {
                is_refused = true;
                vehicle.set_velocity(Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                })?;
                vehicle.teleport(&event.from())?;
            }
            // Now that the vehicle is back, the player gets off outside.
            ctx.entity(passenger).dismount()?;
        }
        Ok(())
    })?;
    wake.add(Topic::Ride.into(), subscription);
    Ok(())
}

/// Whether the player may take this step. If not, they are told.
#[inline]
fn may<F: Follows>(follows: &F, ctx: &Ctx<'_>, player: u128, step: &Step) -> bool {
    match follows.enter(ctx, player, step) {
        Ok(()) => true,
        Err(why) => {
            refuse(follows, ctx, player, step, why);
            false
        }
    }
}

#[cold]
fn refuse<F: Follows>(follows: &F, ctx: &Ctx<'_>, player: u128, step: &Step, why: Why<F>) {
    let Some(online) = follows.kept().players.get(player) else {
        return;
    };
    if online.is_told(Instant::now(), why, |last| follows.tells(step, last)) {
        follows.tell(ctx, player, step, why);
    }
}

/// Reads the notes from before a crash, and looks at whoever is online already.
/// Belongs into `enable`, after [`Kept::enable`]. Touches files.
pub fn enable<F: Follows>(follows: &F) -> Result<()> {
    follows.walks().notes().read();
    for player in follows.kept().players.all() {
        settle::look_at_soon(follows, player)?;
    }
    Ok(())
}

/// Gives every player back what they had. Belongs into `disable`. Touches files.
pub fn disable<F: Follows>(follows: &F, ctx: &Ctx<'_>) {
    for player in follows.kept().players.all() {
        settle::give_back(follows, ctx, player);
    }
    let walks = follows.walks();
    walks.notes().write_all(walks.now());
}

/// Makes this the normal game mode of a player online: what they have, or what they get back
/// where a place has set another one, whichever plugin that place belongs to.
pub fn set_normal_mode<F: Follows>(follows: &F, ctx: &Ctx<'_>, player: u128, mode: GameMode) {
    if let Some(online) = follows.kept().players.get(player) {
        let stage = OnServer::new(follows, ctx, player);
        online.walk.effects.set_base(mode, &stage);
    }
}
