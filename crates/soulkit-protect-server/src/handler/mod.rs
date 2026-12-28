//! The events, one file per topic: event in, question to the plugin, prevented or not.
//!
//! All of them are taken in by [`Handlers`].

mod beings;
mod blocks;
mod dispensers;
mod explosions;
mod falling;
mod fighting;
mod growth;
mod hoppers;
mod hurting;
mod items;
mod nature;
mod passing;
mod pistons;
mod portals;
pub mod probe;
mod read;
mod sponges;
mod things;
mod using;

use std::fmt::Debug;

use soulkit_protect::{Action, Blast, Gate, Mob, Origin, Shot, Thing};
use soulkit_server::sdk::event::ResourcesReloaded;
use soulkit_server::sdk::{Concurrent, ConcurrentPlugin, Load, Result};

pub(crate) use blocks::of_halves;
pub use fighting::is_stab;
pub(crate) use read::state_at;

use crate::{Handlers, Holds, Protects, Wake, players};

/// What a handler is for. The plugin says which of them it needs at the moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    /// Players breaking blocks.
    Break,
    /// Players placing blocks.
    Place,
    /// Explosions, also of what nobody has lit.
    Explosion,
    /// Players, beings and things being hurt.
    Hurt,
    /// Shots that change a block or light TNT.
    Shoot,
    /// Beings that appear.
    Appear,
    /// Beings that change blocks.
    ChangeBlock,
    /// Empty boats and minecarts on the move.
    Roll,
    /// Players walking into boats and minecarts.
    Push,
    /// Portals that travellers make.
    Portal,
    /// Nether portals that fire makes.
    LightPortal,
    /// Players and beings in portals.
    EnterPortal,
    /// Players filling and emptying buckets.
    Bucket,
    /// Players using bone meal.
    Fertilize,
    /// Players clicking blocks and stepping on them.
    Use,
    /// Players clicking beings.
    UseBeing,
    /// Players taking the book of a lectern.
    TakeBook,
    /// Riders opening what their mount carries.
    OpenMount,
    /// Players copying a block with its contents in creative mode.
    Copy,
    /// Players changing what is in a frame.
    Frame,
    /// Beings that come out of spawn eggs aimed at water or lava.
    Hatch,
    /// Players who crack ice, or go out in snow or water when they burn.
    Pass,
    /// Players placing things such as armour stands, and breaking frames and paintings.
    Thing,
    /// Pistons moving and breaking blocks.
    Piston,
    /// Items going from one container to another, but not by copper golems or jukeboxes.
    MoveItem,
    /// Hoppers taking up items that lie around.
    TakeItem,
    /// Copper golems carrying items from one container to another.
    CarryItem,
    /// Jukeboxes swapping their disc with the chest above them.
    SwapDisc,
    /// Sponges soaking up water.
    SoakUp,
    /// Dispensers doing something with what is in front of them.
    Dispense,
    /// Falling blocks that land.
    Land,
    /// Fluids flowing, and dragon eggs jumping.
    Flow,
    /// Fires that begin.
    Ignite,
    /// Blocks burning away.
    Burn,
    /// Plants and stones growing.
    Grow,
    /// Blocks spreading to others.
    Spread,
    /// Blocks forming, such as snow, ice and stone.
    Form,
    /// Blocks melting and fading.
    Fade,
    /// Leaves decaying.
    Decay,
    /// Farmland getting wet.
    Moisten,
    /// Blocks beings leave behind where they walk.
    Trail,
    /// Trees growing and bone meal taking effect, block by block.
    Growth,
    /// Players and beings taking up items.
    PickUp,
    /// Players dropping items.
    Drop,
    /// Players fishing.
    Fish,
}

/// What handlers are registered for: [`Topic`], or a type of the plugin with topics of its own.
pub trait IsTopic: Copy + Debug + From<Topic> {}

impl<T: Copy + Debug + From<Topic>> IsTopic for T {}

