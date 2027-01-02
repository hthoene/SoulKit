//! Everything that can be tried with one value.

use std::collections::BTreeMap;

use soulshale_plugin::calls::Data;

use super::{Applied, Found, Hook, Place, Trial, stands, with_unknown, wrong};
use crate::panel::{
    Apply, Asked, At, Block, Change, Check, Checked, End, Options, Order, Outcome, PageAsk, Person,
    Press, Read, Stamped, Values,
};
use crate::refused::{Fault, Reason};
use crate::value::{Shown, Value};
use crate::versions::Version;

/// One value of a place that can be changed.
pub(super) struct One<'t, 'a> {
    pub(super) trial: &'t Trial<'a>,
    pub(super) place: &'t Place,
    pub(super) fields: &'t BTreeMap<String, Block>,
    pub(super) path: String,
    pub(super) old: Option<Data>,
    pub(super) new: Data,
}

impl One<'_, '_> {
    fn change(&self) -> Change {
        Change::on(&*self.place.page, self.place.object.as_deref())
    }

    fn set(&self, value: Data, seen: &Version) -> Change {
        self.change().set(&*self.path, value, seen.clone())
    }

    fn read(&self) -> Found<Stamped> {
        let mut values = self.trial.read(self.place, self.fields)?.values;
        let value = values.remove(&self.path);
        value.ok_or_else(|| format!("{} is gone", self.path))
    }

    pub(super) fn all(&self, values: &Values) -> Found {
        let trial = self.trial;
        let path = &self.path;
        trial.note(&format!("{path}, unknown things"), self.unknown_things());
        trial.note(&format!("{path}, check"), self.only_checked());
        self.there_and_back()
            .map_err(|why| format!("a change of {path}: {why}"))?;
        trial.count(|tried| tried.values += 1);
        trial.note(&format!("{path} from an old version"), self.old_version());
        trial.note(
            &format!("{path}, wrong among right"),
            self.wrong_among_right(values),
        );
        trial.note("a path that is not there", {
            let now = self.read()?;
            let change = self.set(self.new.clone(), &now.version);
            let change = change.set("no.such-path", 1, Version::none());
            trial.refused_change(&[change], None).map(drop)
        });
        if let Some(disk) = &trial.disk {
            let tried = self.full_disk(disk);
            disk(false);
            trial.note(&format!("{path} with a full disk"), tried);
        }
        if let Some(restart) = &trial.restart {
            trial.note(&format!("{path} and a restart"), self.restarted(restart));
        }
        self.options();
        Ok(())
    }

    /// Changes it, repeats the request, asks what became of it, and changes it back.
    fn there_and_back(&self) -> Found {
        let trial = self.trial;
        let now = self.read()?;
        let done = trial.apply(vec![self.set(self.new.clone(), &now.version)])?;
        self.is_done(&done, &now.version)?;
        let mut again = Apply::new(&*done.id, done.changes.clone());
        again.asked = true;
        let first = self.read()?;
        // Back, so that a repeated request that is carried out would show.
        let back = match &self.old {
            Some(old) => self.set(old.clone(), &first.version),
            None => self.change().unset(&*self.path, first.version),
        };
        let back = trial.apply(vec![back])?;
        let now = self.read()?;
        if stands(&now) != self.old.as_ref() {
            return Err("changed back it is another value than before".to_owned());
        }
        let repeated = trial
            .reader()
            .apply(again)
            .map_err(|why| format!("repeated: {why}"))?;
        let is_same = match repeated {
            Outcome::Done { done: again, .. } => again.into_data() == done.done.clone().into_data(),
            Outcome::Order(_) => true,
            _ => false,
        };
        if !is_same {
            return Err("the same request again has another answer".to_owned());
        }
        if stands(&self.read()?) != self.old.as_ref() {
            return Err("the same request again was carried out twice".to_owned());
        }
        for done in [&done, &back] {
            if done.saved && !trial.has("order") {
                continue;
            }
            let end = trial.ended(&done.id)?.end;
            if end != Some(End::Done) {
                return Err(format!("order: it is done and ends as {end:?}"));
            }
        }
        Ok(())
    }

    /// Whether the answer of a change says what was done, and `read` the same.
    fn is_done(&self, done: &Applied, seen: &Version) -> Found {
        let [changed] = &*done.done else {
            return Err(format!("one change, and {} in `done`", done.done.len()));
        };
        if changed.page != self.place.page || changed.object != self.place.object {
            return Err("`done` names another place".to_owned());
        }
        let value = changed
            .values
            .get(&self.path)
            .ok_or("`done` does not have the value")?;
        if stands(value) != Some(&self.new) {
            let got = stands(value).unwrap_or(&Data::Null);
            return Err(format!("wanted {}, got {}", Shown(&self.new), Shown(got)));
        }
        if changed.before.get(&self.path) != self.old.as_ref() {
            return Err("`before` is not what it was".to_owned());
        }
        let read = self.read()?;
        if read.version != value.version || stands(&read) != stands(value) {
            return Err("`read` says something else than `done`".to_owned());
        }
        if read.version == *seen {
            return Err("its version is the same after a change".to_owned());
        }
        Ok(())
    }

