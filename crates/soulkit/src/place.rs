//! Where somebody can arrive: the wished place if one can be there, or else the nearest one.
//!
//! The blocks come from a [`Ground`], on the server that of `soulkit_server::travel`, in a test
//! a drawing.
//!
//! ```
//! use soulkit::place::{Block, Footing, Ground, Search, Wish, find};
//! use soulkit::pos::BlockPos;
//!
//! /// Stone up to height 63, and a pond at 0, 0.
//! struct Meadow;
//!
//! impl Ground for Meadow {
//!     fn limits(&self) -> Option<[i32; 2]> {
//!         Some([0, 255])
//!     }
//!     fn has_column(&self, _: i32, _: i32) -> bool {
//!         true
//!     }
//!     fn top(&self, _: i32, _: i32) -> Option<i32> {
//!         Some(64)
//!     }
//!     fn block(&self, at: BlockPos) -> Block {
//!         match at {
//!             BlockPos { y: 64.., .. } => Block::Open,
//!             BlockPos { x: 0, y: 63, z: 0 } => Block::Water,
//!             _ => Block::Firm,
//!         }
//!     }
//! }
//!
//! let search = Search { across: 3, up_down: 3, footing: Footing::Safe };
//! let inside = Wish { x: 5, y: Some(62), z: 5 };
//! assert_eq!(find(&Meadow, inside, search), Some(BlockPos::new(5, 64, 5)));
//! let pond = Wish { x: 0, y: None, z: 0 };
//! assert_eq!(find(&Meadow, pond, search), Some(BlockPos::new(0, 64, 0)));
//! ```

use crate::pos::BlockPos;

/// What a block means for somebody who arrives there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    /// There is room, as in air, grass or an open door.
    Open,
    /// Room as well, and it carries whoever arrives above it.
    Water,
    /// Room, but it hurts to be in it: a berry bush, powder snow.
    Thorny,
    /// Lava and fire.
    Burning,
    /// Something to stand on, or to be stuck in.
    Firm,
    /// The same, but it hurts to touch it: a cactus, magma.
    Hot,
}

/// The blocks around a place. Whoever implements it answers from memory: nothing here waits.
pub trait Ground {
    /// The lowest and the highest block there can be.
    fn limits(&self) -> Option<[i32; 2]>;
    /// Whether one may arrive in this column of blocks, given by x and z: it is loaded, and
    /// nothing such as a border speaks against it.
    fn has_column(&self, x: i32, z: i32) -> bool;
    /// The first height above the highest block or fluid of a column.
    fn top(&self, x: i32, z: i32) -> Option<i32>;
    /// What is there; above and below the world [`Block::Open`].
    fn block(&self, at: BlockPos) -> Block;
}

/// What one has to stand on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Footing {
    /// Something firm or water right below, and nothing that hurts.
    Safe,
    /// Any block right below, whatever it does. At the wished place itself it may be farther
    /// below, for those who fly; only over the void nobody arrives.
    AnyGround,
    /// Room for the body is enough, for those who fly and are not hurt.
    Room,
    /// Nothing is looked at: the wished place, or on top of its column without a height.
    Unchecked,
}

/// How far around the wished place to look, and for what.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Search {
    /// So many blocks to each side, at most [`Search::MOST_ACROSS`].
    pub across: u32,
    /// So many blocks up and down; `u32::MAX` for the whole column.
    pub up_down: u32,
    /// What there has to be.
    pub footing: Footing,
}

impl Search {
    /// The wished place and no other.
    pub const EXACT: Self = Self {
        across: 0,
        up_down: 0,
        footing: Footing::Unchecked,
    };
    /// A wider search counts as this, so that it never needs more than nine chunks.
    pub const MOST_ACROSS: u32 = 16;

    /// How far it goes to each side.
    pub fn reach(self) -> i32 {
        let across = self.across.min(Self::MOST_ACROSS);
        across.try_into().unwrap_or(0)
    }
}

/// The block for somebody's feet that they would like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wish {
    /// East and west.
    pub x: i32,
    /// The height; `None`: on top.
    pub y: Option<i32>,
    /// South and north.
    pub z: i32,
}

/// The block for somebody's feet: the wished one if they can be there, or else the nearest one
/// they can, the higher one of two. `None` if there is none.
pub fn find(ground: &impl Ground, wish: Wish, search: Search) -> Option<BlockPos> {
    let limits = ground.limits()?;
    if search.footing == Footing::Unchecked {
        let y = wish.y.or_else(|| top(ground, wish.x, wish.z, limits))?;
        return Some(BlockPos::new(wish.x, y, wish.z));
    }
    let reach = search.reach();
    let sides = -reach..=reach;
    let mut columns: Vec<[i32; 2]> = sides
        .clone()
        .flat_map(|dx| sides.clone().map(move |dz| [dx, dz]))
        .collect();
    let away = |[dx, dz]: [i32; 2]| i64::from(dx * dx + dz * dz);
    columns.sort_by_key(|&column| away(column));
    let mut best: Option<(i64, BlockPos)> = None;
    for column in columns {
        let across = away(column);
        if best.is_some_and(|(best, _)| best <= across) {
            break;
        }
        let x = wish.x.saturating_add(column[0]);
        let z = wish.z.saturating_add(column[1]);
        if !ground.has_column(x, z) {
            continue;
        }
        let here = Column {
            ground,
            x,
            z,
            limits,
            footing: search.footing,
        };
        let wished = wish.y.filter(|_| across == 0);
        // Not farther than what has been found.
        let most = |up_down: i64| best.is_none_or(|(best, _)| across + up_down * up_down < best);
        if let Some((up_down, y)) = here.find(wish.y, wished, search.up_down, most) {
            best = Some((across + up_down * up_down, BlockPos::new(x, y, z)));
        }
    }
    best.map(|(_, at)| at)
}

