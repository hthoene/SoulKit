//! Everything that can be tried with a page of objects.

use soulshale_plugin::calls::Data;

use super::{Found, Place, Trial, check_values, with_unknown};
use crate::panel::{
    Change, Column, Description, JUMP, List, Origin, PageInfo, PageText, Read, Row, Rows, Sequence,
    Sort, Verb, Where,
};
use crate::refused::Reason;
use crate::value::{Shown, Value};
use crate::versions::Version;

/// A page with objects.
pub(super) struct Objects<'t, 'a> {
    pub(super) trial: &'t Trial<'a>,
    pub(super) info: &'t PageInfo,
    pub(super) text: &'t PageText,
    pub(super) description: &'t Description,
}

impl Objects<'_, '_> {
    pub(super) fn all(&self) -> Found {
        let trial = self.trial;
        if !trial.has("list") {
            return Err("it has objects, and there is no function list".to_owned());
        }
        let list = List::new(&*self.info.id);
        let names = self.names(list.clone())?;
        self.pages(&names)?;
        trial.note("list, unknown things", self.unknown_things());
        self.columns()?;
        let read = Read::new(&*self.info.id, Some("no-such-object")).into_data();
        trial.note(
            "an object that is not there",
            trial.is_refused("read", &read, Some(&Reason::NotFound)),
        );
        let made = self.made(names.first())?;
        let place = |object: String| Place {
            page: self.info.id.clone(),
            object: Some(object),
        };
        let Some(object) = made.clone().or_else(|| names.first().cloned()) else {
            return Err("there is no object to try; see Trial::example".to_owned());
        };
        trial.chosen(self.description, self.info, self.text, &object);
        trial.place(
            &place(object.clone()),
            self.description,
            self.info,
            self.text,
        )?;
        match made {
            Some(object) => self.removed(&place(object)),
            None => Ok(()),
        }
    }

    fn can_jump(&self) -> bool {
        self.description.can.iter().any(|can| can == JUMP)
    }

    fn list(&self, list: List) -> Found<Rows> {
        let can = if self.can_jump() {
            vec![JUMP.to_owned()]
        } else {
            Vec::new()
        };
        let rows = self.trial.reader().owner_can(can).list(list);
        let rows = rows.map_err(|why| format!("list: {why}"))?;
        let fields = self.text.values();
        for row in &rows.rows {
            check_values(&row.values, &fields).map_err(|why| format!("list: {why}"))?;
        }
        Ok(rows)
    }

    /// The names of all objects.
    fn names(&self, list: List) -> Found<Vec<String>> {
        let rows = self.rows(list)?.into_iter();
        Ok(rows.map(|row| row.object).collect())
    }

    /// All rows, however many answers that takes.
    fn rows(&self, mut list: List) -> Found<Vec<Row>> {
        let mut all = Vec::new();
        loop {
            let rows = self.list(list.clone())?;
            if rows.next.is_some() && rows.rows.is_empty() {
                return Err("list: `next` behind no rows".to_owned());
            }
            all.extend(rows.rows);
            // More than anybody tries out: it goes round in circles.
            if all.len() > 100_000 {
                return Err("list: it does not end".to_owned());
            }
            match rows.next {
                Some(next) => list.after = Some(next),
                None => return Ok(all),
            }
        }
    }

    fn pages(&self, names: &[String]) -> Found {
        let mut list = List::new(&*self.info.id);
        list.count = Some(1);
        if self.list(list.clone())?.rows.len() > 1 {
            return Err("list: more rows than were asked for".to_owned());
        }
        if self.names(list.clone())? != names {
            return Err("list: one after the other they are not the same as at once".to_owned());
        }
        if self.can_jump() && names.len() > 1 {
            list.skip = Some(1);
            let second = self.list(list)?.rows.into_iter().next();
            if second.map(|row| row.object).as_ref() != names.get(1) {
                return Err("list: `skip` of 1 does not give the second one".to_owned());
            }
        }
        Ok(())
    }

    fn unknown_things(&self) -> Found {
        let mut list = List::new(&*self.info.id);
        let path = self.text.values().into_keys().next().unwrap_or_default();
        list.r#where = vec![Where::is(&*path, 1)];
        list.sort = vec![Sort::by(path)];
        for (place, request) in with_unknown(&list.into_data()) {
            let why = Some(&Reason::NotUnderstood);
            let refused = self.trial.is_refused("list", &request, why);
            refused.map_err(|why| format!("an unknown field in {place:?}: {why}"))?;
        }
        let unknown = "no.such-path";
        let mut by = List::new(&*self.info.id);
        by.r#where = vec![Where::is(unknown, 1)];
        let mut sorted = List::new(&*self.info.id);
        sorted.sort = vec![Sort::by(unknown)];
        for list in [by, sorted] {
            self.trial.is_refused("list", &list.into_data(), None)?;
        }
        Ok(())
    }

