//! What was said while an owner was tried, as files.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::{fs, io};

use soulshale_plugin::calls::Data;

use super::super::answer::refusal;
use crate::refused::Reason;
use crate::tools::json;

/// A hint nobody knows.
pub(super) const LATER: &str = "_later";

/// The first messages of each form.
pub(super) struct Written {
    folder: PathBuf,
    owner: String,
    heard: RefCell<Heard>,
}

#[derive(Default)]
struct Heard {
    forms: BTreeSet<String>,
    /// By kind, `apply.request`.
    messages: Vec<(String, Data)>,
}

impl Written {
    pub(super) fn new(folder: PathBuf, owner: &str) -> Self {
        Self {
            folder,
            owner: owner.to_owned(),
            heard: RefCell::default(),
        }
    }

    pub(super) fn hear(&self, function: &str, request: Data, answer: &Data) {
        let refused = refusal(answer).map(|refused| refused.reason);
        // Hints nobody knows, which only the trial makes up.
        let is_odd = request.field(LATER).is_some() || refused == Some(Reason::NotUnderstood);
        if is_odd || has_bytes(&request) || has_bytes(answer) {
            return;
        }
        let change = match request.field("changes") {
            Some(Data::List(all)) => all.first().map(names),
            _ => None,
        };
        // One refusal for each reason is enough.
        let form = match &refused {
            Some(reason) => format!("{function} {}", reason.word()),
            None => format!(
                "{function} {:?} {change:?} {:?}",
                names(&request),
                names(answer)
            ),
        };
        let mut heard = self.heard.borrow_mut();
        if !heard.forms.insert(form) {
            return;
        }
        // It asks for nothing, so there is nothing to see.
        if function != "describe" {
            let kind = format!("{function}.request");
            heard.messages.push((kind, request));
        }
        let kind = if refused.is_some() {
            "refused"
        } else {
            function
        };
        let kind = format!("{kind}.answer");
        heard.messages.push((kind, answer.clone()));
    }

    pub(super) fn save(&self) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let mut last = 0;
        for file in fs::read_dir(&self.folder)? {
            let name = file?.file_name();
            let name = name.to_string_lossy();
            let Some((number, rest)) = name.split_once('-') else {
                continue;
            };
            if rest.split('.').next() == Some(&self.owner) {
                return Ok(());
            }
            last = last.max(number.parse().unwrap_or(0));
        }
        for (number, (kind, data)) in (last + 1..).zip(self.heard.take().messages) {
            let name = format!("{number:02}-{}.{kind}.json", self.owner);
            let text = serde_json::to_string_pretty(&json::from_data(data))?;
            fs::write(self.folder.join(name), text + "\n")?;
        }
        Ok(())
    }
}

/// The fields without the hints.
fn names(data: &Data) -> Vec<&String> {
    match data {
        Data::Fields(fields) => fields
            .keys()
            .filter(|name| !name.starts_with('_'))
            .collect(),
        _ => Vec::new(),
    }
}

fn has_bytes(data: &Data) -> bool {
    match data {
        Data::Bytes(_) => true,
        Data::List(all) => all.iter().any(has_bytes),
        Data::Fields(all) => all.values().any(has_bytes),
        _ => false,
    }
}
