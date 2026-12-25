//! Taking players somewhere without a tick that waits for a chunk: the chunks are requested, a
//! place is looked for in memory, and the player stays where they are and goes on playing until
//! they go over in one step.
//!
//! ```mermaid
//! flowchart LR
//!     still["stand still"] --> first["first"] --> chunks["chunks"] --> place["place"]
//!     place --> last["last"] --> step["step"] --> arrived["Arrived"]
//! ```
//!
//! A journey ends once, and [`Journey::then`] is told how: a second one of the same player
//! replaces the first, leaving and dying end it, and so does the time it may take. Standing still
//! and what [`Journey::first`] and [`Journey::last`] do are there only for those who ask for it.
//!
//! ```no_run
//! use std::time::Duration;
//!
//! use soulkit::command::Sender;
//! use soulkit::message::{Message, Tone};
//! use soulkit::place::{Footing, Search};
//! use soulkit_server::sdk::{self, prelude::*};
//! use soulkit_server::travel::{End, Goal, Journey, Place, Travel};
//! use soulkit_server::Texts;
//!
//! struct Homing(Travel);
//!
//! impl Plugin for Homing {
//!     fn load(load: &mut Load<Self>) -> Result<Self> {
//!         let travel = Travel::new();
//!         travel.load(load)?;
//!         load.on::<event::PlayerBedLeave>().handle(|homing, _, event| {
//!             let player = event.player().to_u128();
//!             let to = Goal {
//!                 world: "minecraft:overworld".into(),
//!                 place: Place::Spawn,
//!                 search: Search { across: 3, up_down: 3, footing: Footing::Safe },
//!             };
//!             let journey = Journey::new(player, to)
//!                 .stand_still(Duration::from_secs(3))
//!                 .then(move |end| {
//!                     let line = match end {
//!                         End::Arrived(_) => Message::new("homing.there"),
//!                         End::Moved => Message::new("homing.moved").tone(Tone::Error),
//!                         _ => return,
//!                     };
//!                     Texts::new("homing").send(Sender::Player(player), vec![line]);
//!                 });
//!             homing.0.go(journey);
//!             Ok(())
//!         })?;
//!         Ok(Self(travel))
//!     }
//! }
//!
//! sdk::export_plugin!(Homing);
//! # fn main() {}
//! ```

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::AtomicU8;
use std::sync::atomic::Ordering::{AcqRel, Acquire};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use soulkit::place::{Block, Footing, Ground, Search, Wish, find};
use soulkit::pos::{BlockPos, ChunkPos};
use soulshale_plugin::abi::blocks::heightmap;
use soulshale_plugin::event::{PlayerDeath, PlayerLeave};
use soulshale_plugin::{
    BlockState, ChunkHold, Ctx, Error, ErrorCode, Load, Location, Mode, Owner, Player, Priority,
    Result, Uuid, Vec3, World, raw, scheduler,
};

use crate::worlds;

/// How long a journey may take unless [`Journey::at_most`] says otherwise.
pub const PATIENCE: Duration = Duration::from_secs(20);

const TICK: Duration = Duration::from_millis(50);
/// Between two looks at somebody who has to stand still.
const LOOK: Duration = Duration::from_millis(250);
/// Blocks one can move without having moved.
const STILL: f64 = 0.3;
/// Until a player who was sent over has arrived, or somebody has refused it. The way to another
/// world can take some ticks.
const WAY: Duration = Duration::from_secs(5);
/// They may have fallen or gone a little further when they are seen there.
const NEAR: f64 = 2.0;
/// When a journey counts as slow, and between two calls about it. A line above the hotbar fades
/// a little later.
const SLOW: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(2)];

/// Where somebody goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    /// The world by its id or usual name. It has to be loaded once [`Journey::first`] is through.
    pub world: Arc<str>,
    /// Where in it.
    pub place: Place,
    /// Which places there will do.
    pub search: Search,
}

/// A place in a world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// Where one appears in it.
    Spawn,
    /// A place of its own.
    At {
        /// East and west.
        x: f64,
        /// The height; `None`: on top.
        y: Option<f64>,
        /// South and north.
        z: f64,
        /// The direction one looks, in degrees.
        yaw: f32,
        /// How far down one looks, in degrees.
        pitch: f32,
    },
}

