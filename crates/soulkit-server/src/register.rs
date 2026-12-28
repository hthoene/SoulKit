//! Names, permissions and suggestions at the server, from the descriptions of the commands.
//!
//! [`Kit`](crate::Kit) does this for most plugins. A plugin that runs its commands itself
//! implements [`Runs`] and registers them with [`Names`]:
//!
//! ```no_run
//! use std::sync::Arc;
//!
//! use soulkit::command::spec::{Familiar, Slashes, roots};
//! use soulkit::command::suggest::Suggestions;
//! use soulkit::command::{App, Command, Group};
//! use soulkit_server::register::{Names, Runs, Source};
//! use soulkit_server::sdk::prelude::{Ctx, Load, Plugin, Result};
//!
//! struct Zoo {
//!     names: Arc<Names<Zoo, Handler>>,
//! }
//!
//! impl App for Zoo {
//!     type Own = ();
//!     type Effect = ();
//! }
//!
//! /// What a command of this plugin runs.
//! type Handler = fn(&str);
//!
//! static FEED: Command<Zoo, Handler> = Command::with(&["feed"], "zoo.feed", |_| {});
//!
//! struct Runner;
//!
//! impl Runs<Zoo, Handler> for Runner {
//!     fn run(&self, command: &'static Command<Zoo, Handler>, line: &str, _: Source, _: &Ctx<'_>) -> Result<()> {
//!         (command.run)(line);
//!         Ok(())
//!     }
//!     fn list(&self, _: &'static Group<Zoo>, _: Source, _: &Ctx<'_>) -> Result<()> {
//!         Ok(())
//!     }
//!     fn suggest(&self, _: &'static Command<Zoo, Handler>, _: &str, _: Source) -> Suggestions {
//!         Suggestions::default()
//!     }
//! }
//!
//! impl Plugin for Zoo {
//!     fn load(load: &mut Load<Self>) -> Result<Self> {
//!         let roots = roots([&FEED].into_iter(), Familiar::With, Slashes::AsNamed);
//!         let names = Arc::new(Names::new(roots));
//!         names.register(load, &Arc::new(Runner))?;
//!         Ok(Self { names })
//!     }
//! }
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ptr;
use std::sync::{Arc, PoisonError, RwLock};

use soulkit::command::run::Run;
use soulkit::command::spec::{Root, Roots, nameless};
use soulkit::command::suggest::Suggestions;
use soulkit::command::{App, Command, Group, Sender};
use soulkit::pos::BlockPos;
use soulshale_plugin::{
    ArgType, Command as Node, Ctx, Error, Invocation, LaterReply, Load, Mode, PermissionDefault,
    Result, SuggestRequest, Text, WorldHandle, event, taken_commands,
};

use crate::target::SUGGEST_BY_EVENT;
use crate::{Reply, Texts, worlds};

/// The name of the one argument the server knows: everything behind the command.
const LINE: &str = "arguments";

/// Who typed a line, where it runs and where its answers go. As long as a copy is there, an RCON
/// client waits for more answers, at most 5 seconds.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Source {
    /// Who it is.
    pub sender: Sender,
    /// The place of a sender that is no player; players move, so they are asked.
    pub place: Option<(WorldHandle, BlockPos)>,
    /// Whether it was typed at the console of the server itself, see
    /// [`Caller::attended`](soulkit::command::Caller::attended).
    pub attended: Option<bool>,
    /// Where answers to a sender that is no player go; `None` without a line of theirs.
    pub(crate) answer: Option<Arc<LaterReply>>,
}

impl From<Sender> for Source {
    /// A sender without what the server told about the line. Of command blocks the place is known
    /// all the same.
    fn from(sender: Sender) -> Self {
        let place = match sender {
            Sender::Block(world, [x, y, z]) => {
                Some((worlds::by_number(world), BlockPos::new(x, y, z)))
            }
            _ => None,
        };
        Self {
            sender,
            place,
            attended: None,
            answer: None,
        }
    }
}

impl Source {
    fn of(invocation: &Invocation<'_>) -> Self {
        let source = Self::new(
            invocation.sender(),
            invocation.world(),
            invocation.position(),
        );
        // Players are told as they are at any time.
        let is_player = matches!(source.sender, Sender::Player(_));
        let answer = (!is_player).then(|| Arc::new(invocation.later()));
        Self {
            attended: invocation.attended(),
            answer,
            ..source
        }
    }