/// On top of a column, unless there is nothing in it.
fn top(ground: &impl Ground, x: i32, z: i32, [low, _]: [i32; 2]) -> Option<i32> {
    ground.top(x, z).filter(|&top| top > low)
}

struct Column<'a, G> {
    ground: &'a G,
    x: i32,
    z: i32,
    limits: [i32; 2],
    footing: Footing,
}

impl<G: Ground> Column<'_, G> {
    /// The nearest height to `near`, or to the top without one, and how far away it is. `wished`
    /// is the very place that was asked for, if it is in this column.
    fn find(
        &self,
        near: Option<i32>,
        wished: Option<i32>,
        up_down: u32,
        is_worth: impl Fn(i64) -> bool,
    ) -> Option<(i64, i32)> {
        let [low, high] = self.limits;
        let top = top(self.ground, self.x, self.z, self.limits);
        if self.footing == Footing::AnyGround {
            let top = top?;
            if let Some(wished) = wished
                && wished > low
                && self.has_room(wished)
                && (wished >= top || (low..wished).any(|y| self.carries(y)))
            {
                return Some((0, wished));
            }
        }
        let heights = low.saturating_add(1)..=high.saturating_add(1);
        let from = near.or(top)?.clamp(*heights.start(), *heights.end());
        let is_good = |y: i32| {
            heights.contains(&y)
                && self.has_room(y)
                && (self.footing == Footing::Room || self.carries(y - 1))
        };
        (0..=i64::from(up_down))
            // Beyond, both ways are out of the world.
            .take_while(|&away| away <= i64::from(high) - i64::from(low) && is_worth(away))
            .find_map(|away| {
                let away_y = i32::try_from(away).ok()?;
                [from.checked_add(away_y), from.checked_sub(away_y)]
                    .into_iter()
                    .flatten()
                    .find(|&y| is_good(y))
                    .map(|y| (away, y))
            })
    }

    fn block(&self, y: i32) -> Block {
        self.ground.block(BlockPos::new(self.x, y, self.z))
    }

    /// Whether feet and head have room.
    fn has_room(&self, y: i32) -> bool {
        let is_room = |block| match block {
            Block::Open | Block::Water => true,
            Block::Thorny => self.footing != Footing::Safe,
            Block::Burning => self.footing == Footing::Room,
            Block::Firm | Block::Hot => false,
        };
        is_room(self.block(y)) && is_room(self.block(y.saturating_add(1)))
    }

    /// Whether a block is one to arrive above.
    fn carries(&self, y: i32) -> bool {
        let block = self.block(y);
        match self.footing {
            Footing::Safe => matches!(block, Block::Firm | Block::Water),
            _ => matches!(block, Block::Firm | Block::Hot | Block::Burning),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Rng;

    /// Columns side by side from x = 0, at z = 0, from height 0 upwards. `#` is firm, `~` water,
    /// `!` lava, `*` a berry bush, `^` magma, and `-` a column that is not there.
    struct Drawn(Vec<String>);

    const HEIGHT: i32 = 20;

    impl Drawn {
        fn new(columns: &[&str]) -> Self {
            Self(columns.iter().map(|&column| column.to_owned()).collect())
        }

        fn column(&self, x: i32, z: i32) -> Option<&str> {
            let at = usize::try_from(x).ok().filter(|_| z == 0)?;
            self.0.get(at).map(String::as_str)
        }
    }

    impl Ground for Drawn {
        fn limits(&self) -> Option<[i32; 2]> {
            Some([0, HEIGHT - 1])
        }
        fn has_column(&self, x: i32, z: i32) -> bool {
            self.column(x, z).is_some_and(|column| column != "-")
        }
        fn top(&self, x: i32, z: i32) -> Option<i32> {
            let filled = self.column(x, z)?.trim_end().len();
            i32::try_from(filled).ok()
        }
        fn block(&self, at: BlockPos) -> Block {
            let column = self.column(at.x, at.z).unwrap_or_default();
            let y = usize::try_from(at.y).ok();
            match y.and_then(|y| column.as_bytes().get(y)) {
                Some(b'#') => Block::Firm,
                Some(b'~') => Block::Water,
                Some(b'!') => Block::Burning,
                Some(b'*') => Block::Thorny,
                Some(b'^') => Block::Hot,
                _ => Block::Open,
            }
        }
    }

    fn height(blocks: &str, wished: Option<i32>, search: Search) -> Option<i32> {
        let wish = Wish {
            x: 0,
            y: wished,
            z: 0,
        };
        find(&Drawn::new(&[blocks]), wish, search).map(|at| at.y)
    }

    #[test]
    fn on_any_ground_one_arrives_where_one_can_stand() {
        let search = Search {
            across: 0,
            up_down: u32::MAX,
            footing: Footing::AnyGround,
        };
        for (blocks, wished, found) in [
            ("####", None, Some(4)),
            ("####", Some(4), Some(4)),
            // Inside of blocks, over the ground, and in a room too low.
            ("########", Some(5), Some(8)),
            ("####", Some(9), Some(9)),
            ("#### ####", Some(4), Some(9)),
            ("####  ###", Some(3), Some(4)),
            ("####  ########", Some(12), Some(14)),
            // Up to the highest block, and nothing at all.
            ("####################", None, Some(20)),
            ("", Some(5), None),
            ("", None, None),
            // Whatever it is; water does not carry.
            ("###^", None, Some(4)),
            ("###!", None, Some(4)),
            ("###*", Some(3), Some(3)),
            ("###~~~", None, Some(3)),
        ] {
            assert_eq!(height(blocks, wished, search), found, "{blocks} {wished:?}");
        }
    }

    #[test]
    fn a_safe_place_neither_hurts_nor_hangs() {
        let near = |footing| Search {
            across: 0,
            up_down: 3,
            footing,
        };
        for (blocks, wished, safe, room) in [
            ("####", Some(4), Some(4), Some(4)),
            // In the air, and too far above the ground.
            ("####", Some(6), Some(4), Some(6)),
            ("####", Some(8), None, Some(8)),
            ("###~~", Some(5), Some(5), Some(5)),
            ("###!", Some(3), None, Some(3)),
            ("###*", Some(3), None, Some(3)),
            ("###^", Some(4), None, Some(4)),
            ("###  ##!", Some(8), None, Some(8)),
            ("########", Some(4), None, None),
            ("########", Some(5), Some(8), Some(8)),
        ] {
            let found =
                [Footing::Safe, Footing::Room].map(|footing| height(blocks, wished, near(footing)));
            assert_eq!(found, [safe, room], "{blocks} {wished:?}");
        }
        for (wished, found) in [(Some(2), Some(2)), (None, Some(4))] {
            assert_eq!(height("####", wished, Search::EXACT), found);
        }
        assert_eq!(height("", None, Search::EXACT), None);
    }

    #[test]
    fn the_nearest_place_is_the_slow_searchs_too() {
        let mut rng = Rng::new(7);
        let mut below = |most: u64| usize::try_from(rng.next_u64() % most).unwrap();
        for round in 0..2_000 {
            let columns: Vec<String> = (0..9)
                .map(|_| {
                    let blocks = (0..below(20)).map(|_| char::from(b"## ~!*^ "[below(8)]));
                    let blocks: String = blocks.collect();
                    if below(8) == 0 {
                        "-".to_owned()
                    } else {
                        blocks
                    }
                })
                .collect();
            let ground = Drawn(columns);
            let number = |at: usize| i32::try_from(at).unwrap();
            let y = number(below(24)) - 2;
            let wish = Wish {
                x: number(below(9)),
                y: Some(y),
                z: 0,
            };
            let across = number(below(5));
            let up_down = number(below(5));
            for footing in [Footing::Safe, Footing::Room] {
                let search = Search {
                    across: across.unsigned_abs(),
                    up_down: up_down.unsigned_abs(),
                    footing,
                };
                let from = y.clamp(1, HEIGHT);
                let is_good = |x: i32, y: i32| {
                    let block = |y| ground.block(BlockPos::new(x, y, 0));
                    let is_free = |y| match block(y) {
                        Block::Open | Block::Water => true,
                        Block::Thorny | Block::Burning => footing == Footing::Room,
                        Block::Firm | Block::Hot => false,
                    };
                    let is_safe = matches!(block(y - 1), Block::Firm | Block::Water);
                    is_free(y) && is_free(y + 1) && (footing == Footing::Room || is_safe)
                };
                let away = |x: i32, y: i32| (x - wish.x).pow(2) + (y - from).pow(2);
                let slow = (wish.x - across..=wish.x + across)
                    .flat_map(|x| (from - up_down..=from + up_down).map(move |y| (x, y)))
                    .filter(|&(x, y)| ground.has_column(x, 0) && (1..=HEIGHT).contains(&y))
                    .filter(|&(x, y)| is_good(x, y))
                    .map(|(x, y)| away(x, y))
                    .min();
                let found = find(&ground, wish, search);
                if let Some(at) = found {
                    assert!(is_good(at.x, at.y), "round {round}: {at:?}");
                }
                let found = found.map(|at| away(at.x, at.y));
                assert_eq!(found, slow, "round {round}: {wish:?} {search:?}");
            }
        }
    }
}
