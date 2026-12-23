//! What the shared protection itself takes, with rules that permit everything.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use soulkit::pos::{BlockBox, BlockPos};
use soulkit_protect::{Action, BlockState, Case, Catalog, Ground, Spot, State, Subject, What, ask};

/// About as many states as the game has.
const STATES: u32 = 30_000;

/// Permits everything, but has something to say everywhere.
struct Open;

impl Ground for Open {
    type Why = ();
    type Spot<'a> = &'a Self;

    fn spot(&self, _: Action, _: BlockBox) -> Option<&Self> {
        Some(self)
    }
}

impl Spot for &Open {
    type Why = ();

    fn may(&self, _: &Case, _: &[BlockPos]) -> Result<(), ()> {
        Ok(())
    }

    fn sift(&self, _: &Case, _: &[BlockPos], _: impl FnMut(usize)) -> Result<(), ()> {
        Ok(())
    }
}

/// The names of states: one in eight is a half of a door, the others are blocks of no list.
fn states() -> Vec<String> {
    let state = |number| match number % 8 {
        0 => {
            let half = ["lower", "upper"][number as usize / 8 % 2];
            format!("minecraft:oak_door[facing=north,half={half},hinge=left,open=false]")
        }
        _ => format!("minecraft:stone_{number}[axis=y,lit=false]"),
    };
    (0..STATES).map(state).collect()
}

fn shared(c: &mut Criterion) {
    let states = states();
    let read = || Catalog::new(&states, |_| Some(vec!["minecraft:oak_door".to_owned()])).0;
    let (catalog, rules) = (State::new(read()), State::new(Open));
    let mut number = 0;
    let mut group = c.benchmark_group("shared");
    // S15: as the handler for breaking blocks does it.
    group.bench_function("permits_everything", |b| {
        b.iter(|| {
            number = (number + 7919) % STATES;
            let block = BlockState(number);
            let places = catalog
                .read()
                .halves(block, black_box(BlockPos::new(1, 2, 3)));
            let mut case = Case::new(Action::Break, What::Block(block));
            let who = || Subject::Player(1);
            ask::all(&**rules.read(), &mut case, places.as_slice(), who)
        });
    });
    group.sample_size(20);
    group.bench_function("read_catalog", |b| b.iter(read));
    group.finish();
}

criterion_group!(benches, shared);
criterion_main!(benches);
