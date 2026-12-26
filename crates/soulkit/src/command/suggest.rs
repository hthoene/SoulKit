//! What can be typed next, from the same descriptions the arguments are read with.

use std::borrow::Cow;

use super::App;
use super::args::{Flag, Param, Role, assign, has_words, is_letters};
use super::caller::Caller;
use super::kind::Rest;
use super::line::{Brackets, Token, split};
use super::spec::{Command, Commands, Group, members, named, nameless};

/// Texts that can replace the end of a line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggestions {
    /// Where the part starts that they replace, in bytes.
    pub start: usize,
    /// The texts.
    pub texts: Vec<String>,
}

impl Suggestions {
    /// The texts as a JSON array, as the server takes them.
    pub fn json(&self) -> String {
        serde_json::Value::from(self.texts.as_slice()).to_string()
    }
}

/// Collects what an argument offers. Only what begins like the typed text is kept.
#[derive(Debug)]
pub struct Offers<'a> {
    /// What the player has typed of this argument so far.
    pub typed: &'a str,
    from: usize,
    found: Vec<(usize, String)>,
    /// What stands before it, with the names of the arguments it belongs to.
    earlier: Vec<(&'static str, Cow<'a, str>)>,
}

impl<'a> Offers<'a> {
    fn new(typed: &'a str, earlier: Vec<(&'static str, Cow<'a, str>)>) -> Self {
        Self {
            typed,
            from: 0,
            found: Vec::new(),
            earlier,
        }
    }

    /// What was typed for another argument of the line so far, by its name in the description:
    /// for a value whose choices depend on what stands before it.
    pub fn earlier(&self, argument: &str) -> Option<&str> {
        let mut earlier = self.earlier.iter();
        earlier
            .find(|(name, _)| *name == argument)
            .map(|(_, text)| text.as_ref())
    }

    /// Further offers replace only what stands from this byte on.
    pub fn from(&mut self, from: usize) {
        self.from = from;
    }

    /// Offers a text.
    pub fn add(&mut self, text: &str) {
        if let Some(typed) = self.typed.get(self.from..)
            && matches(text, typed)
        {
            self.found.push((self.from, text.to_owned()));
        }
    }

    /// What was found, with where each text goes. `rest` says that they are part of a longer text.
    fn into_places(self, current: &Token<'_>, rest: bool) -> Vec<(usize, String)> {
        let begun = is_begun(current);
        let places = self.found.into_iter().map(|(at, text)| {
            let at = match at {
                0 => current.start,
                at if begun => current.start + 1 + at,
                at => current.place(at),
            };
            if at > current.start || rest {
                return (at, text);
            }
            (at, quote(current.raw, text))
        });
        places.collect()
    }
}

/// How a piece without anything but dashes and letters goes on to a flag: `--page` before its
/// letter, which only goes on what has letters.
fn continued(raw: &str, flag: Flag) -> Option<String> {
    let word = flag.word.map(|word| format!("--{word}"));
    let word = word.filter(|word| word.starts_with(raw));
    let start = if raw.is_empty() { "-" } else { raw };
    let letter = flag.letter.filter(|letter| {
        let has_word = flag.word.is_some() && !is_letters(raw);
        !has_word && !raw.starts_with("--") && !raw.contains(*letter)
    });
    word.or_else(|| letter.map(|letter| format!("{start}{letter}")))
}

/// Whether a player has begun with a quote, which is not part of the text yet.
fn is_begun(token: &Token<'_>) -> bool {
    token.open == Some(token.start) && token.raw.starts_with(['"', '\''])
}

/// What a player means so far.
fn typed<'a>(token: &Token<'a>) -> Cow<'a, str> {
    if is_begun(token) {
        Cow::Borrowed(&token.raw[1..])
    } else {
        token.text()
    }
}

