//! Settings that fall back on others as the values of an object, such as those of one world.

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

use soulkit::config::{Entry, Own, Section};
use soulkit_api::panel::Block;
use soulkit_api::{Fields, Form, Unknown, Value, Wrong};
use soulshale_plugin::calls::Data;

use super::Beside;
use super::settings::{block, from_toml, keys, to_toml};
use super::values::title;

/// What some settings say [themselves](Own) while the rest is as in others, as an
/// [object](super::Objects::Object) of a page: each world with settings of its own is one. The page
/// is made of [`blocks`](Self::blocks), and [`beside`](Self::beside) says what comes from above.
pub struct OwnValues<S>(BTreeMap<String, Data>, PhantomData<fn() -> S>);

impl<S> Clone for OwnValues<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone(), PhantomData)
    }
}

impl<S> fmt::Debug for OwnValues<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

impl<S: Section> OwnValues<S> {
    /// These, for a page.
    pub fn new(own: &Own) -> Self {
        let known = keys(&S::default().parts(""));
        let value = |(key, entry): (String, Entry)| {
            let value = from_toml(&entry.shape, own.get(&key)?);
            Some((key, value))
        };
        Self(known.into_iter().filter_map(value).collect(), PhantomData)
    }

    /// The value of a setting it says itself.
    pub(super) fn get(&self, key: &str) -> Option<&Data> {
        self.0.get(key)
    }

    /// These, for a file. Whether they are allowed says [`Own::over`].
    pub fn own(&self) -> Own {
        let known = keys(&S::default().parts(""));
        let value = |(key, entry): (String, Entry)| {
            let value = self.0.get(&key)?;
            // Nothing is no TOML and will be refused.
            let toml = to_toml(&entry.shape, value).unwrap_or_default();
            Some((key, toml))
        };
        known.into_iter().filter_map(value).collect()
    }

    /// A block for each setting but these, all of them optional. `above` is what is said of
    /// whatever they fall back on, such as "the server".
    pub fn blocks(above: &str, without: &[&str]) -> Vec<Block> {
        let mut blocks = Vec::new();
        for part in S::default().parts("") {
            for entry in &part.entries {
                let key = part.key(entry);
                if without.contains(&&*key) {
                    continue;
                }
                let mut block = block(&key, entry).optional().above_title(above);
                if !part.path.is_empty() {
                    // They stand in one list, whatever section they are of.
                    let section = title(&part.path.replace('.', " "));
                    let name = block.get::<String>("title").unwrap_or_default();
                    block = block.title(format!("{section}: {name}"));
                }
                blocks.push(block);
            }
        }
        blocks
    }

    /// What there is to say beside the values: those of `base`, and where the file, which says
    /// `stored`, differs from what is in force, `live`, because somebody has edited it.
    pub fn beside(base: &S, live: &Own, stored: &Own) -> Beside {
        let all = keys(&base.parts("")).into_iter();
        let above = all.map(|(key, entry)| (key, from_toml(&entry.shape, &entry.value)));
        let (now, file) = (Self::new(live).0, Self::new(stored).0);
        let keys = now.keys().chain(file.keys());
        let others = keys.filter(|key| now.get(*key) != file.get(*key));
        Beside {
            live: others
                .map(|key| (key.clone(), now.get(key).cloned()))
                .collect(),
            above: above.collect(),
            ..Beside::default()
        }
    }
}

impl<S: Section> Value for OwnValues<S> {
    fn form() -> Form {
        BTreeMap::<String, Data>::form()
    }

    fn into_data(self) -> Data {
        Data::Fields(self.0)
    }

    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong> {
        let values = Self(BTreeMap::read(data, unknown)?, PhantomData);
        // As the file will have them. What is wrong is refused later, with the reason.
        let tidy = values.own().over(&S::default(), "");
        Ok(tidy.map_or(values, |(_, own)| Self::new(&own)))
    }

    fn size(&self) -> usize {
        self.0.size()
    }
}

