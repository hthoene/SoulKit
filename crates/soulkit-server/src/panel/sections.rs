//! A page with settings under names an admin chooses.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use soulkit::config::{Current, Named, NotApplied, Own, Section};
use soulkit::files::Problem;
use soulkit::message::Message;
use soulkit_api::panel::At;
use soulkit_api::{Reason, Refused};

use super::find::{Ask, Found};
use super::speech::{no, told};
use super::step::{Ready, Step};
use super::table::{Beside, Objects, Table};
use super::values::{Wrongs, not_allowed, unwritten};
use super::{No, OwnValues};
use crate::soon::Soon;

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
///     .page("groups", "Groups", "everybody")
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
        Self {
            current: Arc::clone(current),
            get,
            get_mut,
            rule: Box::new(|_| Ok(())),
            help: None,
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

    /// The page, with this name for ever, and this title for people. `above` is what is said of
    /// whatever the sections fall back on, such as "everybody".
    pub fn page(self, id: &str, title: &str, above: &str) -> Table<Self> {
        let above = above.to_owned();
        let table = Table::new(id, title, Arc::new(self)).info(|info| info.settings = true);
        table.object(|| 0, move || OwnValues::<T>::blocks(&above, &[]))
    }

    fn own(&self, all: &S, name: &str) -> Option<Own> {
        (self.get)(all).own(name)
    }

    /// Something of the file as it is now.
    fn in_file<R>(&self, look: impl Fn(&S) -> R) -> R {
        let mut found = None;
        let _ = self.current.plan(true, |file| {
            found = Some(look(file));
            Err::<fn(&mut S) -> _, _>(())
        });
        // A file nobody can read holds nothing new.
        found.unwrap_or_else(|| look(&self.current.stored()))
    }

    /// What is to be done.
    fn edits(&self, step: &Step<OwnValues<T>>) -> Result<Vec<Edit>, Refused> {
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
            let before = one.before.as_ref().map(OwnValues::own).unwrap_or_default();
            let after = after.own();
            let gone = before.iter().filter(|(key, _)| after.get(key).is_none());
            edits.extend(gone.map(|(key, _)| Edit::Unset(name.clone(), key.to_owned())));
            let new = after
                .iter()
                .filter(|(key, value)| before.get(key) != Some(*value));
            let set = |(key, value): (&str, &str)| {
                Edit::Set(name.clone(), key.to_owned(), value.to_owned())
            };
            edits.extend(new.map(set));
        }
        Ok(edits)
    }

    /// The refusal for whoever has asked. The keys of problems with a value count from the section.
    fn refused(
        step: &Step<OwnValues<T>>,
        wanted: &[Ready<OwnValues<T>>],
        why: NotApplied<Refused>,
    ) -> Refused {
        match why {
            NotApplied::Refused(refused) => refused,
            NotApplied::File(problems) => unwritten(&problems),
            NotApplied::Wrong(problems) => {
                let mut wrongs = Wrongs::default();
                for problem in &problems {
                    let has = |one: &&Ready<OwnValues<T>>| {
                        one.after
                            .as_ref()
                            .is_some_and(|after| after.get(&problem.key).is_some())
                    };
                    let text = told(&problem.what);
                    let one = wanted.iter().find(has).or_else(|| wanted.first());
                    let places = one.map(|one| step.refuse(one, &problem.key, text).places());
                    places
                        .into_iter()
                        .flatten()
                        .for_each(|at: At| wrongs.invalid(at));
                }
                wrongs.end().err().unwrap_or_else(not_allowed)
            }
            _ => no(
                Reason::NotSaved,
                &Message::new("common.panel.settings-fixed"),
            ),
        }
    }
}

impl<S: Section, T: Section> Objects for Sections<S, T> {
    type Object = OwnValues<T>;

