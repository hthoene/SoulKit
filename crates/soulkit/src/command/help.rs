//! Help from the descriptions of commands: lists in pages, and everything about one command.
//!
//! The library offers the content. The command itself is the plugin's, with names and a
//! permission of its own:
//!
//! ```
//! use soulkit::command::help::{self, OneTopic, Topic};
//! use soulkit::command::kind::PAGE;
//! use soulkit::command::{App, Command, Commands, Optional, Setting};
//! use soulkit::arguments;
//!
//! struct Zoo;
//! impl App for Zoo {
//!     type Own = ();
//!     type Effect = ();
//! }
//!
//! const COMMANDS: Commands<Zoo> = &[&[&HELP]];
//!
//! arguments! {
//!     struct Input for Zoo {
//!         command: Option<Topic<Zoo>> = Optional(OneTopic(|| COMMANDS)),
//!         page: Option<usize> = Setting('p', PAGE),
//!     }
//! }
//!
//! const HELP: Command<Zoo> = Command::new(&["zoohelp"], "zoo.help", |given, call| {
//!     let input = Input::read(given)?;
//!     let again = call.command().typed();
//!     Ok(help::show(COMMANDS, input.command.as_ref(), input.page, &again, call.caller())?.into())
//! })
//! .text("help")
//! .takes(Input::PARAMS);
//! ```

use std::fmt::{Debug, Formatter};

use super::App;
use super::args::Role;
use super::caller::Caller;
use super::fault::Fault;
use super::kind::{AnyKind, Kind, Rest};
use super::page::page;
use super::run::{Failure, Run};
use super::spec::{Command, Commands, Group, all, members, named};
use super::suggest::Offers;
use crate::message::{Click, Content, Message, Tone};

/// What somebody asks help about.
pub enum Topic<A: App, R: 'static = Run<A>> {
    /// A command.
    Command(&'static Command<A, R>),
    /// All commands of a group.
    Group(&'static Group<A>),
}

impl<A: App, R> Debug for Topic<A, R> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Command(command) => command.fmt(f),
            Self::Group(group) => group.fmt(f),
        }
    }
}

/// The answer of a help command: a page of all commands the sender may use or of those of a
/// group, or everything about one command. `again` is the help command as typed.
pub fn show<A: App, R>(
    commands: Commands<A, R>,
    topic: Option<&Topic<A, R>>,
    number: Option<usize>,
    again: &str,
    caller: &dyn Caller<A>,
) -> Result<Vec<Message>, Failure> {
    Ok(match topic {
        None => {
            let title = Message::new("common.help.title").tone(Tone::Neutral);
            list(title, all(commands), number, again, caller)?
        }
        Some(&Topic::Group(group)) => {
            let name = group.typed();
            let again = format!("{again} {}", name.trim_start_matches('/'));
            let members = members(commands, group);
            let title = Message::new("common.help.group").arg(name);
            let title = title.tone(Tone::Neutral);
            list(title, members, number, &again, caller)?
        }
        Some(&Topic::Command(command)) => {
            if !command.is_shown(|node| caller.may(node)) {
                return Err(Message::new("common.unknown-command").into());
            }
            explain_to(command, caller)
        }
    })
}

/// A page of some commands, those the sender may use, one line each and in order.
pub fn list<A: App, R: 'static>(
    title: Message,
    commands: impl Iterator<Item = &'static Command<A, R>>,
    number: Option<usize>,
    again: &str,
    caller: &dyn Caller<A>,
) -> Result<Vec<Message>, Fault> {
    let mut shown: Vec<_> = commands
        .filter(|command| command.is_shown(|node| caller.may(node)))
        .collect();
    shown.sort_by_cached_key(|command| command.typed().trim_start_matches('/').to_owned());
    page(title, &shown, number, again, |command| {
        overview(command, caller)
    })
}

