//! What is sent comes back, and what is wrong names itself.

use std::cell::Cell;
use std::collections::BTreeMap;

use crate::testing::Interface as _;
use crate::{
    Bytes, Event, Function, Lines, Page, Places, Reason, Section, Shape, Unknown, Value, Wrong,
    record, section, words,
};
use soulkit::testing::{Reference, Rng};
use soulshale_plugin::calls::Data;
use soulshale_plugin::{BlockPos, BlockState, Uuid, data};

words! {
    /// What shall happen with an animal.
    pub enum Deed {
        /// It is washed.
        Wash = "wash",
        /// It moves to
        /// another cage.
        Move = "move",
    }
}

record! {
    /// One change of the zoo.
    pub struct Change {
        /// What happens.
        r#do: Deed,
        /// Where to.
        cage: Option<Shape>,
        /// The keeper; `null` for nobody. Missing: as before.
        keeper: Option<Option<Uuid>>,
    }
}

record! {
    /// A record with one of everything.
    #[non_exhaustive]
    pub struct Everything {
        /// The changes.
        changes: Vec<Change>,
        /// By name.
        by_name: BTreeMap<String, Change>,
        /// Prices.
        prices: BTreeMap<String, Option<f64>>,
        /// A place.
        at: BlockPos,
        /// Blocks.
        blocks: Section,
        /// Some of them.
        places: Places,
        /// A picture.
        picture: Bytes,
        /// Many.
        count: u64,
        /// Few.
        few: i8 = -3,
        /// How it goes on.
        mode: Deed = Deed::Move,
        /// Whether it is so.
        is_so: bool = true,
        /// Anything.
        any: Option<Data>,
    }
}

fn change(rng: &mut Rng) -> Change {
    let block = |rng: &mut Rng| BlockPos {
        x: number(rng),
        y: number(rng),
        z: number(rng),
    };
    Change {
        r#do: [Deed::Wash, Deed::Move][below(rng, 2)].clone(),
        cage: match below(rng, 3) {
            0 => None,
            1 => Some(Shape::Cuboid {
                world: "minecraft:the end".to_owned(),
                corners: [block(rng), block(rng)],
            }),
            _ => Some(Shape::Polygon {
                world: "my:zoo".to_owned(),
                heights: [-5, 9],
                corners: (0..3 + below(rng, 5))
                    .map(|_| [number(rng), number(rng)])
                    .collect(),
            }),
        },
        keeper: match below(rng, 3) {
            0 => None,
            1 => Some(None),
            _ => Some(Some(Uuid::from_u128(u128::from(rng.next_u64())))),
        },
    }
}

fn number(rng: &mut Rng) -> i32 {
    rng.below(u32::MAX).cast_signed()
}

fn below(rng: &mut Rng, end: usize) -> usize {
    rng.below(u32::try_from(end).unwrap()) as usize
}

fn section(rng: &mut Rng, states: usize) -> Section {
    Section::from_fn(|_| {
        let state = u32::try_from(below(rng, states)).unwrap();
        Some(BlockState(1000 + 3 * state))
    })
}

fn everything(rng: &mut Rng) -> Everything {
    let states = [1, 2, 40, 4096][below(rng, 4)];
    let mut places = Places::NONE;
    (0..100).for_each(|_| places.insert(below(rng, 5000)));
    let name = |rng: &mut Rng| format!("n {}", rng.next_u64());
    Everything {
        changes: (0..below(rng, 4)).map(|_| change(rng)).collect(),
        by_name: (0..below(rng, 4))
            .map(|_| (name(rng), change(rng)))
            .collect(),
        prices: (0..below(rng, 4))
            .map(|n| (name(rng), (n > 1).then_some(2.0)))
            .collect(),
        at: BlockPos { x: 1, y: -64, z: 0 },
        blocks: section(rng, states),
        places,
        picture: Bytes(rng.next_u64().to_le_bytes().to_vec()),
        count: rng.next_u64() >> 1,
        few: [-3, 100][below(rng, 2)],
        mode: [Deed::Move, Deed::Wash][below(rng, 2)].clone(),
        is_so: below(rng, 2) == 0,
        any: (below(rng, 2) == 0).then(|| data!([1, "two"])),
    }
}

/// Records cannot be compared, but what is sent of them can.
fn is_back<T: Value>(read: Result<T, Wrong>, value: T) {
    assert_eq!(read.map(T::into_data), Ok(value.into_data()));
}

