//! Typing commands without a server, and checks over all commands of a plugin.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Debug, Formatter};
use std::fs;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use super::Rng;
use crate::command::App;
use crate::command::args::{Flag, Reader, Role};
use crate::command::caller::{About, Caller, NoSelection, OnlinePlayer, Sender, View, WorldName};
use crate::command::confirm::Asked;
use crate::command::players::{KnownPlayer, NoPlayer};
use crate::command::run::{Outcome, run, run_alone, run_in, suggest};
use crate::command::spec::{Commands, Familiar, Group, Root, Roots, Slashes, all, roots};
use crate::command::suggest::suggest_in;
use crate::files::Problem;
use crate::language::Form;
use crate::message::{Content, Message, places};
use crate::pos::BlockPos;
use crate::texts;

/// A sender on a server with the worlds `minecraft:overworld` (folder `world`) and
/// `minecraft:the_nether` (`world_nether`). Whatever a test needs otherwise is a field.
pub struct Somebody<A: App> {
    /// Who it is.
    pub sender: Sender,
    /// Whether they type at the console of the server itself; `None` as on a server that does not
    /// tell.
    pub attended: Option<bool>,
    /// Where they stand and look.
    pub body: Option<(BlockPos, View)>,
    /// The world they are in.
    pub world: Option<String>,
    /// Permissions they do not have; all others they have.
    pub denied: BTreeSet<String>,
    /// Who else is in the game.
    pub others: Vec<OnlinePlayer>,
    /// Who is not in the game, but known by name.
    pub absent: Vec<OnlinePlayer>,
    /// Whom selectors stand for, by their text. Any other is [`NoSelection::NotHere`].
    pub selectors: BTreeMap<String, Result<Vec<OnlinePlayer>, NoSelection>>,
    /// What a command of theirs has asked, themselves or another player.
    pub question: Question<A>,
    /// What reading the changed texts again finds wrong.
    pub text_problems: Vec<Problem>,
    /// The other plugins, which are asked before something happens.
    pub plugins: Plugins,
    /// What the plugin's commands may use.
    pub own: A::Own,
}

/// Other plugins of a test. They hear everything and refuse nothing unless told to.
#[derive(Debug, Default)]
pub struct Plugins {
    /// An event is refused if its data contain one of these.
    pub refuse: Vec<String>,
    heard: Mutex<Vec<(String, String)>>,
}

impl Plugins {
    /// The events up to now, each with its data as text. They are forgotten then.
    pub fn heard(&self) -> Vec<(String, String)> {
        std::mem::take(&mut self.heard.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// An open question of a test.
pub struct Question<A: App>(Mutex<Option<Box<Asked<A>>>>);

impl<A: App> Question<A> {
    /// The question, which is closed then.
    pub fn take(&self) -> Option<Box<Asked<A>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    fn open(&self, asked: Box<Asked<A>>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(asked);
    }
}

impl<A: App> Debug for Question<A> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str("Question")
    }
}

impl<A: App> Somebody<A> {
    /// The player `Anna` with the UUID 1, at 10, 64, -5 of the overworld, who looks south. The
    /// player `Ben` with the UUID 2 is in the game as well, `Cleo` with the UUID 3 is not.
    pub fn player(own: A::Own) -> Self {
        let view = View {
            yaw: 0.0,
            pitch: 0.0,
        };
        Self {
            sender: Sender::Player(1),
            attended: Some(false),
            body: Some((BlockPos::new(10, 64, -5), view)),
            world: Some("minecraft:overworld".to_owned()),
            ..Self::console(own)
        }
    }

    /// The console, with only `Ben` in the game.
    pub fn console(own: A::Own) -> Self {
        Self {
            sender: Sender::Console,
            attended: Some(true),
            body: None,
            world: None,
            denied: BTreeSet::new(),
            others: vec![OnlinePlayer {
                id: 2,
                name: "Ben".to_owned(),
            }],
            absent: vec![OnlinePlayer {
                id: 3,
                name: "Cleo".to_owned(),
            }],
            selectors: BTreeMap::new(),
            question: Question(Mutex::new(None)),
            text_problems: Vec::new(),
            plugins: Plugins::default(),
            own,
        }
    }

