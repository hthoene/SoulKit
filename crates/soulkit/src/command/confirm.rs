//! Asking before a command goes on: the sender, or another player.
//!
//! A command asks with [`Call::confirm`](super::Call::confirm). Whoever is asked agrees with the
//! plugin's command made by [`Command::confirm`]. Then the first command runs again from its
//! beginning, as the one who typed it, so permissions, money and limits are checked once more. The
//! question has a stamp: whatever the answer depends on. If the command arrives there with another
//! one, the answer no longer counts:
//!
//! ```
//! use soulkit::command::{App, Command, Commands};
//! use soulkit::command::confirm::Question;
//! use soulkit::message::Message;
//! use soulkit::testing::{English, Somebody, type_line};
//!
//! struct Zoo;
//! impl App for Zoo {
//!     type Own = u32; // how many animals there are
//!     type Effect = ();
//! }
//!
//! const FREE: Command<Zoo> = Command::new(&["freeall"], "zoo.free", |_, call| {
//!     let animals = *call.own();
//!     let question = Message::text(format!("Free all {animals} animals?"));
//!     call.confirm(Question::new(question, animals).seconds(30))?;
//!     Ok(Message::text("They are gone.").into())
//! });
//! const YES: Command<Zoo> = Command::confirm(&["yes"], "zoo.yes");
//! const COMMANDS: Commands<Zoo> = &[&[&FREE, &YES]];
//!
//! let (mut anna, english) = (Somebody::player(5), English::default());
//! let asked = type_line(COMMANDS, "/freeall", &anna, &english);
//! assert_eq!(asked.lines[0], "Free all 5 animals?");
//! assert_eq!(type_line(COMMANDS, "/yes", &anna, &english).lines, ["They are gone."]);
//!
//! type_line(COMMANDS, "/freeall", &anna, &english);
//! anna.own = 6;
//! let answer = type_line(COMMANDS, "/yes", &anna, &english);
//! assert!(answer.lines[0].starts_with("Something has changed"));
//! ```

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::{Debug, Formatter};
use std::hash::{Hash, Hasher};
use std::time::Duration;

use super::App;
use super::caller::{Caller, OnlinePlayer, Sender};
use super::run::{Failure, Outcome, Said};
use super::spec::{Command, Commands, all};
use crate::message::{Click, Message, Tone};

/// How long a question is open unless it says otherwise.
const SECONDS: u32 = 20;

/// What has to be agreed to before a command goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    why: Message,
    by: Option<OnlinePlayer>,
    stamp: Stamp,
    seconds: u32,
}

/// What an answer depends on, kept as it is: two stamps are the same only if all of it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Stamp(Vec<u8>);

impl Hasher for Stamp {
    fn write(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }

    fn finish(&self) -> u64 {
        0
    }
}

impl Question {
    /// What is about to happen, and whatever the answer depends on: the name of the thing, its
    /// version, its price. If any of it has changed when the answer comes, that does not count.
    pub fn new(why: Message, stamp: impl Hash) -> Self {
        let mut bytes = Stamp::default();
        stamp.hash(&mut bytes);
        Self {
            why,
            by: None,
            stamp: bytes,
            seconds: SECONDS,
        }
    }

    /// Another player has to agree, who must be in the game, instead of the sender.
    #[must_use]
    pub fn by(mut self, player: OnlinePlayer) -> Self {
        self.by = Some(player);
        self
    }

    /// How long the question is open; 20 seconds unless told otherwise.
    #[must_use]
    pub const fn seconds(mut self, seconds: u32) -> Self {
        self.seconds = seconds;
        self
    }

    /// What is about to happen.
    pub const fn why(&self) -> &Message {
        &self.why
    }

    /// The player who has to agree; `None` for the sender.
    pub const fn asked(&self) -> Option<&OnlinePlayer> {
        self.by.as_ref()
    }

    fn answer(&self) -> Answered {
        Answered {
            by: self.by.as_ref().map(|player| player.id),
            stamp: self.stamp.clone(),
        }
    }
}

/// A question somebody has agreed to.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Answered {
    by: Option<u128>,
    stamp: Stamp,
}

/// What has been agreed to while a command runs, in the order it asks. A command that goes on off
/// the tick and asks only there takes it along, see
/// [`Call::agreement`](super::Call::agreement).
#[derive(Clone, Debug, Default)]
pub struct Agreement {
    given: Vec<Answered>,
    next: Cell<usize>,
}

impl Agreement {
    /// Goes on only if this has been agreed to. A command can ask several questions one after the
    /// other.
    pub fn confirm(&self, question: Question) -> Result<(), Failure> {
        let at = self.next.replace(self.next.get() + 1);
        match self.given.get(at) {
            None => Err(Failure::Confirm(Box::new(question))),
            Some(given) if *given == question.answer() => Ok(()),
            Some(_) => Err(Message::new("common.confirm.changed").into()),
        }
    }

