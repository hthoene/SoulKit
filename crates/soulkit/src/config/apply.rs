//! Changing single settings by their keys, for a program that knows the settings only as they
//! describe themselves.

use std::collections::BTreeMap;
use std::fmt::{self, Display};
use std::fs;
use std::io::ErrorKind;
use std::sync::PoisonError;

use toml::de::DeValue;

use super::Section;
use super::current::{Current, change_text};
use super::rule::bare_or_quoted;
use super::section::{Entry, Part, is_within};
use crate::files::Problem;
use crate::message::Message;

/// A setting as it is just now.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Setting {
    /// Its whole key.
    pub key: String,
    /// As it is in force; `None` if it is not there, such as in a section somebody has only
    /// written into the file.
    pub live: Option<Entry>,
    /// As the file has it. That is what a change replaces. The same as `live` if the file is wrong
    /// there.
    pub stored: Option<Entry>,
}

impl Setting {
    /// Whether the file says what is in force.
    pub fn is_same(&self) -> bool {
        let value = |entry: &Option<Entry>| entry.as_ref().map(|entry| entry.value.clone());
        value(&self.live) == value(&self.stored)
    }

    /// What it is about, whatever its value.
    pub fn entry(&self) -> Option<&Entry> {
        self.live.as_ref().or(self.stored.as_ref())
    }
}

/// What [`Current::apply`] has changed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Applied {
    /// The settings that were named, as they were.
    pub before: Vec<Setting>,
    /// The same as they are now.
    pub after: Vec<Setting>,
    /// The keys an unusual file has no place for. They hold until the next start.
    pub unsaved: Vec<String>,
}

/// Why [`Current::apply`] has changed nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotApplied<E> {
    /// There is no setting with this key.
    Unknown(String),
    /// The check that was handed in is against it.
    Refused(E),
    /// These values are not allowed. Each problem has the key.
    Wrong(Vec<Problem>),
    /// The file is no TOML, cannot be read or cannot be written.
    File(Vec<Problem>),
}

impl<E: Display> Display for NotApplied<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(key) => write!(f, "there is no setting {key}"),
            Self::Refused(why) => why.fmt(f),
            Self::Wrong(problems) | Self::File(problems) => {
                let keys: Vec<_> = problems.iter().map(|problem| &*problem.key).collect();
                write!(f, "it does not go: {}", keys.join(", "))
            }
        }
    }
}

/// What the file says at the moment, and what of that can be used.
struct Stored<S> {
    /// `None`: there is no file.
    text: Option<String>,
    settings: S,
    problems: Vec<Problem>,
}

impl<S: Section> Current<S> {
    /// All settings as they are in force and in the file, in the order of the file, and what is
    /// wrong with it. An error if the file is no TOML or cannot be read. Changes nothing. Touches
    /// files.
    pub fn settings(&self) -> Result<(Vec<Setting>, Vec<Problem>), Vec<Problem>> {
        let _file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        let stored = self.read_stored()?;
        Ok((
            self.beside(&stored.settings, &stored.problems),
            stored.problems,
        ))
    }

    /// The same without looking into the file: what stands there is what was last read from it or
    /// written into it. Touches no files.
    pub fn settings_in_memory(&self) -> Vec<Setting> {
        self.beside(&self.stored(), &[])
    }

