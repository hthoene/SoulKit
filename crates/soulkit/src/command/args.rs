//! The arguments of a command: their description, and which typed piece belongs to which.
//!
//! They are declared with [`arguments!`](crate::arguments).

use std::borrow::Cow;
use std::fmt::{self, Debug, Display};
use std::ops::Range;

use super::App;
use super::caller::Caller;
use super::fault::Fault;
use super::kind::{AnyKind, Kind, Rest};
use super::line::{Token, split};
use crate::message::Message;

/// One argument in the description of a command.
pub struct Param<A: App> {
    /// Its name in the usage.
    pub name: &'static str,
    /// Where it stands and what it takes.
    pub shape: &'static dyn Shape<A>,
}

impl<A: App> Clone for Param<A> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<A: App> Copy for Param<A> {}

impl<A: App> Debug for Param<A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Param")
            .field("name", &self.name)
            .field("shape", &self.shape)
            .finish()
    }
}

/// Where an argument stands and what it takes, whatever its values are.
pub trait Shape<A: App>: Debug + Sync {
    /// Where it stands.
    fn role(&self) -> Role;

    /// What it takes; `None` for flags without a value.
    fn kind(&self) -> Option<&dyn AnyKind<A>>;

    /// What counts for this sender when it is missing, if anything does.
    fn left_out(&self, _caller: &dyn Caller<A>) -> Option<Cow<'static, str>> {
        match self.role() {
            Role::Default(text) => Some(Cow::Borrowed(text)),
            _ => None,
        }
    }

    /// Whether that is offered to a player as well.
    fn offers_left_out(&self) -> bool {
        false
    }

    /// The setting it comes from, see [`Preset`](super::Preset).
    #[cfg(feature = "config")]
    fn preset(&self) -> Option<&dyn super::preset::AnyPreset> {
        None
    }
}

/// Where an argument stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Role {
    /// In its place, always.
    Required,
    /// In its place, if at all.
    Optional,
    /// In its place; this text counts when it is missing.
    Default(&'static str),
    /// Any number of pieces from its place on.
    Many,
    /// Anywhere, as this flag.
    Switch(Flag),
    /// Anywhere, behind this flag.
    Setting(Flag),
    /// Anywhere, as this flag, with a value behind it or without.
    Either(Flag),
    /// A flag that no longer does anything.
    Ignored(Flag),
    /// In front of the command's name, if at all.
    Before,
}

/// How a flag is typed: `-p`, `--page`, or both. One of them is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flag {
    /// Its word, without the dashes.
    pub word: Option<&'static str>,
    /// Its letter.
    pub letter: Option<char>,
}

impl Flag {
    /// A flag with only a letter.
    pub const fn letter(letter: char) -> Self {
        Self {
            word: None,
            letter: Some(letter),
        }
    }

    /// Both ways to type it, the word first.
    pub fn typed(self) -> impl Iterator<Item = String> {
        let word = self.word.map(|word| format!("--{word}"));
        word.into_iter()
            .chain(self.letter.map(|letter| format!("-{letter}")))
    }

    /// What the key of its text ends with: the word, or else the letter.
    pub fn key(self) -> String {
        let letter = || self.letter.map(String::from).unwrap_or_default();
        self.word.map_or_else(letter, str::to_owned)
    }
}

/// The way to type it that says more.
impl Display for Flag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.typed().next().unwrap_or_default())
    }
}

impl Role {
    /// How a flag is typed.
    pub const fn flag(self) -> Option<Flag> {
        match self {
            Self::Switch(flag) | Self::Setting(flag) | Self::Either(flag) | Self::Ignored(flag) => {
                Some(flag)
            }
            _ => None,
        }
    }

    /// Whether a value may stand behind the flag.
    const fn takes_value(self) -> bool {
        matches!(self, Self::Setting(_) | Self::Either(_))
    }

    /// Whether it stands behind the command's name in an order.
    pub(super) const fn has_place(self) -> bool {
        self.flag().is_none() && !matches!(self, Self::Before)
    }
}

/// An argument and the type of its values.
pub trait Form<A: App>: Shape<A> {
    /// What the command gets.
    type Out;

    /// Reads the pieces that belong to the argument.
    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller<A>,
    ) -> Result<Self::Out, Fault>;
}

