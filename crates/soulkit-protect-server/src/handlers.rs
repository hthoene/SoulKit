//! Where handlers that can rest are registered, those shared with other plugins and a plugin's
//! own.

use std::any::type_name;
use std::fmt::Debug;

use soulkit_server::sdk::event::EventKind;
use soulkit_server::sdk::{Concurrent, ConcurrentPlugin, Ctx, Load, Priority, Result};

use crate::Wake;

/// Takes handlers together with what they are for: [`handler::Topic`](crate::handler::Topic), or
/// a type of the plugin with topics of its own.
///
/// All of them run early and skip what another plugin has prevented already, so that later ones,
/// such as loggers, see the outcome.
#[derive(Debug)]
pub struct Handlers<'a, P, T> {
    to: To<'a, P, T>,
}

#[derive(Debug)]
enum To<'a, P, T> {
    Server(&'a mut Load<P, Concurrent>, &'a mut Wake<T>),
    List(&'a mut Vec<Listed<T>>),
}

/// A handler as [`Handlers::listing`] tells it.
#[derive(Clone, Copy, Debug)]
pub struct Listed<T> {
    /// What it is for.
    pub topic: T,
    /// The number of the event's kind; all actions of `GameplayAction` have the same.
    pub kind: u32,
    /// The name of the event, such as `BlockBreak`.
    pub event: &'static str,
}

impl<'a, P, T> Handlers<'a, P, T>
where
    P: ConcurrentPlugin,
    T: Copy + Debug,
{
    /// They are subscribed at the server and go into `wake`.
    pub fn new(load: &'a mut Load<P, Concurrent>, wake: &'a mut Wake<T>) -> Self {
        Self {
            to: To::Server(load, wake),
        }
    }

    /// Nothing is subscribed, they only go into `list`. For tests that must not miss a handler.
    pub fn listing(list: &'a mut Vec<Listed<T>>) -> Self {
        Self { to: To::List(list) }
    }

    /// Takes in a handler. Several can have the same topic, and several the same event.
    pub fn add<E: EventKind>(
        &mut self,
        topic: impl Into<T>,
        handle: impl Fn(&P, &Ctx<'_>, &mut E::Event<'_>) + Send + Sync + 'static,
    ) -> Result<()> {
        let topic = topic.into();
        match &mut self.to {
            To::Server(load, wake) => {
                let on = load.on::<E>();
                let on = on.priority(Priority::LOW).ignore_cancelled();
                let subscription = on.handle(move |plugin, ctx, event| {
                    handle(plugin, ctx, event);
                    Ok(())
                })?;
                wake.add(topic, subscription);
            }
            To::List(list) => {
                let name = type_name::<E>();
                list.push(Listed {
                    topic,
                    kind: E::KIND,
                    event: name.rsplit("::").next().unwrap_or(name),
                });
            }
        }
        Ok(())
    }
}
