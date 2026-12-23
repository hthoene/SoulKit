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
//!     fn enable(&mut self, _: &Ctx<'_>) -> Result<()> {
//!         self.names.keep_ours()
//!     }
//! }
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Arc, OnceLock};

use soulkit::command::run::Run;
use soulkit::command::spec::{Root, Roots};
use soulkit::command::suggest::Suggestions;
use soulkit::command::{App, Command, Group, Sender};
use soulkit::pos::BlockPos;
use soulshale_plugin::{
    ArgType, Command as Node, Ctx, Load, Mode, PermissionDefault, Result, Text, WorldHandle, event,
    raw,
};

use crate::target::SUGGEST_BY_EVENT;
use crate::worlds;

/// The name of the one argument the server knows: everything behind the command.
const LINE: &str = "arguments";

/// Who typed a line and where it runs.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Source {
    /// Who it is.
    pub sender: Sender,
    /// The place of a sender that is no player; players move, so they are asked.
    pub place: Option<(WorldHandle, BlockPos)>,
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
        Self { sender, place }
    }
}

impl Source {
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
        };
        Self { sender, place }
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
}

/// The first words a plugin answers to.
pub struct Names<A: App, R: 'static = Run<A>> {
    roots: Roots<A, R>,
    /// Those the server gave us.
    ours: OnceLock<BTreeSet<String>>,
}

impl<A: App, R> fmt::Debug for Names<A, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.roots.keys()).finish()
    }
}

impl<A: App, R: Sync> Names<A, R> {
    /// These first words, see [`roots`](soulkit::command::spec::roots).
    pub const fn new(roots: Roots<A, R>) -> Self {
        Self {
            roots,
            ours: OnceLock::new(),
        }
    }

    /// Registers permissions, by default for operators, commands and suggestions. The server
    /// skips names another plugin has.
    pub fn register<P: Send + 'static, M: Mode<P>>(
        self: &Arc<Self>,
        load: &mut Load<P, M>,
        runs: &Arc<impl Runs<A, R>>,
    ) -> Result<()> {
        let runs: Arc<dyn Runs<A, R>> = Arc::clone(runs) as _;
        for node in self.permissions() {
            load.permission(node, PermissionDefault::Op)?;
        }
        for (name, root) in &self.roots {
            load.command(match root {
                Root::Command(command) => node(name, command, &runs),
                Root::Group(group, commands) => group_node(name, group, commands, &runs),
            })?;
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

    fn permissions(&self) -> BTreeSet<&'static str> {
        let nodes = self.roots.values().flat_map(|root| match root {
            Root::Command(command) => vec![command.permission],
            Root::Group(_, commands) => commands.iter().map(|c| c.permission).collect(),
        });
        nodes.collect()
    }

    /// Finds out which names the server gave us, so that we do not answer for another plugin.
    /// Belongs into `enable`; until then there are no suggestions from the event.
    pub fn keep_ours(&self) -> Result<()> {
        let names = raw::strings(|text| {
            raw::commands::server_commands(&mut |command| {
                text(&command.name);
                text(&command.permission);
            })
        })?;
        let (names, _) = names.as_chunks();
        let given: BTreeMap<_, _> = names.iter().map(|[name, node]| (name, node)).collect();
        // The server does not say whose a command is; its permission tells them apart.
        let is_ours = |(name, root): &(&String, &Root<A, R>)| {
            let permission = match root {
                Root::Command(command) if !command.asks_itself => command.permission,
                _ => "",
            };
            given.get(name).is_some_and(|given| *given == permission)
        };
        let ours = self.roots.iter().filter(is_ours);
        let ours = ours.map(|(name, _)| name.clone()).collect();
        self.ours.get_or_init(|| ours);
        Ok(())
    }

    /// The command a line runs, and where its arguments start. The line has its slash.
    fn find(&self, line: &str) -> Option<(&'static Command<A, R>, usize)> {
        let (first, rest) = line.strip_prefix('/')?.split_once(' ')?;
        if !self.ours.get()?.contains(first) {
            return None;
        }
        let (command, start) = self.roots.get(first)?.command(rest)?;
        Some((command, line.len() - rest.len() + start))
    }

    /// Suggests how a line with one of our commands can go on.
    fn complete(&self, runs: &dyn Runs<A, R>, event: &mut event::TabCompleteEvent<'_>) {
        let line = event.line();
        let Some((command, start)) = self.find(line) else {
            return;
        };
        let source = Source {
            sender: Sender::Player(event.player().to_u128()),
            place: None,
        };
        let found = runs.suggest(command, line.get(start..).unwrap_or_default(), source);
        if let (false, Ok(start)) = (found.texts.is_empty(), u32::try_from(start + found.start)) {
            event.set_start(start);
            event.set_suggestions(&Text::json(found.json()));
        }
    }
}

