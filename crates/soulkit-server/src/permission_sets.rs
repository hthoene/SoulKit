//! One permission that brings a player many others.
//!
//! The server checks the permission of each command itself, so what a set brings has to be granted.
//! A player can hold several sets at once, and a permission plugin can give them in one world only:
//!
//! ```no_run
//! use soulkit_server::sdk::{self, prelude::*};
//! use soulkit_server::{PermissionSet, PermissionSets};
//!
//! const GUESTS: PermissionSet = PermissionSet {
//!     node: "warps.preset.guest",
//!     brings: &["warps.list", "warps.go"],
//! };
//!
//! struct Warps(PermissionSets);
//!
//! impl Plugin for Warps {
//!     fn load(load: &mut Load<Self>) -> Result<Self> {
//!         let sets = PermissionSets::new([GUESTS]);
//!         sets.load(load)?;
//!         Ok(Self(sets))
//!     }
//!
//!     fn enable(&mut self, _: &Ctx<'_>) -> Result<()> {
//!         self.0.look_at_all();
//!         Ok(())
//!     }
//!
//!     fn disable(&mut self, _: &Ctx<'_>) -> Result<()> {
//!         self.0.finish();
//!         Ok(())
//!     }
//! }
//!
//! sdk::export_plugin!(Warps);
//! # fn main() {}
//! ```
//!
//! The server answers from grants before it asks the permission plugin. So only what nobody has set
//! is granted, and asking again leaves out our own grant: it would hide a later denial.
//!
//! A set names no wildcards: the sandbox refuses to grant them. It does not know that a number in a
//! permission is a limit either; whoever asks for the number has to look there for the set.

use std::collections::{BTreeSet, HashMap};
use std::convert::Infallible;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use soulshale_plugin::abi::commands::permission_flag::WITHOUT_OWN_GRANTS;
use soulshale_plugin::event::{PermissionsChanged, PlayerChangeWorld, PlayerJoin, PlayerLeave};
use soulshale_plugin::prelude::*;
use soulshale_plugin::raw::commands::revoke;
use soulshale_plugin::slots::Permission;
use soulshale_plugin::{ErrorCode, Mode, grant_many, warn};

use crate::{Soon, Wait, trouble};

/// A tick, so that all changes of one are looked at once.
const TICK: Duration = Duration::from_millis(50);

/// A permission and what it brings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermissionSet {
    /// Whoever has it has all the others that nobody has denied them.
    pub node: &'static str,
    /// The others, in any order.
    pub brings: &'static [&'static str],
}

/// Keeps the sets of a plugin granted to whoever has their permission. Clones share it. Players
/// without any set cost one question when they come and when their permissions change.
#[derive(Clone)]
pub struct PermissionSets(Arc<Inner>);

struct Inner {
    sets: Vec<PermissionSet>,
    /// What cannot be had by a set.
    is_off: Box<dyn Fn(&str) -> bool + Send + Sync>,
    players: Mutex<Players>,
    /// In the background: each grant makes the server put together a tree of all commands.
    looking: Soon,
}

#[derive(Default)]
struct Players {
    waiting: BTreeSet<u128>,
    given: HashMap<u128, Given>,
}

/// What a player has been given last.
struct Given {
    /// `None` while it is being made, and once it is taken back.
    grant: Option<u64>,
    /// In alphabetical order, as the server names them too.
    nodes: Vec<&'static str>,
}

impl PermissionSets {
    /// These sets.
    pub fn new(sets: impl IntoIterator<Item = PermissionSet>) -> Self {
        Self::except(sets, |_| false)
    }

