//! The side that reads pages and changes values.

use std::collections::BTreeMap;
use std::fmt;

use soulshale_plugin::Result as SdkResult;
use soulshale_plugin::calls::Data;

use super::answer::plain;
use super::{
    ABILITIES, Apply, Asked, Block, Change, Changed, Check, Checked, Description, Export, Given,
    Import, List, Options, Order, Outcome, PageAsk, PageText, Press, Pressed, Progress, Proposals,
    Read, Rows, Stamped, Taken, Values, not_understood,
};
use crate::api::Api;
use crate::record::short;
use crate::refused::Fault;
use crate::value::{Value, Wrong};

/// Asks one owner. It knows nothing of rights: who may see and change what is for whoever uses it.
///
/// Each function gives a refusal as [`Fault::Refused`]. If a [fault is
/// unclear](Fault::is_unclear), or the [outcome](Outcome::Unclear) is, a change may have happened: do
/// not ask for the same again, but for its [`order`](Self::order), and if that is not known, read and
/// compare.
pub struct Reader<'a> {
    ask: Box<Ask<'a>>,
    asked: Asked,
    /// What the owner understands beyond the first version.
    owner: Vec<String>,
}

type Ask<'a> = dyn Fn(&str, Data) -> SdkResult<Data> + 'a;

impl fmt::Debug for Reader<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Reader").field(&self.asked).finish()
    }
}

impl<'a> Reader<'a> {
    /// Asks with this function, which gets the name of one and the request.
    pub fn new(ask: impl Fn(&str, Data) -> SdkResult<Data> + 'a, asked: Asked) -> Self {
        let ask = Box::new(ask);
        let owner = Vec::new();
        Self { ask, asked, owner }
    }

    /// The owner has said in [`Description::can`] that it understands this beyond the first version.
    /// Without that nothing of it is sent.
    #[must_use]
    pub fn owner_can(mut self, can: Vec<String>) -> Self {
        self.owner = can;
        self
    }

    /// Asks the plugin behind this interface, `<plugin>:panel`, and waits. On a thread of the
    /// plugin's own, never on one a tick waits for.
    pub fn of(api: &'a Api, asked: Asked) -> Self {
        let functions = api.functions();
        Self::new(
            |name, request| functions.call_from_thread(name, request),
            asked,
        )
    }

    fn call(&self, function: &str, request: impl Value) -> SdkResult<Data> {
        let request = request.into_data();
        let mut later = ABILITIES.into_iter();
        let missing = later.find(|(of, field, ability)| {
            *of == function
                && request.field(field).is_some()
                && !self.owner.iter().any(|can| can == ability)
        });
        // As the owner would answer it.
        if let Some((_, field, ability)) = missing {
            let wrong = Wrong::new(format!("the plugin cannot do {ability}")).within(field);
            return Ok(not_understood(&wrong).into_data());
        }
        (self.ask)(function, self.asked.sign(request))
    }

    /// Which pages there are.
    pub fn describe(&self) -> Result<Description, Fault> {
        plain(self.call("describe", ()))
    }

    /// What a page is made of, with everything in it this version does not know.
    pub fn page(&self, page: &str) -> Result<PageText, Fault> {
        let page = page.to_owned();
        plain(self.call("page", PageAsk { page }))
    }

    /// The values of a page or of one object.
    pub fn read(&self, read: Read) -> Result<Values, Fault> {
        plain(self.call("read", read))
    }

    /// All values, however many answers they take.
    pub fn read_all(&self, page: &str, object: Option<&str>) -> Result<Values, Fault> {
        let mut read = Read::new(page, object);
        let mut all = self.read(read.clone())?;
        while let Some(next) = all.next.take() {
            read.after = Some(next);
            let more = self.read(read.clone())?;
            // Whoever answers the same place for ever would keep us here.
            let is_new = more.next != read.after;
            all.values.extend(more.values);
            all.next = more.next.filter(|_| is_new);
        }
        Ok(all)
    }

    /// The objects of a page.
    pub fn list(&self, list: List) -> Result<Rows, Fault> {
        plain(self.call("list", list))
    }

    /// Proposals for a value.
    pub fn options(&self, options: Options) -> Result<Proposals, Fault> {
        plain(self.call("options", options))
    }

    /// Whether changes would work.
    pub fn check(&self, changes: Vec<Change>) -> Result<Checked, Fault> {
        Checked::read(self.call("check", Check { changes }))
    }

    /// Changes values and objects.
    pub fn apply(&self, apply: Apply) -> Result<Outcome<Vec<Changed>>, Fault> {
        Outcome::read(self.call("apply", apply))
    }

    /// What became of a request.
    pub fn order(&self, order: Order) -> Result<Progress, Fault> {
        plain(self.call("order", order))
    }

    /// Presses a button.
    pub fn press(&self, press: Press) -> Result<Outcome<Pressed>, Fault> {
        Outcome::read(self.call("do", press))
    }

    /// Hands over a part of a file, or asks what it would do.
    pub fn import(&self, import: Import) -> Result<Taken, Fault> {
        plain(self.call("import", import))
    }

    /// Fetches a part of a file.
    pub fn export(&self, export: Export) -> Result<Given, Fault> {
        plain(self.call("export", export))
    }

    /// Whether a change is one the page allows, as far as this version can tell, before it is
    /// passed on: `fields` are the [values of the page](PageText::values), `now` what the owner has
    /// said last. A value nobody here understands does not go out, and one of which a part was lost on
    /// the way does not either.
    pub fn verify(
        change: &Change,
        fields: &BTreeMap<String, Block>,
        now: &BTreeMap<String, Stamped>,
    ) -> Result<(), Wrong> {
        change.verify()?;
        let field = |path: &str| {
            let field = fields.get(path);
            let field = field.ok_or_else(|| Wrong::new("the page has no such value"))?;
            if field.shape().and_then(|shape| shape.usable()).is_none() {
                return Err(Wrong::new("this version does not know what it may be"));
            }
            if now.get(path).is_some_and(|now| !now.is_known()) {
                return Err(Wrong::new("its present value is not known"));
            }
            Ok(field)
        };
        let whole = |path: &str, value: &Data| {
            let block = field(path)?;
            block.check(value)?;
            let old = now.get(path);
            // A stored value is one of those the new one can be made from.
            let olds = old.map(|old| [old.value.as_ref(), old.stored.as_ref()]);
            let olds: Vec<_> = olds.into_iter().flatten().flatten().collect();
            let shape = block.shape().ok_or_else(|| Wrong::new("it has no shape"))?;
            if olds
                .iter()
                .any(|old| shape.check_kept(Some(old), value).is_ok())
            {
                return Ok(());
            }
            shape.check_kept(None, value)
        };
        let within = |path: &str, checked: Result<(), Wrong>| {
            checked.map_err(|wrong| wrong.within(&short(path)))
        };
        for (path, set) in change.set.iter().flatten() {
            within(path, whole(path, &set.value))?;
        }
        for (path, value) in change.make.iter().flatten() {
            within(path, whole(path, value))?;
        }
        for path in change.unset.iter().flatten().map(|(path, _)| path) {
            let optional = field(path).and_then(|field| {
                let what = "it is always there";
                field
                    .is_optional()
                    .then_some(())
                    .ok_or_else(|| Wrong::new(what))
            });
            within(path, optional)?;
        }
        for (path, _) in change.add.iter().chain(&change.take).flatten() {
            within(path, field(path).map(drop))?;
        }
        Ok(())
    }
}