    /// The same without a permission.
    #[must_use]
    pub fn without(mut self, node: &str) -> Self {
        self.denied.insert(node.to_owned());
        self
    }
}

impl<A: App> Debug for Somebody<A> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Somebody")
            .field("sender", &self.sender)
            .field("body", &self.body)
            .finish_non_exhaustive()
    }
}

impl<A: App> Caller<A> for Somebody<A> {
    fn sender(&self) -> Sender {
        self.sender
    }

    fn attended(&self) -> Option<bool> {
        self.attended
    }

    fn may(&self, node: &str) -> bool {
        !self.denied.contains(node)
    }

    fn position(&self) -> Option<BlockPos> {
        self.body.map(|(position, _)| position)
    }

    fn view(&self) -> Option<View> {
        self.body.map(|(_, view)| view)
    }

    fn world(&self) -> Option<String> {
        self.world.clone()
    }

    fn worlds(&self) -> Vec<WorldName> {
        [
            ("minecraft:overworld", "world"),
            ("minecraft:the_nether", "world_nether"),
        ]
        .map(|(id, folder)| WorldName {
            id: id.to_owned(),
            folder: folder.to_owned(),
        })
        .to_vec()
    }

    fn players(&self) -> Vec<OnlinePlayer> {
        let anna = match self.sender {
            Sender::Player(id) => Some(OnlinePlayer {
                id,
                name: "Anna".to_owned(),
            }),
            _ => None,
        };
        anna.into_iter().chain(self.others.clone()).collect()
    }

    fn select(&self, selector: &str) -> Result<Vec<OnlinePlayer>, NoSelection> {
        let known = self.selectors.get(selector).cloned();
        known.unwrap_or(Err(NoSelection::NotHere))
    }

    fn find_player(&self, name: &str) -> Result<KnownPlayer, NoPlayer> {
        let known = self.players().into_iter().chain(self.absent.clone());
        let mut found = known.filter(|player| player.name.eq_ignore_ascii_case(name));
        found.next().map(Into::into).ok_or(NoPlayer::Unknown)
    }

    fn player_name(&self, id: u128) -> Option<String> {
        let known = self.players().into_iter().chain(self.absent.clone());
        let mut found = known.filter(|player| player.id == id);
        found.next().map(|player| player.name)
    }

    fn own(&self) -> &A::Own {
        &self.own
    }

    fn about(&self) -> About {
        About {
            version: "1.2.3".to_owned(),
            format: "native",
            server: "Soulshale 0.1.0 for Minecraft 26.4.1".to_owned(),
        }
    }

    fn reload_texts(&self) -> Vec<Problem> {
        self.text_problems.clone()
    }

    fn is_refused(&self, event: &str, data: &[u8]) -> bool {
        let data = String::from_utf8_lossy(data).into_owned();
        let is_refused = self.plugins.refuse.iter().any(|part| data.contains(part));
        let mut heard = self
            .plugins
            .heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        heard.push((event.to_owned(), data));
        is_refused
    }
}

/// The English texts of a plugin and the library; by default only those of the library.
#[derive(Clone, Debug, Default)]
pub struct English {
    texts: BTreeMap<String, String>,
    renamed: &'static [(&'static str, &'static str)],
}

