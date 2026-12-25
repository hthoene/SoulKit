//! The test kit against pages made of settings and objects, with a real file for both.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use soulkit::config::{Current, Switch, Text, Whole};
use soulkit::testing::folder;
use soulkit_api::panel::testing::Trial;
use soulkit_api::panel::{
    Apply, Asked, Asks, Block, Change, Checked, Choice, Mark, News, Noun, Order, Outcome, Owner,
    Person, Pressed, Progress, Reader, Shape,
};
use soulkit_api::{Reason, Refused};
use soulshale_plugin::calls::Data;

use super::{Ask, Found, No, Objects, Pages, Panel, Settings, Step, Table};
use crate::soon::{Soon, Wait};

soulkit::settings! {
    /// The door.
    struct Door {
        /// Who knows it comes in.
        password: String = "sesame-sesame".to_owned() => Text; secret,
        /// Whether it is open.
        open: bool = true => Switch; mark(normal),
    }
}

soulkit::settings! {
    /// Settings of the zoo.
    struct Zoo {
        /// Animals at once.
        /// Not more.
        most_animals: u32 = 10 => Whole(1, 100); mark(normal) unit "animals",
        /// The id of the zoo.
        name: String = "zoo".to_owned() => Text; mark(locked),
        /// Greets people.
        greeting: String = "hello".to_owned() => Text; mark(careful) restart,
        door: Door,
    }
}

soulkit_api::record! {
    /// An animal.
    struct Animal {
        /// What it is.
        kind: String,
        /// How much it weighs.
        weight: u32 = 1,
        /// What it likes.
        likes: Vec<String> = Vec::new(),
        /// Opens its cage.
        code: Option<String>,
    }
}

const WAIT: Wait = Wait {
    quiet: Duration::from_secs(1),
    most: Duration::from_secs(10),
};

struct Animals {
    all: Arc<Mutex<BTreeMap<String, Animal>>>,
    saving: Soon,
    /// How many changes were carried out.
    count: AtomicU32,
    asks: AtomicBool,
}

impl Animals {
    fn open(file: PathBuf, is_full: &Arc<AtomicBool>) -> Self {
        let read = |text: String| -> BTreeMap<String, Animal> {
            let lines = text
                .lines()
                .map(|line| line.splitn(4, ' ').map(str::to_owned));
            let one = |mut words: std::iter::Map<_, _>| {
                let mut next = || -> Option<String> { words.next() };
                let (name, kind, weight) = (next()?, next()?, next()?.parse().ok()?);
                let likes = next()?
                    .split(',')
                    .filter(|one| !one.is_empty())
                    .map(str::to_owned)
                    .collect();
                Some((
                    name,
                    Animal {
                        kind,
                        weight,
                        likes,
                        code: None,
                    },
                ))
            };
            lines.filter_map(one).collect()
        };
        let all = Arc::new(Mutex::new(read(
            fs::read_to_string(&file).unwrap_or_default(),
        )));
        let (saved, is_full) = (Arc::clone(&all), Arc::clone(is_full));
        let saving = Soon::new("animals", WAIT, move || {
            if is_full.load(Ordering::SeqCst) {
                return Err("the disk is full".to_owned());
            }
            let all = saved.lock().unwrap_or_else(PoisonError::into_inner);
            let line = |(name, one): (&String, &Animal)| {
                format!(
                    "{name} {} {} {}\n",
                    one.kind,
                    one.weight,
                    one.likes.join(",")
                )
            };
            fs::write(&file, all.iter().map(line).collect::<String>()).map_err(|e| e.to_string())
        });
        Self {
            all,
            saving,
            count: AtomicU32::new(0),
            asks: AtomicBool::new(false),
        }
    }

    fn all(&self) -> MutexGuard<'_, BTreeMap<String, Animal>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Objects for Animals {
    type Object = Animal;

    fn list(&self, ask: &Ask) -> Found<Animal> {
        let all = self.all();
        ask.find(all.iter().map(|(name, one)| (name.clone(), one.clone())))
    }

    fn get(&self, name: &str) -> Option<Animal> {
        self.all().get(name).cloned()
    }

    fn apply(&self, step: &mut Step<Animal>) -> Result<(), No> {
        let mut all = self.all();
        step.compare(|name| all.get(name).cloned())?;
        for one in step.wanted() {
            if one
                .after
                .as_ref()
                .is_some_and(|after| after.kind == "dragon")
            {
                return Err(step.refuse(one, "kind", "there are no dragons").into());
            }
        }
        let goes = step.wanted().iter().any(|one| one.after.is_none());
        if goes && self.asks.load(Ordering::SeqCst) && !step.is_agreed() {
            return Err(No::Ask("Shall it leave for ever?".to_owned()));
        }
        for one in step.take() {
            self.count.fetch_add(1, Ordering::SeqCst);
            match one.after {
                Some(after) => all.insert(one.name, after),
                None => all.remove(&one.name),
            };
        }
        Ok(())
    }

