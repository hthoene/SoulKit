//! Runs commands: checks the sender, reads the line and turns failures into messages.
//!
//! A command answers with what shall happen instead of calling the server, so it is tested
//! without one. `soulkit-server` carries the answer out.

use std::fmt::{Debug, Formatter};

use super::App;
use super::args::Reader;
use super::caller::{About, Caller, Sender};
use super::confirm::{Agreement, Asked, Question};
use super::fault::Fault;
use super::help;
use super::kind::AnyKind;
use super::line::{Token, split};
use super::spec::{Command, Commands, Group, SenderKind, members, named, nameless};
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
    /// Keep the command until somebody has agreed to its question. A command gets there with
    /// [`Call::confirm`].
    Ask(Box<Asked<A>>),
    /// Agree to the question that is open for the sender, with its number if they have typed one.
    Confirm(Option<u16>),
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
            Self::Ask(asked) => f.debug_tuple("Ask").field(asked).finish(),
            Self::Confirm(number) => f.debug_tuple("Confirm").field(number).finish(),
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
    /// Somebody has to agree first.
    Confirm(Box<Question>),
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
    agreement: &'a Agreement,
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

    /// Goes on only if whoever has to has agreed to this question; otherwise the command ends here
    /// and runs again after the answer. See [`confirm`](super::confirm).
    pub fn confirm(&self, question: Question) -> Result<(), Failure> {
        self.agreement.confirm(question)
    }

    /// The same for a question that is only asked off the tick, in [`Outcome::Later`]. Taken after
    /// all questions that are asked before.
    pub fn agreement(&self) -> Agreement {
        self.agreement.clone()
    }

    /// Which build of the plugin runs where.
    pub fn about(&self) -> About {
        self.caller.about()
    }
}

/// Runs a command. `line` is everything behind its name. What went wrong is part of the answer.
pub fn run<A: App>(command: &'static Command<A>, line: &str, caller: &dyn Caller<A>) -> Outcome<A> {
    let said = Said {
        before: None,
        line: line.to_owned(),
        agreement: Agreement::default(),
    };
    said.run(command, caller)
}

/// The answer to a group typed without a command: that of [`Group::alone`], or a list of its
/// commands.
pub fn run_alone<A: App>(
    commands: Commands<A>,
    group: &'static Group<A>,
    caller: &dyn Caller<A>,
) -> Outcome<A> {
    let alone = group
        .alone
        .and_then(|name| named(members(commands, group), name));
    match alone {
        Some((command, _)) => run(command, "", caller),
        None => help::group(group, commands, caller).into(),
    }
}

/// Runs what stands behind the name of a group: the name of a command with its arguments, and in
/// front of it what the command is about, see [`Before`](super::Before). For lines the server
/// does not know a command in.
pub fn run_in<A: App>(
    commands: Commands<A>,
    group: &'static Group<A>,
    line: &str,
    caller: &dyn Caller<A>,
) -> Outcome<A> {
    let line = line.trim_start();
    let behind = |at: usize| line.get(at..).unwrap_or_default();
    let members = || members(commands, group);
    if let Some((command, end)) = named(members(), line) {
        return run(command, behind(end + 1), caller);
    }
    let tokens = split(line, A::BRACKETS);
    let Some(front) = tokens.first() else {
        return run_alone(commands, group, caller);
    };
    let all_of = |token: &Token<'_>| token.start..token.end();
    let unknown = |token| Fault::new(all_of(token), Message::new("common.unknown-command"));
    let start = tokens.get(1).map_or(line.len(), |token| token.start);
    let fault = match named(members(), behind(start)) {
        Some((command, _)) if admit(command, caller).is_err() => unknown(&tokens[1]),
        Some((command, _)) if command.before().is_none() => {
            Fault::new(all_of(front), Message::new("common.surplus"))
        }
        Some((command, end)) => {
            let said = Said {
                before: Some(front.raw.to_owned()),
                line: behind(start + end + 1).to_owned(),
                agreement: Agreement::default(),
            };
            return said.run(command, caller);
        }
        None => {
            if let Some(command) = nameless(members()) {
                return run(command, line, caller);
            }
            let kinds = members().filter_map(|command| command.before()?.shape.kind());
            let text = front.text();
            let fits = |kind: &dyn AnyKind<A>| kind.fits(&text, caller);
            match tokens.get(1) {
                _ if !{ kinds }.any(fits) => unknown(front),
                Some(name) => unknown(name),
                None => Fault::end(Message::new("common.missing").arg("command")),
            }
        }
    };
    let marked = fault.mark(&group.typed(), line);
    vec![fault.why(line), marked].into()
}

