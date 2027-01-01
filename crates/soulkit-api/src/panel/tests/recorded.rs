//! Messages of every version there was. A file is never changed again once its version is out.

use std::path::{Path, PathBuf};

use soulshale_plugin::calls::Data;

use super::shop::{Flaw, Shop};
use crate::panel::{
    Apply, Asked, Block, Changed, Check, Checked, Description, Export, Given, Import, Incoming,
    List, News, Options, Order, Outcome, Owner, PageAsk, PageText, Press, Pressed, Progress,
    Proposals, Read, Rows, Taken, Values,
};
use crate::tools::json;
use crate::{Unknown, Value};

/// Reads a message and writes it again. What is new for the type gets lost there, and only there: so
/// the words of the message have to be found in what comes out.
fn answer<T: Value>(data: &Data) -> Data {
    T::read(data, Unknown::Skipped).unwrap().into_data()
}

fn request<T: Value>(data: &Data) -> Data {
    let (asked, request) = Asked::read::<T>(data).unwrap();
    asked.sign(request)
}

fn again(kind: &str, data: &Data) -> Data {
    match kind {
        "describe.answer" => answer::<Description>(data),
        "page.request" => request::<PageAsk>(data),
        "page.answer" => answer::<PageText>(data),
        "read.request" => request::<Read>(data),
        "read.answer" => answer::<Values>(data),
        "list.request" => request::<List>(data),
        "list.answer" => answer::<Rows>(data),
        "options.request" => request::<Options>(data),
        "options.answer" => answer::<Proposals>(data),
        "check.request" => request::<Check>(data),
        "check.answer" => Checked::read(Ok(data.clone())).unwrap().into_data(),
        "apply.request" => request::<Apply>(data),
        "apply.answer" => Outcome::<Vec<Changed>>::read(Ok(data.clone()))
            .unwrap()
            .into_data(),
        "order.request" => request::<Order>(data),
        "order.answer" => answer::<Progress>(data),
        "do.request" => request::<Press>(data),
        "do.answer" => Outcome::<Pressed>::read(Ok(data.clone()))
            .unwrap()
            .into_data(),
        "import.request" => request::<Import>(data),
        "import.answer" => answer::<Taken>(data),
        "export.request" => request::<Export>(data),
        "export.answer" => answer::<Given>(data),
        "refused.answer" => {
            let refused = crate::Refused::find(data).unwrap();
            let Some(Data::List(places)) = data.field("at") else {
                return refused.into_data();
            };
            assert_eq!(refused.places().len(), places.len());
            refused.into_data()
        }
        "event" => answer::<News>(data),
        "block" => answer::<Block>(data),
        kind => panic!("{kind}?"),
    }
}

/// Everything of the message is still there; what comes besides are defaults. An empty map says the
/// same as none, so that one may be left out.
fn holds(new: &Data, old: &Data) -> bool {
    match (new, old) {
        (Data::Fields(new), Data::Fields(old)) => old.iter().all(|(name, old)| {
            let is_empty = matches!(old, Data::Fields(all) if all.is_empty());
            new.get(name).map_or(is_empty, |new| holds(new, old))
        }),
        (Data::List(new), Data::List(old)) => {
            new.len() == old.len() && new.iter().zip(old).all(|(new, old)| holds(new, old))
        }
        _ => new == old,
    }
}

/// All there are: those of a version, or in a folder of its own for each plugin.
fn messages(folder: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(folder).unwrap();
    all.map(|one| one.unwrap().path())
        .flat_map(|path| {
            if path.is_dir() {
                messages(&path)
            } else {
                Vec::from_iter(
                    path.extension()
                        .is_some_and(|is| is == "json")
                        .then_some(path),
                )
            }
        })
        .collect()
}

#[test]
fn messages_of_every_version_can_be_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("recorded/panel");
    if std::env::var_os("UPDATE_REFERENCE").is_some() {
        record(&folder.join("0.2"));
    }
    let files = messages(&folder);
    for path in &files {
        let text = std::fs::read_to_string(path).unwrap();
        let data = json::to_data(serde_json::from_str(&text).unwrap()).unwrap();
        // `<number>-<owner>.<kind>.json`
        let name = path.file_stem().unwrap().to_str().unwrap();
        let kind = name.split_once('.').unwrap().1;
        let again = again(kind, &data);
        assert!(
            holds(&again, &data),
            "{}:\n{again:?}\n{data:?}",
            path.display()
        );
    }
    let count = files.len();
    assert!(count >= 20, "{count}");
}

