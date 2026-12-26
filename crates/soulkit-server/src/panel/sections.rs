//! A page with settings under names an admin chooses.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use soulkit::config::{Current, Named, NotApplied, Section};
use soulkit::files::Problem;
use soulkit_api::panel::At;
use soulkit_api::{Reason, Refused};
use soulshale_plugin::calls::Data;

use super::No;
use super::find::{Ask, Found};
use super::plain::{self, from_toml, keys, to_toml};
use super::step::{Ready, Step};
use super::table::{Objects, Table};
use super::values::Wrongs;
use crate::soon::{Soon, Wait};

/// What a section says itself, by the keys of the settings.
type Own = BTreeMap<String, Data>;
type Get<S, T> = fn(&S) -> &Named<T>;
type GetMut<S, T> = fn(&mut S) -> &mut Named<T>;
type Rule = Box<dyn Fn(&str) -> Result<(), String> + Send + Sync>;
type Help = Box<dyn Fn(&str) -> String + Send + Sync>;

/// The sections of a [`Named`] as objects of a page, such as limits for each group: they are made and
/// removed there, and what a section does not say itself is shown as taken from above. Names, ranges,
/// explanations and marks come from [`settings!`](soulkit::settings), as for [`Settings`](super::Settings), and stand in
/// the same file. The rest is said with the methods of [`Table`].
///
/// ```
/// # let folder = soulkit::testing::folder("panel-sections-example");
/// use std::sync::Arc;
/// use soulkit::config::{Current, Named, Whole};
/// use soulkit_api::panel::testing::Trial;
/// use soulkit_api::panel::{Mark, Noun};
/// use soulkit_server::panel::{Panel, Sections};
///
/// soulkit::settings! {
///     /// What a group may do.
///     struct Group {
///         /// Animals at once.
///         animals: u32 = 10 => Whole(1, 100); mark(careful),
///     }
/// }
///
/// soulkit::settings! {
///     /// Settings of the zoo.
///     struct Zoo {
///         everybody: Group,
///         /// A section for each group that differs: [groups.keepers].
///         groups: Named<Group> => everybody,
///     }
/// }
///
/// let path = folder.join("config.toml");
/// std::fs::write(&path, "[groups.keepers]\nanimals = 50")?;
/// let settings = Arc::new(Current::<Zoo>::open(path).0);
/// let groups = Sections::new(&settings, |zoo| &zoo.groups, |zoo| &mut zoo.groups)
///     .page("groups", "Groups")
///     .noun(Noun::new("group", "groups"), "No group differs.")
///     .can_make(Mark::Careful)
///     .can_remove("The group has the settings of everybody then.");
/// let panel = Panel::new("zoo").table(groups);
/// let tried = Trial::new(&panel.pages()).run();
/// assert_eq!((tried.values, tried.objects), (1, 1));
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Sections<S, T> {
    current: Arc<Current<S>>,
    get: Get<S, T>,
    get_mut: GetMut<S, T>,
    rule: Rule,
    help: Option<Help>,
    /// Everything is written before a change is over, so this never has anything to do.
    saving: Soon,
    /// Why the file does not have the last change of a section.
    unsaved: Mutex<BTreeMap<String, String>>,
}

impl<S, T> fmt::Debug for Sections<S, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sections").finish_non_exhaustive()
    }
}

/// What is to become of a section.
enum Edit {
    /// It is new, with nothing of its own.
    Make(String),
    Remove(String),
    /// Section, key and value as TOML.
    Set(String, String, String),
    Unset(String, String),
}

impl Edit {
    fn make<T: Section>(&self, all: &mut Named<T>) -> Result<(), Vec<Problem>> {
        match self {
            Self::Make(name) => {
                all.remove(name);
                all.change(name, |_| {});
            }
            Self::Remove(name) => drop(all.remove(name)),
            Self::Set(name, key, value) => all.set(name, key, value)?,
            Self::Unset(name, key) => drop(all.unset(name, key)),
        }
        Ok(())
    }
}

impl<S: Section, T: Section> Sections<S, T> {
    /// The sections, with the way to them among the settings.
    pub fn new(current: &Arc<Current<S>>, get: Get<S, T>, get_mut: GetMut<S, T>) -> Self {
        let wait = Wait {
            quiet: Duration::ZERO,
            most: Duration::ZERO,
        };
        Self {
            current: Arc::clone(current),
            get,
            get_mut,
            rule: Box::new(|_| Ok(())),
            help: None,
            saving: Soon::new("The settings", wait, || Ok::<_, String>(())),
            unsaved: Mutex::default(),
        }
    }