/// How a journey ended.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum End {
    /// They are there.
    Arrived(Location),
    /// They had to stand still and did not.
    Moved,
    /// The world is not loaded.
    NoWorld,
    /// Nowhere around the goal can they arrive.
    NoPlace,
    /// It took longer than it may.
    TooLong,
    /// [`Go`] was dropped in [`Journey::first`] or [`Journey::last`].
    Stopped,
    /// They were sent and did not arrive. The server does not say that a handler has refused it;
    /// whoever does tells the player why.
    Refused,
    /// Another journey of theirs has begun.
    Replaced,
    /// They have left or died.
    Gone,
    /// A call into the server failed.
    Failed(Error),
}

type Then = Box<dyn FnOnce(End) + Send>;
type Asked = Box<dyn FnOnce(Go) + Send>;
type Slow = Box<dyn Fn() + Send>;
type Over = Box<dyn FnOnce(&Location) -> Result<()> + Send>;

/// One player on the way somewhere.
#[must_use = "it begins with `Travel::go`"]
pub struct Journey {
    player: u128,
    to: Goal,
    still: Duration,
    at_most: Duration,
    facing: Option<f32>,
    slow: Option<Slow>,
    first: Option<Asked>,
    last: Option<Asked>,
    over: Option<Over>,
    then: Option<Then>,
}

impl Journey {
    /// Takes a player somewhere.
    pub fn new(player: u128, to: Goal) -> Self {
        Self {
            player,
            to,
            still: Duration::ZERO,
            at_most: PATIENCE,
            facing: None,
            slow: None,
            first: None,
            last: None,
            over: None,
            then: None,
        }
    }

    /// They have to stand still so long before it begins.
    pub const fn stand_still(mut self, time: Duration) -> Self {
        self.still = time;
        self
    }

    /// Gives up after so long; standing still does not count.
    pub const fn at_most(mut self, time: Duration) -> Self {
        self.at_most = time;
        self
    }

    /// They look straight ahead in this direction once they are there, in degrees, whatever the
    /// place says.
    pub const fn facing(mut self, yaw: f32) -> Self {
        self.facing = Some(yaw);
        self
    }

    /// Called after half a second and then every two while the player waits, such as for a line
    /// above the hotbar.
    pub fn slow(mut self, slow: impl Fn() + Send + 'static) -> Self {
        self.slow = Some(Box::new(slow));
        self
    }

    /// Goes on only after [`Go::on`], before the world is looked up: for one that has to be
    /// loaded first.
    pub fn first(mut self, first: impl FnOnce(Go) + Send + 'static) -> Self {
        self.first = Some(Box::new(first));
        self
    }

    /// The same once there is a place, right before the step: for a last look at whether they
    /// may, and for a price. The place is looked for once more afterwards.
    pub fn last(mut self, last: impl FnOnce(Go) + Send + 'static) -> Self {
        self.last = Some(Box::new(last));
        self
    }

    /// Sends them to the place itself, instead of [`Player::move_to`]: such as together with what
    /// they ride. Runs on the owner of the world they go to, and must not wait. The journey then
    /// waits for the arrival as always; an error ends it as [`End::Failed`].
    pub fn over(mut self, over: impl FnOnce(&Location) -> Result<()> + Send + 'static) -> Self {
        self.over = Some(Box::new(over));
        self
    }

    /// Called once when it is over, however it ends, from any thread and also within a tick. It
    /// is not when the plugin is switched off meanwhile.
    pub fn then(mut self, then: impl FnOnce(End) + Send + 'static) -> Self {
        self.then = Some(Box::new(then));
        self
    }
}

impl fmt::Debug for Journey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Journey")
            .field("player", &self.player)
            .field("to", &self.to)
            .finish_non_exhaustive()
    }
}

/// Lets a journey go on. Dropped, it ends the journey as [`End::Stopped`].
#[derive(Debug)]
#[must_use = "dropped, it ends the journey"]
pub struct Go {
    way: Option<Arc<Way>>,
    /// Where they go, once that has been found.
    to: Option<Target>,
    /// Whether whoever is asked has not answered yet.
    turn: Arc<Turn>,
}

/// Whether [`Go::on`] is called before the question returns. Then no other tick has to come.
#[derive(Debug, Default)]
struct Turn(AtomicU8);

impl Turn {
    const ASKING: u8 = 0;
    const AT_ONCE: u8 = 1;
    const LATER: u8 = 2;

    /// Notes that they go on. Answers whether whoever has asked still sees to it.
    fn go_on(&self) -> bool {
        let (asking, now) = (Self::ASKING, Self::AT_ONCE);
        let noted = self.0.compare_exchange(asking, now, AcqRel, Acquire);
        noted.is_ok()
    }

    /// The question has returned. Answers whether they go on already.
    fn is_over(&self) -> bool {
        self.0.swap(Self::LATER, AcqRel) == Self::AT_ONCE
    }
}