    /// Answers them, during the call or later and from any thread: a player in the chat, an RCON
    /// client in the answer to its command, all others in the log.
    pub fn reply(&self, texts: &Arc<Texts>) -> Reply {
        Reply::to(self, texts)
    }

    fn new(
        sender: soulshale_plugin::Sender,
        world: Option<WorldHandle>,
        at: soulshale_plugin::Vec3,
    ) -> Self {
        use soulshale_plugin::Sender as Raw;
        let place = world.map(|world| (world, worlds::block(at)));
        let (sender, place) = match sender {
            Raw::Console => (Sender::Console, None),
            Raw::Player(uuid) => (Sender::Player(uuid.to_u128()), None),
            Raw::CommandBlock(world, at) => {
                let at = worlds::block(at);
                let sender = Sender::Block(worlds::number(world), [at.x, at.y, at.z]);
                (sender, Some((world, at)))
            }
            Raw::Entity(uuid) => (Sender::Entity(uuid.to_u128()), place),
            // A sender this version does not know: an entity that is not there, never the console.
            _ => (Sender::Entity(0), place),
        };
        Self {
            sender,
            place,
            attended: None,
            answer: None,
        }
    }
}

/// Runs the commands of a plugin.
pub trait Runs<A: App, R: 'static = Run<A>>: Send + Sync + 'static {
    /// Somebody typed a command; `line` is everything behind its name. An error's text is shown
    /// to them.
    fn run(
        &self,
        command: &'static Command<A, R>,
        line: &str,
        source: Source,
        ctx: &Ctx<'_>,
    ) -> Result<()>;

    /// Somebody typed the name of a group and nothing behind it.
    fn list(&self, group: &'static Group<A>, source: Source, ctx: &Ctx<'_>) -> Result<()>;

    /// What can stand at the end of a line. Mostly called off the tick.
    fn suggest(&self, command: &'static Command<A, R>, line: &str, source: Source) -> Suggestions;

    /// Somebody typed something behind the name of a group that begins with no command the server
    /// knows; see [`run_in`](soulkit::command::run::run_in). Only asked for groups with a command
    /// that takes an argument in front of it. Unless told otherwise it lists the commands.
    fn run_in(
        &self,
        group: &'static Group<A>,
        _line: &str,
        source: Source,
        ctx: &Ctx<'_>,
    ) -> Result<()> {
        self.list(group, source, ctx)
    }

    /// What can stand at the end of a line behind the name of a group; see
    /// [`suggest_in`](soulkit::command::suggest::suggest_in). Only asked for groups with such a
    /// command, with one that has no name or with names of several words.
    fn suggest_in(&self, _group: &'static Group<A>, _line: &str, _source: Source) -> Suggestions {
        Suggestions::default()
    }
}

/// The first words a plugin answers to.
pub struct Names<A: App, R: 'static = Run<A>>(RwLock<Arc<Roots<A, R>>>);

impl<A: App, R> fmt::Debug for Names<A, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.roots().keys()).finish()
    }
}

impl<A: App, R> Names<A, R> {
    fn roots(&self) -> Arc<Roots<A, R>> {
        Arc::clone(&self.0.read().unwrap_or_else(PoisonError::into_inner))
    }
}

impl<A: App, R: Sync> Names<A, R> {
    /// These first words, see [`roots`](soulkit::command::spec::roots).
    pub fn new(roots: Roots<A, R>) -> Self {
        Self(RwLock::new(Arc::new(roots)))
    }

