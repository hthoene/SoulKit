//! Descriptions of commands. Registration, permissions, usage and help are derived from them.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::{Debug, Formatter, Write as _};
use std::marker::PhantomData;

use super::App;
use super::args::{Flag, Optional, Param, Role};
use super::caller::Caller;
use super::kind::Whole;
use super::run::{Outcome, Run};
use crate::message::Message;

/// Every command of a plugin, in areas: `&[region::COMMANDS, general::COMMANDS]`.
pub type Commands<A, R = Run<A>> = &'static [&'static [&'static Command<A, R>]];

/// The commands of all areas, one after the other.
pub fn all<A: App, R>(
    commands: Commands<A, R>,
) -> impl Iterator<Item = &'static Command<A, R>> + Clone {
    commands.iter().flat_map(|area| area.iter().copied())
}

/// Commands that share a first word: `/group command`.
///
/// Its fields are there to be read; [`Group::new`] and what follows it make one.
#[non_exhaustive]
pub struct Group<A: App> {
    /// The first word and its aliases, without the slash the player types.
    pub names: &'static [&'static str],
    /// Aliases that can be switched off.
    pub familiar: &'static [&'static str],
    /// The name of the command that runs when nothing stands behind the first word; `None` lists
    /// all commands.
    pub alone: Option<&'static str>,
    app: PhantomData<fn() -> A>,
}

impl<A: App> Group<A> {
    /// A group with its first word and aliases for it, without the slash the player types.
    pub const fn new(names: &'static [&'static str]) -> Self {
        Self {
            names,
            familiar: &[],
            alone: None,
            app: PhantomData,
        }
    }

    /// Aliases that can be switched off.
    #[must_use]
    pub const fn familiar(mut self, names: &'static [&'static str]) -> Self {
        self.familiar = names;
        self
    }

    /// Runs one of its commands when only the first word is typed, such as a help with chapters
    /// where the list of all commands would be too long.
    #[must_use]
    pub const fn alone(mut self, command: &'static str) -> Self {
        self.alone = Some(command);
        self
    }

    /// The first word as typed: `/group`.
    pub fn typed(&self) -> String {
        format!("/{}", self.names.first().copied().unwrap_or_default())
    }

    /// Whether a word is the group's name or an alias, with or without slashes.
    pub fn is_called(&self, name: &str) -> bool {
        let name = name.trim_start_matches('/');
        self.names.contains(&name) || self.familiar.contains(&name)
    }
}

/// Groups are told apart by their names, since a constant has no place of its own in memory.
impl<A: App> PartialEq for Group<A> {
    fn eq(&self, other: &Self) -> bool {
        self.names == other.names
    }
}

impl<A: App> Eq for Group<A> {}

impl<A: App> Debug for Group<A> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Group").field(&self.names).finish()
    }
}

/// The number of a question.
const NUMBER: Optional<Whole<u16>> = Optional(Whole(100, 999));

/// A command of the plugin `A`; `R` is what it runs.
///
/// Its fields are there to be read; [`Command::new`] and what follows it make one, so that a
/// field more changes no command.
#[non_exhaustive]
pub struct Command<A: App, R: 'static = Run<A>> {
    /// The group it belongs to; `None` for a command of its own.
    pub group: Option<&'static Group<A>>,
    /// Name and aliases, without the slash the player types: one word each, in a group also
    /// several, `set home`. One command of a group may have none: it gets each line that begins
    /// with no name of the others, `/group <line>`, for names that only the running server knows.
    /// Nothing can stand in [front](super::Before) of the others then.
    pub names: &'static [&'static str],
    /// Names of its own, outside of the group, that can be switched off.
    pub familiar: &'static [&'static str],
    /// The permission it needs. Operators have it by default.
    pub permission: &'static str,
    /// Whether everybody has the permission by default, see [`Command::for_everybody`].
    pub everybody: bool,
    /// Whether the command itself asks for the permission.
    pub asks_itself: bool,
    /// Who can use it.
    pub sender: SenderKind,
    /// The beginning of its text keys: `<text>.help`, and `<text>.flag-a` or
    /// `<text>.flag-word` for each flag.
    pub text: &'static str,
    /// Its arguments, declared with [`arguments!`](crate::arguments).
    pub params: &'static [Param<A>],
    /// What it runs.
    pub run: R,
    /// Whether it agrees to a question, see [`Command::confirm`].
    pub confirms: bool,
}