    /// Changes settings by their keys, all of them or none, in the file as [`change`](super::change)
    /// does and in force. The values are TOML.
    ///
    /// `check` sees the settings that are named as they are, with nobody able to change them until
    /// this is over, and may refuse. So whoever has read a value before can find out whether it is
    /// still the same, also if somebody has edited the file meanwhile. What somebody has written there
    /// about other settings stays and comes into force when the file is read again. Touches files.
    ///
    /// ```
    /// # let folder = soulkit::testing::folder("current-apply-example");
    /// use soulkit::config::{Current, NotApplied, Switch, Whole};
    ///
    /// soulkit::settings! {
    ///     /// Settings of the zoo.
    ///     struct Zoo {
    ///         /// Whether it is open.
    ///         open: bool = true => Switch,
    ///         /// Animals at once.
    ///         animals: u32 = 10 => Whole(1, 100),
    ///     }
    /// }
    ///
    /// let (settings, _) = Current::<Zoo>::open(folder.join("config.toml"));
    /// let set = |animals: &str| [
    ///     ("open".to_owned(), "false".to_owned()),
    ///     ("animals".to_owned(), animals.to_owned()),
    /// ];
    /// // One wrong value among right ones: nothing changes.
    /// let wrong = settings.apply(&set("1000"), |_| Ok::<_, ()>(()));
    /// assert!(matches!(wrong, Err(NotApplied::Wrong(why)) if why[0].key == "animals"));
    /// assert!(settings.get().open);
    ///
    /// let done = settings.apply(&set("20"), |now| {
    ///     let animals = now[1].live.as_ref().map(|entry| entry.value.as_str());
    ///     if animals == Some("10") { Ok(()) } else { Err("somebody else was here") }
    /// });
    /// assert!(done.is_ok() && !settings.get().open && settings.get().animals == 20);
    /// ```
    pub fn apply<E>(
        &self,
        wanted: &[(String, String)],
        check: impl FnOnce(&[Setting]) -> Result<(), E>,
    ) -> Result<Applied, NotApplied<E>> {
        self.apply_or_try(wanted, check, false)
    }

    /// Says what [`apply`](Self::apply) would, and changes nothing. `after` is as `before` then.
    pub fn try_apply<E>(
        &self,
        wanted: &[(String, String)],
        check: impl FnOnce(&[Setting]) -> Result<(), E>,
    ) -> Result<Applied, NotApplied<E>> {
        self.apply_or_try(wanted, check, true)
    }

    /// The settings with these values, which [`apply`](Self::apply) would write. `None` if they are
    /// not allowed. Changes nothing, and touches no files.
    pub fn preview(&self, wanted: &[(String, String)]) -> Option<S> {
        with(&*self.stored(), &self.name(), wanted).ok()
    }

    /// Changes settings all or none, in the file as [`change`](super::change) does and in force, for
    /// whoever has to look at them first with nobody able to change them until this is over.
    ///
    /// `plan` gets the settings as the file has them just now, also if somebody has edited it since it
    /// was last read, and may refuse. It answers what is to be done, which is done twice: to what the
    /// file has, and to what is in force. So an edit by hand of something else stays, and counts once
    /// the file is read again. With `is_dry` everything is only tried. Answers the keys an unusual
    /// file has no place for, which hold until the next start. Touches files.
    ///
    /// ```
    /// # let folder = soulkit::testing::folder("current-plan-example");
    /// use soulkit::config::{Current, Named, NotApplied, Whole};
    ///
    /// soulkit::settings! {
    ///     /// What a group may do.
    ///     struct Group {
    ///         /// Animals at once.
    ///         animals: u32 = 10 => Whole(1, 100),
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
    /// let (settings, _) = Current::<Zoo>::open(folder.join("config.toml"));
    /// let unsaved = settings.plan(false, |zoo| {
    ///     if zoo.groups.get("keepers").is_some() {
    ///         return Err("there is one already");
    ///     }
    ///     Ok(|zoo: &mut Zoo| {
    ///         zoo.groups.change("keepers", |_| {});
    ///         zoo.groups.set("keepers", "animals", "50")
    ///     })
    /// });
    /// assert_eq!(unsaved, Ok(vec![]));
    /// assert_eq!(settings.get().groups.get("keepers").map(|group| group.animals), Some(50));
    /// ```
    pub fn plan<E, D>(
        &self,
        is_dry: bool,
        plan: impl FnOnce(&S) -> Result<D, E>,
    ) -> Result<Vec<String>, NotApplied<E>>
    where
        D: Fn(&mut S) -> Result<(), Vec<Problem>>,
    {
        let _file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        let file = self.read_stored().map_err(NotApplied::File)?;
        let make = plan(&file.settings).map_err(NotApplied::Refused)?;
        let (_, unsaved) = self.make(&file, is_dry, make)?;
        Ok(unsaved)
    }

