//! What a plugin offers to agents beside functions: things to read by an address, ready-made tasks,
//! and kinds of events. The first and the last lean on a function that reads, whose right counts for
//! them, too.

use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use soulshale_plugin::calls::Data;
use soulshale_plugin::{Ctx, Owner, Result as SdkResult};

use super::{Class, MOST_TEXT, MOST_TITLE, Schema, Tool, is_name, is_text};
use crate::api::Api;
use crate::refused::{Fault, Refused};
use crate::value::{Fields, Unknown, Value, Wrong};

/// The function of the interface that says what has happened. It is described nowhere, like
/// `describe`.
pub(super) const HAPPENED: &str = "happened";

/// How many resources, prompts and kinds of events a plugin can have, of each.
pub const MOST_MORE: usize = 32;

/// How many letters a prompt has at most.
pub const MOST_PROMPT: usize = 4000;

/// How many fields a prompt has at most.
pub const MOST_BLANKS: usize = 8;

/// How many bytes an event has at most.
pub const MOST_EVENT: usize = 4096;

/// Events a [`Feed`] keeps, and their bytes.
const KEPT: (usize, usize) = (256, 256 * 1024);
/// How long after the last question a [`Feed`] still keeps events.
const FOLLOWED: Duration = Duration::from_secs(60);

crate::record! {
    /// Something an agent, or whoever sits at it, can read by its address: what one of the functions
    /// that read answers to a fixed request.
    #[non_exhaustive]
    pub struct Resource {
        /// Its name, formed like that of a function.
        name: String,
        /// A name for people, at most 64 letters.
        title: Option<String>,
        /// What it holds, at most 600 letters.
        text: String,
        /// The function of this interface that answers it. It has to be of the class `read`.
        function: String,
        /// What the function is given. Missing: nothing.
        input: Data = no_fields(),
    }
}

crate::record! {
    /// A blank in a prompt, which a person fills in.
    #[non_exhaustive]
    pub struct Blank {
        /// Its name, formed like that of a function. In the prompt it stands in braces: `{player}`.
        name: String,
        /// What belongs there, at most 600 letters.
        text: String,
        /// Whether it has to be filled in. If one that need not be is empty, the lines of the prompt it
        /// stands in are left out.
        needed: bool = false,
    }
}

crate::record! {
    /// A ready-made task that a person picks for their agent.
    #[non_exhaustive]
    pub struct Prompt {
        /// Its name, formed like that of a function.
        name: String,
        /// A name for people, at most 64 letters.
        title: Option<String>,
        /// What it is for, at most 600 letters.
        text: String,
        /// Its blanks, at most 8.
        blanks: Vec<Blank> = Vec::new(),
        /// What the agent is told, at most 4000 letters.
        says: String,
        /// The functions of this interface it cannot do without. Whoever may not call them does not see
        /// the prompt.
        needs: Vec<String> = Vec::new(),
    }
}

crate::record! {
    /// A kind of event an agent can wait for.
    #[non_exhaustive]
    pub struct Kind {
        /// Its name, formed like that of a function, such as `sold`.
        name: String,
        /// When it happens, at most 600 letters.
        text: String,
        /// The function of this interface that would tell the same. It has to be of the class `read`,
        /// and whoever may not call it does not hear of the event.
        function: String,
        /// The JSON Schema of its fields. Missing: any.
        fields: Schema = Schema::any(),
        /// Whether its fields hold text strangers have written.
        foreign: bool = false,
    }
}

/// A record compares fields that have a default with it.
macro_rules! equal {
    ($($type:ty: $($field:ident)+;)*) => {$(
        impl PartialEq for $type {
            fn eq(&self, other: &Self) -> bool {
                $(self.$field == other.$field)&&+
            }
        }
    )*};
}
equal! {
    Resource: name title text function input;
    Blank: name text needed;
    Prompt: name title text blanks says needs;
    Kind: name text function fields foreign;
    Happened: number at name fields;
}

/// A request without fields.
fn no_fields() -> Data {
    ().into_data()
}