    /// Which names a new section may have; the text says what is wrong with one.
    #[must_use]
    pub fn names(
        mut self,
        rule: impl Fn(&str) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.rule = Box::new(rule);
        self
    }

    /// Says more about the section with a name, such as for whom it holds.
    #[must_use]
    pub fn help(mut self, help: impl Fn(&str) -> String + Send + Sync + 'static) -> Self {
        self.help = Some(Box::new(help));
        self
    }

    /// The page, with this name for ever, and this title for people.
    pub fn page(self, id: &str, title: &str) -> Table<Self> {
        let blocks = plain::blocks(&T::default().parts(""), |key, entry| {
            plain::block(key, entry).optional()
        });
        Table::of(id, title, Arc::new(self), blocks)
    }

    /// What this section says itself.
    fn own(all: &Named<T>, name: &str) -> Option<Own> {
        let mut entries = keys(&all.get(name)?.parts(""));
        entries.retain(|(key, _)| all.says(name, key));
        Some(values(entries))
    }

    /// What is to be done, or what cannot be written into a file.
    fn edits(&self, step: &Step<Own>) -> Result<Vec<Edit>, Refused> {
        let shapes: BTreeMap<_, _> = keys(&T::default().parts("")).into_iter().collect();
        let mut edits = Vec::new();
        for one in step.wanted() {
            let name = &one.name;
            let Some(after) = &one.after else {
                edits.push(Edit::Remove(name.clone()));
                continue;
            };
            if one.before.is_none() {
                (self.rule)(name).map_err(|text| step.refuse_whole(one, text))?;
                edits.push(Edit::Make(name.clone()));
            }
            let before = one.before.iter().flatten();
            let gone = before.filter(|(key, _)| !after.contains_key(*key));
            edits.extend(gone.map(|(key, _)| Edit::Unset(name.clone(), key.clone())));
            for (key, value) in after {
                if one.before.as_ref().and_then(|before| before.get(key)) == Some(value) {
                    continue;
                }
                let entry = shapes.get(key);
                let toml = entry.and_then(|entry| to_toml(&entry.shape, value));
                let toml = toml.ok_or_else(|| step.refuse(one, key, "a file cannot hold this"))?;
                edits.push(Edit::Set(name.clone(), key.clone(), toml));
            }
        }
        Ok(edits)
    }

    /// The refusal for whoever has asked. The keys of problems with a value count from the section.
    fn refused(step: &Step<Own>, wanted: &[Ready<Own>], why: NotApplied<Refused>) -> Refused {
        let shared = step.shared();
        match why {
            NotApplied::Refused(refused) => refused,
            NotApplied::File(problems) => shared.unwritten(&problems),
            NotApplied::Wrong(problems) => {
                let mut wrongs = Wrongs::default();
                for problem in &problems {
                    let has = |one: &&Ready<Own>| {
                        one.after
                            .as_ref()
                            .is_some_and(|after| after.contains_key(&problem.key))
                    };
                    let text = shared.text(problem);
                    let one = wanted.iter().find(has).or_else(|| wanted.first());
                    let places = one.map(|one| step.refuse(one, &problem.key, text).places());
                    places
                        .into_iter()
                        .flatten()
                        .for_each(|at: At| wrongs.invalid(at));
                }
                let none = || Refused::new(Reason::Invalid, "a value is not allowed");
                wrongs.end().err().unwrap_or_else(none)
            }
            _ => Refused::new(Reason::NotSaved, "the settings cannot be changed"),
        }
    }
}

fn values(entries: Vec<(String, soulkit::config::Entry)>) -> Own {
    let value = |(key, entry): (String, soulkit::config::Entry)| {
        let value = from_toml(&entry.shape, &entry.value);
        (key, value)
    };
    entries.into_iter().map(value).collect()
}

impl<S: Section, T: Section> Objects for Sections<S, T> {
    type Object = Own;

    fn list(&self, ask: &Ask) -> Found<Own> {
        let (all, base) = (self.current.stored(), self.above("").unwrap_or_default());
        let all = (self.get)(&all);
        let own = |(name, _): (&str, &T)| Some((name.to_owned(), Self::own(all, name)?));
        // Sorted and filtered by what holds, wherever that comes from.
        let found = ask.find_by(all.iter().filter_map(own), |own, path| {
            own.get(path).or_else(|| base.get(path)).cloned()
        });
        Found {
            objects: found.objects,
            next: found.next,
            total: found.total,
        }
    }

