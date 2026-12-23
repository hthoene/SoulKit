//! Runs commands: checks the sender, reads the line and turns failures into messages.
//!
//! A command answers with what shall happen instead of calling the server, so it is tested
//! without one. `soulkit-server` carries the answer out.

use std::fmt::{Debug, Formatter};

use super::App;
use super::args::Reader;
use super::caller::{About, Caller, Sender};
use super::fault::Fault;
use super::help;
use super::spec::{Command, SenderKind};
use super::suggest::{self, Suggestions};
use crate::message::{Message, Tone};
use crate::pos::BlockPos;

/// What a command runs: it reads its arguments and answers.
pub type Run<A> = fn(&mut Reader<'_, A>, &Call<'_, A>) -> Answer<A>;

/// How a command ends.
pub type Answer<A> = Result<Outcome<A>, Failure>;

/// Work off the tick: files, long computing, looking up players who are not there. It answers
/// like a command, so what it finds out can still be a fault or lead to an effect.
pub type Job<A> = Box<dyn FnOnce(&dyn Caller<A>) -> Answer<A> + Send>;

/// What a command wants to happen.
#[non_exhaustive]
pub enum Outcome<A: App> {
    /// Answer the sender, one message per line.
    Reply(Vec<Message>),
    /// Work off the tick and go on with what that answers.
    Later(Job<A>),
    /// What only this plugin has.
    Own(A::Effect),
}

impl<A: App> Outcome<A> {
    /// Works off the tick and goes on with what that answers.
    pub fn later(job: impl FnOnce(&dyn Caller<A>) -> Answer<A> + Send + 'static) -> Self {
        Self::Later(Box::new(job))
    }
}

impl<A: App> Debug for Outcome<A> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Reply(lines) => f.debug_tuple("Reply").field(lines).finish(),
            Self::Later(_) => f.write_str("Later"),
            Self::Own(_) => f.write_str("Own"),
        }
    }
}

impl<A: App> From<Message> for Outcome<A> {
    fn from(line: Message) -> Self {
        Self::Reply(vec![line])
    }
}

impl<A: App> From<Vec<Message>> for Outcome<A> {
    fn from(lines: Vec<Message>) -> Self {
        Self::Reply(lines)
    }
}

/// Why a command does nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Failure {
    /// Something is wrong with the typed line.
    Typed(Fault),
    /// Something else is wrong; the message says what to do.
    Refused(Message),
}

impl From<Fault> for Failure {
    fn from(fault: Fault) -> Self {
        Self::Typed(fault)
    }
}

impl From<Message> for Failure {
    fn from(message: Message) -> Self {
        Self::Refused(message)
    }
}

/// What a command gets besides its arguments: the sender, with an error for the player where
/// something can be missing.
pub struct Call<'a, A: App> {
    caller: &'a dyn Caller<A>,
    command: &'static Command<A>,
    line: &'a str,
}

impl<A: App> Debug for Call<'_, A> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Call")
            .field("command", &self.command)
            .field("line", &self.line)
            .finish_non_exhaustive()
    }
}

impl<'a, A: App> Call<'a, A> {
    /// Everything else about the sender.
    pub const fn caller(&self) -> &'a dyn Caller<A> {
        self.caller
    }

    /// The command that runs.
    pub const fn command(&self) -> &'static Command<A> {
        self.command
    }

    /// Everything behind the name of the command, as typed.
    pub const fn line(&self) -> &'a str {
        self.line
    }

    /// What the plugin's commands may use.
    pub fn own(&self) -> &'a A::Own {
        self.caller.own()
    }

    /// Who runs the command.
    pub fn sender(&self) -> Sender {
        self.caller.sender()
    }

    /// The player who runs the command, by UUID.
    pub fn player(&self) -> Result<u128, Message> {
        match self.sender() {
            Sender::Player(id) => Ok(id),
            _ => Err(Message::new("common.players-only")),
        }
    }

    /// Whether the sender has a permission.
    pub fn may(&self, node: &str) -> bool {
        self.caller.may(node)
    }

    /// The block the sender stands in.
    pub fn position(&self) -> Result<BlockPos, Message> {
        let position = self.caller.position();
        position.ok_or_else(|| Message::new("common.no-position"))
    }

    /// The id of the world the command is about: the one a flag names, else the sender's.
    pub fn world(&self, named: Option<String>) -> Result<String, Message> {
        named
            .or_else(|| self.caller.world())
            .ok_or_else(|| Message::new("common.needs-world"))
    }

    /// Which build of the plugin runs where.
    pub fn about(&self) -> About {
        self.caller.about()
    }
}

/// Runs a command. `line` is everything behind its name. What went wrong is part of the answer.
pub fn run<A: App>(command: &'static Command<A>, line: &str, caller: &dyn Caller<A>) -> Outcome<A> {
    explained(attempt(command, line, caller), command, line)
}

fn attempt<A: App>(command: &'static Command<A>, line: &str, caller: &dyn Caller<A>) -> Answer<A> {
    admit(command, caller)?;
    let mut reader = Reader::new(command.params, line, caller)?;
    let call = Call {
        caller,
        command,
        line,
    };
    (command.run)(&mut reader, &call)
}

fn explained<A: App>(answer: Answer<A>, command: &'static Command<A>, line: &str) -> Outcome<A> {
    match answer {
        Err(failure) => Outcome::Reply(explain(command, line, &failure)),
        Ok(Outcome::Later(job)) => {
            let line = line.to_owned();
            Outcome::later(move |caller| Ok(explained(job(caller), command, &line)))
        }
        Ok(outcome) => outcome,
    }
}