    /// Registers permissions, by default for operators unless the command is
    /// [for everybody](Command::for_everybody), commands and suggestions. The server
    /// skips names another plugin has.
    pub fn register<P: Send + 'static, M: Mode<P>>(
        self: &Arc<Self>,
        load: &mut Load<P, M>,
        runs: &Arc<impl Runs<A, R>>,
    ) -> Result<()> {
        let runs: Arc<dyn Runs<A, R>> = Arc::clone(runs) as _;
        for (node, everybody) in self.permissions() {
            let default = if everybody {
                PermissionDefault::True
            } else {
                PermissionDefault::Op
            };
            load.permission(node, default)?;
        }
        for (name, root) in self.roots().iter() {
            load.command(root_node(name, root, &runs))?;
        }
        if SUGGEST_BY_EVENT {
            let names = Arc::clone(self);
            load.on::<event::TabComplete>().handle(move |_, _, event| {
                names.complete(&*runs, event);
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Answers to these first words from now on, while the server runs: adds those that are new and
    /// removes those that are gone. The commands behind them have to be among those that were
    /// registered, so that their permissions are known. Every player gets the changed commands with
    /// the next tick.
    pub fn change<P: Send + 'static, M: Mode<P>>(
        &self,
        ctx: &Ctx<'_>,
        roots: Roots<A, R>,
        runs: &Arc<impl Runs<A, R>>,
    ) -> Result<()> {
        let runs: Arc<dyn Runs<A, R>> = Arc::clone(runs) as _;
        let new = Arc::new(roots);
        let old = {
            let mut roots = self.0.write().unwrap_or_else(PoisonError::into_inner);
            std::mem::replace(&mut *roots, Arc::clone(&new))
        };
        for name in old.keys().filter(|&name| !new.contains_key(name)) {
            ctx.remove_command(name)?;
        }
        for (name, root) in new.iter() {
            if !old.get(name).is_some_and(|old| is_same(old, root)) {
                ctx.command(root_node::<P, M, A, R>(name, root, &runs))?;
            }
        }
        Ok(())
    }

    /// The permissions, and whether everybody has them by default: only if all their commands say so.
    fn permissions(&self) -> BTreeMap<&'static str, bool> {
        let roots = self.roots();
        let commands = roots.values().flat_map(|root| match root {
            Root::Command(command) => std::slice::from_ref(command),
            Root::Group(_, commands) => commands,
        });
        let mut nodes = BTreeMap::new();
        for command in commands {
            *nodes.entry(command.permission).or_insert(true) &= command.everybody;
        }
        nodes
    }

    /// Runs a line with its slash as if somebody had typed it.
    pub(crate) fn run(
        &self,
        runs: &dyn Runs<A, R>,
        line: &str,
        source: Source,
        ctx: &Ctx<'_>,
    ) -> Result<()> {
        let typed = line.strip_prefix('/').unwrap_or(line);
        let (first, rest) = typed.split_once(' ').unwrap_or((typed, ""));
        let roots = self.roots();
        let root = roots.get(first);
        let root = root.ok_or_else(|| Error::msg(format!("{line} is no command")))?;
        // A group needs a space behind the name of its command.
        match (root, root.command(&format!("{rest} "))) {
            (_, Some((command, start))) => {
                runs.run(command, rest.get(start..).unwrap_or_default(), source, ctx)
            }
            (Root::Group(group, _), None) if !rest.is_empty() && root.takes_before() => {
                runs.run_in(group, rest, source, ctx)
            }
            (Root::Group(group, _), None) => runs.list(group, source, ctx),
            (Root::Command(_), None) => Ok(()),
        }
    }

    /// Suggests how a line with one of our commands can go on.
    fn complete(&self, runs: &dyn Runs<A, R>, event: &mut event::TabCompleteEvent<'_>) {
        let (line, roots) = (event.line(), self.roots());
        let Some((name, root, start)) = find(&roots, line) else {
            return;
        };
        // Another plugin may have the name. Mostly there are none.
        if !taken_commands().is_ok_and(|taken| taken.iter().all(|taken| taken.name != name)) {
            return;
        }
        let rest = line.get(start..).unwrap_or_default();
        let source = Source {
            attended: Some(false),
            ..Source::from(Sender::Player(event.player().to_u128()))
        };
        let (found, start) = match (root, root.command(rest)) {
            (Root::Group(group, _), _) if root.takes_before() || root.has_long_names() => {
                (runs.suggest_in(group, rest, source), start)
            }
            (_, Some((command, at))) => {
                let line = rest.get(at..).unwrap_or_default();
                (runs.suggest(command, line, source), start + at)
            }
            (_, None) => return,
        };
        if let (false, Ok(start)) = (found.texts.is_empty(), u32::try_from(start + found.start)) {
            event.set_start(start);
            event.set_suggestions(&Text::json(found.json()));
        }
    }
}

/// The name in front of a line, what it stands for and where the rest starts. The line has its
/// slash.
fn find<'a, A: App, R>(
    roots: &'a Roots<A, R>,
    line: &'a str,
) -> Option<(&'a str, &'a Root<A, R>, usize)> {
    let (first, rest) = line.strip_prefix('/')?.split_once(' ')?;
    Some((first, roots.get(first)?, line.len() - rest.len()))
}