    /// The same as at the beginning of the command.
    pub(super) fn at_start(&self) -> Self {
        Self {
            given: self.given.clone(),
            next: Cell::new(0),
        }
    }
}

/// A command that waits for an answer.
pub struct Asked<A: App> {
    command: &'static Command<A>,
    said: Said,
    question: Question,
}

impl<A: App> Debug for Asked<A> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Asked")
            .field("command", &self.command)
            .field("question", &self.question)
            .finish_non_exhaustive()
    }
}

impl<A: App> Asked<A> {
    pub(super) const fn new(command: &'static Command<A>, said: Said, question: Question) -> Self {
        Self {
            command,
            said,
            question,
        }
    }

    /// What was asked.
    pub const fn question(&self) -> &Question {
        &self.question
    }

    /// The question for whoever has to agree, with the command that does it to click. Without such
    /// a command among those of the plugin nobody can agree.
    pub fn lines(&self, commands: Commands<A>) -> Vec<Message> {
        let mut lines = vec![self.question.why.clone()];
        if let Some(confirm) = self.confirmed_with(commands) {
            let typed = confirm.typed();
            let click = Message::text(&typed)
                .tone(Tone::Command)
                .click(Click::Run(typed));
            let how = Message::new("common.confirm.how");
            lines.push(how.arg(click).arg(self.question.seconds).tone(Tone::Quiet));
        }
        lines
    }

    /// What the sender is told while another player has to agree.
    pub fn told(&self) -> Option<Message> {
        let by = Message::text(&self.question.by.as_ref()?.name).tone(Tone::Value);
        let told = Message::new("common.confirm.asked");
        Some(told.arg(by).arg(self.question.seconds))
    }

    fn is_same(&self, other: &Self) -> bool {
        let is_same = self.command.typed() == other.command.typed();
        is_same && self.said.is_same(&other.said)
    }

    /// The command that agrees, best the one of the same group.
    fn confirmed_with(&self, commands: Commands<A>) -> Option<&'static Command<A>> {
        let confirms = || all(commands).filter(|command| command.confirms);
        let mut beside = confirms().filter(|command| command.group == self.command.group);
        beside.next().or_else(|| confirms().next())
    }

    /// Runs the command again after the answer. `caller` is who typed it, not who has agreed.
    pub fn agreed(mut self, caller: &dyn Caller<A>) -> Outcome<A> {
        self.said.agreement.given.push(self.question.answer());
        self.said.run(self.command, caller)
    }
}

/// The open questions, at most one for each who is asked. It has no clock: `now` counts from any
/// beginning.
pub struct Waiting<A: App> {
    open: HashMap<Sender, Open<A>>,
}

#[derive(Debug)]
struct Open<A: App> {
    /// Who typed the command.
    asker: Sender,
    until: Duration,
    asked: Asked<A>,
}

impl<A: App> Default for Waiting<A> {
    fn default() -> Self {
        Self {
            open: HashMap::new(),
        }
    }
}

impl<A: App> Debug for Waiting<A> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.open.keys()).finish()
    }
}

impl<A: App> Waiting<A> {
    /// Opens a question. One of the same sender to themselves replaces the open one. For another
    /// player it does so only if it is the same line typed again; otherwise they would agree to
    /// something else than they have read. Answers whether the question is open.
    pub fn ask(&mut self, asker: Sender, asked: Asked<A>, now: Duration) -> bool {
        self.open.retain(|_, open| now < open.until);
        let by = asked.question.by.as_ref();
        let who = by.map_or(asker, |player| Sender::Player(player.id));
        let is_free = self
            .open
            .get(&who)
            .is_none_or(|open| who == asker || open.asker == asker && open.asked.is_same(&asked));
        if is_free {
            let until = now + Duration::from_secs(asked.question.seconds.into());
            let open = Open {
                asker,
                until,
                asked,
            };
            self.open.insert(who, open);
        }
        is_free
    }

