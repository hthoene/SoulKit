//! Events that are told in a task of their own.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use soulkit_api::{Event, Value};
use soulshale_plugin::{Ctx, Owner, Result, error, has_handlers, raw, scheduler};

use crate::trouble;

/// Tells an event for each value it is given, once and in this order, on the global owner. Clones
/// share it.
///
/// The server never tells a plugin what its own call has caused, because the call answers it. The end
/// of an order that is over before the call returns would get lost that way, so no end is told
/// within a call.
pub struct Tell<E: 'static>(Arc<Shared<E>>);

struct Shared<E: 'static> {
    event: Event<E>,
    /// The server's number for the event, if it is only told while somebody listens.
    kind: Option<u32>,
    queue: Mutex<Queue<E>>,
}

impl<E> Clone for Tell<E> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<E> fmt::Debug for Tell<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Tell").field(&self.0.event).finish()
    }
}

impl<E: Value + Send + 'static> Tell<E> {
    /// Tells this event.
    pub fn new(event: Event<E>) -> Self {
        Self::with(event, None)
    }

    /// Tells this event as long as somebody listens. What is added while nobody does is dropped at once,
    /// without a task. In `load`.
    pub fn while_heard(event: Event<E>) -> Result<Self> {
        let kind = raw::events::kind_of(event.name())?;
        Ok(Self::with(event, Some(kind)))
    }

    fn with(event: Event<E>, kind: Option<u32>) -> Self {
        let queue = Mutex::default();
        Self(Arc::new(Shared { event, kind, queue }))
    }

    /// Whether anybody would hear it. An event that is told in any case counts as heard.
    pub fn is_heard(&self) -> bool {
        self.0
            .kind
            .is_none_or(|kind| has_handlers(kind).unwrap_or(false))
    }

    /// Tells it a moment later. From any thread.
    pub fn add(&self, says: E) {
        if !self.is_heard() || !self.0.queue().add(says) {
            return;
        }
        let this = Arc::downgrade(&self.0);
        let task = scheduler::run_on(Owner::Global, 0, move |ctx| {
            if let Some(this) = this.upgrade() {
                this.tell(ctx);
            }
            Ok(())
        });
        if let Err(problem) = task {
            // The next one tries again, and `finish` tells it in any case.
            self.0.queue().has_task = false;
            let name = self.0.event.name();
            trouble::note("telling other plugins an event", &problem);
            error!("{name} is not told yet: {problem}");
        }
    }

    /// Tells at once whatever has not been told. For `disable`, when no task runs any more.
    pub fn finish(&self, ctx: &Ctx<'_>) {
        self.0.tell(ctx);
    }
}

impl<E: Value + 'static> Shared<E> {
    fn tell(&self, ctx: &Ctx<'_>) {
        // Without the lock: whoever hears it may give the next order.
        while let Some(says) = { self.queue().next() } {
            if let Err(problem) = self.event.publish(ctx, says) {
                trouble::note("telling other plugins an event", &problem);
                error!("other plugins do not hear {}: {problem}", self.event.name());
            }
        }
    }
}

impl<E> Shared<E> {
    fn queue(&self) -> MutexGuard<'_, Queue<E>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What has still to be told.
struct Queue<E> {
    untold: VecDeque<E>,
    /// Whether a task will tell it.
    has_task: bool,
}

impl<E> Default for Queue<E> {
    fn default() -> Self {
        Self {
            untold: VecDeque::new(),
            has_task: false,
        }
    }
}

impl<E> Queue<E> {
    /// Answers whether it needs a task.
    fn add(&mut self, says: E) -> bool {
        self.untold.push_back(says);
        !std::mem::replace(&mut self.has_task, true)
    }

    fn next(&mut self) -> Option<E> {
        let next = self.untold.pop_front();
        self.has_task &= next.is_some();
        next
    }
}

#[cfg(test)]
impl<E> Tell<E> {
    /// The next event, as the task would tell it.
    pub(super) fn next(&self) -> Option<E> {
        self.0.queue().next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_task_tells_all_in_their_order() {
        let mut queue = Queue::default();
        assert!(queue.add(1));
        assert!(!queue.add(2));
        assert_eq!(queue.next(), Some(1));
        // While it is being told, and before the task is over.
        assert!(!queue.add(3));
        assert_eq!(
            (queue.next(), queue.next(), queue.next()),
            (Some(2), Some(3), None)
        );
        assert!(queue.add(4));
    }
}