impl Resource {
    /// What this function answers without fields.
    pub fn new(
        name: impl Into<String>,
        text: impl Into<String>,
        function: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            title: None,
            text: text.into(),
            function: function.into(),
            input: no_fields(),
        }
    }

    /// Has a name for people.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Gives the function these fields.
    #[must_use]
    pub fn with(mut self, input: impl Value) -> Self {
        self.input = input.into_data();
        self
    }
}

impl Prompt {
    /// A task without blanks that needs no function.
    pub fn new(name: impl Into<String>, text: impl Into<String>, says: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            title: None,
            text: text.into(),
            blanks: Vec::new(),
            says: says.into(),
            needs: Vec::new(),
        }
    }

    /// Has a name for people.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Has a blank that has to be filled in.
    #[must_use]
    pub fn blank(self, name: impl Into<String>, text: impl Into<String>) -> Self {
        self.with(name.into(), text.into(), true)
    }

    /// Has a blank that can stay empty.
    #[must_use]
    pub fn may_blank(self, name: impl Into<String>, text: impl Into<String>) -> Self {
        self.with(name.into(), text.into(), false)
    }

    fn with(mut self, name: String, text: String, needed: bool) -> Self {
        self.blanks.push(Blank { name, text, needed });
        self
    }

    /// Cannot do without this function.
    #[must_use]
    pub fn needs(mut self, function: impl Into<String>) -> Self {
        self.needs.push(function.into());
        self
    }

    /// The text with its blanks filled in: `given` answers what belongs into the one with a name. The
    /// error is the first one that has to be filled in and is not.
    ///
    /// ```
    /// use soulkit_api::tools::Prompt;
    ///
    /// let prompt = Prompt::new("sell", "Sells something.", "Sell {item}.\nNot below {coins} coins.")
    ///     .blank("item", "What.")
    ///     .may_blank("coins", "The lowest price.");
    /// let fill = |coins| prompt.fill(|name| if name == "item" { Some("dirt") } else { coins });
    /// assert_eq!(fill(Some("5")), Ok("Sell dirt.\nNot below 5 coins.".to_owned()));
    /// assert_eq!(fill(None), Ok("Sell dirt.".to_owned()));
    /// assert_eq!(prompt.fill(|_| None), Err("item"));
    /// ```
    pub fn fill<'g>(&self, given: impl Fn(&str) -> Option<&'g str>) -> Result<String, &str> {
        let filled = |blank: &Blank| given(&blank.name).filter(|text| !text.trim().is_empty());
        let missing = self.blanks.iter().find(|b| b.needed && filled(b).is_none());
        if let Some(missing) = missing {
            return Err(&missing.name);
        }
        let mut lines = Vec::new();
        'lines: for line in self.says.lines() {
            // What was filled in is not looked through again: it may have braces of its own.
            let (mut text, mut rest) = (String::new(), line);
            while let Some((before, name, after)) = self.next_blank(rest) {
                let Some(word) = self.blanks.iter().find(|b| b.name == name).and_then(filled)
                else {
                    continue 'lines;
                };
                text.push_str(before);
                text.push_str(word);
                rest = after;
            }
            text.push_str(rest);
            lines.push(text);
        }
        Ok(lines.join("\n"))
    }

    /// The first blank in a text, with what stands before and behind it. Other braces are text.
    fn next_blank<'t>(&self, text: &'t str) -> Option<(&'t str, &'t str, &'t str)> {
        let mut from = 0;
        while let Some(at) = text.get(from..)?.find('{') {
            let open = from + at;
            let inside = text.get(open + 1..)?;
            if let Some((name, after)) = inside.split_once('}')
                && self.blanks.iter().any(|blank| blank.name == name)
            {
                return Some((text.get(..open)?, name, after));
            }
            from = open + 1;
        }
        None
    }
}

