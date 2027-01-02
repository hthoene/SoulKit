//! The interface as a list of lines, so that a comparison of two versions of the list finds every
//! change that is no addition. `scripts/interface-lock` compares.

use std::fmt::Write as _;

use crate::panel::answer::MOST_PLACES;
use crate::panel::block::{EVERY, KINDS as BLOCKS};
use crate::panel::shape::{KINDS as SHAPES, Property};
use crate::panel::{
    ABILITIES, APPLY, Address, CHANGED, CHECK, Change, Changed, Choice, Column, Counts, DESCRIBE,
    DO, Description, EXPORT, End, FILE_KEPT, FUNCTIONS, IMPORT, LIST, Limits, MOST_LEVELS,
    MOST_NAME, MOST_PATH, MOST_PIECE, Mark, Most, NOBODY, News, Noun, OPTIONS, ORDER, Origin, PAGE,
    PageText, Part, Person, Pressed, Progress, Proposals, READ, Rows, Sequence, Size, State,
    VERSION, Values, Would, patience,
};
use crate::{Access, Form, Function, Reason, Refused, Value};

struct Lock(String);

/// What stands beside the field that says how something has ended.
const OUTCOMES: [(&str, &str, &str); 6] = [
    ("refused", "text", "a text, always"),
    ("refused", "field", "a text, optional"),
    ("refused", "at", "a list of places, optional"),
    ("refused", "left-out", "a whole number, optional"),
    ("ask", "text", "a text, always"),
    ("done", "saved", "`true` or `false`, always"),
];

impl Lock {
    fn line(&mut self, line: &str) {
        let _ = writeln!(self.0, "{line}");
    }

    /// The fields, each with everything in it.
    fn form(&mut self, of: &str, inside: &str, form: &Form) {
        for field in &form.fields.1 {
            let name = format!("{inside}{}", field.name);
            let missing = match field.missing.as_deref() {
                None => "always".to_owned(),
                Some("") => "optional".to_owned(),
                Some(default) => format!("optional, then {default}"),
            };
            // Only of a request: whoever sends such a field has to know that the owner can.
            let mut later = ABILITIES.iter();
            let later = later
                .find(|(function, field, _)| of == format!("request {function}") && *field == name);
            let later = later.map_or(String::new(), |(.., ability)| format!(" [{ability}]"));
            self.line(&format!(
                "{of} {name}: {}, {missing}{later}",
                field.form.text
            ));
            self.words(&format!("{of} {name}"), &field.form);
            self.form(of, &format!("{name}{}", field.form.fields.0), &field.form);
        }
    }

    fn words(&mut self, of: &str, form: &Form) {
        for (word, _) in form.words {
            self.line(&format!("{of} = {word}"));
        }
    }

    fn function<Q: Value, A: Value>(&mut self, function: &Function<Q, A>) {
        let access = match function.access() {
            Access::Open => "open",
            Access::Restricted => "restricted",
            Access::Change => "restricted, changes something",
        };
        let name = function.name();
        self.line(&format!("function {name}: {access}"));
        self.form(&format!("request {name}"), "", &Q::form());
        self.form(&format!("answer {name}"), "", &A::form());
    }

    fn record<T: Value>(&mut self, name: &str) {
        self.form(name, "", &T::form());
    }

    fn list<T: Value>(&mut self, name: &str) {
        self.words(name, &T::form());
    }

    fn kinds(&mut self, of: &str, kinds: &[(&str, &[Property])]) {
        for (kind, properties) in kinds {
            self.line(&format!("{of} {kind}"));
            for (name, form, is_needed) in *properties {
                let missing = if *is_needed { "always" } else { "optional" };
                self.line(&format!("{of} {kind} {name}: {form}, {missing}"));
            }
        }
    }
}

