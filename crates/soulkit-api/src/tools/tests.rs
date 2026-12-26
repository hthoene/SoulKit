//! What an agent sees is what the plugin has described, and nothing wrong gets through.

use std::collections::BTreeMap;

use serde_json::json;
use soulshale_plugin::{BlockPos, Uuid, data};

use super::*;
use crate::{Bytes, Reason};

crate::words! {
    /// How something is paid.
    enum Pay {
        /// With coins.
        Coins = "coins",
        /// With gems.
        Gems = "gems",
    }
}

crate::record! {
    /// Something in the shop.
    struct Ware {
        /// The item, for example
        /// `minecraft:diamond`.
        item: String,
        /// How many.
        count: u8 = 1,
        /// What one costs.
        coins: Option<f64>,
        /// How it is paid.
        pay: Pay = Pay::Coins,
        /// Who sells it; `null` for nobody. Missing: as before.
        seller: Option<Option<Uuid>>,
        /// Where it stands.
        at: Option<BlockPos>,
        /// Its picture.
        picture: Option<Bytes>,
        /// Prices of others.
        others: BTreeMap<String, Vec<i64>> = BTreeMap::new(),
    }
}

fn ware() -> Ware {
    Ware {
        item: "minecraft:diamond".to_owned(),
        count: 3,
        coins: Some(12.0),
        pay: Pay::Gems,
        seller: Some(None),
        at: Some(BlockPos { x: 1, y: -64, z: 9 }),
        picture: Some(Bytes(vec![0, 255, 7, 9])),
        others: [("a b".to_owned(), vec![1, i64::MAX])].into(),
    }
}

fn price() -> Tool {
    Tool::read("price", "What an item costs.").of::<Ware, ()>()
}

fn described(tools: Vec<Tool>) -> Description {
    Description {
        tools,
        guide: None,
        resources: Vec::new(),
        prompts: Vec::new(),
        events: Vec::new(),
    }
}

/// What a plugin answers to `describe`, read by another one.
fn offered(tools: Vec<Data>) -> Offered {
    Offered::read(&data!({ "tools": tools }), Unknown::Skipped).unwrap()
}

#[test]
fn a_schema_says_what_the_record_says() {
    let schema = Schema::of::<Ware>();
    assert_eq!(schema.verify(), Ok(()));
    let json = json::from_data(schema.data().clone());
    assert_eq!(json["required"], json!(["item"]));
    assert_eq!(json["additionalProperties"], json!(false));
    assert_eq!(
        json["properties"]["item"],
        json!({ "type": "string", "description": "The item, for example `minecraft:diamond`." })
    );
    assert_eq!(
        json["properties"]["count"],
        json!({ "type": "integer", "minimum": 0, "maximum": 255, "default": 1, "description": "How many." })
    );
    assert_eq!(
        json["properties"]["pay"],
        json!({
            "type": "string",
            "enum": ["coins", "gems"],
            "default": "coins",
            "description": "How it is paid. coins: With coins. gems: With gems.",
        })
    );
    assert_eq!(
        json["properties"]["seller"]["type"],
        json!(["string", "null"])
    );
    assert_eq!(json["properties"]["coins"]["type"], json!("number"));
}