    /// Does it to what the file has and to what is in force, and answers what the file has then.
    /// With the lock of the file.
    fn make<E>(
        &self,
        file: &Stored<S>,
        is_dry: bool,
        make: impl Fn(&mut S) -> Result<(), Vec<Problem>>,
    ) -> Result<(S, Vec<String>), NotApplied<E>> {
        let name = self.name();
        let made = |settings: &S| {
            let mut settings = settings.clone();
            make(&mut settings)?;
            as_written(&settings, &name)
        };
        let in_file = made(&file.settings).map_err(NotApplied::Wrong)?;
        let live = made(&self.stored()).map_err(NotApplied::Wrong)?;
        if is_dry {
            return Ok((in_file, Vec::new()));
        }
        let failed = |error| NotApplied::File(vec![Problem::failed(self.name(), &error)]);
        let old = file.text.as_deref();
        let unsaved = change_text(&self.path, old, &file.settings, &in_file).map_err(failed)?;
        self.set(live);
        Ok((in_file, unsaved))
    }

    fn apply_or_try<E>(
        &self,
        wanted: &[(String, String)],
        check: impl FnOnce(&[Setting]) -> Result<(), E>,
        is_dry: bool,
    ) -> Result<Applied, NotApplied<E>> {
        let _file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        let file = self.read_stored().map_err(NotApplied::File)?;
        let before = self.named(wanted, &file)?;
        check(&before).map_err(NotApplied::Refused)?;
        let name = self.name();
        let (settings, unsaved) = self.make(&file, is_dry, |settings| {
            *settings = with(settings, &name, wanted)?;
            Ok(())
        })?;
        if is_dry {
            return Ok(Applied {
                after: before.clone(),
                before,
                unsaved,
            });
        }
        let now = Stored {
            text: None,
            settings,
            problems: file.problems,
        };
        let after = self.named(wanted, &now)?;
        Ok(Applied {
            before,
            after,
            unsaved,
        })
    }

    fn read_stored(&self) -> Result<Stored<S>, Vec<Problem>> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(vec![Problem::failed(self.name(), &error)]),
        };
        let (settings, mut problems) = S::parse(&self.name(), text.as_deref().unwrap_or_default());
        problems.retain(|problem| !problem.is_notice());
        // The whole file, since it is no TOML.
        if problems.iter().any(|problem| problem.key.is_empty()) {
            return Err(problems);
        }
        Ok(Stored {
            text,
            settings,
            problems,
        })
    }

    /// The settings in force beside those of the file.
    fn beside(&self, file: &S, problems: &[Problem]) -> Vec<Setting> {
        let mut stored: BTreeMap<_, _> = entries(file).into_iter().collect();
        let mut all = Vec::new();
        for (key, live) in entries(&*self.get()) {
            let own = stored.remove(&key);
            let mut problems = problems.iter();
            let is_wrong = problems.any(|problem| is_within(&problem.key, &key));
            let stored = if is_wrong { Some(live.clone()) } else { own };
            let live = Some(live);
            all.push(Setting { key, live, stored });
        }
        all.extend(stored.into_iter().map(|(key, stored)| Setting {
            key,
            live: None,
            stored: Some(stored),
        }));
        all
    }

    /// The settings with these keys.
    fn named<E>(
        &self,
        wanted: &[(String, String)],
        file: &Stored<S>,
    ) -> Result<Vec<Setting>, NotApplied<E>> {
        let all = self.beside(&file.settings, &file.problems).into_iter();
        let all: BTreeMap<_, _> = all.map(|one| (one.key.clone(), one)).collect();
        let one = |(key, _): &(String, String)| {
            let found = all.get(key).cloned();
            found.ok_or_else(|| NotApplied::Unknown(key.clone()))
        };
        wanted.iter().map(one).collect()
    }
}

/// All settings with their whole keys.
pub(super) fn entries<S: Section>(settings: &S) -> Vec<(String, Entry)> {
    let of = |part: Part| {
        let keys: Vec<_> = part.entries.iter().map(|entry| part.key(entry)).collect();
        keys.into_iter().zip(part.entries)
    };
    settings.parts("").into_iter().flat_map(of).collect()
}

