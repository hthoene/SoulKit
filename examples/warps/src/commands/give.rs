use soulkit::arguments;
use soulkit::command::confirm::Question;
use soulkit::command::kind::OnePlayer;
use soulkit::command::{Before, OnlinePlayer, Required};
use soulkit::message::Message;
use soulkit_server::api::by;

use super::{EDIT, WarpName, chosen};
use crate::state::uuid;
use crate::{Command, Warps};

arguments! {
    struct Input for Warps {
        warp: Option<String> = Before(WarpName),
        to: OnlinePlayer = Required(OnePlayer),
    }
}

pub const COMMAND: Command = Command::new(&["give"], "warps.set", |given, call| {
    let input = Input::read(given)?;
    let (name, to) = (chosen(input.warp, call)?, input.to);
    let state = call.own();
    let place = state.places().0.get(&name).cloned();
    let question = Message::new("give.sure").arg(name.as_str());
    let question = Question::new(question, (&name, format!("{place:?}")));
    call.confirm(question.by(to.clone()))?;
    state.warps.change(|all| {
        if let Some(place) = all.0.get_mut(&name) {
            place.owner = Some(uuid(to.id));
        }
    });
    state.changed(&name, by(call.caller().sender()));
    Ok(Message::new("give.done").arg(name).arg(to.name).into())
})
.within(&EDIT)
.text("give")
.takes(Input::PARAMS);
