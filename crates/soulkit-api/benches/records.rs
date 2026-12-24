//! What reading and writing the fields of a call takes, from the values of the caller to the answer
//! in its hand, without the server between them.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use soulkit_api::{Places, Section, Unknown, Value, record};
use soulshale_plugin::calls::Data;
use soulshale_plugin::{BlockPos, BlockState, Uuid};

record! {
    /// A small question.
    pub struct Question {
        /// Whom it is about.
        player: Option<Uuid>,
        /// The id of the world.
        world: String,
        /// The place.
        at: BlockPos,
    }
}

record! {
    /// A question about the blocks of a section.
    pub struct Fill {
        /// What stands there.
        now: Section,
        /// Which blocks are meant.
        places: Places,
    }
}

/// There and back, as both sides together do it.
#[allow(clippy::expect_used, reason = "nothing is measured if it fails")]
fn over<T: Value>(value: T, unknown: Unknown) -> T {
    let bytes = value.into_data().encode().expect("it is not deep");
    let data = Data::decode(&bytes).expect("it was just written");
    T::read(&data, unknown).expect("it has the right form")
}

fn calls(criterion: &mut Criterion) {
    let question = Question {
        player: Some(Uuid::from_u128(7)),
        world: "minecraft:overworld".to_owned(),
        at: BlockPos { x: 1, y: 64, z: -3 },
    };
    criterion.bench_function("call/three fields", |bencher| {
        bencher.iter(|| {
            let asked = over(black_box(question.clone()), Unknown::Refused);
            let answer = vec![asked.world];
            over(answer, Unknown::Skipped)
        });
    });
    let mixed = Section::from_fn(|at| Some(BlockState(u32::try_from(at % 7).unwrap_or(0))));
    let fill = Fill {
        now: mixed.clone(),
        places: Places::ALL,
    };
    criterion.bench_function("call/section each way", |bencher| {
        bencher.iter(|| {
            let asked = over(black_box(fill.clone()), Unknown::Refused);
            over(asked.now, Unknown::Skipped)
        });
    });
}

criterion_group!(benches, calls);
criterion_main!(benches);
