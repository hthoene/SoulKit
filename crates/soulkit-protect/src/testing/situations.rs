//! Situations that every rule has an answer to. What it is, each plugin says in its own test.

use std::fmt::Debug;

use soulkit::pos::BlockPos;

use super::{ANNA, BEN};
use crate::{Action, Blast, Case, Ground, Subject, What, ask};

/// Somebody does something somewhere.
#[derive(Clone, Copy, Debug)]
pub struct Situation {
    /// What happens, in a few words.
    pub name: &'static str,
    /// The same for the rules, already with its subject.
    pub case: Case,
    /// Where.
    pub places: &'static [BlockPos],
    /// How the places are asked for.
    pub how: How,
}

/// How places are asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// All or nothing, with [`ask::all`].
    Together,
    /// One by one, with [`ask::each`].
    Each,
}

impl Situation {
    pub(super) const fn new(
        name: &'static str,
        action: Action,
        subject: Subject,
        places: &'static [BlockPos],
    ) -> Self {
        let mut case = Case::new(action, What::Nothing);
        case.subject = subject;
        Self {
            name,
            case,
            places,
            how: How::Together,
        }
    }

    /// A player does it to something of the neighbour.
    pub(super) const fn next_door(name: &'static str, action: Action) -> Self {
        const THERE: &[BlockPos] = &[at(25)];
        Self::new(name, action, PLAYER, THERE)
    }

    pub(super) const fn from(mut self, x: i32) -> Self {
        self.case.from = Some(at(x));
        self
    }

    pub(super) const fn each(mut self) -> Self {
        self.how = How::Each;
        self
    }
}

/// All places of the tables lie in one row, since a border is a border.
pub(super) const fn at(x: i32) -> BlockPos {
    BlockPos::new(x, 64, 5)
}

pub(super) const PLAYER: Subject = Subject::Player(ANNA);

/// Breaking, placing, moving and blowing up blocks. The blocks from x = 0 to 15 are Anna's, those
/// from 20 to 35 Ben's, those in between belong to nobody, and nothing is protected at 5000.
pub const BLOCKS: &[Situation] = &[
    Situation::new(
        "a player breaks a block at home",
        Action::Break,
        PLAYER,
        &[at(5)],
    ),
    Situation::new(
        "a player breaks a block next door",
        Action::Break,
        PLAYER,
        &[at(25)],
    ),
    Situation::new(
        "a player breaks a block in between",
        Action::Break,
        PLAYER,
        &[at(17)],
    ),
    Situation::new(
        "a player breaks a block far away",
        Action::Break,
        PLAYER,
        &[at(5000)],
    ),
    Situation::new(
        "a player places a bed over the edge",
        Action::Place,
        PLAYER,
        &[at(15), at(16)],
    ),
    Situation::new(
        "a block breaks one at home",
        Action::Break,
        Subject::Place(at(3)),
        &[at(4)],
    ),
    Situation::new(
        "a block breaks one next door",
        Action::Break,
        Subject::Place(at(3)),
        &[at(20)],
    ),
    Situation::new(
        "nobody known breaks a block",
        Action::Break,
        Subject::Unknown,
        &[at(5)],
    ),
    Situation::new(
        "a piston pushes at home",
        Action::PushBlock,
        Subject::Place(at(3)),
        &[at(4), at(5)],
    )
    .from(3),
    Situation::new(
        "a piston pushes over the edge",
        Action::PushBlock,
        Subject::Place(at(14)),
        &[at(15), at(16)],
    )
    .from(14),
    Situation::new(
        "a piston far away pushes",
        Action::PushBlock,
        Subject::Place(at(5000)),
        &[at(5001), at(5002)],
    )
    .from(5000),
    Situation::new(
        "an explosion near the edge",
        Action::Explode(Blast::Other),
        Subject::Player(BEN),
        &[at(14), at(15), at(16), at(20)],
    )
    .from(13)
    .each(),
    Situation::new(
        "an explosion in between",
        Action::Explode(Blast::Other),
        Subject::Unknown,
        &[at(15), at(16), at(20)],
    )
    .from(17)
    .each(),
];