impl Topic {
    /// What its handlers ask for. If nothing has a say in any of these, they can rest. Of actions
    /// that carry something one example stands here.
    pub const fn actions(self) -> &'static [Action] {
        match self {
            Self::Explosion => EXPLODE,
            Self::Hurt => HURT,
            Self::Shoot => &[
                Action::Shoot(Shot::Operates),
                Action::Shoot(Shot::Breaks),
                Action::Shoot(Shot::Lights),
                Action::TiltDripleaf,
                Action::LightTnt,
                Action::PressPlate,
                Action::CrossTripwire,
            ],
            Self::Appear => &[
                Action::Appear(Origin::Nature),
                Action::Appear(Origin::Spawner),
                Action::Appear(Origin::Egg),
                Action::Appear(Origin::Dispenser),
                Action::Appear(Origin::Breeding),
                Action::Appear(Origin::Plugin),
                Action::Appear(Origin::Tame),
            ],
            Self::ChangeBlock => CHANGE,
            Self::Roll => &[Action::RollVehicle],
            Self::Push => &[Action::PushVehicle],
            Self::Portal => &[Action::MakePortal],
            Self::LightPortal => &[Action::LightPortal],
            Self::EnterPortal => &[
                Action::EnterPortal(Gate::Nether),
                Action::EnterPortal(Gate::End),
                Action::EnterPortal(Gate::Gateway),
            ],
            Self::Break => &[Action::Break, Action::SplitChest],
            Self::Place => &[Action::Place, Action::JoinChest],
            Self::Bucket => &[Action::Break, Action::Place],
            Self::Fertilize => &[Action::Fertilize, Action::FertilizeGround],
            Self::Use => USE,
            Self::UseBeing => &[
                Action::UseBeing,
                Action::Trade,
                Action::LightCreeper,
                Action::GiveToAllay,
                Action::Mount,
                Action::OpenContainer,
                Action::OpenMinecart,
                Action::UseInteraction,
                Action::ChangeArmorStand,
                Action::UseKnot,
            ],
            Self::TakeBook => &[Action::TakeBook],
            Self::OpenMount => &[Action::OpenContainer],
            Self::Copy => &[Action::CopyBlock],
            Self::Frame => &[Action::TurnFrame, Action::ChangeFrame],
            Self::Hatch => &[Action::SpawnInFluid],
            Self::Pass => &[Action::PutOutSelf, Action::Trample],
            Self::PickUp => &[Action::PickUp],
            Self::Drop => &[Action::Drop],
            Self::Fish => &[Action::Fish],
            Self::Thing => &[
                Action::PlaceThing,
                Action::PlaceVehicle,
                Action::BreakHanging,
            ],
            Self::Piston => &[Action::PushBlock],
            Self::MoveItem => &[Action::MoveItem],
            Self::TakeItem => &[Action::TakeItem],
            Self::CarryItem => &[Action::CarryItem],
            Self::SwapDisc => &[Action::SwapDisc],
            Self::SoakUp => &[Action::SoakUp],
            Self::Dispense => &[
                Action::Place,
                Action::Break,
                Action::Light,
                Action::LightTnt,
                Action::Fertilize,
                Action::FertilizeGround,
                Action::BurstWind,
                Action::PlaceVehicle,
                Action::PlaceThing,
                Action::SpawnBeing,
                Action::UseBeing,
            ],
            Self::Land => &[Action::Land],
            Self::Flow => &[Action::FlowWater, Action::FlowLava, Action::JumpEgg],
            Self::Ignite => &[
                Action::Light,
                Action::LightByLava,
                Action::LightByLightning,
                Action::SpreadFire,
            ],
            Self::Burn => &[Action::Burn],
            Self::Grow => &[
                Action::GrowCrop,
                Action::GrowKelp,
                Action::GrowVine,
                Action::GrowRock,
            ],
            Self::Spread => &[
                Action::GrowCrop,
                Action::GrowKelp,
                Action::GrowVine,
                Action::GrowRock,
                Action::SpreadGrass,
                Action::SpreadMycelium,
                Action::SpreadMushroom,
                Action::SpreadSculk,
            ],
            Self::Form => &[
                Action::HardenLava,
                Action::HardenConcrete,
                Action::SettleSnow,
                Action::FreezeWater,
                Action::WeatherCopper,
            ],
            Self::Fade => &[
                Action::MeltSnow,
                Action::MeltIce,
                Action::MeltFrostedIce,
                Action::DryCoral,
                Action::DryFarmland,
            ],
            Self::Decay => &[Action::DecayLeaves],
            Self::Moisten => &[Action::MoistenFarmland],
            Self::Trail => &[Action::TrailSnow, Action::FreezeUnderfoot],
            Self::Growth => &[Action::GrowTree, Action::Fertilize, Action::FertilizeGround],
        }
    }
}

const USE: &[Action] = &[
    Action::Light,
    Action::LightTnt,
    Action::Rework,
    Action::ShearBlock,
    Action::Operate,
    Action::UseWorkstation,
    Action::OpenEnderChest,
    Action::OpenContainer,
    Action::UseAnvil,
    Action::AdjustBlock,
    Action::PutOutCandle,
    Action::LightCandle,
    Action::PutOutCampfire,
    Action::EditSign,
    Action::DyeSign,
    Action::PutBook,
    Action::FillCauldron,
    Action::EmptyCauldron,
    Action::FillComposter,
    Action::FillPortalFrame,
    Action::TurnStatue,
    Action::Sleep,
    Action::UseAnchor,
    Action::UseBlock,
    Action::PressPlate,
    Action::CrossTripwire,
    Action::SetOffSensor,
    Action::TiltDripleaf,
    Action::LightOre,
    Action::Trample,
    Action::SpawnBeing,
];

