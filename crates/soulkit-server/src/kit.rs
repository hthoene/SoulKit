//! A plugin's commands, texts and data tied together.

use std::cell::OnceCell;
use std::fmt;
use std::sync::{Arc, OnceLock};

use soulkit::command::run::{self, Outcome};
use soulkit::command::spec::{Familiar, Slashes, all, roots};
use soulkit::command::suggest::Suggestions;
use soulkit::command::{
    About, App, Caller, Command, Commands, Group, OnlinePlayer, Sender, caller::View,
    caller::WorldName, help,
};
use soulkit::files::Problem;
use soulkit::message::{Message, Tone};
use soulkit::pos::BlockPos;
use soulkit::texts;
use soulshale_plugin::{
    Ctx, Load, Location, Mode, Player, Result, Uuid, WorldHandle, data_dir, info, plugins,
    scheduler, server, warn,
};

use crate::register::{Names, Runs, Source};
use crate::texts::Texts;
use crate::{target, worlds};

/// An effect of a command that is any call into the server; what it answers is shown to the
/// sender. For plugins that do not need their effects as data. [`act`] makes one.
pub type Act = Box<dyn FnOnce(&Here<'_>) -> Result<Vec<Message>> + Send>;

/// The outcome of a command that calls the server.
///
/// ```
/// use soulkit::command::{App, Command};
/// use soulkit_server::sdk::server;
/// use soulkit_server::{Act, act};
///
/// struct Hello;
/// impl App for Hello {
///     type Own = ();
///     type Effect = Act;
/// }
///
/// const SHOUT: Command<Hello> = Command::new(&["shout"], "hello.shout", |_, call| {
///     let line = call.line().to_owned();
///     Ok(act(move |_| {
///         server::broadcast(line)?;
///         Ok(Vec::new())
///     }))
/// });
/// ```
pub fn act<A: App<Effect = Act>>(
    act: impl FnOnce(&Here<'_>) -> Result<Vec<Message>> + Send + 'static,
) -> Outcome<A> {
    let act: Act = Box::new(act);
    Outcome::Own(act)
}

type Own<A> = Box<dyn Fn(Sender) -> <A as App>::Own + Send + Sync>;
type Perform<A> =
    Box<dyn Fn(<A as App>::Effect, &Ask<'_, A>) -> Result<Vec<Message>> + Send + Sync>;

/// A plugin's commands, texts and data tied together. See the example of the [crate].
pub struct Kit<A: App> {
    shared: Arc<Shared<A>>,
    commands: Commands<A>,
    familiar: Familiar,
    slashes: Slashes,
    names: OnceLock<Arc<Names<A>>>,
}

struct Shared<A: App> {
    id: &'static str,
    texts: Arc<Texts>,
    own: Own<A>,
    perform: Perform<A>,
}

impl<A: App> fmt::Debug for Kit<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Kit")
            .field("id", &self.shared.id)
            .field("names", &self.names)
            .finish_non_exhaustive()
    }
}

impl<A: App<Effect = Act>> Kit<A> {
    /// A plugin whose effects are calls into the server: its id, its commands and what they may
    /// use, made once per typed line when it is first asked for.
    pub fn new(
        id: &'static str,
        commands: Commands<A>,
        own: impl Fn(Sender) -> A::Own + Send + Sync + 'static,
    ) -> Self {
        Self::with(id, commands, own, |act, ask| act(&ask.here()))
    }
}

impl<A: App> Kit<A> {
    /// A plugin with effects of its own, and the function that carries them out. What it answers
    /// is shown to the sender.
    pub fn with(
        id: &'static str,
        commands: Commands<A>,
        own: impl Fn(Sender) -> A::Own + Send + Sync + 'static,
        perform: impl Fn(A::Effect, &Ask<'_, A>) -> Result<Vec<Message>> + Send + Sync + 'static,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                id,
                texts: Arc::new(Texts::new(id)),
                own: Box::new(own),
                perform: Box::new(perform),
            }),
            commands,
            familiar: Familiar::With,
            slashes: Slashes::AsNamed,
            names: OnceLock::new(),
        }
    }

    /// Whether it answers to the names that can be switched off; it does unless told otherwise.
    #[must_use]
    pub const fn familiar(mut self, familiar: Familiar) -> Self {
        self.familiar = familiar;
        self
    }

    /// Whether `/warp` also answers to `//warp`; it does not unless told otherwise.
    #[must_use]
    pub const fn slashes(mut self, slashes: Slashes) -> Self {
        self.slashes = slashes;
        self
    }

    /// Registers texts, permissions, commands and suggestions. Belongs into `load`.
    pub fn load<P: Send + 'static, M: Mode<P>>(&self, load: &mut Load<P, M>) -> Result<()> {
        self.shared.texts.register_own()?;
        self.log(&self.shared.read_texts());
        let roots = roots(all(self.commands), self.familiar, self.slashes);
        let names = self.names.get_or_init(|| Arc::new(Names::new(roots)));
        let runner = Runner {
            shared: Arc::clone(&self.shared),
            commands: self.commands,
        };
        names.register(load, &Arc::new(runner))
    }

    /// Finds out which names the server gave the plugin. Belongs into `enable`.
    pub fn enable(&self) -> Result<()> {
        self.names.get().map_or(Ok(()), |names| names.keep_ours())
    }

    /// The plugin's texts.
    pub fn texts(&self) -> &Arc<Texts> {
        &self.shared.texts
    }

    /// Tells somebody something; what is for no player goes to the log.
    pub fn send(&self, to: Sender, lines: Vec<Message>) {
        self.shared.reply(to).send(lines);
    }

    /// Writes problems to the log.
    pub fn log(&self, problems: &[Problem]) {
        for problem in problems {
            warn!("{}", self.shared.texts.plain(&problem.message()));
        }
    }
}

