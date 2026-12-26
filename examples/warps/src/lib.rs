//! The example of SoulKit: `/warp`, `/setwarp`, `/delwarp`, `/warps [reload]` and the group
//! `/editwarp [warp]` with `delay`, `favourite`, `give`, `invite` and `confirm`.
//!
//! A plugin has one type that says what its commands may use ([`Warps`]), one file per command
//! below `commands`, its data and settings in `state`, what it offers to other plugins in `api`,
//! its pages for a panel in `panel`, and this file, which connects them to the server.

#![deny(unsafe_code)]

mod api;
mod commands;
mod panel;
mod state;

use std::sync::Arc;

use soulkit::command::{App, Sender};
use soulkit::message::Message;
use soulkit_server::sdk::{self, data_dir, prelude::*};
use soulkit_server::{Act, Kit};

use crate::api::Interface;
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
    state: Arc<State>,
    interface: Arc<Interface>,
}

impl ConcurrentPlugin for WarpsPlugin {
    fn load(load: &mut Load<Self, sdk::Concurrent>) -> Result<Self> {
        let (state, problems) = State::open(&data_dir()?);
        let state = Arc::new(state);
        let own = Arc::clone(&state);
        let kit = Kit::new("warps", commands::ALL, move |_| Arc::clone(&own));
        kit.log(&problems);
        kit.load(load)?;
        state.texts.get_or_init(|| Arc::clone(kit.texts()));
        state.use_messages();
        state.travellers.load(load)?;
        state.travel.load(load)?;
        let texts = Arc::clone(kit.texts());
        state.travellers.on_loaded(move |player, traveller| {
            if let Some(warp) = &traveller.favourite {
                let hello = Message::new("favourite.hello").arg(warp.as_str());
                texts.send(Sender::Player(player), vec![hello]);
            }
        });
        let interface = Interface::load(load, &state)?;
        let pages = panel::pages(&state);
        pages.offer(load, interface.gate())?;
        state.pages.get_or_init(|| pages);
        Ok(Self { state, interface })
    }

    fn enable(&self, ctx: &Ctx<'_>) -> Result<()> {
        if let Some(added) = self.state.added.get() {
            added.look(ctx);
        }
        self.state.travellers.enable()
    }

    fn disable(&self, ctx: &Ctx<'_>) -> Result<()> {
        self.interface.finish(ctx);
        self.state.warps.finish();
        self.state.travellers.finish();
        Ok(())
    }
}

sdk::export_plugin!(concurrent WarpsPlugin);
