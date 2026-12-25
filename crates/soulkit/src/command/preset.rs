//! Defaults of arguments that an admin can change in the settings.
//!
//! [`Preset`] stands where [`Or`](super::Or) would, with the name of the setting and its comment.
//! That is the only place: [`Presets`] is the section of the file with all of them, each read by
//! the rule its type of arguments has there.
//!
//! ```
//! use std::sync::Arc;
//!
//! use soulkit::command::kind::Whole;
//! use soulkit::command::preset::{HasPresets, Params, Presets, params_of};
//! use soulkit::command::{App, Command, Commands, Preset};
//! use soulkit::message::Message;
//! use soulkit::{arguments, settings};
//!
//! struct Zoo;
//! impl App for Zoo {
//!     type Own = Arc<Settings>;
//!     type Effect = ();
//! }
//!
//! settings! {
//!     /// Settings of the zoo.
//!     struct Settings {
//!         defaults: Presets<Zoo>,
//!     }
//! }
//!
//! impl HasPresets for Zoo {
//!     fn params() -> Params<Self> {
//!         params_of(COMMANDS)
//!     }
//!     fn presets(own: &Arc<Settings>) -> Presets<Self> {
//!         own.defaults.clone()
//!     }
//! }
//!
//! arguments! {
//!     struct Input for Zoo {
//!         portions: u32 = Preset(Whole(1, 9), "3", "feed-portions", "Portions of a /feed."),
//!     }
//! }
//!
//! const FEED: Command<Zoo> = Command::new(&["feed"], "zoo.feed", |given, _| {
//!     Ok(Message::new("fed").arg(Input::read(given)?.portions).into())
//! })
//! .text("feed")
//! .takes(Input::PARAMS);
//! const COMMANDS: Commands<Zoo> = &[&[&FEED]];
//!
//! # use soulkit::config::Section;
//! let file = Settings::default().text();
//! assert!(file.contains("[defaults]\n# Portions of a /feed.\nfeed-portions = 3\n"));
//! let (_, problems) = Settings::parse("config.toml", "defaults.feed-portions = 10");
//! assert_eq!(problems[0].line, Some(1));
//! ```

use std::borrow::Cow;
use std::fmt::{Debug, Formatter};
use std::marker::PhantomData;
use std::sync::Arc;

use super::App;
use super::args::{Form, Param, Role, Shape, parse};
use super::caller::Caller;
use super::fault::Fault;
use super::kind::{AnyKind, Kind};
use super::line::Token;
use super::spec::{Commands, all};
use crate::config::{Entry, Mark, Marks, Part, Reader, Rule, Section};

/// An argument like [`Or`](super::Or) whose default is a setting: its type, the text that counts
/// when neither the sender nor the admin says something, the name of the setting, and its comment
/// in the file. The name is in small letters with hyphens.
///
/// The type has to be a [`Rule`] for a typed text as well, as [`Whole`](super::kind::Whole),
/// [`Decimal`](super::kind::Decimal), [`Choice`](super::kind::Choice) and
/// [`Word`](super::kind::Word) are.
#[derive(Debug)]
pub struct Preset<K>(pub K, pub &'static str, pub &'static str, pub &'static str);

/// The arguments of several commands.
pub type Params<A> = Vec<&'static [Param<A>]>;

/// The arguments of all commands of a plugin.
pub fn params_of<A: App, R>(commands: Commands<A, R>) -> Params<A> {
    all(commands).map(|command| command.params).collect()
}

/// A plugin with defaults of arguments in its settings. Without it a command with a [`Preset`]
/// does not compile.
pub trait HasPresets: App {
    /// What stands in the file above the section.
    const ABOUT: &'static str = "\
What commands take for an argument that is left out. The help shows the values from here.
";

    /// The arguments of all commands, see [`params_of`].
    fn params() -> Params<Self>;

    /// The defaults in force.
    fn presets(own: &Self::Own) -> Presets<Self>;
}

/// A [`Preset`] whatever its type is.
pub trait AnyPreset: Sync {
    /// The name of the setting.
    fn name(&self) -> &'static str;
    /// What it is for.
    fn about(&self) -> &'static str;
    /// What it is as long as nobody changes it.
    fn shipped(&self) -> &'static str;
    /// How it stands in the file.
    fn rule(&self) -> &dyn Rule<Value = String>;
}

impl<K: Rule<Value = String> + Sync> AnyPreset for Preset<K> {
    fn name(&self) -> &'static str {
        self.2
    }
    fn about(&self) -> &'static str {
        self.3
    }
    fn shipped(&self) -> &'static str {
        self.1
    }
    fn rule(&self) -> &dyn Rule<Value = String> {
        &self.0
    }
}