    fn only_checked(&self) -> Found {
        let trial = self.trial;
        if !trial.has("check") {
            return Ok(());
        }
        let before = self.read()?;
        let change = self.set(self.new.clone(), &before.version);
        let checked = trial
            .reader()
            .check(vec![change])
            .map_err(|why| why.to_string())?;
        if let Checked::Fine(would) = &checked
            && would.len() != 1
        {
            return Err(format!("one change, and {} in `checked`", would.len()));
        }
        let now = self.read()?;
        if now.version != before.version || stands(&now) != stands(&before) {
            return Err("it has changed the value".to_owned());
        }
        Ok(())
    }

    fn old_version(&self) -> Found {
        let now = self.read()?;
        let old: Version = "an-old-one".parse().map_err(|_| "no version")?;
        let change = self.set(self.new.clone(), &old);
        let refused = self
            .trial
            .refused_change(&[change], Some(&Reason::Conflict))?;
        let places = refused.places();
        let place = places
            .iter()
            .find(|place| place.path.as_ref() == Some(&self.path));
        let place = place.ok_or("`at` does not name the value")?;
        if place.change != 0 {
            return Err(format!("`at` names the change {} and not 0", place.change));
        }
        if place.version.as_ref() != Some(&now.version) {
            return Err("`at` does not have its version now".to_owned());
        }
        // Whoever has seen something old has to look again in any case.
        if let Some(wrong) = self.fields.get(&self.path).and_then(wrong) {
            let refused = self
                .trial
                .refused_change(&[self.set(wrong, &old)], Some(&Reason::Conflict));
            refused.map_err(|why| format!("with a wrong value: {why}"))?;
        }
        Ok(())
    }

    /// Two values in one change, and in two changes; the second one is wrong.
    fn wrong_among_right(&self, values: &Values) -> Found {
        let mine = self.read()?;
        let fields = self.fields.iter().filter(|(path, block)| {
            block.can_be_changed(|_| false) && !block.is_secret() && **path != self.path
        });
        let mut others = fields.filter_map(|(path, block)| {
            let now = values.values.get(path)?;
            Some((path, wrong(block)?, now.version.clone()))
        });
        let right = self.set(self.new.clone(), &mine.version);
        let (path, tries) = if let Some((path, wrong, seen)) = others.next() {
            let one = right.clone().set(path, wrong.clone(), seen.clone());
            let two = self.change().set(path, wrong, seen);
            (path.clone(), vec![(0, vec![one]), (1, vec![right, two])])
        } else {
            let wrong = self.fields.get(&self.path).and_then(wrong);
            let Some(wrong) = wrong else {
                return Ok(());
            };
            (
                self.path.clone(),
                vec![(0, vec![self.set(wrong, &mine.version)])],
            )
        };
        for (change, changes) in tries {
            let refused = self
                .trial
                .refused_change(&changes, Some(&Reason::Invalid))?;
            let places = refused.places();
            let is_it = |place: &&At| place.path.as_ref() == Some(&path);
            let place = places.iter().find(is_it);
            let place = place.ok_or_else(|| format!("`at` does not name {path}"))?;
            if place.change != change {
                let what = format!("`at` names the change {} and not {change}", place.change);
                return Err(what);
            }
        }
        // All or nothing holds over pages, too.
        let both = [
            self.set(self.new.clone(), &mine.version),
            Change::on("no-such-page", None).set("any", 1, Version::none()),
        ];
        let refused = self.trial.refused_change(&both, None);
        refused.map_err(|why| format!("together with a page that is not there: {why}"))?;
        Ok(())
    }