/// The settings with other values, or what is wrong with these.
pub(super) fn with<S: Section>(
    base: &S,
    name: &str,
    wanted: &[(String, String)],
) -> Result<S, Vec<Problem>> {
    let wrong = |key: &str, what: Message| {
        let mut problem = Problem::of(name, what);
        key.clone_into(&mut problem.key);
        vec![problem]
    };
    let mut text = String::new();
    let parts = base.parts("");
    for (index, (key, value)) in wanted.iter().enumerate() {
        if wanted.iter().take(index).any(|(other, _)| other == key) {
            return Err(wrong(key, Message::new("common.config.twice")));
        }
        let mut places = parts.iter().flat_map(|part| {
            let entries = part.entries.iter();
            entries.map(move |entry| (part, entry))
        });
        // It is in the file alone, in a section that is not in force yet.
        let Some((part, entry)) = places.find(|(part, entry)| part.key(entry) == *key) else {
            return Err(wrong(key, Message::new("common.config.not-loaded")));
        };
        // Not more than one value, or it could say something about other settings.
        if let Err(error) = DeValue::parse(value) {
            let what = if entry.marks.is_secret {
                Message::new("common.config.not-secret")
            } else {
                Message::new("common.config.syntax").arg(error.message())
            };
            return Err(wrong(key, what));
        }
        if !part.header.is_empty() {
            text.push_str(&part.header);
            text.push('.');
        }
        text.push_str(&bare_or_quoted(&entry.name));
        text.push_str(" = ");
        text.push_str(value);
        text.push('\n');
    }
    let settings = right(S::read_over(base, name, &text))?;
    as_written(&settings, name)
}

/// The settings as a file will say them, so that sections with free names take over what has
/// changed in the one they fall back on.
fn as_written<S: Section>(settings: &S, name: &str) -> Result<S, Vec<Problem>> {
    right(S::parse(name, &settings.text()))
}