/// The answer to a group typed without a command: all of its commands the sender may use.
pub fn group<A: App, R>(
    group: &'static Group<A>,
    commands: Commands<A, R>,
    caller: &dyn Caller<A>,
) -> Vec<Message> {
    let mut shown: Vec<_> = members(commands, group)
        .filter(|command| command.is_shown(|node| caller.may(node)))
        .collect();
    if shown.is_empty() {
        return vec![Message::new("common.unknown-command").tone(Tone::Error)];
    }
    shown.sort_by_key(|command| (command.names.is_empty(), command.names));
    let title = Message::new("common.help.group").arg(group.typed());
    let lines = shown.into_iter().map(|command| overview(command, caller));
    std::iter::once(title.tone(Tone::Neutral).heading())
        .chain(lines)
        .collect()
}

/// A command in one line.
fn overview<A: App, R>(command: &'static Command<A, R>, caller: &dyn Caller<A>) -> Message {
    Message::new("common.help.line")
        .arg(usage_for(command, caller))
        .arg(command.help())
        .tone(Tone::Neutral)
}

/// How a command is typed; a click puts it into the chat field.
pub fn usage<A: App, R>(command: &Command<A, R>) -> Message {
    colored(command, &command.syntax())
}

/// The same with the defaults that hold for a sender.
pub fn usage_for<A: App, R>(command: &Command<A, R>, caller: &dyn Caller<A>) -> Message {
    colored(command, &command.syntax_for(caller))
}

fn colored<A: App, R>(command: &Command<A, R>, usage: &str) -> Message {
    let is_bracket = |c: char| "<>[]".contains(c);
    let parts = usage.split_inclusive(is_bracket).flat_map(|part| {
        let name = part.trim_end_matches(is_bracket);
        let bracket = Message::text(&part[name.len()..]).tone(Tone::Label);
        [Message::text(name), bracket]
    });
    let is_empty = |part: &Message| matches!(&part.content, Content::Text(text) if text.is_empty());
    Message::join(parts.filter(|part| !is_empty(part)))
        .tone(Tone::Accent)
        .click(Click::Suggest(format!("{} ", command.typed())))
}

/// Everything about a command: usage, aliases, arguments, flags, permission.
pub fn explain<A: App, R>(command: &'static Command<A, R>) -> Vec<Message> {
    explained(command, usage(command))
}

/// The same with the defaults that hold for a sender.
pub fn explain_to<A: App, R>(
    command: &'static Command<A, R>,
    caller: &dyn Caller<A>,
) -> Vec<Message> {
    explained(command, usage_for(command, caller))
}

fn explained<A: App, R>(command: &'static Command<A, R>, usage: Message) -> Vec<Message> {
    let mut lines = vec![usage, command.help().tone(Tone::Quiet)];
    let aliases: Vec<String> = command
        .names
        .iter()
        .skip(1)
        .chain(command.familiar)
        .map(|name| format!("/{name}"))
        .collect();
    if !aliases.is_empty() {
        lines.push(
            Message::new("common.help.aliases")
                .arg(aliases.join(", "))
                .tone(Tone::Quiet),
        );
    }
    for param in command.params {
        let name = Message::text(param.name).tone(Tone::Accent);
        let kind = param.shape.kind().map(AnyKind::explain);
        let line = match (param.shape.role(), kind) {
            (Role::Ignored(_), _) => continue,
            (Role::Switch(letter) | Role::Setting(letter), kind) => {
                let flag = Message::text(format!("-{letter}")).tone(Tone::Accent);
                let line = Message::new("common.help.line")
                    .arg(flag)
                    .arg(command.flag_help(letter));
                match kind {
                    Some(kind) => Message::join([line, Message::text(" "), kind]),
                    None => line,
                }
            }
            (_, Some(kind)) => Message::new("common.help.line").arg(name).arg(kind),
            (_, None) => continue,
        };
        lines.push(line.tone(Tone::Quiet));
    }
    lines.push(
        Message::new("common.help.permission")
            .arg(command.permission)
            .tone(Tone::Quiet),
    );
    lines
}

