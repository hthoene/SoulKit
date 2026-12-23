use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::Message;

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
    state.places().remove(&name);
    state.saving.ask();
    Ok(Message::new("delwarp.done").arg(name).into())
})
.text("delwarp")
.takes(Input::PARAMS);