/// What somebody has typed for a command, and what has been agreed to since.
#[derive(Clone, Debug)]
pub(super) struct Said {
    /// What stands between the names of group and command.
    before: Option<String>,
    /// Everything behind the name.
    line: String,
    pub(super) agreement: Agreement,
}

impl Said {
    /// Whether the same was typed for the command.
    pub(super) fn is_same(&self, other: &Self) -> bool {
        (&self.before, &self.line) == (&other.before, &other.line)
    }

    pub(super) fn run<A: App>(
        self,
        command: &'static Command<A>,
        caller: &dyn Caller<A>,
    ) -> Outcome<A> {
        match self.attempt(command, caller) {
            Ok(answer) => self.explained(answer, command, caller),
            Err(fault) => Outcome::Reply(self.explain_before(command, &fault, caller)),
        }
    }

    /// A fault of what stands in front of the command is an error of its own.
    fn attempt<A: App>(
        &self,
        command: &'static Command<A>,
        caller: &dyn Caller<A>,
    ) -> Result<Answer<A>, Fault> {
        if let Err(refused) = admit(command, caller) {
            return Ok(Err(refused.into()));
        }
        let mut reader = match Reader::new(command.params, &self.line, caller) {
            Ok(reader) => reader,
            Err(fault) => return Ok(Err(fault.into())),
        };
        let before = self.before.as_deref().unwrap_or_default();
        if let Some(&before) = split(before, A::BRACKETS).first() {
            reader = reader.with_before(command.params, before);
        }
        let call = Call {
            caller,
            command,
            line: &self.line,
            agreement: &self.agreement.at_start(caller.sender()),
        };
        match (command.run)(&mut reader, &call) {
            Err(Failure::Typed(fault)) if reader.is_before(&fault) => Err(fault),
            answer => Ok(answer),
        }
    }

    fn explained<A: App>(
        self,
        answer: Answer<A>,
        command: &'static Command<A>,
        caller: &dyn Caller<A>,
    ) -> Outcome<A> {
        match answer {
            Err(Failure::Confirm(question)) => {
                Outcome::Ask(Box::new(Asked::new(command, self, *question)))
            }
            Err(failure) => Outcome::Reply(explain_typed(
                command,
                &self.typed(command),
                &self.line,
                &failure,
                Some(caller),
            )),
            Ok(Outcome::Later(job)) => {
                Outcome::later(move |caller| Ok(self.explained(job(caller), command, caller)))
            }
            Ok(outcome) => outcome,
        }
    }

    /// The command with what stands in front of its name.
    fn typed<A: App>(&self, command: &Command<A>) -> String {
        match (&self.before, command.group, command.names.first()) {
            (Some(before), Some(group), Some(name)) => {
                format!("{} {before} {name}", group.typed())
            }
            _ => command.typed(),
        }
    }

    fn explain_before<A: App>(
        &self,
        command: &Command<A>,
        fault: &Fault,
        caller: &dyn Caller<A>,
    ) -> Vec<Message> {
        let group = command.group.map_or(String::new(), Group::typed);
        let typed = format!("{} {}", self.typed(command), self.line);
        let line = typed.strip_prefix(&group).unwrap_or_default();
        faulty(command, &group, line.trim(), fault, Some(caller))
    }
}