impl Go {
    /// Goes on, from any thread. Answers whether there is still something to go on with: if not,
    /// it has ended meanwhile, and [`Journey::then`] has been told.
    pub fn on(mut self) -> bool {
        let Some(way) = self.way.take() else {
            return false;
        };
        if !way.is_open() {
            return false;
        }
        if self.turn.go_on() {
            return true;
        }
        match self.to {
            None => way.request(),
            Some(to) => {
                let me = Arc::clone(&way);
                let owner = Owner::World(to.world.0);
                way.run(owner, Duration::ZERO, move |ctx| me.look(ctx, to));
            }
        }
        true
    }
}

impl Drop for Go {
    fn drop(&mut self) {
        if let Some(way) = self.way.take() {
            way.end(End::Stopped);
        }
    }
}

/// Everybody who is on the way. Clones share it.
#[derive(Clone, Debug, Default)]
pub struct Travel(Arc<Ways>);

impl Travel {
    /// Nobody is on the way.
    pub fn new() -> Self {
        Self::default()
    }

    /// Follows who leaves and who dies. Belongs into `load`.
    pub fn load<P: Send + 'static, M: Mode<P>>(&self, load: &mut Load<P, M>) -> Result<()> {
        let ways = Arc::clone(&self.0);
        load.on::<PlayerLeave>().handle(move |_, _, event| {
            ways.gone(event.player().to_u128());
            Ok(())
        })?;
        let ways = Arc::clone(&self.0);
        load.on::<PlayerDeath>()
            .priority(Priority::MONITOR)
            .ignore_cancelled()
            .handle(move |_, _, event| {
                ways.gone(event.player().to_u128());
                Ok(())
            })?;
        Ok(())
    }

    /// Begins a journey, from any thread. The one the player is on ends.
    pub fn go(&self, journey: Journey) {
        let still = journey.still;
        let way = self.0.begin(journey);
        if still.is_zero() {
            way.start();
        } else {
            way.stand_still(still);
        }
    }

    /// Ends the journey of a player as [`End::Stopped`], such as when its world is about to go. The
    /// chunks it holds are let go. Whoever has been sent over already arrives.
    pub fn stop(&self, player: u128) {
        let way = self.0.lock().get(&player).map(|(_, way)| Arc::clone(way));
        if let Some(way) = way {
            way.end_until(Step::Waiting, End::Stopped);
        }
    }

    /// Whether a player is about to be somewhere else. Whoever still has to stand still is not.
    pub fn is_on_the_way(&self, player: u128) -> bool {
        let ways = self.0.lock();
        ways.get(&player)
            .is_some_and(|(step, _)| *step > Step::Still)
    }
}

/// How far somebody is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Still,
    Waiting,
    /// Sent over; nothing but the arrival can be waited for.
    Over,
}

/// The latest journey of each player. Whoever takes one out ends it, so it ends once.
#[derive(Debug, Default)]
struct Ways(Mutex<HashMap<u128, (Step, Arc<Way>)>>);

impl Ways {
    fn lock(&self) -> MutexGuard<'_, HashMap<u128, (Step, Arc<Way>)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(self: &Arc<Self>, journey: Journey) -> Arc<Way> {
        let player = journey.player;
        let step = if journey.still.is_zero() {
            Step::Waiting
        } else {
            Step::Still
        };
        let way = Arc::new(Way {
            player,
            to: journey.to,
            at_most: journey.at_most,
            facing: journey.facing,
            ways: Arc::downgrade(self),
            open: Mutex::new(Some(Open {
                slow: journey.slow,
                first: journey.first,
                last: journey.last,
                over: journey.over,
                then: journey.then,
                chunks: Vec::new(),
                missing: 0,
            })),
        });
        let former = self.lock().insert(player, (step, Arc::clone(&way)));
        if let Some((_, former)) = former {
            former.close(End::Replaced);
        }
        way
    }

    fn gone(&self, player: u128) {
        let gone = self.lock().remove(&player);
        if let Some((_, way)) = gone {
            way.close(End::Gone);
        }
    }
}

/// A journey that has begun.
struct Way {
    player: u128,
    to: Goal,
    at_most: Duration,
    facing: Option<f32>,
    /// Not kept alive from here: a plugin that is switched off drops them, and nothing is told.
    ways: Weak<Ways>,
    /// `None` once it is over.
    open: Mutex<Option<Open>>,
}