impl<A: App, R> Debug for Command<A, R> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Command")
            .field("group", &self.group)
            .field("names", &self.names)
            .field("permission", &self.permission)
            .finish_non_exhaustive()
    }
}

/// Who can use a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SenderKind {
    /// Everybody.
    Any,
    /// Only players in the game.
    Player,
}

impl<A: App> Command<A> {
    /// A command of its own for everybody, without arguments: names, permission and what it does.
    pub const fn new(
        names: &'static [&'static str],
        permission: &'static str,
        run: Run<A>,
    ) -> Self {
        Self::with(names, permission, run)
    }

    /// The command that agrees to a question another command has asked, see
    /// [`confirm`](super::confirm). A plugin has one, or one in each group.
    pub const fn confirm(names: &'static [&'static str], permission: &'static str) -> Self {
        let mut confirm = Self::with(names, permission, |_, _| Ok(Outcome::Confirm(None)));
        confirm.confirms = true;
        confirm
    }

    /// The same for a plugin with questions that are [numbered](super::confirm::Question::numbered):
    /// `/zoo confirm [number]`. It agrees to those without a number as well.
    pub const fn confirm_number(names: &'static [&'static str], permission: &'static str) -> Self {
        let mut confirm = Self::with(names, permission, |given, _| {
            Ok(Outcome::Confirm(given.next(&NUMBER)?))
        });
        confirm.confirms = true;
        confirm.params = &[Param {
            name: "number",
            shape: &NUMBER,
        }];
        confirm
    }
}

impl<A: App, R> Command<A, R> {
    /// The same for a plugin that runs its commands itself. `R` has to be known where it is
    /// called: the types of a closure's arguments come from it.
    pub const fn with(names: &'static [&'static str], permission: &'static str, run: R) -> Self {
        Self {
            group: None,
            names,
            familiar: &[],
            permission,
            everybody: false,
            asks_itself: false,
            sender: SenderKind::Any,
            text: "",
            params: &[],
            run,
            confirms: false,
        }
    }

    /// Puts it into a group.
    #[must_use]
    pub const fn within(mut self, group: &'static Group<A>) -> Self {
        self.group = Some(group);
        self
    }

    /// The beginning of its text keys: `<text>.help`, and `<text>.flag-a` or
    /// `<text>.flag-word` for each flag.
    #[must_use]
    pub const fn text(mut self, text: &'static str) -> Self {
        self.text = text;
        self
    }

    /// Its arguments, declared with [`arguments!`](crate::arguments).
    #[must_use]
    pub const fn takes(mut self, params: &'static [Param<A>]) -> Self {
        self.params = params;
        self
    }

    /// Only players in the game can use it.
    #[must_use]
    pub const fn player(mut self) -> Self {
        self.sender = SenderKind::Player;
        self
    }

    /// Everybody has its permission by default, not only operators. What an operator or a plugin for
    /// permissions sets counts before that. Commands with the same permission all have to say so.
    #[must_use]
    pub const fn for_everybody(mut self) -> Self {
        self.everybody = true;
        self
    }

    /// The command asks for its permission itself, because that depends on its arguments. The
    /// permission named here only stands in the help.
    #[must_use]
    pub const fn asks_itself(mut self) -> Self {
        self.asks_itself = true;
        self
    }

    /// Names of its own, outside of the group, that can be switched off.
    #[must_use]
    pub const fn familiar(mut self, names: &'static [&'static str]) -> Self {
        self.familiar = names;
        self
    }
}

impl<A: App, R> Command<A, R> {
    /// The command as typed by its first name: `//name` or `/group name`.
    pub fn typed(&self) -> String {
        let name = self.names.first().copied();
        match (self.group.and_then(|group| group.names.first()), name) {
            (Some(group), Some(name)) => format!("/{group} {name}"),
            (Some(group), None) => format!("/{group}"),
            (None, name) => format!("/{}", name.unwrap_or_default()),
        }
    }

    /// The whole line as shown to players: `/group [place] name <pattern> [count=1]`.
    pub fn syntax(&self) -> String {
        self.syntax_with(None)
    }