/// Does the work of [`Outcome::Later`], off the tick, and gives what comes of it.
pub fn go_on<A: App>(job: Job<A>, caller: &dyn Caller<A>) -> Outcome<A> {
    job(caller).unwrap_or_else(|failure| {
        // `run` has explained its failures already; this one is from elsewhere.
        let what = match failure {
            Failure::Typed(fault) => fault.what,
            Failure::Refused(message) => message,
            Failure::Confirm(question) => question.why().clone(),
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
    explain_typed(command, &command.typed(), line, failure, None)
}

/// The same with the defaults that hold for the sender in the usage.
pub fn explain_to<A: App, R>(
    command: &Command<A, R>,
    line: &str,
    failure: &Failure,
    caller: &dyn Caller<A>,
) -> Vec<Message> {
    explain_typed(command, &command.typed(), line, failure, Some(caller))
}

fn explain_typed<A: App, R>(
    command: &Command<A, R>,
    typed: &str,
    line: &str,
    failure: &Failure,
    caller: Option<&dyn Caller<A>>,
) -> Vec<Message> {
    match failure {
        Failure::Refused(message) => vec![message.clone().tone(Tone::Error)],
        Failure::Typed(fault) => faulty(command, typed, line, fault, caller),
        Failure::Confirm(question) => vec![question.why().clone()],
    }
}

/// `typed` is what stands before the line the fault counts in.
fn faulty<A: App, R>(
    command: &Command<A, R>,
    typed: &str,
    line: &str,
    fault: &Fault,
    caller: Option<&dyn Caller<A>>,
) -> Vec<Message> {
    let usage = match caller {
        Some(caller) => help::usage_for(command, caller),
        None => help::usage(command),
    };
    vec![
        fault.why(line),
        fault.mark(typed, line),
        Message::new("common.usage").arg(usage),
    ]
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
    use super::super::kind::{self, OneWorld, Whole, Word};
    use super::super::spec::Commands;
    use super::super::{Before, Optional, Or, Required, Setting};
    use super::*;
    use crate::arguments;
    use crate::testing::{English, Somebody, Typed, check_random_lines, complete_line, type_line};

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

    #[test]
    fn a_group_alone_runs_the_command_it_names() {
        const FARM: Group<Bare> = Group::new(&["farm"]).alone("look");
        const LOOK: Command<Bare> = Command::new(&["look", "l"], "farm.look", |_, _| {
            Ok(Message::text("cows").into())
        })
        .within(&FARM);
        let typed =
            |who: &Somebody<Bare>| type_line(&[&[&LOOK]], "/farm", who, &English::default()).lines;
        let anna = Somebody::player("");
        assert_eq!(typed(&anna), ["cows"]);
        assert_eq!(typed(&anna.without("farm.look")), ["Unknown command."]);
    }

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
        assert!(typed("/feed 1", &console).lines[0].starts_with("Only players are in a world"));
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

    const ZOO: Group<Bare> = Group::new(&["zoo", "z"]);

    arguments! {
        struct Cleaned for Bare {
            pen: Option<u8> = Before(Whole(1, 9)),
            times: u8 = Or(Whole(1, 9), "1"),
        }
    }

    const CLEAN: Command<Bare> = Command::new(&["clean", "set clean"], "zoo.clean", |given, _| {
        let input = Cleaned::read(given)?;
        Ok(Message::text(format!("{:?} {}", input.pen, input.times)).into())
    })
    .within(&ZOO)
    .takes(Cleaned::PARAMS);

    arguments! {
        struct Food for Bare {
            food: String = Required(Word),
            pen: Option<u8> = Before(Whole(1, 9)),
        }
    }

    const SET_FOOD: Command<Bare> = Command::new(&["set food"], "zoo.food", |given, _| {
        let input = Food::read(given)?;
        let line = format!("{} for {:?}", input.food, input.pen);
        Ok(Outcome::later(move |_| Ok(Message::text(line).into())))
    })
    .within(&ZOO)
    .takes(Food::PARAMS);

    const SET: Command<Bare> = Command::new(&["set"], "zoo.set", |_, call| {
        Ok(Message::text(format!("set {}", call.line())).into())
    })
    .within(&ZOO)
    .takes(Words::PARAMS);

    arguments! {
        #[allow(dead_code, reason = "only its description is looked at")]
        struct Words for Bare {
            what: Option<String> = Optional(kind::Words),
        }
    }

    const ZOO_COMMANDS: Commands<Bare> = &[&[&CLEAN, &SET], &[&SET_FOOD]];

    #[test]
    fn an_argument_can_stand_in_front_of_the_command() {
        let anna = Somebody::player("");
        let typed = |line: &str| type_line(ZOO_COMMANDS, line, &anna, &English::default()).lines;
        assert_eq!(typed("/zoo 3 clean 5"), ["Some(3) 5"]);
        assert_eq!(typed("/z '3'  clean"), ["Some(3) 1"]);
        assert_eq!(typed("/zoo clean 5"), ["None 5"]);
        assert_eq!(typed("/zoo 3 set food hay"), ["hay for Some(3)"]);
        assert_eq!(CLEAN.syntax(), "/zoo [pen] clean [times=1]");
        assert_eq!(
            typed("/zoo 33 clean 5"),
            [
                "The number must be from 1 to 9.",
                "/zoo 33 ← here clean 5",
                "Usage: /zoo [pen] clean [times=1]"
            ]
        );
        assert_eq!(typed("/zoo 3 clean x")[1], "/zoo 3 clean x ← here");
        let refused = |line: &str| typed(line).join("; ");
        assert_eq!(
            refused("/zoo 3 set x"),
            "This is too much.; /zoo 3 ← here set x"
        );
        assert_eq!(refused("/zoo 3 fly"), "Unknown command.; /zoo 3 fly ← here");
        assert_eq!(refused("/zoo fly 3"), "Unknown command.; /zoo fly ← here 3");
        assert_eq!(
            refused("/zoo 3"),
            "Something is missing here: command.; /zoo 3 ← here"
        );
        let anna = Somebody::player("").without("zoo.clean");
        let answer = type_line(ZOO_COMMANDS, "/zoo 33 clean", &anna, &English::default());
        assert_eq!(answer.lines, ["Unknown command.", "/zoo 33 clean ← here"]);
    }

    #[test]
    fn names_can_have_two_words() {
        let anna = Somebody::player("");
        let typed = |line: &str| type_line(ZOO_COMMANDS, line, &anna, &English::default()).lines;
        assert_eq!(typed("/zoo set clean 5"), ["None 5"]);
        assert_eq!(typed("/zoo set clean"), ["None 1"]);
        assert_eq!(typed("/zoo set cleaner 5"), ["set cleaner 5"]);
        assert_eq!(typed("/zoo set"), ["set "]);
    }

    #[test]
    fn a_group_suggests_names_and_what_stands_in_front() {
        let offered = |line: &str, who: &Somebody<Bare>| complete_line(ZOO_COMMANDS, line, who);
        let anna = Somebody::player("");
        assert_eq!(offered("/zoo ", &anna), ["/zoo clean", "/zoo set"]);
        assert_eq!(offered("/zoo S", &anna), ["/zoo set"]);
        assert_eq!(
            offered("/zoo set ", &anna),
            ["/zoo set clean", "/zoo set food"]
        );
        assert_eq!(offered("/zoo 3 ", &anna), ["/zoo 3 clean", "/zoo 3 set"]);
        assert_eq!(offered("/zoo 3 set f", &anna), ["/zoo 3 set food"]);
        assert_eq!(offered("/zoo set food x ", &anna), Vec::<String>::new());
        let anna = anna.without("zoo.clean").without("zoo.set");
        assert_eq!(offered("/zoo ", &anna), ["/zoo set"]);
        assert_eq!(offered("/zoo 3 set ", &anna), ["/zoo 3 set food"]);
    }

    #[test]
    fn a_command_without_a_name_gets_the_other_lines() {
        const FARM: Group<Bare> = Group::new(&["farm"]);
        const FEED: Command<Bare> = Command::new(&["feed"], "farm.feed", |_, _| {
            Ok(Message::text("fed").into())
        })
        .within(&FARM);
        const ANIMAL: kind::Choice<u8> = kind::Choice(&[(&["cow"], 1), (&["ferret"], 2)]);
        arguments! {
            struct Called for Bare {
                animal: u8 = Required(ANIMAL),
                times: u8 = Or(Whole(1, 9), "1"),
            }
        }
        const CALL: Command<Bare> = Command::new(&[], "farm.call", |given, _| {
            let Called { animal, times } = Called::read(given)?;
            Ok(Message::text(format!("{animal} {times}")).into())
        })
        .within(&FARM)
        .takes(Called::PARAMS);
        const COMMANDS: Commands<Bare> = &[&[&FEED, &CALL]];

        let anna = Somebody::player("");
        let typed = |line: &str| type_line(COMMANDS, line, &anna, &English::default()).lines;
        assert_eq!(typed("/farm cow 3"), ["1 3"]);
        assert_eq!(typed("/farm ferret"), ["2 1"]);
        assert_eq!(typed("/farm feed"), ["fed"]);
        let wrong = typed("/farm yeti");
        assert_eq!(
            wrong[1..],
            ["/farm yeti ← here", "Usage: /farm <animal> [times=1]"]
        );
        let offered = |line: &str| complete_line(COMMANDS, line, &anna);
        assert_eq!(
            offered("/farm "),
            ["/farm feed", "/farm cow", "/farm ferret"]
        );
        assert_eq!(offered("/farm f"), ["/farm feed", "/farm ferret"]);
        assert_eq!(offered("/farm feed "), Vec::<String>::new());
        check_random_lines(COMMANDS, &anna, &["cow", "feed", "3"]);
    }

    #[test]
    fn random_lines_do_no_harm() {
        check_random_lines(ZOO_COMMANDS, &Somebody::player(""), &["set", "clean", "3"]);
    }
}
