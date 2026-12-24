//! Who is behind something: from an arrow to the bow to the player, from the fire to the TNT to
//! whoever lit it.

use soulkit::pos::BlockPos;

use crate::Subject;

/// How many beings may stand between something and whoever is behind it. More only happens where
/// they point at each other.
const LONGEST: usize = 8;

/// What is directly behind something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behind {
    /// The player with this UUID.
    Player(u128),
    /// The being with this UUID: the arrow, the wolf, the TNT.
    Being(u128),
    /// The block that does it, or where it has begun.
    Place(BlockPos),
    /// Nobody that can be found.
    Nobody,
}

/// Follows the way back to the first cause. `behind` says what is behind a being; it asks the
/// server, so call this only where the answer matters, as [`ask`](crate::ask) does.
///
/// ```
/// use soulkit_protect::Subject;
/// use soulkit_protect::cause::{Behind, first};
///
/// const ARROW: u128 = 10;
/// const SKELETON: u128 = 11;
/// const ANNA: u128 = 1;
/// // An arrow of a skeleton that is after Anna.
/// let behind = |being| match being {
///     ARROW => Behind::Being(SKELETON),
///     SKELETON => Behind::Player(ANNA),
///     _ => Behind::Nobody,
/// };
/// assert_eq!(first(Behind::Being(ARROW), behind), Subject::Player(ANNA));
/// ```
pub fn first(start: Behind, mut behind: impl FnMut(u128) -> Behind) -> Subject {
    let mut now = start;
    for _ in 0..=LONGEST {
        now = match now {
            Behind::Player(player) => return Subject::Player(player),
            Behind::Place(place) => return Subject::Place(place),
            Behind::Nobody => return Subject::Unknown,
            Behind::Being(being) => behind(being),
        };
    }
    Subject::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beings_that_point_at_each_other_have_nobody_behind_them() {
        let mut asked = 0;
        let subject = first(Behind::Being(1), |being| {
            asked += 1;
            Behind::Being(3 - being)
        });
        assert_eq!((subject, asked), (Subject::Unknown, LONGEST + 1));
    }

    #[test]
    fn whoever_is_known_is_not_asked_for() {
        let nobody = |_| panic!("asked for a being");
        let place = BlockPos::new(1, 2, 3);
        assert_eq!(first(Behind::Place(place), nobody), Subject::Place(place));
        assert_eq!(first(Behind::Nobody, nobody), Subject::Unknown);
    }
}