    /// The same without the permissions, of sets too, that the settings switch off. Call
    /// [`look_at_all`](Self::look_at_all) when they change.
    pub fn except(
        sets: impl IntoIterator<Item = PermissionSet>,
        is_off: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> Self {
        let wait = Wait {
            quiet: TICK,
            most: TICK,
        };
        Self(Arc::new_cyclic(|inner: &Weak<Inner>| {
            let inner = Weak::clone(inner);
            let look = move || {
                let more = inner.upgrade().is_some_and(|inner| inner.next());
                Ok::<_, Infallible>(more)
            };
            Inner {
                sets: sets.into_iter().collect(),
                is_off: Box::new(is_off),
                players: Mutex::default(),
                looking: Soon::pieces("The permissions of players", wait, look),
            }
        }))
    }

    /// Follows who comes and leaves and whose permissions change. Belongs into `load`.
    pub fn load<P: Send + 'static, M: Mode<P>>(&self, load: &mut Load<P, M>) -> Result<()> {
        let sets = self.clone();
        load.on::<PlayerJoin>().handle(move |_, _, event| {
            sets.look(event.player());
            Ok(())
        })?;
        let sets = self.clone();
        load.on::<PlayerLeave>().handle(move |_, _, event| {
            // The grant has ended with that.
            let player = event.player().to_u128();
            let mut players = sets.0.players();
            players.waiting.remove(&player);
            players.given.remove(&player);
            Ok(())
        })?;
        // Permission plugins can have other answers in each world. What the last one allowed must
        // not hold in the new one even for a tick.
        let sets = self.clone();
        load.on::<PlayerChangeWorld>().handle(move |_, _, event| {
            let taken = sets.0.take_back(event.player());
            sets.look(event.player());
            taken
        })?;
        let sets = self.clone();
        load.on::<PermissionsChanged>().handle(move |_, _, event| {
            if sets.0.concerns(event.player(), &event.nodes()) {
                sets.look(event.player());
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Looks soon at what everybody in the game may do. Belongs into `enable`, and behind a change
    /// of the settings.
    pub fn look_at_all(&self) {
        for player in Player::online().unwrap_or_default() {
            self.look(player.uuid());
        }
    }

    fn look(&self, player: Uuid) {
        self.0.players().waiting.insert(player.to_u128());
        self.0.looking.ask();
    }

    /// Ends the work. Belongs into `disable`; the server takes back the grants of a plugin that is
    /// switched off.
    pub fn finish(&self) {
        self.0.players().waiting.clear();
        self.0.looking.finish();
        *self.0.players() = Players::default();
    }
}

impl fmt::Debug for PermissionSets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PermissionSets").field(&self.0.sets).finish()
    }
}

impl Inner {
    fn players(&self) -> MutexGuard<'_, Players> {
        self.players.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a change of these permissions can change what a player has to be given. Our own
    /// grants are changes too: looking again after them would never end.
    fn concerns(&self, player: Uuid, nodes: &[&str]) -> bool {
        // Without names any may have changed.
        if nodes.is_empty() || self.sets.iter().any(|set| nodes.contains(&set.node)) {
            return true;
        }
        let brings = |node| self.sets.iter().any(|set| set.brings.contains(node));
        let players = self.players();
        let given = players.given.get(&player.to_u128());
        nodes.iter().any(brings) && given.is_none_or(|given| given.nodes != nodes)
    }

    /// Looks at the next player; whether more are waiting.
    fn next(&self) -> bool {
        let Some(player) = self.players().waiting.pop_first() else {
            return false;
        };
        if let Err(error) = self.look_at(Uuid::from_u128(player)) {
            trouble::note("giving a set of permissions", &error);
            let sets: Vec<_> = self.sets.iter().map(|set| set.node).collect();
            let sets = sets.join(", ");
            warn!("What {sets} can bring cannot be given to a player: {error}");
        }
        !self.players().waiting.is_empty()
    }

    fn look_at(&self, uuid: Uuid) -> Result<()> {
        let player = Player::new(uuid);
        let ask = |nodes: &[&str]| player.permission_states(nodes, WITHOUT_OWN_GRANTS);
        match missing(&self.sets, &self.is_off, ask) {
            Ok(nodes) => self.give(uuid, nodes),
            // Without an answer nothing of ours may hide a denial.
            Err(error) => self.take_back(uuid).and(Err(error)),
        }
    }

    fn take_back(&self, player: Uuid) -> Result<()> {
        let mut players = self.players();
        let given = players.given.get_mut(&player.to_u128());
        let grant = given.and_then(|given| given.grant.take());
        drop(players);
        end(grant)
    }

    /// Gives a player exactly these permissions; `None` without a set. They keep what they have at
    /// every moment.
    fn give(&self, player: Uuid, nodes: Option<Vec<&'static str>>) -> Result<()> {
        let id = player.to_u128();
        let mut players = self.players();
        let Some(nodes) = nodes else {
            let old = players.given.remove(&id);
            drop(players);
            return end(old.and_then(|old| old.grant));
        };
        if let Some(given) = players.given.get(&id)
            && given.nodes == nodes
            && (given.grant.is_some() || nodes.is_empty())
        {
            return Ok(());
        }
        // Remembered first: the event of the new grant comes before its number.
        let given = Given {
            grant: None,
            nodes: nodes.clone(),
        };
        let old = players.given.insert(id, given).and_then(|old| old.grant);
        drop(players);
        if nodes.is_empty() {
            return end(old);
        }
        let granted = grant_many(player, &nodes, true, 0);
        if let Ok(grant) = granted
            && let Some(given) = self.players().given.get_mut(&id)
        {
            given.grant = Some(grant);
        }
        end(old)?;
        match granted {
            // They have left.
            Err(error) if error.code() != ErrorCode::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

fn end(grant: Option<u64>) -> Result<()> {
    match grant.map(revoke) {
        // It has ended already, as when the player has left.
        Some(Err(error)) if error.code() != ErrorCode::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// What a player has to be given because of the sets they have, in alphabetical order; `None`
/// without any. `ask` tells what somebody has decided on purpose: whatever is denied or allowed
/// already is left as it is.
fn missing<E>(
    sets: &[PermissionSet],
    is_off: impl Fn(&str) -> bool,
    ask: impl Fn(&[&str]) -> Result<Vec<Permission>, E>,
) -> Result<Option<Vec<&'static str>>, E> {
    let on = sets.iter().filter(|set| !is_off(set.node));
    let on: Vec<_> = on.collect();
    let nodes: Vec<_> = on.iter().map(|set| set.node).collect();
    if nodes.is_empty() {
        return Ok(None);
    }
    let has = ask(&nodes)?;
    let held = on.iter().zip(has);
    let mut held = held
        .filter(|(_, state)| *state == Permission::Allow)
        .peekable();
    if held.peek().is_none() {
        return Ok(None);
    }
    let brought: BTreeSet<_> = held.flat_map(|(set, _)| set.brings).copied().collect();
    let brought: Vec<_> = brought.into_iter().filter(|node| !is_off(node)).collect();
    if brought.is_empty() {
        return Ok(Some(brought));
    }
    let states = ask(&brought)?;
    let unset = brought.into_iter().zip(states);
    let unset = unset.filter(|(_, state)| !matches!(state, Permission::Allow | Permission::Deny));
    Ok(Some(unset.map(|(node, _)| node).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETS: [PermissionSet; 2] = [
        PermissionSet {
            node: "p.basic",
            brings: &["p.use", "p.go", "p.flag"],
        },
        PermissionSet {
            node: "p.flags",
            brings: &["p.flag", "p.flag.fly"],
        },
    ];

    fn given(off: &[&str], set: &[(&str, Permission)]) -> Option<Vec<&'static str>> {
        let state = |node: &&str| {
            let found = set.iter().find(|(name, _)| name == node);
            found.map_or(Permission::Undefined, |(_, state)| *state)
        };
        let ask = |nodes: &[&str]| Ok::<_, ()>(nodes.iter().map(state).collect());
        missing(&SETS, |node| off.contains(&node), ask).unwrap()
    }

    #[test]
    fn a_player_gets_what_nobody_has_set() {
        use Permission::{Allow, Deny};
        let (basic, flags) = (("p.basic", Allow), ("p.flags", Allow));
        assert_eq!(given(&[], &[]), None);
        assert_eq!(given(&[], &[("p.basic", Deny), ("p.use", Allow)]), None);
        let both = ["p.flag", "p.flag.fly", "p.go", "p.use"];
        assert_eq!(given(&[], &[basic, flags]).unwrap(), both);
        assert_eq!(given(&[], &[flags]).unwrap(), both[..2]);

        // A wildcard gives most already.
        let set = [basic, ("p.use", Allow), ("p.go", Deny)];
        assert_eq!(given(&[], &set).unwrap(), ["p.flag"]);
        assert_eq!(given(&["p.use", "p.flags"], &set).unwrap(), ["p.flag"]);
        assert_eq!(given(&["p.basic"], &set), None);
    }

    #[test]
    fn without_an_answer_nothing_is_given() {
        let ask = |nodes: &[&str]| match nodes {
            ["p.basic", ..] => Ok(vec![Permission::Allow; nodes.len()]),
            _ => Err("the permission plugin fails"),
        };
        assert!(missing(&SETS, |_| false, ask).is_err());
    }
}