/// An argument that must be there.
#[derive(Debug)]
pub struct Required<K>(pub K);
/// An argument that may be missing.
#[derive(Debug)]
pub struct Optional<K>(pub K);
/// An argument that is as good as typed like this when it is missing.
#[derive(Debug)]
pub struct Or<K>(pub K, pub &'static str);
/// Any number of arguments of the same type.
#[derive(Debug)]
pub struct Many<K>(pub K);
/// A flag.
#[derive(Debug)]
pub struct Switch(pub char);
/// A flag with a value behind it.
#[derive(Debug)]
pub struct Setting<K>(pub char, pub K);
/// A flag with a word, and perhaps a letter as well: `--raw`. In a command that has one, `--` in
/// front of a word always begins a flag.
///
/// ```
/// use soulkit::arguments;
/// use soulkit::command::kind::{PAGE, Word};
/// use soulkit::command::{App, LongEither, LongSetting, LongSwitch};
///
/// struct Zoo;
/// impl App for Zoo {
///     type Own = ();
///     type Effect = ();
/// }
///
/// arguments! {
///     struct Input for Zoo {
///         raw: bool = LongSwitch("raw", None),
///         page: Option<usize> = LongSetting("page", Some('p'), PAGE),
///         // `None` without the flag, `Some(None)` with nothing behind it.
///         evacuate: Option<Option<String>> = LongEither("evacuate", None, Word),
///     }
/// }
/// assert_eq!(Input::PARAMS.len(), 3);
/// ```
#[derive(Debug)]
pub struct LongSwitch(pub &'static str, pub Option<char>);
/// The same with a value behind it: `--page <page>`.
#[derive(Debug)]
pub struct LongSetting<K>(pub &'static str, pub Option<char>, pub K);
/// The same with a value that may be left out: `--seed [seed]`. Whatever stands behind it is the
/// value, unless it is a flag.
#[derive(Debug)]
pub struct LongEither<K>(pub &'static str, pub Option<char>, pub K);
/// A flag of older versions: accepted, without effect.
#[derive(Debug)]
pub struct Ignored(pub char);

/// An argument between the name of the group and that of the command, `/zoo pen-3 feed`: what the
/// command is about when that is not said by the place of the sender. Only for commands in a
/// [`Group`](super::Group). A command without it refuses a line that has one.
#[derive(Debug)]
pub struct Before<K>(pub K);

/// Reads one piece; a fault is moved from the text of the piece to its place in the line.
pub(super) fn parse<A: App, K: Kind<A>>(
    kind: &K,
    token: &Token<'_>,
    caller: &dyn Caller<A>,
) -> Result<K::Value, Fault> {
    let text = token.text();
    kind.parse(&text, caller).map_err(|fault| {
        let at = if fault.at == (0..text.len()) {
            token.start..token.end()
        } else {
            token.place(fault.at.start)..token.place(fault.at.end)
        };
        Fault::new(at, fault.what)
    })
}

impl<A: App, K: Kind<A>> Shape<A> for Required<K> {
    fn role(&self) -> Role {
        Role::Required
    }
    fn kind(&self) -> Option<&dyn AnyKind<A>> {
        Some(&self.0)
    }
}

impl<A: App, K: Kind<A>> Form<A> for Required<K> {
    type Out = K::Value;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller<A>,
    ) -> Result<K::Value, Fault> {
        match given.next() {
            Some(token) => parse(&self.0, &token, caller),
            // `assign` has made sure that it is there.
            None => Err(Fault::end(Message::new("common.missing").arg(""))),
        }
    }
}

impl<A: App, K: Kind<A>> Shape<A> for Optional<K> {
    fn role(&self) -> Role {
        Role::Optional
    }
    fn kind(&self) -> Option<&dyn AnyKind<A>> {
        Some(&self.0)
    }
}

impl<A: App, K: Kind<A>> Form<A> for Optional<K> {
    type Out = Option<K::Value>;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller<A>,
    ) -> Result<Self::Out, Fault> {
        given
            .next()
            .map(|token| parse(&self.0, &token, caller))
            .transpose()
    }
}

impl<A: App, K: Kind<A>> Shape<A> for Before<K> {
    fn role(&self) -> Role {
        Role::Before
    }
    fn kind(&self) -> Option<&dyn AnyKind<A>> {
        Some(&self.0)
    }
}

impl<A: App, K: Kind<A>> Form<A> for Before<K> {
    type Out = Option<K::Value>;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller<A>,
    ) -> Result<Self::Out, Fault> {
        given
            .next()
            .map(|token| parse(&self.0, &token, caller))
            .transpose()
    }
}

impl<A: App, K: Kind<A>> Shape<A> for Or<K> {
    fn role(&self) -> Role {
        Role::Default(self.1)
    }
    fn kind(&self) -> Option<&dyn AnyKind<A>> {
        Some(&self.0)
    }
    fn left_out(&self, caller: &dyn Caller<A>) -> Option<Cow<'static, str>> {
        Some(self.0.left_out(Cow::Borrowed(self.1), caller))
    }
}

impl<A: App, K: Kind<A>> Form<A> for Or<K> {
    type Out = K::Value;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller<A>,
    ) -> Result<K::Value, Fault> {
        match given.next() {
            Some(token) => parse(&self.0, &token, caller),
            None => self
                .0
                .parse(&self.0.left_out(Cow::Borrowed(self.1), caller), caller)
                .map_err(|fault| Fault::end(fault.what)),
        }
    }
}

