//! What has just happened, for the events that follow from it.

use std::fmt;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use soulkit::pos::BlockPos;
use soulkit_protect::{Blast, Subject};
use soulkit_server::sdk::WorldHandle;

/// The last `N` of something. It is asked for seldom, so a lock is enough.
pub(crate) struct Recent<T, const N: usize>(Mutex<Ring<T, N>>);

struct Ring<T, const N: usize> {
    /// Where the next one goes.
    next: usize,
    all: [Option<T>; N],
}

/// An explosion.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Past {
    pub world: WorldHandle,
    /// The being that has exploded; 0 for a block.
    pub source: u128,
    pub blast: Blast,
    pub center: BlockPos,
    /// Who is behind it.
    pub subject: Subject,
}

/// A player who may stab somebody or something.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stab {
    by: u128,
    victim: u128,
    at: Instant,
}

impl Stab {
    /// So long the answer counts. The damage comes within the same tick.
    const COUNTS: Duration = Duration::from_millis(50);

    pub(crate) const fn new(by: u128, victim: u128, at: Instant) -> Self {
        Self { by, victim, at }
    }
}

impl<const N: usize> Recent<Stab, N> {
    /// Whether this one has just been permitted, so that its damage needs no question.
    pub(crate) fn has(&self, by: u128, victim: u128, now: Instant) -> bool {
        let is_it = |stab: &Stab| {
            stab.by == by
                && stab.victim == victim
                && now.saturating_duration_since(stab.at) < Stab::COUNTS
        };
        self.find(is_it).is_some()
    }
}

impl<T: Copy, const N: usize> Default for Recent<T, N> {
    fn default() -> Self {
        let all = [None; N];
        Self(Mutex::new(Ring { next: 0, all }))
    }
}

impl<T: Copy, const N: usize> Recent<T, N> {
    pub(crate) fn push(&self, new: T) {
        let mut ring = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let next = ring.next % N;
        ring.all[next] = Some(new);
        ring.next = next + 1;
    }

    /// The newest one that fits.
    pub(crate) fn find(&self, fits: impl Fn(&T) -> bool) -> Option<T> {
        let ring = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (newer, older) = ring.all.split_at(ring.next.min(N));
        let mut all = newer.iter().rev().chain(older.iter().rev()).flatten();
        all.find(|one| fits(one)).copied()
    }
}

impl<T, const N: usize> fmt::Debug for Recent<T, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recent").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_is_found_first_and_the_oldest_forgotten() {
        let recent = Recent::<(u8, u8), 3>::default();
        let find = |key| recent.find(|one| one.0 == key).map(|one| one.1);
        assert_eq!(find(1), None);
        for one in [(1, 0), (1, 1), (2, 2)] {
            recent.push(one);
        }
        assert_eq!((find(1), find(2)), (Some(1), Some(2)));
        recent.push((3, 3));
        recent.push((3, 4));
        assert_eq!((find(1), find(2), find(3)), (None, Some(2), Some(4)));
    }
    #[test]
    fn a_permitted_stab_counts_for_its_damage_only() {
        let stabs = Recent::<Stab, 2>::default();
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        stabs.push(Stab::new(1, 2, start));
        assert!(stabs.has(1, 2, start) && stabs.has(1, 2, after(49)));
        assert!(!stabs.has(1, 3, start) && !stabs.has(2, 1, start));
        assert!(!stabs.has(1, 2, after(50)));
    }
}