impl Kind {
    /// Events with any fields; `function` would tell the same.
    pub fn new(
        name: impl Into<String>,
        text: impl Into<String>,
        function: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            text: text.into(),
            function: function.into(),
            fields: Schema::any(),
            foreign: false,
        }
    }

    /// Has the fields of `F`.
    #[must_use]
    pub fn of<F: Fields>(mut self) -> Self {
        self.fields = Schema::of::<F>();
        self
    }

    /// Holds text strangers have written.
    #[must_use]
    pub fn foreign(mut self) -> Self {
        self.foreign = true;
        self
    }
}

/// What [`Offered`](super::Offered) and [`Tools`](super::Tools) hold beside functions.
pub(super) trait More: Value {
    /// What they are called in the description.
    const LIST: &'static str;
    fn name(&self) -> &str;
    /// Says what is wrong with it. `reads` answers whether a function reads; `None` if there is none.
    fn verify(&self, reads: &dyn Fn(&str) -> Option<bool>) -> Result<(), Wrong>;
}

fn verify_name(name: &str, title: Option<&str>, text: &str) -> Result<(), Wrong> {
    is_name(name).map_err(|wrong| wrong.within("name"))?;
    if let Some(title) = title {
        is_text(title, MOST_TITLE).map_err(|wrong| wrong.within("title"))?;
    }
    is_text(text, MOST_TEXT).map_err(|wrong| wrong.within("text"))
}

fn verify_reads(function: &str, reads: &dyn Fn(&str) -> Option<bool>) -> Result<(), Wrong> {
    match reads(function) {
        Some(true) => Ok(()),
        Some(false) => Err(Wrong::new("the function has to be of the class read")),
        None => Err(Wrong::new("there is no such function")),
    }
    .map_err(|wrong| wrong.within("function"))
}

impl More for Resource {
    const LIST: &'static str = "resources";

    fn name(&self) -> &str {
        &self.name
    }

    fn verify(&self, reads: &dyn Fn(&str) -> Option<bool>) -> Result<(), Wrong> {
        verify_name(&self.name, self.title.as_deref(), &self.text)?;
        verify_reads(&self.function, reads)?;
        match &self.input {
            Data::Fields(_) => Ok(()),
            other => Err(Wrong::other("fields", other).within("input")),
        }
    }
}

impl More for Prompt {
    const LIST: &'static str = "prompts";

    fn name(&self) -> &str {
        &self.name
    }

    fn verify(&self, reads: &dyn Fn(&str) -> Option<bool>) -> Result<(), Wrong> {
        verify_name(&self.name, self.title.as_deref(), &self.text)?;
        is_text(&self.says, MOST_PROMPT).map_err(|wrong| wrong.within("says"))?;
        if self.blanks.len() > MOST_BLANKS {
            let what = format!("a prompt has at most {MOST_BLANKS}");
            return Err(Wrong::new(what).within("blanks"));
        }
        let mut names = BTreeSet::new();
        for blank in &self.blanks {
            let checked = verify_name(&blank.name, None, &blank.text);
            let is_new = names.insert(blank.name.as_str());
            let checked = checked.and_then(|()| {
                let twice = || Wrong::new("another blank has this name");
                is_new.then_some(()).ok_or_else(twice)
            });
            checked.map_err(|wrong| wrong.within(&blank.name).within("blanks"))?;
        }
        match self.needs.iter().find(|name| reads(name).is_none()) {
            Some(name) => {
                let what = format!("there is no function {}", crate::record::short(name));
                Err(Wrong::new(what).within("needs"))
            }
            None => Ok(()),
        }
    }
}

impl More for Kind {
    const LIST: &'static str = "events";

    fn name(&self) -> &str {
        &self.name
    }

    fn verify(&self, reads: &dyn Fn(&str) -> Option<bool>) -> Result<(), Wrong> {
        verify_name(&self.name, None, &self.text)?;
        verify_reads(&self.function, reads)?;
        self.fields.verify().map_err(|wrong| wrong.within("fields"))
    }
}

/// Whether a function of this list reads.
pub(super) fn reads(tools: &[Tool]) -> impl Fn(&str) -> Option<bool> {
    move |name| {
        let tool = tools.iter().find(|tool| tool.name == name)?;
        Some(tool.class == Class::Read)
    }
}