    /// Sorts by each column that allows it, and filters by a value.
    fn columns(&self) -> Found {
        let tables = self
            .text
            .blocks
            .iter()
            .filter(|block| block.kind() == "table");
        for table in tables {
            let columns = table.get::<Vec<Column>>("columns").unwrap_or_default();
            let sorted: Vec<_> = columns.into_iter().filter(|column| column.sort).collect();
            for column in &sorted {
                let path = &column.path;
                self.sorted(path)
                    .map_err(|why| format!("list sorted by {path}: {why}"))?;
            }
            if let [first, .., last] = &*sorted {
                let paths = [&*first.path, &*last.path];
                let mut list = List::new(&*self.info.id);
                list.sort = paths.map(Sort::by).into();
                self.follows(list, &paths, true)
                    .map_err(|why| format!("list sorted by {}: {why}", paths.join(", then ")))?;
            }
            if let Some(Sequence { path, within }) = table.get("order") {
                let paths: Vec<_> = within.iter().chain([&path]).map(|path| &**path).collect();
                let list = List::new(&*self.info.id);
                let rows = self.list(list.clone())?.rows;
                let missing =
                    |path: &&&str| !rows.iter().all(|row| row.values.contains_key(**path));
                if let Some(path) = paths.iter().find(missing) {
                    return Err(format!(
                        "list without `paths`: {path} is missing, by which objects are moved"
                    ));
                }
                self.follows(list, &paths, within.is_none())
                    .map_err(|why| {
                        format!("list without a wish, by the order of the table: {why}")
                    })?;
            }
            for path in table.get::<Vec<String>>("filters").unwrap_or_default() {
                self.filtered(&path)
                    .map_err(|why| format!("list where {path}: {why}"))?;
            }
        }
        Ok(())
    }

    /// Whether what is equal in the first value stands together, and there in the second one. Numbers
    /// have to rise as well; how texts are sorted is up to the owner.
    fn follows(&self, mut list: List, paths: &[&str], first_rises: bool) -> Found {
        list.paths = Some(paths.iter().map(|path| (*path).to_owned()).collect());
        let value = |row: &Row, path: &str| row.values.get(path).and_then(|one| one.value.clone());
        let rows = self.rows(list)?;
        let rows = rows
            .iter()
            .map(|row| paths.iter().map(|path| value(row, path)).collect());
        let rows: Vec<Vec<_>> = rows.collect();
        if is_in_order(&rows, 0, first_rises) {
            Ok(())
        } else {
            Err(format!(
                "the rows are not in the order of {}",
                paths.join(", then ")
            ))
        }
    }

    fn sorted(&self, path: &str) -> Found {
        let mut list = List::new(&*self.info.id);
        list.sort = vec![Sort::by(path)];
        let up = self.names(list.clone())?;
        self.follows(list.clone(), &[path], true)?;
        list.sort = vec![Sort {
            path: path.to_owned(),
            down: true,
        }];
        let mut down = self.names(list)?;
        down.sort();
        let mut all = up;
        all.sort();
        if all != down {
            return Err("up and down there are other objects".to_owned());
        }
        Ok(())
    }

    fn filtered(&self, path: &str) -> Found {
        let mut list = List::new(&*self.info.id);
        list.paths = Some(vec![path.to_owned()]);
        let rows = self.list(list.clone())?.rows;
        let value = |row: &Row| row.values.get(path).and_then(|value| value.value.clone());
        let Some(first) = rows.iter().find_map(value) else {
            return Ok(());
        };
        list.r#where = vec![Where::is(path, first.clone())];
        let found = self.list(list)?.rows;
        if found.is_empty() || found.iter().any(|row| value(row).as_ref() != Some(&first)) {
            return Err(format!("not exactly those with {}", Shown(&first)));
        }
        Ok(())
    }