/// Writes down a talk with the owner of these tests. Only new files: those that are there stay.
fn record(folder: &Path) {
    use crate::panel::{
        CHOSEN, Change, Mark, Person, Preview, Reader, Sort, UNSAVED, Where, Whole,
    };

    std::fs::create_dir_all(folder).unwrap();
    let count = std::cell::Cell::new(0);
    let write = |kind: &str, data: Data| {
        count.set(count.get() + 1);
        let file = folder.join(format!("{:02}-shop.{kind}.json", count.get()));
        if !file.exists() {
            let text = serde_json::to_string_pretty(&json::from_data(data)).unwrap();
            std::fs::write(file, text + "\n").unwrap();
        }
    };
    let shop = Shop::new(Flaw::None);
    let ask = |function: &str, request: Data| {
        let answer = shop.answer(function, &request);
        if function != "describe" {
            write(&format!("{function}.request"), request);
        }
        let kind = if answer.field("refused").is_some() {
            "refused"
        } else {
            function
        };
        write(&format!("{kind}.answer"), answer.clone());
        Ok(answer)
    };
    let asked = Asked::by(Person::player(soulshale_plugin::Uuid::from_u128(7), "Alex"));
    let reader = Reader::new(ask, asked.and_can("later-1"));
    reader.describe().unwrap();
    reader.page("shop").unwrap();
    reader.page("animals").unwrap();
    let seen = reader.read(Read::new("shop", None)).unwrap().values["price"]
        .version
        .clone();
    let mut list = List::new("animals");
    (list.sort, list.r#where) = (
        vec![Sort::by("kind"), Sort::by("weight")],
        vec![Where::is("kind", "lion")],
    );
    reader.list(list).unwrap();
    reader.options(Options::new("animals", "kind")).unwrap();
    let change = Change::on("shop", None).set("price", 11, seen);
    reader.check(vec![change.clone()]).unwrap();
    reader
        .apply(Apply::new("save-1", vec![change.clone()]))
        .unwrap();
    reader
        .apply(Apply::new("save-2", vec![change]))
        .unwrap_err();
    reader.order(Order::new("save-1")).unwrap();
    let max = reader.read(Read::new("animals", Some("max"))).unwrap();
    let new = [("kind", "ape".into()), ("weight", 55.into())];
    let new = new.map(|(path, value): (&str, Data)| (path.to_owned(), value));
    let both = vec![
        Change::on("animals", Some("ada")).make(new.into()),
        Change::on("animals", Some("max")).remove(max.version.unwrap()),
    ];
    reader.apply(Apply::new("save-4", both)).unwrap();
    reader.press(Press::new("save-3", "shop", "ring")).unwrap();
    let mut news = News::new("animals");
    (news.object, news.paths) = (Some("leo".to_owned()), Some(vec!["weight".to_owned()]));
    write("event", news.into_data());
    // The shop has no files; these are as `soulkit-server` sends them. A piece itself has no form in
    // a file of text.
    let asked = Asked::by(Person::new(crate::panel::Asks::Console));
    let file = Incoming::new("shop", "prices", "../prices.csv", 9);
    write("import.request", asked.sign(Import::begin("file-1", file)));
    let mut preview = Preview::new("2 prices, 1 changes");
    preview.blocks = Some(vec![Block::text("unknown", "Nobody knows \"dragon\".")]);
    preview.mark = Some(Mark::Careful);
    let mut taken = Taken::new(9);
    taken.preview = Some(preview);
    write("import.answer", taken.into_data());
    write("export.request", asked.sign(Export::at("file-2", 0)));
    let mut given = Given::new();
    given.file = Some(Whole {
        name: "prices.csv".to_owned(),
        bytes: 3,
        checksum: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_owned(),
    });
    write("export.answer", given.into_data());
    let ask = |function: &str, request: Data| {
        let answer = shop.answer(function, &request);
        write(&format!("{function}.request"), request);
        write(&format!("{function}.answer"), answer.clone());
        Ok(answer)
    };
    count.set(55);
    let reader = Reader::new(ask, Asked::by(Person::new(crate::panel::Asks::Console)));
    let reader = reader.owner_can(vec![CHOSEN.to_owned(), UNSAVED.to_owned()]);
    let version = |text: &str| text.parse().unwrap_or_else(|_| crate::Version::none());
    let chosen = [("leo", version("2")), ("eve", version("1"))];
    reader
        .press(Press::new("feed-1", "animals", "feed").objects(chosen))
        .unwrap();
    let mut typed = Read::new("shop", None);
    typed.paths = Some(vec!["twice".to_owned()]);
    typed.with = Some([("price".to_owned(), 7.into())].into());
    reader.read(typed).unwrap();
}

#[test]
fn a_trial_writes_down_what_it_hears() {
    use crate::panel::testing::Trial;

    let folder = soulkit::testing::folder("panel-written");
    let shop = Shop::new(Flaw::None);
    let try_it = || {
        Trial::new(&shop)
            .value("kind", "ape")
            .write_down(&folder, "shop")
            .faults()
    };
    try_it();
    let look = || -> Vec<_> {
        let files = std::fs::read_dir(&folder).unwrap();
        let mut files: Vec<_> = files.map(|file| file.unwrap().path()).collect();
        files.sort();
        files
    };
    let files = look();
    let mut kinds = std::collections::BTreeSet::new();
    for path in &files {
        let name = path.file_stem().unwrap().to_str().unwrap();
        let kind = name.split_once('.').unwrap().1;
        let text = std::fs::read_to_string(path).unwrap();
        let data = json::to_data(serde_json::from_str(&text).unwrap()).unwrap();
        assert!(holds(&again(kind, &data), &data), "{name}");
        kinds.insert(kind.to_owned());
    }
    for kind in [
        "describe.answer",
        "page.answer",
        "list.answer",
        "apply.request",
        "apply.answer",
        "refused.answer",
    ] {
        assert!(kinds.contains(kind), "{kind} is not in {kinds:?}");
    }
    // Those that are there are for ever.
    try_it();
    assert_eq!(look(), files);
}