#[test]
fn a_record_goes_through_json_and_back() {
    let sent = ware().into_data();
    let text = json::from_data(sent.clone()).to_string();
    assert!(text.contains(r#""picture":"AP8HCQ==""#), "{text}");
    let back = json::to_data(serde_json::from_str(&text).unwrap()).unwrap();
    assert_eq!(Schema::of::<Ware>().check(&back), Ok(sent));
}

#[test]
fn numbers_and_null_come_as_the_function_wants_them() {
    let check = |json| Schema::of::<Ware>().check(&json::to_data(json).unwrap());
    let wanted = data!({ "item": "x", "count": 2, "coins": 5.0, "seller": Data::Null });
    assert_eq!(
        check(json!({ "item": "x", "count": 2.0, "coins": 5, "seller": null, "at": null })),
        Ok(wanted)
    );
    let wrong = |json| check(json).unwrap_err().to_string();
    assert_eq!(wrong(json!({})), "the field item: it is missing");
    assert_eq!(
        wrong(json!({ "item": null })),
        "the field item: it is nothing, not a text"
    );
    assert_eq!(
        wrong(json!({ "item": "x", "count": 2.5 })),
        "the field count: it is a number with a point, not a whole number"
    );
    assert_eq!(
        wrong(json!({ "item": "x", "count": 256 })),
        "the field count: 256 is more than 255"
    );
    assert_eq!(
        wrong(json!({ "item": "x", "pay": "gold" })),
        "the field pay: it is \"gold\", not one of \"coins\", \"gems\""
    );
    assert_eq!(
        wrong(json!({ "item": "x", "at": [1, 2] })),
        "the field at: 2 entries is less than 3"
    );
    assert_eq!(
        wrong(json!({ "item": "x", "others": { "a": [1, "b"] } })),
        "the field others.a[1]: it is a text, not a whole number"
    );
    assert_eq!(
        wrong(json!({ "item": "x", "picture": "%" })),
        "the field picture: it is no base64"
    );
    let unknown = wrong(json!({ "item": "x", "colour": 1 }));
    assert!(unknown.starts_with("the field colour: it does not exist; the fields are at, "));
    assert!(json::to_data(json!({ "a": [u64::MAX] })).is_err());
}

#[test]
fn base64_is_that_of_the_standard() {
    for (bytes, text) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foobar", "Zm9vYmFy"),
    ] {
        let json = json::from_data(Data::bytes(bytes));
        assert_eq!(json, json!(text));
        for text in [text, text.trim_end_matches('=')] {
            assert_eq!(json::unbase64(text), Ok(bytes.into()));
        }
    }
    assert!(json::unbase64("Zm9vY").is_err());
}

#[test]
fn a_description_comes_back_and_what_is_missing_is_safe() {
    let tool = price().title("Price").foreign().needs("see.private");
    let read = offered(vec![tool.clone().into_data()]);
    assert_eq!(read.left_out, []);
    assert_eq!(read.tools[0].clone().into_data(), tool.into_data());

    // As short as an author can write it. Later versions may say more.
    let short = data!({ "name": "stop", "text": "Stops it.", "colour": "red" });
    let read = offered(vec![
        short,
        data!({ "name": "go", "text": "Goes.", "class": "wild" }),
    ]);
    assert_eq!(read.left_out, []);
    for tool in &read.tools {
        assert_eq!(
            (&tool.class, tool.access()),
            (&Class::Danger, Access::Change)
        );
        assert!(tool.input.check(&data!({ "a": 1 })).is_err());
    }
}

#[test]
fn one_mistake_costs_one_function() {
    let schema = |more: Data| {
        let mut tool = price().into_data();
        if let Data::Fields(fields) = &mut tool {
            fields.insert("input".to_owned(), more);
        }
        tool
    };
    let object = |name: &str, one: Data| {
        let properties = Data::Fields([(name.to_owned(), one)].into());
        schema(data!({ "type": "object", "properties": properties }))
    };
    let named = |name: &str| Tool::read(name, "Something.").into_data();
    let choice = data!({ "anyOf": data!([data!({ "type": "string" })]) });
    let cases = [
        (data!(5), "number 1", "it is a whole number, not fields"),
        (named("Price"), "Price", "the field name: it has at most 40"),
        (
            named("describe"),
            "describe",
            "the field name: the function",
        ),
        (named("9"), "9", "the field name: "),
        (
            Tool::read("a", " ").into_data(),
            "a",
            "the field text: it is empty",
        ),
        (
            Tool::read("a", "x".repeat(601)).into_data(),
            "a",
            "the field text: it has 601 letters, at most 600",
        ),
        (data!({ "name": "a" }), "a", "the field text: it is missing"),
        (
            data!({ "name": "a", "text": "b", "long": "yes" }),
            "a",
            "the field long: it is a text, not true or false",
        ),
        (
            schema(data!("x")),
            "price",
            "the field input: it is a text, not a JSON Schema",
        ),
        (
            schema(data!({ "type": "string" })),
            "price",
            "the field input.type: ",
        ),
        (
            object("a", choice),
            "price",
            "the field input.properties.a.anyOf: ",
        ),
        (
            object("a", data!({ "type": "text" })),
            "price",
            "the field input.properties.a.type: there is no such type",
        ),
        (object("_by", data!({})), "price", "the field input._by: "),
        (
            object("a b", data!({})),
            "price",
            "the field input.properties.a b: ",
        ),
        (
            schema(data!({ "type": "object", "required": data!(["a"]) })),
            "price",
            "the field input.required: ",
        ),
    ];
    for (tool, name, why) in cases {
        let read = offered(vec![tool, named("good")]);
        assert_eq!(read.tools.len(), 1, "{name}: {why}");
        let [left_out] = read.left_out.as_slice() else {
            panic!("{name}: {:?}", read.left_out)
        };
        assert_eq!(left_out.name, name);
        assert!(left_out.why.starts_with(why), "{}", left_out.why);
    }
    // For the author the same is an error.
    let ours = |tools| offer::verify(&described(tools));
    let wrong = ours(vec![price(), Tool::read("no name", "x")]).unwrap_err();
    assert!(
        wrong.to_string().starts_with("the field no name.name: "),
        "{wrong}"
    );
    assert_eq!(ours(vec![price()]), Ok(()));
}

#[test]
fn names_twice_and_too_much_are_left_out() {
    let named = |name: &str| Tool::read(name, "Something.");
    let read = offered(vec![
        named("a.b").into_data(),
        named("a_b").title("The second one").into_data(),
        named("a-b").into_data(),
    ]);
    assert_eq!((read.tools.len(), read.left_out.len()), (1, 2));
    assert_eq!(read.tools[0].name, "a.b");

    let many = |count| {
        (0..count)
            .map(|n| named(&format!("n{n}")))
            .collect::<Vec<_>>()
    };
    let read = offered(many(130).into_iter().map(Tool::into_data).collect());
    assert_eq!((read.tools.len(), read.left_out.len()), (128, 2));
    assert!(offer::verify(&described(many(129))).is_err());

    let huge = data!({ "tools": Data::List(Vec::new()), "guide": "x".repeat(MOST_BYTES) });
    let wrong = Offered::read(&huge, Unknown::Skipped).unwrap_err();
    assert!(
        wrong.to_string().starts_with("the description has "),
        "{wrong}"
    );
    let long = data!({ "tools": Data::List(Vec::new()), "guide": "x".repeat(4001) });
    let read = Offered::read(&long, Unknown::Skipped).unwrap();
    assert_eq!((read.guide, read.left_out.len()), (None, 1));
    assert!(Offered::read(&data!({}), Unknown::Skipped).is_err());
}

#[test]
fn whatever_changes_something_is_restricted() {
    let all = [
        (Tool::read("read", "x"), Access::Open),
        (Tool::read("private", "x").private(), Access::Restricted),
        (Tool::change("change", "x"), Access::Change),
        (Tool::danger("danger", "x"), Access::Change),
    ];
    let mut read = offered(
        all.iter()
            .map(|(tool, _)| tool.clone().into_data())
            .collect(),
    );
    for ((_, access), tool) in all.iter().zip(&read.tools) {
        assert_eq!(tool.access(), *access, "{}", tool.name);
    }
    // Somebody without this library has made all of them open, and forgotten one.
    read.keep(|name| (name != "danger").then_some(true));
    let left: Vec<_> = read.tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(left, ["read"]);
    assert_eq!(read.left_out.len(), 3);
    // More caution than needed does no harm.
    let mut read = offered(vec![price().into_data()]);
    read.keep(|_| Some(false));
    assert_eq!(read.tools.len(), 1);
}

#[test]
fn who_asks_is_believed_only_if_the_server_vouches_for_it() {
    let by = By {
        confirmed: true,
        preview: true,
        ..By::agent(Some("builder".to_owned()))
    };
    let request = signed(ware().into_data(), by.clone()).unwrap();
    let read = |request: &Data, is_trusted, preview| {
        let (access, heeds) = (Access::Change, Vec::new());
        let knows = offer::Knows {
            access,
            preview,
            heeds,
        };
        let read = offer::read::<Ware>(request, is_trusted, &knows);
        read.map(|(by, ware)| {
            assert_eq!(ware.item, "minecraft:diamond");
            (by.agent, by.confirmed, by.preview)
        })
    };
    let builder = Some("builder".to_owned());
    assert_eq!(read(&request, true, true), Ok((builder, true, true)));
    // A preview changes nothing, so anybody can have one.
    assert_eq!(read(&request, false, true), Ok((None, false, true)));
    // It would be carried out otherwise.
    let Err(Instead::Fault(Fault::Refused(no))) = read(&request, true, false) else {
        panic!("a preview that is none");
    };
    assert_eq!(no.reason, Reason::from("no-preview"));
    assert_eq!(
        read(&ware().into_data(), true, true),
        Ok((None, false, false))
    );
    assert!(signed(data!(5), by).is_err());
}

#[test]
fn what_binds_a_call_is_kept_or_refused_but_never_passed_over() {
    let area = Area {
        world: "minecraft:overworld".to_owned(),
        from: BlockPos { x: 0, y: 60, z: 0 },
        to: BlockPos {
            x: 15,
            y: 90,
            z: 15,
        },
    };
    let free = || By::agent(Some("builder".to_owned()));
    let bound = By {
        player: Some(Uuid::from_u128(7)),
        area: Some(area),
        blocks: Some(500),
        ..free()
    };
    let read = |by: &By, is_trusted, heeds: &[Bound]| {
        let knows = offer::Knows {
            access: Access::Change,
            preview: false,
            heeds: heeds.to_vec(),
        };
        let request = signed(ware().into_data(), by.clone()).unwrap();
        match offer::read::<Ware>(&request, is_trusted, &knows) {
            Ok((by, _)) => Ok(by.into_data()),
            Err(Instead::Fault(Fault::Refused(no))) => Err(no.reason),
            Err(other) => panic!("{other:?}"),
        }
    };
    let all = [Bound::Player, Bound::Area, Bound::Blocks];
    assert_eq!(read(&bound, true, &all), Ok(bound.clone().into_data()));
    assert_eq!(read(&free(), true, &[]), Ok(free().into_data()));
    for left_out in 0..all.len() {
        let mut heeds = all.to_vec();
        heeds.remove(left_out);
        let no = Err(Reason::from("not-heeded"));
        assert_eq!(read(&bound, true, &heeds), no);
        assert_eq!(read(&bound, false, &heeds), no);
    }
    // Nobody can name a player for whom the server does not vouch, but everybody can be careful.
    let anybody = By {
        agent: None,
        player: None,
        ..bound.clone()
    };
    assert_eq!(read(&bound, false, &all), Ok(anybody.into_data()));
}

#[test]
fn a_function_for_players_leaves_a_name_to_the_reader() {
    crate::record! {
        /// A field that readers add.
        struct Taken {
            /// For whom.
            r#for: Option<String>,
        }
    }
    let tool = |bound| {
        let mut tool = Tool::change("sell", "Sells.").heeds([bound]);
        tool.input = Schema::of::<Taken>();
        tool
    };
    assert!(tool(Bound::Player).verify().is_err());
    assert_eq!(tool(Bound::Area).verify(), Ok(()));
}

#[test]
fn a_function_that_heeds_a_bound_of_a_later_version_is_kept() {
    let heeds = [Bound::Area, "money".into()];
    let tool = Tool::change("sell", "Sells.").heeds(heeds.clone());
    let read = offered(vec![tool.into_data()]);
    assert_eq!(read.left_out, []);
    // The reader sees which bounds it can send.
    assert_eq!(read.tools[0].heeds, heeds);
}

#[test]
fn bounds_of_a_later_version_are_refused_and_other_fields_ignored() {
    let read = |by: Data, access| {
        let mut request = ware().into_data();
        if let Data::Fields(fields) = &mut request {
            fields.insert(BY.to_owned(), by);
        }
        let knows = offer::Knows {
            access,
            preview: false,
            heeds: vec![Bound::Player, Bound::Area, Bound::Blocks],
        };
        let read = offer::read::<Ware>(&request, true, &knows);
        read.map(|(by, _)| (by.agent, by.blocks))
    };
    for access in [Access::Open, Access::Restricted, Access::Change] {
        let known = Ok((Some("builder".to_owned()), Some(5)));
        let more = data!({
            "agent": "builder",
            "blocks": 5,
            "bounds": data!({}),
            "money": 7,
            "model": data!({ "area": 1 }),
        });
        assert_eq!(read(more, access), known);
        // Those of this version stand beside `bounds`, so one in there would be passed over.
        for word in ["money", "area"] {
            for bound in [Data::from(7), Data::Null] {
                let bounds = Data::Fields([(word.to_owned(), bound)].into());
                let Err(Instead::Fault(Fault::Refused(no))) =
                    read(data!({ "bounds": bounds }), access)
                else {
                    panic!("{word} is passed over");
                };
                assert_eq!(no.reason, Reason::from("not-heeded"));
                assert!(no.text.contains(word), "{}", no.text);
            }
        }
        for wrong in [Data::from(5), Data::Null, data!(["money"])] {
            let Err(Instead::Fault(Fault::Failed(wrong))) =
                read(data!({ "bounds": wrong }), access)
            else {
                panic!("bounds that are none");
            };
            assert!(
                wrong.to_string().contains("the field _by.bounds: "),
                "{wrong}"
            );
        }
    }
}

#[test]
fn an_answer_is_done_a_question_or_a_no() {
    let sent = |instead: Instead| Answer::read(instead.into_data());
    let ask = "The plot belongs to Steve.".to_owned();
    assert_eq!(sent(Instead::Ask(ask.clone())), Ok(Answer::Ask(ask)));
    let no = Refused::not_found("shop");
    assert_eq!(sent(no.clone().into()), Err(Fault::Refused(no)));
    let order = || "7".to_owned();
    assert_eq!(sent(Instead::Order(order())), Ok(Answer::Order(order())));
    let done = data!({ "ask": 5, "text": "x" });
    assert_eq!(Answer::read(Ok(done.clone())), Ok(Answer::Done(done)));
    assert!(Answer::read(Ok(data!(5))).unwrap_err().is_unclear());
    let gone = Error::from(ErrorCode::Disabled);
    assert!(matches!(Answer::read(Err(gone)), Err(Fault::Missing(_))));
}

#[test]
fn an_order_says_how_far_it_is_and_how_it_has_ended() {
    let read = |data: Data| order::read(Ok(data)).map(Progress::into_data);
    let runs = Progress::at(Some(0.5)).doing("filling the shelves");
    let runs = runs.into_data();
    assert_eq!(read(runs.clone()), Ok(runs));
    let done = order::read(Ok(Progress::done(ware()).into_data())).unwrap();
    assert_eq!(done.end, Some(End::Done));
    assert_eq!(done.answer, Some(ware().into_data()));
    let gone = Refused::not_found("order");
    assert_eq!(read(gone.clone().into_data()), Err(Fault::Refused(gone)));
    // A later version may say more.
    let more = data!({ "end": "failed", "text": "no room", "speed": 5 });
    let failed = Progress::failed("no room").into_data();
    assert_eq!(read(more), Ok(failed));
}

#[test]
fn what_stands_beside_the_functions_leans_on_them() {
    let ours = Description {
        resources: vec![Resource::new("diamond", "Its price.", "price").with(ware())],
        prompts: vec![Prompt::new("sell", "Sells it.", "Sell {item}.").needs("sell")],
        events: vec![Kind::new("sold", "Something was sold.", "price").of::<Ware>()],
        ..described(vec![price(), Tool::change("sell", "Sells.")])
    };
    assert_eq!(offer::verify(&ours), Ok(()));
    let read = |data: Data| Offered::read(&data, Unknown::Skipped).unwrap();
    let count = |read: &Offered| (read.resources.len(), read.prompts.len(), read.events.len());
    let sent = ours.clone().into_data();
    assert_eq!(count(&read(sent.clone())), (1, 1, 1));
    // An older plugin knows nothing of all this.
    let older = read(described(vec![price()]).into_data());
    assert_eq!((count(&older), older.left_out.len()), ((0, 0, 0), 0));

    // Whoever may not have the function shall not have it in another way.
    let mut gone = read(sent.clone());
    gone.keep(|name| (name != "price").then_some(false));
    assert_eq!((count(&gone), gone.left_out.len()), ((0, 1, 0), 3));
    // Events that everybody could read, or nobody.
    for is_open in [Some(true), None] {
        let mut wrong = read(sent.clone());
        let access = |name: &str| {
            if name == "happened" {
                is_open
            } else {
                Some(false)
            }
        };
        wrong.keep(access);
        assert_eq!((count(&wrong), wrong.left_out.len()), ((1, 1, 0), 1));
    }
    let wrong = [
        Description {
            resources: vec![Resource::new("a", "It changes something.", "sell")],
            ..ours.clone()
        },
        Description {
            events: vec![Kind::new("a", "Nobody tells it.", "steal")],
            ..ours.clone()
        },
        Description {
            prompts: vec![Prompt::new("a", "b", "c").blank("x", "d").blank("x", "d")],
            ..ours
        },
    ];
    for wrong in wrong {
        assert!(offer::verify(&wrong).is_err(), "{wrong:?}");
        assert_eq!(read(wrong.into_data()).left_out.len(), 1);
    }
}