    /// The same with the defaults that hold for a sender.
    pub fn syntax_for(&self, caller: &dyn Caller<A>) -> String {
        self.syntax_with(Some(caller))
    }

    fn syntax_with(&self, caller: Option<&dyn Caller<A>>) -> String {
        let typed = match (self.group, self.before(), self.names.first()) {
            (Some(group), Some(before), Some(name)) => {
                format!("{} [{}] {name}", group.typed(), before.name)
            }
            _ => self.typed(),
        };
        typed + &self.usage_with(caller)
    }

    /// The argument in front of its name, see [`Before`](super::Before).
    pub fn before(&self) -> Option<&'static Param<A>> {
        let mut params = self.params.iter();
        params.find(|param| param.shape.role() == Role::Before)
    }

    /// The arguments behind the name as shown to players: `<pattern> [count=1] [-a] [-m <mask>]`.
    pub fn usage(&self) -> String {
        self.usage_with(None)
    }

    fn usage_with(&self, caller: Option<&dyn Caller<A>>) -> String {
        let mut usage = String::new();
        for param in self.params {
            let name = param.name;
            // Writing to a string cannot fail.
            let _ = match param.shape.role() {
                Role::Required => write!(usage, " <{name}>"),
                Role::Optional => write!(usage, " [{name}]"),
                Role::Default(text) => {
                    let text = caller
                        .and_then(|caller| param.shape.left_out(caller))
                        .unwrap_or(Cow::Borrowed(text));
                    write!(usage, " [{name}={text}]")
                }
                Role::Many => write!(usage, " [{name}…]"),
                Role::Switch(flag) => write!(usage, " [{flag}]"),
                Role::Setting(flag) => write!(usage, " [{flag} <{name}>]"),
                Role::Either(flag) => write!(usage, " [{flag} [{name}]]"),
                Role::Ignored(_) | Role::Before => Ok(()),
            };
        }
        usage
    }

    /// What it does, in one sentence.
    pub fn help(&self) -> Message {
        Message::new(format!("{}.help", self.text))
    }

    /// What a flag does.
    pub fn flag_help(&self, flag: Flag) -> Message {
        Message::new(format!("{}.flag-{}", self.text, flag.key()))
    }

    /// Whether a sender with these permissions sees it in lists. Commands that ask for their
    /// permission themselves are shown to everybody.
    pub fn is_shown(&self, may: impl FnOnce(&str) -> bool) -> bool {
        self.asks_itself || may(self.permission)
    }

    /// Whether a name, with or without slashes, is one of its own.
    pub fn is_called(&self, name: &str) -> bool {
        let name = name.trim_start_matches('/');
        let mut names = self.names.iter().chain(self.familiar);
        !name.is_empty() && names.any(|own| own.trim_start_matches('/') == name)
    }
}

/// What a first word stands for.
#[derive(Debug)]
pub enum Root<A: App, R: 'static = Run<A>> {
    /// One command.
    Command(&'static Command<A, R>),
    /// A group with its commands.
    Group(&'static Group<A>, Vec<&'static Command<A, R>>),
}

/// All first words a plugin answers to, without the slash the player types.
pub type Roots<A, R = Run<A>> = BTreeMap<String, Root<A, R>>;

impl<A: App, R> Root<A, R> {
    /// The command a line runs, and where its arguments start. `rest` is everything behind the
    /// first word; a group needs a space behind the name of its command. Of `set` and `set home`
    /// the longer name counts.
    pub fn command(&self, rest: &str) -> Option<(&'static Command<A, R>, usize)> {
        match self {
            Self::Command(command) => Some((command, 0)),
            Self::Group(_, commands) => {
                let words = &rest[..=rest.rfind(' ')?];
                let known = named(commands.iter().copied(), words);
                let known = known.map(|(command, end)| (command, end + 1));
                known.or_else(|| {
                    let nameless = self.nameless().filter(|_| !words.trim().is_empty());
                    nameless.map(|command| (command, 0))
                })
            }
        }
    }

    /// Whether something else than the name of a command can stand behind the name of a group: an
    /// argument in front of one, or a line for the command without a name.
    pub fn takes_before(&self) -> bool {
        self.has(|command| command.before().is_some() || command.names.is_empty())
    }

