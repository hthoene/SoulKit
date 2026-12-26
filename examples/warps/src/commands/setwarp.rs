use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::Word;
use soulkit::message::Message;
use soulkit_server::api::by;

use crate::state::{Place, uuid};
use crate::{Command, Warps};

arguments! {
    struct Input for Warps {
        name: String = Required(Word),
    }
}

pub const COMMAND: Command = Command::new(&["setwarp"], "warps.set", |given, call| {
    let name = Input::read(given)?.name;
    let at = call.position()?;
    let view = call.caller().view();
    let place = Place {
        world: call.world(None)?,
        // The middle of the block.
        at: [f64::from(at.x) + 0.5, f64::from(at.y), f64::from(at.z) + 0.5],
        yaw: view.map_or(0.0, |view| view.yaw),
        pitch: view.map_or(0.0, |view| view.pitch),
        owner: call.player().ok().map(uuid),
        guests: None,
        kind: None,
    };
    let state = call.own();
    let most = state.settings.get().most_warps;
    state.warps.change(|all| {
        let places = &mut all.0;
        if places.len() >= most as usize && !places.contains_key(&name) {
            return Err(Message::new("setwarp.full").arg(Message::count(most)));
        }
        if let Some(old) = places.get_mut(&name) {
            // It has moved, but still belongs to the same player.
            let (owner, guests) = (old.owner.take(), old.guests.take());
            *old = Place {
                owner,
                guests,
                ..place
            };
        } else {
            places.insert(name.clone(), place);
        }
        Ok(())
    })?;
    state.changed(&name, by(call.caller().sender()));
    Ok(Message::new("setwarp.done").arg(name).into())
})
.text("setwarp")
.takes(Input::PARAMS);