    fn saving(&self) -> &Soon {
        &self.saving
    }

    fn title(&self, name: &str, _: &Animal) -> Option<String> {
        Some(name.to_uppercase())
    }
}

/// A plugin that can be started again.
struct Plugin {
    folder: PathBuf,
    is_full: Arc<AtomicBool>,
    now: RwLock<Running>,
}

#[derive(Clone)]
struct Running {
    settings: Arc<Current<Zoo>>,
    animals: Arc<Animals>,
    pages: Pages,
}

fn start(folder: &Path, is_full: &Arc<AtomicBool>) -> Running {
    let (settings, _) = Current::<Zoo>::open(folder.join("config.toml"));
    let settings = Arc::new(settings);
    let animals = Arc::new(Animals::open(folder.join("animals.txt"), is_full));
    let page = Settings::new("settings", "Settings", &settings)
        .button(Block::button("bell", "Ring"), |_| {
            Ok(Pressed::text("Ding dong."))
        });
    let table = Table::new("animals", "Animals", Arc::clone(&animals))
        .noun(Noun::new("animal", "animals"), "No animals yet.")
        .columns(["kind", "weight"])
        .searched(["kind"])
        .filters(["kind"])
        .field("weight", |block| {
            block
                .with("shape", Shape::whole(1, 9000))
                .mark(Mark::Normal)
        })
        .field("likes", |block| block.mark(Mark::Normal))
        .field("code", Block::secret)
        .options("kind", |_| ["lion", "ape"].map(Choice::new).into())
        .can_make(Mark::Careful)
        .can_remove("It leaves for ever.");
    let pages = Panel::new("zoo").settings(page).table(table).pages();
    Running {
        settings,
        animals,
        pages,
    }
}

impl Plugin {
    fn new(name: &str) -> Self {
        let folder = folder(name);
        fs::write(
            folder.join("animals.txt"),
            "leo lion 190 meat,sleep\nmax ape 60 \n",
        )
        .unwrap();
        let is_full = Arc::default();
        let now = RwLock::new(start(&folder, &is_full));
        Self {
            folder,
            is_full,
            now,
        }
    }

    fn now(&self) -> Running {
        self.now.read().unwrap().clone()
    }

    fn restart(&self) {
        self.now().animals.saving.finish();
        *self.now.write().unwrap() = start(&self.folder, &self.is_full);
    }
}

impl Owner for Plugin {
    fn answer(&self, function: &str, request: &Data) -> Data {
        self.now().pages.answer(function, request)
    }
}

fn reader(owner: &Plugin) -> Reader<'_> {
    let asked = Asked::by(Person::new(Asks::Console));
    Reader::new(
        |function: &str, request: Data| Ok(owner.answer(function, &request)),
        asked,
    )
}

fn refusal<T: std::fmt::Debug>(result: Result<T, soulkit_api::Fault>) -> Refused {
    result.unwrap_err().refused().cloned().unwrap()
}

#[test]
fn both_kinds_of_pages_keep_to_the_interface() {
    let zoo = Plugin::new("panel-kit");
    let config = zoo.folder.join("config.toml");
    let edit = || {
        let text = fs::read_to_string(&config).unwrap();
        let line = text
            .lines()
            .find(|line| line.starts_with("most-animals"))
            .unwrap();
        fs::write(&config, text.replace(line, "most-animals = 77")).unwrap();
    };
    let tried = Trial::new(&zoo)
        .settled(|| zoo.now().animals.saving.finish())
        .full_disk(|is_full| {
            zoo.is_full.store(is_full, Ordering::SeqCst);
            // Nothing can be written beside the settings while there is a folder in the way.
            let part = zoo.folder.join("config.toml.part");
            if is_full {
                fs::create_dir(part).unwrap();
            } else if part.exists() {
                fs::remove_dir(part).unwrap();
            }
        })
        .restarted(|| zoo.restart())
        .by_hand("settings", None, "most-animals", edit)
        .run();
    assert_eq!((tried.pages, tried.secrets), (2, 2));
    assert!(tried.values >= 2 && tried.objects >= 1, "{tried:?}");
}