/// Settings that were read, unless something is wrong with them.
fn right<S>((settings, mut problems): (S, Vec<Problem>)) -> Result<S, Vec<Problem>> {
    problems.retain(|problem| !problem.is_notice());
    for problem in &mut problems {
        problem.line = None;
    }
    if problems.is_empty() {
        Ok(settings)
    } else {
        Err(problems)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Named, Switch, Table, Text, Whole};
    use super::*;
    use crate::settings;
    use crate::testing::folder;

    settings! {
        /// What holds in a cage.
        struct Cage {
            /// How warm it is.
            warmth: u8 = 20 => Whole(0, 40),
        }
    }

    settings! {
        /// Settings of the zoo.
        struct Zoo {
            /// Whether it is open.
            open: bool = true => Switch,
            /// Memory for names.
            memory: u32 = 64 => Whole(1, 1024); restart,
            /// Of the back door.
            password: String = String::new() => Text; secret,
            /// How many of each kind.
            kinds: BTreeMap<String, u8> = BTreeMap::new() => Table(Whole(0, 9), 3),
            cage: Cage,
            /// Cages that differ.
            cages: Named<Cage> => cage,
        }
    }

    fn set(wanted: &[(&str, &str)]) -> Vec<(String, String)> {
        let own = |&(key, value): &(&str, &str)| (key.to_owned(), value.to_owned());
        wanted.iter().map(own).collect()
    }

    fn apply(zoo: &Current<Zoo>, wanted: &[(&str, &str)]) -> Result<Applied, NotApplied<()>> {
        zoo.apply(&set(wanted), |_| Ok(()))
    }

    fn value(entry: Option<&Entry>) -> &str {
        entry.map_or("-", |entry| &*entry.value)
    }

    #[test]
    fn settings_change_by_their_keys_and_the_rest_of_the_file_stays() {
        let path = folder("apply").join("config.toml");
        let text = "open = true # always\nkinds = { a = 1 }\n[cages.\"a b\"]\nwarmth = 30\n";
        fs::write(&path, text).unwrap();
        let (zoo, _) = Current::<Zoo>::open(path.clone());
        let done = apply(
            &zoo,
            &[
                ("open", "false"),
                ("cages.a b.warmth", "31"),
                ("memory", "128"),
                ("password", "\"meow\""),
            ],
        );
        let done = done.unwrap();
        assert_eq!(done.unsaved, Vec::<String>::new());
        assert_eq!(value(done.before[1].live.as_ref()), "30");
        assert_eq!(value(done.after[1].stored.as_ref()), "31");
        // It counts only after the next start.
        assert!(done.after[0].is_same() && !done.after[2].is_same());
        assert!(!format!("{done:?}").contains("meow"));
        let now = zoo.get();
        assert_eq!((now.open, now.memory), (false, 64));
        assert_eq!(now.cages.get("a b").unwrap().warmth, 31);
        let new = fs::read_to_string(&path).unwrap();
        assert!(new.contains("open = false # always\n") && new.contains("memory = 128"));
        assert!(new.contains("kinds = { a = 1 }"));

        // A section that does not say it follows the one it falls back on.
        apply(&zoo, &[("cage.warmth", "5"), ("kinds", "{ b = 2 }")]).unwrap();
        assert_eq!(zoo.get().cages.base().warmth, 5);
        assert_eq!(zoo.get().kinds, BTreeMap::from([("b".to_owned(), 2)]));
    }

    #[test]
    fn an_edit_by_hand_is_seen_and_the_others_stay_for_the_next_reload() {
        let path = folder("apply-by-hand").join("config.toml");
        let (zoo, _) = Current::<Zoo>::open(path.clone());
        let text = fs::read_to_string(&path).unwrap();
        let text = text.replace("open = true", "open = false");
        fs::write(&path, text.replace("warmth = 20", "warmth = 25")).unwrap();
        let (all, _) = zoo.settings().unwrap();
        let differ: Vec<_> = all.iter().filter(|one| !one.is_same()).collect();
        assert_eq!(differ.len(), 2);
        assert!(zoo.settings_in_memory().iter().all(Setting::is_same));

        let wanted = set(&[("cage.warmth", "20")]);
        let refused = zoo.apply(&wanted, |now| {
            Err::<(), _>(value(now[0].stored.as_ref()).to_owned())
        });
        assert_eq!(refused, Err(NotApplied::Refused("25".to_owned())));
        // As it is in force, but not as the file has it.
        apply(&zoo, &[("cage.warmth", "20")]).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("warmth = 20") && text.contains("open = false"));
        assert!(zoo.get().open);
        assert_eq!(zoo.reload(), []);
        assert!(!zoo.get().open);
    }

    #[test]
    fn what_does_not_go_changes_nothing() {
        let path = folder("apply-wrong").join("config.toml");
        let (zoo, _) = Current::<Zoo>::open(path.clone());
        let before = fs::read_to_string(&path).unwrap();
        let wrong = |wanted: &[(&str, &str)]| match apply(&zoo, wanted).unwrap_err() {
            NotApplied::Wrong(problems) => problems[0].key.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(wrong(&[("open", "false"), ("memory", "0")]), "memory");
        assert_eq!(wrong(&[("open", "false\nmemory = 5")]), "open");
        assert_eq!(wrong(&[("open", "false"), ("open", "true")]), "open");
        let unknown = apply(&zoo, &[("open", "false"), ("opens", "1")]);
        assert_eq!(unknown, Err(NotApplied::Unknown("opens".to_owned())));
        let tried = zoo.try_apply(&set(&[("open", "false")]), |_| Ok::<_, ()>(()));
        assert!(tried.is_ok());
        assert!(zoo.get().open && fs::read_to_string(&path).unwrap() == before);

        fs::write(&path, "open = ").unwrap();
        assert!(matches!(
            apply(&zoo, &[("open", "false")]),
            Err(NotApplied::File(_))
        ));
        assert!(zoo.get().open && fs::read_to_string(&path).unwrap() == "open = ");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_disk_changes_nothing() {
        let folder = folder("apply-full");
        let path = folder.join("config.toml");
        let (zoo, _) = Current::<Zoo>::open(path.clone());
        std::os::unix::fs::symlink("/dev/full", folder.join("config.toml.part")).unwrap();
        let full = apply(&zoo, &[("open", "false")]);
        assert!(matches!(full, Err(NotApplied::File(_))), "{full:?}");
        assert!(zoo.get().open);
        assert!(fs::read_to_string(&path).unwrap().contains("open = true"));
    }
}
