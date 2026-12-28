//! A plugin's commands, texts and data tied together.

use std::cell::OnceCell;
use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::BuildHasher as _;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use soulkit::command::confirm::{Asked, Waiting};
use soulkit::command::players::{KnownPlayer, NoPlayer};
use soulkit::command::run::{self, Outcome};
use soulkit::command::spec::{Familiar, Slashes, all, name_also, roots};
use soulkit::command::suggest::{Suggestions, suggest_in};
use soulkit::command::{
    About, App, Caller, Command, Commands, Group, OnlinePlayer, Sender, caller::NoSelection,
    caller::View, caller::WorldName,
};
use soulkit::files::Problem;
use soulkit::message::{Message, Tone};
use soulkit::pos::BlockPos;
use soulkit_api::Value;
use soulshale_plugin::{
    Ctx, Error, LaterReply, Load, Mode, Owner, Result, Text, Uuid, data_dir, error, raw, scheduler,
};

use crate::api::BothForms;
use crate::register::{Names, Runs, Source};
use crate::texts::Texts;
use crate::who::{self, Who};
use crate::{target, trouble, worlds};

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

type Own<A> = Box<dyn Fn(&Source) -> <A as App>::Own + Send + Sync>;
type Perform<A> =
    Box<dyn Fn(<A as App>::Effect, &Ask<'_, A>) -> Result<Vec<Message>> + Send + Sync>;

/// Asks other plugins with an event of this plugin; what comes back is whether one refuses.
type Asks = Box<dyn Fn(Option<&Ctx<'_>>, &str) -> Result<bool> + Send + Sync>;

/// A plugin's commands, texts and data tied together. See the example of the [crate].
pub struct Kit<A: App> {
    shared: Arc<Shared<A>>,
    familiar: Familiar,
    slashes: Slashes,
    also: Vec<(&'static str, Vec<String>)>,
    names: OnceLock<Arc<Names<A>>>,
}

struct Shared<A: App> {
    id: &'static str,
    texts: Arc<Texts>,
    own: Own<A>,
    perform: Perform<A>,
    commands: Commands<A>,
    /// Commands that go on after somebody has agreed.
    waiting: Mutex<Waiting<A>>,
    /// The event commands ask with that has a second form, and its name.
    asks: OnceLock<(&'static str, Asks)>,
    started: Instant,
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
        Self::by_source(id, commands, move |source| own(source.sender), perform)
    }

    /// The same for a plugin whose commands hand on who has typed them, such as to a queue: `own`
    /// gets the whole [`Source`]. Its [`reply`](Source::reply) answers an RCON client as long as a
    /// copy is there, where a [`Sender`] alone only leads to the log.
    pub fn by_source(
        id: &'static str,
        commands: Commands<A>,
        own: impl Fn(&Source) -> A::Own + Send + Sync + 'static,
        perform: impl Fn(A::Effect, &Ask<'_, A>) -> Result<Vec<Message>> + Send + Sync + 'static,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                id,
                texts: Arc::new(Texts::new(id)),
                own: Box::new(own),
                perform: Box::new(perform),
                commands,
                waiting: Mutex::default(),
                asks: OnceLock::new(),
                started: Instant::now(),
            }),
            familiar: Familiar::With,
            slashes: Slashes::AsNamed,
            also: Vec::new(),
            names: OnceLock::new(),
        }
    }

    /// The name in front of answers, as the product writes it: `Zoo`. Without it the id stands
    /// there. A plugin with a setting for it calls [`Texts::use_name`] as well.
    #[must_use]
    pub fn named(self, name: &str) -> Self {
        self.shared.texts.use_name(name);
        self
    }

    /// What commands ask other plugins with this event goes out in both forms. One event for each
    /// plugin; the first counts.
    #[must_use]
    pub fn asks<E: Value + 'static>(self, event: BothForms<E>) -> Self {
        let asks: Asks = Box::new(move |ctx, lines| event.ask(ctx, lines));
        // The first counts.
        let _ = self.shared.asks.set((event.name(), asks));
        self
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

    /// Further names an admin has chosen for a first word, without the slash: with `warp` and
    /// `["go"]` it also answers to `/go`. A name the plugin has already, or another plugin, stays
    /// with it.
    #[must_use]
    pub fn also(mut self, name: &'static str, others: Vec<String>) -> Self {
        self.also.push((name, others));
        self
    }

    /// Registers texts, permissions, commands and suggestions, and learns which language players
    /// read. Belongs into `load`.
    pub fn load<P: Send + 'static, M: Mode<P>>(&self, load: &mut Load<P, M>) -> Result<()> {
        self.shared.texts.register_own()?;
        self.shared.texts.load(load)?;
        self.log(&self.shared.read_texts());
        let mut roots = roots(all(self.shared.commands), self.familiar, self.slashes);
        for (name, others) in &self.also {
            name_also(&mut roots, name, others);
        }
        let names = self.names.get_or_init(|| Arc::new(Names::new(roots)));
        let runner = Runner(Arc::clone(&self.shared));
        names.register(load, &Arc::new(runner))
    }

    /// Runs one of the plugin's commands as if a player had typed it, such as for a click in a
    /// menu: `line` is `/warp home`, whatever other plugins answer to that name. Permissions are
    /// asked as always. Runs where the player is.
    pub fn run(&self, line: &str, player: u128, ctx: &Ctx<'_>) -> Result<()> {
        let runner = Runner(Arc::clone(&self.shared));
        let source = Sender::Player(player).into();
        let names = self.names.get();
        names.map_or(Ok(()), |names| names.run(&runner, line, source, ctx))
    }

    /// The plugin's texts.
    pub fn texts(&self) -> &Arc<Texts> {
        &self.shared.texts
    }

    /// Tells somebody something; what is for no player goes to the log.
    pub fn send(&self, to: Sender, lines: Vec<Message>) {
        self.shared.texts.send(to, lines);
    }

    /// Writes problems to the log.
    pub fn log(&self, problems: &[Problem]) {
        self.shared.texts.log(problems);
    }
}

