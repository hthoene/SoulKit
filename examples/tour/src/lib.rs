//! The second example of SoulKit: a plugin that uses Warps, the first one, through the crate
//! `warps-api`. It runs without Warps as well, and says so when it is asked for something.
//!
//! `/tour <deed> [name] [number]` does one thing at a time, from the console too, and tells what
//! came of it. `scripts/interface.py` tries both plugins that way.

#![deny(unsafe_code)]

use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use soulkit::arguments;
use soulkit::command::kind::{Choice, Whole, Word};
use soulkit::command::{App, Commands, Optional, Required};
use soulkit::message::Message;
use soulkit_api::orders::new_id;
use soulkit_api::{Fault, Outcome};
use soulkit_server::sdk::{self, BlockPos, Ctx, info, prelude::*};
use soulkit_server::{Act, Kit, act};
use warps_api::{
    Around, Kind, MAKING, NEAR, OPEN, OPENING, OPENINGS, Open, SET, WARPS, Warp, Which, add_kinds,
};

/// What the library has to know about the plugin.
#[derive(Debug)]
struct Tour;

impl App for Tour {
    type Own = ();
    type Effect = Act;
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Deed {
    Near,
    Set,
    Open,
    Again,
    State,
    Cost,
}

const DEEDS: Choice<Deed> = Choice(&[
    (&["near"], Deed::Near),
    (&["set"], Deed::Set),
    (&["open"], Deed::Open),
    (&["again"], Deed::Again),
    (&["state"], Deed::State),
    (&["cost"], Deed::Cost),
]);

arguments! {
    struct Input for Tour {
        deed: Deed = Required(DEEDS),
        name: Option<String> = Optional(Word),
        number: Option<u32> = Optional(Whole(0, 1_000_000)),
    }
}

const COMMANDS: Commands<Tour> =
    &[&[
        &soulkit::command::Command::new(&["tour"], "tour.use", |given, _| {
            let Input { deed, name, number } = Input::read(given)?;
            let name = name.unwrap_or_else(|| "stage".to_owned());
            Ok(act(move |here| {
                let Some(ctx) = here.ctx() else {
                    return Ok(Vec::new());
                };
                let said = match run(ctx, deed, name, number.unwrap_or(0)) {
                    Ok(said) => said,
                    Err(Fault::Missing(why)) => format!("no Warps: {why}"),
                    Err(Fault::Refused(no)) => {
                        format!("Warps refuses, {}: {}", no.reason.word(), no.text)
                    }
                    Err(fault) => format!("failed: {fault}"),
                };
                Ok(vec![Message::text(format!("tour {deed:?}: {said}"))])
            }))
        })
        .text("")
        .takes(Input::PARAMS),
    ]];

const WORLD: &str = "minecraft:overworld";
const STAGE: BlockPos = BlockPos { x: 8, y: 70, z: 8 };

/// The order given last.
static LAST: Mutex<Option<Open>> = Mutex::new(None);

fn run(ctx: &Ctx<'_>, deed: Deed, name: String, number: u32) -> Result<String, Fault> {
    let warp = |name| Warp {
        name,
        world: WORLD.to_owned(),
        at: STAGE,
        kind: Some("arena".to_owned()),
    };
    let last = || LAST.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let nothing = || Error::msg("no order was given");
    match deed {
        Deed::Near => Ok(near(ctx, number.max(16))?),
        Deed::Set => {
            WARPS.call(ctx, &SET, warp(name))?;
            Ok("it is there".to_owned())
        }
        Deed::Open => {
            let order = Open {
                id: new_id(),
                warp: warp(name),
                seconds: number,
            };
            *LAST.lock().unwrap_or_else(PoisonError::into_inner) = Some(order.clone());
            start(ctx, order)
        }
        // As if the answer to the first call had got lost.
        Deed::Again => start(ctx, last().ok_or_else(nothing)?),
        Deed::State => {
            let Open { id, .. } = last().ok_or_else(nothing)?;
            let end = WARPS.call(ctx, &OPENING, Which { id })?.end;
            Ok(end.map_or("not over".to_owned(), |done| done.end.word().to_owned()))
        }
        Deed::Cost => cost(ctx, &name, number.max(1)),
    }
}

fn near(ctx: &Ctx<'_>, radius: u32) -> Result<String, Fault> {
    let around = Around {
        world: WORLD.to_owned(),
        at: STAGE,
        radius,
    };
    let near = WARPS.call(ctx, &NEAR, around)?.names;
    Ok(format!("{} warps near [{}]", near.len(), near.join(", ")))
}

fn start(ctx: &Ctx<'_>, order: Open) -> Result<String, Fault> {
    let (id, name) = (order.id, order.warp.name.clone());
    OPENINGS.start(ctx, &OPEN, id, order, move |_, outcome| {
        match outcome {
            Outcome::Ended(done) => {
                info!("the end of {name}: {}{}", done.end.word(), why(done.text));
            }
            Outcome::Lost => info!("the end of {name}: lost"),
        }
        Ok(())
    })?;
    Ok("taken".to_owned())
}

fn why(text: Option<String>) -> String {
    text.map_or_else(String::new, |text| format!(", {text}"))
}

/// What a call costs, with three fields and a list as the answer. With the name `wide` the request
/// is as large as the blocks of a section.
fn cost(ctx: &Ctx<'_>, name: &str, calls: u32) -> Result<String, Fault> {
    near(ctx, 16)?;
    let world = if name == "wide" {
        "w".repeat(8192)
    } else {
        WORLD.to_owned()
    };
    let mut best = f64::INFINITY;
    for _ in 0..10 {
        let start = Instant::now();
        for _ in 0..calls {
            let around = Around {
                world: world.clone(),
                at: STAGE,
                radius: 9,
            };
            WARPS.call(ctx, &NEAR, around)?;
        }
        best = best.min(start.elapsed().as_secs_f64() / f64::from(calls));
    }
    Ok(format!("{:.2} µs a call", best * 1e6))
}

struct TourPlugin;

impl Plugin for TourPlugin {
    fn load(load: &mut Load<Self>) -> Result<Self> {
        Kit::<Tour>::new("tour", COMMANDS, |_| ()).load(load)?;
        OPENINGS.listen(load)?;
        // Warps is in the middle of making one, and can be asked all the same.
        MAKING.listen(load, |_, ctx, warp| {
            let (plugin, name) = (&warp.plugin, &warp.name);
            let near = near(ctx, 16).unwrap_or_else(|fault| fault.to_string());
            info!("{plugin} makes the warp {name}, {near}");
            if name.starts_with("secret") {
                warp.cancel();
            }
            Ok(())
        })?;
        let arena = Kind {
            name: "arena".to_owned(),
            label: "Arena".to_owned(),
        };
        add_kinds(load, "tour", vec![arena]).register()?;
        Ok(Self)
    }
}

sdk::export_plugin!(TourPlugin);