/// What a journey has as long as it is not over.
struct Open {
    slow: Option<Slow>,
    first: Option<Asked>,
    last: Option<Asked>,
    over: Option<Over>,
    then: Option<Then>,
    /// They stay loaded until the player is there.
    chunks: Vec<ChunkHold>,
    missing: usize,
}

/// Where to look for a place.
#[derive(Clone, Copy, Debug)]
struct Target {
    world: World,
    /// The height counts only if `has_height`.
    at: Location,
    has_height: bool,
}

impl fmt::Debug for Way {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Way")
            .field("player", &self.player)
            .field("to", &self.to)
            .finish_non_exhaustive()
    }
}

impl Way {
    fn uuid(&self) -> Uuid {
        Uuid::from_u128(self.player)
    }

    /// Does something with what is open; `None` once it is over.
    fn with_open<T>(&self, f: impl FnOnce(&mut Open) -> T) -> Option<T> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.as_mut().map(f)
    }

    fn is_open(&self) -> bool {
        self.with_open(|_| ()).is_some()
    }

    /// Notes how far they are; `false` once it is over.
    fn is_now(&self, now: Step) -> bool {
        let Some(ways) = self.ways.upgrade() else {
            return false;
        };
        let mut ways = ways.lock();
        let mine = ways.get_mut(&self.player);
        let mine = mine.filter(|(_, way)| std::ptr::eq(&raw const **way, self));
        mine.map(|(step, _)| *step = now).is_some()
    }

    fn end(&self, end: End) {
        self.end_until(Step::Over, end);
    }

    /// Ends it if they are not farther than that.
    fn end_until(&self, last: Step, end: End) {
        let Some(ways) = self.ways.upgrade() else {
            return;
        };
        let mut lock = ways.lock();
        let mine = lock.get(&self.player);
        let is_mine =
            mine.is_some_and(|(step, way)| *step <= last && std::ptr::eq(&raw const **way, self));
        let mine = if is_mine {
            lock.remove(&self.player)
        } else {
            None
        };
        drop(lock);
        if mine.is_some() {
            self.close(end);
        }
    }

    /// Lets go of the chunks and tells how it ended. Only for whoever has taken it out.
    fn close(&self, end: End) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let was = open.take();
        drop(open);
        if let Some(then) = was.and_then(|was| was.then) {
            then(end);
        }
    }

    /// Runs the next part of it on an owner; it ends if that cannot be.
    fn run(&self, owner: Owner, after: Duration, next: impl FnOnce(&Ctx<'_>) + Send + 'static) {
        let task = scheduler::run_on(owner, ticks(after), move |ctx| {
            next(ctx);
            Ok(())
        });
        if let Err(error) = task {
            self.end(End::Failed(error));
        }
    }

    /// Ends it later if they are not farther than that by then.
    fn end_after(self: &Arc<Self>, wait: Duration, last: Step, end: End) {
        let me = Arc::downgrade(self);
        self.run(Owner::Global, wait, move |_| {
            if let Some(me) = me.upgrade() {
                me.end_until(last, end);
            }
        });
    }

    fn stand_still(self: Arc<Self>, time: Duration) {
        match Player::new(self.uuid()).position() {
            // If nobody can be looked at any more, no task says so.
            Ok(from) => {
                self.end_after(time + WAY, Step::Still, End::Gone);
                self.stay_at(from.pos, time);
            }
            Err(error) => self.end(End::Failed(error)),
        }
    }

    fn stay_at(self: Arc<Self>, from: Vec3, left: Duration) {
        if left.is_zero() {
            return self.start();
        }
        let wait = left.min(LOOK);
        let me = Arc::clone(&self);
        self.run(Owner::of_entity(self.uuid()), wait, move |ctx| {
            if !me.is_open() {
                return;
            }
            match ctx.entity(me.uuid()).location() {
                Ok(now) if is_within(now.pos, from, STILL) => {
                    me.stay_at(from, left.saturating_sub(wait));
                }
                Ok(_) => me.end(End::Moved),
                Err(error) => me.end(End::Failed(error)),
            }
        });
    }

    fn start(self: Arc<Self>) {
        if !self.is_now(Step::Waiting) {
            return;
        }
        self.end_after(self.at_most, Step::Waiting, End::TooLong);
        let asked = self.with_open(|open| (open.slow.take(), open.first.take()));
        let Some((slow, first)) = asked else {
            return;
        };
        if let Some(slow) = slow {
            self.remind(slow, SLOW[0]);
        }
        let Some(first) = first else {
            return self.request();
        };
        let turn = Arc::new(Turn::default());
        first(Go {
            way: Some(Arc::clone(&self)),
            to: None,
            turn: Arc::clone(&turn),
        });
        if turn.is_over() {
            self.request();
        }
    }

    fn remind(self: &Arc<Self>, slow: Slow, wait: Duration) {
        let me = Arc::downgrade(self);
        self.run(Owner::Global, wait, move |_| {
            if let Some(me) = me.upgrade()
                && me.is_open()
            {
                slow();
                me.remind(slow, SLOW[1]);
            }
        });
    }

    fn request(self: Arc<Self>) {
        let Some(world) = worlds::find(&self.to.world) else {
            return self.end(End::NoWorld);
        };
        match self.to.place {
            Place::Spawn => {
                let me = Arc::clone(&self);
                self.run(Owner::World(world.0), Duration::ZERO, move |ctx| match ctx
                    .world(world.0)
                    .spawn_point()
                {
                    Ok(at) => {
                        let to = Target {
                            world,
                            at,
                            has_height: true,
                        };
                        if me.is_there(ctx, &to) {
                            me.look(ctx, to);
                        } else {
                            me.load(to);
                        }
                    }
                    Err(error) => me.end(End::Failed(error)),
                });
            }
            Place::At {
                x,
                y,
                z,
                yaw,
                pitch,
            } => self.load(Target {
                world,
                at: Location {
                    world: world.0,
                    pos: Vec3 {
                        x,
                        y: y.unwrap_or_default(),
                        z,
                    },
                    yaw,
                    pitch,
                },
                has_height: y.is_some(),
            }),
        }
    }

    /// Whether all chunks around a place are loaded.
    fn is_there(&self, ctx: &Ctx<'_>, to: &Target) -> bool {
        let world = ctx.world(to.world.0);
        let chunks = chunks(worlds::block(to.at.pos), self.to.search.reach());
        let mut chunks = chunks.into_iter();
        chunks.all(|chunk| matches!(world.is_chunk_loaded(chunk.x, chunk.z), Ok(true)))
    }

    /// Keeps loaded chunks while somebody is asked.
    fn hold(&self, to: &Target) {
        if self.with_open(|open| open.chunks.is_empty()) != Some(true) {
            return;
        }
        for chunk in chunks(worlds::block(to.at.pos), self.to.search.reach()) {
            // Without a hold it stays for a moment as well, which is enough nearly always.
            let held = to.world.hold_chunk(chunk.x, chunk.z, true, |_| Ok(()));
            // Dropped outside the lock if it is over.
            let mut held = held.ok();
            self.with_open(|open| open.chunks.extend(held.take()));
        }
    }

    /// Requests the chunks around a place, and goes on when the last one is there.
    fn load(self: Arc<Self>, to: Target) {
        let chunks = chunks(worlds::block(to.at.pos), self.to.search.reach());
        if self.with_open(|open| open.missing = chunks.len()).is_none() {
            return;
        }
        for chunk in chunks {
            let there = |me: Arc<Self>| {
                move |ctx: &Ctx<'_>| {
                    let is_last = me.with_open(|open| {
                        open.missing -= 1;
                        open.missing == 0
                    });
                    if is_last == Some(true) {
                        me.look(ctx, to);
                    }
                    Ok(())
                }
            };
            let (x, z) = (chunk.x, chunk.z);
            let held = to.world.hold_chunk(x, z, true, there(Arc::clone(&self)));
            match held {
                // Dropped outside the lock if it is over.
                Ok(chunk) => {
                    let mut chunk = Some(chunk);
                    self.with_open(|open| open.chunks.extend(chunk.take()));
                }
                // Without a hold it stays for a moment as well, which is enough nearly always.
                Err(error) if error.code() == ErrorCode::Limit => {
                    let asked = to.world.request_chunk(x, z, true, there(Arc::clone(&self)));
                    if let Err(error) = asked {
                        return self.end(End::Failed(error));
                    }
                }
                Err(error) => return self.end(End::Failed(error)),
            }
        }
    }

    /// Looks for a place on the world's owner, and goes over unless somebody is asked before.
    fn look(self: Arc<Self>, ctx: &Ctx<'_>, to: Target) {
        let Some(last) = self.with_open(|open| open.last.take()) else {
            return;
        };
        let Some(mut place) = place(ctx, &to, self.to.search) else {
            return self.end(End::NoPlace);
        };
        if let Some(yaw) = self.facing {
            (place.yaw, place.pitch) = (yaw, 0.0);
        }
        match last {
            Some(last) => {
                let turn = Arc::new(Turn::default());
                last(Go {
                    way: Some(Arc::clone(&self)),
                    to: Some(to),
                    turn: Arc::clone(&turn),
                });
                if turn.is_over() {
                    // Whoever was asked may have changed the place, so this looks once more.
                    self.look(ctx, to);
                } else {
                    self.hold(&to);
                }
            }
            None => self.go_over(place),
        }
    }

    fn go_over(self: Arc<Self>, to: Location) {
        if !self.is_now(Step::Over) {
            return;
        }
        let over = self.with_open(|open| open.over.take()).flatten();
        let sent = match over {
            Some(over) => over(&to),
            None => Player::new(self.uuid()).move_to(&to),
        };
        if let Err(error) = sent {
            return self.end(End::Failed(error));
        }
        self.end_after(WAY, Step::Over, End::Refused);
        self.arrive(to);
    }

    /// Looks each tick whether they are there. The server tells nobody that they are, nor that a
    /// handler has refused it.
    fn arrive(self: Arc<Self>, to: Location) {
        let me = Arc::clone(&self);
        self.run(Owner::of_entity(self.uuid()), TICK, move |ctx| {
            if !me.is_open() {
                return;
            }
            match ctx.entity(me.uuid()).location() {
                Ok(now)
                    if World(now.world) == World(to.world) && is_within(now.pos, to.pos, NEAR) =>
                {
                    me.end(End::Arrived(to));
                }
                Ok(_) => me.arrive(to),
                Err(error) => me.end(End::Failed(error)),
            }
        });
    }
}