impl<A: HasPresets, K: Kind<A> + Rule<Value = String>> Shape<A> for Preset<K> {
    fn role(&self) -> Role {
        Role::Default(self.1)
    }

    fn kind(&self) -> Option<&dyn AnyKind<A>> {
        Some(&self.0)
    }

    fn left_out(&self, caller: &dyn Caller<A>) -> Option<Cow<'static, str>> {
        let presets = A::presets(caller.own());
        let text = match presets.changed(self.2) {
            Some(text) => Cow::Owned(text.to_owned()),
            None => Cow::Borrowed(self.1),
        };
        Some(self.0.left_out(text, caller))
    }

    fn preset(&self) -> Option<&dyn AnyPreset> {
        Some(self)
    }

    fn offers_left_out(&self) -> bool {
        true
    }
}

impl<A: HasPresets, K: Kind<A> + Rule<Value = String>> Form<A> for Preset<K> {
    type Out = <K as Kind<A>>::Value;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller<A>,
    ) -> Result<Self::Out, Fault> {
        if let Some(token) = given.next() {
            return parse(&self.0, &token, caller);
        }
        let text = Shape::<A>::left_out(self, caller).unwrap_or_default();
        let read = self.0.parse(&text, caller);
        read.map_err(|fault| Fault::end(fault.what))
    }
}

/// The name of a setting and what it is now.
type Changed = (&'static str, Box<str>);

/// The section of the settings with the defaults of all arguments declared as [`Preset`], in the
/// order of the commands. Holds only those that differ from the shipped ones, so it is cheap to
/// clone.
pub struct Presets<A> {
    changed: Option<Arc<[Changed]>>,
    app: PhantomData<fn() -> A>,
}

impl<A> Presets<A> {
    fn changed(&self, name: &str) -> Option<&str> {
        let mut changed = self.changed.iter().flat_map(|changed| changed.iter());
        changed
            .find(|(changed, _)| *changed == name)
            .map(|(_, text)| &**text)
    }
}

impl<A> Clone for Presets<A> {
    fn clone(&self) -> Self {
        Self {
            changed: self.changed.clone(),
            app: PhantomData,
        }
    }
}

impl<A> Default for Presets<A> {
    fn default() -> Self {
        Self {
            changed: None,
            app: PhantomData,
        }
    }
}

impl<A> PartialEq for Presets<A> {
    fn eq(&self, other: &Self) -> bool {
        self.changed == other.changed
    }
}

impl<A> Debug for Presets<A> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let changed = self.changed.iter().flat_map(|changed| changed.iter());
        f.debug_map()
            .entries(changed.map(|(name, text)| (name, text)))
            .finish()
    }
}

/// Each preset once, also if several commands share their arguments.
fn declared<A: HasPresets>() -> Vec<&'static dyn AnyPreset> {
    let mut found: Vec<&'static dyn AnyPreset> = Vec::new();
    let params = A::params().into_iter().flatten();
    for preset in params.filter_map(|param| param.shape.preset()) {
        if found.iter().all(|other| other.name() != preset.name()) {
            found.push(preset);
        }
    }
    found
}

impl<A: HasPresets> Section for Presets<A> {
    const ABOUT: &'static str = A::ABOUT;

    fn read(&mut self, reader: &mut Reader<'_>, path: &str) {
        let mut changed = Vec::new();
        for preset in declared::<A>() {
            let (name, shipped) = (preset.name(), preset.shipped());
            let mut text = self.changed(name).unwrap_or(shipped).to_owned();
            let key = crate::config::key(path, name);
            preset.rule().take(reader, &key, &mut text);
            if text != shipped {
                changed.push((name, text.into_boxed_str()));
            }
        }
        self.changed = (!changed.is_empty()).then(|| changed.into());
    }

    fn parts(&self, path: &str) -> Vec<Part> {
        let entry = |preset: &dyn AnyPreset| {
            let text = self.changed(preset.name()).unwrap_or(preset.shipped());
            let value = preset.rule().write(&text.to_owned());
            // It can only be what anybody may type.
            Entry::new(preset.name(), preset.about(), value)
                .with_shape(preset.rule().shape())
                .with_marks(Marks::of(Mark::Normal))
        };
        let entries = declared::<A>().into_iter().map(entry).collect();
        vec![Part::new(path, Self::ABOUT, entries)]
    }
}