impl<A: App, K: Kind<A>> Shape<A> for Many<K> {
    fn role(&self) -> Role {
        Role::Many
    }
    fn kind(&self) -> Option<&dyn AnyKind<A>> {
        Some(&self.0)
    }
}

impl<A: App, K: Kind<A>> Form<A> for Many<K> {
    type Out = Vec<K::Value>;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller<A>,
    ) -> Result<Self::Out, Fault> {
        given.map(|token| parse(&self.0, &token, caller)).collect()
    }
}

impl<A: App> Shape<A> for Switch {
    fn role(&self) -> Role {
        Role::Switch(Flag::letter(self.0))
    }
    fn kind(&self) -> Option<&dyn AnyKind<A>> {
        None
    }
}

impl<A: App> Form<A> for Switch {
    type Out = bool;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        _: &dyn Caller<A>,
    ) -> Result<bool, Fault> {
        Ok(given.next().is_some())
    }
}

impl<A: App, K: Kind<A>> Shape<A> for Setting<K> {
    fn role(&self) -> Role {
        Role::Setting(Flag::letter(self.0))
    }
    fn kind(&self) -> Option<&dyn AnyKind<A>> {
        Some(&self.1)
    }
}

impl<A: App, K: Kind<A>> Form<A> for Setting<K> {
    type Out = Option<K::Value>;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller<A>,
    ) -> Result<Self::Out, Fault> {
        given
            .next()
            .map(|token| parse(&self.1, &token, caller))
            .transpose()
    }
}

impl<A: App> Shape<A> for LongSwitch {
    fn role(&self) -> Role {
        Role::Switch(long(self.0, self.1))
    }
    fn kind(&self) -> Option<&dyn AnyKind<A>> {
        None
    }
}

impl<A: App> Form<A> for LongSwitch {
    type Out = bool;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        _: &dyn Caller<A>,
    ) -> Result<bool, Fault> {
        Ok(given.next().is_some())
    }
}

impl<A: App, K: Kind<A>> Shape<A> for LongSetting<K> {
    fn role(&self) -> Role {
        Role::Setting(long(self.0, self.1))
    }
    fn kind(&self) -> Option<&dyn AnyKind<A>> {
        Some(&self.2)
    }
}

impl<A: App, K: Kind<A>> Form<A> for LongSetting<K> {
    type Out = Option<K::Value>;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller<A>,
    ) -> Result<Self::Out, Fault> {
        given
            .next()
            .map(|token| parse(&self.2, &token, caller))
            .transpose()
    }
}

impl<A: App, K: Kind<A>> Shape<A> for LongEither<K> {
    fn role(&self) -> Role {
        Role::Either(long(self.0, self.1))
    }
    fn kind(&self) -> Option<&dyn AnyKind<A>> {
        Some(&self.2)
    }
}

impl<A: App, K: Kind<A>> Form<A> for LongEither<K> {
    type Out = Option<Option<K::Value>>;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller<A>,
    ) -> Result<Self::Out, Fault> {
        // The flag itself comes first.
        if given.next().is_none() {
            return Ok(None);
        }
        let value = given.next().map(|token| parse(&self.2, &token, caller));
        value.transpose().map(Some)
    }
}

const fn long(word: &'static str, letter: Option<char>) -> Flag {
    Flag {
        word: Some(word),
        letter,
    }
}

impl<A: App> Shape<A> for Ignored {
    fn role(&self) -> Role {
        Role::Ignored(Flag::letter(self.0))
    }
    fn kind(&self) -> Option<&dyn AnyKind<A>> {
        None
    }
}

impl<A: App> Form<A> for Ignored {
    type Out = ();

    fn read(&self, _: &mut dyn Iterator<Item = Token<'_>>, _: &dyn Caller<A>) -> Result<(), Fault> {
        Ok(())
    }
}

/// Which piece of a line belongs to which argument.
#[derive(Debug)]
pub struct Assigned<'a> {
    /// The argument by its number in the description, and its piece.
    given: Vec<(usize, Token<'a>)>,
    /// The first argument with a place of its own that can still get a piece.
    pub(super) next: usize,
    /// The flag whose value comes next.
    pub(super) awaiting: Option<usize>,
    /// The argument that takes the rest of the line, and where that starts.
    pub(super) rest: Option<(usize, usize)>,
    /// Whether `--` came: no more flags.
    pub(super) ended: bool,
}

impl<'a> Assigned<'a> {
    /// The names of the arguments and their pieces so far.
    pub(super) fn given<A: App>(
        &self,
        params: &[Param<A>],
    ) -> impl Iterator<Item = (&'static str, Token<'a>)> {
        let given = self.given.iter();
        given.filter_map(|&(param, token)| Some((params.get(param)?.name, token)))
    }