impl<A: App> Shared<A> {
    /// Reads the texts an admin has changed. Touches files.
    fn read_texts(&self) -> Vec<Problem> {
        match data_dir() {
            Ok(folder) => self.texts.read(&folder.join("lang")),
            Err(error) => vec![Problem::of("lang", Message::text(error.to_string()))],
        }
    }

    /// Does what a command answered.
    fn carry_out(self: &Arc<Self>, outcome: Outcome<A>, ask: &Ask<'_, A>) -> Result<()> {
        match outcome {
            Outcome::Reply(lines) => ask.later().send(lines),
            Outcome::Own(effect) => ask.later().send((self.perform)(effect, ask)?),
            Outcome::Later(job) => {
                let (shared, source) = (Arc::clone(self), ask.who.source().clone());
                scheduler::run_async(move || {
                    let ask = Ask::new(&shared, source, None);
                    shared.carry_out_alone(run::go_on(job, &ask), &ask);
                })?;
            }
            Outcome::Ask(asked) => self.ask(*asked, ask),
            Outcome::Confirm(number) => self.confirm(number, ask)?,
            // There is no other in this version.
            _ => {}
        }
        Ok(())
    }

    /// The same where no callback shows an error to the sender.
    fn carry_out_alone(self: &Arc<Self>, outcome: Outcome<A>, ask: &Ask<'_, A>) {
        if let Err(error) = self.carry_out(outcome, ask) {
            let error = error
                .message()
                .map_or_else(|| error.to_string(), str::to_owned);
            let error = Message::text(error).tone(Tone::Error);
            ask.later().send(vec![error]);
        }
    }

    fn waiting(&self) -> MutexGuard<'_, Waiting<A>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    /// Keeps a command until its question is answered, and asks it.
    fn ask(&self, asked: Asked<A>, ask: &Ask<'_, A>) {
        // Its keys are random and others each time.
        let asked = asked.drawn(RandomState::new().hash_one(self.now()));
        let (me, lines, told) = (ask.who.sender(), asked.lines(self.commands), asked.told());
        let by = asked.question().asked().cloned();
        let by = by.filter(|by| me != Sender::Player(by.id));
        if let Some(by) = &by
            && !who::online().iter().any(|player| player.id == by.id)
        {
            let gone = Message::new("common.no-player").tone(Tone::Error);
            return ask.later().send(vec![gone]);
        }
        let is_open = self.waiting().ask(me, asked, self.now());
        match by {
            None => ask.later().send(lines),
            Some(by) if is_open => {
                ask.later().send(told.into_iter().collect());
                self.texts.send(Sender::Player(by.id), lines);
            }
            Some(by) => {
                let busy = Message::new("common.confirm.busy").arg(by.name);
                ask.later().send(vec![busy.tone(Tone::Error)]);
            }
        }
    }