/// The name of a command or group, with or without slashes: `//set`, `schem load`. It gets a
/// function because the list of commands holds the help command as well.
pub struct OneTopic<A: App, R: 'static = Run<A>>(pub fn() -> Commands<A, R>);

impl<A: App, R> Debug for OneTopic<A, R> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str("OneTopic")
    }
}

impl<A: App, R: 'static> OneTopic<A, R> {
    fn find(&self, text: &str) -> Option<Topic<A, R>> {
        let commands = || all((self.0)());
        let mut words = text.split_whitespace();
        let first = words.next().unwrap_or_default();
        let group = commands()
            .filter_map(|command| command.group)
            .find(|group| group.is_called(first));
        let rest = words.collect::<Vec<_>>().join(" ");
        match (group, rest.as_str()) {
            (Some(group), "") => Some(Topic::Group(group)),
            (Some(group), rest) => {
                named(members((self.0)(), group), rest).map(|(command, _)| Topic::Command(command))
            }
            (None, _) => {
                // `/size` and `//size` can be two commands.
                let exactly = |command: &&'static Command<A, R>| {
                    let typed = first.strip_prefix('/');
                    command.group.is_none() && command.names.iter().any(|name| typed == Some(*name))
                };
                let similar = |command: &&'static Command<A, R>| {
                    let own = command.group.is_none() && command.is_called(first);
                    own || command.familiar.contains(&first.trim_start_matches('/'))
                };
                commands()
                    .find(exactly)
                    .or_else(|| commands().find(similar))
                    .map(Topic::Command)
            }
        }
    }
}

impl<A: App, R: 'static> Kind<A> for OneTopic<A, R> {
    type Value = Topic<A, R>;

    fn parse(&self, text: &str, _: &dyn Caller<A>) -> Result<Topic<A, R>, Fault> {
        let found = self.find(text);
        found.ok_or_else(|| Fault::all(text, Message::new("common.unknown-command")))
    }

    fn suggest(&self, caller: &dyn Caller<A>, offers: &mut Offers<'_>) {
        for command in all((self.0)()).filter(|c| c.is_shown(|node| caller.may(node))) {
            let typed = command.typed();
            offers.add(&typed);
            offers.add(typed.trim_start_matches('/'));
        }
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.topic")
    }

    fn rest(&self) -> Rest {
        Rest::ButFlags
    }
}

#[cfg(test)]
mod tests {
    use super::super::bare::Bare;
    use super::super::kind::{PAGE, Whole};
    use super::super::{Optional, Or, Setting, Switch};
    use super::*;
    use crate::arguments;
    use crate::testing::{
        English, Somebody, check_commands, check_random_lines, complete_line, folder, type_line,
    };

    const GROUP: Group<Bare> = Group::new(&["zoo", "z"]);

    const COMMANDS: Commands<Bare> = &[&[&HELP, &FEED], &[&SIZE, &OTHER_SIZE]];

    arguments! {
        struct Asked for Bare {
            command: Option<Topic<Bare>> = Optional(OneTopic(|| COMMANDS)),
            page: Option<usize> = Setting('p', PAGE),
        }
    }

    const HELP: Command<Bare> = Command::new(&["help"], "zoo.help", |given, call| {
        let asked = Asked::read(given)?;
        let again = call.command().typed();
        Ok(show(
            COMMANDS,
            asked.command.as_ref(),
            asked.page,
            &again,
            call.caller(),
        )?
        .into())
    })
    .within(&GROUP)
    .text("help")
    .takes(Asked::PARAMS);

    arguments! {
        #[allow(dead_code, reason = "only its description is looked at")]
        struct Meal for Bare {
            count: u32 = Or(Whole(1, 9), "1"),
            quiet: bool = Switch('q'),
        }
    }

    const FEED: Command<Bare> = Command::new(&["feed", "f"], "zoo.feed", |_, _| {
        Ok(Message::new("feed.done").into())
    })
    .within(&GROUP)
    .familiar(&["feedall"])
    .text("feed")
    .takes(Meal::PARAMS);

