//! Versions of values, and who has changed them last.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sha2::{Digest as _, Sha256};
use soulkit::command::Sender;
use soulkit_api::{By, Version};
use soulshale_plugin::Uuid;
use soulshale_plugin::calls::Data;

/// The version of a value as other plugins get it; `None`: it is not there.
///
/// It is made of the content: the first 12 bytes of the SHA-256 of its CBOR, as hexadecimal digits. So
/// the value has to be written the same way each time, with lists in an order that does not depend on
/// how they came about.
///
/// ```
/// use soulkit_api::Version;
/// use soulkit_server::api::version;
/// use soulkit_server::sdk::calls::Data;
///
/// let deny = version(Some(&Data::from("deny")));
/// assert_eq!(deny, version(Some(&Data::from("deny"))));
/// assert_ne!(deny, version(Some(&Data::from("allow"))));
/// assert_eq!(version(None), Version::none());
/// ```
pub fn version(value: Option<&Data>) -> Version {
    let Some(value) = value else {
        return Version::none();
    };
    // Fails only for what lies so deep that no call could send it either.
    let sum = Sha256::digest(value.encode().unwrap_or_default());
    let mut first = [0; 12];
    for (to, from) in first.iter_mut().zip(sum) {
        *to = from;
    }
    Version::of_sum(first)
}

/// The sender of a command, as other plugins hear of them.
pub fn by(sender: Sender) -> By {
    match sender {
        Sender::Player(player) => By::player(Uuid::from_u128(player)),
        Sender::Console | Sender::Block(..) | Sender::Entity(_) => By::console(),
    }
}

/// So many changes are remembered.
const MOST: usize = 2048;

/// Who has changed what lately, for the `by` of a [conflict](soulkit_api::Conflict). Clones share it.
///
/// It rests until somebody asks for versions. That is early enough: whoever has seen a version only
/// wants to know what came after it.
///
/// ```
/// use soulkit_api::By;
/// use soulkit_server::api::Changers;
///
/// let changers = Changers::default();
/// changers.follow(); // when a call asks for versions, before the values are read
/// if changers.is_following() {
///     changers.note(&By::plugin("jobs"), vec![("lion", "name")]);
/// }
/// let last = changers.last(|&(animal, _)| animal == "lion");
/// assert_eq!(last, Some(By::plugin("jobs")));
/// ```
pub struct Changers<T>(Arc<Shared<T>>);

struct Shared<T> {
    is_following: AtomicBool,
    /// The latest at the end.
    changes: Mutex<VecDeque<(Arc<By>, T)>>,
}

impl<T> Clone for Changers<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Default for Changers<T> {
    fn default() -> Self {
        Self(Arc::new(Shared {
            is_following: AtomicBool::new(false),
            changes: Mutex::default(),
        }))
    }
}

impl<T> fmt::Debug for Changers<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let is_following = self.is_following();
        f.debug_tuple("Changers").field(&is_following).finish()
    }
}

impl<T> Changers<T> {
    /// Somebody wants to know from now on. Before the values are read whose versions they get.
    pub fn follow(&self) {
        // The order of this and of reading the state counts, on both sides.
        self.0.is_following.store(true, Ordering::SeqCst);
    }

    /// Whether changes are to be noted. After the state was changed.
    pub fn is_following(&self) -> bool {
        self.0.is_following.load(Ordering::SeqCst)
    }

    /// Notes one change of all this. If it is too much to remember, everything is forgotten: rather
    /// nobody is named than somebody wrong.
    pub fn note(&self, by: &By, what: Vec<T>) {
        let mut changes = self.changes();
        if what.len() > MOST {
            changes.clear();
            return;
        }
        let surplus = (changes.len() + what.len()).saturating_sub(MOST);
        changes.drain(..surplus);
        let by = Arc::new(by.clone());
        changes.extend(what.into_iter().map(|what| (Arc::clone(&by), what)));
    }

    /// Forgets everything, after a change nobody can say more about.
    pub fn forget(&self) {
        self.changes().clear();
    }

    /// Who has made the last change this holds for.
    pub fn last(&self, is_meant: impl Fn(&T) -> bool) -> Option<By> {
        let changes = self.changes();
        let last = changes.iter().rev().find(|(_, what)| is_meant(what));
        last.map(|(by, _)| (**by).clone())
    }

    fn changes(&self) -> MutexGuard<'_, VecDeque<(Arc<By>, T)>> {
        self.0
            .changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_stay_the_same_for_ever() {
        // Other plugins may keep them, so a new way to make them would be a breaking change.
        let version = version(Some(&Data::Null));
        assert_eq!(version.as_str(), "b0b2988b6bbe724bacda5e9e");
    }

    #[test]
    fn the_last_one_is_named_or_nobody() {
        let changers = Changers::default();
        assert!(!changers.is_following());
        changers.follow();
        changers.note(&By::plugin("a"), vec![1, 2]);
        changers.note(&By::console(), vec![2]);
        assert_eq!(changers.last(|what| *what == 1), Some(By::plugin("a")));
        assert_eq!(changers.last(|what| *what == 2), Some(By::console()));
        assert_eq!(changers.last(|what| *what == 3), None);
        changers.note(&By::file(), vec![7; MOST - 1]);
        assert_eq!(changers.last(|what| *what == 1), None);
        assert_eq!(changers.last(|what| *what == 2), Some(By::console()));
        changers.note(&By::file(), vec![7; MOST + 1]);
        assert_eq!(changers.last(|_| true), None);
    }
}