#[cfg(test)]
mod tests {
    use super::super::Command;
    use super::super::kind::{Choice, Decimal, Whole, Word};
    use super::*;
    use crate::config::Current;
    use crate::message::Message;
    use crate::testing::{
        English, Reference, Somebody, check_commands, check_random_lines, check_settings,
        complete_line, folder, type_line,
    };
    use crate::{arguments, settings};

    struct Zoo;

    impl App for Zoo {
        type Own = Arc<Current<Settings>>;
        type Effect = ();
    }

    impl HasPresets for Zoo {
        fn params() -> Params<Self> {
            params_of(COMMANDS)
        }
        fn presets(own: &Self::Own) -> Presets<Self> {
            own.get().defaults.clone()
        }
    }

    settings! {
        /// Settings of the zoo.
        struct Settings {
            defaults: Presets<Zoo>,
        }
    }

    /// Meters of a walk, for those without a permission at most 20.
    #[derive(Debug)]
    struct Way;

    impl Kind<Zoo> for Way {
        type Value = f64;
        fn parse(&self, text: &str, caller: &dyn Caller<Zoo>) -> Result<f64, Fault> {
            Kind::parse(&Decimal(0.0, 100.0), text, caller)
        }
        fn suggest(&self, _: &dyn Caller<Zoo>, _: &mut super::super::Offers<'_>) {}
        fn explain(&self) -> Message {
            Kind::<Zoo>::explain(&Decimal(0.0, 100.0))
        }
        fn left_out(&self, text: Cow<'static, str>, caller: &dyn Caller<Zoo>) -> Cow<'static, str> {
            let is_far = text.parse().is_ok_and(|way: f64| way > 20.0);
            if is_far && !caller.may("zoo.far") {
                return Cow::Borrowed("20");
            }
            text
        }
    }

    impl Rule for Way {
        type Value = String;
        fn read(&self, value: &crate::config::Value<'_>) -> Result<String, Message> {
            Rule::read(&Decimal(0.0, 100.0), value)
        }
        fn write(&self, text: &String) -> String {
            text.clone()
        }
    }

    const FOOD: Choice<u8> = Choice(&[(&["hay"], 1), (&["fish", "herring"], 2)]);

    arguments! {
        struct Meal for Zoo {
            portions: u32 = Preset(Whole(1, 9), "3", "feed-portions", "Portions of a meal."),
            food: u8 = Preset(FOOD, "hay", "feed-food", "What there is."),
        }
    }

    arguments! {
        struct Walk for Zoo {
            way: f64 = Preset(Way, "10", "walk-way", "Meters of a walk."),
            by: String = Preset(Word, "keeper", "walk-by", "Who goes along."),
        }
    }

    const FEED: Command<Zoo> = Command::new(&["feed"], "zoo.feed", |given, _| {
        let meal = Meal::read(given)?;
        let fed = Message::new("feed.done");
        Ok(fed.arg(meal.portions).arg(u32::from(meal.food)).into())
    })
    .text("feed")
    .takes(Meal::PARAMS);

    const WALK: Command<Zoo> = Command::new(&["walk"], "zoo.walk", |given, _| {
        let walk = Walk::read(given)?;
        Ok(Message::new("walk.done").arg(walk.way).arg(walk.by).into())
    })
    .text("walk")
    .takes(Walk::PARAMS);

    /// With the same arguments, whose settings exist once.
    const RUN: Command<Zoo> = Command::new(&["run"], "zoo.run", |_, _| {
        Ok(Message::new("run.done").into())
    })
    .text("run")
    .takes(Walk::PARAMS);

    const COMMANDS: Commands<Zoo> = &[&[&FEED, &WALK, &RUN]];

    fn zoo(name: &str) -> (Somebody<Zoo>, English, std::path::PathBuf) {
        let folder = folder(name);
        let (settings, problems) = Current::open(folder.join("config.toml"));
        assert_eq!(problems, []);
        let texts = r#"{
            "zoo.feed.help": "Feeds.", "zoo.feed.done": "%s of %s.",
            "zoo.walk.help": "Walks.", "zoo.walk.done": "%s m with %s.",
            "zoo.run.help": "Runs.", "zoo.run.done": "Ran."
        }"#;
        std::fs::write(folder.join("en_us.json"), texts).unwrap();
        let source = r#"("feed.done", "walk.done", "run.done")"#;
        std::fs::write(folder.join("zoo.rs"), source).unwrap();
        let english = English::read("zoo", &folder);
        (Somebody::player(Arc::new(settings)), english, folder)
    }