fn group_node<P: Send + 'static, M: Mode<P>, A: App, R: Sync>(
    name: &str,
    group: &'static Group<A>,
    commands: &[&'static Command<A, R>],
    runs: &Arc<dyn Runs<A, R>>,
) -> Node<P, M> {
    let list = Arc::clone(runs);
    let root = Node::literal(name).executes(move |_, ctx, invocation| {
        let source = Source::new(
            invocation.sender(),
            invocation.world(),
            invocation.position(),
        );
        list.list(group, source, ctx)?;
        Ok(1)
    });
    commands.iter().fold(root, |root, command| {
        let nodes = command.names.iter().map(|name| node(name, command, runs));
        nodes.fold(root, Node::then)
    })
}

fn node<P: Send + 'static, M: Mode<P>, A: App, R: Sync>(
    name: &str,
    command: &'static Command<A, R>,
    runs: &Arc<dyn Runs<A, R>>,
) -> Node<P, M> {
    let run = |line: fn(&soulshale_plugin::Invocation<'_>) -> String| {
        let runs = Arc::clone(runs);
        move |_: M::This<'_>, ctx: &Ctx<'_>, invocation: &soulshale_plugin::Invocation<'_>| {
            let source = Source::new(
                invocation.sender(),
                invocation.world(),
                invocation.position(),
            );
            runs.run(command, &line(invocation), source, ctx)?;
            Ok(1)
        }
    };
    let suggests = Arc::clone(runs);
    let line = Node::argument(LINE, ArgType::GreedyString)
        .executes(run(|invocation| {
            invocation.string(LINE).unwrap_or_default().to_owned()
        }))
        .suggests(move |_, _, request| {
            let source = Source::new(request.sender(), request.world(), request.position());
            if SUGGEST_BY_EVENT && matches!(source.sender, Sender::Player(_)) {
                return Ok(Vec::new());
            }
            // The server puts these in place of all arguments, so they begin with those typed.
            let line = request.remaining();
            let found = suggests.suggest(command, line, source);
            let typed = line.get(..found.start).unwrap_or_default();
            let texts = found.texts.iter().map(|text| format!("{typed}{text}"));
            Ok(texts.collect())
        });
    let node = Node::literal(name)
        .executes(run(|_| String::new()))
        .then(line);
    // The server would refuse whom the command itself may let through.
    if command.asks_itself {
        node
    } else {
        node.requires(command.permission)
    }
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

    #[test]
    fn a_line_is_ours_only_with_a_name_we_were_given() {
        let all = [&FEED, &WASH].into_iter();
        let names = Names::new(roots(all, Familiar::With, Slashes::AsNamed));
        assert_eq!(names.permissions(), ["zoo.feed", "zoo.wash"].into());
        let found = |line: &str| names.find(line).map(|(c, start)| (c.names[0], start));
        assert_eq!(found("/feed cat"), None);
        names.ours.set(["zoo".to_owned()].into()).unwrap();
        assert_eq!(found("/feed cat"), None);
        assert_eq!(found("/zoo wash cat"), Some(("wash", 10)));
        assert_eq!(found("/zoo wash"), None);
        assert_eq!(found("hello"), None);
    }
}
