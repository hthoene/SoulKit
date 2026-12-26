//! Buttons for several chosen objects of a table.

use std::collections::BTreeSet;
use std::fmt;

use soulkit_api::panel::{Each, Limits, Press};
use soulkit_api::{Fields, Reason, Refused, Version};

use super::step::{Rules, held};
use super::{Asker, Did, No};

pub(super) type Run<O> = Box<dyn Fn(&mut Picked<'_, O>) -> Result<Did, No> + Send + Sync>;

/// The objects somebody has chosen in a table and pressed a [button](super::Table::for_chosen) for.
///
/// 1. [`compare`](Self::compare) under the lock of the plugin hands out those that are still as they
///    were seen. What has become of the others is noted by itself.
/// 2. The plugin does it to these, or says with [`refuse`](Self::refuse) why not.
pub struct Picked<'a, O> {
    press: &'a Press,
    who: &'a Asker,
    rules: &'a Rules,
    /// The names of those that whoever asks may not read.
    hidden: BTreeSet<String>,
    each: Vec<Each>,
    is_compared: bool,
    object: std::marker::PhantomData<fn() -> O>,
}

impl<O> fmt::Debug for Picked<'_, O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Picked").field(&self.each).finish()
    }
}

impl<'a, O: Fields + Clone> Picked<'a, O> {
    /// Refuses a request that names no objects, too many, or one twice.
    pub(super) fn new(
        press: &'a Press,
        who: &'a Asker,
        rules: &'a Rules,
        may_read: impl Fn(&str) -> bool,
    ) -> Result<Self, Refused> {
        let invalid = |text: &str| Refused::new(Reason::Invalid, text);
        let chosen = press.objects.as_deref().unwrap_or_default();
        if chosen.is_empty() || press.object.is_some() {
            return Err(invalid("it does not say which objects"));
        }
        let most = Limits::new().most().changes;
        if chosen.len() > most {
            let text = format!("a request has at most {most} objects");
            let most = u32::try_from(most).unwrap_or(u32::MAX);
            return Err(Refused::new(Reason::Limit, text).with("limit", most));
        }
        let names: BTreeSet<_> = chosen.iter().map(|one| &*one.object).collect();
        if names.len() < chosen.len() {
            return Err(invalid("it names an object twice"));
        }
        let hidden = names.into_iter().filter(|name| !may_read(name));
        Ok(Self {
            press,
            who,
            rules,
            hidden: hidden.map(str::to_owned).collect(),
            each: chosen.iter().map(|one| Each::done(&*one.object)).collect(),
            is_compared: false,
            object: std::marker::PhantomData,
        })
    }

    /// The request, with what was typed and whether a person has [agreed](Press::asked).
    pub const fn press(&self) -> &'a Press {
        self.press
    }

    /// Who asks.
    pub const fn who(&self) -> &'a Asker {
        self.who
    }

    /// Those that are still as they were seen, with their names; there may be none. `now` gives an
    /// object as it is. Under the same lock as the change, or somebody else can change one between.
    pub fn compare(&mut self, now: impl Fn(&str) -> Option<O>) -> Vec<(String, O)> {
        self.is_compared = true;
        let mut same = Vec::new();
        let chosen = self.press.objects.iter().flatten();
        for (chosen, each) in chosen.zip(&mut self.each) {
            let name = &chosen.object;
            let object = now(name).filter(|_| !self.hidden.contains(name));
            let Some(object) = object else {
                *each = Each::refused(&**name, Refused::not_found(&format!("object {name}")));
                continue;
            };
            let version = self.rules.whole(&held(object.clone()));
            if version != chosen.version {
                let text = "somebody else has changed this meanwhile";
                *each = Each::refused(&**name, Refused::new(Reason::Conflict, text));
                each.version = Some(version);
                continue;
            }
            same.push((name.clone(), object));
        }
        same
    }

    /// Nothing was done to this one, and why.
    pub fn refuse(&mut self, object: &str, why: Refused) {
        if let Some(each) = self.of(object) {
            *each = Each::refused(object, why);
        }
    }

    /// Says something of one it was done to.
    pub fn note(&mut self, object: &str, text: impl Into<String>) {
        if let Some(each) = self.of(object) {
            each.text = Some(text.into());
        }
    }

    /// What has become of each so far, for work that [goes on](Did::Begun): its end says it in
    /// [`Pressed::objects`](soulkit_api::panel::Pressed::objects).
    pub fn each(&self) -> &[Each] {
        &self.each
    }

    fn of(&mut self, object: &str) -> Option<&mut Each> {
        self.each.iter_mut().find(|each| each.object == object)
    }

    /// The answer for each, with the versions they have by now; `None` if the plugin has never
    /// compared them.
    pub(super) fn end(self, now: impl Fn(&str) -> Option<O>) -> Option<Vec<Each>> {
        let rules = self.rules;
        let is_compared = self.is_compared;
        let version = |mut each: Each| {
            if each.refused.is_none() {
                let object = now(&each.object).map(|object| rules.whole(&held(object)));
                each.version = Some(object.unwrap_or_else(Version::none));
            }
            each
        };
        is_compared.then(|| self.each.into_iter().map(version).collect())
    }
}