/// The piece at the end of a line, which can still grow, and those in front of it.
fn last_piece(line: &str, brackets: Brackets) -> (Vec<Token<'_>>, Token<'_>) {
    let mut tokens = split(line, brackets);
    let last = tokens.pop_if(|last| last.end() == line.len());
    let nothing = Token {
        start: line.len(),
        raw: "",
        open: None,
        verbatim: false,
        brackets,
    };
    (tokens, last.unwrap_or(nothing))
}

/// Whether a text begins like the typed one, or one of its words does: `pla` finds
/// `minecraft:oak_planks`.
fn matches(text: &str, typed: &str) -> bool {
    begins(text, typed)
        || text
            .match_indices([':', '_', '/'])
            .any(|(at, _)| begins(&text[at + 1..], typed))
}

fn begins(text: &str, typed: &str) -> bool {
    text.get(..typed.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(typed))
}

/// What can stand at the end of a line of arguments.
pub fn suggest<A: App>(params: &[Param<A>], line: &str, caller: &dyn Caller<A>) -> Suggestions {
    suggest_behind(None, params, line, caller)
}

/// The same with what stands in front of the command.
fn suggest_behind<A: App>(
    front: Option<Token<'_>>,
    params: &[Param<A>],
    line: &str,
    caller: &dyn Caller<A>,
) -> Suggestions {
    let (tokens, current) = last_piece(line, A::BRACKETS);
    let Ok(before) = assign(params, line, &tokens, 1, caller) else {
        return Suggestions::default();
    };
    let earlier = || {
        let given = before
            .given(params)
            .map(|(param, token)| (param, token.text()));
        let is_front = |param: &&Param<A>| param.shape.role() == Role::Before;
        let front = front.zip(params.iter().find(is_front));
        let front = front.map(|(token, param)| (param.name, token.text()));
        given.chain(front).collect::<Vec<_>>()
    };
    let kind = |param: usize| params.get(param).and_then(|param| param.shape.kind());
    if let Some((param, start)) = before.rest {
        let mut offers = Offers::new(&line[start..], earlier());
        if let Some(kind) = kind(param) {
            kind.suggest(caller, &mut offers);
        }
        let found = offers.found.into_iter();
        return collect(line, found.map(|(at, text)| (start + at, text)).collect());
    }

    let typed = typed(&current);
    let mut offers = Offers::new(&typed, earlier());
    let mut rest = false;
    let mut flags = Vec::new();
    let is_word = current.raw.starts_with("--") && has_words(params);
    let dash = current.raw == "-" || is_letters(current.raw) || is_word;
    let must_come = |param: usize| matches!(params[param].shape.role(), Role::Setting(_));
    let awaiting = before
        .awaiting
        .filter(|&param| !dash || before.ended || must_come(param));
    if let Some(param) = awaiting
        && let Some(kind) = kind(param)
    {
        kind.suggest(caller, &mut offers);
    }
    // Behind a flag that does without a value, something else can come as well.
    if !awaiting.is_some_and(must_come) {
        if !before.ended && (dash || current.raw.is_empty()) {
            for (index, param) in params.iter().enumerate() {
                if let Role::Switch(flag) | Role::Setting(flag) | Role::Either(flag) =
                    param.shape.role()
                    && !before.has(index)
                    && let Some(text) = continued(current.raw, flag)
                {
                    flags.push((current.start, text));
                }
            }
        }
        if !dash {
            for (index, param) in params.iter().enumerate().skip(before.next) {
                if !param.shape.role().has_place() {
                    continue;
                }
                if index == before.next && param.shape.offers_left_out() {
                    let text = param.shape.left_out(caller);
                    offers.add(&text.unwrap_or_default());
                }
                if let Some(kind) = kind(index) {
                    offers.from(0);
                    kind.suggest(caller, &mut offers);
                    rest |= kind.rest() != Rest::No;
                }
                if param.shape.role() == Role::Required {
                    break;
                }
            }
        }
    }
    let mut found = offers.into_places(&current, rest);
    found.extend(flags);
    collect(line, found)
}