    fn list(&self, ask: &Ask) -> Found<Self::Object> {
        let named = self.in_file(|file| (self.get)(file).clone());
        let above = OwnValues::beside(named.base(), &Own::default(), &Own::default()).above;
        let own = |(name, _): (&str, &T)| {
            let own = OwnValues::<T>::new(&named.own(name)?);
            Some((name.to_owned(), own))
        };
        // Sorted and filtered by what holds, wherever that comes from.
        let value =
            |own: &OwnValues<T>, path: &str| own.get(path).or_else(|| above.get(path)).cloned();
        ask.find_by(named.iter().filter_map(own), value)
    }

    fn get(&self, name: &str) -> Option<Self::Object> {
        let own = self.in_file(|file| self.own(file, name));
        own.as_ref().map(OwnValues::new)
    }

    fn beside(&self, name: &str) -> Beside {
        let live = self.current.get();
        let own = self.own(&live, name).unwrap_or_default();
        let file = self.in_file(|file| self.own(file, name));
        OwnValues::beside((self.get)(&live).base(), &own, &file.unwrap_or_default())
    }

    fn touches_files(&self) -> bool {
        true
    }

    fn apply(&self, step: &mut Step<OwnValues<T>>) -> Result<(), No> {
        let mut wanted = Vec::new();
        let done = self.current.plan(step.is_dry(), |file| {
            let all = (self.get)(file);
            step.compare(|name| all.own(name).as_ref().map(OwnValues::new))?;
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
            let text = told(&Message::new("common.panel.no-place").arg(unsaved.join(", ")));
            let names = wanted.into_iter().map(|one| (one.name, text.clone()));
            let mut all = self.unsaved.lock().unwrap_or_else(PoisonError::into_inner);
            all.extend(names);
        }
        // The file has it already.
        drop(step.take());
        step.shared().then();
        Ok(())
    }

    fn saving(&self) -> Option<&Soon> {
        None
    }

    fn unsaved(&self, name: &str) -> Option<String> {
        let mut all = self.unsaved.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(name)
    }

    fn help(&self, name: &str, _: &Self::Object) -> Option<String> {
        self.help.as_ref().map(|help| help(name))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    use soulkit::config::{Text, Whole};
    use soulkit_api::panel::testing::Trial;
    use soulkit_api::panel::{
        Apply, Asked, Asks, Change, Counts, Mark, Noun, Origin, Outcome, Person, Reader,
    };

    use soulshale_plugin::calls::Data;

    use super::super::{Panel, Settings};
    use super::*;

    soulkit::settings! {
        /// What a group may do.
        struct Group {
            /// Animals at once.
            animals: i64 = 10 => Whole(-1, 100); none(-1) mark(careful),
            /// Memory for them.
            memory: u32 = 64 => Whole(1, 1024); restart unit "MB" mark(careful),
            /// Opens the door of the group.
            code: String = "sesame".to_owned() => Text; secret restart,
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
            .page("groups", "Groups", "everybody")
            .noun(Noun::new("group", "groups"), "No group differs.")
            .can_make(Mark::Careful)
            .can_remove("The group has the settings of everybody then.");
        let pages = Panel::new("zoo")
            .settings(Settings::new("settings", "Settings", &settings).group(
                "people",
                "People",
                [("everybody", "Everybody else")],
            ))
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
        let page = reader.page("settings").unwrap();
        let sections = page.blocks[0].blocks();
        let titles = sections
            .iter()
            .map(|block| block.get::<String>("title").unwrap());
        assert_eq!(titles.collect::<Vec<_>>(), ["Everybody else", "Rest"]);
        let own = page.values();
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
            .set("memory", 128, seen("memory"))
            .set("code", "open-sesame", seen("code"));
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
        // A secret says the same without telling what the file has.
        let before = &keepers.values["code"];
        assert_eq!((&before.counts, before.set_stored), (&None, None));
        let code = &done[0].values["code"];
        assert_eq!(
            (&code.value, &code.stored, code.set, code.set_stored),
            (&None, &None, Some(true), Some(true))
        );
        assert_eq!(code.counts, Some(Counts::Restart));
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