    /// Notes a flag. That of a setting counts only with its value.
    fn give_flag<A: App>(&mut self, params: &[Param<A>], param: usize, token: Token<'a>) {
        if !matches!(params[param].shape.role(), Role::Setting(_)) {
            self.given.push((param, token));
        }
    }

    pub(super) fn has(&self, param: usize) -> bool {
        self.given.iter().any(|&(given, _)| given == param)
    }
}

/// Gives a command its arguments one after the other.
pub struct Reader<'a, A: App> {
    given: Vec<(usize, Token<'a>)>,
    next: usize,
    caller: &'a dyn Caller<A>,
    /// What was wrong with the argument in front of the command, whose place does not count from
    /// the same start as those of the others.
    wrong_before: Option<Fault>,
}

impl<A: App> Debug for Reader<'_, A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader")
            .field("given", &self.given)
            .field("next", &self.next)
            .finish_non_exhaustive()
    }
}

impl<'a, A: App> Reader<'a, A> {
    /// Finds out which piece of the line belongs to which argument. Nothing is read yet, but
    /// everything that is missing or too much is an error here.
    pub fn new(
        params: &[Param<A>],
        line: &'a str,
        caller: &'a dyn Caller<A>,
    ) -> Result<Self, Fault> {
        let tokens = split(line, A::BRACKETS);
        let assigned = assign(params, line, &tokens, 0, caller)?;
        let awaiting = assigned.awaiting.map(|param| params[param].shape.role());
        if let Some(Role::Setting(flag)) = awaiting {
            return Err(Fault::end(
                Message::new("common.flag-value").arg(flag.to_string()),
            ));
        }
        for (index, param) in params.iter().enumerate() {
            if param.shape.role() == Role::Required && !assigned.has(index) {
                return Err(Fault::end(Message::new("common.missing").arg(param.name)));
            }
        }
        Ok(Reader {
            given: assigned.given,
            next: 0,
            caller,
            wrong_before: None,
        })
    }

    /// Adds what stands in front of the command.
    pub(super) fn with_before(mut self, params: &[Param<A>], before: Token<'a>) -> Self {
        let is_before = |param: &Param<A>| param.shape.role() == Role::Before;
        let param = params.iter().position(is_before);
        self.given.extend(param.map(|param| (param, before)));
        self
    }

    /// Whether a fault is one of the argument in front of the command.
    pub(super) fn is_before(&self, fault: &Fault) -> bool {
        self.wrong_before.as_ref() == Some(fault)
    }

    /// Reads the next argument of the description.
    pub fn next<F: Form<A>>(&mut self, form: &F) -> Result<F::Out, Fault> {
        let index = self.next;
        self.next += 1;
        let mut given = self.given.iter().filter(|(param, _)| *param == index);
        let read = form.read(&mut given.by_ref().map(|&(_, token)| token), self.caller);
        if let (Role::Before, Err(fault)) = (form.role(), &read) {
            self.wrong_before = Some(fault.clone());
        }
        read
    }
}

/// A valid line with another value for the argument `name`; `None` if there is no such argument, or
/// if it is a flag that takes a value or none.
pub fn with_value<A: App>(
    params: &[Param<A>],
    line: &str,
    (name, value): (&str, &str),
    caller: &dyn Caller<A>,
) -> Option<String> {
    let wanted = params.iter().position(|param| param.name == name)?;
    if matches!(params[wanted].shape.role(), Role::Before | Role::Either(_)) {
        return None;
    }
    let tokens = split(line, A::BRACKETS);
    let given = assign(params, line, &tokens, 0, caller).ok()?.given;
    let mut changed = line.to_owned();
    if let Some((_, token)) = given.iter().find(|(param, _)| *param == wanted) {
        changed.replace_range(token.start..token.end(), value);
        return Some(changed);
    }
    // In front of the arguments behind it.
    let has_place = |param: usize| params[param].shape.role().has_place();
    let later = given
        .iter()
        .filter(|&&(param, _)| param > wanted && has_place(param))
        .map(|(_, token)| token.start)
        .min();
    match later {
        Some(at) => changed.insert_str(at, &format!("{value} ")),
        None => changed = format!("{} {value}", line.trim_end()),
    }
    Some(changed)
}

/// What a piece of a line is, seen from the flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// `-a`, `-abc` or `--word`.
    Flags,
    /// The value of the flag before.
    Value(usize),
    /// `--`.
    End,
    /// Everything else.
    Plain,
}

/// Whether a piece is made of letters of flags. `-5` is a number and `-(x)` an expression.
pub(super) fn is_letters(raw: &str) -> bool {
    raw.strip_prefix('-').is_some_and(|letters| {
        !letters.is_empty() && letters.bytes().all(|b| b.is_ascii_alphabetic())
    })
}