    #[test]
    fn a_setting_counts_everywhere_after_a_reload() {
        let (anna, english, folder) = zoo("preset-reload");
        let typed = |line: &str| type_line(COMMANDS, line, &anna, &english).lines;
        let file = folder.join("config.toml");
        let text = std::fs::read_to_string(&file).unwrap();
        let section = "[defaults]\n# Portions of a meal.\nfeed-portions = 3\n\
                       # What there is.\nfeed-food = \"hay\"\n\
                       # Meters of a walk.\nwalk-way = 10\n\
                       # Who goes along.\nwalk-by = \"keeper\"\n";
        assert!(text.ends_with(section), "{text}");
        assert_eq!(typed("/feed"), ["3 of 1."]);
        assert_eq!(complete_line(COMMANDS, "/feed ", &anna)[0], "/feed 3");

        let changed = "[defaults]\nfeed-portions = 5\nfeed-food = 'herring'\nwalk-way = 7.5";
        std::fs::write(&file, changed).unwrap();
        assert_eq!(anna.own.reload(), []);
        assert_eq!(typed("/feed"), ["5 of 2."]);
        assert_eq!(typed("/feed 1"), ["1 of 2."]);
        assert_eq!(typed("/walk"), ["7.5 m with keeper."]);
        assert_eq!(complete_line(COMMANDS, "/feed ", &anna)[0], "/feed 5");
        let usage = "/feed [portions=5] [food=fish]";
        assert!(typed("/feed 0")[2].ends_with(usage));
        let help = super::super::help::explain_to(&FEED, &anna);
        assert_eq!(english.text(&help[0]), usage);
        assert_eq!(FEED.usage(), " [portions=3] [food=hay]");
    }

    #[test]
    fn a_wrong_value_names_its_line_and_what_it_must_be() {
        let text = "[defaults]\nfeed-portions = 10\nfeed-food = \"meat\"\nwalk-way = \"far\"\n\
                    feed = 1";
        let (settings, problems) = Settings::parse("config.toml", text);
        assert_eq!(settings, Settings::default());
        let shown: Vec<_> = problems.iter().map(|p| (p.line, p.key.as_str())).collect();
        assert_eq!(
            shown,
            [
                (Some(2), "defaults.feed-portions"),
                (Some(3), "defaults.feed-food"),
                (Some(4), "defaults.walk-way"),
                (Some(5), "defaults.feed"),
            ]
        );
        assert_eq!(
            English::default().text(&problems[0].what),
            "Must be a whole number from 1 to 9."
        );
    }

    #[test]
    fn a_type_can_cut_a_default_for_a_sender() {
        let (anna, english, _) = zoo("preset-cut");
        let more = |settings: &mut Settings| {
            *settings = Settings::parse("", "defaults.walk-way = 50").0;
        };
        assert_eq!(anna.own.change(more), []);
        let typed = |who: &Somebody<Zoo>, line| type_line(COMMANDS, line, who, &english).lines;
        assert_eq!(typed(&anna, "/walk"), ["50 m with keeper."]);
        let anna = anna.without("zoo.far");
        assert_eq!(typed(&anna, "/walk"), ["20 m with keeper."]);
        assert_eq!(typed(&anna, "/walk 60"), ["60 m with keeper."]);
        assert!(typed(&anna, "/walk x x x")[2].contains("[way=20]"));
    }

    #[test]
    fn descriptions_settings_and_reference_are_complete() {
        let (anna, english, folder) = zoo("preset-checks");
        check_commands(COMMANDS, &anna, &english, &folder);
        check_random_lines(COMMANDS, &anna, &["feed", "fish"]);
        check_settings::<Settings>();
        let mut page = Reference::new("Zoo", "", &english);
        page.commands(COMMANDS.concat());
        let line =
            "- `portions` – a whole number from 1 to 9, default in the setting `feed-portions`\n";
        assert!(
            format!("{page:?}").contains(&line.replace('\n', "\\n")),
            "{page:?}"
        );
    }
}