    /// The command of a group that has no name.
    pub fn nameless(&self) -> Option<&'static Command<A, R>> {
        match self {
            Self::Command(_) => None,
            Self::Group(_, commands) => nameless(commands.iter().copied()),
        }
    }

    /// Whether the names of a group's commands cannot be told from one word.
    pub fn has_long_names(&self) -> bool {
        self.has(|command| command.names.iter().any(|name| name.contains(' ')))
    }

    fn has(&self, is: impl Fn(&Command<A, R>) -> bool) -> bool {
        matches!(self, Self::Group(_, commands) if commands.iter().any(|command| is(command)))
    }
}

/// The command some words begin with, by its name in a group, and where the name ends. Of several
/// the one with the longest name.
pub fn named<A: App, R>(
    commands: impl Iterator<Item = &'static Command<A, R>>,
    words: &str,
) -> Option<(&'static Command<A, R>, usize)> {
    let is_named = |name: &&&str| {
        let rest = words.strip_prefix(**name);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    let ends = commands.filter_map(|command| {
        let names = command.names.iter().filter(is_named);
        Some((command, names.map(|name| name.len()).max()?))
    });
    ends.max_by_key(|&(_, end)| end)
}

/// The one of them without a name, which gets the lines of all names nobody has.
pub fn nameless<A: App, R>(
    mut commands: impl Iterator<Item = &'static Command<A, R>>,
) -> Option<&'static Command<A, R>> {
    commands.find(|command| command.names.is_empty())
}

/// The commands of a group.
pub(super) fn members<A: App, R>(
    commands: Commands<A, R>,
    group: &'static Group<A>,
) -> impl Iterator<Item = &'static Command<A, R>> + Clone {
    all(commands).filter(move |command| command.group == Some(group))
}

/// Whether names that can be switched off are wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Familiar {
    /// All names.
    With,
    /// Only the plugin's own.
    Without,
}

/// Whether a command typed with one slash more is the same one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slashes {
    /// Only as named: `warp` is `/warp`, `/set` is `//set`.
    AsNamed,
    /// As editors do: `warp` is also `//warp`, unless that is another command.
    OneOrTwo,
}

/// The first words of some commands.
pub fn roots<A: App, R>(
    commands: impl Iterator<Item = &'static Command<A, R>>,
    familiar: Familiar,
    slashes: Slashes,
) -> Roots<A, R> {
    let mut roots = BTreeMap::new();
    // `/size` and `//size` can be two commands. Names as declared go before those with a slash
    // more.
    let mut doubled = Vec::new();
    let wanted = |names: &'static [&'static str]| match familiar {
        Familiar::With => names,
        Familiar::Without => &[],
    };
    for command in commands {
        let own = if command.group.is_none() {
            command.names
        } else {
            &[]
        };
        for name in wanted(command.familiar).iter().chain(own) {
            roots.insert((*name).to_owned(), Root::Command(command));
            doubled.extend(with_two_slashes(name, slashes).map(|name| (name, command)));
        }
        let Some(group) = command.group else {
            continue;
        };
        let names = group.names.iter().chain(wanted(group.familiar));
        for name in names.flat_map(|name| spellings(name, slashes)) {
            let root = roots
                .entry(name)
                .or_insert_with(|| Root::Group(group, Vec::new()));
            if let Root::Group(_, commands) = root {
                commands.push(command);
            }
        }
    }
    for (name, command) in doubled {
        roots.entry(name).or_insert(Root::Command(command));
    }
    roots
}

/// Lets a first word have further names an admin has chosen. A name the plugin answers to already
/// stays as it is, and so does everything if there is no such first word.
///
/// ```
/// # use soulkit::command::{App, Command, Commands};
/// # use soulkit::command::spec::{Familiar, Slashes, all, name_also, roots};
/// # use soulkit::message::Message;
/// # struct Zoo;
/// # impl App for Zoo { type Own = (); type Effect = (); }
/// const FEED: Command<Zoo> = Command::new(&["feed"], "zoo.feed", |_, _| {
///     Ok(Message::text("Done.").into())
/// });
/// const COMMANDS: Commands<Zoo> = &[&[&FEED]];
///
/// let mut roots = roots(all(COMMANDS), Familiar::With, Slashes::AsNamed);
/// name_also(&mut roots, "feed", &["nourish".to_owned()]);
/// assert!(roots.contains_key("feed") && roots.contains_key("nourish"));
/// ```
pub fn name_also<A: App, R>(roots: &mut Roots<A, R>, name: &str, others: &[String]) {
    for other in others {
        let root = match roots.get(name) {
            Some(Root::Command(command)) => Root::Command(command),
            Some(Root::Group(group, commands)) => Root::Group(group, commands.clone()),
            None => return,
        };
        roots.entry(other.clone()).or_insert(root);
    }
}

