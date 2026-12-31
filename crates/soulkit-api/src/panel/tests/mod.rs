//! The rules the interface grows by, and whether the test kit finds mistakes.

use std::collections::BTreeMap;
use std::sync::Mutex;

use soulkit::testing::Rng;
use soulshale_plugin::calls::Data;
use soulshale_plugin::data;

use self::shop::{FLAWS, Flaw, Shop};
use super::testing::{Trial, other, with_unknown};
use super::*;
use crate::{Fault, Reason, Unknown, Value, Version};

mod lock;
mod recorded;
mod shop;

fn trial(shop: &Shop) -> Trial<'_> {
    Trial::new(shop)
        .settled(|| shop.save())
        .full_disk(|is_full| shop.fill_disk(is_full))
        .by_hand("shop", None, "price", || shop.edit_price())
}

#[test]
fn an_owner_written_by_hand_passes() {
    let shop = Shop::new(Flaw::None);
    let tried = trial(&shop).run();
    assert_eq!(
        (tried.pages, tried.values, tried.objects, tried.secrets),
        (2, 2, 1, 1)
    );
}

#[test]
fn the_kit_leaves_the_values_as_they_were_and_secrets_alone_if_told_so() {
    let read = |shop: &Shop| {
        let answer = shop.answer("read", &Read::new("shop", None).into_data());
        let values = answer.field("values").cloned().unwrap();
        let of = |path: &str, name: &str| values.field(path)?.field(name).cloned();
        (of("price", "value"), of(shop::PASSWORD, "version"))
    };
    let shop = Shop::new(Flaw::None);
    let before = read(&shop);
    let tried = trial(&shop).secrets(false).run();
    assert_eq!((tried.values, tried.secrets), (2, 0));
    assert_eq!(read(&shop), before);
    assert_eq!(trial(&shop).run().secrets, 1);
    let after = read(&shop);
    assert!(after.0 == before.0 && after.1 != before.1, "{after:?}");
}

#[test]
fn the_kit_finds_every_mistake() {
    let missed: Vec<_> = FLAWS
        .into_iter()
        .filter(|flaw| trial(&Shop::new(*flaw)).faults().is_empty())
        .collect();
    assert_eq!(missed, []);
}

/// Something no version knows, up to three levels deep.
fn strange(random: &mut Rng, level: u32) -> Data {
    match random.below(if level < 3 { 7 } else { 5 }) {
        0 => Data::Null,
        1 => Data::Bool(random.below(2) == 1),
        2 => Data::Int(random.next_u64().cast_signed()),
        // With the point, which must not get lost.
        3 => Data::Float(f64::from(random.below(9))),
        4 => Data::Text(format!("strange-{}", random.below(99))),
        5 => Data::List(
            (0..random.below(4))
                .map(|_| strange(random, level + 1))
                .collect(),
        ),
        _ => Data::Fields(
            (0..random.below(4))
                .map(|n| (format!("strange-{n}"), strange(random, level + 1)))
                .collect(),
        ),
    }
}

/// Adds unknown fields at random places. Names a person chooses are such a place as well, so
/// values by their paths are left alone.
fn sprinkle(random: &mut Rng, data: &mut Data) {
    match data {
        Data::List(all) => all.iter_mut().for_each(|one| sprinkle(random, one)),
        Data::Fields(fields) => {
            let is_by_path = |name: &str| matches!(name, "values" | "before" | "set" | "gone");
            for (name, one) in fields.iter_mut() {
                if !is_by_path(name) {
                    sprinkle(random, one);
                } else if let Data::Fields(all) = one {
                    for one in all.values_mut() {
                        sprinkle(random, one);
                    }
                }
            }
            if random.below(2) == 0 {
                fields.insert(format!("later-{}", random.below(5)), strange(random, 0));
            }
        }
        _ => {}
    }
}

