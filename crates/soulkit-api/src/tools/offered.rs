//! Reading what another plugin offers to agents.

use std::collections::BTreeSet;

use soulshale_plugin::calls::{Data, FunctionInfo};

use super::more::{HAPPENED, More, reads};
use super::offer::{is_small, too_many, twice};
use super::{
    Description, Kind, MOST_GUIDE, MOST_MORE, MOST_TOOLS, Prompt, Resource, Tool, is_text,
    plain_name,
};
use crate::extension;
use crate::function::Access;
use crate::record::short;
use crate::value::{Fields, Form, Unknown, Value, Wrong};

/// A function that does not count, or the guide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    /// Its name; its place in the list if it has none.
    pub name: String,
    /// What is wrong with it.
    pub why: String,
}

/// What a plugin offers to agents, as another one has read it: what is good, and what is left out.
/// One mistake costs one function and not all of them.
///
/// It is the answer of `describe`, and an [extension](extension) that is added to `tools`.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Offered {
    /// The functions, each with a class that is known.
    pub tools: Vec<Tool>,
    /// How they work together.
    pub guide: Option<String>,
    /// What can be read by an address.
    pub resources: Vec<Resource>,
    /// Ready-made tasks.
    pub prompts: Vec<Prompt>,
    /// The kinds of events, which [`news_later`](super::news_later) asks for.
    pub events: Vec<Kind>,
    /// What does not count, and why.
    pub left_out: Vec<LeftOut>,
}

impl Offered {
    /// Leaves out what the plugin does not really offer as described: `functions` are those of its
    /// interface in [`apis`](soulshale_plugin::calls::apis). A function that changes something has to
    /// be restricted, or every plugin in a sandbox could call it.
    #[must_use]
    pub fn among(mut self, functions: &[FunctionInfo]) -> Self {
        let is_open = |name: &str| functions.iter().find(|f| f.name == name).map(|f| f.open);
        self.keep(is_open);
        self
    }

    /// `is_open` says of a function whether it is open, or nothing if it is not there.
    pub(super) fn keep(&mut self, is_open: impl Fn(&str) -> Option<bool>) {
        let left_out = &mut self.left_out;
        self.tools.retain(|tool| {
            let why = match (is_open(&tool.name), tool.access()) {
                (None, _) => "it is described, but the interface has no such function",
                (Some(true), Access::Restricted | Access::Change) => {
                    "it changes something or tells what is private, so it has to be restricted"
                }
                _ => return true,
            };
            left_out.push(LeftOut {
                name: tool.name.clone(),
                why: why.to_owned(),
            });
            false
        });
        // What leans on a function that is gone goes along, and so do events nobody can ask for.
        self.resources = checked(std::mem::take(&mut self.resources), &self.tools, left_out);
        self.prompts = checked(std::mem::take(&mut self.prompts), &self.tools, left_out);
        self.events = checked(std::mem::take(&mut self.events), &self.tools, left_out);
        let why = match is_open(HAPPENED) {
            _ if self.events.is_empty() => return,
            Some(false) => return,
            Some(true) => "happened tells everything, so it has to be restricted",
            None => "the interface has no function happened",
        };
        self.events.clear();
        left_out.push(LeftOut {
            name: Kind::LIST.to_owned(),
            why: why.to_owned(),
        });
    }

    fn take(&mut self, index: usize, data: &Data, names: &mut BTreeSet<String>) {
        let read = <Tool as Value>::read(data, Unknown::Skipped).and_then(|mut tool| {
            tool.class = tool.class.known();
            tool.verify()?;
            if index >= MOST_TOOLS {
                return Err(Wrong::new(format!("a plugin has at most {MOST_TOOLS}")));
            }
            let is_new = names.insert(tool.plain_name());
            is_new.then_some(tool).ok_or_else(twice)
        });
        match read {
            Ok(tool) => self.tools.push(tool),
            Err(wrong) => {
                let name = match data.field("name") {
                    Some(Data::Text(name)) => short(name),
                    _ => format!("number {}", index + 1),
                };
                let why = wrong.to_string();
                self.left_out.push(LeftOut { name, why });
            }
        }
    }
}

