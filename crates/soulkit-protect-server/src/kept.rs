//! What is kept for a plugin between events.

use std::fmt;
use std::sync::Arc;

use soulkit_protect::{Catalog, State};
use soulkit_server::sdk::{Player, Result, raw, scheduler, warn};

use crate::Protects;
use crate::players::Players;

/// What the handlers keep for a plugin: the players online and the catalog of blocks.
pub struct Kept<P: Protects> {
    /// Who is online.
    pub players: Players<P::Why, P::Own>,
    catalog: Arc<State<Catalog>>,
}

impl<P: Protects> Default for Kept<P> {
    fn default() -> Self {
        Self {
            players: Players::default(),
            catalog: Arc::new(State::new(Catalog::default())),
        }
    }
}

impl<P: Protects> Kept<P> {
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

/// Some milliseconds for the 30,000 states of the game.
fn read_catalog(catalog: &State<Catalog>) {
    let states = (0..).map_while(|state| raw::blocks::state_text(state).ok());
    let tag = |tag: &str| {
        raw::strings(|entry| raw::data::tag_entries("minecraft:block", tag, entry)).ok()
    };
    let (new, unknown) = Catalog::new(states, tag);
    if !unknown.is_empty() {
        let unknown = unknown.join(", ");
        warn!(
            "this server does not know these blocks or tags, so nothing asks for them: {unknown}"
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