fn ticks(time: Duration) -> u64 {
    let ticks = time.as_millis().div_ceil(TICK.as_millis());
    u64::try_from(ticks).unwrap_or(u64::MAX)
}

fn is_within(a: Vec3, b: Vec3, most: f64) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < most;
    near(a.x, b.x) && near(a.y, b.y) && near(a.z, b.z)
}

/// The chunks that a search around a block looks at.
fn chunks(around: BlockPos, reach: i32) -> Vec<ChunkPos> {
    let span = |at: i32| (at.saturating_sub(reach) >> 4)..=(at.saturating_add(reach) >> 4);
    span(around.x)
        .flat_map(|x| span(around.z).map(move |z| ChunkPos::new(x, z)))
        .collect()
}

/// The place that is there now.
fn place(ctx: &Ctx<'_>, to: &Target, search: Search) -> Option<Location> {
    let wished = worlds::block(to.at.pos);
    let wish = Wish {
        x: wished.x,
        y: to.has_height.then_some(wished.y),
        z: wished.z,
    };
    let mut land = Land::new(ctx, to.world);
    if matches!(search.footing, Footing::AnyGround | Footing::Unchecked) {
        land.border = None;
    }
    let found = find(&land, wish, search)?;
    Some(Location {
        pos: exactly(to.at.pos, to.has_height, found),
        ..to.at
    })
}

