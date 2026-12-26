//! Tries buttons for chosen objects, and values that are made of others.

use std::collections::BTreeMap;

use super::super::{CHOSEN, Each, PageInfo, PageText, Press, Pressed, UNSAVED};
use super::{
    Block, Data, Description, Fault, Found, Outcome, Place, Read, Reader, Reason, Stamped, Trial,
    Value, Version, is_same, other, stands, wrong,
};
use crate::panel::{Asked, Asks, Person};

/// A version nobody has seen of anything.
const NEVER: &str = "never-seen";

fn can(description: &Description, ability: &str) -> bool {
    description.can.iter().any(|can| can == ability)
}

fn tables(blocks: &[Block], all: &mut Vec<Block>) {
    for block in blocks {
        all.extend(block.buttons());
        tables(&block.blocks(), all);
    }
}

impl Trial<'_> {
    fn later(&self, ability: &str) -> Reader<'_> {
        let asked = Asked::by(Person::new(Asks::Console));
        let ask = |function: &str, request: Data| self.send(function, request);
        Reader::new(ask, asked).owner_can(vec![ability.to_owned()])
    }

    /// All buttons for chosen objects of a page. Nothing is ever done: each object is one that is
    /// not there, or another one than was seen.
    pub(super) fn chosen(
        &self,
        description: &Description,
        info: &PageInfo,
        text: &PageText,
        object: &str,
    ) {
        let mut all = Vec::new();
        tables(&text.blocks, &mut all);
        if !all.is_empty() && !can(description, CHOSEN) {
            let page = &info.id;
            self.fault(format!(
                "page {page}: it has buttons for chosen objects and does not say {CHOSEN}"
            ));
        }
        for button in all {
            let what = format!("page {}, {} for chosen objects", info.id, button.id());
            self.note(&what, self.pressed(info, &button, object));
        }
    }

    fn pressed(&self, info: &PageInfo, button: &Block, object: &str) -> Found {
        if !self.has("do") {
            return Err("it needs the function do".to_owned());
        }
        if button.kind() != "button" {
            return Err("it is no button".to_owned());
        }
        let never: Version = NEVER.parse().unwrap_or_else(|_| Version::none());
        let press = |objects: &[&str]| {
            let mut press = Press::new(self.id(), &*info.id, button.id());
            press.asked = true;
            press.objects(objects.iter().map(|name| (*name, never.clone())))
        };
        let mut without = press(&[]);
        without.objects = None;
        let mut unknown = press(&[object]);
        "no-such-button".clone_into(&mut unknown.button);
        for (what, press) in [
            ("no objects named", without),
            ("no object", press(&[])),
            ("the same object twice", press(&[object, object])),
            ("another button", unknown),
        ] {
            let refused = self.is_refused("do", &press.into_data(), None);
            refused.map_err(|why| format!("{what}: {why}"))?;
        }
        let look = || self.reader().read_all(&info.id, Some(object));
        let before = look().map_err(|why| why.to_string())?;
        let press = press(&["no-such-object", object]);
        let mut answers = Vec::new();
        for _ in 0..2 {
            match self.later(CHOSEN).press(press.clone()) {
                Ok(Outcome::Done { done, .. }) => answers.push(done),
                // It wants something to be typed first.
                Err(Fault::Refused(refused)) if refused.reason == Reason::Invalid => return Ok(()),
                other => return Err(format!("not an answer for each object but {other:?}")),
            }
        }
        let after = look().map_err(|why| why.to_string())?;
        if !is_same(&before.values, &after.values) || before.version != after.version {
            return Err("an object that was another one by now has changed".to_owned());
        }
        let [first, again] = &answers[..] else {
            return Ok(());
        };
        if first.clone().into_data() != again.clone().into_data() {
            return Err("the same request twice, and another answer".to_owned());
        }
        for (each, (name, reason)) in each_of(first)?.iter().zip([
            ("no-such-object", Reason::NotFound),
            (object, Reason::Conflict),
        ]) {
            if each.object != name || each.refused != Some(reason.clone()) {
                let word = reason.word();
                return Err(format!("{name}: not {word} but {each:?}"));
            }
            if each.text.as_deref().unwrap_or_default().trim().is_empty() {
                return Err(format!("{name}: the refusal has no text"));
            }
        }
        Ok(())
    }

    /// The values of a place that are made of others.
    pub(super) fn made(
        &self,
        description: &Description,
        place: &Place,
        fields: &BTreeMap<String, Block>,
        values: &BTreeMap<String, Stamped>,
    ) {
        for (path, block) in fields.iter().filter(|(_, block)| !block.needs().is_empty()) {
            if !can(description, UNSAVED) {
                self.fault(format!("{path} is made of others, without {UNSAVED}"));
            }
            let tried = self.made_of(place, fields, values, (path, &block.needs()));
            self.note(&format!("{place}, {path}"), tried);
        }
    }

    fn made_of(
        &self,
        place: &Place,
        fields: &BTreeMap<String, Block>,
        values: &BTreeMap<String, Stamped>,
        (path, needs): (&String, &[String]),
    ) -> Found {
        let read = |typed: BTreeMap<String, Data>| {
            let mut read = Read::new(&*place.page, place.object.as_deref());
            (read.paths, read.with) = (Some(vec![path.clone()]), Some(typed));
            read
        };
        for need in needs {
            let block = fields
                .get(need)
                .ok_or_else(|| format!("there is no {need} it could be made of"))?;
            if block.is_secret() {
                return Err(format!("it is made of {need}, which is a secret"));
            }
            let now = values.get(need).and_then(stands).cloned();
            let own = self.values.get(need).cloned();
            let new = own.or_else(|| other(&block.shape()?, now.as_ref()));
            let Some(new) = new.or(now) else { continue };
            let with = self.later(UNSAVED).read(read([(need.clone(), new)].into()));
            let with = with.map_err(|why| format!("with another {need}: {why}"))?;
            if with.values.keys().ne([path]) {
                return Err(format!("with another {need}: not only {path}"));
            }
            super::check_values(&with.values, fields)?;
            if let Some(wrong) = wrong(block) {
                let read = read([(need.clone(), wrong)].into()).into_data();
                let refused = self.is_refused("read", &read, None);
                refused.map_err(|why| format!("with a wrong {need}: {why}"))?;
            }
        }
        let unknown = read([("no.such-path".to_owned(), 1.into())].into()).into_data();
        let refused = self.is_refused("read", &unknown, None);
        refused.map_err(|why| format!("with a value there is not: {why}"))?;
        let after = self.read(place, fields)?;
        if is_same(values, &after.values) {
            Ok(())
        } else {
            Err("what was only typed has changed something".to_owned())
        }
    }
}

fn each_of(done: &Pressed) -> Found<&[Each]> {
    let each = done.objects.as_deref();
    let each = each.ok_or("it does not say what has become of each object")?;
    match each.len() {
        2 => Ok(each),
        count => Err(format!("2 objects, and {count} answers")),
    }
}