fn sent(value: impl Value) -> Data {
    let size = value.size();
    let bytes = value.into_data().encode().unwrap();
    assert!(bytes.len() <= size, "{} bytes, not {size}", bytes.len());
    Data::decode(&bytes).unwrap()
}

#[test]
fn every_record_comes_back() {
    let mut rng = Rng::new(108);
    for _ in 0..200 {
        let all = everything(&mut rng);
        let data = sent(all.clone());
        for unknown in [Unknown::Refused, Unknown::Skipped] {
            is_back(Everything::read(&data, unknown), all.clone());
        }
    }
}

#[test]
fn what_is_missing_or_as_usual_is_not_sent() {
    let change = Change {
        r#do: Deed::Wash,
        cage: None,
        keeper: None,
    };
    assert_eq!(change.clone().into_data(), data!({ "do": "wash" }));
    let nobody = Change {
        keeper: Some(None),
        ..change.clone()
    };
    let data = data!({ "do": "wash", "keeper": Data::Null });
    assert_eq!(nobody.clone().into_data(), data);
    let read = Change::read(&data, Unknown::Refused);
    assert!(matches!(
        read,
        Ok(Change {
            keeper: Some(None),
            ..
        })
    ));
    // An optional value that is null is as good as missing.
    let data = data!({ "do": "wash", "cage": Data::Null });
    is_back(Change::read(&data, Unknown::Refused), change);
}

#[test]
fn a_wrong_field_names_itself() {
    let wrong = |data: &Data| {
        Change::read(data, Unknown::Refused)
            .unwrap_err()
            .to_string()
    };
    assert_eq!(wrong(&data!({})), "the field do: it is missing");
    assert_eq!(
        wrong(&data!({ "do": 5 })),
        "the field do: it is a whole number, not a word"
    );
    assert_eq!(
        wrong(&data!({ "do": "paint" })),
        "the field do: this version does not know \"paint\"; the words are wash, move"
    );
    assert_eq!(
        wrong(&data!({ "do": "wash", "cages": "" })),
        "the field cages: this version does not know it; the fields are do, cage, keeper"
    );
    assert_eq!(wrong(&data!([1])), "it is a list, not fields");
    let cage = |text: &str| wrong(&data!({ "do": "wash", "cage": text }));
    assert_eq!(
        cage("cuboid a 1,2 3"),
        "the field cage: the text describes no area"
    );
    assert_eq!(
        cage("sphere a 1,2,3 9"),
        "the field cage: this version does not know the area \"sphere\""
    );

    // Deep inside, too.
    let list = data!([
        data!({ "do": "wash" }),
        data!({ "do": "wash", "keeper": "me" })
    ]);
    let wrong = Vec::<Change>::read(&list, Unknown::Refused).unwrap_err();
    assert_eq!(wrong.field(), "[1].keeper");
    assert_eq!(
        wrong.clone().within("changes").to_string(),
        "the field changes[1].keeper: \"me\" is no UUID"
    );
    let named = data!({ "x": data!({ "do": "wash", "why": 1 }) });
    let wrong = BTreeMap::<String, Change>::read(&named, Unknown::Refused).unwrap_err();
    assert_eq!(wrong.field(), "x.why");
    // What somebody else sends does not break our lines.
    let wrong = Change::read(
        &Data::Fields([("a\nb".to_owned(), Data::Null)].into()),
        Unknown::Refused,
    );
    assert!(!wrong.unwrap_err().to_string().contains('\n'));
}