    fn get(&self, name: &str) -> Option<Own> {
        let mut found = None;
        let look = |file: &S| {
            found = Self::own((self.get)(file), name);
            Err::<fn(&mut S) -> _, _>(())
        };
        match self.current.plan(true, look) {
            // A file nobody can read holds nothing new.
            Err(NotApplied::File(_)) => Self::own((self.get)(&self.current.stored()), name),
            _ => found,
        }
    }

    fn above(&self, _: &str) -> Option<Own> {
        Some(values(keys(
            &(self.get)(&self.current.get()).base().parts(""),
        )))
    }

    fn in_force(&self, name: &str) -> Option<Own> {
        Self::own((self.get)(&self.current.get()), name)
    }

    fn touches_files(&self) -> bool {
        true
    }

    fn apply(&self, step: &mut Step<Own>) -> Result<(), No> {
        let mut wanted = Vec::new();
        let done = self.current.plan(step.is_dry(), |file| {
            let all = (self.get)(file);
            step.compare(|name| Self::own(all, name))?;
            wanted = step.wanted().to_vec();
            let edits = self.edits(step)?;
            Ok(move |settings: &mut S| {
                let all = (self.get_mut)(settings);
                edits.iter().try_for_each(|edit| edit.make(all))
            })
        });
        let unsaved = done.map_err(|why| Self::refused(step, &wanted, why))?;
        if step.is_dry() {
            return Ok(());
        }
        if !unsaved.is_empty() {
            let text = format!("the file has no place for {}", unsaved.join(", "));
            let names = wanted.into_iter().map(|one| (one.name, text.clone()));
            let mut all = self.unsaved.lock().unwrap_or_else(PoisonError::into_inner);
            all.extend(names);
        }
        // The file has it already.
        drop(step.take());
        step.shared().then();
        Ok(())
    }

    fn saving(&self) -> &Soon {
        &self.saving
    }

    fn unsaved(&self, name: &str) -> Option<String> {
        let mut all = self.unsaved.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(name)
    }

