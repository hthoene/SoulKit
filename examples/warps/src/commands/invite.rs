use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::players::{Everyone, KnownPlayer, PlayerNames, SomePlayers};
use soulkit::command::{Before, Required};
use soulkit::message::Message;
use soulkit_server::api::by;

use super::{EDIT, WarpName, chosen};
use crate::state::uuid;
use crate::{Command, Warps};

arguments! {
    struct Input for Warps {
        warp: Option<String> = Before(WarpName),
        guests: PlayerNames = Required(SomePlayers(Everyone::Yes, 20)),
    }
}

pub const COMMAND: Command = Command::new(&["invite"], "warps.set", |given, call| {
    let input = Input::read(given)?;
    let name = chosen(input.warp, call)?;
    let state = Arc::clone(call.own());
    let by = by(call.caller().sender());
    input.guests.look_up(call.caller(), move |guests, _| {
        let ids = guests.known.iter().map(|guest| uuid(guest.id)).collect();
        state.warps.change(|all| {
            let place = all.0.get_mut(&name);
            let place = place.ok_or_else(|| Message::new("no-warp"))?;
            place.guests = (!guests.everyone).then_some(ids);
            Ok::<_, Message>(())
        })?;
        state.changed(&name, by);
        if guests.everyone {
            return Ok(Message::new("invite.everybody").arg(name).into());
        }
        let shown = guests.known.iter().map(KnownPlayer::shown).enumerate();
        let shown = shown.flat_map(|(index, guest)| {
            let comma = (index > 0).then(|| Message::text(", "));
            comma.into_iter().chain([guest])
        });
        let shown = Message::join(shown);
        Ok(Message::new("invite.done").arg(name).arg(shown).into())
    })
})
.within(&EDIT)
.text("invite")
.takes(Input::PARAMS);