/// As much of the wished place as is left: all of it, or its column, or the middle of a block.
fn exactly(wished: Vec3, has_height: bool, found: BlockPos) -> Vec3 {
    let block = worlds::block(wished);
    let is_column = (block.x, block.z) == (found.x, found.z);
    let middle = |at: i32| f64::from(at) + 0.5;
    Vec3 {
        x: if is_column { wished.x } else { middle(found.x) },
        y: if has_height && block == found {
            wished.y
        } else {
            found.y.into()
        },
        z: if is_column { wished.z } else { middle(found.z) },
    }
}

/// The blocks of a world as a [`Ground`], within its border. Only for the owner of that world, and
/// only what is loaded is there.
#[derive(Debug)]
pub struct Land<'a> {
    ctx: &'a Ctx<'a>,
    world: World,
    limits: Option<[i32; 2]>,
    /// The least and the greatest x and z within the border.
    border: Option<[[f64; 2]; 2]>,
    /// What states mean, because the same few come again and again.
    known: RefCell<HashMap<BlockState, Block>>,
}

impl<'a> Land<'a> {
    /// The blocks of this world.
    pub fn new(ctx: &'a Ctx<'a>, world: World) -> Self {
        let mut limits = None;
        // Without them there is no place.
        let _ = world.info(|about| {
            let height = i32::try_from(about.height).unwrap_or(i32::MAX);
            limits = Some([about.min_y, about.min_y.saturating_add(height - 1)]);
        });
        let border = ctx.world(world.0).border().ok().map(|border| {
            let half = border.diameter / 2.0;
            [border.center_x, border.center_z].map(|middle| [middle - half, middle + half])
        });
        Self {
            ctx,
            world,
            limits,
            border,
            known: RefCell::default(),
        }
    }
}