/// Whether a piece is the word of a flag, for a command that has some.
pub(super) fn is_word<A: App>(params: &[Param<A>], raw: &str) -> bool {
    let word = raw.strip_prefix("--");
    word.is_some_and(|word| word.starts_with(|first: char| first.is_ascii_alphabetic()))
        && has_words(params)
}

/// Whether a command has flags with words.
pub(super) fn has_words<A: App>(params: &[Param<A>]) -> bool {
    let mut flags = params.iter().filter_map(|param| param.shape.role().flag());
    flags.any(|flag| flag.word.is_some())
}

/// The flags a piece is made of, each with its place in it and its argument, if the command has
/// such a flag. Nothing if it is no such piece.
fn flags<A: App>(params: &[Param<A>], raw: &str) -> Vec<(Range<usize>, Option<usize>)> {
    let find = |is_it: &dyn Fn(Flag) -> bool| {
        let mut params = params.iter();
        params.position(|param| param.shape.role().flag().is_some_and(is_it))
    };
    if is_word(params, raw) {
        let is_it = |flag: Flag| flag.word == raw.get(2..);
        return vec![(0..raw.len(), find(&is_it))];
    }
    if !is_letters(raw) {
        return Vec::new();
    }
    let letters = raw.char_indices().skip(1);
    letters
        .map(|(at, letter)| (at..at + 1, find(&|flag| flag.letter == Some(letter))))
        .collect()
}

/// The arguments whose values can follow a piece made of flags, the last one first.
fn values<A: App>(params: &[Param<A>], raw: &str) -> Vec<usize> {
    let flags = flags(params, raw).into_iter().rev();
    flags
        .filter_map(|(_, param)| param)
        .filter(|&param| params[param].shape.role().takes_value())
        .collect()
}

/// The argument a piece is the value of, if one is awaited. A flag is never the value of one that
/// does without.
fn awaited<A: App>(params: &[Param<A>], raw: &str, awaited: &mut Vec<usize>) -> Option<usize> {
    let is_flag = is_letters(raw) || raw == "--" || is_word(params, raw);
    while let Some(param) = awaited.pop() {
        if !is_flag || matches!(params[param].shape.role(), Role::Setting(_)) {
            return Some(param);
        }
    }
    None
}

/// What each piece is, and the flag whose value would come next.
fn classify<A: App>(params: &[Param<A>], tokens: &[Token<'_>]) -> (Vec<Class>, Option<usize>) {
    let mut classes = Vec::with_capacity(tokens.len());
    let mut waiting: Vec<usize> = Vec::new();
    let mut ended = false;
    for token in tokens {
        classes.push(
            if let Some(param) = awaited(params, token.raw, &mut waiting) {
                Class::Value(param)
            } else if ended {
                Class::Plain
            } else if token.raw == "--" {
                ended = true;
                Class::End
            } else if is_letters(token.raw) || is_word(params, token.raw) {
                waiting = values(params, token.raw);
                Class::Flags
            } else {
                Class::Plain
            },
        );
    }
    (classes, waiting.pop())
}

/// Gives every piece to an argument. `coming` more pieces are expected behind them.
pub(super) fn assign<'a, A: App>(
    params: &[Param<A>],
    line: &'a str,
    tokens: &[Token<'a>],
    coming: usize,
    caller: &dyn Caller<A>,
) -> Result<Assigned<'a>, Fault> {
    let (classes, awaiting) = classify(params, tokens);
    let is_whole = coming == 0;
    let mut left = coming + classes.iter().filter(|&&c| c == Class::Plain).count();
    let mut out = Assigned {
        given: Vec::with_capacity(tokens.len()),
        next: 0,
        awaiting: None,
        rest: None,
        ended: false,
    };
    for (index, (token, class)) in tokens.iter().zip(classes).enumerate() {
        match class {
            Class::End => out.ended = true,
            Class::Value(param) => {
                check_closed(token)?;
                out.given.push((param, *token));
            }
            Class::Flags => {
                for (at, param) in flags(params, token.raw) {
                    let Some(param) = param else {
                        let typed = token.raw[at.clone()].trim_start_matches('-');
                        let dashes = if at.len() == 1 { "-" } else { "--" };
                        let what =
                            Message::new("common.unknown-flag").arg(format!("{dashes}{typed}"));
                        return Err(Fault::new(
                            token.start + at.start..token.start + at.end,
                            what,
                        ));
                    };
                    out.give_flag(params, param, *token);
                }
            }
            Class::Plain => {
                let Some(param) = pick(params, out.next, &token.text(), (left, is_whole), caller)
                else {
                    let what = Message::new("common.surplus");
                    return Err(Fault::new(token.start..token.end(), what));
                };
                let rest = params[param].shape.kind().map_or(Rest::No, AnyKind::rest);
                if rest != Rest::No {
                    out.rest = Some((param, token.start));
                    take_rest(params, line, &tokens[index..], (param, rest), &mut out);
                    return Ok(out);
                }
                check_closed(token)?;
                out.given.push((param, *token));
                let many = params[param].shape.role() == Role::Many;
                out.next = if many { param } else { param + 1 };
                left -= 1;
            }
        }
    }
    out.awaiting = awaiting;
    Ok(out)
}

