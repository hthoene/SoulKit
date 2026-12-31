//! Where handlers that can rest are registered, those shared with other plugins and a plugin's
//! own.

use std::any::type_name;
use std::fmt::Debug;
use std::marker::PhantomData;

use soulkit_server::sdk::event::EventKind;
use soulkit_server::sdk::{Concurrent, ConcurrentPlugin, Ctx, Load, Priority, Result};

use crate::Wake;

/// A plugin that holds the rules `P` its handlers ask. Every plugin holds itself.
///
/// A plugin with a second set of rules, which are asked after the first, implements it for them as
/// well. They are a [`Protects`](crate::Protects) of their own, with a
/// [`Kept::beside`](crate::Kept::beside) that of the plugin, and get handlers of their own with
/// [`Handlers::new`], [`Handlers::only`] and [`handler::add_beside`](crate::handler::add_beside).
/// Handlers run in the order they are registered in, and none asks about what an earlier one has
/// refused.
pub trait Holds<P>: ConcurrentPlugin {
    /// The rules; `None` as long as they are switched off. A resting handler is called all the same
    /// while another one of its event is awake, so this has to be cheap.
    fn rules(&self) -> Option<&P>;
}

impl<P: ConcurrentPlugin> Holds<P> for P {
    #[inline]
    fn rules(&self) -> Option<&P> {
        Some(self)
    }
}

/// Takes handlers together with what they are for: [`handler::Topic`](crate::handler::Topic), or
/// a type of the plugin with topics of its own. `P` are the rules they ask, `L` is the plugin that
/// [`Holds`] them.
///
/// All of them skip what another plugin has prevented already. They run early, so that later ones,
/// such as loggers, see the outcome; [`add_at`](Self::add_at) takes in those that have to wait.
///
/// **What the plugin does itself is not asked for, and so permitted:** a being it spawns, a menu it
/// opens, damage it does, also with a command of the game that it runs. That goes for everything
/// that happens before its command, handler or task returns, even if another plugin does it in
/// answer. What happens only afterwards is asked for like anything else: the explosion of TNT it has
/// spawned, and also a being that the server spawns only after the handler of an event, which comes
/// as [`Origin::Plugin`](soulkit_protect::Origin::Plugin). What other plugins do on their own is
/// always asked for. A plugin that wants its own rules to hold for what it does asks them itself,
/// such as with [`refuse::check`](crate::refuse::check).
#[derive(Debug)]
pub struct Handlers<'a, P, T, L = P> {
    to: To<'a, T, L>,
    is_wanted: fn(T) -> bool,
    asks: PhantomData<fn(&P)>,
}

#[derive(Debug)]
enum To<'a, T, L> {
    Server(&'a mut Load<L, Concurrent>, &'a mut Wake<T>),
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

impl<'a, P, T, L> Handlers<'a, P, T, L>
where
    P: 'static,
    T: Copy + Debug,
    L: Holds<P>,
{
    const fn to(to: To<'a, T, L>) -> Self {
        Self {
            to,
            is_wanted: |_| true,
            asks: PhantomData,
        }
    }

    /// They are subscribed at the server and go into `wake`.
    pub const fn new(load: &'a mut Load<L, Concurrent>, wake: &'a mut Wake<T>) -> Self {
        Self::to(To::Server(load, wake))
    }

    /// Leaves out the handlers for all other topics, for rules that never have a say in them.
    #[must_use]
    pub const fn only(mut self, is_wanted: fn(T) -> bool) -> Self {
        self.is_wanted = is_wanted;
        self
    }

    /// Nothing is subscribed, they only go into `list`. For tests that must not miss a handler.
    pub const fn listing(list: &'a mut Vec<Listed<T>>) -> Self {
        Self::to(To::List(list))
    }

    /// Takes in a handler. Several can have the same topic, and several the same event.
    pub fn add<E: EventKind>(
        &mut self,
        topic: impl Into<T>,
        handle: impl Fn(&P, &Ctx<'_>, &mut E::Event<'_>) + Send + Sync + 'static,
    ) -> Result<()> {
        self.add_at::<E>(Priority::LOW, topic, handle)
    }

    /// The same for a handler with another turn, such as one that passes on what a player says
    /// once plugins that mute players have been asked.
    pub fn add_at<E: EventKind>(
        &mut self,
        priority: i32,
        topic: impl Into<T>,
        handle: impl Fn(&P, &Ctx<'_>, &mut E::Event<'_>) + Send + Sync + 'static,
    ) -> Result<()> {
        let topic = topic.into();
        if !(self.is_wanted)(topic) {
            return Ok(());
        }
        match &mut self.to {
            To::Server(load, wake) => {
                let on = load.on::<E>();
                // Not `nested`: the plugin may hold a lock while it does something, and a sandbox
                // lets nobody in twice.
                let on = on.priority(priority).ignore_cancelled().skip_own();
                let subscription = on.handle(move |plugin, ctx, event| {
                    if let Some(rules) = plugin.rules() {
                        handle(rules, ctx, event);
                    }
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