impl<A: App> Shared<A> {
    fn reply(&self, to: Sender) -> Reply {
        Reply {
            to,
            texts: Arc::clone(&self.texts),
        }
    }

    /// Reads the texts an admin has changed. Touches files.
    fn read_texts(&self) -> Vec<Problem> {
        let failed = |error| Problem::of("lang", Message::text(format!("{error}")));
        let folder = match data_dir() {
            Ok(folder) => folder.join("lang"),
            Err(error) => return vec![failed(error)],
        };
        let (changed, mut problems) = texts::load(&folder);
        match self.texts.change(&changed) {
            Ok(unknown) => problems.extend(unknown),
            Err(error) => problems.push(failed(error)),
        }
        problems
    }

    /// Does what a command answered.
    fn carry_out(self: &Arc<Self>, outcome: Outcome<A>, ask: &Ask<'_, A>) -> Result<()> {
        match outcome {
            Outcome::Reply(lines) => ask.later().send(lines),
            Outcome::Own(effect) => ask.later().send((self.perform)(effect, ask)?),
            Outcome::Later(job) => {
                let (shared, source) = (Arc::clone(self), ask.source);
                scheduler::run_async(move || {
                    let ask = Ask::new(&shared, source, None);
                    if let Err(error) = shared.carry_out(run::go_on(job, &ask), &ask) {
                        let error = error
                            .message()
                            .map_or_else(|| error.to_string(), str::to_owned);
                        ask.later()
                            .send(vec![Message::text(error).tone(Tone::Error)]);
                    }
                })?;
            }
            // There is no other in this version.
            _ => {}
        }
        Ok(())
    }
}

/// Runs the commands of a [`Kit`].
struct Runner<A: App> {
    shared: Arc<Shared<A>>,
    commands: Commands<A>,
}

impl<A: App> Runs<A> for Runner<A> {
    fn run(
        &self,
        command: &'static Command<A>,
        line: &str,
        source: Source,
        ctx: &Ctx<'_>,
    ) -> Result<()> {
        let ask = Ask::new(&self.shared, source, Some(ctx));
        self.shared.carry_out(run::run(command, line, &ask), &ask)
    }

    fn list(&self, group: &'static Group<A>, source: Source, ctx: &Ctx<'_>) -> Result<()> {
        let ask = Ask::new(&self.shared, source, Some(ctx));
        ask.later().send(help::group(group, self.commands, &ask));
        Ok(())
    }

    fn suggest(&self, command: &'static Command<A>, line: &str, source: Source) -> Suggestions {
        run::suggest(command, line, &Ask::new(&self.shared, source, None))
    }
}

/// The sender of a command on the server, as commands and effects see them.
pub struct Ask<'a, A: App> {
    shared: &'a Shared<A>,
    source: Source,
    ctx: Option<&'a Ctx<'a>>,
    own: OnceCell<A::Own>,
}

impl<A: App> fmt::Debug for Ask<'_, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ask")
            .field("source", &self.source)
            .field("ctx", &self.ctx)
            .finish_non_exhaustive()
    }
}

impl<'a, A: App> Ask<'a, A> {
    const fn new(shared: &'a Shared<A>, source: Source, ctx: Option<&'a Ctx<'a>>) -> Self {
        Self {
            shared,
            source,
            ctx,
            own: OnceCell::new(),
        }
    }