    /// Runs the command the sender has agreed to, as the one who typed it.
    fn confirm(self: &Arc<Self>, number: Option<u16>, ask: &Ask<'_, A>) -> Result<()> {
        let taken = self.waiting().take(ask.who.sender(), number, self.now());
        let refuse = |why: Message| ask.later().send(vec![why.tone(Tone::Error)]);
        let (asker, asked) = match taken {
            Ok(taken) => taken,
            Err(why) => {
                refuse(why);
                return Ok(());
            }
        };
        if asker == ask.who.sender() {
            return self.carry_out(asked.agreed(ask), ask);
        }
        let owner = match asker {
            Sender::Player(id) if !who::online().iter().any(|player| player.id == id) => {
                refuse(Message::new("common.confirm.gone"));
                return Ok(());
            }
            Sender::Player(id) => Owner::of_entity(Uuid::from_u128(id)),
            _ => Owner::Global,
        };
        let shared = Arc::clone(self);
        scheduler::run_on(owner, 0, move |ctx| {
            let ask = Ask::new(&shared, asker.into(), Some(ctx));
            shared.carry_out_alone(asked.agreed(&ask), &ask);
            Ok(())
        })?;
        ask.later()
            .send(vec![Message::new("common.confirm.agreed")]);
        Ok(())
    }
}

/// Runs the commands of a [`Kit`].
struct Runner<A: App>(Arc<Shared<A>>);

impl<A: App> Runs<A> for Runner<A> {
    fn run(
        &self,
        command: &'static Command<A>,
        line: &str,
        source: Source,
        ctx: &Ctx<'_>,
    ) -> Result<()> {
        let ask = Ask::new(&self.0, source, Some(ctx));
        self.0.carry_out(run::run(command, line, &ask), &ask)
    }

    fn list(&self, group: &'static Group<A>, source: Source, ctx: &Ctx<'_>) -> Result<()> {
        let ask = Ask::new(&self.0, source, Some(ctx));
        let outcome = run::run_alone(self.0.commands, group, &ask);
        self.0.carry_out(outcome, &ask)
    }

    fn suggest(&self, command: &'static Command<A>, line: &str, source: Source) -> Suggestions {
        run::suggest(command, line, &Ask::new(&self.0, source, None))
    }

    fn run_in(
        &self,
        group: &'static Group<A>,
        line: &str,
        source: Source,
        ctx: &Ctx<'_>,
    ) -> Result<()> {
        let ask = Ask::new(&self.0, source, Some(ctx));
        let outcome = run::run_in(self.0.commands, group, line, &ask);
        self.0.carry_out(outcome, &ask)
    }

    fn suggest_in(&self, group: &'static Group<A>, line: &str, source: Source) -> Suggestions {
        suggest_in(
            self.0.commands,
            group,
            line,
            &Ask::new(&self.0, source, None),
        )
    }
}

/// The sender of a command on the server, as commands and effects see them.
pub struct Ask<'a, A: App> {
    shared: &'a Shared<A>,
    who: Who<'a>,
    own: OnceCell<A::Own>,
}

impl<A: App> fmt::Debug for Ask<'_, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ask")
            .field("who", &self.who)
            .finish_non_exhaustive()
    }
}

impl<'a, A: App> Ask<'a, A> {
    fn new(shared: &'a Shared<A>, source: Source, ctx: Option<&'a Ctx<'a>>) -> Self {
        Self {
            shared,
            who: Who::new(source, ctx),
            own: OnceCell::new(),
        }
    }

    /// The context of the callback; `None` in the background, after
    /// [`Outcome::Later`].
    pub const fn ctx(&self) -> Option<&'a Ctx<'a>> {
        self.who.ctx()
    }

    /// For answers that come after the call. An RCON client waits for them until the last copy is
    /// dropped, at most 5 seconds.
    pub fn later(&self) -> Reply {
        self.who.source().reply(&self.shared.texts)
    }

    fn here(&self) -> Here<'a> {
        Here {
            ctx: self.ctx(),
            reply: self.later(),
        }
    }
}