crate::record! {
    /// What is asked of the events of a plugin.
    pub(super) struct Follows {
        /// Only those behind this one. Missing: from now on.
        after: Option<u64>,
    }
}

crate::record! {
    /// An event.
    #[non_exhaustive]
    pub struct Happened {
        /// Its number, which only goes up, also after a restart.
        number: u64,
        /// When it was, in seconds since 1970.
        at: u64,
        /// Its kind.
        name: String,
        /// Its fields.
        fields: Data = no_fields(),
    }
}

crate::record! {
    /// What has happened since the last question.
    #[non_exhaustive]
    pub struct News {
        /// The events, the oldest first.
        events: Vec<Happened> = Vec::new(),
        /// What to give as `after` for those that follow.
        last: u64,
        /// Whether some between `after` and these are gone.
        missed: bool = false,
    }
}

#[derive(Debug, Default)]
struct Kept {
    events: VecDeque<Happened>,
    bytes: usize,
    /// When somebody has asked last; `None` while it rests.
    asked: Option<Instant>,
    /// The number of the last event, whether it was kept or not.
    last: u64,
    /// Up to this number some are gone.
    gone: u64,
}

impl Kept {
    fn rest(&mut self) {
        (self.events, self.bytes, self.asked) = (VecDeque::new(), 0, None);
        self.gone = self.last;
    }

    fn is_followed(&mut self, now: Instant) -> bool {
        let is_late = |asked: Instant| now.saturating_duration_since(asked) > FOLLOWED;
        if self.asked.is_some_and(is_late) {
            self.rest();
        }
        self.asked.is_some()
    }

    fn tell(&mut self, happened: Happened) -> bool {
        self.last = happened.number;
        let bytes = happened.size();
        if bytes > MOST_EVENT {
            self.gone = self.last;
            return false;
        }
        self.bytes += bytes;
        self.events.push_back(happened);
        while self.events.len() > KEPT.0 || self.bytes > KEPT.1 {
            let Some(oldest) = self.events.pop_front() else {
                break;
            };
            self.bytes -= oldest.size();
            self.gone = oldest.number;
        }
        true
    }

    fn news(&mut self, after: Option<u64>, now: Instant) -> News {
        if !self.is_followed(now) {
            // What was before, nobody has kept.
            self.gone = self.last;
        }
        self.asked = Some(now);
        let new = self.events.iter();
        let new = new.filter(|one| after.is_some_and(|after| one.number > after));
        News {
            events: new.cloned().collect(),
            last: self.last,
            missed: after.is_some_and(|after| after < self.gone),
        }
    }
}

/// The events of a plugin for agents, for [`Tools::events`](super::Tools::events). It keeps the last
/// ones, and only while somebody asks for them, which a reader does about once a second. Clones share
/// them.
#[derive(Clone, Debug)]
pub struct Feed(Arc<Mutex<Kept>>);

fn since_1970() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

impl Default for Feed {
    fn default() -> Self {
        Self::new()
    }
}

