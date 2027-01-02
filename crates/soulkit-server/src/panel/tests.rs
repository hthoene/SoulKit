//! The test kit against pages made of settings and objects, with a real file for both.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use soulkit::config::{Current, List, Rule as _, Span, Switch, Text, Whole};
use soulkit::files::Problem;
use soulkit::testing::folder;
use soulkit_api::panel::testing::Trial;
use soulkit_api::panel::{
    Apply, Asked, Asks, Block, CHOSEN, Change, Checked, Choice, Counts, End, Mark, NOBODY, News,
    Noun, Order, Outcome, Owner, PageAsk, Person, Press, Pressed, Progress, Read, Reader, Shape,
    UNSAVED,
};
use soulkit_api::{Form, Reason, Refused, Unknown, Value, Wrong};
use soulshale_plugin::calls::Data;

use super::settings::{from_toml, to_toml};
use super::{Ask, Asker, Did, Found, No, Objects, Pages, Panel, Settings, Step, Table};
use crate::soon::{Soon, Wait};

soulkit::settings! {
    /// The door.
    struct Door {
        /// Who knows it comes in.
        password: String = "sesame-sesame".to_owned() => Text; secret restart,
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
        /// Who feeds it.
        keeper: String = "Alex".to_owned(),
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
                        keeper: "Alex".to_owned(),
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

    fn saving(&self) -> Option<&Soon> {
        Some(&self.saving)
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
        })
        .computed(
            Block::field("legs", "Legs at most", Shape::whole(0, 400)),
            &["most-animals"],
            |zoo| (i64::from(zoo.most_animals) * 4).into(),
        );
    let fed = Arc::clone(&animals);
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
        .field("keeper", |block| {
            block.mark(Mark::Private).needs_to_change(NOBODY)
        })
        .field("code", Block::secret)
        .options("kind", |_| ["lion", "ape"].map(Choice::new).into())
        .computed(
            Block::field("food", "Food a day", Shape::whole(0, 90_000)),
            &["weight", "likes"],
            |_, animal| (animal.weight * u32::try_from(1 + animal.likes.len()).unwrap()).into(),
        )
        .for_chosen(
            Block::button("feed", "Feed").mark(Mark::Normal),
            move |picked| {
                let mut all = fed.all();
                for (name, mut animal) in picked.compare(|name| all.get(name).cloned()) {
                    if animal.weight >= 9000 {
                        let full = Refused::new(Reason::Invalid, "it bursts");
                        picked.refuse(&name, full);
                        continue;
                    }
                    animal.weight += 1;
                    all.insert(name, animal);
                }
                Ok(Pressed::text("Fed.").into())
            },
        )
        .block(Block::button("open", "Open the gate").mark(Mark::Normal))
        .does("open", |press, _| {
            if press.asked {
                Ok(Did::Begun)
            } else {
                Err(No::Ask("Are they all inside?".to_owned()))
            }
        })
        .can_make(Mark::Careful)
        .can_remove("It leaves for ever.");
    let pages = Panel::new("zoo").settings(page).table(table).pages();
    Running {
        settings,
        animals,
        pages,
    }
}