/// The names as registered: `schem` also as `/schem` if both `/schem` and `//schem` shall work.
fn spellings(name: &str, slashes: Slashes) -> impl Iterator<Item = String> {
    std::iter::once(name.to_owned()).chain(with_two_slashes(name, slashes))
}

/// Names made of symbols only exist as they are.
fn with_two_slashes(name: &str, slashes: Slashes) -> Option<String> {
    let is_word = name.starts_with(char::is_alphanumeric);
    (slashes == Slashes::OneOrTwo && is_word).then(|| format!("/{name}"))
}

#[cfg(test)]
mod tests {
    use super::super::args::Switch;
    use super::super::bare::Bare;
    use super::*;
    use crate::arguments;

    type Double = Command<Bare, fn(&str, u32) -> usize>;

    const GROUP: Group<Bare> = Group::new(&["group", "g"]).familiar(&["old"]);

    arguments! {
        #[allow(dead_code, reason = "only its description is looked at")]
        struct Input for Bare {
            twice: bool = Switch('t'),
        }
    }

    const PLAIN: Double = Double::with(&["/plain"], "x.plain", |text, more| {
        text.len() + usize::try_from(more).unwrap()
    });
    const BUILT: Double = Double::with(&["a", "b"], "x.a", |text, _| text.len())
        .within(&GROUP)
        .text("x.a")
        .takes(Input::PARAMS)
        .player()
        .asks_itself()
        .familiar(&["c"]);

    #[test]
    fn what_was_not_said_has_a_default() {
        assert_eq!(
            (PLAIN.typed(), PLAIN.usage()),
            ("//plain".into(), String::new())
        );
        assert_eq!((PLAIN.group, PLAIN.sender), (None, SenderKind::Any));
        assert!(!PLAIN.asks_itself && !PLAIN.is_shown(|_| false));
        assert_eq!((PLAIN.run)("abc", 2), 5);

        assert_eq!(
            (BUILT.typed(), BUILT.usage()),
            ("/group a".into(), " [-t]".into())
        );
        assert_eq!(
            (BUILT.group, BUILT.sender),
            (Some(&GROUP), SenderKind::Player)
        );
        assert!(BUILT.is_shown(|_| false));
        assert_eq!(
            BUILT.flag_help(Flag::letter('t')),
            Message::new("x.a.flag-t")
        );
        assert!(BUILT.is_called("//c") && !BUILT.is_called("plain"));
    }

    #[test]
    fn first_words_follow_from_the_names() {
        const SIZE: Double = Double::with(&["size"], "x.size", |_, _| 0);
        const OTHER_SIZE: Double = Double::with(&["/size"], "x.other", |_, _| 0);
        const ALL: Commands<Bare, fn(&str, u32) -> usize> =
            &[&[&PLAIN, &BUILT], &[&SIZE, &OTHER_SIZE]];
        let names = |familiar, slashes| -> Vec<String> {
            roots(all(ALL), familiar, slashes).into_keys().collect()
        };
        assert_eq!(
            names(Familiar::Without, Slashes::AsNamed),
            ["/plain", "/size", "g", "group", "size"]
        );
        assert_eq!(
            names(Familiar::With, Slashes::OneOrTwo),
            [
                "/c", "/g", "/group", "/old", "/plain", "/size", "c", "g", "group", "old", "size"
            ]
        );
        let roots = roots(all(ALL), Familiar::With, Slashes::OneOrTwo);
        let permission = |first: &str, rest: &str| {
            let (command, start) = roots[first].command(rest)?;
            Some((command.permission, start))
        };
        assert_eq!(permission("/size", ""), Some(("x.other", 0)));
        assert_eq!(permission("group", "b -t"), Some(("x.a", 2)));
        assert_eq!(permission("group", "b"), None);
    }
}
