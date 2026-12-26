use std::time::Duration;

use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::message::{Message, Tone};
use soulkit::place::{Footing, Search};
use soulkit_server::act;
use soulkit_server::travel::{self, End, Goal, Journey};

use super::WarpName;
use crate::{Command, Warps};

/// If somebody has put blocks where the warp is, a place beside it will do.
const AROUND: Search = Search {
    across: 3,
    up_down: 3,
    footing: Footing::Safe,
};

arguments! {
    struct Input for Warps {
        warp: Option<String> = Optional(WarpName),
    }
}

pub const COMMAND: Command = Command::new(&["warp"], "warps.use", |given, call| {
    let id = call.player()?;
    let favourite = || call.own().travellers.get(id)?.favourite.clone();
    let name = Input::read(given)?.warp.or_else(favourite);
    let name = name.ok_or_else(|| Message::new("warp.no-favourite"))?;
    let place = call.own().places().0.get(&name).cloned();
    let place = place.ok_or_else(|| Message::new("no-warp"))?;
    if !place.admits(id) {
        return Err(Message::new("warp.not-invited").arg(name).into());
    }
    let settings = call.own().settings.get();
    let seconds = settings.warps.get_or_base(&name).delay_seconds;
    let going = if seconds == 0 {
        Message::new("warp.going").arg(name)
    } else {
        Message::new("warp.stand-still").arg(name).arg(seconds)
    };
    let [x, y, z] = place.at;
    let goal = Goal {
        world: place.world.into(),
        place: travel::Place::At {
            x,
            y: Some(y),
            z,
            yaw: place.yaw,
            pitch: place.pitch,
        },
        search: AROUND,
    };
    let journey = Journey::new(id, goal).stand_still(Duration::from_secs(seconds.into()));
    let travel = call.own().travel.clone();
    Ok(act(move |here| {
        let answer = here.later();
        travel.go(journey.then(move |end| {
            let why = match end {
                End::Moved => "warp.moved",
                End::NoWorld => "warp.world-gone",
                End::NoPlace => "warp.no-place",
                End::TooLong | End::Failed(_) => "warp.failed",
                // They are there, or somebody else tells them why not.
                _ => return,
            };
            answer.send(vec![Message::new(why).tone(Tone::Error)]);
        }));
        Ok(vec![going])
    }))
})
.player()
.for_everybody()
.text("warp")
.takes(Input::PARAMS);
