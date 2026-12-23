//! The example of SoulKit: `/warp`, `/setwarp`, `/delwarp`, `/warps [reload]` and the group
//! `/editwarp [warp]` with `delay`, `favourite`, `give`, `invite` and `confirm`.
//!
//! A plugin has one type that says what its commands may use ([`Warps`]), one file per command
//! below `commands`, its data and settings in `state`, and this file, which connects them to the
//! server.

#![deny(unsafe_code)]

mod commands;
mod state;

use std::sync::Arc;

use soulkit::command::{App, Sender};
use soulkit::message::Message;
use soulkit_server::sdk::{self, data_dir, prelude::*};
use soulkit_server::{Act, Kit};

use crate::state::State;

/// What the library has to know about the plugin.
#[derive(Debug)]
pub struct Warps;

impl App for Warps {
    type Own = Arc<State>;
    type Effect = Act;
}

/// A command of this plugin.
pub type Command = soulkit::command::Command<Warps>;

struct WarpsPlugin {
    kit: Kit<Warps>,
    state: Arc<State>,
}

impl Plugin for WarpsPlugin {
    fn load(load: &mut Load<Self>) -> Result<Self> {
        let (state, problems) = State::open(&data_dir()?);
        let state = Arc::new(state);
        let own = Arc::clone(&state);
        let kit = Kit::new("warps", commands::ALL, move |_| Arc::clone(&own));
        kit.log(&problems);
        kit.load(load)?;
        state.travellers.load(load)?;
        let texts = Arc::clone(kit.texts());
        state.travellers.on_loaded(move |player, traveller| {
            if let Some(warp) = &traveller.favourite {
                let hello = Message::new("favourite.hello").arg(warp.as_str());
                texts.send(Sender::Player(player), vec![hello]);
            }
        });
        Ok(Self { kit, state })
    }

    fn enable(&mut self, _: &Ctx<'_>) -> Result<()> {
        self.kit.enable()?;
        self.state.travellers.enable()
    }

    fn disable(&mut self, _: &Ctx<'_>) -> Result<()> {
        self.state.saving.finish();
        self.state.travellers.finish();
        Ok(())
    }
}

sdk::export_plugin!(WarpsPlugin);