impl Ground for Land<'_> {
    fn limits(&self) -> Option<[i32; 2]> {
        self.limits
    }

    fn has_column(&self, x: i32, z: i32) -> bool {
        let is_in = |at: i32, [least, most]: [f64; 2]| {
            let at = f64::from(at);
            least <= at && at + 1.0 <= most
        };
        self.border
            .is_none_or(|[wide, long]| is_in(x, wide) && is_in(z, long))
            && self
                .ctx
                .world(self.world.0)
                .is_chunk_loaded(x >> 4, z >> 4)
                .unwrap_or(false)
    }

    fn top(&self, x: i32, z: i32) -> Option<i32> {
        let mut heights = [i32::MIN; 256];
        let which = heightmap::MOTION_BLOCKING;
        raw::blocks::heights(self.ctx, self.world.0, x >> 4, z >> 4, which, &mut heights).ok()?;
        let at = (z & 15) * 16 + (x & 15);
        heights.get(usize::try_from(at).ok()?).copied()
    }

    fn block(&self, at: BlockPos) -> Block {
        let at = worlds::sdk_block(at);
        let Ok(state) = self.ctx.world(self.world.0).block(at) else {
            // Above and below the world there is nothing.
            return Block::Open;
        };
        if let Some(block) = self.known.borrow().get(&state) {
            return *block;
        }
        let mut is_open = true;
        let shape = raw::blocks::state_shape(state.0, at, &mut |_| is_open = false);
        let text = state.text();
        let block = match (shape, text) {
            (Ok(()), Ok(text)) => meaning(&text, is_open),
            // Nobody knows what is there.
            _ => Block::Firm,
        };
        self.known.borrow_mut().insert(state, block);
        block
    }
}