#[test]
fn a_page_says_what_the_settings_say() {
    let zoo = Plugin::new("panel-page");
    let reader = reader(&zoo);
    let page = reader.page("settings").unwrap();
    let fields = page.values();
    let field = &fields["most-animals"];
    let text = |name: &str| field.get::<String>(name);
    assert_eq!(text("title").as_deref(), Some("Most animals"));
    assert_eq!(text("help").as_deref(), Some("Animals at once. Not more."));
    assert_eq!(
        (text("unit").as_deref(), field.power()),
        (Some("animals"), Mark::Normal)
    );
    assert_eq!(field.get::<Data>("default"), Some(Data::Int(10)));
    // Without a mark in the settings.
    assert_eq!(fields["door.password"].power(), Mark::Power);
    assert_eq!(fields["door.password"].get::<Data>("default"), None);
    let animals = reader.page("animals").unwrap().values();
    assert!(animals["code"].is_secret() && animals["code"].is_optional());
    assert_eq!(animals["weight"].get::<Data>("default"), Some(Data::Int(1)));
    let pressed = reader.press(soulkit_api::panel::Press::new("ring-1", "settings", "bell"));
    let Outcome::Done {
        done, saved: true, ..
    } = pressed.unwrap()
    else {
        panic!("not done");
    };
    assert_eq!(done.text.as_deref(), Some("Ding dong."));
}

#[test]
fn several_pages_change_together_or_not_at_all() {
    let zoo = Plugin::new("panel-together");
    let reader = reader(&zoo);
    let running = zoo.now();
    let settings = reader.read_all("settings", None).unwrap().values;
    let leo = reader.read_all("animals", Some("leo")).unwrap().values;
    let set = |most: i64, kind: &str| {
        vec![
            Change::on("animals", Some("leo")).set("kind", kind, leo["kind"].version.clone()),
            Change::on("settings", None).set(
                "most-animals",
                most,
                settings["most-animals"].version.clone(),
            ),
        ]
    };
    // Its own rule is against one, the range against the other: both are named.
    let refused = refusal(reader.apply(Apply::new("1", set(1000, "dragon"))));
    let places: Vec<_> = refused
        .places()
        .into_iter()
        .map(|at| (at.change, at.path))
        .collect();
    let both = [(0, "kind"), (1, "most-animals")].map(|(at, path)| (at, Some(path.to_owned())));
    assert!(both.iter().all(|one| places.contains(one)), "{refused:?}");
    assert_eq!(
        (
            running.settings.get().most_animals,
            running.animals.count.load(Ordering::SeqCst)
        ),
        (10, 0)
    );
    let Outcome::Done { done, saved, .. } =
        reader.apply(Apply::new("2", set(20, "tiger"))).unwrap()
    else {
        panic!("not done");
    };
    // In the order of the request, although the settings came first.
    assert_eq!(
        (&*done[0].page, &*done[1].page, saved),
        ("animals", "settings", false)
    );
    assert_eq!(running.settings.get().most_animals, 20);
    let order = || reader.order(Order::new("2")).unwrap();
    assert_eq!(order().end, None);
    running.animals.saving.finish();
    let Progress { end, answer, .. } = order();
    assert_eq!(end.unwrap().word(), "done");
    let answer = Outcome::<Data>::read(Ok(answer.unwrap()));
    assert!(matches!(answer, Ok(Outcome::Done { saved: true, .. })));
    // Somebody else, from what was seen before.
    let refused = refusal(reader.apply(Apply::new("3", set(30, "ape"))));
    let names = |at: &soulkit_api::panel::At| at.by.as_ref().and_then(|by| by.id.clone());
    assert_eq!(refused.reason, Reason::Conflict);
    assert!(
        refused
            .places()
            .iter()
            .all(|at| names(at).as_deref() == Some("trial"))
    );
}

#[test]
fn a_failure_on_one_page_takes_back_the_other() {
    /// Agrees at first and then does nothing.
    struct Fickle(Soon);
    impl Objects for Fickle {
        type Object = Animal;
        fn list(&self, _: &Ask) -> Found<Animal> {
            Found::new(Vec::new())
        }
        fn get(&self, _: &str) -> Option<Animal> {
            None
        }
        fn apply(&self, step: &mut Step<Animal>) -> Result<(), No> {
            step.compare(|_| None)?;
            if step.take().is_empty() {
                return Ok(());
            }
            Err(Refused::new(Reason::Stopping, "not any more").into())
        }
        fn saving(&self) -> &Soon {
            &self.0
        }
    }
    let folder = folder("panel-back");
    let (settings, _) = Current::<Zoo>::open(folder.join("config.toml"));
    let settings = Arc::new(settings);
    let fickle = Arc::new(Fickle(Soon::new("nothing", WAIT, || Ok::<_, String>(()))));
    let pages = Panel::new("zoo")
        .settings(Settings::new("settings", "Settings", &settings))
        .table(Table::new("animals", "Animals", fickle).can_make(Mark::Normal))
        .pages();
    let asked = Asked::by(Person::new(Asks::Agent));
    let reader = Reader::new(
        |function: &str, request: Data| Ok(pages.answer(function, &request)),
        asked,
    );
    let seen = reader.read_all("settings", None).unwrap().values["most-animals"]
        .version
        .clone();
    let kind = BTreeMap::from([("kind".to_owned(), Data::from("lion"))]);
    let changes = vec![
        Change::on("settings", None).set("most-animals", 20, seen.clone()),
        Change::on("animals", Some("tom")).make(kind),
    ];
    let refused = refusal(reader.apply(Apply::new("1", changes)));
    assert_eq!(refused.reason, Reason::Stopping);
    assert_eq!(settings.get().most_animals, 10);
    let now = reader.read_all("settings", None).unwrap().values["most-animals"]
        .version
        .clone();
    assert_eq!(now, seen);
    assert!(
        fs::read_to_string(folder.join("config.toml"))
            .unwrap()
            .contains("most-animals = 10")
    );
}