/// What of these is good, together with the functions there are.
fn checked<T: More>(all: Vec<T>, tools: &[Tool], left_out: &mut Vec<LeftOut>) -> Vec<T> {
    let mut good = Vec::new();
    for one in all {
        match one.verify(&reads(tools)) {
            Ok(()) => good.push(one),
            Err(wrong) => left_out.push(LeftOut {
                name: format!("{} in {}", short(one.name()), T::LIST),
                why: wrong.to_string(),
            }),
        }
    }
    good
}

/// Reads one of the lists beside the functions. Plugins of earlier versions have none.
fn more<T: More>(data: &Data, tools: &[Tool], left_out: &mut Vec<LeftOut>) -> Vec<T> {
    let all = match data.field(T::LIST) {
        None | Some(Data::Null) => return Vec::new(),
        Some(Data::List(all)) => all.as_slice(),
        Some(_) => {
            let (name, why) = (T::LIST.to_owned(), "it has to be a list".to_owned());
            left_out.push(LeftOut { name, why });
            return Vec::new();
        }
    };
    let (mut good, mut names) = (Vec::new(), BTreeSet::new());
    for (index, one) in all.iter().enumerate() {
        let read = T::read(one, Unknown::Skipped).and_then(|one| {
            if index >= MOST_MORE {
                return Err(too_many());
            }
            let is_new = names.insert(plain_name(one.name()));
            is_new.then_some(one).ok_or_else(twice)
        });
        match read {
            Ok(one) => good.push(one),
            Err(wrong) => left_out.push(LeftOut {
                name: format!("number {} in {}", index + 1, T::LIST),
                why: wrong.to_string(),
            }),
        }
    }
    checked(good, tools, left_out)
}

impl Fields for Offered {}

impl Value for Offered {
    fn form() -> Form {
        Description::form()
    }

    fn schema() -> Data {
        Description::schema()
    }

    fn into_data(self) -> Data {
        let Self {
            tools,
            guide,
            resources,
            prompts,
            events,
            ..
        } = self;
        let description = Description {
            tools,
            guide,
            resources,
            prompts,
            events,
        };
        description.into_data()
    }

    fn read(data: &Data, _: Unknown) -> Result<Self, Wrong> {
        is_small(data.size())?;
        let Some(Data::List(tools)) = data.field("tools") else {
            return Err(Wrong::new("it has to be a list").within("tools"));
        };
        let (mut offered, mut names) = (Self::default(), BTreeSet::new());
        for (index, tool) in tools.iter().enumerate() {
            offered.take(index, tool, &mut names);
        }
        let left_out = &mut offered.left_out;
        offered.resources = more(data, &offered.tools, left_out);
        offered.prompts = more(data, &offered.tools, left_out);
        offered.events = more(data, &offered.tools, left_out);
        let guide = data.field("guide").filter(|guide| **guide != Data::Null);
        let guide = guide.map(|guide| {
            let guide = String::read(guide, Unknown::Skipped)?;
            is_text(&guide, MOST_GUIDE).map(|()| guide)
        });
        match guide.transpose() {
            Ok(guide) => offered.guide = guide,
            Err(wrong) => offered.left_out.push(LeftOut {
                name: "guide".to_owned(),
                why: wrong.to_string(),
            }),
        }
        Ok(offered)
    }

    fn size(&self) -> usize {
        let guide = self.guide.as_ref().map_or(0, String::len);
        let more = self.resources.size() + self.prompts.size() + self.events.size();
        self.tools.size() + guide + more + 64
    }
}

impl extension::Description for Offered {
    fn names(&self) -> Vec<&str> {
        self.tools.iter().map(|tool| tool.name.as_str()).collect()
    }
}