    /// The same requests with something in them nobody knows: a hint is passed over, all else is
    /// refused.
    fn unknown_things(&self) -> Found {
        let trial = self.trial;
        let read = Read::new(&*self.place.page, self.place.object.as_deref()).into_data();
        let before = self.read()?;
        let change = self.set(self.new.clone(), &before.version);
        let apply = Apply::new(trial.id(), vec![change.clone()]).into_data();
        let check = Check {
            changes: vec![change],
        }
        .into_data();
        let mut requests = vec![("read", read.clone()), ("apply", apply), ("check", check)];
        let page = self.place.page.clone();
        requests.push(("page", PageAsk { page: page.clone() }.into_data()));
        requests.push(("order", Order::new("any").into_data()));
        requests.push(("do", Press::new(trial.id(), page, "any").into_data()));
        requests.push((
            "options",
            Options::new(&*self.place.page, &*self.path).into_data(),
        ));
        for (function, request) in requests {
            if !trial.has(function) {
                continue;
            }
            for (place, request) in with_unknown(&request) {
                let refused = trial.is_refused(function, &request, Some(&Reason::NotUnderstood));
                refused.map_err(|why| {
                    format!("{function} with an unknown field in {place:?}: {why}")
                })?;
            }
        }
        let now = self.read()?;
        if now.version != before.version {
            return Err("refused, and yet something has changed".to_owned());
        }
        let plain = trial.send("read", Asked::default().sign(read.clone()));
        let mut hinted = Asked::default().and_can("later-9").sign(read);
        if let Data::Fields(fields) = &mut hinted {
            fields.insert(super::written::LATER.to_owned(), 1.into());
            let by = Person::new("spirit".into());
            let mut by = by.into_data();
            if let Data::Fields(by) = &mut by {
                by.insert("later".to_owned(), true.into());
            }
            fields.insert("_by".to_owned(), by);
        }
        match (plain, trial.send("read", hinted)) {
            (Ok(plain), Ok(hinted)) if plain == hinted => Ok(()),
            (_, Ok(answer)) => Err(format!(
                "read with unknown hints: another answer, {}",
                Shown(&answer)
            )),
            (_, Err(why)) => Err(format!("read with unknown hints: {why}")),
        }
    }

    fn full_disk(&self, disk: &Hook<'_, bool>) -> Found {
        let trial = self.trial;
        let before = self.read()?;
        disk(true);
        let change = || vec![self.set(self.new.clone(), &before.version)];
        let id = trial.id();
        let mut apply = Apply::new(&*id, change());
        apply.asked = true;
        let done = match trial.reader().apply(apply) {
            Err(Fault::Refused(_)) => {
                let now = self.read()?;
                return if now.version == before.version {
                    Ok(())
                } else {
                    Err("refused, and yet something has changed".to_owned())
                };
            }
            outcome => trial
                .applied(&id, outcome)?
                .map_err(|_| "it asks after a yes")?,
        };
        if done.1 {
            return Err("it says `saved`".to_owned());
        }
        (trial.settle)(());
        let progress = trial.reader().order(Order::new(&*id));
        let progress = progress.map_err(|why| format!("order: {why}"))?;
        if progress.end == Some(End::Done) {
            return Err("order: it says `done`".to_owned());
        }
        disk(false);
        let end = trial.ended(&id)?.end;
        if end != Some(End::Done) && end != Some(End::Unsaved) {
            return Err(format!("order: with room again it ends as {end:?}"));
        }
        self.back()
    }

    fn back(&self) -> Found {
        let now = self.read()?;
        let back = match &self.old {
            Some(old) => self.set(old.clone(), &now.version),
            None => self.change().unset(&*self.path, now.version),
        };
        self.trial.apply(vec![back]).map(drop)
    }

    fn restarted(&self, restart: &Hook<'_>) -> Found {
        let trial = self.trial;
        let now = self.read()?;
        let done = trial.apply(vec![self.set(self.new.clone(), &now.version)])?;
        restart(());
        let now = self.read()?;
        if stands(&now) != Some(&self.new) {
            return Err("what was in force is lost".to_owned());
        }
        if trial.has("order") {
            // It may have forgotten the request, but must not say that nothing has happened.
            match trial.reader().order(Order::new(&*done.id)) {
                Ok(progress) if progress.end == Some(End::Refused) => {
                    return Err("order: it says that nothing has changed".to_owned());
                }
                Err(Fault::Refused(refused)) if refused.reason == Reason::NotFound => {}
                Err(other) => return Err(format!("order: {other}")),
                Ok(_) => {}
            }
        }
        self.back()
    }

    fn options(&self) {
        let all = self.fields.iter();
        let wanted = |block: &Block| block.get::<bool>("options") == Some(true);
        for (path, _) in all.filter(|(_, block)| wanted(block)) {
            let mut options = Options::new(&*self.place.page, path);
            options.object.clone_from(&self.place.object);
            options.count = Some(1);
            let what = format!("options for {path}");
            match self.trial.reader().options(options) {
                Ok(proposals) if proposals.options.len() > 1 => {
                    self.trial
                        .fault(format!("{what}: more than were asked for"));
                }
                Ok(_) => {}
                Err(why) => self.trial.fault(format!("{what}: {why}")),
            }
        }
    }
}
