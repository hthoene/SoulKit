//! One thing that is about to happen, in terms that belong to no plugin.

use soulkit::pos::BlockPos;

use crate::Action;
use crate::catalog::Kind;

/// What happens: who does what to what. Where, stands beside it, because it can be many places.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Case {
    /// What is done.
    pub action: Action,
    /// What it is done to or with.
    pub what: What,
    /// Who or what is behind it. [`ask`](crate::ask) fills it in as soon as somebody wants to
    /// know, until then it is [`Subject::Unknown`].
    pub subject: Subject,
    /// Where it comes from, if that is another place: the piston, the centre of an explosion.
    pub from: Option<BlockPos>,
}

impl Case {
    /// A case nobody has been found for yet, which comes from nowhere else.
    pub const fn new(action: Action, what: What) -> Self {
        Self {
            action,
            what,
            subject: Subject::Unknown,
            from: None,
        }
    }

    /// The same from another place.
    #[must_use]
    pub const fn from(mut self, place: BlockPos) -> Self {
        self.from = Some(place);
        self
    }
}

/// What something is done to or with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// Nothing in particular, such as all blocks around an explosion.
    Nothing,
    /// A block: the one broken, the one to be placed, the fluid of a bucket.
    Block(BlockState),
    /// A being or thing: the horse, the frame, the armour stand to be placed.
    Being(Being),
}

/// Something in the world that is no block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Being {
    /// What kind it is for a protection.
    pub kind: Kind,
    /// The server's number for its type, valid until it stops.
    pub number: u32,
    /// Its UUID.
    pub id: u128,
}

/// The server's number of a block state, valid until it stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BlockState(pub u32);

/// Who or what is behind something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    /// The player with this UUID, also through an arrow or burning TNT.
    Player(u128),
    /// The block that does it: a piston, a dispenser.
    Place(BlockPos),
    /// Nobody that can be found.
    Unknown,
}