/// What can stand at the end of a line behind the name of a group: the names of its commands the
/// sender may use, their arguments, and what can stand in front of a command.
pub fn suggest_in<A: App, R>(
    commands: Commands<A, R>,
    group: &'static Group<A>,
    line: &str,
    caller: &dyn Caller<A>,
) -> Suggestions {
    let shown = members(commands, group);
    let shown: Vec<_> = shown
        .filter(|command| command.is_shown(|node| caller.may(node)))
        .collect();
    let mut found = next_words(&shown, line, 0);
    found.extend(arguments_of(&shown, None, line, 0, caller));
    if let Some(command) = nameless(shown.iter().copied())
        && !begins_with_name(&shown, line)
    {
        let own = suggest_behind(None, command.params, line, caller);
        found.extend(own.texts.into_iter().map(|text| (own.start, text)));
    }
    let (before, current) = last_piece(line, A::BRACKETS);
    if let Some(&front) = before.first() {
        if found.is_empty() && named(shown.iter().copied(), line).is_none() {
            let behind = line.get(front.end()..).unwrap_or_default();
            let start = line.len() - behind.trim_start().len();
            let takes_it: Vec<_> = shown.into_iter().filter(|c| c.before().is_some()).collect();
            found.extend(next_words(&takes_it, line, start));
            found.extend(arguments_of(&takes_it, Some(front), line, start, caller));
        }
        return collect(line, found);
    }
    let mut names = Vec::new();
    for param in shown.iter().filter_map(|command| command.before()) {
        if names.contains(&param.name) {
            continue;
        }
        names.push(param.name);
        if let Some(kind) = param.shape.kind() {
            let typed = typed(&current);
            let mut offers = Offers::new(&typed, Vec::new());
            kind.suggest(caller, &mut offers);
            found.extend(offers.into_places(&current, false));
        }
    }
    collect(line, found)
}