    const SIZE: Command<Bare> =
        Command::new(&["size"], "zoo.size", |_, _| Ok(Outcome::Own(1))).text("size");
    const OTHER_SIZE: Command<Bare> =
        Command::new(&["/size"], "zoo.other-size", |_, _| Ok(Outcome::Own(2))).text("other");

    use super::super::Outcome;

    fn english(name: &str) -> (English, std::path::PathBuf) {
        let folder = folder(name);
        let texts = r#"{
            "zoo.feed.done": "Fed.", "zoo.feed.flag-q": "Tells nobody.",
            "zoo.feed.help": "Feeds the animals.", "zoo.help.flag-p": "Shows another page.",
            "zoo.help.help": "Lists or explains.", "zoo.other.help": "Other.",
            "zoo.size.help": "Size."
        }"#;
        std::fs::write(folder.join("en_us.json"), texts).unwrap();
        // The source of these commands, as the check of the texts sees it.
        std::fs::write(folder.join("zoo.rs"), r#"Message::new("feed.done")"#).unwrap();
        (English::read("zoo", &folder), folder)
    }

    #[test]
    fn lists_what_the_sender_may_use() {
        let english = english("help-list").0;
        let lines = |line: &str, who| type_line(COMMANDS, line, &who, &english).lines;
        let anna = || Somebody::player("");
        assert_eq!(
            lines("/zoo help", anna()),
            [
                "Commands",
                "/size – Size.",
                "//size – Other.",
                "/zoo feed [count=1] [-q] – Feeds the animals.",
                "/zoo help [command] [-p <page>] – Lists or explains."
            ]
        );
        assert_eq!(lines("/zoo", anna()).len(), 3);
        assert_eq!(lines("/z help zoo", anna())[0], "Commands of /zoo");
        assert_eq!(lines("/zoo help -p 2", anna())[0], "The last page is 1.");
        assert_eq!(lines("/zoo", anna().without("zoo.feed")).len(), 2);
        assert_eq!(
            lines("/zoo help zoo f", anna().without("zoo.feed")),
            ["Unknown command."]
        );
    }

    #[test]
    fn explains_one_command() {
        let english = english("help-one").0;
        let lines = |line: &str| type_line(COMMANDS, line, &Somebody::player(""), &english).lines;
        let feed = [
            "/zoo feed [count=1] [-q]",
            "Feeds the animals.",
            "Also: /f, /feedall",
            "count – a whole number from 1 to 9",
            "-q – Tells nobody.",
            "Permission: zoo.feed",
        ];
        for name in ["z feed", "/zoo f", "feedall", "//feedall"] {
            assert_eq!(lines(&format!("/zoo help {name}")), feed, "{name}");
        }
        assert_eq!(lines("/zoo help /size")[0], "/size");
        assert_eq!(lines("/zoo help //size")[0], "//size");
        assert_eq!(lines("/zoo help moon")[1], "/zoo help moon ← here");
        assert_eq!(
            complete_line(COMMANDS, "/zoo help zoo f", &Somebody::player("")),
            ["/zoo help /zoo feed", "/zoo help zoo feed"]
        );
    }

    #[test]
    fn the_checks_accept_right_commands() {
        let (english, folder) = english("help-checks");
        let anna = Somebody::player("");
        check_commands(COMMANDS, &anna, &english, &folder);
        check_random_lines(COMMANDS, &anna, &["zoo", "feed"]);
    }

    #[test]
    #[should_panic(expected = "missing texts [\"feed.gone\"]")]
    fn the_checks_find_a_missing_text() {
        let (english, folder) = english("help-missing");
        let source = r#"let a = "feed.done"; let b = "feed.gone";"#;
        std::fs::write(folder.join("zoo.rs"), source).unwrap();
        check_commands(COMMANDS, &Somebody::player(""), &english, &folder);
    }
}
