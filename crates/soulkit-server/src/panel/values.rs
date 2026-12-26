//! Values with their versions, the same for settings and objects.

use std::collections::BTreeMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher as _, Hasher as _};
use std::sync::{Arc, OnceLock};

use soulkit::files::Problem;
use soulkit::message::Message;
use soulkit::texts;
use soulkit_api::panel::{
    At, Block, Choice, Mark, Options, Press, Pressed, Proposals, Stamped, Values,
};
use soulkit_api::{By, Reason, Refused, Value, Version};
use soulshale_plugin::calls::Data;

use super::No;
use super::files::{Buttons, Export, Import};
use crate::api::{Changers, version};

/// A longer value is only named with its length.
const LONG: usize = 256 << 10;
/// An answer goes on in the next one once it has so many bytes.
pub(super) const FULL: usize = 768 << 10;

/// A place whose values change: page, object, path.
pub(super) type Spot = (String, Option<String>, Option<String>);

/// What all pages of a plugin share.
#[derive(Clone, Default)]
pub(super) struct Shared {
    /// Mixed into the versions of secrets. A checksum alone would let anybody guess at leisure.
    key: Arc<RandomState>,
    pub(super) changers: Changers<Spot>,
    pub(super) plugin: Arc<OnceLock<Plugin>>,
}

type Words = Box<dyn Fn(&Message) -> String + Send + Sync>;

/// What the plugin itself does and says, for all pages with settings.
#[derive(Default)]
pub(super) struct Plugin {
    pub(super) then: Option<Box<dyn Fn() + Send + Sync>>,
    pub(super) words: Option<Words>,
}

impl Shared {
    /// Does what the plugin does after reading its settings again.
    pub(super) fn then(&self) {
        if let Some(then) = self.plugin.get().and_then(|plugin| plugin.then.as_ref()) {
            then();
        }
    }

    /// What is wrong with a setting, as text.
    pub(super) fn text(&self, problem: &Problem) -> String {
        match self.plugin.get().and_then(|plugin| plugin.words.as_ref()) {
            Some(words) => words(&problem.what),
            None => problem
                .what
                .render(&|key| texts::own(key).map(str::to_owned)),
        }
    }

    /// Why the settings could not be written.
    pub(super) fn unwritten(&self, problems: &[Problem]) -> Refused {
        let texts: Vec<_> = problems.iter().map(|one| self.text(one)).collect();
        let text = format!("the settings: {}", texts.join("; "));
        Refused::new(Reason::NotSaved, text)
    }

    /// The version of a value.
    pub(super) fn version(&self, value: Option<&Data>, is_secret: bool) -> Version {
        let Some(value) = value.filter(|_| is_secret) else {
            return version(value);
        };
        let mut hasher = self.key.build_hasher();
        hasher.write(&value.encode().unwrap_or_default());
        version(Some(&Data::Int(hasher.finish().cast_signed())))
    }

    /// A value that is in force and on the disk.
    pub(super) fn stamp(&self, block: &Block, value: Option<&Data>) -> Stamped {
        let version = self.version(value, block.is_secret());
        match value {
            _ if block.is_secret() => {
                Stamped::secret(value.is_some_and(|value| *value != Data::from("")), version)
            }
            Some(value) => {
                let mut stamped = Stamped::new(value.clone(), version);
                shorten(&mut stamped, LONG);
                stamped
            }
            None => Stamped::missing(),
        }
    }

    pub(super) fn last(&self, page: &str, object: Option<&str>, path: Option<&str>) -> Option<By> {
        self.changers.last(|(of, one, at)| {
            // A change nobody can say more about may have been this one.
            let is_path = at.is_none() || path.is_none() || at.as_deref() == path;
            of == page && one.as_deref() == object && is_path
        })
    }
}

/// Names a value with more bytes than this only with its length.
pub(super) fn shorten(stamped: &mut Stamped, most: usize) {
    let size = stamped.value.as_ref().map_or(0, Value::size);
    if size > most {
        (stamped.value, stamped.long) = (None, u64::try_from(size).ok());
    }
}

/// The places in a request at which something is wrong. All conflicts come first: whoever has seen
/// something old has to look again in any case.
#[derive(Default)]
pub(super) struct Wrongs {
    conflicts: Vec<At>,
    invalid: Vec<At>,
}

impl Wrongs {
    pub(super) fn conflict(&mut self, mut at: At, by: Option<By>) {
        at.by = by;
        self.conflicts.push(at);
    }

    pub(super) fn invalid(&mut self, at: At) {
        self.invalid.push(at);
    }

    /// The places of a refusal of this kind.
    pub(super) fn take(&mut self, refused: &Refused) {
        match refused.reason {
            Reason::Conflict => self.conflicts.extend(refused.places()),
            Reason::Invalid => self.invalid.extend(refused.places()),
            _ => {}
        }
    }

    pub(super) const fn is_empty(&self) -> bool {
        self.conflicts.is_empty() && self.invalid.is_empty()
    }

    pub(super) fn end(self) -> Result<(), Refused> {
        if !self.conflicts.is_empty() {
            let text = "somebody else has changed this meanwhile";
            return Err(Refused::new(Reason::Conflict, text).at_places(self.conflicts));
        }
        if !self.invalid.is_empty() {
            let text = "a value is not allowed";
            return Err(Refused::new(Reason::Invalid, text).at_places(self.invalid));
        }
        Ok(())
    }
}

