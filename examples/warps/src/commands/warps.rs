use std::sync::Arc;

use soulkit::command::kind::Choice;
use soulkit::command::{Optional, Outcome};
use soulkit::message::{Click, Message, Tone};
use soulkit::{arguments, config};

use crate::{Command, Warps};

arguments! {
    struct Input for Warps {
        reload: Option<()> = Optional(Choice(&[(&["reload"], ())])),
    }
}

pub const COMMAND: Command = Command::new(&["warps"], "warps.use", |given, call| {
    if Input::read(given)?.reload.is_some() {
        if !call.may("warps.reload") {
            return Err(Message::new("common.unknown-command").into());
        }
        let state = Arc::clone(call.own());
        return Ok(Outcome::later(move |caller| {
            Ok(config::reloaded(&state.settings.reload(), &caller.reload_texts()).into())
        }));
    }
    let about = call.about();
    let about = Message::new("list.about")
        .arg(about.version)
        .arg(about.format)
        .arg(about.server);
    let places = call.own().places();
    let names = places.keys().enumerate().flat_map(|(index, name)| {
        let comma = (index > 0).then(|| Message::text(", "));
        let run = Click::Run(format!("/warp \"{name}\""));
        let explained = Message::new("list.travel").arg(name.as_str());
        let name = Message::text(name).tone(Tone::Accent);
        let name = name.click(run).hover(explained);
        comma.into_iter().chain([name])
    });
    let list = if places.is_empty() {
        Message::new("list.none")
    } else {
        Message::new("list.names").arg(Message::join(names))
    };
    Ok(vec![about.tone(Tone::Quiet), list].into())
})
.text("list")
.takes(Input::PARAMS);
