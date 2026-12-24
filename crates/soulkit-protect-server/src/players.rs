//! Who is online, and what is remembered of them meanwhile.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use soulkit_protect::State;
use soulkit_server::sdk::event::{PlayerJoin, PlayerLeave};
use soulkit_server::sdk::{Concurrent, ConcurrentPlugin, Load, Priority, Result};

use crate::movement::Walk;
use crate::{Protects, Told};

/// The players online. `W` is why something is refused, `O` what the plugin itself remembers of
/// each.
///
/// Looking somebody up takes no lock and works from every thread; coming and going copies the
/// list, which is short and changes seldom.
#[derive(Debug)]
pub struct Players<W, O> {
    online: State<HashMap<u128, Arc<Online<W, O>>>>,
}

/// A player as long as they are online.
#[derive(Debug)]
pub struct Online<W, O> {
    name: Box<str>,
    /// What the plugin itself remembers.
    pub own: O,
    /// What they were told last. Only the world they are in comes here.
    last: Mutex<Option<(W, Instant)>>,
    /// Where they are, and what holds for them there.
    pub(crate) walk: Walk,
}

impl<W, O> Default for Players<W, O> {
    fn default() -> Self {
        Self {
            online: State::new(HashMap::new()),
        }
    }
}

impl<W, O> Players<W, O> {
    /// The player with this UUID; `None` if they are not online.
    #[inline]
    pub fn get(&self, player: u128) -> Option<Arc<Online<W, O>>> {
        self.online.read().get(&player).cloned()
    }

    /// Whether the player with this UUID is online.
    #[inline]
    pub fn is_online(&self, player: u128) -> bool {
        self.online.read().contains_key(&player)
    }

    /// How many are online.
    pub fn count(&self) -> usize {
        self.online.read().len()
    }

    /// Everybody who is online.
    pub fn all(&self) -> Vec<u128> {
        self.online.read().keys().copied().collect()
    }

    fn change(&self, edit: impl FnOnce(&mut HashMap<u128, Arc<Online<W, O>>>)) {
        let Ok(()) = self.online.change(&(), |online| {
            let mut online = online.clone();
            edit(&mut online);
            Ok::<_, Infallible>((online, ()))
        });
    }

    pub(crate) fn join(&self, player: u128, name: &str)
    where
        O: Default,
    {
        let new = Arc::new(Online {
            name: name.into(),
            own: O::default(),
            last: Mutex::new(None),
            walk: Walk::default(),
        });
        self.change(|online| {
            online.insert(player, new);
        });
    }

    pub(crate) fn leave(&self, player: u128) {
        self.change(|online| {
            online.remove(&player);
        });
    }
}

impl<W: Copy, O> Online<W, O> {
    /// The player's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The next refusal is told, however short ago the last one was.
    pub fn forget_told(&self) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Whether they are to be told this now, as `tells` decides from what they were told last. If
    /// so, it is remembered.
    pub fn is_told(
        &self,
        now: Instant,
        why: W,
        tells: impl FnOnce(Option<Told<W>>) -> bool,
    ) -> bool {
        let last = || self.last.lock().unwrap_or_else(PoisonError::into_inner);
        // Copied, so that nothing is locked while the plugin decides.
        let before = *last();
        let before = before.map(|(why, at)| Told {
            why,
            ago: now.saturating_duration_since(at),
        });
        let is_told = tells(before);
        if is_told {
            *last() = Some((why, now));
        }
        is_told
    }
}

/// Always awake, because it happens seldom.
pub(crate) fn register<P>(load: &mut Load<P, Concurrent>) -> Result<()>
where
    P: Protects + ConcurrentPlugin,
{
    load.on::<PlayerJoin>()
        .priority(Priority::LOWEST)
        .handle(|protects, _, event| {
            let players = &protects.kept().players;
            players.join(event.player().to_u128(), event.name());
            Ok(())
        })?;
    load.on::<PlayerLeave>()
        .priority(Priority::MONITOR)
        .handle(|protects, _, event| {
            protects.kept().players.leave(event.player().to_u128());
            Ok(())
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_come_and_go() {
        let players = Players::<(), u8>::default();
        players.join(1, "Anna");
        players.join(2, "Ben");
        let anna = players.get(1).unwrap();
        assert_eq!((anna.name(), anna.own, players.count()), ("Anna", 0, 2));
        players.leave(1);
        assert!(!players.is_online(1) && players.is_online(2));
        assert!(players.get(1).is_none());
    }
}
