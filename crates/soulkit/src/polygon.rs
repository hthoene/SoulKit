//! The ground plan of a polygon: which columns of blocks lie inside.
//!
//! Every plugin that takes polygons has to agree on each block of an edge, so there is one
//! version of it. Heights are up to the plugin.
//!
//! ```
//! use soulkit::polygon::Polygon;
//!
//! let triangle = Polygon::new(&[[0, 0], [8, 0], [0, 8]]).unwrap();
//! assert!(triangle.contains(4, 4));
//! assert!(!triangle.contains(5, 4));
//! ```

use crate::pos::ChunkPos;

/// Coordinates further out are moved here. No world reaches that far, and the products of two
/// distances stay in 64 bits.
const EDGE: i32 = 1 << 26;

/// The columns whose centres lie in a polygon or on its edge. Where edges cross, areas inside an
/// even number of loops are outside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Polygon {
    corners: Box<[[i32; 2]]>,
    edges: Box<[Edge]>,
    min: [i32; 2],
    max: [i32; 2],
}

/// An edge from (x, z) on, towards higher z or along x.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Edge {
    x: i64,
    z: i64,
    dx: i64,
    dz: i64,
}

/// What an edge does to a row of blocks.
enum Crossing {
    /// The blocks from the first number on change sides. If the edge meets the centre of a
    /// block, it is the second.
    Flip(i64, Option<i64>),
    /// The blocks between both numbers lie on the edge.
    Touch(i64, i64),
}

/// The room [`Polygon::row`] works in, to be used again for the next row.
#[derive(Clone, Debug, Default)]
pub struct Row {
    flips: Vec<i64>,
    spans: Vec<[i64; 2]>,
}

impl Edge {
    fn new([ax, az]: [i32; 2], [bx, bz]: [i32; 2]) -> Self {
        let ((x, z), (ex, ez)) = if (az, ax) <= (bz, bx) {
            ((ax, az), (bx, bz))
        } else {
            ((bx, bz), (ax, az))
        };
        let [x, z, ex, ez] = [x, z, ex, ez].map(i64::from);
        Self {
            x,
            z,
            dx: ex - x,
            dz: ez - z,
        }
    }

    /// The crossing with the row at `z`, which must lie between its ends. The upper end only
    /// touches, so that a corner between two edges is crossed once.
    #[inline]
    fn crossing(&self, z: i64) -> Crossing {
        if self.dz == 0 {
            return Crossing::Touch(self.x, self.x + self.dx);
        }
        let along = self.dx * (z - self.z);
        let x = self.x + along.div_euclid(self.dz);
        if z == self.z + self.dz {
            return Crossing::Touch(x, x);
        }
        Crossing::Flip(x + 1, (along.rem_euclid(self.dz) == 0).then_some(x))
    }

    #[inline]
    fn meets(&self, z: i64) -> bool {
        (self.z..=self.z + self.dz).contains(&z)
    }
}

impl Polygon {
    /// The polygon with these corners (x, z) in order, closed from the last to the first. `None`
    /// without a corner.
    pub fn new(corners: &[[i32; 2]]) -> Option<Self> {
        let corners: Box<[_]> = corners
            .iter()
            .map(|corner| corner.map(|n| n.clamp(-EDGE, EDGE)))
            .collect();
        let start = *corners.first()?;
        let (min, max) = corners.iter().fold((start, start), |(min, max), &[x, z]| {
            (
                [min[0].min(x), min[1].min(z)],
                [max[0].max(x), max[1].max(z)],
            )
        });
        let next = corners.iter().cycle().skip(1);
        let edges = corners.iter().zip(next).map(|(&a, &b)| Edge::new(a, b));
        Some(Self {
            edges: edges.collect(),
            corners,
            min,
            max,
        })
    }

    /// The corners in their order, x and z of each.
    pub fn corners(&self) -> &[[i32; 2]] {
        &self.corners
    }

    /// The lowest x and z of all corners.
    pub const fn min(&self) -> [i32; 2] {
        self.min
    }

    /// The highest x and z of all corners.
    pub const fn max(&self) -> [i32; 2] {
        self.max
    }

    /// Whether the column at (x, z) lies inside.
    pub fn contains(&self, x: i32, z: i32) -> bool {
        if x < self.min[0] || x > self.max[0] || z < self.min[1] || z > self.max[1] {
            return false;
        }
        let (x, z) = (i64::from(x), i64::from(z));
        let mut inside = false;
        for edge in self.edges.iter().filter(|edge| edge.meets(z)) {
            match edge.crossing(z) {
                Crossing::Flip(_, Some(on)) if on == x => return true,
                Crossing::Flip(from, _) => inside ^= from <= x,
                Crossing::Touch(from, to) if (from..=to).contains(&x) => return true,
                Crossing::Touch(..) => {}
            }
        }
        inside
    }

