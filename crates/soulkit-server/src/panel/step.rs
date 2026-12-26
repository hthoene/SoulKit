//! Changes of objects, on their way to the plugin that has them.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use soulkit_api::panel::{At, Block, Change, Changed, Kind, Mark, PageInfo, Verb};
use soulkit_api::{Fields, Reason, Refused, Unknown, Version};
use soulshale_plugin::calls::Data;

use super::earlier::{Earlier, Planned};
use super::values::{Shared, Wrongs};
use super::{Asker, How};
use soulkit::config::Section;

/// An object as fields.
type Held = BTreeMap<String, Data>;

/// What a page knows of its objects.
pub(super) struct Rules {
    pub(super) info: PageInfo,
    pub(super) fields: BTreeMap<String, Block>,
    pub(super) shared: Shared,
}

impl Rules {
    /// The version of a value an object takes from above, which is another one than if it said the
    /// same itself.
    pub(super) fn above(&self, value: &Data, is_secret: bool) -> Version {
        let value = Data::List(vec![value.clone()]);
        self.shared.version(Some(&value), is_secret)
    }

    pub(super) fn whole(&self, held: &Held) -> Version {
        let is_secret = |path: &String| self.fields.get(path).is_some_and(Block::is_secret);
        // As that of a secret, if there is one in it.
        let has_secret = held.keys().any(is_secret);
        self.shared
            .version(Some(&Data::Fields(held.clone())), has_secret)
    }
}

impl Rules {
    /// The value a [`Wrong`](soulkit_api::Wrong) is about, whose path can have dots itself.
    fn path_of<'w>(&self, field: &'w str) -> &'w str {
        let ends = field.match_indices(['.', '[']).map(|(at, _)| at);
        let mut paths = ends.chain([field.len()]).filter_map(|end| field.get(..end));
        let first = paths.clone().next().unwrap_or_default();
        let known = paths.rfind(|path| self.fields.contains_key(*path));
        known.unwrap_or(first)
    }
}

pub(super) fn held<O: Fields>(object: O) -> Held {
    match object.into_data() {
        Data::Fields(fields) => fields,
        _ => Held::new(),
    }
}

/// An object that is another one after the step.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Ready<O> {
    /// Its name.
    pub name: String,
    /// As it is; `None`: there is none.
    pub before: Option<O>,
    /// As it shall be; `None`: it goes.
    pub after: Option<O>,
    /// The change in the request that was the last one about it.
    change: usize,
}

/// What a request wants of the objects of a page, all or nothing. The plugin
///
/// 1. takes its lock,
/// 2. lets [`compare`](Self::compare) look at the objects as they are: whether somebody else was
///    faster, and whether the new values are allowed,
/// 3. checks rules of its own with [`wanted`](Self::wanted) and [`refuse`](Self::refuse),
/// 4. carries out what [`take`](Self::take) hands out: nothing if it is only to be checked.
pub struct Step<O> {
    wanted: Wanted<O>,
    rules: Arc<Rules>,
    /// What the objects of the request take from above.
    above: BTreeMap<String, Held>,
    who: Asker,
    /// Empty once changes are carried out.
    earlier: Earlier,
    is_dry: bool,
    is_agreed: bool,
    is_compared: bool,
    ready: Vec<Ready<O>>,
    /// What was handed out, for the way back.
    taken: Vec<Ready<O>>,
    done: Vec<Changed>,
}

enum Wanted<O> {
    /// Each with its place in the request.
    Changes(Vec<(usize, Change)>),
    /// Back to how it was, since another part of the request could not be done.
    Back(Vec<Ready<O>>),
}

impl<O> fmt::Debug for Step<O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ready = self.ready.iter().map(|one| &one.name);
        f.debug_list().entries(ready).finish()
    }
}