impl English {
    /// Reads the files `en_us.json` in a folder and the folders in it. The keys in them begin
    /// with the plugin's id.
    ///
    /// # Panics
    ///
    /// If a file cannot be read, a key has no or another plugin's id, or two files have the same.
    pub fn read(plugin: &str, folder: impl AsRef<Path>) -> Self {
        let mut own = BTreeMap::new();
        let folder = folder.as_ref();
        let below = fs::read_dir(folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display()));
        let below = below.flatten().map(|entry| entry.path());
        for folder in std::iter::once(folder.to_owned()).chain(below) {
            let file = folder.join("en_us.json");
            if !file.is_file() {
                continue;
            }
            let shown = file.display();
            let json = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{shown}: {e}"));
            let texts: BTreeMap<String, String> =
                serde_json::from_str(&json).unwrap_or_else(|e| panic!("{shown}: {e}"));
            for (key, text) in texts {
                let short = key.strip_prefix(plugin).and_then(|k| k.strip_prefix('.'));
                let short = short.unwrap_or_else(|| panic!("{shown}: {key} is not {plugin}'s"));
                let before = own.insert(short.to_owned(), text);
                assert!(before.is_none(), "{shown}: {key} exists twice");
            }
        }
        Self {
            texts: own,
            renamed: &[],
        }
    }

    /// The keys the plugin gives to `Texts::rename`. [`check_commands`] then knows that the old
    /// ones have no text.
    #[must_use]
    pub const fn renamed(mut self, keys: &'static [(&'static str, &'static str)]) -> Self {
        self.renamed = keys;
        self
    }

    fn pattern(&self, key: &str) -> Option<&str> {
        let own = self.texts.get(key).map(String::as_str);
        own.or_else(|| texts::own(key))
    }

    /// A message as the console shows it.
    ///
    /// # Panics
    ///
    /// If a text is missing or takes another number of arguments.
    pub fn text(&self, message: &Message) -> String {
        self.check(message);
        message.render(&|key| self.pattern(key).map(str::to_owned))
    }

    fn check(&self, message: &Message) {
        if let Some(explanation) = message.explanation() {
            self.check(&explanation);
        }
        match &message.content {
            Content::Parts(parts) => parts.iter().for_each(|part| self.check(part)),
            Content::Key(key, args) => {
                if let Some(pattern) = self.pattern(key) {
                    assert_eq!(places(pattern), args.len(), "{key}: {pattern}");
                } else {
                    let other = self.pattern(&format!("{key}{}", Form::Other.suffix()));
                    let other = other.unwrap_or_else(|| panic!("{key} has no text"));
                    assert_eq!(places(other), args.len(), "{key}: {other}");
                    assert!(message.counted().is_some(), "{key} gets no Message::count");
                }
                for arg in args {
                    self.check(arg);
                }
            }
            _ => {}
        }
    }
}

/// What comes of a typed line.
pub struct Typed<A: App> {
    /// The answer in English.
    pub lines: Vec<String>,
    /// What the command wants to happen.
    pub effect: Option<A::Effect>,
}

impl<A: App> Debug for Typed<A> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Typed")
            .field("lines", &self.lines)
            .field("has_effect", &self.effect.is_some())
            .finish()
    }
}

/// Types a line, with its slash, and gives the answer. Work off the tick is done at once. The
/// command that agrees to a question does so if `who` has asked themselves; the number of a
/// question is always 123. For a question to another player the answer also has what that player sees, and [`agree`] is their answer.
///
/// # Panics
///
/// If no command begins like the line, or an answer has no text.
pub fn type_line<A: App>(
    commands: Commands<A>,
    line: &str,
    who: &Somebody<A>,
    english: &English,
) -> Typed<A> {
    let roots = every_root(commands);
    let (root, rest) = first(&roots, line).unwrap_or_else(|| panic!("nothing answers to {line}"));
    // The server knows a name at the end of the line as well.
    let command = root.command(&format!("{rest} "));
    let outcome = match (root, command) {
        (_, Some((command, start))) => run(command, rest.get(start..).unwrap_or(""), who),
        (Root::Group(group, _), None) if !rest.is_empty() && root.takes_before() => {
            run_in(commands, group, rest, who)
        }
        (Root::Group(group, _), None) => run_alone(commands, group, who),
        (Root::Command(_), None) => unreachable!("a command answers to its first word"),
    };
    settle(outcome, commands, who, english)
}