fn check_closed(token: &Token<'_>) -> Result<(), Fault> {
    match token.open {
        None => Ok(()),
        Some(at) => Err(Fault::new(at..at + 1, Message::new("common.unclosed"))),
    }
}

/// The argument from `next` on that a piece belongs to. Optional ones are left out when all
/// pieces are needed for the required ones, and when only a later one takes the text. While a line
/// is still being typed nobody knows how many pieces will come, so there an optional one keeps a
/// text that the required one behind it does not take.
fn pick<A: App>(
    params: &[Param<A>],
    next: usize,
    text: &str,
    (left, is_whole): (usize, bool),
    caller: &dyn Caller<A>,
) -> Option<usize> {
    let placed = |from: usize| {
        params
            .iter()
            .enumerate()
            .skip(from)
            .filter(|(_, param)| param.shape.role().has_place())
    };
    let fits = |param: &Param<A>| {
        param
            .shape
            .kind()
            .is_some_and(|kind| kind.fits(text, caller))
    };
    placed(next)
        .find(|&(index, param)| {
            if param.shape.role() == Role::Required {
                return true;
            }
            let needed = placed(index + 1)
                .filter(|(_, later)| later.shape.role() == Role::Required)
                .count();
            if left <= needed {
                let mut later = placed(index + 1).map(|(_, later)| later);
                let required = later.find(|later| later.shape.role() == Role::Required);
                return !is_whole && fits(param) && !required.is_some_and(fits);
            }
            fits(param) || {
                let mut required = false;
                !placed(index + 1)
                    .take_while(|(_, later)| {
                        !std::mem::replace(&mut required, later.shape.role() == Role::Required)
                    })
                    .any(|(_, later)| fits(later))
            }
        })
        .map(|(index, _)| index)
}

/// Gives the rest of the line to the argument `param`, except for flags at the very end.
fn take_rest<'a, A: App>(
    params: &[Param<A>],
    line: &'a str,
    tokens: &[Token<'a>],
    (param, rest): (usize, Rest),
    out: &mut Assigned<'a>,
) {
    let Some(first) = tokens.first() else { return };
    let text = &line[first.start..];
    let end_of_text = if rest == Rest::ButFlags && !out.ended {
        flags_at_the_end(params, text, tokens, param)
    } else {
        tokens.len()
    };
    let end = tokens[end_of_text - 1].end();
    out.given.push((
        param,
        if end_of_text == 1 && rest == Rest::ButFlags && first.open.is_none() {
            *first
        } else {
            Token {
                start: first.start,
                raw: &line[first.start..end],
                open: None,
                verbatim: true,
                brackets: first.brackets,
            }
        },
    ));
    let mut waiting: Vec<usize> = Vec::new();
    for token in &tokens[end_of_text..] {
        if let Some(param) = awaited(params, token.raw, &mut waiting) {
            out.given.push((param, *token));
            continue;
        }
        for (_, param) in flags(params, token.raw) {
            if let Some(param) = param {
                out.give_flag(params, param, *token);
            }
        }
        waiting = values(params, token.raw);
    }
    out.awaiting = waiting.pop();
}

/// How many values have to follow a piece made of flags.
fn waiting_settings<A: App>(params: &[Param<A>], raw: &str) -> usize {
    let is_setting = |param: &&usize| matches!(params[**param].shape.role(), Role::Setting(_));
    values(params, raw).iter().filter(is_setting).count()
}

