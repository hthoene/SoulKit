use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::confirm::Question;
use soulkit::message::Message;
use soulkit_server::api::by;

use super::WarpName;
use crate::{Command, Warps};

arguments! {
    struct Input for Warps {
        warp: String = Required(WarpName),
    }
}

pub const COMMAND: Command = Command::new(&["delwarp"], "warps.set", |given, call| {
    let name = Input::read(given)?.warp;
    let state = call.own();
    let place = state.places().0.get(&name).cloned();
    // If the warp has moved or has another owner when the answer comes, it stays.
    let question = Message::new("delwarp.sure").arg(name.as_str());
    call.confirm(Question::new(question, (&name, format!("{place:?}"))))?;
    state.warps.change(|all| all.0.remove(&name));
    state.changed(&name, by(call.caller().sender()));
    Ok(Message::new("delwarp.done").arg(name).into())
})
.text("delwarp")
.takes(Input::PARAMS);