/// Does the work of [`Outcome::Later`], off the tick, and gives what comes of it.
pub fn go_on<A: App>(job: Job<A>, caller: &dyn Caller<A>) -> Outcome<A> {
    job(caller).unwrap_or_else(|failure| {
        // `run` has explained its failures already; this one is from elsewhere.
        let what = match failure {
            Failure::Typed(fault) => fault.what,
            Failure::Refused(message) => message,
        };
        what.tone(Tone::Error).into()
    })
}

/// Whether the sender may run a command; if not, what they are told.
pub fn admit<A: App, R>(command: &Command<A, R>, caller: &dyn Caller<A>) -> Result<(), Message> {
    match caller.sender() {
        Sender::Console | Sender::Player(_) => {
            if !command.is_shown(|node| caller.may(node)) {
                return Err(Message::new("common.unknown-command"));
            }
        }
        sender => {
            if !A::serves(sender, caller.own()) {
                return Err(Message::new("common.not-served"));
            }
        }
    }
    let is_player = matches!(caller.sender(), Sender::Player(_));
    if command.sender == SenderKind::Player && !is_player {
        return Err(Message::new("common.players-only"));
    }
    Ok(())
}

/// A failure as the sender sees it; for a fault with the marked line and the usage.
pub fn explain<A: App, R>(command: &Command<A, R>, line: &str, failure: &Failure) -> Vec<Message> {
    match failure {
        Failure::Refused(message) => vec![message.clone().tone(Tone::Error)],
        Failure::Typed(fault) => vec![
            fault.what.clone().tone(Tone::Error),
            fault.mark(&command.typed(), line),
            Message::new("common.usage")
                .arg(help::usage(command))
                .tone(Tone::Error),
        ],
    }
}

/// What can stand at the end of a line, for somebody who may use the command. `line` is
/// everything behind its name.
pub fn suggest<A: App, R>(
    command: &Command<A, R>,
    line: &str,
    caller: &dyn Caller<A>,
) -> Suggestions {
    if command.is_shown(|node| caller.may(node)) {
        suggest::suggest(command.params, line, caller)
    } else {
        Suggestions::default()
    }
}

#[cfg(test)]
mod tests {
    use super::super::bare::Bare;
    use super::super::kind::{OneWorld, Whole};
    use super::super::spec::Commands;
    use super::super::{Required, Setting};
    use super::*;
    use crate::arguments;
    use crate::testing::{English, Somebody, Typed, type_line};

    arguments! {
        struct Input for Bare {
            count: u8 = Required(Whole(1, 9)),
            world: Option<String> = Setting('w', OneWorld),
        }
    }

    const FEED: Command<Bare> = Command::new(&["feed"], "zoo.feed", |given, call| {
        let input = Input::read(given)?;
        let world = call.world(input.world)?;
        Ok(match input.count {
            1 => Message::text(format!("fed in {world}")).into(),
            2 => Outcome::Own(7),
            3 => Outcome::later(|_| Err(Fault::new(0..1, Message::text("too late")).into())),
            _ => return Err(Message::text("too much").into()),
        })
    })
    .takes(Input::PARAMS);

    const PET: Command<Bare> = Command::new(&["pet"], "zoo.pet", |_, call| {
        if !call.may("zoo.pet.cat") {
            return Err(Message::text("not the cat").into());
        }
        Ok(vec![Message::text(call.player()?.to_string())].into())
    })
    .player()
    .asks_itself();

    const COMMANDS: Commands<Bare> = &[&[&FEED, &PET]];

    fn typed(line: &str, who: &Somebody<Bare>) -> Typed<Bare> {
        type_line(COMMANDS, line, who, &English::default())
    }

    #[test]
    fn a_command_answers_or_wants_something() {
        let anna = Somebody::player("");
        assert_eq!(
            typed("/feed 1", &anna).lines,
            ["fed in minecraft:overworld"]
        );
        assert_eq!(typed("/feed 2", &anna).effect, Some(7));
        assert_eq!(typed("/feed 4", &anna).lines, ["too much"]);
        let console = Somebody::console("");
        assert_eq!(typed("/feed 1 -w world_nether", &console).lines.len(), 1);
        assert!(typed("/feed 1", &console).lines[0].starts_with("Name a world"));
    }

    #[test]
    fn faults_show_place_and_usage_also_when_found_later() {
        let anna = Somebody::player("");
        assert_eq!(
            typed("/feed x", &anna).lines,
            [
                "Not a whole number.",
                "/feed x ← here",
                "Usage: /feed <count> [-w <world>]"
            ]
        );
        assert_eq!(
            typed("/feed 3", &anna).lines[..2],
            ["too late", "/feed 3 ← here"]
        );
    }

    #[test]
    fn permissions_are_asked_before_the_line_is_read() {
        let anna = Somebody::player("").without("zoo.feed").without("zoo.pet");
        assert_eq!(typed("/feed x", &anna).lines, ["Unknown command."]);
        assert_eq!(suggest(&FEED, "-", &anna), Suggestions::default());
        // This one asks itself.
        assert_eq!(typed("/pet", &anna).lines, ["1"]);
        let anna = anna.without("zoo.pet.cat");
        assert_eq!(typed("/pet", &anna).lines, ["not the cat"]);
    }

    #[test]
    fn only_the_plugin_lets_command_blocks_in() {
        let mut block = Somebody::console("");
        block.sender = Sender::Block(0, [1, 2, 3]);
        assert!(typed("/feed 2", &block).lines[0].contains("ommand blocks"));
        block.own = "blocks";
        // Permissions are not asked for.
        let mut block = block.without("zoo.feed");
        block.world = Some("minecraft:the_nether".to_owned());
        assert_eq!(typed("/feed 2", &block).effect, Some(7));
        assert!(typed("/pet", &block).lines[0].starts_with("Only players"));
    }
}