    /// Makes an object, if that can be done.
    fn made(&self, first: Option<&String>) -> Found<Option<String>> {
        let trial = self.trial;
        let page = &*self.info.id;
        let (name, values) = match (trial.examples.get(page), first) {
            (Some((name, values)), _) => (name.clone(), values.clone()),
            (None, Some(first)) => {
                let read = trial.reader().read_all(page, Some(first));
                let read = read.map_err(|why| format!("read: {why}"))?;
                let fields = self.text.values();
                let own = read.values.into_iter();
                let own = own.filter(|(_, now)| now.from != Some(Origin::Above));
                let values = own.filter(|(path, _)| {
                    fields
                        .get(path)
                        .is_some_and(|block| block.can_be_changed(|_| false))
                });
                let values = values.filter_map(|(path, now)| Some((path, now.value?)));
                (trial.id(), values.collect())
            }
            (None, None) => return Ok(None),
        };
        let make = Change::on(page, Some(&name)).make(values);
        if !self.info.allows(&Verb::Make) {
            let refused = trial.refused_change(&[make], None);
            trial.note(
                "a new object on a page without the verb make",
                refused.map(drop),
            );
            return Ok(None);
        }
        let done = trial.apply(vec![make.clone()]);
        let done = done.map_err(|why| format!("a new object: {why}; see Trial::example"))?;
        let object = done.done.first().and_then(|one| one.object.clone());
        let object = object.ok_or("a new object: `done` does not name it")?;
        if !self.names(List::new(page))?.contains(&object) {
            return Err(format!("the new object {object} is not in the list"));
        }
        if object == name {
            let refused = trial.refused_change(&[make], Some(&Reason::Exists));
            trial.note("a new object with a name that is taken", refused.map(drop));
        }
        trial.count(|tried| tried.objects += 1);
        Ok(Some(object))
    }

    fn removed(&self, place: &Place) -> Found {
        let trial = self.trial;
        let object = place.object.as_deref();
        let page = &*self.info.id;
        let read = trial
            .reader()
            .read_all(page, object)
            .map_err(|why| format!("read: {why}"))?;
        let Some(seen) = read.version else {
            return if self.info.allows(&Verb::Remove) {
                Err("it can be removed, and `read` has no version of the whole".to_owned())
            } else {
                Ok(())
            };
        };
        if !self.info.allows(&Verb::Remove) {
            let remove = Change::on(page, object).remove(seen);
            let refused = trial.refused_change(&[remove], None);
            trial.note(
                "removing on a page without the verb remove",
                refused.map(drop),
            );
            return Ok(());
        }
        let old: Version = "an-old-one".parse().map_err(|_| "no version")?;
        let remove = Change::on(page, object).remove(old);
        let refused = trial.refused_change(&[remove], Some(&Reason::Conflict));
        trial.note("removing from an old version", refused.map(drop));
        // Together with something wrong it stays.
        let both = vec![
            Change::on(page, object).remove(seen.clone()),
            Change::on(page, Some("no-such-object")).remove(seen.clone()),
        ];
        let refused = trial.refused_change(&both, None);
        trial.note("removing it and one that is not there", refused.map(drop));
        trial.apply(vec![Change::on(page, object).remove(seen.clone())])?;
        let read = Read::new(page, object).into_data();
        trial.is_refused("read", &read, Some(&Reason::NotFound))?;
        let again = trial.refused_change(&[Change::on(page, object).remove(seen)], None);
        trial.note("removing it again", again.map(drop));
        if self
            .names(List::new(page))?
            .iter()
            .any(|name| Some(&**name) == object)
        {
            return Err("removed, and still in the list".to_owned());
        }
        Ok(())
    }
}

/// Whether rows are grouped by the value at this place, and each group by those behind it.
fn is_in_order(rows: &[Vec<Option<Data>>], at: usize, rises: bool) -> bool {
    // Whoever does not look at small and large letters mixes them.
    let key = |row: &Vec<Option<Data>>| match row.get(at).cloned().flatten() {
        Some(Data::Text(text)) => Some(Data::Text(text.to_lowercase())),
        value => value,
    };
    if rows.first().is_none_or(|row| at >= row.len()) {
        return true;
    }
    let groups: Vec<_> = rows.chunk_by(|one, other| key(one) == key(other)).collect();
    let keys: Vec<_> = groups
        .iter()
        .filter_map(|group| group.first().map(key))
        .collect();
    let number = |key: &Option<Data>| key.as_ref().and_then(|key| key.to::<f64>().ok());
    let is_up = |pair: &[Option<Data>]| match pair {
        [one, other] => !matches!((number(one), number(other)), (Some(a), Some(b)) if a > b),
        _ => true,
    };
    let is_once = keys
        .iter()
        .enumerate()
        .all(|(place, key)| !keys.iter().take(place).any(|one| one == key));
    is_once
        && (!rises || keys.windows(2).all(is_up))
        && groups
            .into_iter()
            .all(|group| is_in_order(group, at + 1, true))
}
