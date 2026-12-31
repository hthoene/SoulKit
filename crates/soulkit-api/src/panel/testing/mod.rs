//! A panel that tries out an owner, without a server: whether it keeps what
//! [`docs/panel.md`](https://github.com/hthoene/SoulKit/blob/main/docs/panel.md) says. For the tests of a plugin.
//!
//! ```no_run
//! # fn owner() -> Box<dyn soulkit_api::panel::Owner> { unimplemented!() }
//! use soulkit_api::panel::testing::Trial;
//!
//! // With SoulKit, `Panel::pages` of `soulkit-server` is one.
//! let owner = owner();
//! let tried = Trial::new(&*owner).run();
//! assert!(tried.values > 0);
//! ```

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use soulkit::testing::Rng;
use soulshale_plugin::calls::{Data, PluginApi, apis};
use soulshale_plugin::scheduler::run_async;
use soulshale_plugin::{Error, Result as SdkResult};

use super::answer::refusal;
use super::{
    Apply, Asked, Asks, Block, Change, Changed, Checked, Description, FUNCTIONS, Limits, NAME,
    Order, Origin, Outcome, Owner, PageInfo, PageText, Person, Progress, Read, Reader, Stamped,
    VERSION, Values, Verb, readable, verify, verify_page,
};
use crate::refused::{Fault, Reason, Refused};
use crate::value::{Shown, Value};
use crate::versions::Version;

mod chosen;
mod files;
mod objects;
mod one;
mod samples;
mod written;

use objects::Objects;
use one::One;
pub use samples::{other, wrong};
use written::Written;

/// So often a plugin on a server is asked whether it has written by now.
const LOOKS: Duration = Duration::from_millis(50);

type Ask<'a> = dyn Fn(&str, Data) -> SdkResult<Data> + 'a;
type Hook<'a, T = ()> = Box<dyn Fn(T) + 'a>;
type Found<T = ()> = Result<T, String>;

/// Plays a panel against an owner: old versions, the same request twice, a wrong value among right
/// ones, unknown fields, objects that come and go. With the hooks also a full disk, a stop, and an
/// edit by hand.
///
/// It changes values and puts them back, also those edited by hand. A secret cannot be put back, since
/// nobody is told what it was: see [`Trial::secrets`]. So it gets an owner of its own, with at least one
/// object on each page that has objects.
#[must_use = "nothing is tried before `run`"]
pub struct Trial<'a> {
    ask: Box<Ask<'a>>,
    has: Vec<&'static str>,
    settle: Hook<'a>,
    disk: Option<Hook<'a, bool>>,
    restart: Option<Hook<'a>>,
    by_hand: Vec<(Place, String, Hook<'a>)>,
    examples: BTreeMap<String, (String, BTreeMap<String, Data>)>,
    values: BTreeMap<String, Data>,
    /// Whether secrets are changed.
    is_secrets_too: bool,
    /// The values of the place it is at that a change has named.
    touched: RefCell<BTreeSet<String>>,
    /// Texts that must not be in any answer.
    secrets: RefCell<Vec<String>>,
    faults: RefCell<Vec<String>>,
    /// New for each trial, so that a plugin that goes on running does not take its requests for those
    /// of the last one.
    run: u128,
    ids: Cell<u32>,
    tried: Cell<Tried>,
    written: Option<Written>,
}

impl std::fmt::Debug for Trial<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Trial").field(&self.has).finish()
    }
}

/// How much a [`Trial`] could try.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Tried {
    /// Pages.
    pub pages: usize,
    /// Values that were changed.
    pub values: usize,
    /// Objects that were made and removed.
    pub objects: usize,
    /// Secrets that were set.
    pub secrets: usize,
}

/// Where values are.
#[derive(Clone, Debug)]
struct Place {
    page: String,
    object: Option<String>,
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "page {}", self.page)?;
        let Some(object) = &self.object else {
            return Ok(());
        };
        write!(f, ", object {object}")
    }
}

/// How `apply` has ended.
struct Applied {
    id: String,
    changes: Vec<Change>,
    done: Vec<Changed>,
    saved: bool,
}

