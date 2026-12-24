//! A state that many threads read without a lock while it is replaced as a whole.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use arc_swap::{ArcSwap, Guard};

/// What counts right now: one unchangeable `T`, which a change replaces by another one.
///
/// Reading takes no lock and writes nothing that other threads read. Whoever reads keeps the same
/// `T` until the end, whatever changes meanwhile.
///
/// ```
/// use soulkit_protect::State;
///
/// let state = State::new(vec![1]);
/// let before = state.get();
/// let count = state.change(&(), |now| {
///     let mut next = now.clone();
///     next.push(2);
///     Ok::<_, ()>((next, now.len() + 1))
/// });
/// assert_eq!(count, Ok(2));
/// assert_eq!((before.len(), state.read().len()), (1, 2));
/// ```
pub struct State<T> {
    now: ArcSwap<T>,
    newest: Mutex<Newest<T>>,
}

/// What the changes so far lead to; for a moment ahead of what is read.
struct Newest<T> {
    state: Arc<T>,
    /// Whether a thread is about to put it into force.
    is_followed: bool,
}

/// What has to happen around a change, such as waking and resting handlers. Runs without a lock,
/// so it may call the server, on one thread at a time.
pub trait Follow<T> {
    /// Before `next` counts, while the old state still does: gets ready what `next` needs in
    /// addition.
    fn before(&self, next: &T);
    /// When `now` counts: ends what it does not need.
    fn after(&self, now: &T);
}

impl<T> Follow<T> for () {
    fn before(&self, _: &T) {}
    fn after(&self, _: &T) {}
}

impl<T> State<T> {
    /// A state that begins with this.
    pub fn new(first: T) -> Self {
        let first = Arc::new(first);
        Self {
            now: ArcSwap::new(Arc::clone(&first)),
            newest: Mutex::new(Newest {
                state: first,
                is_followed: false,
            }),
        }
    }

    /// The state for one question. To be let go soon: a thread that holds many of them at once
    /// makes reading slower. Whoever keeps it longer takes [`Self::get`].
    #[inline]
    pub fn read(&self) -> Guard<Arc<T>> {
        self.now.load()
    }

    /// The state to keep.
    pub fn get(&self) -> Arc<T> {
        self.now.load_full()
    }

    /// Replaces the state by what `edit` makes of the newest one, which holds all changes before.
    /// An error changes nothing. `edit` runs under the lock of the writers and must neither
    /// change the state itself nor call the server.
    ///
    /// The new state counts when this returns, except while another thread is putting a change
    /// into force: then that thread takes this one along.
    pub fn change<R, E>(
        &self,
        follow: &impl Follow<T>,
        edit: impl FnOnce(&T) -> Result<(T, R), E>,
    ) -> Result<R, E> {
        let (mut next, result) = {
            let mut newest = self.newest();
            let (next, result) = edit(&newest.state)?;
            newest.state = Arc::new(next);
            if newest.is_followed {
                return Ok(result);
            }
            newest.is_followed = true;
            (Arc::clone(&newest.state), result)
        };
        let release = Release(self);
        loop {
            follow.before(&next);
            self.now.store(Arc::clone(&next));
            follow.after(&next);
            let mut newest = self.newest();
            if Arc::ptr_eq(&newest.state, &next) {
                newest.is_followed = false;
                drop(newest);
                std::mem::forget(release);
                return Ok(result);
            }
            next = Arc::clone(&newest.state);
        }
    }

    /// Every step under the lock leaves a whole state, so one that failed does no harm.
    fn newest(&self) -> MutexGuard<'_, Newest<T>> {
        self.newest.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Lets the next change through although following this one panicked.
struct Release<'a, T>(&'a State<T>);

impl<T> Drop for Release<'_, T> {
    fn drop(&mut self) {
        self.0.newest().is_followed = false;
    }
}

impl<T: fmt::Debug> fmt::Debug for State<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("State").field(&*self.read()).finish()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use super::*;

    fn add(state: &State<u32>, follow: &impl Follow<u32>, more: u32) {
        let done = state.change(follow, |now| Ok::<_, ()>((now + more, ())));
        assert_eq!(done, Ok(()));
    }

    #[test]
    fn no_change_is_lost_between_threads() {
        let state = State::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| (0..500).for_each(|_| add(&state, &(), 1)));
            }
        });
        assert_eq!(*state.get(), 4000);
    }

    #[test]
    fn an_error_changes_nothing() {
        let state = State::new(1);
        let failed = state.change(&(), |_| Err::<(u32, ()), _>("no"));
        assert_eq!((failed, *state.get()), (Err("no"), 1));
    }

    /// Writes down what it saw, and makes one more change from within.
    struct Notes<'a>(&'a State<u32>, RefCell<Vec<(&'static str, u32, u32)>>);

    impl Follow<u32> for Notes<'_> {
        fn before(&self, next: &u32) {
            self.1.borrow_mut().push(("before", **self.0.read(), *next));
            if *next == 1 {
                add(self.0, &(), 10);
            }
        }

        fn after(&self, now: &u32) {
            self.1.borrow_mut().push(("after", **self.0.read(), *now));
        }
    }

    #[test]
    fn what_follows_a_change_runs_around_it_and_takes_later_ones_along() {
        let state = State::new(0);
        let notes = Notes(&state, RefCell::default());
        add(&state, &notes, 1);
        assert_eq!(
            notes.1.into_inner(),
            [
                ("before", 0, 1),
                ("after", 1, 1),
                ("before", 1, 11),
                ("after", 11, 11)
            ]
        );
    }

    struct Fails;

    impl Follow<u32> for Fails {
        fn before(&self, _: &u32) {
            panic!("on purpose");
        }
        fn after(&self, _: &u32) {}
    }

    #[test]
    fn a_failure_does_not_stop_later_changes() {
        let state = State::new(0);
        assert!(catch_unwind(AssertUnwindSafe(|| add(&state, &Fails, 1))).is_err());
        assert_eq!(*state.get(), 0);
        add(&state, &(), 1);
        assert_eq!(*state.get(), 2);
    }
}