/// The answer to `who` after the other player whom their last command has asked has agreed.
///
/// # Panics
///
/// If no other player is asked, or an answer has no text.
pub fn agree<A: App>(commands: Commands<A>, who: &Somebody<A>, english: &English) -> Typed<A> {
    let asked = who.question.take();
    let asked = asked.filter(|asked| asked.question().asked().is_some());
    let asked = asked.unwrap_or_else(|| panic!("no other player is asked"));
    settle(asked.agreed(who), commands, who, english)
}

/// Does what a command answers until there is an answer.
fn settle<A: App>(
    mut outcome: Outcome<A>,
    commands: Commands<A>,
    who: &Somebody<A>,
    english: &English,
) -> Typed<A> {
    loop {
        let (lines, effect) = match outcome {
            Outcome::Reply(lines) => (lines, None),
            Outcome::Own(effect) => (Vec::new(), Some(effect)),
            Outcome::Ask(asked) => {
                let asked = Box::new(asked.drawn(23));
                let mut lines = asked.lines(commands);
                assert!(lines.len() > 1, "no command agrees to the question");
                lines.splice(0..0, asked.told());
                who.question.open(asked);
                (lines, None)
            }
            Outcome::Confirm(number) => {
                let asked = who.question.take();
                let (own, others): (Option<_>, _) = match asked {
                    Some(asked) if asked.question().asked().is_none() => (Some(asked), None),
                    other => (None, other),
                };
                let told = match own {
                    Some(asked) if asked.fits(number) => {
                        outcome = asked.agreed(who);
                        continue;
                    }
                    Some(_) => "common.confirm.number",
                    None => "common.confirm.nothing",
                };
                if let Some(asked) = own.or(others) {
                    who.question.open(asked);
                }
                (vec![Message::new(told)], None)
            }
            Outcome::Later(job) => {
                outcome = job(who).unwrap_or_else(|failure| panic!("unexplained: {failure:?}"));
                continue;
            }
        };
        let lines = lines.iter().map(|line| english.text(line)).collect();
        return Typed { lines, effect };
    }
}

/// The whole lines a player can choose from after typing the beginning of one.
pub fn complete_line<A: App>(commands: Commands<A>, line: &str, who: &Somebody<A>) -> Vec<String> {
    let roots = every_root(commands);
    let Some((root, rest)) = first(&roots, line) else {
        return Vec::new();
    };
    let (found, start) = match (root, root.command(rest)) {
        (Root::Group(group, _), _) if root.takes_before() || root.has_long_names() => {
            (suggest_in(commands, group, rest, who), 0)
        }
        (_, Some((command, start))) => (suggest(command, &rest[start..], who), start),
        (_, None) => return Vec::new(),
    };
    let typed = &line[..line.len() - rest.len() + start + found.start];
    let lines = found.texts.iter().map(|text| format!("{typed}{text}"));
    lines.collect()
}

fn every_root<A: App>(commands: Commands<A>) -> Roots<A> {
    roots(all(commands), Familiar::With, Slashes::AsNamed)
}

fn first<'r, 'l, A: App>(roots: &'r Roots<A>, line: &'l str) -> Option<(&'r Root<A>, &'l str)> {
    let line = line.strip_prefix('/')?;
    let (first, rest) = line.split_once(' ').unwrap_or((line, ""));
    Some((roots.get(first)?, rest))
}