#[test]
fn a_length_of_time_has_no_quotes_on_a_page() {
    let span = Span(Duration::ZERO, Duration::from_hours(24)).shape();
    assert_eq!(from_toml(&span, "\"5s\""), Data::from("5s"));
    assert_eq!(to_toml(&span, &"30s".into()).unwrap(), "\"30s\"");
    // In a list it stays as it is in the file.
    let list = List(Span(Duration::ZERO, Duration::MAX), 3).shape();
    assert_eq!(from_toml(&list, "[\"5s\"]"), Data::from("[\"5s\"]"));
    assert_eq!(to_toml(&list, &"[\"5s\"]".into()).unwrap(), "[\"5s\"]");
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

/// Asks in this language.
fn asks(pages: &Pages, language: &str, function: &str, request: impl Value) -> Data {
    let mut asked = Asked::by(Person::new(Asks::Console));
    asked.language = Some(language.to_owned());
    pages.answer(function, &asked.sign(request))
}

#[test]
fn whoever_asks_in_a_language_the_plugin_has_gets_it() {
    let folder = folder("panel-language");
    let (settings, _) = Current::<Zoo>::open(folder.join("config.toml"));
    let page = Settings::new("settings", "Settings", &Arc::new(settings));
    let mut panel = Panel::new("zoo").settings(page).words(|message| {
        let language = super::language();
        let own = |key: &str| {
            let is_german = language.as_deref() == Some("de") && key == "common.panel.not-within";
            is_german.then(|| "es liegt nicht zwischen %s und %s".to_owned())
        };
        message.render(&|key| own(key).or_else(|| soulkit::texts::own(key).map(str::to_owned)))
    });
    let german = |key: &str, language: &str| {
        let is_known =
            language.starts_with("de") && key.starts_with("zoo.pages.animals-at-once-not-more-");
        is_known.then(|| "Tiere auf einmal, 100%% höchstens.".to_owned())
    };
    panel.plugin.lookup = Some(Box::new(german));
    let pages = panel.pages();
    let texts = |language| {
        format!(
            "{:?}",
            asks(
                &pages,
                language,
                "page",
                PageAsk {
                    page: "settings".to_owned()
                }
            )
        )
    };
    assert!(texts("de-DE").contains("Tiere auf einmal, 100% höchstens."));
    assert!(texts("DE_de-x-a-very-long-tag").contains("Tiere auf einmal, 100% höchstens."));
    assert!(texts("en-GB").contains("Animals at once. Not more."));
    let hash = |language| {
        let answer = asks(&pages, language, "describe", ());
        let Some(Data::List(pages)) = answer.field("pages") else {
            panic!()
        };
        pages[0].field("hash").cloned()
    };
    // Whoever keeps a page must not take it for the same one in another language.
    assert_ne!(hash("de"), hash("en"));
    // One that the plugin does not have is English.
    assert_eq!(hash("fr"), hash("en"));
    let read = pages.answer("read", &Read::new("settings", None).into_data());
    let now = read
        .field("values")
        .and_then(|all| all.field("most-animals"));
    let version = now.and_then(|now| now.field("version")).cloned().unwrap();
    let version = soulkit_api::Version::read(&version, Unknown::Skipped).unwrap();
    let change = Change::on("settings", None).set("most-animals", 500, version);
    let refused = |language, id| {
        let apply = Apply::new(id, vec![change.clone()]);
        let answer = asks(&pages, language, "apply", apply);
        let Some(Data::List(at)) = answer.field("at") else {
            panic!("{answer:?}")
        };
        at[0].field("text").cloned()
    };
    assert_eq!(
        refused("de", "1"),
        Some("es liegt nicht zwischen 1 und 100".into())
    );
    assert_eq!(refused("fr", "2"), Some("it is not from 1 to 100".into()));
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
    // Also what was edited by hand.
    assert_eq!(zoo.now().settings.stored().most_animals, 10);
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

soulkit::settings! {
    /// Settings of a hut.
    struct Hut {
        /// Whether there is light.
        light: bool = true => Switch; mark(normal),
        /// The key of the weather service.
        key: String = String::new() => Text; secret restart,
    }
}

#[test]
fn the_kit_takes_away_a_secret_that_was_missing() {
    let folder = folder("panel-secret-missing");
    let (settings, _) = Current::<Hut>::open(folder.join("config.toml"));
    let settings = Arc::new(settings);
    let page = Settings::new("settings", "Settings", &settings);
    let tried = Trial::new(&Panel::new("hut").settings(page).pages()).run();
    assert_eq!((tried.values, tried.secrets), (1, 1));
    assert_eq!(settings.stored().key, "");
    assert!(settings.get().light);
}

#[test]
fn a_new_secret_says_that_it_counts_later() {
    let zoo = Plugin::new("panel-secret-later");
    let reader = reader(&zoo);
    let read = || {
        let mut values = reader.read_all("settings", None).unwrap().values;
        values.remove("door.password").unwrap()
    };
    let before = read();
    assert_eq!((before.counts, before.set_stored), (None, None));
    // Another one, and then none: the old one is in force until the restart.
    for (id, new, is_stored) in [("1", "open-sesame", true), ("2", "", false)] {
        let change = Change::on("settings", None).set("door.password", new, read().version);
        let Outcome::Done { done, .. } = reader.apply(Apply::new(id, vec![change])).unwrap() else {
            panic!("not done");
        };
        for now in [read(), done[0].values["door.password"].clone()] {
            assert_eq!((now.value, now.stored, now.set), (None, None, Some(true)));
            assert_eq!(now.set_stored, Some(is_stored));
            assert_eq!(now.counts, Some(Counts::Restart));
        }
    }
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
        fn saving(&self) -> Option<&Soon> {
            Some(&self.0)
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
            keeper: "Alex".to_owned(),
        };
        running.animals.all().insert(format!("n{n:03}"), animal);
    }
    let reader = reader(&zoo);
    let mut list = List::new("animals");
    list.r#where = vec![Where::is("kind", "lion")];
    let mut sort = Sort::by("weight");
    sort.down = true;
    list.sort = vec![sort];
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

/// A place with flags, whose names are only known while the plugin runs.
#[derive(Clone, Debug, Default, PartialEq)]
struct Land(BTreeMap<String, Data>);

impl Value for Land {
    fn form() -> Form {
        Form::new("a land")
    }

    fn into_data(self) -> Data {
        Data::Fields(self.0)
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        let Data::Fields(all) = data else {
            return Err(Wrong::new("it is no land"));
        };
        // A rule the shape does not know.
        if all.get("flags.song") == Some(&"noise".into()) {
            return Err(Wrong::new("that is no song").within("flags.song"));
        }
        Ok(Self(all.clone()))
    }

    fn size(&self) -> usize {
        Data::Fields(self.0.clone()).size()
    }
}

impl soulkit_api::Fields for Land {}

struct Lands {
    all: Mutex<BTreeMap<String, Land>>,
    saving: Soon,
    /// The file was edited by hand and is left alone.
    is_kept: AtomicBool,
}

impl Objects for Lands {
    type Object = Land;

    fn list(&self, ask: &Ask) -> Found<Land> {
        let all = self.all.lock().unwrap();
        let named = all.iter().map(|(name, land)| (name.clone(), land));
        let found = ask.find_by(named, |land, path| land.0.get(path).cloned());
        Found {
            objects: found
                .objects
                .into_iter()
                .map(|(name, land)| (name, land.clone()))
                .collect(),
            next: found.next,
            total: found.total,
        }
    }

    fn get(&self, name: &str) -> Option<Land> {
        self.all.lock().unwrap().get(name).cloned()
    }

    fn apply(&self, step: &mut Step<Land>) -> Result<(), No> {
        let mut all = self.all.lock().unwrap();
        step.compare(|name| all.get(name).cloned())?;
        if step.who().person.kind == Asks::Player
            && let Some(one) = step.wanted().first()
        {
            return Err(step.forbid(one, "flags.song", "only the console").into());
        }
        for one in step.take() {
            all.insert(one.name, one.after.unwrap());
        }
        Ok(())
    }

    fn saving(&self) -> Option<&Soon> {
        Some(&self.saving)
    }

    fn may_see(&self, who: &Asker) -> bool {
        who.person.kind != Asks::Agent
    }

    fn may_read(&self, who: &Asker, name: &str) -> bool {
        name != "west" || who.person.name.as_deref() != Some("Ben")
    }

    fn unsaved(&self, _: &str) -> Option<String> {
        let text = "somebody has edited the file".to_owned();
        self.is_kept.load(Ordering::SeqCst).then_some(text)
    }

    fn help(&self, name: &str, _: &Land) -> Option<String> {
        Some(format!("The land {name}."))
    }
}

#[test]
fn a_page_made_by_hand_has_values_that_come_later() {
    let land = |song: &str| {
        let people = vec![Data::from("g:kings"), "n:Max".into()];
        Land(BTreeMap::from([
            ("flags.song".to_owned(), song.into()),
            ("people".to_owned(), Data::List(people)),
        ]))
    };
    let all = [("east", land("La")), ("west", land("Do"))];
    let lands = Arc::new(Lands {
        all: Mutex::new(all.map(|(name, land)| (name.to_owned(), land)).into()),
        saving: Soon::new("lands", WAIT, || Ok::<_, String>(())),
        is_kept: AtomicBool::new(false),
    });
    let flags = Arc::new(AtomicU32::new(1));
    let state = Arc::clone(&flags);
    let blocks = move || {
        let names = ["song", "dance"].into_iter();
        let flags = names.take(state.load(Ordering::SeqCst) as usize);
        let flag = |name: &str| {
            let shape = Shape::text(1, Some(9));
            let block = Block::field(format!("flags.{name}"), name, shape);
            block.optional().mark(Mark::Normal)
        };
        let people = Shape::list(Shape::player().or_groups().or_names(), 9);
        let people = Block::field("people", "People", people).mark(Mark::Normal);
        vec![
            Block::flags(
                "flags",
                "Flags",
                Noun::new("flag", "flags"),
                flags.map(flag),
            ),
            Block::section("who", "People", [people]),
        ]
    };
    let state = Arc::clone(&flags);
    let table = Table::new("lands", "Lands", Arc::clone(&lands))
        .object(move || state.load(Ordering::SeqCst).into(), blocks)
        .columns(["flags.song", "people"])
        .filters(["people"]);
    let pages = Panel::new("zoo").table(table).pages();
    Trial::new(&pages).settled(|| lands.saving.finish()).run();

    let send = |function: &str, request: Data| Ok(pages.answer(function, &request));
    let console = Reader::new(send, Asked::by(Person::new(Asks::Console)));
    let page = |count| {
        flags.store(count, Ordering::SeqCst);
        console.page("lands").unwrap().values().len()
    };
    assert_eq!((page(1), page(2)), (2, 3));
    let mut list = soulkit_api::panel::List::new("lands");
    list.r#where = vec![soulkit_api::panel::Where::is("people", "g:kings")];
    list.sort = vec![soulkit_api::panel::Sort::by("flags.song")];
    let rows = console.list(list).unwrap().rows;
    assert_eq!((rows.len(), &*rows[0].object), (2, "west"));
    assert_eq!(rows[0].help.as_deref(), Some("The land west."));

    let set = |id: &str, song: &str| {
        let seen = console.read_all("lands", Some("west")).unwrap();
        let version = seen.values["flags.song"].version.clone();
        Apply::new(
            id,
            vec![Change::on("lands", Some("west")).set("flags.song", song, version)],
        )
    };
    let refused = refusal(console.apply(set("1", "noise")));
    assert_eq!(refused.places()[0].path.as_deref(), Some("flags.song"));
    // The plugin knows who asks, and the next one hears whose change was first.
    let max = soulshale_plugin::Uuid::from_u128(7);
    let player = Reader::new(send, Asked::by(Person::player(max, "Max")));
    let refused = refusal(player.apply(set("2", "Re")));
    assert_eq!(refused.reason, Reason::NotAllowed);
    let ben = Reader::new(send, Asked::by(Person::player(max, "Ben")));
    assert!(ben.read_all("lands", Some("east")).is_ok());
    let hidden = refusal(ben.read_all("lands", Some("west")));
    assert_eq!(hidden.reason, Reason::NotFound);
    let hidden = refusal(ben.apply(set("ben", "Re")));
    assert_eq!(hidden.reason, Reason::NotFound);
    let agent = Reader::new(send, Asked::by(Person::new(Asks::Agent)));
    let refused = refusal(agent.read_all("lands", Some("west")));
    assert_eq!(refused.reason, Reason::NotAllowed);

    lands.is_kept.store(true, Ordering::SeqCst);
    let done = console.apply(set("3", "Mi"));
    assert!(
        matches!(done, Ok(Outcome::Done { saved: false, .. })),
        "{done:?}"
    );
    lands.saving.finish();
    let progress = console.order(soulkit_api::panel::Order::new("3")).unwrap();
    assert_eq!(progress.end, Some(soulkit_api::panel::End::Unsaved));
    assert_eq!(&*progress.text.unwrap(), "somebody has edited the file");
}

soulkit_api::record! {
    /// A shelf.
    struct Shelf {
        /// What stands on it.
        label: String,
    }
}

soulkit_api::record! {
    /// Something on a shelf.
    struct Thing {
        /// Where it stands.
        shelf: String,
        /// The lowest comes first.
        place: u32,
    }
}

#[derive(Clone, Default)]
struct Stock {
    shelves: BTreeMap<String, Shelf>,
    things: BTreeMap<String, Thing>,
}

/// Two pages of one plugin that depend on each other, under one lock.
struct Shelves(Arc<Mutex<Stock>>, Soon);
struct Things(Arc<Mutex<Stock>>, Soon);

impl Objects for Shelves {
    type Object = Shelf;

    fn list(&self, ask: &Ask) -> Found<Shelf> {
        ask.find(self.0.lock().unwrap().shelves.clone())
    }

    fn get(&self, name: &str) -> Option<Shelf> {
        self.0.lock().unwrap().shelves.get(name).cloned()
    }

    fn apply(&self, step: &mut Step<Shelf>) -> Result<(), No> {
        let mut stock = self.0.lock().unwrap();
        step.compare(|name| stock.shelves.get(name).cloned())?;
        let mut things: BTreeMap<_, _> = stock.things.clone();
        for (name, thing) in step.earlier::<Thing>("things") {
            match thing {
                Some(thing) => things.insert(name, thing),
                None => things.remove(&name),
            };
        }
        for gone in step.wanted().iter().filter(|one| one.after.is_none()) {
            if things.values().any(|thing| thing.shelf == gone.name) {
                return Err(step.refuse_whole(gone, "it is not empty").into());
            }
        }
        for one in step.take() {
            match one.after {
                Some(after) => stock.shelves.insert(one.name, after),
                None => stock.shelves.remove(&one.name),
            };
        }
        Ok(())
    }

    fn saving(&self) -> Option<&Soon> {
        Some(&self.1)
    }
}

impl Objects for Things {
    type Object = Thing;

    fn list(&self, ask: &Ask) -> Found<Thing> {
        ask.find(self.0.lock().unwrap().things.clone())
    }

    fn get(&self, name: &str) -> Option<Thing> {
        self.0.lock().unwrap().things.get(name).cloned()
    }

    fn apply(&self, step: &mut Step<Thing>) -> Result<(), No> {
        let mut stock = self.0.lock().unwrap();
        step.compare(|name| stock.things.get(name).cloned())?;
        let earlier = step.earlier::<Shelf>("shelves");
        for one in step.wanted() {
            let Some(thing) = &one.after else { continue };
            let is_there = match earlier.get(&thing.shelf) {
                Some(shelf) => shelf.is_some(),
                None => stock.shelves.contains_key(&thing.shelf),
            };
            if !is_there {
                return Err(step.refuse(one, "shelf", "there is no such shelf").into());
            }
        }
        let most = step.earlier_settings::<Zoo>("settings");
        if most.is_some_and(|most| most.most_animals < 2) {
            return Err(Refused::new(Reason::Limit, "too many").into());
        }
        for one in step.take() {
            match one.after {
                Some(after) => stock.things.insert(one.name, after),
                None => stock.things.remove(&one.name),
            };
        }
        Ok(())
    }

    fn saving(&self) -> Option<&Soon> {
        Some(&self.1)
    }
}

#[test]
fn each_page_sees_the_changes_before_it() {
    let shelf = |label: &str| Shelf {
        label: label.to_owned(),
    };
    let thing = |shelf: &str, place| Thing {
        shelf: shelf.to_owned(),
        place,
    };
    let things = [
        ("axe", thing("old", 2)),
        ("bow", thing("top", 5)),
        ("cup", thing("old", 1)),
    ];
    let shelves = [("old", shelf("Old")), ("top", shelf("Top"))];
    let stock = Arc::new(Mutex::new(Stock {
        shelves: shelves.map(|(name, one)| (name.to_owned(), one)).into(),
        things: things.map(|(name, one)| (name.to_owned(), one)).into(),
    }));
    let soon = || Soon::new("stock", WAIT, || Ok::<_, String>(()));
    let (settings, _) = Current::<Zoo>::open(folder("panel-earlier").join("config.toml"));
    let settings = Arc::new(settings);
    let shelves = Table::new(
        "shelves",
        "Shelves",
        Arc::new(Shelves(stock.clone(), soon())),
    )
    .mark(&Mark::Normal, ["label"])
    .can_make(Mark::Normal)
    .can_remove("It is gone.");
    let things = Table::new("things", "Things", Arc::new(Things(stock.clone(), soon())))
        .mark(&Mark::Normal, ["shelf", "place"])
        .columns(["shelf"])
        .order("place", Some("shelf"))
        .can_make(Mark::Normal)
        .can_remove("It is gone.");
    let pages = Panel::new("zoo")
        .settings(Settings::new("settings", "Settings", &settings))
        .table(shelves)
        .table(things)
        .pages();
    let send = |function: &str, request: Data| Ok(pages.answer(function, &request));
    let reader = Reader::new(send, Asked::by(Person::new(Asks::Console)));
    // The number they are moved by is no column, and in the rows all the same.
    let rows = reader
        .list(soulkit_api::panel::List::new("things"))
        .unwrap()
        .rows;
    assert!(rows.iter().all(|row| row.values.contains_key("place")));
    let names = |sort: Vec<soulkit_api::panel::Sort>| -> Vec<String> {
        let mut list = soulkit_api::panel::List::new("things");
        list.sort = sort;
        let rows = reader.list(list).unwrap().rows.into_iter();
        rows.map(|row| row.object).collect()
    };
    // Together by their shelf, and there by their place.
    assert_eq!(names(Vec::new()), ["cup", "axe", "bow"]);
    let mut by_shelf = soulkit_api::panel::Sort::by("shelf");
    by_shelf.down = true;
    let by_place = soulkit_api::panel::Sort::by("place");
    assert_eq!(names(vec![by_shelf, by_place]), ["bow", "cup", "axe"]);

    let seen = |name: &str| reader.read_all("things", Some(name)).unwrap();
    let old = reader.read_all("shelves", Some("old")).unwrap();
    let make = |name: &str| {
        let label = BTreeMap::from([("label".to_owned(), "New".into())]);
        Change::on("shelves", Some(name)).make(label)
    };
    let moved = |name: &str, to: &str| {
        let version = seen(name).values["shelf"].version.clone();
        Change::on("things", Some(name)).set("shelf", to, version)
    };
    let gone = Change::on("shelves", Some("old")).remove(old.version.unwrap());
    // Out of the old one, before it goes: the pages take turns.
    let axe = Change::on("things", Some("axe")).remove(seen("axe").version.unwrap());
    let all = vec![make("new"), moved("cup", "new"), axe, gone.clone()];
    assert!(matches!(
        reader.check(all.clone()),
        Ok(Checked::Fine(would)) if would.len() == 4
    ));
    // The other way round it does not go, and nothing is left of it.
    let mut wrong = all.clone();
    wrong.rotate_right(1);
    let refused = refusal(reader.apply(Apply::new("1", wrong)));
    assert_eq!(
        (refused.reason.clone(), refused.places()[0].change),
        (Reason::Invalid, 0)
    );
    let refused = refusal(reader.apply(Apply::new("2", vec![moved("cup", "new"), make("new")])));
    assert_eq!(refused.places()[0].path.as_deref(), Some("shelf"));
    assert_eq!(stock.lock().unwrap().shelves.len(), 2);
    let version = reader.read_all("settings", None).unwrap().values["most-animals"].clone();
    let few = Change::on("settings", None).set("most-animals", 1, version.version);
    let refused = refusal(reader.check(vec![few, moved("cup", "top")]));
    assert_eq!(refused.reason, Reason::Limit);

    assert!(matches!(
        reader.apply(Apply::new("3", all)),
        Ok(Outcome::Done { .. })
    ));
    assert_eq!(names(Vec::new()), ["bow", "cup"]);
    let stock = stock.lock().unwrap();
    assert!(!stock.shelves.contains_key("old") && stock.things["cup"].shelf == "new");
}

#[test]
fn settings_that_do_not_go_with_other_files_are_refused_before_anything_is_written() {
    let path = folder("panel-check").join("config.toml");
    let settings = Arc::new(Current::<Zoo>::open(path.clone()).0);
    let before = fs::read_to_string(&path).unwrap();
    let check = |zoo: &Zoo| {
        let mut problem = Problem::of("houses.toml", soulkit::message::Message::text("no room"));
        problem.key = "most-animals.of-all".to_owned();
        let is_wrong = zoo.most_animals > 50;
        is_wrong.then_some(problem).into_iter().collect()
    };
    let pages = Panel::new("zoo")
        .settings(Settings::new("settings", "Settings", &settings).check(check))
        .pages();
    let send = |function: &str, request: Data| Ok(pages.answer(function, &request));
    let reader = Reader::new(send, Asked::by(Person::new(Asks::Console)));
    let seen = reader.read_all("settings", None).unwrap().values;
    let most = |number: u32| {
        let version = seen["most-animals"].version.clone();
        vec![Change::on("settings", None).set("most-animals", number, version)]
    };
    let refused = refusal(reader.check(most(60)));
    assert_eq!(refused.places()[0].path.as_deref(), Some("most-animals"));
    let refused = refusal(reader.apply(Apply::new("1", most(60))));
    assert_eq!(refused.reason, Reason::Invalid);
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    let done = reader.apply(Apply::new("2", most(50)));
    assert!(matches!(done, Ok(Outcome::Done { .. })), "{done:?}");
    assert_eq!(settings.get().most_animals, 50);
}

#[test]
fn a_button_of_an_object_begins_work_once_even_after_a_crash() {
    // What the plugin keeps of its work: the numbers, and whether it is over.
    let works = Arc::new(Mutex::new(BTreeMap::<String, bool>::new()));
    let start = || {
        let lands = Arc::new(Lands {
            all: Mutex::new([("west".to_owned(), Land::default())].into()),
            saving: Soon::new("lands", WAIT, || Ok::<_, String>(())),
            is_kept: AtomicBool::new(false),
        });
        let blocks = || {
            let deep = Block::field("deep", "Depth", Shape::whole(1, 9));
            let clear = Block::button("clear", "Clear").with("blocks", vec![deep]);
            vec![Block::section("work", "Work", [clear])]
        };
        let (begun, asked) = (Arc::clone(&works), Arc::clone(&works));
        let table = Table::new("lands", "Lands", lands)
            .object(|| 0, blocks)
            .does("clear", move |press, who| {
                if who.person.kind == Asks::Player {
                    return Err(Refused::new(Reason::NotAllowed, "not you").into());
                }
                if !press.asked {
                    return Err(No::Ask("All of the west?".to_owned()));
                }
                begun.lock().unwrap().insert(press.id.clone(), false);
                Ok(Did::Begun)
            });
        Panel::new("zoo")
            .table(table)
            .works(move |plugin, order| {
                assert_eq!(plugin, "trial");
                let is_over = *asked.lock().unwrap().get(&order.id)?;
                Some(if is_over {
                    Progress::over(End::Done, None).text("It is empty.")
                } else {
                    Progress::going_on().text("it digs").can_stop(false)
                })
            })
            .pages()
    };
    let mut pages = start();
    let send = |pages: &Pages, function: &str, press: &Press| {
        let request = |function: &str, data: Data| Ok(pages.answer(function, &data));
        let kind = if function == "player" {
            Asks::Player
        } else {
            Asks::Console
        };
        Reader::new(request, Asked::by(Person::new(kind))).press(press.clone())
    };
    let press = |id: &str, asked: bool| {
        let mut press = Press::new(id, "lands", "clear");
        press.object = Some("west".to_owned());
        press.values = [("deep".to_owned(), 3.into())].into();
        press.asked = asked;
        press
    };
    let asked = send(&pages, "", &press("1", false));
    assert!(matches!(asked, Ok(Outcome::Ask(text)) if text == "All of the west?"));
    let refused = refusal(send(&pages, "player", &press("2", true)));
    assert_eq!(refused.reason, Reason::NotAllowed);
    let mut wrong = press("3", true);
    wrong.values.insert("deep".to_owned(), 10.into());
    let refused = refusal(send(&pages, "", &wrong));
    assert_eq!(refused.places()[0].path.as_deref(), Some("deep"));
    wrong.object = Some("south".to_owned());
    assert_eq!(refusal(send(&pages, "", &wrong)).reason, Reason::Invalid);
    let mut gone = press("4", true);
    gone.object = Some("south".to_owned());
    assert_eq!(refusal(send(&pages, "", &gone)).reason, Reason::NotFound);
    assert!(works.lock().unwrap().is_empty());

    let begins = |pages: &Pages| {
        let answer = send(pages, "", &press("5", true));
        assert!(
            matches!(&answer, Ok(Outcome::Order(id)) if id == "5"),
            "{answer:?}"
        );
    };
    begins(&pages);
    // The answer has got lost, and the plugin remembers nothing but its work.
    pages = start();
    begins(&pages);
    let far = |pages: &Pages| {
        let request = |function: &str, data: Data| Ok(pages.answer(function, &data));
        let reader = Reader::new(request, Asked::by(Person::new(Asks::Console)));
        reader.order(Order::new("5")).unwrap()
    };
    let digs = far(&pages);
    assert_eq!(
        (digs.text.as_deref(), digs.cancel),
        (Some("it digs"), Some(false))
    );
    works.lock().unwrap().insert("5".to_owned(), true);
    let over = far(&pages);
    assert_eq!(over.end, Some(End::Done));
    let done = Outcome::done(Pressed::text("It is empty."), true).into_data();
    assert_eq!(over.answer, Some(done));
}

#[test]
fn a_button_does_it_to_those_that_are_as_they_were_seen() {
    let zoo = Plugin::new("panel-chosen");
    let reader = reader(&zoo).owner_can(vec![CHOSEN.to_owned()]);
    let seen = |name: &str| reader.read_all("animals", Some(name)).unwrap().version;
    let (leo, max) = (seen("leo").unwrap(), seen("max").unwrap());
    let press = Press::new("feed-1", "animals", "feed").objects([
        ("max", max.clone()),
        ("nobody", max.clone()),
        ("leo", max),
    ]);
    for _ in 0..2 {
        let Outcome::Done { done, .. } = reader.press(press.clone()).unwrap() else {
            panic!("not done");
        };
        let each = done.objects.unwrap();
        let each: Vec<_> = each
            .iter()
            .map(|one| (&*one.object, &one.refused))
            .collect();
        assert_eq!(
            each,
            [
                ("max", &None),
                ("nobody", &Some(Reason::NotFound)),
                ("leo", &Some(Reason::Conflict)),
            ]
        );
    }
    assert_eq!(seen("leo"), Some(leo));
    assert_eq!(zoo.now().animals.all()["max"].weight, 61);
}

#[test]
fn what_is_typed_is_worked_with_and_not_kept() {
    let zoo = Plugin::new("panel-typed");
    let reader = reader(&zoo).owner_can(vec![UNSAVED.to_owned()]);
    let with = |page: &str, object: Option<&str>, path: &str, need: &str, value: Data| {
        let mut read = Read::new(page, object);
        read.paths = Some(vec![path.to_owned(), need.to_owned()]);
        read.with = Some([(need.to_owned(), value)].into());
        let values = reader.read(read).map(|values| values.values);
        values.map(|mut all| [path, need].map(|path| all.remove(path).unwrap().value.unwrap()))
    };
    let food = with("animals", Some("leo"), "food", "weight", 10.into()).unwrap();
    assert_eq!(food, [30.into(), 190.into()]);
    let legs = with("settings", None, "legs", "most-animals", 5.into()).unwrap();
    assert_eq!(legs, [20.into(), 10.into()]);
    let secret = with("animals", Some("leo"), "food", "code", "x".into());
    assert_eq!(refusal(secret).reason, Reason::Invalid);
}

#[test]
fn a_button_beside_the_table_asks_and_goes_on() {
    let zoo = Plugin::new("panel-beside");
    let reader = reader(&zoo);
    let mut press = Press::new("open-1", "animals", "open");
    assert!(matches!(reader.press(press.clone()), Ok(Outcome::Ask(_))));
    (press.id, press.asked) = ("open-2".to_owned(), true);
    assert!(matches!(reader.press(press.clone()), Ok(Outcome::Order(id)) if id == "open-2"));
    (press.id, press.object) = ("open-3".to_owned(), Some("leo".to_owned()));
    assert_eq!(refusal(reader.press(press)).reason, Reason::Invalid);
}

#[test]
fn a_page_is_made_at_the_first_question() {
    let made = Arc::new(AtomicU32::new(0));
    let count = Arc::clone(&made);
    let blocks = move || {
        count.fetch_add(1, Ordering::SeqCst);
        vec![Block::field("kind", "Kind", Shape::text(1, None))]
    };
    let animals = Animals::open(folder("page-made-late").join("animals"), &Arc::default());
    let table = Table::new("animals", "Animals", Arc::new(animals)).object(|| 0, blocks);
    let pages = Panel::new("zoo").table(table).pages();
    // What decides which functions are offered.
    assert!(pages.has("list") && !pages.has("options"));
    assert_eq!(made.load(Ordering::SeqCst), 0);
    let reader = Reader::new(
        |function: &str, request| Ok(pages.answer(function, &request)),
        Asked::by(Person::new(Asks::Console)),
    );
    assert_eq!(reader.describe().unwrap().pages.len(), 1);
    assert_eq!(reader.page("animals").unwrap().object.unwrap().len(), 1);
    assert_eq!(made.load(Ordering::SeqCst), 1);
}