/// Whether the words of a line, but for the last one, begin with the name of a command.
fn begins_with_name<A: App, R>(commands: &[&'static Command<A, R>], line: &str) -> bool {
    let words = line.rfind(' ').map_or("", |at| &line[..=at]);
    named(commands.iter().copied(), words).is_some()
}

/// How the name of a command that begins at `start` can go on, word by word.
fn next_words<A: App, R>(
    commands: &[&'static Command<A, R>],
    line: &str,
    start: usize,
) -> Vec<(usize, String)> {
    let typed = line.get(start..).unwrap_or_default();
    let word = typed.rfind(' ').map_or(0, |at| at + 1);
    let mut found = Vec::new();
    for name in commands.iter().flat_map(|command| command.names) {
        if !name.starts_with(&typed[..word]) {
            continue;
        }
        let next = name[word..].split(' ').next().unwrap_or_default();
        let next = (start + word, next.to_owned());
        if begins(&next.1, &typed[word..]) && !found.contains(&next) {
            found.push(next);
        }
    }
    found
}

/// What can stand behind the name of a command that begins at `start`, if one stands there.
fn arguments_of<A: App, R>(
    commands: &[&'static Command<A, R>],
    front: Option<Token<'_>>,
    line: &str,
    start: usize,
    caller: &dyn Caller<A>,
) -> Vec<(usize, String)> {
    let typed = line.get(start..).unwrap_or_default();
    let words = typed.rfind(' ').map_or("", |at| &typed[..=at]);
    let Some((command, end)) = named(commands.iter().copied(), words) else {
        return Vec::new();
    };
    let start = start + end + 1;
    let arguments = line.get(start..).unwrap_or_default();
    let found = suggest_behind(front, command.params, arguments, caller);
    let texts = found.texts.into_iter();
    texts.map(|text| (start + found.start, text)).collect()
}

/// Puts a text into quotes if it needs them or the player has begun with one.
fn quote(raw: &str, text: String) -> String {
    let begun = raw.chars().next().filter(|c| matches!(c, '"' | '\''));
    if begun.is_none() && !text.contains(char::is_whitespace) {
        return text;
    }
    let quote = begun.unwrap_or('"');
    let mut quoted = String::from(quote);
    for c in text.chars() {
        if c == quote || c == '\\' {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push(quote);
    quoted
}

/// Brings all texts to the same start.
fn collect(line: &str, found: Vec<(usize, String)>) -> Suggestions {
    let Some(start) = found.iter().map(|&(at, _)| at).min() else {
        return Suggestions::default();
    };
    let mut texts: Vec<String> = Vec::with_capacity(found.len());
    for (at, mut text) in found {
        if at > start {
            text.insert_str(0, line.get(start..at).unwrap_or_default());
        }
        texts.push(text);
    }
    Suggestions { start, texts }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::args::{
        Ignored, LongEither, LongSetting, LongSwitch, Optional, Or, Required, Setting, Switch,
    };
    use super::super::bare::Bare;
    use super::super::direction::Direction;
    use super::super::kind::{
        Choice, Coordinates, Diagonals, Directions, Kind, OneWorld, SWITCH, Span, Whole, Word,
    };
    use super::*;
    use crate::arguments;
    use crate::message::Message;
    use crate::pos::BlockPos;
    use crate::testing::Somebody;

    arguments! {
        #[allow(dead_code, reason = "only the description is used")]
        struct Input for Bare {
            size: Option<u8> = Optional(Choice(&[(&["small", "s"], 1), (&["very large"], 2)])),
            on: bool = Required(SWITCH),
            ways: Vec<Direction> = Or(Directions(Diagonals::No), "up"),
            at: Option<BlockPos> = Setting('c', Coordinates),
            world: Option<String> = Setting('w', OneWorld),
            air: bool = Switch('a'),
            _force: () = Ignored('f'),
        }
    }

    /// The whole lines a player can choose from.
    fn lines(line: &str) -> Vec<String> {
        let found = suggest(Input::PARAMS, line, &Somebody::player(""));
        let start = &line[..found.start];
        found.texts.iter().map(|t| format!("{start}{t}")).collect()
    }

    #[test]
    fn everything_that_can_stand_here_is_offered() {
        assert_eq!(
            lines(""),
            ["small", r#""very large""#, "on", "off", "-c", "-w", "-a"]
        );
        assert_eq!(lines("s"), ["small"]);
        assert_eq!(lines("small o"), ["small on", "small off"]);
        assert_eq!(lines("small O"), ["small on", "small off"]);
    }

    #[test]
    fn typed_quotes_stay() {
        assert_eq!(lines("'ve"), ["'very large'"]);
        assert_eq!(lines(r#""very l"#), [r#""very large""#]);
    }

    #[test]
    fn a_list_offers_its_next_part() {
        assert_eq!(lines("on north,do"), ["on north,down"]);
    }

    #[test]
    fn a_length_of_time_offers_the_units_behind_a_number() {
        arguments! {
            #[allow(dead_code, reason = "only the description is used")]
            struct Wait for Bare {
                wait: Duration = Required(Span(Duration::from_secs(10), Duration::from_hours(48))),
            }
        }
        let texts = |line| suggest(Wait::PARAMS, line, &Somebody::player("")).texts;
        assert_eq!(texts(""), ["1m", "1h", "1d"]);
        assert_eq!(texts("30"), ["30s", "30m", "30h"]);
        assert_eq!(texts("1d3"), ["1d3s", "1d3m", "1d3h"]);
        assert_eq!(texts("1d"), [""; 0]);
        assert_eq!(texts("x"), [""; 0]);
    }

    #[test]
    fn flags_are_offered_once_and_with_their_values() {
        assert_eq!(lines("on -"), ["on -c", "on -w", "on -a"]);
        assert_eq!(lines("-a on -"), ["-a on -c", "-a on -w"]);
        assert_eq!(lines("on -a"), ["on -ac", "on -aw"]);
        assert_eq!(lines("-c "), ["-c 10,64,-5", "-c ~,~,~"]);
        assert_eq!(lines("-w neth"), ["-w minecraft:the_nether"]);
        assert_eq!(lines("on -- -"), Vec::<String>::new());
    }

    #[test]
    fn flags_with_words_are_offered_by_their_word() {
        arguments! {
            #[allow(dead_code, reason = "only the description is used")]
            struct Regen for Bare {
                on: bool = Required(SWITCH),
                raw: bool = LongSwitch("raw", None),
                size: Option<Option<bool>> = LongEither("size", Some('s'), Choice(&[(&["big"], true)])),
                page: Option<bool> = LongSetting("page", Some('p'), SWITCH),
                air: bool = Switch('a'),
            }
        }
        let texts = |line| suggest(Regen::PARAMS, line, &Somebody::player("")).texts;
        let all = ["--raw", "--size", "--page", "-a"];
        assert_eq!(texts("on "), all);
        assert_eq!(texts("on -"), all);
        assert_eq!(texts("on --"), all[..3]);
        assert_eq!(texts("on --p"), ["--page"]);
        assert_eq!(texts("on -a"), ["-as", "-ap"]);
        assert_eq!(texts("--page "), ["on", "off"]);
        assert_eq!(texts("on --size "), ["big", "--raw", "--page", "-a"]);
        assert_eq!(texts("on --size b"), ["big"]);
        assert_eq!(texts("on --size --r"), ["--raw"]);
        assert_eq!(texts("--size o"), ["on", "off"]);
    }

    #[test]
    fn an_optional_argument_keeps_its_text_before_required_ones() {
        arguments! {
            #[allow(dead_code, reason = "only the description is used")]
            struct Change for Bare {
                size: Option<u8> = Optional(Choice(&[(&["small"], 1)])),
                action: u8 = Required(Choice(&[(&["set"], 1), (&["reset"], 2)])),
                on: bool = Required(SWITCH),
            }
        }
        let texts = |line| suggest(Change::PARAMS, line, &Somebody::player("")).texts;
        assert_eq!(texts(""), ["small", "set", "reset"]);
        assert_eq!(texts("small "), ["set", "reset"]);
        assert_eq!(texts("set "), ["on", "off"]);
        assert_eq!(texts("small set "), ["on", "off"]);
    }

    #[test]
    fn faulty_lines_get_nothing() {
        assert_eq!(lines("on up 5 "), Vec::<String>::new());
        assert_eq!(lines("-x "), Vec::<String>::new());
        assert_eq!(
            suggest::<Bare>(&[], "x", &Somebody::player("")),
            Suggestions::default()
        );
        let number: [Param<Bare>; 1] = [Param {
            name: "count",
            shape: &Required(Whole(1, 5)),
        }];
        assert_eq!(
            suggest(&number, "", &Somebody::player("")),
            Suggestions::default()
        );
    }
    /// A value whose choices are those of the animal before it.
    #[derive(Debug)]
    struct Food;

    impl Kind<Bare> for Food {
        type Value = String;
        fn parse(&self, text: &str, _: &dyn Caller<Bare>) -> Result<String, super::super::Fault> {
            Ok(text.to_owned())
        }
        fn suggest(&self, _: &dyn Caller<Bare>, offers: &mut Offers<'_>) {
            offers.add(match offers.earlier("animal") {
                Some("black cat") => "fish",
                Some(_) => "grass",
                None => "anything",
            });
        }
        fn explain(&self) -> Message {
            Message::text("")
        }
    }

    #[test]
    fn choices_can_depend_on_what_stands_before() {
        arguments! {
            #[allow(dead_code, reason = "only the description is used")]
            struct Meal for Bare {
                animal: String = Required(Word),
                food: Option<String> = Optional(Food),
                later: Option<String> = Setting('l', Food),
            }
        }
        let texts = |line| suggest(Meal::PARAMS, line, &Somebody::player("")).texts;
        assert_eq!(texts("cow g"), ["grass"]);
        assert_eq!(texts("-l x 'black cat' "), ["fish"]);
        assert_eq!(texts("-l "), ["anything"]);
    }
}