    fn help(&self, name: &str, _: &Own) -> Option<String> {
        self.help.as_ref().map(|help| help(name))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    use soulkit::config::Whole;
    use soulkit_api::panel::testing::Trial;
    use soulkit_api::panel::{
        Apply, Asked, Asks, Change, Counts, Mark, Noun, Origin, Outcome, Person, Reader,
    };

    use super::super::{Panel, Settings};
    use super::*;

    soulkit::settings! {
        /// What a group may do.
        struct Group {
            /// Animals at once.
            animals: i64 = 10 => Whole(-1, 100); none(-1) mark(careful),
            /// Memory for them.
            memory: u32 = 64 => Whole(1, 1024); restart unit "MB" mark(careful),
            rest: Rest,
        }
    }

    soulkit::settings! {
        /// Breaks.
        struct Rest {
            /// Minutes of each.
            minutes: u32 = 5 => Whole(1, 60); mark(normal),
        }
    }

    soulkit::settings! {
        /// Settings of the zoo.
        struct Zoo {
            everybody: Group,
            /// A section for each group that differs: [groups.keepers].
            groups: Named<Group> => everybody,
        }
    }

    const TEXT: &str = "[groups.keepers]\nanimals = 50\n# Mine.\nrest.minutes = 7\n";

    fn open(name: &str) -> (std::path::PathBuf, Arc<Current<Zoo>>, super::super::Pages) {
        let path = soulkit::testing::folder(name).join("config.toml");
        fs::write(&path, TEXT).unwrap();
        let settings = Arc::new(Current::<Zoo>::open(path.clone()).0);
        let rule = |name: &str| match name {
            "everybody" => Err("everybody is no group".to_owned()),
            _ => Ok(()),
        };
        let groups = Sections::new(&settings, |zoo| &zoo.groups, |zoo| &mut zoo.groups)
            .names(rule)
            .help(|name| format!("The right zoo.{name}."))
            .page("groups", "Groups")
            .noun(Noun::new("group", "groups"), "No group differs.")
            .can_make(Mark::Careful)
            .can_remove("The group has the settings of everybody then.");
        let pages = Panel::new("zoo")
            .settings(Settings::new("settings", "Settings", &settings))
            .table(groups)
            .pages();
        (path, settings, pages)
    }

    #[test]
    fn sections_are_objects_that_keep_to_the_interface() {
        let (path, settings, pages) = open("panel-sections");
        let edit = || {
            let text = fs::read_to_string(&path).unwrap();
            let line = text
                .lines()
                .rfind(|line| line.starts_with("animals"))
                .unwrap();
            let (rest, _) = text.rsplit_once(line).unwrap();
            let behind = &text[rest.len() + line.len()..];
            fs::write(&path, format!("{rest}animals = 77{behind}")).unwrap();
        };
        let part = path.with_file_name("config.toml.part");
        let tried = Trial::new(&pages)
            .full_disk(|is_full| {
                if is_full {
                    fs::create_dir(&part).unwrap();
                } else if part.exists() {
                    fs::remove_dir(&part).unwrap();
                }
            })
            .by_hand("groups", Some("keepers"), "animals", edit)
            .run();
        assert_eq!((tried.pages, tried.objects), (2, 1));
        assert_eq!(tried.values, 2);
        settings.reload();
        assert_eq!(
            settings.get().groups.get("keepers").unwrap().rest.minutes,
            7
        );
    }

    #[test]
    fn a_section_shows_what_it_takes_from_above_and_can_get_another_name() {
        let (path, settings, pages) = open("panel-sections-above");
        let send = |function: &str, request: Data| {
            Ok(soulkit_api::panel::Owner::answer(
                &pages, function, &request,
            ))
        };
        let reader = Reader::new(send, Asked::by(Person::new(Asks::Console)));
        let number = AtomicU32::new(0);
        let apply = |changes: Vec<Change>| {
            let id = number.fetch_add(1, Ordering::SeqCst).to_string();
            reader.apply(Apply::new(id, changes))
        };
        // The settings do not name them.
        let own = reader.page("settings").unwrap().values();
        assert!(
            own.contains_key("everybody.animals") && !own.keys().any(|key| key.contains("keepers"))
        );

        let keepers = reader.read_all("groups", Some("keepers")).unwrap();
        let value = |path: &str| {
            let one = &keepers.values[path];
            (one.value.clone(), one.from.clone())
        };
        assert_eq!(value("animals"), (Some(Data::Int(50)), None));
        assert_eq!(value("memory"), (Some(Data::Int(64)), Some(Origin::Above)));
        assert_eq!(keepers.help.as_deref(), Some("The right zoo.keepers."));

        // Taken from above again, and what needs a restart says so.
        let seen = |path: &str| keepers.values[path].version.clone();
        let change = Change::on("groups", Some("keepers"))
            .unset("animals", seen("animals"))
            .set("memory", 128, seen("memory"));
        let Ok(Outcome::Done {
            done, saved: true, ..
        }) = apply(vec![change])
        else {
            panic!("not done");
        };
        let animals = &done[0].values["animals"];
        assert_eq!(
            (animals.value.clone(), animals.from.clone()),
            (Some(Data::Int(10)), Some(Origin::Above))
        );
        let memory = &done[0].values["memory"];
        assert_eq!(
            (memory.value.clone(), memory.stored.clone()),
            (Some(Data::Int(64)), Some(Data::Int(128)))
        );
        assert_eq!(memory.counts, Some(Counts::Restart));
        assert_eq!(settings.stored().groups.get("keepers").unwrap().memory, 128);
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("# Mine.\nrest.minutes = 7") && !text.contains("animals = 50"),
            "{text}"
        );

        // Another name is a new one with the same values, and the old one goes.
        let keepers = reader.read_all("groups", Some("keepers")).unwrap();
        let wanted = |name: &str| {
            let values = BTreeMap::from([("rest.minutes".to_owned(), Data::Int(7))]);
            vec![
                Change::on("groups", Some(name)).make(values),
                Change::on("groups", Some("keepers")).remove(keepers.version.clone().unwrap()),
            ]
        };
        assert!(apply(wanted("everybody")).is_err());
        assert!(settings.get().groups.get("keepers").is_some());
        apply(wanted("head keepers")).unwrap();
        let now = settings.get();
        assert_eq!(
            now.groups.iter().map(|(name, _)| name).collect::<Vec<_>>(),
            ["head keepers"]
        );
        assert_eq!(now.groups.get("head keepers").unwrap().rest.minutes, 7);
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("[groups.keepers]"), "{text}");
    }
}