impl<S: Section> Fields for OwnValues<S> {}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use soulkit::config::{Choice, Id, List, Switch, Whole};
    use soulkit_api::Refused;
    use soulkit_api::panel::testing::Trial;
    use soulkit_api::panel::{
        Apply, Asked, Change, Counts, Making, Mark, Origin, Outcome, Owner as _, Reader,
    };

    use super::super::{Ask, Found, No, Objects, Panel, Step, Table};
    use super::*;
    use crate::soon::Soon;

    soulkit::settings! {
        /// Food.
        struct Food {
            /// Portions a day.
            portions: u8 = 3 => Whole(1, 9); mark(normal),
            /// What they do not get.
            without: Vec<String> = Vec::new() => List(Id, 9); mark(normal),
        }
    }

    soulkit::settings! {
        /// Settings of the zoo.
        struct Zoo {
            /// Whether it is open.
            open: bool = true => Switch; mark(careful),
            /// The entrance.
            entrance: u8 = 1 => Choice(&[("north", 1), ("south", 2)]); mark(normal),
            /// Its name.
            name: u8 = 1 => Whole(1, 9); mark(normal),
            food: Food,
        }
    }

    const MAIN: &[&str] = &["name"];

    /// Settings of single houses, each in a file.
    struct Houses {
        folder: PathBuf,
        live: Mutex<BTreeMap<String, Own>>,
    }

    impl Houses {
        fn file(&self, name: &str) -> Option<Own> {
            let path = self.folder.join(format!("{name}.toml"));
            Own::load(&Zoo::default(), &path, name, MAIN).1
        }
    }

    impl Objects for Houses {
        type Object = OwnValues<Zoo>;

        fn list(&self, ask: &Ask) -> Found<Self::Object> {
            let names = ["north", "south"];
            ask.find(
                names
                    .into_iter()
                    .filter_map(|name| Some((name.to_owned(), self.get(name)?))),
            )
        }

        fn get(&self, name: &str) -> Option<Self::Object> {
            self.file(name).as_ref().map(OwnValues::new)
        }

        fn beside(&self, name: &str) -> Beside {
            let live = self.live.lock().unwrap().get(name).cloned();
            let file = self.file(name).unwrap_or_default();
            OwnValues::beside(&Zoo::default(), &live.unwrap_or_default(), &file)
        }

        fn name_new(&self, typed: &str, _: &BTreeMap<String, Data>) -> Option<String> {
            Some(typed.to_lowercase())
        }

        fn apply(&self, step: &mut Step<Self::Object>) -> Result<(), No> {
            let mut live = self.live.lock().unwrap();
            step.compare(|name| self.get(name))?;
            for one in step.wanted() {
                if !["north", "south"].contains(&&*one.name) {
                    return Err(step.refuse_whole(one, "there is no such house").into());
                }
                let own = one.after.as_ref().map(OwnValues::own).unwrap_or_default();
                own.over(&Zoo::default(), "")
                    .map_err(|wrong| step.refuse(one, &wrong[0].key, "it is not allowed"))?;
            }
            for one in step.take() {
                let path = self.folder.join(format!("{}.toml", one.name));
                let (from, to) = (one.before.map(|v| v.own()), one.after.map(|v| v.own()));
                let done = Own::change(&path, &Zoo::default(), MAIN, from.as_ref(), to.as_ref());
                let failed =
                    |_| Refused::new(soulkit_api::Reason::NotSaved, "it cannot be written");
                assert_eq!(done.map_err(failed)?, [""; 0]);
                live.insert(one.name, to.unwrap_or_default());
            }
            Ok(())
        }

        fn saving(&self) -> Option<&Soon> {
            None
        }

        fn touches_files(&self) -> bool {
            true
        }
    }

    #[test]
    fn settings_over_others_are_objects_like_any() {
        let folder = soulkit::testing::folder("panel-own");
        let houses = Arc::new(Houses {
            folder: folder.clone(),
            live: Mutex::default(),
        });
        let north = "# Mine.\nentrance = \"south\"\n";
        fs::write(folder.join("north.toml"), north).unwrap();
        houses
            .live
            .lock()
            .unwrap()
            .insert("north".to_owned(), houses.file("north").unwrap());
        let table = Table::new("houses", "Houses", Arc::clone(&houses))
            .object(|| 0, || OwnValues::<Zoo>::blocks("the zoo", MAIN))
            .making(Making::new("north or south"))
            .can_make(Mark::Careful)
            .can_remove("It is as the zoo then.");
        let pages = Panel::new("zoo").table(table).pages();
        let example = BTreeMap::from([(
            "food.without".to_owned(),
            vec!["hay".to_owned()].into_data(),
        )]);
        let tried = Trial::new(&pages).example("houses", "South", example).run();
        assert_eq!((tried.pages, tried.objects), (1, 1));
        assert_eq!(
            fs::read_to_string(folder.join("north.toml")).unwrap(),
            north
        );

        let reader = Reader::new(
            |function, request| Ok(pages.answer(function, &request)),
            Asked::default(),
        );
        let read = || reader.read_all("houses", Some("north")).unwrap().values;
        let seen = read();
        assert_eq!(
            (seen["open"].from.clone(), seen["entrance"].from.clone()),
            (Some(Origin::Above), None)
        );
        // Edited by hand: the page says so, and whoever has seen the old one cannot write over it.
        fs::write(
            folder.join("north.toml"),
            "entrance = \"north\"\nopen = false\n",
        )
        .unwrap();
        let now = read();
        assert_eq!(now["entrance"].value, Some("south".into()));
        assert_eq!(now["entrance"].stored, Some("north".into()));
        assert_eq!(
            (now["open"].value.clone(), now["open"].counts.clone()),
            (Some(true.into()), Some(Counts::Reload))
        );
        let set = |id: &str, version| {
            let change = Change::on("houses", Some("north")).set("entrance", "south", version);
            reader.apply(Apply::new(id, vec![change]))
        };
        assert!(set("1", seen["entrance"].version.clone()).is_err());
        let done = set("2", now["entrance"].version.clone());
        assert!(
            matches!(done, Ok(Outcome::Done { saved: true, .. })),
            "{done:?}"
        );
        let text = fs::read_to_string(folder.join("north.toml")).unwrap();
        assert_eq!(text, "entrance = \"south\"\nopen = false\n");
        let change =
            Change::on("houses", Some("north")).unset("open", read()["open"].version.clone());
        let done = reader.apply(Apply::new("3", vec![change]));
        let Ok(Outcome::Done { done, .. }) = done else {
            panic!("{done:?}")
        };
        assert_eq!(done[0].values["open"].from, Some(Origin::Above));
    }
}
