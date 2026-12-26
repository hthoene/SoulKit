use std::sync::Arc;
use std::time::Duration;

use soulkit::arguments;
use soulkit::command::kind::Span;
use soulkit::command::{Before, Outcome, Required};
use soulkit::files::Problem;
use soulkit::message::Message;
use soulkit_server::api::by;

use super::{EDIT, WarpName, chosen};
use crate::{Command, Warps};

arguments! {
    struct Input for Warps {
        warp: Option<String> = Before(WarpName),
        delay: Duration = Required(Span(Duration::ZERO, Duration::from_mins(1))),
    }
}

pub const COMMAND: Command = Command::new(&["delay", "set delay"], "warps.set", |given, call| {
    let input = Input::read(given)?;
    let (name, delay) = (chosen(input.warp, call)?, input.delay);
    let seconds = u32::try_from(delay.as_secs()).unwrap_or(u32::MAX);
    let state = Arc::clone(call.own());
    let by = by(call.caller().sender());
    // Writes the file.
    Ok(Outcome::later(move |_| {
        let problems = state.settings.change(|settings| {
            let change = |travel: &mut crate::state::Travel| travel.delay_seconds = seconds;
            settings.warps.change(&name, change);
        });
        if problems.is_empty() {
            state.settings_changed(by);
            return Ok(Message::new("delay.done").arg(name).arg(Message::span(delay)).into());
        }
        let problems: Vec<_> = problems.iter().map(Problem::message).collect();
        Ok(problems.into())
    }))
})
.within(&EDIT)
.text("delay")
.takes(Input::PARAMS);