/// Whether the server need not learn anything new about a name.
fn is_same<A: App, R>(old: &Root<A, R>, new: &Root<A, R>) -> bool {
    match (old, new) {
        (Root::Command(old), Root::Command(new)) => ptr::eq(*old, *new),
        (Root::Group(_, old), Root::Group(_, new)) => {
            old.len() == new.len() && old.iter().zip(new).all(|(old, new)| ptr::eq(*old, *new))
        }
        _ => false,
    }
}

fn root_node<P: Send + 'static, M: Mode<P>, A: App, R: Sync>(
    name: &str,
    root: &Root<A, R>,
    runs: &Arc<dyn Runs<A, R>>,
) -> Node<P, M> {
    let node = match root {
        Root::Command(command) => node(name, command, runs),
        Root::Group(group, commands) => {
            let node = group_node(name, group, commands, runs);
            if root.takes_before() {
                node.then(line_in(group, commands, runs))
            } else {
                node
            }
        }
    };
    // Off the tick, as the event is.
    if SUGGEST_BY_EVENT {
        node
    } else {
        node.async_suggestions()
    }
}

fn group_node<P: Send + 'static, M: Mode<P>, A: App, R: Sync>(
    name: &str,
    group: &'static Group<A>,
    commands: &[&'static Command<A, R>],
    runs: &Arc<dyn Runs<A, R>>,
) -> Node<P, M> {
    let mut words = Words::default();
    for command in commands {
        command
            .names
            .iter()
            .for_each(|name| words.add(name, command));
    }
    words.node(name, group, runs)
}

/// The names of a group's commands, word by word.
struct Words<A: App, R: 'static> {
    command: Option<&'static Command<A, R>>,
    next: Vec<(&'static str, Self)>,
}

impl<A: App, R> Default for Words<A, R> {
    fn default() -> Self {
        Self {
            command: None,
            next: Vec::new(),
        }
    }
}

impl<A: App, R: Sync> Words<A, R> {
    fn add(&mut self, name: &'static str, command: &'static Command<A, R>) {
        let mut words = self;
        for word in name.split(' ') {
            let known = words.next.iter().position(|(next, _)| *next == word);
            let at = known.unwrap_or_else(|| {
                words.next.push((word, Self::default()));
                words.next.len() - 1
            });
            words = &mut words.next[at].1;
        }
        words.command = Some(command);
    }

    fn node<P: Send + 'static, M: Mode<P>>(
        &self,
        word: &str,
        group: &'static Group<A>,
        runs: &Arc<dyn Runs<A, R>>,
    ) -> Node<P, M> {
        let node = match self.command {
            Some(command) if self.next.is_empty() => return node(word, command, runs),
            // Who may not use it can still go on to another command.
            Some(command) => open_node(word, command, runs),
            None => {
                let list = Arc::clone(runs);
                Node::literal(word).executes(move |_, ctx, invocation| {
                    list.list(group, Source::of(invocation), ctx)?;
                    Ok(1)
                })
            }
        };
        let next = self
            .next
            .iter()
            .map(|(word, next)| next.node(word, group, runs));
        next.fold(node, Node::then)
    }
}

/// Everything behind the name of a group that begins with no command the server knows.
fn line_in<P: Send + 'static, M: Mode<P>, A: App, R: Sync>(
    group: &'static Group<A>,
    commands: &[&'static Command<A, R>],
    runs: &Arc<dyn Runs<A, R>>,
) -> Node<P, M> {
    let names = commands.iter().flat_map(|command| command.names);
    let words: BTreeSet<_> = names.filter_map(|name| name.split(' ').next()).collect();
    let nameless = nameless(commands.iter().copied());
    let (run, suggests) = (Arc::clone(runs), Arc::clone(runs));
    Node::argument(LINE, ArgType::GreedyString)
        .executes(move |_, ctx, invocation| {
            let line = invocation.string(LINE).unwrap_or_default();
            let source = Source::of(invocation);
            match nameless {
                Some(command) => run.run(command, line, source, ctx)?,
                None => run.run_in(group, line, source, ctx)?,
            }
            Ok(1)
        })
        .suggests(move |_, _, request| {
            whole_lines(request, |line, source| {
                let mut found = suggests.suggest_in(group, line, source);
                if found.start == 0 {
                    // The server suggests these itself.
                    found.texts.retain(|text| !words.contains(text.as_str()));
                }
                found
            })
        })
}

