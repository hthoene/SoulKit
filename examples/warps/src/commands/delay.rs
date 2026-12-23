use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::kind::Whole;
use soulkit::command::{Before, Outcome, Required};
use soulkit::files::Problem;
use soulkit::message::Message;

use super::{EDIT, WarpName, chosen};
use crate::{Command, Warps};

arguments! {
    struct Input for Warps {
        warp: Option<String> = Before(WarpName),
        seconds: u32 = Required(Whole(0, 60)),
    }
}

pub const COMMAND: Command = Command::new(&["delay", "set delay"], "warps.set", |given, call| {
    let input = Input::read(given)?;
    let (name, seconds) = (chosen(input.warp, call)?, input.seconds);
    let state = Arc::clone(call.own());
    // Writes the file.
    Ok(Outcome::later(move |_| {
        let problems = state.settings.change(|settings| {
            let change = |travel: &mut crate::state::Travel| travel.delay_seconds = seconds;
            settings.warps.change(&name, change);
        });
        if problems.is_empty() {
            return Ok(Message::new("delay.done").arg(name).arg(seconds).into());
        }
        let problems: Vec<_> = problems.iter().map(Problem::message).collect();
        Ok(problems.into())
    }))
})
.within(&EDIT)
.text("delay")
.takes(Input::PARAMS);