fn lock() -> String {
    let mut lock = Lock(String::new());
    let (major, minor) = VERSION;
    lock.line(
        "# The interface <plugin>:panel, written by a test. `scripts/interface-lock` compares",
    );
    lock.line("# it with the last one. UPDATE_REFERENCE=1 cargo test --package=soulkit-api lock");
    lock.line(&format!("version {major}.{minor}"));
    lock.function(&DESCRIBE);
    lock.function(&PAGE);
    lock.function(&READ);
    lock.function(&LIST);
    lock.function(&OPTIONS);
    lock.function(&CHECK);
    lock.function(&APPLY);
    lock.function(&ORDER);
    lock.function(&DO);
    lock.function(&IMPORT);
    lock.function(&EXPORT);
    for kind in ["refused", "ask", "order", "done", "checked"] {
        lock.line(&format!("outcome {kind}"));
        for (field, form) in OUTCOMES
            .iter()
            .filter(|(of, ..)| *of == kind)
            .map(|one| (one.1, one.2))
        {
            lock.line(&format!("outcome {kind} {field}: {form}"));
        }
    }
    lock.line("outcome ask = confirm");
    lock.record::<Changed>("done apply");
    lock.record::<Pressed>("done do");
    lock.record::<Would>("checked");
    lock.record::<crate::panel::At>("refused at");
    lock.line(&format!("event {CHANGED}"));
    lock.record::<News>("event");
    lock.record::<Person>("hint _by");
    lock.line("hint _can: a list of texts");
    lock.line("hint _language: a text");
    lock.record::<Limits>("hint _limits");
    for (name, form, is_needed) in EVERY {
        let missing = if *is_needed { "always" } else { "optional" };
        lock.line(&format!("block * {name}: {form}, {missing}"));
    }
    lock.kinds("block", BLOCKS);
    lock.record::<Column>("column");
    lock.record::<Sequence>("sequence");
    lock.record::<Address>("address");
    lock.record::<Noun>("noun");
    lock.record::<Choice>("choice");
    for name in ["is", "not", "all", "any"] {
        lock.line(&format!("condition {name}"));
    }
    lock.kinds("shape", SHAPES);
    lock.record::<Part>("part");
    lock.list::<Mark>("mark");
    lock.list::<Counts>("counts");
    lock.list::<Size>("size");
    lock.list::<Origin>("from");
    lock.list::<State>("state");
    lock.list::<End>("end");
    lock.list::<Reason>("reason");
    let most = Most::default();
    let numbers = [
        ("name", MOST_NAME),
        ("path", MOST_PATH),
        ("levels", MOST_LEVELS),
        ("pages", most.pages),
        ("blocks", most.blocks),
        ("page-bytes", most.page_bytes),
        ("changes", most.changes),
        ("request-bytes", most.request_bytes),
        ("rows", most.rows),
        ("options", most.options),
    ];
    for (name, number) in numbers {
        lock.line(&format!("number {name}: {number}"));
    }
    let numbers = [
        ("piece-bytes", MOST_PIECE as u64),
        ("places-bytes", MOST_PLACES as u64),
        ("file-seconds", FILE_KEPT.as_secs()),
        ("language", 35),
    ];
    for (name, number) in numbers {
        lock.line(&format!("number {name}: {number}"));
    }
    for (function, _) in FUNCTIONS {
        let seconds = patience(function).as_secs();
        lock.line(&format!("number {function}-seconds: {seconds}"));
    }
    for word in ["info", "good", "warning", "bad"] {
        lock.line(&format!("tone = {word}"));
    }
    lock.line(&format!("needs = {NOBODY}"));
    lock.0
}

#[test]
fn the_lock_says_what_the_interface_is() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/recorded/panel/interface.lock");
    let now = lock();
    if std::env::var_os("UPDATE_REFERENCE").is_some() {
        std::fs::write(file, &now).unwrap();
    }
    let there = std::fs::read_to_string(file).unwrap_or_default();
    assert_eq!(
        there, now,
        "write it with UPDATE_REFERENCE=1 cargo test --package=soulkit-api lock"
    );
    for (name, _) in FUNCTIONS {
        assert!(now.contains(&format!("\nfunction {name}: ")), "{name}");
    }
}

#[test]
fn every_kind_of_block_and_shape_is_in_the_lock_and_can_be_read() {
    use crate::panel::{Kind, Shape};

    for (kind, _) in SHAPES {
        assert!(
            !matches!(Shape::new(*kind).kind(), Kind::Other(_)),
            "{kind}"
        );
    }
    // Requests hold nothing beyond what is listed: `Change` stands within `apply`.
    let text = lock();
    let form = Change::form();
    for field in &form.fields.1 {
        assert!(
            text.contains(&format!("request apply changes[].{}: ", field.name)),
            "{}",
            field.name
        );
    }
    let _ = (
        Description::form(),
        PageText::form(),
        Progress::form(),
        Proposals::form(),
    );
    let _ = (Rows::form(), Values::form());
}

#[test]
fn what_stands_beside_the_end_of_a_request_is_in_the_lock() {
    use crate::panel::{At, Outcome};

    let place = || At::new(0).text("x".repeat(MOST_PLACES / 2));
    let refused = Refused::new(Reason::NotUnderstood, "no").with("field", "x".to_owned());
    let refused = refused.at_places(vec![place(), place()]);
    let outcomes = [
        ("refused", refused.into_data()),
        (
            "ask",
            Outcome::<Vec<Changed>>::Ask("sure?".to_owned()).into_data(),
        ),
        (
            "order",
            Outcome::<Vec<Changed>>::Order("1".to_owned()).into_data(),
        ),
        (
            "done",
            Outcome::done(Vec::<Changed>::new(), true).into_data(),
        ),
    ];
    for (kind, data) in outcomes {
        let soulshale_plugin::calls::Data::Fields(fields) = data else {
            panic!("{kind}");
        };
        let sent: Vec<_> = fields.keys().filter(|name| *name != kind).collect();
        let mut listed: Vec<_> = OUTCOMES
            .iter()
            .filter(|one| one.0 == kind)
            .map(|one| one.1)
            .collect();
        listed.sort_unstable();
        assert_eq!(sent, listed, "{kind}");
    }
}

#[test]
fn a_panel_reads_the_last_draft_and_every_1_x() {
    use crate::panel::{DRAFT, readable};

    let found = |all: &[(u32, u32)]| {
        readable(all.iter().copied()).map(|found| (found.offered, found.look_for))
    };
    assert_eq!(found(&[(0, 2)]), Some(((0, 2), (0, 2))));
    assert_eq!(found(&[(1, 0)]), Some(((1, 0), (1, 0))));
    assert_eq!(found(&[(1, 7)]), Some(((1, 7), (1, 0))));
    assert_eq!(found(&[(1, 0), (2, 0), (0, 2)]), Some(((1, 0), (1, 0))));
    assert_eq!(found(&[(2, 0), (0, 2)]), Some(((0, 2), (0, 2))));
    for other in [&[][..], &[(0, 1)], &[(0, 3)], &[(2, 0)]] {
        assert_eq!(found(other), None, "{other:?}");
    }
    assert!(readable([VERSION]).is_some() && readable([DRAFT]).is_some());
}