/// Checks the descriptions of all commands: names are unique and single words, in a group also
/// several, permissions are well formed and have one default each, flags are unique, defaults fit `who`, settings
/// they come from have a name and a comment of their own; and all texts: those the
/// commands and the Rust files below `source` ask for exist, and no other does.
///
/// # Panics
///
/// If anything is wrong.
pub fn check_commands<A: App, R>(
    commands: Commands<A, R>,
    who: &Somebody<A>,
    english: &English,
    source: impl AsRef<Path>,
) {
    check_names(commands);
    #[cfg(feature = "config")]
    check_presets(commands);
    let mut defaults = BTreeMap::new();
    for command in all(commands) {
        let typed = command.typed();
        let node = command.permission;
        let default = *defaults.entry(node).or_insert(command.everybody);
        assert!(
            default == command.everybody,
            "{typed}: another command with {node} differs in `for_everybody`"
        );
        let valid = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '-' | '_');
        let is_word = |word: &str| !word.is_empty() && word.chars().all(valid);
        assert!(node.split('.').all(is_word), "{typed}: permission {node:?}");
        english.text(&command.help());
        let mut flags = BTreeSet::new();
        for param in command.params {
            let role = param.shape.role();
            if let Some(kind) = param.shape.kind() {
                english.text(&kind.explain());
                if let Role::Default(text) = role {
                    assert!(kind.fits(text, who), "{typed}: default {text:?}");
                }
            }
            if let Role::Switch(flag) | Role::Setting(flag) | Role::Either(flag) = role {
                english.text(&command.flag_help(flag));
            }
            if role == Role::Before {
                assert!(
                    command.group.is_some(),
                    "{typed}: in front of it is no group"
                );
            }
            for flag in role.flag().into_iter().flat_map(Flag::typed) {
                assert!(!flags.contains(&flag), "{typed}: {flag} exists twice");
                flags.insert(flag);
            }
        }
    }
    check_texts(commands, english, source.as_ref());
}

fn check_names<A: App, R>(commands: Commands<A, R>) {
    let mut taken = BTreeSet::new();
    let mut groups = BTreeSet::new();
    let mut nameless = BTreeSet::new();
    let mut take = |group: &str, name: &str| {
        let is_word = |word: &str| !word.is_empty() && !word.contains(char::is_whitespace);
        let is_right = if group.is_empty() {
            is_word(name)
        } else {
            name.split(' ').all(is_word)
        };
        assert!(is_right, "{name:?} is no name");
        let name = (group.to_owned(), name.to_owned());
        assert!(!taken.contains(&name), "{name:?} exists twice");
        taken.insert(name);
    };
    for command in all(commands) {
        command.familiar.iter().for_each(|name| take("", name));
        let group = command.group.map_or(String::new(), Group::typed);
        if command.names.is_empty() {
            assert!(!group.is_empty(), "{command:?} has no name and no group");
            assert!(nameless.insert(group), "{command:?} is not the only one");
            let mut others = all(commands).filter(|other| other.group == command.group);
            let is_alone = others.all(|other| other.before().is_none());
            assert!(
                is_alone,
                "{command:?} leaves nothing for what stands in front"
            );
            continue;
        }
        command.names.iter().for_each(|name| take(&group, name));
        if let Some(group) = command.group
            && groups.insert(group.names)
        {
            let names = group.names.iter().chain(group.familiar);
            names.for_each(|name| take("", name));
        }
    }
}

#[cfg(feature = "config")]
fn check_presets<A: App, R>(commands: Commands<A, R>) {
    let mut known = BTreeMap::new();
    let params = all(commands).flat_map(|command| command.params);
    for preset in params.filter_map(|param| param.shape.preset()) {
        let name = preset.name();
        let valid = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '-' | '_');
        let is_name = !name.is_empty() && name.chars().all(valid);
        assert!(is_name, "{name:?} is no name of a setting");
        assert!(!preset.about().is_empty(), "{name} is not explained");
        let says = (preset.shipped(), preset.about());
        let before = known.insert(name, says);
        let is_same = before.is_none_or(|before| before == says);
        assert!(is_same, "the setting {name} is two different ones");
    }
}