#[test]
fn what_a_later_version_says_more_is_passed_over() {
    let data = data!({ "do": "paint", "cage": "sphere a 1,2,3 9", "colour": "red" });
    let change = Change::read(&data, Unknown::Skipped).unwrap();
    assert_eq!(change.r#do, Deed::Other("paint".to_owned()));
    assert!(matches!(change.cage, Some(Shape::Other(kind)) if kind == "sphere"));
    assert_eq!(Reason::from("asleep").word(), "asleep");
}

#[test]
fn numbers_have_their_bounds() {
    assert_eq!(u8::read(&data!(255), Unknown::Refused), Ok(255));
    let wrong = u8::read(&data!(256), Unknown::Refused).unwrap_err();
    assert_eq!(wrong, Wrong::new("256 is not between 0 and 255"));
    assert!(u64::read(&data!(-1), Unknown::Refused).is_err());
    assert_eq!(u64::MAX.into_data(), Data::Int(i64::MAX));
    // Other languages write 5.0 as 5.
    assert_eq!(f64::read(&data!(5), Unknown::Refused), Ok(5.0));
    assert!(BlockPos::read(&data!([1, 2]), Unknown::Refused).is_err());
}

#[test]
fn damaged_bytes_are_refused_and_nothing_else() {
    let mut rng = Rng::new(7);
    for _ in 0..300 {
        let mut all = everything(&mut rng);
        // Otherwise nearly every change would hit the blocks.
        all.blocks = section(&mut rng, 1);
        all.places = Places::NONE;
        let mut bytes = all.into_data().encode().unwrap();
        for _ in 0..below(&mut rng, 4) {
            let at = below(&mut rng, bytes.len());
            bytes[at] = u8::try_from(below(&mut rng, 256)).unwrap();
        }
        bytes.truncate(bytes.len() - below(&mut rng, 3));
        read_all(&bytes);
        let noise: Vec<_> = (0..below(&mut rng, 60))
            .map(|_| u8::try_from(below(&mut rng, 256)).unwrap())
            .collect();
        read_all(&noise);
    }
}

fn read_all(bytes: &[u8]) {
    let _ = Lines::new(bytes).map(|lines| lines.iter().count());
    let Ok(data) = Data::decode(bytes) else {
        return;
    };
    for unknown in [Unknown::Refused, Unknown::Skipped] {
        if let Ok(all) = Everything::read(&data, unknown) {
            assert!(all.size() >= all.clone().into_data().encode().unwrap().len());
        }
        let _ = Vec::<Everything>::read(&data, unknown);
        let _ = Page::<Change>::read(&data, unknown);
    }
}

#[test]
fn sections_of_one_two_and_all_states_come_back() {
    let state = |at: usize, states: usize| BlockState(u32::try_from(at % states).unwrap() + 5);
    for states in [1, 2, 17, 4096] {
        let full = Section::from_fn(|at| Some(state(at, states)));
        let gaps = Section::from_fn(|at| (at % 3 > 0).then(|| state(at, states)));
        assert_eq!(full.palette().len(), states);
        assert_eq!((full.has_gaps(), gaps.has_gaps()), (false, true));
        // One state for all is a few bytes.
        assert_eq!(full.blocks().len(), if states == 1 { 0 } else { 8192 });
        for at in 0..section::BLOCKS {
            assert_eq!(full.get(at), Some(state(at, states)));
            assert_eq!(gaps.get(at), (at % 3 > 0).then(|| state(at, states)));
        }
        assert_eq!(full.get(section::BLOCKS), None);
        for one in [full, gaps] {
            let back = Section::read(&sent(one.clone()), Unknown::Refused);
            assert_eq!(back, Ok(one));
        }
    }
    let nothing = Section::from_fn(|_| None);
    assert_eq!(nothing, Section::unchanged());
    assert!(nothing.has_gaps() && nothing.get(0).is_none());
    assert_eq!(
        Section::read(&sent(nothing.clone()), Unknown::Refused),
        Ok(nothing)
    );
    assert_eq!(
        Section::from_fn(|_| Some(BlockState(5))),
        Section::of(BlockState(5))
    );
}

#[test]
fn a_section_of_the_wrong_form_is_refused() {
    let wrong = |palette: &[u32], blocks: Vec<u8>| {
        let wrong = Section::from_raw(palette.to_vec(), blocks).unwrap_err();
        wrong.to_string()
    };
    assert_eq!(
        wrong(&[1, 2], vec![0; 8190]),
        "the field blocks: 8190 bytes, not 8192"
    );
    assert_eq!(
        wrong(&[1, 2], vec![]),
        "the field blocks: 0 bytes, not 8192"
    );
    assert_eq!(
        wrong(&vec![1; 4097], vec![0; 8192]),
        "the field palette: 4097 states for 4096 blocks"
    );
    let mut blocks = vec![0; 8192];
    blocks[4000] = 2;
    assert_eq!(
        wrong(&[1, 2], blocks.clone()),
        "the field blocks: place 2 in a palette of 2"
    );
    assert!(Section::from_raw(vec![1, 2, 3], blocks).is_ok());
    assert!(Section::from_raw(vec![], vec![255; 8192]).is_ok());
    let short = Places::read(&Data::Bytes(vec![0; 511]), Unknown::Refused);
    assert_eq!(short.unwrap_err().to_string(), "511 bytes, not 512");
}

#[test]
fn a_long_list_has_no_gap_and_no_repetition_while_entries_come_and_go() {
    use std::ops::Bound::{Excluded, Unbounded};
    let name = |number: usize| format!("{number:05}");
    let animals = std::cell::RefCell::new(
        (0..1000)
            .map(|n| name(2 * n))
            .collect::<std::collections::BTreeSet<_>>(),
    );
    let parts = Cell::new(0);
    let all = Page::all(|after: Option<String>| {
        let part = parts.replace(parts.get() + 1);
        if let Some(after) = &after {
            // The one that was named goes, and others come before and behind it.
            let mut animals = animals.borrow_mut();
            animals.remove(after);
            animals.insert(name(2 * part + 1));
            animals.insert(name(1901));
        }
        let start = after.as_deref().map_or(Unbounded, Excluded);
        let animals = animals.borrow();
        let behind = animals.range::<str, _>((start, Unbounded)).cloned();
        Ok(Page::fill(behind, 64, String::clone))
    });
    let all = all.unwrap();
    assert!(all.is_sorted_by(|one, next| one < next), "{all:?}");
    let stayed = (0..1000).map(|n| name(2 * n));
    assert!(
        stayed
            .into_iter()
            .all(|name| all.binary_search(&name).is_ok())
    );
    assert!(all.contains(&name(1901)) && parts.get() == 16);
}

#[test]
fn a_part_of_a_list_has_its_bounds() {
    let long = "x".repeat(200_000);
    let fill = |count: usize, most| Page::fill(vec![long.clone(); count], most, |_| "x".to_owned());
    let page = fill(5, 100);
    assert_eq!((page.entries.len(), page.next.is_some()), (2, true));
    assert_eq!(fill(2, 100).next, None);
    // Whoever asks for none, or for one that is too long, still gets on.
    assert_eq!(fill(5, 0).entries.len(), 1);
    let huge = Page::fill(vec!["x".repeat(600_000); 2], 9, |_| String::new());
    assert_eq!(huge.entries.len(), 1);
    let empty = Page::fill(Vec::<String>::new(), 9, String::clone);
    assert_eq!((empty.entries.len(), &empty.next), (0, &None));
    assert_eq!(Page::read(&sent(page.clone()), Unknown::Refused), Ok(page));
    // A plugin that never comes to an end.
    let again = Page::all(|_| Ok(fill(2, 1)));
    assert!(again.unwrap_err().to_string().contains("again"));
}

#[test]
fn the_page_about_an_interface_comes_from_the_types() {
    const CHANGE: Function<Everything, Page<Change>> =
        Function::change("zoo.change", "Changes the zoo.");
    const LOOK: Function<(), Deed> = Function::open("zoo.look", "Looks.");
    const DONE: Event<Change> = Event::new("zoo:done", "An order is over.");
    let mut page = Reference::plain("Zoo", "Version 1.0.");
    page.function(&CHANGE);
    page.function(&LOOK);
    page.event(&DONE);
    let text = format!("{page:?}")
        .replace("\\n", "\n")
        .replace("\\\\", "\\");
    for line in [
        "### `zoo.change`",
        "Changes the zoo. Restricted. It changes something.",
        "| Field | Form | If missing | What it says |",
        "| `changes[].do` | a word | not allowed | What happens. |",
        "| `by-name.<name>.cage` | an area as text: `cuboid <world> x,y,z x,y,z` or \
         `poly2d <world> min-y max-y x,z x,z x,z …` |  | Where to. |",
        "| `few` | a whole number | `-3` | Few. |",
        "| `blocks.palette` | a list, each a whole number | not allowed | Numbers of block states, \
         at most 4096. None: all blocks stay as they are. |",
        "| `entries[].keeper` | a UUID as text |  | The keeper; `null` for nobody. Missing: as \
         before. |",
        "Looks. Open: every plugin may call it.",
        "Request: no fields.",
        "Answer: a word.",
        "Words; later versions may have more:",
        "Words of `do`; later versions may have more:",
        "- `move`: It moves to another cage.",
    ] {
        assert!(
            text.lines().any(|found| found == line),
            "{line}\nin\n{text}"
        );
    }
}
