use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::players::{Everyone, PlayerNames, SomePlayers};
use soulkit::command::{Before, Outcome, Required};
use soulkit::message::Message;

use super::{EDIT, WarpName, chosen};
use crate::state::Traveller;
use crate::{Command, Warps};

arguments! {
    struct Input for Warps {
        warp: Option<String> = Before(WarpName),
        players: PlayerNames = Required(SomePlayers(Everyone::No, 20)),
    }
}

pub const COMMAND: Command = Command::new(&["favourite"], "warps.set", |given, call| {
    let input = Input::read(given)?;
    let name = chosen(input.warp, call)?;
    let state = Arc::clone(call.own());
    // Files of players who are not in the game are touched, so never in the tick.
    Ok(Outcome::later(move |caller| {
        input.players.look_up(caller, move |players, _| {
            for player in &players.known {
                let change = |traveller: &mut Traveller| traveller.favourite = Some(name.clone());
                let changed = state.travellers.change_any(player.id, change);
                changed.map_err(|e| Message::new("favourite.failed").arg(e.to_string()))?;
            }
            let count = Message::count(players.known.len());
            Ok(Message::new("favourite.done").arg(count).arg(name).into())
        })
    }))
})
.within(&EDIT)
.text("favourite")
.takes(Input::PARAMS);
