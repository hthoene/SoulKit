//! What became of the last requests.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};

use soulkit::message::Message;
use soulkit_api::panel::{End, Progress};
use soulkit_api::{Reason, Refused, Value as _};
use soulshale_plugin::calls::Data;

use super::Unsaved;
use super::speech::{no, told};
use crate::soon::{Pass, Passed};

/// So many requests are remembered.
const MOST: usize = 1024;
/// So many bytes their answers have at most.
const MOST_BYTES: usize = 1 << 20;
/// So many are at work at the same time.
const MOST_RUNNING: usize = 64;

/// The plugin that has asked, and the number it has given.
type Name = (String, String);

/// The last requests, by the plugin that has made them.
#[derive(Default)]
pub(super) struct Requests(Mutex<Known>);

#[derive(Default)]
struct Known {
    all: HashMap<Name, State>,
    /// Those that are over, the oldest first.
    over: VecDeque<Name>,
    bytes: usize,
}

enum State {
    Running,
    Over(Over),
}

/// How a request has ended.
pub(super) struct Over {
    pub(super) answer: Data,
    pub(super) end: End,
    /// What has to be written before it has really ended.
    pub(super) passes: Vec<Pass>,
    /// Asked once, after that.
    pub(super) unsaved: Vec<Unsaved>,
    pub(super) text: Option<String>,
}

impl Over {
    pub(super) const fn new(answer: Data, end: End) -> Self {
        Self {
            answer,
            end,
            passes: Vec::new(),
            unsaved: Vec::new(),
            text: None,
        }
    }

    /// Notes what is not on the disk although everything is written.
    pub(super) fn settle(&mut self) {
        let texts = self.unsaved.drain(..).filter_map(|ask| ask());
        let text = texts.collect::<Vec<_>>().join("; ");
        if !text.is_empty() {
            (self.end, self.text) = (End::Unsaved, Some(text));
        }
    }

    fn progress(&mut self) -> Progress {
        let mut failure = None;
        self.passes.retain(|pass| match pass.state() {
            Passed::Done => false,
            Passed::Failed(why) => {
                failure = Some(why);
                true
            }
            _ => true,
        });
        if !self.passes.is_empty() {
            let text = failure.map_or_else(
                || told(&Message::new("common.panel.saving")),
                |why| told(&Message::new("common.panel.not-written").arg(why)),
            );
            return Progress::going_on().text(text).can_stop(false);
        }
        self.settle();
        if let (End::Done, Data::Fields(answer)) = (&self.end, &mut self.answer) {
            answer.insert("saved".to_owned(), true.into());
        }
        let mut progress = Progress::over(self.end.clone(), Some(self.answer.clone()));
        progress.text.clone_from(&self.text);
        progress
    }
}

fn running(id: &str) -> Data {
    Data::Fields([("order".to_owned(), id.into())].into())
}

impl Requests {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What this request was answered before, if it was.
    pub(super) fn answer(&self, by: &str, id: &str) -> Option<Data> {
        let name = (by.to_owned(), id.to_owned());
        Some(match self.known().all.get(&name)? {
            State::Running => running(id),
            State::Over(over) => over.answer.clone(),
        })
    }

    /// Notes that a request is at work. An answer if somebody else was faster with it.
    pub(super) fn begin(&self, by: &str, id: &str) -> Result<Option<Data>, Refused> {
        let mut known = self.known();
        let name = (by.to_owned(), id.to_owned());
        match known.all.get(&name) {
            Some(State::Running) => return Ok(Some(running(id))),
            Some(State::Over(over)) => return Ok(Some(over.answer.clone())),
            None => {}
        }
        if known.all.len() - known.over.len() >= MOST_RUNNING {
            return Err(no(Reason::Busy, &Message::new("common.panel.too-much")));
        }
        known.all.insert(name, State::Running);
        Ok(None)
    }

    /// Somebody else knows about this one from now on.
    pub(super) fn leave(&self, by: &str, id: &str) {
        self.known().all.remove(&(by.to_owned(), id.to_owned()));
    }

    /// Notes how it has ended, and gives the answer back.
    pub(super) fn end(&self, by: &str, id: &str, over: Over) -> Data {
        let answer = over.answer.clone();
        let name = (by.to_owned(), id.to_owned());
        let mut known = self.known();
        known.bytes += answer.size();
        known.over.push_back(name.clone());
        known.all.insert(name, State::Over(over));
        // The last one stays, however long it is.
        while known.over.len() > 1 && (known.over.len() > MOST || known.bytes > MOST_BYTES) {
            let oldest = known.over.pop_front();
            if let Some(State::Over(over)) = oldest.and_then(|name| known.all.remove(&name)) {
                known.bytes = known.bytes.saturating_sub(over.answer.size());
            }
        }
        answer
    }

    /// How far it is.
    pub(super) fn progress(&self, by: &str, id: &str) -> Option<Progress> {
        let name = (by.to_owned(), id.to_owned());
        Some(match self.known().all.get_mut(&name)? {
            State::Running => Progress::going_on()
                .text(told(&Message::new("common.panel.at-work")))
                .can_stop(false),
            State::Over(over) => over.progress(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_done_once_and_the_oldest_are_forgotten() {
        let requests = Requests::default();
        let over = |size: usize| Over::new("x".repeat(size).into(), End::Refused);
        assert_eq!(requests.begin("a", "1"), Ok(None));
        assert_eq!(requests.begin("a", "1"), Ok(Some(running("1"))));
        // The number of another plugin is another one.
        assert_eq!(requests.answer("b", "1"), None);
        requests.end("a", "1", over(3));
        assert_eq!(requests.begin("a", "1"), Ok(Some("xxx".into())));
        for id in 0..MOST {
            requests.end("b", &id.to_string(), over(1));
        }
        assert_eq!(requests.answer("a", "1"), None);
        assert!(requests.answer("b", "0").is_some());
        requests.end("b", "long", over(MOST_BYTES * 2));
        assert!(requests.answer("b", "long").is_some());
        assert_eq!(requests.known().all.len(), 1);
        requests.end("b", "short", over(1));
        assert_eq!(requests.known().bytes, Data::from("x").size());
        for id in 0..MOST_RUNNING {
            assert_eq!(requests.begin("c", &id.to_string()), Ok(None));
        }
        assert!(requests.begin("c", "more").is_err());
    }
}
