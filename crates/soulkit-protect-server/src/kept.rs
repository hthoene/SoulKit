//! What is kept for a plugin between events.

use std::fmt;
use std::sync::Arc;

use soulkit_protect::catalog::{Life, Source};
use soulkit_protect::{Catalog, State, Subject};
use soulkit_server::sdk::abi::data::mob_category;
use soulkit_server::sdk::{
    Key, Player, Result, raw, registry_entries, scheduler, tag_entries, warn,
};

use crate::Protects;
use crate::players::Players;
use crate::recent::{Past, Recent};

/// What the handlers keep for a plugin: the players online and the catalog of blocks.
pub struct Kept<P: Protects> {
    /// Who is online.
    pub players: Arc<Players<P::Why, P::Own>>,
    catalog: Arc<State<Catalog>>,
    /// The last explosions. The damage of each comes only after it.
    pub(crate) blasts: Recent<Past, 64>,
    /// The end crystals hit last, with whoever is behind it. They explode only afterwards.
    pub(crate) crystals: Recent<(u128, Subject), 16>,
    /// The creepers lit last, with the player who did it. They explode only afterwards, and the
    /// server does not say then who it was.
    pub(crate) lit: Recent<(u128, u128), 32>,
}

impl<P: Protects> Default for Kept<P> {
    fn default() -> Self {
        Self {
            players: Arc::default(),
            catalog: Arc::new(State::new(Catalog::default())),
            blasts: Recent::default(),
            crystals: Recent::default(),
            lit: Recent::default(),
        }
    }
}

impl<P: Protects> Kept<P> {
    /// What is kept for a second set of rules of the same plugin, which [`Holds`](crate::Holds)
    /// both: the same players and catalog.
    #[must_use]
    pub fn beside<Q>(&self) -> Kept<Q>
    where
        Q: Protects<Why = P::Why, Own = P::Own>,
    {
        Kept {
            players: Arc::clone(&self.players),
            catalog: Arc::clone(&self.catalog),
            blasts: Recent::default(),
            crystals: Recent::default(),
            lit: Recent::default(),
        }
    }

    /// Reads the catalog and who is online already. Belongs into `enable`, before anything is
    /// protected.
    pub fn enable(&self) -> Result<()> {
        read_catalog(&self.catalog);
        for player in Player::online()? {
            // Whoever leaves in this moment has no name.
            if let Ok(name) = player.name() {
                self.players.join(player.uuid().to_u128(), &name);
            }
        }
        Ok(())
    }

    /// What is known about the blocks of this server.
    #[inline]
    pub fn catalog(&self) -> impl std::ops::Deref<Target = Arc<Catalog>> + use<P> {
        self.catalog.read()
    }

    /// Reads the catalog again in the background, because tags can have changed.
    pub(crate) fn reload(&self) -> Result<()> {
        let catalog = Arc::clone(&self.catalog);
        scheduler::run_async(move || read_catalog(&catalog))?;
        Ok(())
    }
}

/// The names, tags and numbers of this server, also for a plugin's own [`Catalog`] or lists.
#[derive(Clone, Copy, Debug)]
pub struct Server;

impl Source for Server {
    fn states(&self) -> impl Iterator<Item = String> {
        (0..).map_while(|state| raw::blocks::state_text(state).ok())
    }

    fn names(&self, registry: &str) -> Vec<String> {
        registry_entries(registry).unwrap_or_default()
    }

    fn tag(&self, registry: &str, tag: &str) -> Option<Vec<String>> {
        tag_entries(registry, tag).ok()
    }

    fn key(&self, name: &str) -> Option<u32> {
        Key::of(name).ok().map(Key::raw)
    }

    fn life(&self, being: &str) -> Life {
        let kind = Key::of(being).and_then(|being| raw::data::entity_type(being.raw()));
        match kind.map(|kind| kind.category) {
            Ok(mob_category::MONSTER | mob_category::AMBIENT) => Life::Monster,
            Ok(mob_category::MISC) | Err(_) => Life::Nothing,
            Ok(_) => Life::Creature,
        }
    }
}

/// Some milliseconds for the 38,000 states of the game.
fn read_catalog(catalog: &State<Catalog>) {
    let (new, unknown) = Catalog::new(&Server);
    if !unknown.is_empty() {
        let unknown = unknown.join(", ");
        warn!(
            "this server does not know these blocks, items, beings or tags, so nothing asks for them: {unknown}"
        );
    }
    let Ok(()) = catalog.change(&(), |_| Ok::<_, std::convert::Infallible>((new, ())));
}

impl<P: Protects> fmt::Debug for Kept<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Kept")
            .field("players", &self.players.count())
            .finish_non_exhaustive()
    }
}