/// What a state means, by its text and whether nothing in it stops a body.
fn meaning(state: &str, is_open: bool) -> Block {
    let (name, properties) = state.split_once('[').unwrap_or((state, ""));
    let hurts = match name.strip_prefix("minecraft:").unwrap_or(name) {
        "lava" | "fire" | "soul_fire" => return Block::Burning,
        "water" | "bubble_column" | "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass" => {
            return Block::Water;
        }
        "sweet_berry_bush" | "wither_rose" | "powder_snow" | "magma_block" | "cactus"
        | "lava_cauldron" => true,
        "campfire" | "soul_campfire" => properties.contains("lit=true"),
        _ => false,
    };
    match (is_open, hurts) {
        (true, true) => Block::Thorny,
        (true, false) if properties.contains("waterlogged=true") => Block::Water,
        (true, false) => Block::Open,
        (false, true) => Block::Hot,
        (false, false) => Block::Firm,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use super::*;

    fn goal() -> Goal {
        Goal {
            world: "w".into(),
            place: Place::Spawn,
            search: Search::EXACT,
        }
    }

    /// Begins a journey without a server, and hears how it ends.
    fn begin(ways: &Arc<Ways>, still: Duration) -> (Arc<Way>, Receiver<End>) {
        let (ended, ends) = channel();
        let journey = Journey::new(7, goal())
            .stand_still(still)
            .then(move |end| ended.send(end).unwrap());
        (ways.begin(journey), ends)
    }

    fn all(ends: &Receiver<End>) -> Vec<String> {
        ends.try_iter().map(|end| format!("{end:?}")).collect()
    }

    #[test]
    fn a_journey_ends_once() {
        let ways = Arc::new(Ways::default());
        let (first, first_ends) = begin(&ways, Duration::ZERO);
        let (second, second_ends) = begin(&ways, Duration::ZERO);
        assert_eq!(all(&first_ends), ["Replaced"]);
        // The one that was replaced has no say any more.
        first.end(End::NoPlace);
        assert!(!first.is_now(Step::Over) && !first.is_open());
        assert!(all(&first_ends).is_empty() && second.is_open());
        ways.gone(8);
        assert!(second.is_open());
        ways.gone(7);
        ways.gone(7);
        second.end(End::NoPlace);
        assert_eq!(all(&second_ends), ["Gone"]);
        assert!(ways.lock().is_empty());
    }

    #[test]
    fn a_journey_can_be_stopped_from_outside() {
        let travel = Travel::new();
        let (_, ends) = begin(&travel.0, Duration::ZERO);
        travel.stop(8);
        assert!(travel.is_on_the_way(7));
        travel.stop(7);
        travel.stop(7);
        assert_eq!(all(&ends), ["Stopped"]);
    }

    #[test]
    fn an_answer_at_once_needs_no_other_tick() {
        let ways = Arc::new(Ways::default());
        let ask = |way: &Arc<Way>| {
            let turn = Arc::new(Turn::default());
            let go = Go {
                way: Some(Arc::clone(way)),
                to: None,
                turn: Arc::clone(&turn),
            };
            (go, turn)
        };
        let (way, ends) = begin(&ways, Duration::ZERO);
        let (go, turn) = ask(&way);
        assert!(go.on() && turn.is_over() && way.is_open());
        let (go, turn) = ask(&way);
        drop(go);
        assert!(!turn.is_over());
        assert_eq!(all(&ends), ["Stopped"]);
        let (go, turn) = ask(&way);
        assert!(!go.on() && !turn.is_over());
    }

    #[test]
    fn whoever_was_sent_over_is_not_too_late() {
        let travel = Travel::new();
        let (way, ends) = begin(&travel.0, Duration::from_secs(1));
        assert!(!travel.is_on_the_way(7));
        assert!(way.is_now(Step::Waiting) && travel.is_on_the_way(7));
        way.end_until(Step::Still, End::Gone);
        assert!(way.is_now(Step::Over) && travel.is_on_the_way(7));
        way.end_until(Step::Waiting, End::TooLong);
        travel.stop(7);
        assert_eq!(all(&ends), [""; 0]);
        way.end_until(Step::Over, End::Refused);
        assert_eq!(all(&ends), ["Refused"]);
        assert!(!travel.is_on_the_way(7));
    }

    #[test]
    fn a_journey_that_is_not_let_go_on_ends() {
        let ways = Arc::new(Ways::default());
        let (way, ends) = begin(&ways, Duration::ZERO);
        let go = |way: &Arc<Way>| Go {
            way: Some(Arc::clone(way)),
            to: None,
            turn: Arc::default(),
        };
        let late = go(&way);
        drop(go(&way));
        assert_eq!(all(&ends), ["Stopped"]);
        assert!(!late.on());
        // Switched off, the plugin is told nothing.
        let (way, ends) = begin(&ways, Duration::ZERO);
        drop(ways);
        drop(go(&way));
        assert_eq!(all(&ends), [""; 0]);
    }

    #[test]
    fn as_much_of_the_wish_is_kept_as_can_be() {
        let wished = Vec3 {
            x: -1.2,
            y: 64.5,
            z: 3.1,
        };
        let at = |has_height, found| {
            let at = exactly(wished, has_height, found);
            [at.x, at.y, at.z]
        };
        assert_eq!(at(true, BlockPos::new(-2, 64, 3)), [-1.2, 64.5, 3.1]);
        assert_eq!(at(false, BlockPos::new(-2, 64, 3)), [-1.2, 64.0, 3.1]);
        assert_eq!(at(true, BlockPos::new(-2, 66, 3)), [-1.2, 66.0, 3.1]);
        assert_eq!(at(true, BlockPos::new(0, 64, 3)), [0.5, 64.0, 3.5]);
    }

    #[test]
    fn only_the_chunks_of_the_search_are_loaded() {
        let count = |x, reach| chunks(BlockPos::new(x, 64, 8), reach).len();
        assert_eq!([count(0, 0), count(8, 3), count(0, 3)], [1, 1, 2]);
        assert_eq!(chunks(BlockPos::new(-1, 64, 0), 0), [ChunkPos::new(-1, 0)]);
        assert_eq!(chunks(BlockPos::new(15, 64, 15), 16).len(), 9);
        assert!(chunks(BlockPos::new(i32::MAX, 0, i32::MIN), 16).len() <= 9);
    }

    #[test]
    fn states_mean_what_they_do_to_a_body() {
        for (state, is_open, block) in [
            ("minecraft:air", true, Block::Open),
            ("minecraft:fire_coral[waterlogged=false]", true, Block::Open),
            ("minecraft:oak_sign[waterlogged=true]", true, Block::Water),
            ("minecraft:oak_slab[waterlogged=true]", false, Block::Firm),
            ("minecraft:water[level=0]", true, Block::Water),
            ("minecraft:lava[level=0]", true, Block::Burning),
            ("minecraft:powder_snow", true, Block::Thorny),
            ("minecraft:magma_block", false, Block::Hot),
            ("minecraft:campfire[lit=true]", false, Block::Hot),
            ("minecraft:campfire[lit=false]", false, Block::Firm),
            ("zoo:cage", false, Block::Firm),
        ] {
            assert_eq!(meaning(state, is_open), block, "{state}");
        }
    }
}
