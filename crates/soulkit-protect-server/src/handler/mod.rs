//! The events, one file per topic: event in, question to the plugin, prevented or not.
//!
//! All of them run early and skip what another plugin has prevented already, so that later ones,
//! such as loggers, see the outcome.

mod blocks;

use soulkit_server::sdk::{Concurrent, ConcurrentPlugin, Load, Result};

use crate::Protects;

/// Subscribes to everything that is asked for. Belongs into `load`.
pub fn register<P: Protects + ConcurrentPlugin>(load: &mut Load<P, Concurrent>) -> Result<()> {
    blocks::register(load)
}