impl Feed {
    /// Nothing has happened yet.
    pub fn new() -> Self {
        // A plugin that is loaded anew goes on behind its old numbers, so whoever has followed it
        // before learns that something may be missing.
        let start = u64::try_from(since_1970().as_millis()).unwrap_or_default();
        Self(Arc::new(Mutex::new(Kept {
            last: start,
            gone: start,
            ..Kept::default()
        })))
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether somebody follows. For a plugin that has to do something to know of its events.
    pub fn is_followed(&self) -> bool {
        self.kept().is_followed(Instant::now())
    }

    /// Tells an event of this kind. Its fields are made only if somebody follows. `false` if nobody
    /// does, or if it has more than [`MOST_EVENT`] bytes, which readers are told as a gap.
    pub fn tell<F: Fields>(&self, kind: &str, fields: impl FnOnce() -> F) -> bool {
        if !self.is_followed() {
            return false;
        }
        // Not under the lock: it is code of the plugin.
        let fields = fields().into_data();
        let mut kept = self.kept();
        let number = kept.last + 1;
        kept.tell(Happened {
            number,
            at: since_1970().as_secs(),
            name: kind.to_owned(),
            fields,
        })
    }

    pub(super) fn news(&self, after: Option<u64>) -> News {
        self.kept().news(after, Instant::now())
    }
}

/// Asks an interface `<plugin>:tools` what has happened behind the event with the number `after`, or
/// for a number to begin with, from any thread. While somebody follows, once a second is often enough,
/// and after a minute without a question the plugin keeps nothing any more. `reply` gets the answer as
/// with [`call_later`](super::call_later).
pub fn news_later(
    api: &Api,
    owner: Owner,
    after: Option<u64>,
    reply: impl FnOnce(&Ctx<'_>, Result<News, Fault>) -> SdkResult<()> + Send + 'static,
) -> Result<(), Fault> {
    let request = Follows { after }.into_data();
    let reply = move |ctx: &Ctx<'_>, answer| reply(ctx, read_news(answer));
    let called = api.functions().call_later(owner, HAPPENED, request, reply);
    called.map_err(Fault::of)
}

/// Reads what came back.
pub(super) fn read_news(answer: SdkResult<Data>) -> Result<News, Fault> {
    let answer = answer.map_err(Fault::of)?;
    if let Some(refused) = Refused::find(&answer) {
        return Err(refused.into());
    }
    Ok(News::read(&answer, Unknown::Skipped)?)
}

#[cfg(test)]
mod tests {
    use soulshale_plugin::data;

    use super::*;

    fn happened(number: u64, text: &str) -> Happened {
        Happened {
            number,
            at: 5,
            name: "sold".to_owned(),
            fields: data!({ "item": text }),
        }
    }

    #[test]
    fn a_feed_keeps_only_what_somebody_follows_and_says_what_is_gone() {
        let start = Instant::now();
        let mut kept = Kept::default();
        assert!(!kept.is_followed(start));
        assert_eq!(kept.news(None, start).last, 0);
        assert!(kept.tell(happened(1, "a")) && kept.tell(happened(2, "b")));
        let news = kept.news(Some(1), start);
        let numbers: Vec<_> = news.events.iter().map(|one| one.number).collect();
        assert_eq!((numbers, news.last, news.missed), (vec![2], 2, false));
        // Whoever begins hears nothing from before.
        assert_eq!(kept.news(None, start).events, []);
        // Too long, and too many.
        assert!(!kept.tell(happened(3, &"x".repeat(MOST_EVENT))));
        assert!(kept.news(Some(2), start).missed);
        for number in 4..=300 {
            kept.tell(happened(number, "c"));
        }
        let news = kept.news(Some(3), start);
        assert_eq!((news.events.len(), news.missed), (KEPT.0, true));
        assert!(!kept.news(Some(200), start).missed);
        // A minute later nobody follows any more.
        let later = start + FOLLOWED + Duration::from_secs(1);
        assert!(!kept.is_followed(later) && kept.events.is_empty());
        assert!(kept.news(Some(299), later).missed);
        assert!(!kept.news(Some(300), later).missed);
    }

    #[test]
    fn nobody_who_does_not_ask_costs_anything() {
        let feed = Feed::new();
        assert!(!feed.tell("sold", || -> () { panic!("made for nobody") }));
        let start = feed.news(None).last;
        assert!(feed.tell("sold", || ()));
        let news = read_news(Ok(feed.news(Some(start)).into_data())).unwrap();
        assert_eq!((news.events.len(), news.missed), (1, false));
        // Another one after a reload.
        assert!(Feed::new().news(Some(5)).missed);
    }

    #[test]
    fn what_is_filled_in_is_not_read_as_a_blank() {
        let prompt = Prompt::new("a", "b", "{x} {y} {z}")
            .blank("x", "One.")
            .blank("y", "Two.");
        let given = |name: &str| Some(if name == "x" { "{y}" } else { "2" });
        assert_eq!(prompt.fill(given), Ok("{y} 2 {z}".to_owned()));
    }
}