/// A reader that hears more than it knows.
fn hears_more<T>(shop: &Shop, seed: u64, ask: impl FnOnce(&Reader<'_>) -> T) -> T {
    let random = Mutex::new(Rng::new(seed));
    let hears = |function: &str, request| {
        let mut answer = shop.answer(function, &request);
        sprinkle(&mut random.lock().unwrap(), &mut answer);
        Ok(answer)
    };
    ask(&Reader::new(hears, Asked::by(Person::new(Asks::Console))))
}

#[test]
fn unknown_fields_in_answers_are_passed_over_and_kept_in_descriptions() {
    let shop = Shop::new(Flaw::None);
    for seed in 0..200 {
        let (description, page, values) = hears_more(&shop, seed, |reader| {
            let read = reader.read_all("shop", None).unwrap();
            (
                reader.describe().unwrap(),
                reader.page("shop").unwrap(),
                read,
            )
        });
        assert_eq!(description.pages.len(), 2);
        assert_eq!(values.values["price"].value, Some(data!(10)));
        let fields = page.values();
        assert_eq!(fields.len(), 5);
        // What nobody knows goes on to the next side as it came.
        for block in &page.blocks {
            let sent = block.clone().into_data();
            let read = Block::read(&sent, Unknown::Skipped).unwrap();
            assert_eq!(read.into_data(), sent);
        }
        let done = hears_more(&shop, seed, |reader| {
            let seen = reader.read_all("shop", None).unwrap().values["open"].clone();
            let new = data!(seen.value != Some(data!(true)));
            let change = Change::on("shop", None).set("open", new, seen.version);
            reader
                .apply(Apply::new(format!("seed-{seed}"), vec![change]))
                .unwrap()
        });
        assert!(
            matches!(done, Outcome::Done { saved: true, .. }),
            "{done:?}"
        );
    }
}

#[test]
fn a_request_with_anything_unknown_is_refused_and_a_hint_is_not() {
    fn check<Q: Value>(request: Q, places: usize) {
        let asked = Asked::by(Person::new(Asks::Agent)).and_can("later-1");
        let request = asked.sign(request);
        assert!(Asked::read::<Q>(&request).is_ok());
        let (_, bare) = Asked::split(&request);
        let all = with_unknown(&bare);
        assert_eq!(all.len(), places);
        for (place, request) in all {
            let refused = Asked::read::<Q>(&request).err();
            let refused = refused.unwrap_or_else(|| panic!("{place}"));
            assert_eq!(refused.reason, Reason::NotUnderstood);
            let field: String = refused.get("field").unwrap();
            assert!(field.ends_with("later"), "{place}: {field}");
        }
    }
    let seen = || Version::none();
    let set = Change::on("a", None).set("b", 1, seen()).unset("c", seen());
    let make = Change::on("a", Some("b")).make(BTreeMap::from([("c".to_owned(), data!(1))]));
    check(
        PageAsk {
            page: "a".to_owned(),
        },
        1,
    );
    check(Read::new("a", Some("b")), 1);
    let mut list = List::new("a");
    (list.sort, list.r#where) = (vec![Sort::by("b")], vec![Where::is("b", 1)]);
    check(list, 3);
    check(Options::new("a", "b"), 1);
    // The request, the change, and the value in it.
    check(Apply::new("1", vec![set.clone()]), 3);
    check(
        Check {
            changes: vec![make],
        },
        2,
    );
    check(Order::new("1"), 1);
    check(Press::new("1", "a", "b"), 1);
    // The request, and the first of the objects.
    check(Press::new("1", "a", "b").objects([("c", seen())]), 2);

    let wrong_word = data!({ "id": "1", "changes": vec![data!({ "page": "a", "swap": "b" })] });
    let refused = Asked::read::<Apply>(&wrong_word).unwrap_err();
    assert_eq!(
        refused.get::<String>("field").as_deref(),
        Some("changes[0].swap")
    );
}

#[test]
fn an_unknown_somebody_is_a_guest() {
    for by in [
        data!({ "kind": "spirit", "name": "x" }),
        data!("nobody"),
        Data::Null,
    ] {
        let (asked, _) = Asked::split(&data!({ "_by": by, "page": "a" }));
        assert_eq!(asked.by.kind, Asks::Guest);
    }
    let (asked, rest) = Asked::split(&data!({ "page": "a", "_can": 7, "_limits": "many" }));
    assert_eq!((asked.by.kind, asked.can.len()), (Asks::Guest, 0));
    assert_eq!(rest, data!({ "page": "a" }));
}

#[test]
fn every_kind_of_answer_has_a_meaning() {
    let read = |answer: Data| Outcome::<Data>::read(Ok(answer));
    let none: Vec<Data> = Vec::new();
    // In this order, whatever else there is.
    let all = data!({
        "refused": "later-reason", "ask": "confirm", "order": "1", "done": none.clone(), "text": "x",
    });
    let Data::Fields(mut left) = all else {
        unreachable!();
    };
    let refused = read(Data::Fields(left.clone())).unwrap_err();
    assert_eq!(
        refused.refused().unwrap().reason,
        Reason::Other("later-reason".to_owned())
    );
    left.remove("refused");
    assert_eq!(
        read(Data::Fields(left.clone())),
        Ok(Outcome::Ask("x".to_owned()))
    );
    left.remove("ask");
    assert_eq!(
        read(Data::Fields(left.clone())),
        Ok(Outcome::Order("1".to_owned()))
    );
    left.remove("order");
    let done = read(Data::Fields(left)).unwrap();
    // Not said to be on the disk, so it is not.
    assert!(matches!(done, Outcome::Done { saved: false, .. }));

    // A refusal, even if nobody can read the reason.
    assert!(matches!(
        read(data!({ "refused": 7 })),
        Err(Fault::Refused(_))
    ));
    // A question nobody here can ask: nothing has happened.
    let question = read(data!({ "ask": "two-people", "text": "Who else?" })).unwrap_err();
    assert_eq!(question.refused().unwrap().text, "Who else?");
    // It may have happened.
    for answer in [data!({ "planned": "friday" }), Data::Null] {
        assert_eq!(read(answer), Ok(Outcome::Unclear));
    }
    let unreadable = Outcome::<Vec<Changed>>::read(Ok(data!({ "done": 7 })));
    assert!(matches!(unreadable, Ok(Outcome::Unclear)));
    assert!(matches!(
        Checked::read(Ok(data!({ "planned": 1 }))),
        Ok(Checked::Unknown)
    ));
    let progress = Progress::read(&data!({ "end": "postponed" }), Unknown::Skipped).unwrap();
    assert_eq!(progress.end, Some(End::Other("postponed".to_owned())));
}

#[test]
fn an_unknown_word_never_allows_more() {
    let field = Block::field("a", "A", Shape::yes_no());
    let normal = field.clone().mark(Mark::Normal);
    let nobody = |_: &str| false;
    assert_eq!(field.power(), Mark::Power);
    assert_eq!(field.clone().mark("harmless".into()).power(), Mark::Power);
    assert_eq!(field.clone().with("mark", 7).power(), Mark::Power);
    assert!(normal.can_be_changed(nobody));
    assert!(!field.clone().mark(Mark::Locked).can_be_changed(|_| true));
    let private = field.clone().mark(Mark::Private).needs_to_change(NOBODY);
    assert!(private.is_locked() && !private.can_be_changed(|_| true));
    let read_only = normal.clone().needs_to_change("two-people");
    assert!(read_only.can_be_seen(nobody) && !read_only.can_be_changed(nobody));
    let hidden = normal.clone().needs_to_see("in-the-game");
    assert!(!hidden.can_be_seen(nobody) && !hidden.can_be_changed(nobody));
    // A list nobody can read counts as one unknown word.
    assert!(!normal.clone().with("needs-to-see", 7).can_be_seen(nobody));
    assert!(normal.with("secret", "later".to_owned()).is_secret());
    let page = PageInfo::new("a", "A");
    assert!(page.allows(&Verb::Change) && !page.allows(&Verb::Remove));
    let mut later = page;
    later.verbs = vec![Verb::Other("merge".to_owned())];
    assert!(!later.allows(&Verb::Other("merge".to_owned())));
}

#[test]
fn an_unknown_block_or_shape_is_drawn_as_something_simpler() {
    let knows = |kind: &str| ["field", "section", "table"].contains(&kind);
    let times = Shape::list(Shape::text(1, Some(9)), 5);
    let calendar = Block::new("calendar", "opening")
        .title("Opening hours")
        .with("path", "opening".to_owned())
        .with("shape", Shape::new("times").or_else(times));
    let drawn = calendar.drawn(knows).unwrap();
    assert_eq!((drawn.kind(), drawn.path()), ("field", Some("opening")));
    assert!(drawn.can_be_changed(|_| false));
    assert!(drawn.check(&data!(vec!["8-12"])).is_ok());

    let table = Block::table("simple", [Column::new("a", "A", Shape::yes_no())]);
    let tree = Block::new("tree", "all").title("All").or_else(table);
    let drawn = tree.drawn(knows).unwrap();
    assert_eq!(
        (drawn.kind(), drawn.get::<String>("title")),
        ("table", Some("All".to_owned()))
    );
    // Around in a circle, or nothing to go by.
    assert!(Block::new("dial", "a").drawn(knows).is_none());
    // What is in an unknown shape can only be shown.
    let odd = Block::field("a", "A", Shape::new("times")).mark(Mark::Normal);
    assert!(!odd.can_be_changed(|_| true));
    assert!(verify_page(&PageText::new(vec![odd, tree]), &Limits::new()).is_ok());
}

/// A shape with kinds of a later version in it, and a value for it.
fn later_shape(random: &mut Rng, level: u32) -> (Shape, Data) {
    match random.below(if level < 3 { 6 } else { 3 }) {
        0 => (
            Shape::new(format!("later-{}", random.below(3))),
            strange(random, 1),
        ),
        1 => (Shape::whole(0, 9), Data::Int(random.below(9).into())),
        2 => (Shape::text(0, None), Data::Text("known".to_owned())),
        3 => {
            let (of, value) = later_shape(random, level + 1);
            (
                Shape::list(of, 9),
                Data::List(vec![value; random.below(3) as usize + 1]),
            )
        }
        4 => {
            let (of, value) = later_shape(random, level + 1);
            (
                Shape::map(of, 9),
                data!({ "somebody": value.clone(), "else": value }),
            )
        }
        _ => {
            let parts = ["a", "b", "c"].map(|name| (name, later_shape(random, level + 1)));
            let (mut fields, mut value) = (Vec::new(), BTreeMap::new());
            for (name, (shape, one)) in parts {
                fields.push(Part::new(name, shape));
                value.insert(name.to_owned(), one);
            }
            if random.below(2) == 0 {
                value.insert("unlisted".to_owned(), strange(random, 1));
            }
            (Shape::record(fields), Data::Fields(value))
        }
    }
}

/// Changes one thing this version does not know; answers whether there was one.
fn lose(shape: &Shape, value: &mut Data) -> bool {
    match (shape.usable().map(|shape| shape.kind()), value) {
        (None, value) => {
            *value = data!("lost");
            true
        }
        (Some(Kind::List { of, .. }), Data::List(all)) => all.iter_mut().any(|one| lose(&of, one)),
        (Some(Kind::Map { of, .. }), Data::Fields(all)) => {
            all.values_mut().any(|one| lose(&of, one))
        }
        (Some(Kind::Record { fields }), Data::Fields(all)) => {
            all.remove("unlisted").is_some()
                || fields.iter().any(|part| {
                    all.get_mut(&part.name)
                        .is_some_and(|one| lose(&part.shape, one))
                })
        }
        _ => false,
    }
}

#[test]
fn a_part_nobody_knows_survives_a_change_beside_it_or_the_change_is_stopped() {
    let mut random = Rng::new(4);
    let mut lost_once = 0;
    for _ in 0..3000 {
        let (shape, value) = later_shape(&mut random, 0);
        assert!(shape.check(&value).is_ok(), "{shape:?}: {value:?}");
        assert_eq!(shape.check_kept(Some(&value), &value), Ok(()));
        if let Some(new) = other(&shape, Some(&value)) {
            assert_eq!(
                shape.check_kept(Some(&value), &new),
                Ok(()),
                "{shape:?}: {new:?}"
            );
        }
        let mut lossy = value.clone();
        if lose(&shape, &mut lossy) {
            lost_once += 1;
            assert!(
                shape.check_kept(Some(&value), &lossy).is_err(),
                "{shape:?}: {lossy:?}"
            );
        }
    }
    assert!(lost_once > 1000);
}

#[test]
fn records_move_with_the_parts_nobody_knows() {
    let shape = Shape::list(
        Shape::record([
            Part::new("name", Shape::text(1, None)),
            Part::new("times", Shape::new("times")),
        ]),
        9,
    );
    let door = |name: &str, times: f64| data!({ "name": name, "times": times });
    let old = Data::List(vec![door("a", 1.0), door("b", 2.0)]);
    let kept = |new: Vec<Data>| shape.check_kept(Some(&old), &Data::List(new));
    assert!(kept(vec![door("b", 2.0), door("a", 1.0)]).is_ok());
    assert!(kept(vec![door("renamed", 1.0)]).is_ok());
    assert!(kept(vec![door("a", 1.0), door("copy", 1.0)]).is_ok());
    // A number that has lost its point is another one for some owners.
    assert!(kept(vec![data!({ "name": "a", "times": 1 })]).is_err());
    let wrong = kept(vec![door("a", 1.0), data!({ "name": "new" })]).unwrap_err();
    assert_eq!(wrong.field(), "[1]");

    // A part that may be missing: a new record can do without, and none may lose it.
    let times = Part::new("times", Shape::new("times")).optional();
    let shape = Shape::list(
        Shape::record([Part::new("name", Shape::text(1, None)), times]),
        9,
    );
    let kept = |new: Vec<Data>| shape.check_kept(Some(&old), &Data::List(new));
    let bare = |name: &str| data!({ "name": name });
    assert!(kept(vec![door("a", 1.0), door("b", 2.0), bare("new")]).is_ok());
    assert!(kept(vec![door("a", 1.0)]).is_ok());
    assert!(kept(vec![door("a", 1.0), bare("b")]).is_err());
}

#[test]
fn the_reader_stops_what_the_page_does_not_allow() {
    let shop = Shop::new(Flaw::None);
    let reader = Reader::new(
        |name, request| Ok(shop.answer(name, &request)),
        Asked::default(),
    );
    let fields = reader.page("shop").unwrap().values();
    let mut now = reader.read_all("shop", None).unwrap().values;
    let verify = |change: Change, now: &BTreeMap<String, Stamped>| {
        Reader::verify(&change, &fields, now).map_err(|wrong| wrong.field().to_owned())
    };
    let shop = || Change::on("shop", None);
    let seen = now["price"].version.clone();
    assert_eq!(verify(shop().set("price", 5, seen.clone()), &now), Ok(()));
    assert_eq!(
        verify(shop().set("price", 500, seen.clone()), &now),
        Err("price".to_owned())
    );
    assert_eq!(
        verify(shop().set("prize", 5, seen.clone()), &now),
        Err("prize".to_owned())
    );
    assert_eq!(
        verify(shop().unset("price", seen.clone()), &now),
        Err("price".to_owned())
    );
    // One that was too long to be sent is never written back.
    let price = now.get_mut("price").unwrap();
    (price.value, price.long) = (None, Some(5_000_000));
    assert_eq!(
        verify(shop().set("price", 5, seen), &now),
        Err("price".to_owned())
    );
    assert_eq!(verify(shop(), &now), Err(String::new()));
}

#[test]
fn a_later_field_goes_only_to_an_owner_that_knows_it() {
    let shop = Shop::new(Flaw::None);
    let asked = Mutex::new(0);
    let ask = |name: &str, request: Data| {
        *asked.lock().unwrap() += 1;
        Ok(shop.answer(name, &request))
    };
    let old = Reader::new(ask, Asked::default());
    let not_sent = |refused: Fault| {
        assert_eq!(refused.refused().unwrap().reason, Reason::NotUnderstood);
        assert_eq!(*asked.lock().unwrap(), 0);
    };
    let mut list = List::new("animals");
    list.skip = Some(1);
    not_sent(old.list(list.clone()).unwrap_err());
    let press = Press::new("1", "shop", "prices").file("file-1");
    not_sent(old.press(press).unwrap_err());
    let seen = |version: &str| version.parse::<Version>().unwrap();
    let feed = |version: &str| {
        Press::new(version, "animals", "feed").objects([("max", seen(version)), ("eve", seen("1"))])
    };
    not_sent(old.press(feed("3")).unwrap_err());
    let mut typed = Read::new("shop", None);
    typed.with = Some([("price".to_owned(), 7.into())].into());
    not_sent(old.read(typed.clone()).unwrap_err());
    let can = ABILITIES.map(|(.., ability)| ability.to_owned()).to_vec();
    let new = Reader::new(ask, Asked::default()).owner_can(can);
    // By kind and weight, as the table says.
    assert_eq!(new.list(list).unwrap().rows[0].object, "leo");
    assert_eq!(
        new.read(typed).unwrap().values["twice"].value,
        Some(14.into())
    );
    let Ok(Outcome::Done { done, .. }) = new.press(feed("3")) else {
        panic!("not fed")
    };
    let each = done.objects.unwrap();
    assert_eq!(
        (each[0].refused.clone(), each[0].version.clone()),
        (None, Some(seen("5")))
    );
    assert_eq!(each[1].refused, Some(Reason::NotFound));
}

#[test]
fn a_page_with_a_mistake_is_not_shown() {
    let limits = Limits::new();
    let field = |path: &str| Block::field(path, "A", Shape::yes_no());
    let page = |blocks: Vec<Block>| {
        let checked = verify_page(&PageText::new(blocks), &limits);
        checked.map_err(|wrong| wrong.to_string())
    };
    assert_eq!(page(vec![field("a"), field("b")]), Ok(()));
    let twice = page(vec![field("a"), Block::section("s", "S", [field("a")])]).unwrap_err();
    assert_eq!(twice, "the field blocks.s.a: another block has this id");
    for wrong in [
        Block::field("a", "A", Shape::whole(3, 2)),
        Block::field("a", "A", Shape::word([])),
        Block::field("a", "A", Shape::new("list")),
        Block::field(
            "a",
            "A",
            Shape::list(Shape::text(0, None).with("secret", true), 3),
        ),
        field("a").default(7),
        field("a").secret().default(true),
        Block::new("field", "a"),
        Block::new("section", "a"),
        Block::table("a", []).for_chosen([Block::button("a", "Feed")]),
        Block::table("a", []).for_chosen([Block::new("button", "b")]),
        Block::table("a", []).with("chosen", true),
        field(&"a".repeat(MOST_PATH + 1)),
    ] {
        assert!(page(vec![wrong.clone()]).is_err(), "{wrong:?}");
    }
    let mut deep = field("a");
    for level in 0..MOST_LEVELS {
        deep = Block::section(format!("s{level}"), "S", [deep]);
    }
    assert!(page(vec![deep]).is_err());
    assert!(page((0..401).map(|n| field(&n.to_string())).collect()).is_err());
    let mut more = Limits::new();
    more.blocks = Some(500);
    let many = PageText::new((0..401).map(|n| field(&n.to_string())).collect());
    assert!(verify_page(&many, &more).is_ok());
    // Nobody can take less than everybody does.
    more.blocks = Some(1);
    assert_eq!(more.most().blocks, 400);

    let two = Description::new(vec![PageInfo::new("a", "A"), PageInfo::new("a", "B")]);
    assert!(verify(&two, &limits).is_err());
    assert!(verify(&Description::new(vec![PageInfo::new("A b", "A")]), &limits).is_err());
}

#[test]
fn a_shape_comes_from_the_type() {
    crate::record! {
        /// An animal.
        struct Animal {
            /// Its name.
            name: String,
            /// What it weighs.
            weight: Option<u32>,
            /// Its friends.
            friends: Vec<String> = Vec::new(),
        }
    }
    let Kind::Record { fields } = Shape::of::<Animal>().kind() else {
        panic!("no record");
    };
    let told: Vec<_> = fields
        .iter()
        .map(|part| (&*part.name, part.shape.name(), part.optional))
        .collect();
    assert_eq!(
        told,
        [
            ("friends", "list", true),
            ("name", "text", false),
            ("weight", "whole", true)
        ]
    );
    let lion = Animal {
        name: "Leo".to_owned(),
        weight: None,
        friends: Vec::new(),
    };
    assert_eq!(Shape::of::<Animal>().check(&lion.into_data()), Ok(()));
}

#[test]
fn digits_behind_the_point_are_counted_as_they_are_written() {
    let price = Shape::decimal(0.0, 9.0).with("decimals", 2);
    for (value, fits) in [(5.0, true), (0.29, true), (1.1, true), (1.234, false)] {
        assert_eq!(price.check(&Data::Float(value)).is_ok(), fits, "{value}");
    }
    assert!(price.check(&Data::Int(5)).is_ok());
}

#[test]
fn a_condition_nobody_knows_hides_nothing() {
    let now = |path: &str| (path == "a").then(|| data!(1));
    let later = When::read(&data!({ "moon": "full" }), Unknown::Skipped).unwrap();
    let (yes, no) = (When::is("a", [1]), When::is("a", [2]));
    assert!(yes.holds(now) && !no.holds(now) && later.holds(now));
    assert!((!later.clone()).holds(now) && !(!yes.clone()).holds(now));
    assert!(yes.clone().and(later.clone()).holds(now) && yes.clone().or(no.clone()).holds(now));
    // Whatever the unknown one means, this cannot hold.
    assert!(!no.clone().and(later.clone()).holds(now) && no.or(later).holds(now));
}

#[test]
fn a_refusal_names_as_many_places_as_fit() {
    let places = |count: usize| {
        (0..count)
            .map(|index| At::new(index).text("x".repeat(1000)))
            .collect()
    };
    let few = Refused::new(Reason::Invalid, "no").at_places(places(3));
    assert_eq!((few.places().len(), few.get::<u32>("left-out")), (3, None));
    let many = Refused::new(Reason::Invalid, "no").at_places(places(1000));
    let named = u32::try_from(many.places().len()).unwrap();
    assert!(named > 200 && many.get::<u32>("left-out") == Some(1000 - named));
}

#[test]
fn an_owner_checks_everything_a_shape_says() {
    let place = |world: &str| data!({ "x": 1, "y": 2.5, "z": 3, "world": world });
    let part = Shape::record([Part::new("a", Shape::yes_no())]);
    let area = "cuboid minecraft:overworld 1,64,-3 9,70,4";
    for (shape, right, wrong) in [
        (
            Shape::decimal(0.0, 9.0).decimals(2),
            data!(1.23),
            data!(1.234),
        ),
        (Shape::id(None), data!("stone"), data!("a stone")),
        (Shape::world(), data!("minecraft:overworld"), data!("")),
        (Shape::color(true), data!("#e6b04a bold"), data!("golden")),
        (Shape::color(false), data!("red"), data!("red bold")),
        (Shape::area(), data!(area), data!("cuboid here")),
        (
            Shape::position(),
            place("minecraft:overworld"),
            place("Not So"),
        ),
        (
            Shape::list(part, 2),
            data!([data!({ "a": true })]),
            data!([data!({ "a": true, "b": 1 })]),
        ),
    ] {
        assert_eq!(shape.check_own(&right), Ok(()), "{shape:?}");
        assert!(shape.check_own(&wrong).is_err(), "{shape:?}");
    }
    // A panel lets through what a later version may know.
    let part = Shape::record([Part::new("a", Shape::yes_no())]);
    assert_eq!(part.check(&data!({ "a": true, "b": 1 })), Ok(()));
}