    /// The columns of a chunk that lie inside: a row for each z, a bit for each x.
    pub fn chunk(&self, chunk: ChunkPos) -> [u16; 16] {
        let [first_x, first_z] = [chunk.x, chunk.z].map(|n| i64::from(n) * 16);
        let mut inside = [0_u16; 16];
        let mut touched = [0_u16; 16];
        for edge in &self.edges {
            let rows = edge.z.max(first_z)..=(edge.z + edge.dz).min(first_z + 15);
            // Edges further east than the chunk change nothing in it.
            if rows.is_empty() || edge.x.min(edge.x + edge.dx) > first_x + 15 {
                continue;
            }
            for z in rows {
                let row = usize::try_from(z - first_z).unwrap_or(0) & 15;
                match edge.crossing(z) {
                    Crossing::Flip(from, on) => {
                        inside[row] ^= span(from - first_x, 15);
                        if let Some(x) = on {
                            touched[row] |= span(x - first_x, x - first_x);
                        }
                    }
                    Crossing::Touch(from, to) => {
                        touched[row] |= span(from - first_x, to - first_x);
                    }
                }
            }
        }
        for (inside, touched) in inside.iter_mut().zip(touched) {
            *inside |= touched;
        }
        inside
    }

    /// The blocks of the row at `z` that lie inside, as first and last x of each piece, from west
    /// to east and without overlaps.
    pub fn row<'a>(&self, z: i32, row: &'a mut Row) -> &'a [[i64; 2]] {
        let z = i64::from(z);
        let Row { flips, spans } = row;
        flips.clear();
        spans.clear();
        for edge in self.edges.iter().filter(|edge| edge.meets(z)) {
            match edge.crossing(z) {
                Crossing::Flip(from, on) => {
                    flips.push(from);
                    spans.extend(on.map(|x| [x, x]));
                }
                Crossing::Touch(from, to) => spans.push([from, to]),
            }
        }
        flips.sort_unstable();
        // Between two crossings at the same place lies nothing.
        let between = flips.as_chunks::<2>().0.iter().map(|&[a, b]| [a, b - 1]);
        spans.extend(between.filter(|[from, to]| from <= to));
        spans.sort_unstable();
        spans.dedup_by(|next, last| {
            let joined = next[0] <= last[1] + 1;
            if joined {
                last[1] = last[1].max(next[1]);
            }
            joined
        });
        spans
    }
}

/// The bits from `low` to `high` of a row of 16. What lies outside of it is cut off.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..=16, and the difference has at most 16 bits"
)]
fn span(low: i64, high: i64) -> u16 {
    let low = low.clamp(0, 16);
    let end = high.saturating_add(1).clamp(low, 16);
    ((1_u32 << end) - (1_u32 << low)) as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Rng;

    /// Counts the edges east of a block, with exact numbers.
    fn is_inside(corners: &[[i32; 2]], x: i32, z: i32) -> bool {
        let mut inside = false;
        for (i, a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            let [ax, az, bx, bz] = [a[0] - x, a[1] - z, b[0] - x, b[1] - z].map(i64::from);
            let turn = ax * bz - bx * az;
            if turn == 0 && ax * bx + az * bz <= 0 {
                return true;
            }
            if (az > 0) != (bz > 0) && (turn > 0) == (bz > az) {
                inside = !inside;
            }
        }
        inside
    }

    fn within(random: &mut Rng, low: i32, high: i32) -> i32 {
        low + random.below(high.abs_diff(low) + 1).cast_signed()
    }

    #[test]
    fn all_three_views_equal_the_slow_version() {
        for seed in 0..60 {
            let mut random = Rng::new(seed);
            // Few different numbers give edges along the axes, repeated corners and corners on
            // edges.
            let grid = if seed % 2 == 0 { 1 } else { 9 };
            let corners: Vec<_> = (0..=seed % 9)
                .map(|_| [0; 2].map(|_: i32| within(&mut random, -20, 20) / grid * grid - 4))
                .collect();
            let polygon = Polygon::new(&corners).unwrap();
            let mut row = Row::default();
            for z in -32..32 {
                let spans = polygon.row(z, &mut row);
                assert!(
                    spans.windows(2).all(|two| two[0][1] + 1 < two[1][0]),
                    "seed {seed}, z {z}: {spans:?}"
                );
                for x in -32..32 {
                    let expected = is_inside(&corners, x, z);
                    let chunk = polygon.chunk(ChunkPos::new(x >> 4, z >> 4));
                    let bit = chunk[(z & 15).unsigned_abs() as usize] >> (x & 15) & 1 == 1;
                    let in_row = spans.iter().any(|&[a, b]| (a..=b).contains(&i64::from(x)));
                    assert_eq!(
                        (polygon.contains(x, z), bit, in_row),
                        (expected, expected, expected),
                        "seed {seed}, block {x} {z}"
                    );
                }
            }
        }
    }

    #[test]
    fn corners_beyond_every_world_do_not_overflow() {
        assert_eq!(Polygon::new(&[]), None);
        let (low, high) = (i32::MIN, i32::MAX);
        let all = Polygon::new(&[[low, low], [high, low], [high, high], [low, high]]).unwrap();
        assert!(all.contains(30_000_000, -30_000_000) && !all.contains(high, 0));
        assert_eq!(all.chunk(ChunkPos::new(0, 0)), [u16::MAX; 16]);
        assert_eq!(all.chunk(ChunkPos::new(high, low)), [0; 16]);
        assert_eq!(all.row(0, &mut Row::default()).len(), 1);
    }
}