/// From which piece on, but never the first, there are only flags and their values.
fn flags_at_the_end<A: App>(
    params: &[Param<A>],
    text: &str,
    tokens: &[Token<'_>],
    param: usize,
) -> usize {
    let kind = params[param].shape.kind();
    let keeps = |raw: &str, at: &Range<usize>| {
        let letter = raw[at.clone()].chars().next().filter(|_| at.len() == 1);
        let kept = letter.and_then(|letter| Some(kind?.keeps_flag(text, letter)));
        kept.unwrap_or(false)
    };
    let ours = |raw: &str| {
        let flags = flags(params, raw);
        let mut all = flags.iter();
        !flags.is_empty() && all.all(|(at, param)| param.is_some() && !keeps(raw, at))
    };
    // How many pieces behind it are its values.
    let behind = |index: usize| {
        let mut waiting = values(params, tokens[index].raw);
        let next = tokens[index + 1..].iter();
        next.take_while(|token| awaited(params, token.raw, &mut waiting).is_some())
            .count()
            .max(waiting_settings(params, tokens[index].raw))
    };
    // From the back: whether everything from a piece on is flags.
    let mut only_flags = vec![false; tokens.len() + 1];
    only_flags[tokens.len()] = true;
    for index in (1..tokens.len()).rev() {
        only_flags[index] = ours(tokens[index].raw) && {
            let next = index + 1 + behind(index);
            only_flags.get(next).copied().unwrap_or(false)
        };
    }
    only_flags
        .iter()
        .position(|&only| only)
        .unwrap_or(tokens.len())
}

#[cfg(test)]
mod tests {
    use super::super::bare::Bare;
    use super::super::kind::{
        Choice, CommandLine, Diagonals, OneDirection, PAGE, SWITCH, Whole, Word, Words,
    };
    use super::*;
    use crate::arguments;
    use crate::testing::{Rng, Somebody};

    fn console() -> Somebody<Bare> {
        Somebody::console("")
    }

    /// Declares arguments and shows what a line gives, or the marked fault.
    macro_rules! shown {
        ($line:expr, { $($field:ident: $out:ty = $form:expr),* $(,)? }) => {{
            arguments! { struct Input for Bare { $($field: $out = $form),* } }
            let line: &str = $line;
            match Reader::new(Input::PARAMS, line, &console()).and_then(|mut r| Input::read(&mut r)) {
                Ok(input) => {
                    let mut out: Vec<String> = Vec::new();
                    $(out.push(format!("{:?}", input.$field));)*
                    out.join(" ")
                }
                Err(fault) => {
                    let marked = fault.mark("", line).render(&|_| Some("<".into()));
                    format!("{} |{}", fault.what.render(&|_| None), marked.trim_start())
                }
            }
        }};
    }

    fn set(line: &str) -> String {
        shown!(line, {
            pattern: String = Required(Word),
            count: u32 = Or(Whole(1, 9), "1"),
            page: Option<usize> = Setting('p', PAGE),
            air: bool = Switch('a'),
            entities: bool = Switch('e'),
            _force: () = Ignored('f'),
        })
    }

    #[test]
    fn flags_stand_anywhere_and_together() {
        assert_eq!(set("stone"), r#""stone" 1 None false false ()"#);
        for line in [
            "-ae -p 2 stone 3",
            "stone -p 2 3 -ea",
            "stone -aep 2 3",
            "-f stone 3 -a -e -p 2",
        ] {
            assert_eq!(set(line), r#""stone" 3 Some(2) true true ()"#, "{line}");
        }
        assert_eq!(set("-- -a"), r#""-a" 1 None false false ()"#);
        assert_eq!(set("-5"), r#""-5" 1 None false false ()"#);
    }

    fn regen(line: &str) -> String {
        shown!(line, {
            world: String = Required(Word),
            title: Option<String> = Optional(Words),
            raw: bool = LongSwitch("raw", None),
            page: Option<usize> = LongSetting("page", Some('p'), PAGE),
            seed: Option<Option<i32>> = LongEither("seed", Some('s'), Whole(-9, 9)),
        })
    }

    #[test]
    fn flags_with_words_stand_anywhere() {
        assert_eq!(regen("a"), r#""a" None false None None"#);
        assert_eq!(regen("--raw a --page 2"), r#""a" None true Some(2) None"#);
        assert_eq!(regen("-p 2 a --raw"), r#""a" None true Some(2) None"#);
        assert_eq!(
            regen("a b c --seed -5 --raw"),
            r#""a" Some("b c") true None Some(Some(-5))"#
        );
        assert_eq!(
            regen("a b --seed --page 3"),
            r#""a" Some("b") false Some(3) Some(None)"#
        );
        assert_eq!(regen("a b -s"), r#""a" Some("b") false None Some(None)"#);
        assert_eq!(
            regen("-sp 3 4 a"),
            r#""a" None false Some(4) Some(Some(3))"#
        );
        assert_eq!(regen("-- --raw"), r#""--raw" None false None None"#);
    }

    #[test]
    fn faults_of_flags_with_words_name_their_place() {
        assert_eq!(regen("a --rw"), "common.unknown-flag |a --rw<");
        assert_eq!(regen("a --page"), "common.flag-value |a --page<");
        assert_eq!(regen("--seed x a"), "common.not-whole |--seed x< a");
        // Without such flags it is a text like others.
        assert_eq!(set("--raw"), r#""--raw" 1 None false false ()"#);
    }

    #[test]
    fn faults_name_their_place() {
        assert_eq!(set(""), "common.missing |<");
        assert_eq!(set("stone -ax"), "common.unknown-flag |stone -ax<");
        assert_eq!(set("stone 3 b -a"), "common.surplus |stone 3 b< -a");
        assert_eq!(set("stone 12 -a"), "common.out-of-range |stone 12< -a");
        assert_eq!(set("stone -p"), "common.flag-value |stone -p<");
        assert_eq!(set("stone -p x 2"), "common.not-whole |stone -p x< 2");
        assert_eq!(set("a[b c"), "common.unclosed |a[<b c");
    }

    #[test]
    fn optional_arguments_step_back_for_required_ones() {
        let replace = |line: &str| shown!(line, { from: Option<String> = Optional(Word), to: String = Required(Word) });
        assert_eq!(replace("stone"), r#"None "stone""#);
        assert_eq!(replace("dirt stone"), r#"Some("dirt") "stone""#);
    }

    #[test]
    fn optional_arguments_step_back_for_what_fits_better() {
        let perf = |line: &str| {
            shown!(line, {
                effect: Option<u8> = Optional(Choice(&[(&["neighbors"], 1)])),
                on: Option<bool> = Optional(SWITCH),
            })
        };
        assert_eq!(perf("on"), "None Some(true)");
        assert_eq!(perf("neighbors off"), "Some(1) Some(false)");
        assert_eq!(perf("light"), "common.not-in-list |light<");
        let stack = |line: &str| {
            shown!(line, {
                count: u32 = Or(Whole(1, 99), "1"),
                to: Vec<i32> = Many(Whole(0, 9)),
                way: bool = Switch('w'),
            })
        };
        assert_eq!(stack("5 1 -w 2 3"), "5 [1, 2, 3] true");
        // A fault of a default stands at the end.
        let me = |line: &str| shown!(line, { way: super::super::direction::Direction = Or(OneDirection(Diagonals::No), "me") });
        assert_eq!(me(""), "common.needs-view |<");
    }

    #[test]
    fn the_last_text_takes_the_rest_but_not_the_flags_at_the_end() {
        let generate = |line: &str| {
            shown!(line, {
                pattern: String = Required(Word),
                expression: String = Required(Words),
                hollow: bool = Switch('h'),
                page: Option<usize> = Setting('p', PAGE),
            })
        };
        assert_eq!(
            generate("stone x^2 + z^2 < 1 -h"),
            r#""stone" "x^2 + z^2 < 1" true None"#
        );
        assert_eq!(
            generate("-h stone (x -h) -h y"),
            r#""stone" "(x -h) -h y" true None"#
        );
        assert_eq!(
            generate("stone x  -x -hp 3"),
            r#""stone" "x  -x" true Some(3)"#
        );
        assert_eq!(generate("stone 'x y' -h"), r#""stone" "x y" true None"#);
        assert_eq!(generate("stone -- -x -h"), r#""stone" "-x -h" false None"#);
        assert_eq!(generate("stone :( -y"), r#""stone" ":( -y" false None"#);
        assert_eq!(generate("stone -x"), "common.unknown-flag |stone -x<");
    }

    #[test]
    fn a_command_line_keeps_everything() {
        let bind = |line: &str| shown!(line, { command: String = Required(CommandLine), all: bool = Switch('a') });
        assert_eq!(bind("-a /say 'x' -a"), r#""/say 'x' -a" true"#);
    }

    #[test]
    fn one_value_of_a_line_can_be_replaced() {
        arguments! {
            #[allow(dead_code, reason = "only the description is read")]
            struct Input for Bare {
                pattern: String = Required(Word),
                radius: u32 = Or(Whole(0, 99), "2"),
                times: u32 = Or(Whole(0, 99), "4"),
                mask: Option<&'static str> = Optional(Choice(&[(&["wool"], "wool")])),
                hollow: bool = Switch('h'),
            }
        }
        let with = |line: &str, name: &str, value: &str| {
            with_value(Input::PARAMS, line, (name, value), &console()).unwrap()
        };
        assert_eq!(with("-h stone 3 7", "radius", "5"), "-h stone 5 7");
        assert_eq!(with("stone -h", "radius", "5"), "stone -h 5");
        assert_eq!(with("stone wool", "radius", "5"), "stone 5 wool");
        assert_eq!(with("'a b' 3", "pattern", "\"c d\""), "\"c d\" 3");
        let other = with_value(Input::PARAMS, "stone", ("height", "5"), &console());
        assert_eq!(other, None);
    }

    #[test]
    fn random_lines_do_no_harm() {
        const PIECES: [&str; 16] = [
            "-", "--", "a", "p", "\"", "'", "\\", "[", "]", "{", " ", " ", "é", "3", "-a", "-p",
        ];
        let mut random = Rng::new(28);
        for _ in 0..20_000 {
            let line: String = (0..random.below(12))
                .filter_map(|_| random.pick(&PIECES).copied())
                .collect();
            set(&line);
            shown!(&line, {
                a: Option<u32> = Optional(Whole(1, 9)),
                rest: Option<String> = Optional(Words),
                page: Option<usize> = Setting('p', PAGE),
                q: Option<usize> = Setting('a', PAGE),
            });
        }
    }
}
