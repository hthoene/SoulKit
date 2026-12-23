use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::message::{Message, Tone};
use soulkit_server::sdk::prelude::*;
use soulkit_server::{act, worlds};

use super::WarpName;
use crate::{Command, Warps};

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
    let place = call.own().places().get(&name).cloned();
    let place = place.ok_or_else(|| Message::new("no-warp"))?;
    if !place.admits(id) {
        return Err(Message::new("warp.not-invited").arg(name).into());
    }
    let settings = call.own().settings.get();
    let ticks = u64::from(settings.warps.get_or_base(&name).delay_seconds) * 20;
    let player = Uuid::from_u128(id);
    Ok(act(move |_| {
        let Some(world) = worlds::find(&place.world) else {
            return Ok(vec![Message::new("warp.world-gone").tone(Tone::Error)]);
        };
        let [x, y, z] = place.at;
        let to = Location {
            world: world.0,
            pos: Vec3 { x, y, z },
            yaw: place.yaw,
            pitch: place.pitch,
        };
        scheduler::run_on(Owner::of_entity(player), ticks, move |ctx| {
            ctx.entity(player).teleport(&to)
        })?;
        Ok(vec![Message::new("warp.going").arg(name)])
    }))
})
.player()
.text("warp")
.takes(Input::PARAMS);