fn check_texts<A: App, R>(commands: Commands<A, R>, english: &English, source: &Path) {
    let whole = |key| Form::split(key).map_or(key, |(key, _)| key);
    let texts = english.texts.keys().map(String::as_str);
    let is_named =
        |key: &&str| !key.starts_with(texts::PAGES) || !key[texts::PAGES.len()..].starts_with('.');
    let texts: BTreeSet<&str> = texts.filter(is_named).map(whole).collect();
    let areas = texts.iter().filter_map(|key| key.split('.').next());
    let mut used = keys_in_code(source, &areas.collect());
    used.retain(|key| !texts::is_own(key));
    for command in all(commands) {
        // What a command says about itself need not be a key.
        for text in [command.text, command.permission] {
            if !texts.contains(text) {
                used.remove(text);
            }
        }
        used.insert(format!("{}.help", command.text));
        let roles = command.params.iter().map(|param| param.shape.role());
        used.extend(roles.filter_map(|role| match role {
            Role::Switch(flag) | Role::Setting(flag) | Role::Either(flag) => {
                Some(format!("{}.flag-{}", command.text, flag.key()))
            }
            _ => None,
        }));
    }
    for (old, new) in english.renamed {
        assert!(!texts.contains(old), "{old} has a text and a new key");
        assert!(
            texts.contains(new) || texts::is_own(new),
            "{new} has no text"
        );
        used.remove(*old);
    }
    let missing: Vec<_> = used
        .iter()
        .filter(|key| !texts.contains(key.as_str()))
        .collect();
    let is_unused = |key: &&&str| !used.contains(**key) && !texts::is_own(key);
    let unused: Vec<_> = texts.iter().filter(is_unused).collect();
    assert!(
        missing.is_empty() && unused.is_empty(),
        "missing texts {missing:?}, unused texts {unused:?}"
    );
}

/// The text keys in the Rust files below a folder: what stands between two quotes, looks like a
/// key and begins with an area of the texts, and whatever `Message::new` gets. Names of functions
/// for other plugins (`Function::open` and the like) can look the same and are none.
pub(crate) fn keys_in_code(folder: &Path, areas: &BTreeSet<&str>) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        let entries = fs::read_dir(&folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display()));
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            if path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            let source = fs::read_to_string(&path).unwrap_or_default();
            let source = source.split("#[cfg(test)]\nmod tests {").next();
            let code = source.unwrap_or_default().lines();
            let code: Vec<_> = code.filter(|l| !l.trim_start().starts_with("//")).collect();
            let mut before = "";
            for text in code.join("\n").split('"') {
                let plain =
                    |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-.".contains(c);
                let is_key = !text.is_empty() && !text.ends_with('.') && text.chars().all(plain);
                let area = text.split_once('.').map(|(area, _)| area);
                let is_asked = before.ends_with("Message::new(");
                let is_function = ["open(", "restricted(", "change("].iter().any(|kind| {
                    let before = before.trim_end().strip_suffix(kind);
                    before.is_some_and(|before| before.ends_with("Function::"))
                });
                let is_key = is_key && !is_function;
                if is_key && (is_asked || area.is_some_and(|area| areas.contains(area))) {
                    keys.insert(text.to_owned());
                }
                before = text;
            }
        }
    }
    keys
}

/// Types random lines and asks for suggestions to all commands: none may panic. `words` are
/// pieces the plugin's own argument types know.
///
/// # Panics
///
/// If a command does.
pub fn check_random_lines<A: App>(commands: Commands<A>, who: &Somebody<A>, words: &[&str]) {
    const PIECES: [&str; 18] = [
        "on", "off", "-", "--", "-p", "-w", "1", "~", ",", " ", " ", " ", "\"", "\\", "[", "Ben",
        "north", "é",
    ];
    let pieces = [PIECES.as_slice(), words].concat();
    let mut random = Rng::new(16);
    for command in all(commands) {
        for _ in 0..500 {
            let line: String = (0..random.below(8))
                .filter_map(|_| random.pick(&pieces).copied())
                .collect();
            suggest(command, &line, who);
            if let (Some(group), Some(_), [name, ..]) =
                (command.group, command.before(), command.names)
            {
                let line = format!("{line} {name} {line}");
                suggest_in(commands, group, &line, who);
                if let Outcome::Later(job) = run_in(commands, group, &line, who) {
                    let _ = job(who);
                }
            }
            if Reader::new(command.params, &line, who).is_ok()
                && let Outcome::Later(job) = run(command, &line, who)
            {
                let _ = job(who);
            }
        }
    }
}
