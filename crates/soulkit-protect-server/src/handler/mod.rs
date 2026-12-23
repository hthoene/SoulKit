//! The events, one file per topic: event in, question to the plugin, prevented or not.
//!
//! All of them run early and skip what another plugin has prevented already, so that later ones,
//! such as loggers, see the outcome.

mod blocks;
mod passing;
mod read;
mod things;
mod using;

use std::fmt::Debug;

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
    /// Beings that come out of spawn eggs.
    Hatch,
    /// Players who crack ice, or go out in snow or water when they burn.
    Pass,
    /// Players placing things such as armour stands, and breaking frames and paintings.
    Thing,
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
