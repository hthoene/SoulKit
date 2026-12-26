use std::sync::Arc;

use soulkit::command::kind::Choice;
use soulkit::command::{Optional, Outcome};
use soulkit::message::{Click, Message, Tone};
use soulkit::{arguments, config};
use soulkit_api::By;

use crate::state::State;
use crate::{Command, Warps};

#[derive(Clone, Copy, Debug)]
enum Deed {
    Reload,
    Kinds,
}

const DEEDS: Choice<Deed> = Choice(&[(&["reload"], Deed::Reload), (&["kinds"], Deed::Kinds)]);

arguments! {
    struct Input for Warps {
        deed: Option<Deed> = Optional(DEEDS),
    }
}

/// The kinds of places other plugins add.
fn kinds(state: &State) -> Message {
    let labels = state.kinds.labels();
    if labels.is_empty() {
        return Message::new("list.no-kinds");
    }
    let labels = labels.into_iter().map(|(label, plugin)| format!("{label} ({plugin})"));
    Message::new("list.kinds").arg(labels.collect::<Vec<_>>().join(", "))
}

pub const COMMAND: Command = Command::new(&["warps"], "warps.use", |given, call| {
    let deed = Input::read(given)?.deed;
    if let Some(Deed::Kinds) = deed {
        return Ok(kinds(call.own()).into());
    }
    if let Some(Deed::Reload) = deed {
        if !call.may("warps.reload") {
            return Err(Message::new("common.unknown-command").into());
        }
        let state = Arc::clone(call.own());
        return Ok(Outcome::later(move |caller| {
            let mut problems = state.settings.reload();
            problems.extend(state.warps.reload());
            state.settings_changed(By::file());
            // Another plugin may be shut out now, or no longer.
            if let Some(added) = state.added.get() {
                added.look_soon();
            }
            Ok(config::reloaded(&problems, &caller.reload_texts()).into())
        }));
    }
    let about = call.about();
    let about = Message::new("list.about")
        .arg(about.version)
        .arg(about.format)
        .arg(about.server);
    let places = call.own().places();
    let names = places.0.keys().map(|name| {
        let run = Click::Run(format!("/warp \"{name}\""));
        let explained = Message::new("list.travel").arg(name.as_str());
        let name = Message::text(name).tone(Tone::Accent);
        name.click(run).hover(explained)
    });
    let list = if places.0.is_empty() {
        Message::new("list.none")
    } else {
        let count = Message::count(names.len());
        Message::new("list.names").arg(count).arg(Message::listed(names))
    };
    Ok(vec![about, list].into())
})
.for_everybody()
.text("list")
.takes(Input::PARAMS);