impl<A: App> Caller<A> for Ask<'_, A> {
    fn sender(&self) -> Sender {
        self.who.sender()
    }

    fn attended(&self) -> Option<bool> {
        self.who.source().attended
    }

    fn may(&self, node: &str) -> bool {
        self.who.may(node)
    }

    fn position(&self) -> Option<BlockPos> {
        self.who.position()
    }

    fn view(&self) -> Option<View> {
        self.who.view()
    }

    fn world(&self) -> Option<String> {
        self.who.world()
    }

    fn worlds(&self) -> Vec<WorldName> {
        worlds::all()
    }

    fn players(&self) -> Vec<OnlinePlayer> {
        who::online()
    }

    fn player(&self, name: &str) -> Option<OnlinePlayer> {
        who::find(name)
    }

    fn select(&self, selector: &str) -> std::result::Result<Vec<OnlinePlayer>, NoSelection> {
        self.who.select(selector)
    }

    fn find_player(&self, name: &str) -> std::result::Result<KnownPlayer, NoPlayer> {
        who::known(name)
    }

    fn player_name(&self, id: u128) -> Option<String> {
        who::name(id)
    }

    fn own(&self) -> &A::Own {
        self.own
            .get_or_init(|| (self.shared.own)(self.who.source()))
    }

    fn about(&self) -> About {
        who::about(self.shared.id)
    }

    fn reload_texts(&self) -> Vec<Problem> {
        self.shared.read_texts()
    }

    fn is_refused(&self, event: &str, data: &[u8]) -> bool {
        let of = event.split_once(':').map(|(id, _)| id);
        let is_own = of == Some(self.shared.id);
        let both = self.shared.asks.get().filter(|(name, _)| *name == event);
        let refused = match (both, str::from_utf8(data)) {
            (Some((_, ask)), Ok(lines)) => ask(self.ctx(), lines),
            _ => raw::events::kind_of(event).and_then(|kind| match self.ctx() {
                Some(ctx) => fire(ctx, (kind, is_own), data),
                None => fire_from_afar((kind, is_own), data.to_vec()),
            }),
        };
        refused.unwrap_or_else(|error| {
            trouble::note("asking other plugins", &error);
            error!("other plugins are not asked about {event}: {error}");
            false
        })
    }
}

/// Fires an event; one of this plugin's own in its name, so that others know whom it comes from.
fn fire(ctx: &Ctx<'_>, (kind, is_own): (u32, bool), data: &[u8]) -> Result<bool> {
    if is_own {
        raw::events::publish(ctx, 0, kind, data)
    } else {
        ctx.fire(kind, data)
    }
}

/// Fires an event from the background, where there is no context, and waits for the answer.
fn fire_from_afar(event: (u32, bool), data: Vec<u8>) -> Result<bool> {
    let Some(patience) = target::PATIENCE else {
        return Ok(false);
    };
    let (answer, waits) = sync_channel(1);
    scheduler::run_on(Owner::Global, 0, move |ctx| {
        // Fails only if nobody waits any more.
        let _ = answer.send(fire(ctx, event, &data)?);
        Ok(())
    })?;
    waits
        .recv_timeout(patience)
        .map_err(|_| Error::msg("the server does not answer"))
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

    /// For answers that come after the call, such as from a task. An RCON client waits for them
    /// until the last copy is dropped, at most 5 seconds.
    pub fn later(&self) -> Reply {
        self.reply.clone()
    }
}

/// Answers somebody, now or later and from any thread.
#[derive(Clone, Debug)]
pub struct Reply {
    to: Sender,
    texts: Arc<Texts>,
    answer: Option<Arc<LaterReply>>,
}

impl Reply {
    pub(crate) fn to(source: &Source, texts: &Arc<Texts>) -> Self {
        Self {
            to: source.sender,
            texts: Arc::clone(texts),
            answer: source.answer.clone(),
        }
    }

    /// Shows them lines. An RCON client gets them with the answer to its command, as long as that
    /// waits; what is for nobody else goes to the log.
    pub fn send(&self, lines: Vec<Message>) {
        let Some(answer) = &self.answer else {
            return self.texts.send(self.to, lines);
        };
        for line in self.texts.plain_lines(lines) {
            // It logs by itself what it cannot send.
            let _ = answer.reply(&Text::plain(line));
        }
    }
}