impl<'a> Trial<'a> {
    /// Tries this one.
    pub fn new(owner: &'a (impl Owner + ?Sized)) -> Self {
        let has = FUNCTIONS.iter().map(|(name, _)| *name);
        let has = has.filter(|name| owner.has(name)).collect();
        Self::with(
            has,
            |function, request| Ok(owner.answer(function, &request)),
        )
    }

    /// Tries whatever answers here, such as a plugin on a server. `has` are the functions there are.
    pub fn with(has: Vec<&'static str>, ask: impl Fn(&str, Data) -> SdkResult<Data> + 'a) -> Self {
        Self {
            ask: Box::new(ask),
            has,
            settle: Box::new(|()| {}),
            disk: None,
            restart: None,
            by_hand: Vec::new(),
            examples: BTreeMap::new(),
            values: BTreeMap::new(),
            is_secrets_too: true,
            touched: RefCell::default(),
            secrets: RefCell::default(),
            faults: RefCell::default(),
            run: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos()),
            ids: Cell::new(0),
            tried: Cell::default(),
            written: None,
        }
    }

    /// Tries the pages of a plugin on this server: `Trial::on_server("shop")`. It waits
    /// for the disk, so run it on a thread of its own, in a native plugin: a call in the sandbox has not
    /// that much time. It leaves [secrets](Self::secrets) alone, which may be in use there.
    pub fn on_server(plugin: &str) -> Trial<'static> {
        let name = format!("{plugin}:{NAME}");
        let all = apis().unwrap_or_default().into_iter();
        let offered = all.filter(|api| api.name == name).map(|api| api.version);
        let version = readable(offered).map_or(VERSION, |found| found.look_for);
        let api = Arc::new(PluginApi::named(name, version));
        let has = FUNCTIONS.iter().map(|(name, _)| *name);
        let has = has.filter(|name| api.has(name)).collect();
        Trial::with(has, move |function, request| {
            let (api, function) = (Arc::clone(&api), function.to_owned());
            let (way, answer) = channel();
            // Only there a page may take its time.
            run_async(move || {
                let _ = way.send(api.call_from_thread(&function, request));
            })?;
            let gone = |_| Error::msg("the plugin that asks was switched off");
            answer.recv().map_err(gone)?
        })
        .settled(|| std::thread::sleep(LOOKS))
        .secrets(false)
    }

    /// Lets everything happen that waits for later, such as saving. `Soon::finish` does.
    pub fn settled(mut self, settle: impl Fn() + 'a) -> Self {
        self.settle = Box::new(move |()| settle());
        self
    }

    /// Whether secrets are tried as well. **Each gets a random value, and what it was is lost.** Only one
    /// that was missing before is taken away again. [`on_server`](Self::on_server) leaves them alone
    /// without this, everything else tries them.
    pub fn secrets(mut self, is_tried: bool) -> Self {
        self.is_secrets_too = is_tried;
        self
    }

    /// Fills the disk, or empties it again: with `true` writing fails from now on.
    pub fn full_disk(mut self, set: impl Fn(bool) + 'a) -> Self {
        self.disk = Some(Box::new(set));
        self
    }

    /// Stops the plugin as a server does, and starts it again with the same files.
    pub fn restarted(mut self, restart: impl Fn() + 'a) -> Self {
        self.restart = Some(Box::new(move |()| restart()));
        self
    }

    /// Changes this value in the file, past the plugin.
    pub fn by_hand(
        mut self,
        page: &str,
        object: Option<&str>,
        path: &str,
        edit: impl Fn() + 'a,
    ) -> Self {
        let place = Place {
            page: page.to_owned(),
            object: object.map(str::to_owned),
        };
        let edit = Box::new(move |()| edit());
        self.by_hand.push((place, path.to_owned(), edit));
        self
    }

    /// A name and values for a new object of this page. Without it the first object of the page
    /// is copied, as `trial-1`.
    pub fn example(mut self, page: &str, name: &str, values: BTreeMap<String, Data>) -> Self {
        let example = (name.to_owned(), values);
        self.examples.insert(page.to_owned(), example);
        self
    }

    /// Another value for this path that the owner takes. Needed where the shape does not say
    /// enough, such as for the id of a block.
    pub fn value(mut self, path: &str, value: impl Into<Data>) -> Self {
        self.values.insert(path.to_owned(), value.into());
        self
    }

    /// Writes messages down while it tries, as files `<number>-<owner>.<function>.request.json` and
    /// `….answer.json` in this folder: the first ones of each form, not every single one. Pieces of
    /// files are left out, since text has no form for bytes, and so is what the owner did not
    /// understand. If there are messages of this owner already, they stay and nothing is written.
    pub fn write_down(mut self, folder: impl Into<PathBuf>, owner: &str) -> Self {
        self.written = Some(Written::new(folder.into(), owner));
        self
    }

    /// Tries everything.
    ///
    /// # Panics
    ///
    /// If the owner does not keep to the interface. The text names every mistake.
    #[allow(clippy::panic, reason = "a wrong owner shall end the test")]
    pub fn run(self) -> Tried {
        let faults = self.faults();
        assert!(
            faults.is_empty(),
            "the panel finds:\n- {}",
            faults.join("\n- ")
        );
        self.tried.get()
    }

    /// Tries everything, and answers every mistake.
    pub fn faults(&self) -> Vec<String> {
        self.faults.take();
        if let Err(why) = self.pages() {
            self.fault(why);
        }
        (self.settle)(());
        if let Some(Err(why)) = self.written.as_ref().map(Written::save) {
            self.fault(format!("the messages cannot be written down: {why}"));
        }
        self.faults.take()
    }

    fn fault(&self, what: impl Into<String>) {
        self.faults.borrow_mut().push(what.into());
    }

    /// Notes what went wrong in one part, so that the others go on.
    fn note(&self, what: &str, result: Found) {
        if let Err(why) = result {
            self.fault(format!("{what}: {why}"));
        }
    }

    fn count(&self, more: impl Fn(&mut Tried)) {
        let mut tried = self.tried.get();
        more(&mut tried);
        self.tried.set(tried);
    }

    fn id(&self) -> String {
        self.ids.set(self.ids.get() + 1);
        format!("trial-{:x}-{}", self.run, self.ids.get())
    }

    fn has(&self, function: &str) -> bool {
        self.has.contains(&function)
    }

    /// Asks, and looks whether the answer gives a secret away.
    fn send(&self, function: &str, request: Data) -> SdkResult<Data> {
        let kept = self
            .written
            .as_ref()
            .map(|written| (written, request.clone()));
        let answer = (self.ask)(function, request);
        if let Ok(answer) = &answer {
            if let Some((written, request)) = kept {
                written.hear(function, request, answer);
            }
            for secret in self.secrets.borrow().iter() {
                if holds_text(answer, secret) {
                    self.fault(format!("the answer of {function} holds a secret"));
                }
            }
        }
        answer
    }

    fn reader(&self) -> Reader<'_> {
        let asked = Asked::by(Person::new(Asks::Console));
        Reader::new(|function, request| self.send(function, request), asked)
    }

    fn pages(&self) -> Found {
        for function in ["describe", "page", "read", "apply"] {
            if !self.has(function) {
                return Err(format!("it has no function {function}"));
            }
        }
        let description = self
            .reader()
            .describe()
            .map_err(|why| format!("describe: {why}"))?;
        let limits = description.limits.clone().unwrap_or_default();
        verify(&description, &limits).map_err(|wrong| format!("describe: {wrong}"))?;
        let page = "no-such-page".to_owned();
        let read = Read::new(&*page, None).into_data();
        for (name, request) in [
            ("page", super::PageAsk { page }.into_data()),
            ("read", read),
        ] {
            let what = format!("{name} of a page that is not there");
            self.note(
                &what,
                self.is_refused(name, &request, Some(&Reason::NotFound)),
            );
        }
        self.note("order of an unknown request", self.unknown_order());
        for info in &description.pages {
            self.count(|tried| tried.pages += 1);
            self.note(&format!("page {}", info.id), self.page(&description, info));
        }
        Ok(())
    }

    fn unknown_order(&self) -> Found {
        if !self.has("order") {
            return Ok(());
        }
        let order = Order::new("never-heard-of").into_data();
        self.is_refused("order", &order, Some(&Reason::NotFound))
    }

    /// Whether a request is refused, for this reason if one is named.
    fn is_refused(&self, function: &str, request: &Data, reason: Option<&Reason>) -> Found {
        let request = Asked::default().sign(request.clone());
        let answer = self.send(function, request);
        let answer = answer.map_err(|error| format!("an error and no refusal: {error}"))?;
        let refused = refusal(&answer);
        let refused = refused.ok_or_else(|| format!("not refused but {}", Shown(&answer)))?;
        if refused.text.trim().is_empty() {
            return Err("the refusal has no text".to_owned());
        }
        match reason {
            Some(reason) if refused.reason != *reason => {
                Err(format!("not {} but {refused}", reason.word()))
            }
            _ => Ok(()),
        }
    }

    fn page(&self, description: &Description, info: &PageInfo) -> Found {
        let text = self
            .reader()
            .page(&info.id)
            .map_err(|why| format!("page: {why}"))?;
        let limits = Limits::default();
        verify_page(&text, &limits).map_err(|wrong| format!("page: {wrong}"))?;
        self.files(description, &info.id, &text);
        if text.object.is_some() {
            let objects = Objects {
                trial: self,
                info,
                text: &text,
                description,
            };
            return objects.all();
        }
        let place = Place {
            page: info.id.clone(),
            object: None,
        };
        self.place(&place, description, info, &text)
    }

    /// The values of a place, each checked against what the page says about it.
    fn read(&self, place: &Place, fields: &BTreeMap<String, Block>) -> Found<Values> {
        let read = self.reader().read_all(&place.page, place.object.as_deref());
        let values = read.map_err(|why| format!("read: {why}"))?;
        check_values(&values.values, fields)?;
        let missing = fields
            .iter()
            .find(|(path, block)| !values.values.contains_key(*path) && !block.is_optional());
        if let Some((path, _)) = missing {
            return Err(format!("read: {path} is on the page and has no value"));
        }
        Ok(values)
    }

    /// Tries everything with the values of a place, and puts back what is another value then, also
    /// after a mistake.
    fn place(
        &self,
        place: &Place,
        description: &Description,
        info: &PageInfo,
        text: &PageText,
    ) -> Found {
        let fields = text.values();
        let before = self.read(place, &fields)?;
        self.touched.take();
        let tried = self.tries(place, description, info, text);
        if info.allows(&Verb::Change) {
            self.note("putting the values back", {
                self.put_back(place, &fields, &before)
            });
        }
        tried
    }

    fn put_back(&self, place: &Place, fields: &BTreeMap<String, Block>, before: &Values) -> Found {
        let now = self.read(place, fields)?.values;
        let mut change = Change::on(&*place.page, place.object.as_deref());
        let mut is_empty = true;
        for path in self.touched.take() {
            let block = fields.get(&path);
            let is_open = |block: &Block| block.can_be_changed(|_| false) && !block.is_secret();
            let (true, Some(now)) = (block.is_some_and(is_open), now.get(&path)) else {
                continue;
            };
            let old = before.values.get(&path).and_then(stands);
            if stands(now) != old {
                is_empty = false;
                change = match old {
                    Some(old) => change.set(path, old.clone(), now.version.clone()),
                    None => change.unset(path, now.version.clone()),
                };
            }
        }
        if is_empty {
            return Ok(());
        }
        self.apply(vec![change]).map(drop)
    }

    /// Remembers what may be another value now.
    fn touch(&self, changes: &[Change]) {
        let set = changes.iter().filter_map(|change| change.set.as_ref());
        let paths = set.flat_map(|set| set.keys().cloned());
        self.touched.borrow_mut().extend(paths);
    }

    fn tries(
        &self,
        place: &Place,
        description: &Description,
        info: &PageInfo,
        text: &PageText,
    ) -> Found {
        let fields = text.values();
        let values = self.read(place, &fields)?;
        let again = self.read(place, &fields)?;
        if !is_same(&values.values, &again.values) {
            return Err("read: twice the same question, and other versions or values".to_owned());
        }
        self.note("some values only", self.some_only(place, &values));
        self.made(description, place, &fields, &values.values);
        let hand = self
            .by_hand
            .iter()
            .filter(|(of, ..)| of.to_string() == place.to_string());
        for (_, path, edit) in hand {
            let tried = self.edited(place, &fields, path, edit);
            self.note(&format!("{path} edited by hand"), tried);
        }
        // Somebody has changed them by now.
        let values = self.read(place, &fields)?;
        if !info.allows(&Verb::Change) {
            let first = values.values.iter().find(|(_, one)| one.value.is_some());
            if let Some((path, now)) = first {
                let value = now.value.clone().unwrap_or(Data::Null);
                let change = Change::on(&*place.page, place.object.as_deref());
                let change = change.set(path, value, now.version.clone());
                let refused = self.refused_change(&[change], None);
                self.note(
                    "a change on a page without the verb change",
                    refused.map(drop),
                );
            }
            return Ok(());
        }
        self.locked(place, &fields, &values);
        if self.is_secrets_too {
            self.all_secrets(place, &fields, &values);
        }
        let Some((path, old, new)) = self.candidate(place, &fields, &values)? else {
            let is_open = |block: &Block| block.can_be_changed(|_| false) && !block.is_secret();
            return if fields.values().any(is_open) {
                let what = "no value could be tried; name one that fits with Trial::value";
                Err(what.to_owned())
            } else {
                Ok(())
            };
        };
        let one = One {
            trial: self,
            place,
            fields: &fields,
            path,
            old,
            new,
        };
        one.all(&values)
    }

    fn some_only(&self, place: &Place, values: &Values) -> Found {
        let Some((path, value)) = values.values.first_key_value() else {
            return Ok(());
        };
        let mut read = Read::new(&*place.page, place.object.as_deref());
        read.paths = Some(vec![path.clone()]);
        let some = self
            .reader()
            .read(read.clone())
            .map_err(|why| why.to_string())?;
        let wanted = BTreeMap::from([(path.clone(), value.clone())]);
        if !is_same(&some.values, &wanted) {
            let got: Vec<_> = some.values.keys().cloned().collect();
            return Err(format!("asked for {path}, got {}", got.join(", ")));
        }
        read.paths = Some(vec!["no.such-path".to_owned()]);
        self.is_refused("read", &read.into_data(), None)
    }

    /// A value that can be changed, as it is and another one.
    fn candidate(
        &self,
        place: &Place,
        fields: &BTreeMap<String, Block>,
        values: &Values,
    ) -> Found<Option<(String, Option<Data>, Data)>> {
        for (path, block) in fields {
            let Some(now) = values.values.get(path) else {
                continue;
            };
            if block.is_secret() || !block.can_be_changed(|_| false) || !now.is_known() {
                continue;
            }
            let own = self.values.get(path).cloned();
            let shape = block.shape();
            let sample = || other(shape.as_ref()?, stands(now));
            let Some(new) = own.filter(|own| Some(own) != stands(now)).or_else(sample) else {
                continue;
            };
            let change = Change::on(&*place.page, place.object.as_deref());
            let change = change.set(path, new.clone(), now.version.clone());
            if !self.has("check") {
                return Ok(Some((path.clone(), stands(now).cloned(), new)));
            }
            match self.reader().check(vec![change]) {
                Ok(Checked::Fine(_) | Checked::Ask(_)) => {
                    return Ok(Some((path.clone(), stands(now).cloned(), new)));
                }
                // The owner may know more than the shape says.
                Err(Fault::Refused(refused)) if refused.reason == Reason::Invalid => {}
                other => {
                    let what = format!("check of {path}: {other:?}");
                    return Err(what);
                }
            }
        }
        Ok(None)
    }

    fn locked(&self, place: &Place, fields: &BTreeMap<String, Block>, values: &Values) {
        let mut locked = fields.iter().filter(|(_, block)| block.is_locked());
        let Some((path, block)) = locked.next() else {
            return;
        };
        let now = values.values.get(path);
        let version = now.map_or_else(Version::none, |now| now.version.clone());
        let new = block
            .shape()
            .and_then(|shape| other(&shape, now.and_then(stands)));
        let change = Change::on(&*place.page, place.object.as_deref());
        let change = change.set(path, new.unwrap_or(Data::Null), version);
        let refused = self.refused_change(&[change], None);
        self.note(&format!("{path}, which is locked"), refused.map(drop));
    }

    fn all_secrets(&self, place: &Place, fields: &BTreeMap<String, Block>, values: &Values) {
        for (path, block) in fields.iter().filter(|(_, block)| block.is_secret()) {
            let Some(now) = values.values.get(path) else {
                continue;
            };
            if block.can_be_changed(|_| false) {
                self.note(
                    &format!("the secret {path}"),
                    self.secret(place, path, block, now),
                );
            }
        }
    }

    fn secret(&self, place: &Place, path: &str, block: &Block, now: &Stamped) -> Found {
        let shape = block.shape().and_then(|shape| shape.usable());
        let Some(super::Kind::Text { least, most, .. }) = shape.map(|shape| shape.kind()) else {
            return Ok(());
        };
        let length = 16.max(least);
        if most.is_some_and(|most| most < length) {
            return Ok(());
        }
        let mut random = Rng::new(271);
        let mut secret = || -> String {
            let letter = |_| char::from(b'a' + u8::try_from(random.below(26)).unwrap_or(0));
            (0..length).map(letter).collect()
        };
        let (first, second) = (secret(), secret());
        self.secrets
            .borrow_mut()
            .extend([first.clone(), second.clone()]);
        let change = |value: &str, seen: &Version| {
            let change = Change::on(&*place.page, place.object.as_deref());
            vec![change.set(path, value, seen.clone())]
        };
        let done = self.apply(change(&first, &now.version))?;
        let version = version_in(&done.done, path)?;
        if version == now.version {
            return Err("its version is the same after a change".to_owned());
        }
        if done.done.iter().any(|one| one.before.contains_key(path)) {
            return Err("the answer has it in `before`".to_owned());
        }
        // Whoever guesses must not learn from the answer that it was right.
        let refused = self.refused_change(&change(&first, &now.version), Some(&Reason::Conflict));
        refused.map_err(|why| format!("set to what it is, from an old version: {why}"))?;
        let done = self.apply(change(&second, &version))?;
        self.count(|tried| tried.secrets += 1);
        let was_missing = now.set == Some(false) && now.set_stored != Some(true);
        if !was_missing || !(block.is_optional() || least == 0) {
            return Ok(());
        }
        let version = version_in(&done.done, path)?;
        let gone = if block.is_optional() {
            let gone = Change::on(&*place.page, place.object.as_deref());
            vec![gone.unset(path, version)]
        } else {
            change("", &version)
        };
        let gone = self.apply(gone);
        gone.map(drop)
            .map_err(|why| format!("taking it away again: {why}"))
    }

    fn edited(
        &self,
        place: &Place,
        fields: &BTreeMap<String, Block>,
        path: &str,
        edit: &Hook<'_>,
    ) -> Found {
        let seen = self.read(place, fields)?.values.remove(path);
        let seen = seen.ok_or("read does not have it")?;
        self.touched.borrow_mut().insert(path.to_owned());
        edit(());
        let block = fields.get(path).ok_or("it is not on the page")?;
        let shape = block.shape().ok_or("it has no shape")?;
        let new = self.values.get(path).cloned();
        let new = new.or_else(|| other(&shape, stands(&seen)));
        let new = new.ok_or("name a value that fits with Trial::value")?;
        let change = Change::on(&*place.page, place.object.as_deref());
        let change = change.set(path, new, seen.version);
        self.refused_change(&[change], Some(&Reason::Conflict))
            .map(drop)
    }

    /// Applies changes, answers a question with yes, and follows it to its end.
    fn apply(&self, changes: Vec<Change>) -> Found<Applied> {
        self.touch(&changes);
        let id = self.id();
        let apply = Apply::new(&*id, changes.clone());
        let done = self.applied(&id, self.reader().apply(apply.clone()));
        let done = match done? {
            Ok(done) => done,
            Err(question) => {
                if question.trim().is_empty() {
                    return Err("it asks without saying what".to_owned());
                }
                let mut again = apply;
                (again.id, again.asked) = (self.id(), true);
                let id = again.id.clone();
                let done = self.applied(&id, self.reader().apply(again))?;
                return match done {
                    Ok((done, saved)) => Ok(Applied {
                        id,
                        changes,
                        done,
                        saved,
                    }),
                    Err(_) => Err("it asks again after a yes".to_owned()),
                };
            }
        };
        let (done, saved) = done;
        Ok(Applied {
            id,
            changes,
            done,
            saved,
        })
    }

    /// What was done, and whether it is saved; or the question.
    #[allow(clippy::type_complexity, reason = "used once, right above")]
    fn applied(
        &self,
        id: &str,
        outcome: Result<Outcome<Vec<Changed>>, Fault>,
    ) -> Found<Result<(Vec<Changed>, bool), String>> {
        match outcome.map_err(|why| format!("apply: {why}"))? {
            Outcome::Done { done, saved } => Ok(Ok((done, saved))),
            Outcome::Ask(text) => Ok(Err(text)),
            Outcome::Unclear => Err("apply: an answer of no known kind".to_owned()),
            Outcome::Order(order) => {
                if order != id {
                    return Err(format!("apply: the order is called {order} and not {id}"));
                }
                let progress = self.ended(id)?;
                let answer = progress
                    .answer
                    .ok_or("order: it has ended without an answer")?;
                match Outcome::read(Ok(answer)).map_err(|why| format!("order: {why}"))? {
                    Outcome::Done { done, saved } => Ok(Ok((done, saved))),
                    _ => Err("order: the answer is not `done`".to_owned()),
                }
            }
        }
    }

    /// Follows a request to its end.
    fn ended(&self, id: &str) -> Found<Progress> {
        if !self.has("order") {
            return Err("something goes on, and there is no function order".to_owned());
        }
        for _ in 0..200 {
            (self.settle)(());
            let order = self.reader().order(Order::new(id));
            let progress = order.map_err(|why| format!("order: {why}"))?;
            if progress.end.is_some() {
                if progress.cancel == Some(true) {
                    return Err("order: it is over, and says it could be stopped".to_owned());
                }
                return Ok(progress);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Err("order: it does not end; see Trial::settled".to_owned())
    }

    /// Whether a change is refused and has changed nothing.
    fn refused_change(&self, changes: &[Change], reason: Option<&Reason>) -> Found<Refused> {
        self.touch(changes);
        let places: Vec<_> = changes
            .iter()
            .map(|change| (&change.page, &change.object))
            .collect();
        let look = || -> Vec<_> {
            let read = |&(page, object): &(&String, &Option<String>)| {
                self.reader().read_all(page, object.as_deref())
            };
            places.iter().map(read).map(Result::ok).collect()
        };
        let before = look();
        let mut requests = vec!["apply"];
        if self.has("check") {
            requests.push("check");
        }
        let mut last = None;
        for function in requests {
            let outcome = if function == "apply" {
                let mut apply = Apply::new(self.id(), changes.to_vec());
                apply.asked = true;
                self.reader()
                    .apply(apply)
                    .map(|outcome| format!("{outcome:?}"))
            } else {
                let checked = self.reader().check(changes.to_vec());
                checked.map(|checked| format!("{checked:?}"))
            };
            let refused = match outcome {
                Err(Fault::Refused(refused)) => refused,
                Err(other) => return Err(format!("{function}: {other}")),
                Ok(outcome) => return Err(format!("{function}: not refused but {outcome}")),
            };
            if let Some(reason) = reason.filter(|reason| **reason != refused.reason) {
                return Err(format!("{function}: not {} but {refused}", reason.word()));
            }
            let mut pairs = before.iter().zip(look());
            let same = |(old, new): (&Option<Values>, Option<Values>)| match (old, new) {
                (Some(old), Some(new)) => is_same(&old.values, &new.values),
                (None, None) => true,
                _ => false,
            };
            if !pairs.all(same) {
                return Err(format!(
                    "{function}: refused, and yet something has changed"
                ));
            }
            last.get_or_insert(refused);
        }
        last.ok_or_else(|| "nothing was asked".to_owned())
    }
}

/// What a change replaces: the value of the file, if that is another one. What comes from above is
/// not there itself.
fn stands(value: &Stamped) -> Option<&Data> {
    if value.from == Some(Origin::Above) {
        return None;
    }
    value.stored.as_ref().or(value.value.as_ref())
}

fn version_in(done: &[Changed], path: &str) -> Found<Version> {
    let value = done.iter().find_map(|one| one.values.get(path));
    let value = value.ok_or_else(|| format!("`done` does not have {path}"))?;
    Ok(value.version.clone())
}

fn is_same(one: &BTreeMap<String, Stamped>, other: &BTreeMap<String, Stamped>) -> bool {
    let bare = |all: &BTreeMap<String, Stamped>| -> Vec<_> {
        let bare = |(path, value): (&String, &Stamped)| {
            (path.clone(), value.version.clone(), stands(value).cloned())
        };
        all.iter().map(bare).collect()
    };
    bare(one) == bare(other)
}

/// Whether values are what the page says about them.
fn check_values(values: &BTreeMap<String, Stamped>, fields: &BTreeMap<String, Block>) -> Found {
    for (path, value) in values {
        let block = fields.get(path);
        let block = block.ok_or_else(|| format!("{path} has a value and is not on the page"))?;
        if block.is_secret() {
            if value.value.is_some() || value.stored.is_some() {
                return Err(format!("{path} is secret, and its value is sent"));
            }
            if value.set.is_none() {
                return Err(format!("{path} is secret, and `set` is missing"));
            }
            continue;
        }
        for value in [&value.value, &value.stored].into_iter().flatten() {
            let checked = block.check(value);
            checked.map_err(|wrong| format!("{path} = {}: {wrong}", Shown(value)))?;
        }
        let is_above = value.from == Some(Origin::Above);
        // One that was taken away can be in force for a while.
        let is_there = value.value.is_some() && value.counts.is_none();
        if is_there && !is_above && value.version == Version::none() {
            return Err(format!("{path} is there, and its version is `none`"));
        }
    }
    Ok(())
}

/// The request with an unknown field in each place there is, one at a time; the places are named.
pub(super) fn with_unknown(request: &Data) -> Vec<(String, Data)> {
    let mut all = Vec::new();
    unknown_in(request, "", &mut |place, changed| {
        all.push((place.to_owned(), changed));
    });
    all
}

/// Names a person or a plugin chooses are no fields: maps by path, and values.
fn is_free(name: &str) -> bool {
    matches!(
        name,
        "set" | "unset" | "add" | "take" | "make" | "values" | "with"
    )
}

fn unknown_in(data: &Data, place: &str, found: &mut dyn FnMut(&str, Data)) {
    match data {
        Data::List(all) => {
            if let Some(first) = all.first() {
                unknown_in(first, place, &mut |place, changed| {
                    let mut all = all.clone();
                    if let Some(first) = all.first_mut() {
                        *first = changed;
                    }
                    found(place, Data::List(all));
                });
            }
        }
        Data::Fields(fields) => {
            let last = place.rsplit('.').next().unwrap_or_default();
            if !is_free(last) {
                let mut more = fields.clone();
                more.insert("later".to_owned(), true.into());
                found(place, Data::Fields(more));
            }
            for (name, inner) in fields.iter().filter(|(name, _)| *name != "value") {
                let inside = format!("{place}.{name}");
                unknown_in(inner, &inside, &mut |place, changed| {
                    let mut fields = fields.clone();
                    fields.insert(name.clone(), changed);
                    found(place, Data::Fields(fields));
                });
            }
        }
        _ => {}
    }
}

fn holds_text(data: &Data, wanted: &str) -> bool {
    match data {
        Data::Text(text) => text.contains(wanted),
        Data::List(all) => all.iter().any(|one| holds_text(one, wanted)),
        Data::Fields(all) => {
            let mut all = all.iter();
            all.any(|(name, one)| name.contains(wanted) || holds_text(one, wanted))
        }
        _ => false,
    }
}
