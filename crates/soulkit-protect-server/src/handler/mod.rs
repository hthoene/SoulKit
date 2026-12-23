//! The events, one file per topic: event in, question to the plugin, prevented or not.
//!
//! All of them run early and skip what another plugin has prevented already, so that later ones,
//! such as loggers, see the outcome.

mod blocks;
mod items;
mod passing;
mod read;
mod things;
mod using;

use std::fmt::Debug;

use soulkit_protect::Action;
use soulkit_server::sdk::event::{EventKind, ResourcesReloaded};
use soulkit_server::sdk::{Concurrent, ConcurrentPlugin, Ctx, Load, Priority, Result};

use crate::{Protects, Wake, players};

/// What a handler is for. The plugin says which of them it needs at the moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    /// Players breaking blocks.
    Break,
    /// Players placing blocks.
    Place,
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
    /// Players and beings taking up items.
    PickUp,
    /// Players dropping items.
    Drop,
}

impl Topic {
    /// What its handlers ask for. If nothing has a say in any of these, they can rest. Of actions
    /// that carry something one example stands here.
    pub const fn actions(self) -> &'static [Action] {
        match self {
            Self::Break => &[Action::Break, Action::SplitChest],
            Self::Place => &[Action::Place, Action::JoinChest],
            Self::Bucket => &[Action::Break, Action::Place],
            Self::Fertilize => &[Action::Fertilize, Action::FertilizeGround],
            Self::Use => &[
                Action::Light,
                Action::LightTnt,
                Action::Rework,
                Action::ShearBlock,
                Action::Operate,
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
                Action::PlaceThing,
            ],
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
            Self::Thing => &[
                Action::PlaceThing,
                Action::PlaceVehicle,
                Action::BreakHanging,
            ],
        }
    }
}

/// Subscribes to everything that is asked for. Belongs into `load`. What can rest goes into
/// `wake` and rests until the plugin wakes it; who comes and goes is always heard.
pub fn register<P, T>(load: &mut Load<P, Concurrent>, wake: &mut Wake<T>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
    T: Copy + Debug + From<Topic>,
{
    players::register(load)?;
    load.on::<ResourcesReloaded>()
        .handle(|protects, _, _| protects.kept().reload())?;
    let mut handlers = Handlers { load, wake };
    blocks::register(&mut handlers)?;
    using::register(&mut handlers)?;
    things::register(&mut handlers)?;
    passing::register(&mut handlers)?;
    items::register(&mut handlers)?;
    wake.rest(|_| false);
    Ok(())
}

/// Where the topics register their handlers.
struct Handlers<'a, P, T> {
    load: &'a mut Load<P, Concurrent>,
    wake: &'a mut Wake<T>,
}

impl<P, T> Handlers<'_, P, T>
where
    P: Protects + ConcurrentPlugin,
    T: Copy + Debug + From<Topic>,
{
    fn add<E: EventKind>(
        &mut self,
        topic: Topic,
        handle: impl Fn(&P, &Ctx<'_>, &mut E::Event<'_>) + Send + Sync + 'static,
    ) -> Result<()> {
        let on = self.load.on::<E>();
        let on = on.priority(Priority::LOW).ignore_cancelled();
        let subscription = on.handle(move |protects, ctx, event| {
            handle(protects, ctx, event);
            Ok(())
        })?;
        self.wake.add(topic.into(), subscription);
        Ok(())
    }
}