    /// The question somebody agrees to, with who typed the command. It is closed then.
    pub fn take(&mut self, who: Sender, now: Duration) -> Option<(Sender, Asked<A>)> {
        let open = self.open.remove(&who)?;
        (now < open.until).then_some((open.asker, open.asked))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::super::bare::Bare;
    use super::super::kind::OnePlayer;
    use super::super::{Before, Group, Optional, kind::Whole};
    use super::*;
    use crate::arguments;
    use crate::testing::{English, Somebody, agree, type_line};

    const ZOO: Group<Bare> = Group::new(&["zoo"]);

    arguments! {
        struct Input for Bare {
            pen: Option<u8> = Before(Whole(1, 9)),
            to: Option<OnlinePlayer> = Optional(OnePlayer),
        }
    }

    /// Asks the sender, then the new owner off the tick. The word of the plugin is the version.
    const GIVE: Command<Bare> = Command::new(&["give"], "zoo.give", |given, call| {
        let input = Input::read(given)?;
        let sure = Message::text(format!("Give pen {:?}?", input.pen));
        call.confirm(Question::new(sure, (input.pen, call.own())))?;
        let Some(to) = input.to else {
            return Ok(Message::text("Nobody has it.").into());
        };
        let (agreement, pen) = (call.agreement(), input.pen);
        Ok(Outcome::later(move |caller| {
            let question = Question::new(Message::text("Take it?"), (pen, caller.own()));
            agreement.confirm(question.by(to.clone()).seconds(5))?;
            Ok(Message::text(format!("{} has pen {pen:?}.", to.name)).into())
        }))
    })
    .within(&ZOO)
    .takes(Input::PARAMS);

    const YES: Command<Bare> = Command::confirm(&["yes"], "zoo.yes").within(&ZOO);
    const COMMANDS: Commands<Bare> = &[&[&GIVE, &YES]];

    fn typed(line: &str, who: &Somebody<Bare>) -> Vec<String> {
        type_line(COMMANDS, line, who, &English::default()).lines
    }

    #[test]
    fn a_command_goes_on_when_the_sender_agrees() {
        let anna = Somebody::player("1");
        assert_eq!(typed("/zoo yes", &anna), ["There is nothing to confirm."]);
        assert_eq!(
            typed("/zoo 3 give", &anna),
            [
                "Give pen Some(3)?",
                "Type or click /zoo yes within 20 seconds to agree."
            ]
        );
        assert_eq!(typed("/zoo yes", &anna), ["Nobody has it."]);
        assert_eq!(typed("/zoo yes", &anna).len(), 1);
        assert_eq!(typed("/zoo yes x", &anna)[0], "This is too much.");
    }

    #[test]
    fn an_answer_counts_only_for_what_was_asked() {
        let mut anna = Somebody::player("1");
        typed("/zoo give", &anna);
        anna.own = "2";
        assert!(typed("/zoo yes", &anna)[0].starts_with("Something has changed"));
        // The permission is asked for again as well.
        typed("/zoo give", &anna);
        let anna = anna.without("zoo.give");
        assert_eq!(typed("/zoo yes", &anna), ["Unknown command."]);
    }

    #[test]
    fn another_player_can_be_asked() {
        let mut anna = Somebody::player("1");
        typed("/zoo 3 give Ben", &anna);
        assert_eq!(
            typed("/zoo yes", &anna),
            [
                "Ben has to agree within 5 seconds.",
                "Take it?",
                "Type or click /zoo yes within 5 seconds to agree."
            ]
        );
        assert_eq!(typed("/zoo yes", &anna), ["There is nothing to confirm."]);
        let ben_agrees = |anna: &Somebody<Bare>| agree(COMMANDS, anna, &English::default()).lines;
        assert_eq!(ben_agrees(&anna), ["Ben has pen Some(3)."]);

        typed("/zoo 3 give Ben", &anna);
        typed("/zoo yes", &anna);
        anna.own = "2";
        assert!(ben_agrees(&anna)[0].starts_with("Something has changed"));
    }

    fn asked(line: &str, anna: &Somebody<Bare>) -> Asked<Bare> {
        typed(line, anna);
        if line.ends_with("Ben") {
            typed("/zoo yes", anna);
        }
        *anna.question.take().unwrap()
    }

    #[test]
    fn questions_close_and_do_not_push_others_away() {
        let anna = Somebody::player("");
        let waiting = RefCell::new(Waiting::default());
        let (me, ben, cleo) = (Sender::Player(1), Sender::Player(2), Sender::Player(3));
        let ask = |who, line: &str, now| {
            let now = Duration::from_secs(now);
            waiting.borrow_mut().ask(who, asked(line, &anna), now)
        };
        let take = |who, now| {
            let taken = waiting.borrow_mut().take(who, Duration::from_secs(now));
            taken.map(|(asker, _)| asker)
        };
        // One of their own replaces the one before and is open for 20 seconds.
        assert!(ask(me, "/zoo give", 0) && ask(me, "/zoo 3 give", 10));
        assert_eq!((take(me, 29), take(me, 29)), (Some(me), None));
        assert!(ask(me, "/zoo give", 0));
        assert_eq!(take(me, 20), None);
        // Ben is asked by one player at a time, about one thing.
        assert!(ask(me, "/zoo give Ben", 0) && ask(me, "/zoo give Ben", 1));
        assert!(!ask(me, "/zoo 3 give Ben", 2) && !ask(cleo, "/zoo give Ben", 2));
        assert_eq!(take(ben, 3), Some(me));
        assert!(ask(me, "/zoo give Ben", 3) && ask(ben, "/zoo give", 4));
        assert_eq!(take(ben, 5), Some(ben));
        assert!(ask(me, "/zoo give Ben", 6) && ask(cleo, "/zoo give Ben", 11));
    }
}