/// The damage of an explosion needs to know about the explosion, but not the other way round:
/// whoever protects beings from it has a say in the explosion as well.
const EXPLODE: &[Action] = &[
    Action::Explode(Blast::Creeper),
    Action::Explode(Blast::Tnt),
    Action::Explode(Blast::Fireball),
    Action::Explode(Blast::WitherSkull),
    Action::Explode(Blast::Wither),
    Action::Explode(Blast::Dragon),
    Action::Explode(Blast::Breeze),
    Action::Explode(Blast::WindCharge),
    Action::Explode(Blast::Gust),
    Action::Explode(Blast::Crystal),
    Action::Explode(Blast::Other),
];

const HURT: &[Action] = &[
    Action::HurtPlayer,
    Action::BlowUpPlayer,
    Action::PushWithMace,
    Action::HurtPlayerFrom,
    Action::HurtAnimal,
    Action::HurtTamed,
    Action::HurtVillager,
    Action::HurtMonster,
    Action::HurtArmorStand,
    Action::HurtCrystal,
    Action::HurtVehicle,
    Action::MobHurtsPlayer,
    Action::HurtByFirework,
    Action::SplashPotion,
    Action::BreakHanging,
    Action::DestroyThing(Thing::Frame),
    Action::DestroyThing(Thing::Painting),
    Action::DestroyThing(Thing::ArmorStand),
    Action::HurtByBlast(Blast::Creeper),
    Action::HurtByBlast(Blast::Tnt),
    Action::HurtByBlast(Blast::Fireball),
    Action::HurtByBlast(Blast::WitherSkull),
    Action::HurtByBlast(Blast::Wither),
    Action::HurtByBlast(Blast::Dragon),
    Action::HurtByBlast(Blast::Breeze),
    Action::HurtByBlast(Blast::WindCharge),
    Action::HurtByBlast(Blast::Gust),
    Action::HurtByBlast(Blast::Crystal),
    Action::HurtByBlast(Blast::Other),
    Action::PushByBlast(Blast::Creeper),
    Action::PushByBlast(Blast::Tnt),
    Action::PushByBlast(Blast::Fireball),
    Action::PushByBlast(Blast::WitherSkull),
    Action::PushByBlast(Blast::Wither),
    Action::PushByBlast(Blast::Dragon),
    Action::PushByBlast(Blast::Breeze),
    Action::PushByBlast(Blast::WindCharge),
    Action::PushByBlast(Blast::Gust),
    Action::PushByBlast(Blast::Crystal),
    Action::PushByBlast(Blast::Other),
];

const CHANGE: &[Action] = &[
    Action::MobBreaks(Mob::Enderman),
    Action::MobBreaks(Mob::Ravager),
    Action::MobBreaks(Mob::Wither),
    Action::MobBreaks(Mob::DoorBreaker),
    Action::MobBreaks(Mob::Other),
    Action::MobPlaces(Mob::Enderman),
    Action::MobPlaces(Mob::Other),
    Action::MobChanges(Mob::Other),
    Action::LeaveCobwebs,
    Action::Trample,
    Action::Shoot(Shot::Breaks),
];

/// Subscribes to everything that is asked for. Belongs into `load`. What can rest goes into
/// `wake` and rests until the plugin wakes it; who comes and goes is always heard.
pub fn register<P, T>(load: &mut Load<P, Concurrent>, wake: &mut Wake<T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: IsTopic,
{
    players::register(load)?;
    load.on::<ResourcesReloaded>()
        .handle(|protects, _, _| protects.kept().reload())?;
    add_all(&mut Handlers::new(load, wake))?;
    wake.rest(|_| false);
    Ok(())
}

/// All handlers that can rest. [`register`] takes them in; called with [`Handlers::listing`] it
/// says which there are.
pub fn add_all<P, T>(handlers: &mut Handlers<'_, P, T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: IsTopic,
{
    add_beside(handlers)
}

/// The same handlers for a second set of rules `P`, which the plugin `L` [`Holds`].
pub fn add_beside<P, T, L>(handlers: &mut Handlers<'_, P, T, L>) -> Result<()>
where
    P: Protects,
    T: IsTopic,
    L: Holds<P>,
{
    blocks::register(handlers)?;
    explosions::register(handlers)?;
    fighting::register(handlers)?;
    beings::register(handlers)?;
    portals::register(handlers)?;
    using::register(handlers)?;
    things::register(handlers)?;
    passing::register(handlers)?;
    pistons::register(handlers)?;
    hoppers::register(handlers)?;
    dispensers::register(handlers)?;
    falling::register(handlers)?;
    nature::register(handlers)?;
    sponges::register(handlers)?;
    growth::register(handlers)?;
    items::register(handlers)
}