/// Suggestions for the argument the server knows. Players get none here if they get them from the
/// event.
fn whole_lines(
    request: &SuggestRequest<'_>,
    suggest: impl FnOnce(&str, Source) -> Suggestions,
) -> Result<Vec<String>> {
    let source = Source::new(request.sender(), request.world(), request.position());
    if SUGGEST_BY_EVENT && matches!(source.sender, Sender::Player(_)) {
        return Ok(Vec::new());
    }
    let found = suggest(request.remaining(), source);
    request.set_start(found.start)?;
    Ok(found.texts)
}

fn node<P: Send + 'static, M: Mode<P>, A: App, R: Sync>(
    name: &str,
    command: &'static Command<A, R>,
    runs: &Arc<dyn Runs<A, R>>,
) -> Node<P, M> {
    let node = open_node(name, command, runs);
    // The server would refuse whom the command itself may let through.
    if command.asks_itself {
        node
    } else {
        node.requires(command.permission)
    }
}

/// A command that the server lets everybody type; the command refuses.
fn open_node<P: Send + 'static, M: Mode<P>, A: App, R: Sync>(
    name: &str,
    command: &'static Command<A, R>,
    runs: &Arc<dyn Runs<A, R>>,
) -> Node<P, M> {
    let run = |line: fn(&Invocation<'_>) -> String| {
        let runs = Arc::clone(runs);
        move |_: M::This<'_>, ctx: &Ctx<'_>, invocation: &Invocation<'_>| {
            runs.run(command, &line(invocation), Source::of(invocation), ctx)?;
            Ok(1)
        }
    };
    let suggests = Arc::clone(runs);
    let line = Node::argument(LINE, ArgType::GreedyString)
        .executes(run(|invocation| {
            invocation.string(LINE).unwrap_or_default().to_owned()
        }))
        .suggests(move |_, _, request| {
            whole_lines(request, |line, source| {
                suggests.suggest(command, line, source)
            })
        });
    Node::literal(name)
        .executes(run(|_| String::new()))
        .then(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use soulkit::command::spec::{Familiar, Slashes, roots};

    struct Zoo;
    impl App for Zoo {
        type Own = ();
        type Effect = ();
    }

    const GROUP: Group<Zoo> = Group::new(&["zoo"]);
    static FEED: Command<Zoo, ()> = Command::with(&["feed"], "zoo.feed", ());
    static WASH: Command<Zoo, ()> = Command::with(&["wash"], "zoo.wash", ()).within(&GROUP);
    static LOOK: Command<Zoo, ()> = Command::with(&["look"], "zoo.look", ()).for_everybody();
    static ALSO: Command<Zoo, ()> = Command::with(&["also"], "zoo.feed", ()).for_everybody();

    #[test]
    fn a_line_is_found_by_its_first_word() {
        let all = [&FEED, &WASH].into_iter();
        let roots = roots(all, Familiar::With, Slashes::AsNamed);
        let found = |line: &str| {
            let (_, root, start) = find(&roots, line)?;
            let (command, at) = root.command(&line[start..])?;
            Some((command.names[0], start + at))
        };
        assert_eq!(found("/zoo wash cat"), Some(("wash", 10)));
        assert_eq!(found("/zoo wash"), None);
        assert_eq!(found("hello"), None);
        assert!(is_same(&roots["zoo"], &roots["zoo"]) && !is_same(&roots["zoo"], &roots["feed"]));
    }

    #[test]
    fn everybody_has_a_permission_only_if_all_its_commands_say_so() {
        let all = [&FEED, &WASH, &LOOK, &ALSO].into_iter();
        let names = Names::new(roots(all, Familiar::With, Slashes::AsNamed));
        assert_eq!(
            names.permissions(),
            [("zoo.feed", false), ("zoo.wash", false), ("zoo.look", true)].into()
        );
    }
}
