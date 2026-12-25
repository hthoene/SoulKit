//! Which handlers rest. As long as all handlers of an event rest, the server does not even build
//! it, so what nobody needs costs nothing.
//!
//! The plugin says what is needed whenever that changes: it [wakes](Wake::wake) handlers before
//! what needs them counts, and puts the others to [rest](Wake::rest) only afterwards. So nothing
//! slips through in between. Only one thread at a time may do it, best where the plugin exchanges
//! its state.
//!
//! ```no_run
//! use std::sync::Mutex;
//!
//! use soulkit_server::Wake;
//! use soulkit_server::sdk::event::PlayerMove;
//! use soulkit_server::sdk::prelude::*;
//! use soulkit_server::sdk::{Concurrent, ConcurrentPlugin, export_plugin};
//!
//! /// What a handler is for.
//! #[derive(Clone, Copy, Debug, PartialEq)]
//! enum Topic {
//!     Traps,
//! }
//!
//! struct Zoo {
//!     wake: Wake<Topic>,
//!     traps: Mutex<Vec<u32>>,
//! }
//!
//! impl Zoo {
//!     fn set_traps(&self, traps: Vec<u32>) {
//!         let mut now = self.traps.lock().unwrap();
//!         let is_needed = |topic| topic == Topic::Traps && !traps.is_empty();
//!         self.wake.wake(is_needed);
//!         *now = traps.clone();
//!         self.wake.rest(is_needed);
//!     }
//! }
//!
//! impl ConcurrentPlugin for Zoo {
//!     fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
//!         let mut wake = Wake::default();
//!         let traps = load.on::<PlayerMove>().handle(|_, _, _| Ok(()))?;
//!         wake.add(Topic::Traps, traps);
//!         // Nothing is needed yet.
//!         wake.rest(|_| false);
//!         Ok(Self { wake, traps: Mutex::default() })
//!     }
//! }
//! # export_plugin!(concurrent Zoo);
//! # fn main() {}
//! ```

use std::fmt::Debug;
use std::sync::atomic::{AtomicBool, Ordering};

use soulshale_plugin::{Result, Subscription, debug, error};

use crate::trouble;

/// Handlers that can rest. `T` names what they are for, such as an enum of the plugin.
#[derive(Debug)]
pub struct Wake<T> {
    handlers: Vec<Handler<T>>,
}

#[derive(Debug)]
struct Handler<T> {
    topic: T,
    subscription: Subscription,
    is_awake: AtomicBool,
}

impl<T> Default for Wake<T> {
    fn default() -> Self {
        Self {
            handlers: Vec::new(),
        }
    }
}

impl<T: Copy + Debug> Wake<T> {
    /// Takes in a handler that has just been registered, and is thus awake. Several can have the
    /// same topic.
    pub fn add(&mut self, topic: T, subscription: Subscription) {
        self.handlers.push(Handler {
            topic,
            subscription,
            is_awake: AtomicBool::new(true),
        });
    }

    /// Wakes the handlers that are needed and rest.
    pub fn wake(&self, is_needed: impl Fn(T) -> bool) {
        let awake = self.switch(true, is_needed, Subscription::set_armed);
        if !awake.is_empty() {
            debug!("handlers that wake: {awake:?}");
        }
    }

    /// Puts those to rest that are awake and not needed.
    pub fn rest(&self, is_needed: impl Fn(T) -> bool) {
        let resting = self.switch(false, is_needed, Subscription::set_armed);
        if !resting.is_empty() {
            debug!("handlers that rest: {resting:?}");
        }
    }

    /// The topics of all handlers that are awake.
    pub fn awake(&self) -> impl Iterator<Item = T> {
        let awake = |handler: &&Handler<T>| handler.is_awake.load(Ordering::Relaxed);
        self.handlers.iter().filter(awake).map(|one| one.topic)
    }

    /// Switches all handlers that are needed on, or all others off. Answers what has changed.
    fn switch(
        &self,
        on: bool,
        is_needed: impl Fn(T) -> bool,
        arm: impl Fn(Subscription, bool) -> Result<()>,
    ) -> Vec<T> {
        let mut changed = Vec::new();
        for handler in &self.handlers {
            let is_awake = handler.is_awake.load(Ordering::Relaxed);
            if is_awake == on || is_needed(handler.topic) != on {
                continue;
            }
            match arm(handler.subscription, on) {
                Ok(()) => {
                    handler.is_awake.store(on, Ordering::Relaxed);
                    changed.push(handler.topic);
                }
                // It is tried again with the next change.
                Err(error) => {
                    let what = if on { "does not wake" } else { "does not rest" };
                    trouble::note("waking a handler", &error);
                    error!("the handler {:?} {what}: {error}", handler.topic);
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn only_what_changes_is_switched() {
        let mut wake = Wake::default();
        for topic in 1..=3 {
            wake.add(topic, Subscription(topic));
        }
        let calls = RefCell::new(Vec::new());
        let arm = |Subscription(number), on| {
            calls.borrow_mut().push((number, on));
            Ok(())
        };
        let done = || std::mem::take(&mut *calls.borrow_mut());
        wake.switch(false, |_| false, arm);
        assert_eq!(done(), [(1, false), (2, false), (3, false)]);
        assert_eq!(wake.awake().count(), 0);

        wake.switch(true, |topic| topic < 3, arm);
        assert_eq!(done(), [(1, true), (2, true)]);
        // Waking puts nothing to rest, and resting wakes nothing.
        wake.switch(true, |topic| topic > 1, arm);
        assert_eq!(done(), [(3, true)]);
        wake.switch(false, |topic| topic > 1, arm);
        assert_eq!(done(), [(1, false)]);
        assert_eq!(wake.awake().collect::<Vec<_>>(), [2, 3]);
    }
}