/// Using blocks, at the same places.
pub const USING: &[Situation] = &[
    Situation::new(
        "a player opens a chest at home",
        Action::OpenContainer,
        PLAYER,
        &[at(5)],
    ),
    Situation::next_door("a player opens a chest next door", Action::OpenContainer),
    Situation::new(
        "a player opens a chest far away",
        Action::OpenContainer,
        PLAYER,
        &[at(5000)],
    ),
    Situation::new(
        "a player opens a double chest over the edge",
        Action::OpenContainer,
        PLAYER,
        &[at(15), at(16)],
    ),
    Situation::next_door(
        "a player uses a crafting table next door",
        Action::UseWorkstation,
    ),
    Situation::next_door("a player steps on a plate next door", Action::PressPlate),
    Situation::next_door("a player presses a button next door", Action::Operate),
    Situation::next_door(
        "a player walks through a tripwire next door",
        Action::CrossTripwire,
    ),
    Situation::next_door("a player sets off a sensor next door", Action::SetOffSensor),
    Situation::next_door(
        "a burning player goes out in powder snow next door",
        Action::PutOutSelf,
    ),
    Situation::next_door("a player lights a candle next door", Action::LightCandle),
    Situation::next_door("a player puts out a candle next door", Action::PutOutCandle),
    Situation::next_door("a player lights a campfire next door", Action::Light),
    Situation::next_door(
        "a player puts out a campfire next door",
        Action::PutOutCampfire,
    ),
    Situation::next_door(
        "a player uses bone meal on wheat next door",
        Action::Fertilize,
    ),
    Situation::next_door(
        "a player uses bone meal on grass next door",
        Action::FertilizeGround,
    ),
    Situation::next_door("a player tills next door", Action::Rework),
    Situation::next_door("a player writes on a sign next door", Action::EditSign),
    Situation::next_door("a player dyes a sign next door", Action::DyeSign),
    Situation::next_door(
        "a player takes the book of a lectern next door",
        Action::TakeBook,
    ),
    Situation::next_door(
        "a player copies a chest with its contents next door",
        Action::CopyBlock,
    ),
    Situation::next_door(
        "a player turns what is in a frame next door",
        Action::TurnFrame,
    ),
    Situation::next_door("a player breaks a frame next door", Action::BreakHanging),
    Situation::next_door(
        "a player takes a lead off its knot next door",
        Action::UseKnot,
    ),
    Situation::next_door(
        "a player clicks an interaction next door",
        Action::UseInteraction,
    ),
    Situation::next_door("a player trades next door", Action::Trade),
    Situation::next_door("a player mounts a horse next door", Action::Mount),
    Situation::next_door(
        "a player dresses an armour stand next door",
        Action::ChangeArmorStand,
    ),
    Situation::next_door(
        "a player places an armour stand next door",
        Action::PlaceThing,
    ),
    Situation::next_door("a player places a boat next door", Action::PlaceVehicle),
];

/// The names of situations with what some rules answer: `yes`, `no: <why>`, or `all but <index>…`
/// if it happens at some of the places only.
pub fn answers<G: Ground<Why: Debug>>(
    ground: &G,
    situations: &[Situation],
) -> Vec<(&'static str, String)> {
    let answer = |situation: &Situation| {
        let who = || situation.case.subject;
        let mut case = situation.case;
        case.subject = Subject::Unknown;
        let mut stay = Vec::new();
        let done = match situation.how {
            How::Together => ask::all(ground, &mut case, situation.places, who),
            How::Each => ask::each(ground, &mut case, situation.places, who, |index| {
                stay.push(index.to_string());
            }),
        };
        match done {
            Err(why) => format!("no: {why:?}"),
            Ok(()) if stay.is_empty() => "yes".to_owned(),
            Ok(()) => format!("all but {}", stay.join(", ")),
        }
    };
    let all = situations.iter();
    all.map(|one| (one.name, answer(one))).collect()
}