#[test]
fn a_question_is_asked_before_anything_happens() {
    let zoo = Plugin::new("panel-ask");
    let running = zoo.now();
    running.animals.asks.store(true, Ordering::SeqCst);
    let reader = reader(&zoo);
    let seen = reader
        .read_all("animals", Some("leo"))
        .unwrap()
        .version
        .unwrap();
    let remove = vec![Change::on("animals", Some("leo")).remove(seen)];
    assert!(matches!(reader.check(remove.clone()), Ok(Checked::Ask(_))));
    let mut apply = Apply::new("1", remove);
    assert!(matches!(reader.apply(apply.clone()), Ok(Outcome::Ask(_))));
    assert!(running.animals.get("leo").is_some());
    (apply.id, apply.asked) = ("2".to_owned(), true);
    assert!(matches!(
        reader.apply(apply.clone()),
        Ok(Outcome::Done { .. })
    ));
    // The same again is an answer, and nothing else.
    assert!(matches!(reader.apply(apply), Ok(Outcome::Done { .. })));
    assert_eq!(running.animals.count.load(Ordering::SeqCst), 1);
}

#[test]
fn a_change_by_a_command_names_whoever_made_it() {
    let zoo = Plugin::new("panel-command");
    let running = zoo.now();
    let reader = reader(&zoo);
    let seen = reader.read_all("animals", Some("leo")).unwrap().values["weight"]
        .version
        .clone();
    running.animals.all().get_mut("leo").unwrap().weight = 7;
    let mut news = News::new("animals");
    (news.object, news.by) = (Some("leo".to_owned()), Some(soulkit_api::By::console()));
    running.pages.changed(news);
    let change = Change::on("animals", Some("leo")).set("weight", 8, seen);
    let refused = refusal(reader.apply(Apply::new("1", vec![change])));
    let place = refused.places().remove(0);
    assert_eq!(
        (place.value, place.by),
        (Some(Data::Int(7)), Some(soulkit_api::By::console()))
    );
}

#[test]
fn a_list_is_searched_sorted_and_cut() {
    use soulkit_api::panel::{List, Sort, Where};
    let zoo = Plugin::new("panel-list");
    let running = zoo.now();
    for n in 0..150_u32 {
        let kind = if n % 2 == 0 { "lion" } else { "ape" };
        let animal = Animal {
            kind: kind.to_owned(),
            weight: 200 + n,
            likes: Vec::new(),
            code: None,
        };
        running.animals.all().insert(format!("n{n:03}"), animal);
    }
    let reader = reader(&zoo);
    let mut list = List::new("animals");
    list.r#where = vec![Where::is("kind", "lion")];
    let mut sort = Sort::by("weight");
    sort.down = true;
    list.sort = Some(sort);
    list.count = Some(30);
    let first = reader.list(list.clone()).unwrap();
    assert_eq!(
        (first.total, first.rows.len(), &*first.rows[0].object),
        (Some(76), 30, "n148")
    );
    assert_eq!(first.rows[0].title.as_deref(), Some("N148"));
    // The last row goes: the next ones are still the next ones.
    running.animals.all().remove(&first.rows[29].object);
    list.after = first.next;
    let second = reader.list(list.clone()).unwrap();
    assert_eq!(&*second.rows[0].object, "n088");
    list = List::new("animals");
    // What is too long for a table is named with its length.
    running.animals.all().get_mut("leo").unwrap().kind = "o".repeat(100_000);
    list.search = Some("LEO".to_owned());
    assert_eq!(
        reader.list(list.clone()).unwrap().rows[0].values["kind"].long,
        None
    );
    list.search = None;
    let leo = reader.list(list.clone()).unwrap().rows.remove(0);
    assert!(leo.values["kind"].value.is_none() && leo.values["kind"].long > Some(100_000));
    list.search = Some("LEO".to_owned());
    assert_eq!(reader.list(list.clone()).unwrap().rows.len(), 1);
    list.r#where = vec![Where::is("code", "1234")];
    assert_eq!(refusal(reader.list(list)).reason, Reason::Invalid);
}