    /// The context of the callback; `None` in the background, after
    /// [`Outcome::Later`].
    pub const fn ctx(&self) -> Option<&'a Ctx<'a>> {
        self.ctx
    }

    /// For answers that come after the call.
    pub fn later(&self) -> Reply {
        self.shared.reply(self.source.sender)
    }

    fn here(&self) -> Here<'a> {
        Here {
            ctx: self.ctx,
            reply: self.later(),
        }
    }

    fn player(&self) -> Option<Player> {
        match self.source.sender {
            Sender::Player(uuid) => Some(Player::new(Uuid::from_u128(uuid))),
            _ => None,
        }
    }

    /// Where a player is and looks. On their owner that is now, elsewhere what their world told
    /// at the end of its last tick, which is nothing right after they have joined.
    fn body(&self) -> Option<Location> {
        let player = self.player()?;
        let exact = self
            .ctx
            .map(|ctx| ctx.player(player.uuid()).entity().location());
        if let Some(Ok(at)) = exact {
            return Some(at);
        }
        let at = player.position().ok()?;
        Some(Location {
            world: at.world,
            pos: at.pos,
            yaw: at.yaw,
            pitch: at.pitch,
        })
    }

    fn place(&self) -> Option<(WorldHandle, BlockPos)> {
        match self.source.sender {
            Sender::Player(_) => self.body().map(|at| (at.world, worlds::block(at.pos))),
            _ => self.source.place,
        }
    }
}

impl<A: App> Caller<A> for Ask<'_, A> {
    fn sender(&self) -> Sender {
        self.source.sender
    }

    fn may(&self, node: &str) -> bool {
        // The console may do everything, and so may others once the plugin serves them.
        self.player()
            .is_none_or(|player| player.has_permission(node).unwrap_or(false))
    }

    fn position(&self) -> Option<BlockPos> {
        self.place().map(|(_, at)| at)
    }

    fn view(&self) -> Option<View> {
        let at = self.body()?;
        Some(View {
            yaw: at.yaw,
            pitch: at.pitch,
        })
    }

    fn world(&self) -> Option<String> {
        let (world, _) = self.place()?;
        worlds::name(soulshale_plugin::World(world)).map(|world| world.id)
    }

    fn worlds(&self) -> Vec<WorldName> {
        worlds::all()
    }

    fn players(&self) -> Vec<OnlinePlayer> {
        let players = Player::online().unwrap_or_default().into_iter();
        let named = players.filter_map(|player| {
            Some(OnlinePlayer {
                id: player.uuid().to_u128(),
                name: player.name().ok()?,
            })
        });
        named.collect()
    }

    fn own(&self) -> &A::Own {
        self.own
            .get_or_init(|| (self.shared.own)(self.source.sender))
    }

    fn about(&self) -> About {
        let mut plugins = plugins().unwrap_or_default().into_iter();
        let version = plugins.find(|(id, _)| id == self.shared.id);
        let server = server::version().map(|server| {
            format!(
                "{} {} for Minecraft {}",
                server.software, server.software_version, server.game
            )
        });
        About {
            version: version.map_or_else(String::new, |(_, version)| version),
            format: target::FORMAT,
            server: server.unwrap_or_default(),
        }
    }

    fn reload_texts(&self) -> Vec<Problem> {
        self.shared.read_texts()
    }
}

/// Where an [`Act`] runs.
#[derive(Debug)]
pub struct Here<'a> {
    ctx: Option<&'a Ctx<'a>>,
    reply: Reply,
}

impl<'a> Here<'a> {
    /// The context of the callback; `None` in the background, after
    /// [`Outcome::Later`].
    pub const fn ctx(&self) -> Option<&'a Ctx<'a>> {
        self.ctx
    }

    /// Who typed the command.
    pub const fn sender(&self) -> Sender {
        self.reply.to
    }

    /// For answers that come after the call, such as from a task.
    pub fn later(&self) -> Reply {
        self.reply.clone()
    }
}

/// Answers somebody, now or later and from any thread.
#[derive(Clone, Debug)]
pub struct Reply {
    to: Sender,
    texts: Arc<Texts>,
}

impl Reply {
    /// Shows them lines; what is for no player goes to the log.
    pub fn send(&self, lines: Vec<Message>) {
        for line in lines {
            if let Sender::Player(uuid) = self.to {
                let uuid = Uuid::from_u128(uuid);
                // Fails only when the player has left.
                let _ = Player::new(uuid).send(self.texts.text(&line, Some(uuid)));
            } else {
                info!("{}", self.texts.plain(&line));
            }
        }
    }
}