impl<O: Fields + Clone + Send + Sync + 'static> Step<O> {
    pub(super) fn new(changes: Vec<(usize, Change)>, rules: Arc<Rules>, how: How<'_>) -> Self {
        Self {
            wanted: Wanted::Changes(changes),
            rules,
            above: BTreeMap::new(),
            who: how.who.clone(),
            earlier: how.earlier.cloned().unwrap_or_default(),
            is_dry: how.is_dry,
            is_agreed: how.is_agreed,
            is_compared: false,
            ready: Vec::new(),
            taken: Vec::new(),
            done: Vec::new(),
        }
    }

    /// With what these objects fall back on, asked before the plugin takes its lock.
    pub(super) fn over(mut self, above: impl Fn(&str) -> Option<Held>) -> Self {
        if let Wanted::Changes(changes) = &self.wanted {
            let names = changes
                .iter()
                .filter_map(|(_, change)| change.object.as_ref());
            let above = names.filter_map(|name| Some((name.clone(), above(name)?)));
            self.above = above.collect();
        }
        self
    }

    /// The way back from what was ready.
    pub(super) fn back(ready: Vec<Ready<O>>, rules: Arc<Rules>, who: &Asker) -> Self {
        let back = ready.into_iter().map(|one| Ready {
            before: one.after,
            after: one.before,
            ..one
        });
        Self {
            wanted: Wanted::Back(back.collect()),
            is_agreed: true,
            ..Self::new(Vec::new(), rules, How::new(who))
        }
    }

    /// Whether the plugin has done its part, and what the answer says then.
    pub(super) fn end(self) -> Option<Vec<Changed>> {
        (self.is_compared && (self.is_dry || self.ready.is_empty())).then_some(self.done)
    }

    pub(super) fn shared(&self) -> &Shared {
        &self.rules.shared
    }

    /// Whether it is only to be checked.
    pub(super) const fn is_dry(&self) -> bool {
        self.is_dry
    }

    /// Who wants it, for a plugin whose own rules say who may do what. It is another plugin that
    /// vouches for the person.
    pub const fn who(&self) -> &Asker {
        &self.who
    }

    /// Whether this takes back what this step has done a moment ago, since another part of the
    /// request could not be done. Then nobody is asked what they may do.
    pub const fn is_back(&self) -> bool {
        matches!(self.wanted, Wanted::Back(_))
    }

    /// Whether a person has said yes to what [`No::Ask`](super::No::Ask) has asked.
    pub const fn is_agreed(&self) -> bool {
        self.is_agreed
    }

    /// What the changes before these in the same request make of the objects of a page: those that
    /// are others then, by their names, and `None` for one that goes. `T` is the
    /// [object](super::Objects::Object) of that page. For rules that look beyond this step:
    ///
    /// ```no_run
    /// # use std::collections::BTreeMap;
    /// # use soulkit_server::panel::Step;
    /// # soulkit_api::record! {
    /// #     /// A category.
    /// #     struct Category {
    /// #         /// Its name for people.
    /// #         title: String,
    /// #     }
    /// # }
    /// # fn rule<O: soulkit_api::Fields + Clone + Send + Sync + 'static>(
    /// #     step: &Step<O>, categories: &BTreeMap<String, Category>, name: &str,
    /// # ) -> bool {
    /// let earlier = step.earlier::<Category>("categories");
    /// let is_there = match earlier.get(name) {
    ///     Some(category) => category.is_some(),
    ///     None => categories.contains_key(name),
    /// };
    /// # is_there
    /// # }
    /// ```
    ///
    /// It is empty while the changes are carried out, since then they are in force already.
    pub fn earlier<T: Clone + Send + Sync + 'static>(
        &self,
        page: &str,
    ) -> BTreeMap<String, Option<T>> {
        let planned = self.earlier.get::<BTreeMap<String, Option<T>>>(page);
        planned.map_or_else(BTreeMap::new, |all| (*all).clone())
    }

    /// The same for a page with settings: all of them as they will be, or `None` if the request
    /// changes none there. Settings are changed before all objects.
    pub fn earlier_settings<S: Section>(&self, page: &str) -> Option<Arc<S>> {
        self.earlier.get(page)
    }

    /// What this page would hold for the changes behind these.
    pub(super) fn planned(&self) -> Planned {
        let mut all = self.earlier::<O>(&self.rules.info.id);
        let ready = self.ready.iter();
        all.extend(ready.map(|one| (one.name.clone(), one.after.clone())));
        Arc::new(all)
    }

    /// Compares what was seen with what there is, and checks the new values. `now` gives an object
    /// as it is; the lock that keeps it so has to be held until the changes are done.
    pub fn compare(&mut self, now: impl Fn(&str) -> Option<O>) -> Result<(), Refused> {
        // The request may have been here before, with another page in between.
        let earlier = self.earlier::<O>(&self.rules.info.id);
        let now = |name: &str| earlier.get(name).cloned().unwrap_or_else(|| now(name));
        (self.ready, self.done) = match &self.wanted {
            Wanted::Changes(changes) => {
                let mut work = Work {
                    rules: &self.rules,
                    above: &self.above,
                    now: &now,
                    objects: BTreeMap::new(),
                    wrongs: Wrongs::default(),
                };
                let mut named = Vec::new();
                for (index, change) in changes {
                    named.push(work.change(*index, change)?);
                }
                work.end(changes, named)?
            }
            Wanted::Back(back) => {
                let is_same =
                    |one: &Ready<O>| now(&one.name).map(held) == one.before.clone().map(held);
                if !back.iter().all(is_same) {
                    let text = "somebody else has changed this meanwhile";
                    return Err(Refused::new(Reason::Conflict, text));
                }
                (back.clone(), Vec::new())
            }
        };
        self.is_compared = true;
        Ok(())
    }

    /// The objects as they shall be, for rules of the plugin's own. Behind
    /// [`compare`](Self::compare).
    pub fn wanted(&self) -> &[Ready<O>] {
        &self.ready
    }

    /// Refuses the whole step because of a value of this object.
    pub fn refuse(&self, object: &Ready<O>, path: &str, text: impl Into<String>) -> Refused {
        Self::no(Reason::Invalid, object, path, text.into())
    }

    /// Refuses the whole step because of this object as a whole, such as its name, or because it
    /// cannot go.
    pub fn refuse_whole(&self, object: &Ready<O>, text: impl Into<String>) -> Refused {
        Self::no(Reason::Invalid, object, "", text.into())
    }

    /// Refuses the whole step because [whoever wants it](Self::who) may not change this value.
    pub fn forbid(&self, object: &Ready<O>, path: &str, text: impl Into<String>) -> Refused {
        Self::no(Reason::NotAllowed, object, path, text.into())
    }

    fn no(reason: Reason, object: &Ready<O>, path: &str, text: String) -> Refused {
        let mut at = At::new(object.change).text(&*text);
        if !path.is_empty() {
            at = at.path(path);
        }
        Refused::new(reason, text).at_places(vec![at])
    }

    /// Hands out what is to be done now, once: nothing if it is only to be checked, or if
    /// [`compare`](Self::compare) was forgotten.
    #[must_use = "whoever takes the changes has to make them"]
    pub fn take(&mut self) -> Vec<Ready<O>> {
        if self.is_dry {
            return Vec::new();
        }
        self.taken.clone_from(&self.ready);
        std::mem::take(&mut self.ready)
    }

    pub(super) fn taken(&mut self) -> Vec<Ready<O>> {
        std::mem::take(&mut self.taken)
    }
}

