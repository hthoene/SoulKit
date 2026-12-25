//! What is remembered of movement.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use soulkit_protect::effect::Effects;
use soulkit_server::sdk::scheduler::TaskId;
use soulkit_server::sdk::{ConcurrentPlugin, Load, Location, Result};

use super::notes::Notes;
use super::{Place, stage};

/// What [`Follows`](super::Follows) keeps for the whole server. Copies share it.
#[derive(Clone, Debug)]
pub struct Walks(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    /// Ticks count from here.
    started: Instant,
    /// The number of the event in which plugins talk to each other.
    event: u32,
    notes: Notes,
    is_followed: AtomicBool,
    /// Whether a look at everybody is about to happen.
    is_looking: AtomicBool,
}

/// What is remembered of a player as long as they are online.
#[derive(Debug, Default)]
pub(crate) struct Walk {
    /// Where they were last. Nobody knows as long as nobody follows them.
    at: Mutex<Option<Place>>,
    /// Where the lowest vehicle below them was last; old when they ride nothing.
    seat: Mutex<Option<Location>>,
    pub(crate) effects: Effects,
    /// Counts the seconds for healing, feeding and what the plugin does itself.
    clock: Mutex<Option<TaskId>>,
}

/// What is behind a lock is whole at any time.
pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Walks {
    /// Belongs into `load`. What players get back later is noted down in `folder`, a file for each
    /// player who has something else at the moment.
    pub fn new<P: ConcurrentPlugin>(
        load: &mut Load<P, soulkit_server::sdk::Concurrent>,
        folder: PathBuf,
    ) -> Result<Self> {
        Ok(Self(Arc::new(Shared {
            started: Instant::now(),
            event: load.event_kind(stage::EVENT)?,
            notes: Notes::new(folder),
            is_followed: AtomicBool::new(false),
            is_looking: AtomicBool::new(false),
        })))
    }

    /// The ticks since the start, as many as there should have been.
    pub(super) fn now(&self) -> u64 {
        u64::try_from(self.0.started.elapsed().as_millis() / 50).unwrap_or(u64::MAX)
    }

    pub(super) fn event(&self) -> u32 {
        self.0.event
    }

    pub(super) fn notes(&self) -> &Notes {
        &self.0.notes
    }

    pub(super) fn is_followed(&self) -> bool {
        self.0.is_followed.load(Ordering::Acquire)
    }

    pub(super) fn follow(&self, is_followed: bool) {
        self.0.is_followed.store(is_followed, Ordering::Release);
    }

    /// Whether a look at everybody has to be started: `false` if one is about to happen.
    pub(super) fn begin_look(&self) -> bool {
        !self.0.is_looking.swap(true, Ordering::AcqRel)
    }

    /// The look happens now, so a change from here on needs another one.
    pub(super) fn end_look(&self) {
        self.0.is_looking.store(false, Ordering::Release);
    }
}

impl Walk {
    /// Remembers where the player is and answers where they were.
    pub(super) fn reach(&self, at: Option<Place>) -> Option<Place> {
        std::mem::replace(&mut *lock(&self.at), at)
    }

    /// Where the player was seen last; `None` as long as nobody follows them.
    pub(super) fn place(&self) -> Option<Place> {
        *lock(&self.at)
    }

    /// Remembers where the vehicle of the player is.
    pub(super) fn sit(&self, at: Location) {
        *lock(&self.seat) = Some(at);
    }

    /// Where the vehicle of the player was last.
    pub(super) fn seat(&self) -> Option<Location> {
        *lock(&self.seat)
    }

    /// Whether a clock runs.
    pub(super) fn has_clock(&self) -> bool {
        lock(&self.clock).is_some()
    }

    /// Takes another clock, or none, and ends the one before.
    pub(super) fn set_clock(&self, clock: Option<TaskId>) {
        let before = std::mem::replace(&mut *lock(&self.clock), clock);
        if let Some(before) = before {
            // It can have ended with the player.
            let _ = before.cancel();
        }
    }
}