/// Only these values, from this one on, as many as fit into an answer.
pub(super) fn cut(
    all: BTreeMap<String, Stamped>,
    paths: Option<&[String]>,
    after: Option<&str>,
) -> Result<Values, Refused> {
    if let Some(path) = paths
        .into_iter()
        .flatten()
        .find(|path| !all.contains_key(*path))
    {
        return Err(Refused::not_found(&format!("value {path}")));
    }
    let mut values = Values::new(BTreeMap::new());
    let mut size = 0;
    for (path, value) in all {
        let is_wanted = paths.is_none_or(|paths| paths.contains(&path));
        if !is_wanted || after.is_some_and(|after| *path <= *after) {
            continue;
        }
        size += path.len() + value.size();
        if size > FULL && !values.values.is_empty() {
            values.next = values.values.last_key_value().map(|(path, _)| path.clone());
            break;
        }
        values.values.insert(path, value);
    }
    Ok(values)
}

type Propose = Box<dyn Fn(&Options) -> Vec<Choice> + Send + Sync>;
type Run = Box<dyn Fn(&Press) -> Result<Pressed, No> + Send + Sync>;

/// What an author adds to a page by hand.
#[derive(Default)]
pub(super) struct Extras {
    /// Blocks that hold no value of the page.
    pub(super) blocks: Vec<Block>,
    pub(super) options: BTreeMap<String, Propose>,
    buttons: BTreeMap<String, (Block, Run)>,
    pub(super) files: Buttons,
}

/// So many proposals come without a wish.
const PROPOSALS: usize = 50;

impl Extras {
    pub(super) fn button(&mut self, block: Block, run: Run) {
        self.blocks.push(block.clone());
        self.buttons.insert(block.id().to_owned(), (block, run));
    }

    pub(super) fn import(&mut self, import: Import) {
        self.blocks.push(self.files.import(import));
    }

    pub(super) fn export(&mut self, export: Export) {
        self.blocks.push(self.files.export(export));
    }

    pub(super) fn has_buttons(&self) -> bool {
        !self.buttons.is_empty()
    }

    pub(super) fn propose(&self, options: &Options) -> Result<Proposals, Refused> {
        let propose = self.options.get(&options.path);
        let propose = propose
            .ok_or_else(|| Refused::not_found(&format!("proposals for {}", options.path)))?;
        let typed = options.text.as_deref().unwrap_or_default().to_lowercase();
        let has = |text: &str| text.to_lowercase().contains(&typed);
        let mut all = propose(options);
        all.retain(|one| has(&one.value) || one.title.as_deref().is_some_and(has));
        let most = options
            .count
            .map_or(PROPOSALS, |count| count as usize)
            .min(PROPOSALS);
        let is_more = all.len() > most;
        all.truncate(most);
        let mut proposals = Proposals::new(all);
        proposals.more = is_more;
        Ok(proposals)
    }

    pub(super) fn press(&self, press: &Press) -> Result<Pressed, No> {
        let button = self.buttons.get(&press.button);
        let (block, run) = button.ok_or_else(|| Refused::not_found("such button"))?;
        typed(block, press)?;
        run(press)
    }
}

/// Whether what was typed fits the fields of a button.
pub(super) fn typed(button: &Block, press: &Press) -> Result<(), Refused> {
    let fields = button.blocks();
    let mut wrongs = Wrongs::default();
    for (path, value) in &press.values {
        let field = fields.iter().find(|field| field.path() == Some(path));
        let checked = match field {
            Some(field) => field.check_own(value).map_err(|wrong| wrong.to_string()),
            None => Err("the button does not ask for it".to_owned()),
        };
        if let Err(text) = checked {
            wrongs.invalid(At::new(0).path(path).text(text));
        }
    }
    wrongs.end()
}

/// Makes the block of a value that is worked out of others.
pub(super) fn made_of(block: Block, needs: &[&str]) -> Block {
    let block = block.mark(Mark::Locked);
    if needs.is_empty() {
        return block;
    }
    block.made_of(needs.iter().copied())
}

/// Whether what somebody has typed and not saved can stand at these paths, `None` for nothing.
pub(super) fn unsaved(
    typed: &BTreeMap<String, Data>,
    block: impl Fn(&str) -> Option<Block>,
) -> Result<Vec<(&String, Option<&Data>)>, Refused> {
    let mut wrongs = Wrongs::default();
    let mut all = Vec::new();
    for (path, value) in typed {
        let block = block(path).ok_or_else(|| Refused::not_found(&format!("value {path}")))?;
        let checked = match value {
            _ if block.is_secret() => Err("a secret is only sent to be saved".to_owned()),
            Data::Null if block.is_optional() => {
                all.push((path, None));
                Ok(())
            }
            value => {
                all.push((path, Some(value)));
                block.check_own(value).map_err(|wrong| wrong.to_string())
            }
        };
        if let Err(text) = checked {
            wrongs.invalid(At::new(0).path(path).text(text));
        }
    }
    wrongs.end().map(|()| all)
}

/// `delay-seconds` as people read it.
pub(super) fn title(name: &str) -> String {
    let mut letters = name
        .chars()
        .map(|c| if matches!(c, '-' | '_') { ' ' } else { c });
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + &letters.collect::<String>()
}

/// An explanation in one paragraph; what stands apart stays apart.
pub(super) fn help(about: &str) -> String {
    let parts = about.split("\n\n");
    let parts = parts.map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "));
    parts
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}