/// An object while the changes are looked at, one after the other.
struct Object {
    before: Option<Held>,
    now: Option<Held>,
    change: usize,
}

/// The values a change has named, and what they were.
struct Named {
    paths: Vec<String>,
    before: Held,
}

struct Work<'a, O> {
    rules: &'a Rules,
    above: &'a BTreeMap<String, Held>,
    now: &'a dyn Fn(&str) -> Option<O>,
    objects: BTreeMap<String, Object>,
    wrongs: Wrongs,
}

impl<O: Fields + Clone> Work<'_, O> {
    fn allows(&self, verb: &Verb, what: &str) -> Result<(), Refused> {
        let refused = || {
            Refused::new(
                Reason::Invalid,
                format!("nothing can be {what} on this page"),
            )
        };
        self.rules
            .info
            .allows(verb)
            .then_some(())
            .ok_or_else(refused)
    }

    fn change(&mut self, index: usize, change: &Change) -> Result<Named, Refused> {
        let name = change.object.as_deref();
        let name =
            name.ok_or_else(|| Refused::new(Reason::Invalid, "it does not say which object"))?;
        if !self.objects.contains_key(name) {
            let before = (self.now)(name).map(held);
            let now = before.clone();
            let object = Object {
                before,
                now,
                change: index,
            };
            self.objects.insert(name.to_owned(), object);
        }
        let rules = self.rules;
        let page = &*rules.info.id;
        if let Some(values) = &change.make {
            self.allows(&Verb::Make, "made")?;
            let object = self.objects.get_mut(name);
            let object = object.ok_or_else(|| Refused::not_found("object"))?;
            if object.now.is_some() {
                let refused = Refused::new(Reason::Exists, format!("there is a {name} already"));
                return Err(refused.at_places(vec![At::new(index)]));
            }
            (object.now, object.change) = (Some(values.clone()), index);
            for (path, value) in values {
                self.check(index, path, value);
            }
            let paths = values.keys().cloned().collect();
            return Ok(Named {
                paths,
                before: Held::new(),
            });
        }
        if let Some(seen) = &change.remove {
            self.allows(&Verb::Remove, "removed")?;
            let object = self.present(name)?;
            object.change = index;
            let old = object.now.take();
            let version = old
                .as_ref()
                .map_or_else(Version::none, |old| rules.whole(old));
            if version != *seen {
                let by = rules.shared.last(page, Some(name), None);
                self.wrongs.conflict(At::new(index).now(None, version), by);
            }
            return Ok(Named {
                paths: Vec::new(),
                before: Held::new(),
            });
        }
        self.allows(&Verb::Change, "changed")?;
        self.present(name)?.change = index;
        self.values(index, name, change)
    }

    fn present(&mut self, name: &str) -> Result<&mut Object, Refused> {
        let object = self
            .objects
            .get_mut(name)
            .filter(|object| object.now.is_some());
        object.ok_or_else(|| Refused::not_found(&format!("object {name}")))
    }

    /// Whether a value may be set to this one.
    fn check(&mut self, index: usize, path: &str, value: &Data) {
        let checked = match self.rules.fields.get(path) {
            None => Err("there is no such value".to_owned()),
            Some(block) if block.power() == Mark::Locked => {
                Err("it cannot be changed here".to_owned())
            }
            Some(block) => block.check_own(value).map_err(|wrong| wrong.to_string()),
        };
        if let Err(text) = checked {
            self.wrongs.invalid(At::new(index).path(path).text(text));
        }
    }

    fn values(&mut self, index: usize, name: &str, change: &Change) -> Result<Named, Refused> {
        let rules = self.rules;
        let page = &*rules.info.id;
        let mut now = self.present(name)?.now.take().unwrap_or_default();
        let mut named = Named {
            paths: Vec::new(),
            before: Held::new(),
        };
        let set = change.set.iter().flatten();
        let set = set.map(|(path, set)| (path, Some(&set.version), Some(&set.value)));
        let unset = change
            .unset
            .iter()
            .flatten()
            .map(|(path, seen)| (path, Some(seen), None));
        for (path, seen, value) in set.chain(unset) {
            let block = rules.fields.get(path);
            let is_secret = block.is_some_and(Block::is_secret);
            let old = now.get(path);
            let above = self.above.get(name).and_then(|above| above.get(path));
            let version = match (old, above) {
                (None, Some(above)) => rules.above(above, is_secret),
                _ => rules.shared.version(old, is_secret),
            };
            let old = old.or(above);
            if block.is_some() && seen != Some(&version) {
                let shown = old.filter(|_| !is_secret).cloned();
                let by = rules.shared.last(page, Some(name), Some(path));
                self.wrongs
                    .conflict(At::new(index).path(path).now(shown, version), by);
            }
            match value {
                Some(value) => self.check(index, path, value),
                None if block.is_some_and(Block::is_optional) => {}
                None => {
                    let at = At::new(index).path(path);
                    self.wrongs.invalid(at.text("it is always there"));
                }
            }
            let old = match value {
                Some(value) => now.insert(path.clone(), value.clone()),
                None => now.remove(path),
            };
            named.note(path, old, is_secret);
        }
        let add = change
            .add
            .iter()
            .flatten()
            .map(|(path, all)| (path, all, true));
        let take = change
            .take
            .iter()
            .flatten()
            .map(|(path, all)| (path, all, false));
        for (path, entries, is_added) in add.chain(take) {
            let block = rules.fields.get(path).filter(|block| !block.is_secret());
            let shape = block
                .and_then(Block::shape)
                .and_then(|shape| shape.usable());
            if !matches!(shape.map(|shape| shape.kind()), Some(Kind::List { .. })) {
                let at = At::new(index).path(path);
                self.wrongs
                    .invalid(at.text("nothing can be added or taken there"));
                continue;
            }
            let old = now.get(path).cloned();
            let mut list = match &old {
                Some(Data::List(all)) => all.clone(),
                _ => Vec::new(),
            };
            list.retain(|one| is_added || !entries.contains(one));
            for one in entries.iter().filter(|_| is_added) {
                if !list.contains(one) {
                    list.push(one.clone());
                }
            }
            let list = Data::List(list);
            self.check(index, path, &list);
            now.insert(path.clone(), list);
            named.note(path, old, false);
        }
        self.present_again(name, now);
        Ok(named)
    }

    fn present_again(&mut self, name: &str, now: Held) {
        if let Some(object) = self.objects.get_mut(name) {
            object.now = Some(now);
        }
    }

    /// Makes objects of the values again, unless something was wrong.
    #[allow(clippy::type_complexity, reason = "both halves of a step, used once")]
    fn end(
        mut self,
        changes: &[(usize, Change)],
        named: Vec<Named>,
    ) -> Result<(Vec<Ready<O>>, Vec<Changed>), Refused> {
        let mut ready = Vec::new();
        let read = |held: &Held| O::read(&Data::Fields(held.clone()), Unknown::Refused);
        for (name, object) in &mut self.objects {
            let after = match object.now.as_ref().map(read).transpose() {
                Ok(after) => after,
                Err(wrong) => {
                    let path = self.rules.path_of(wrong.field());
                    let at = At::new(object.change).path(path);
                    self.wrongs.invalid(at.text(wrong.to_string()));
                    continue;
                }
            };
            // With what a new one has got without a word.
            object.now = after.clone().map(held);
            ready.push(Ready {
                name: name.clone(),
                before: (self.now)(name),
                after,
                change: object.change,
            });
        }
        self.wrongs.end()?;
        let changed = |((_, change), named): (&(usize, Change), Named)| {
            let mut done = Changed::new(&*change.page, change.object.clone());
            let object = change
                .object
                .as_ref()
                .and_then(|name| self.objects.get(name));
            let now = object.and_then(|object| object.now.as_ref());
            done.version = Some(now.map_or_else(Version::none, |now| self.rules.whole(now)));
            for path in named.paths {
                if let (Some(block), Some(now)) = (self.rules.fields.get(&path), now) {
                    let value = self.rules.shared.stamp(block, now.get(&path));
                    done.values.insert(path, value);
                }
            }
            done.before = named.before;
            done
        };
        let done = changes.iter().zip(named).map(changed).collect();
        let is_other = |one: &Ready<O>| {
            let before = self.objects.get(&one.name);
            before.is_some_and(|object| object.before != object.now)
        };
        ready.retain(is_other);
        Ok((ready, done))
    }
}

impl Named {
    fn note(&mut self, path: &str, old: Option<Data>, is_secret: bool) {
        self.paths.push(path.to_owned());
        if let Some(old) = old.filter(|_| !is_secret) {
            self.before.entry(path.to_owned()).or_insert(old);
        }
    }
}
