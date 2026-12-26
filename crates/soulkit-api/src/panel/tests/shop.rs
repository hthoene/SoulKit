//! An owner written by hand, as a plugin without `soulkit-server` would be: a counter for the
//! versions, everything under one lock. It can have mistakes on purpose.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use soulshale_plugin::calls::Data;

use crate::panel::{
    Apply, Asked, At, Block, CHOSEN, Change, Changed, Check, Checked, Choice, Column, Description,
    Each, End, JUMP, List, Mark, Noun, Options, Order, Outcome, Owner, PageAsk, PageInfo, PageText,
    Press, Pressed, Progress, Proposals, Read, Row, Rows, Sequence, Shape, Size, Stamped, UNSAVED,
    Values, When, Would, not_understood,
};
use crate::{Reason, Refused, Unknown, Value, Version};

/// A mistake an author could make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flaw {
    None,
    IgnoresVersions,
    NamesNoPlace,
    HalfDone,
    DoesItTwice,
    SaysSaved,
    ShowsSecret,
    SecretBefore,
    TellsSecretIsRight,
    PassesOverUnknown,
    RefusesHints,
    LosesRows,
    ChangesLocked,
    CheckDoesIt,
    MakesOver,
    ErrorsForUnknownPage,
    ForgetsOrders,
    ValuesFirst,
    ListsAnyhow,
    FeedsUnseen,
    NamesNoObject,
    KeepsTyped,
    PassesOverTyped,
    StopsWhatIsOver,
}

pub const FLAWS: [Flaw; 23] = [
    Flaw::IgnoresVersions,
    Flaw::NamesNoPlace,
    Flaw::HalfDone,
    Flaw::DoesItTwice,
    Flaw::SaysSaved,
    Flaw::ShowsSecret,
    Flaw::SecretBefore,
    Flaw::TellsSecretIsRight,
    Flaw::PassesOverUnknown,
    Flaw::RefusesHints,
    Flaw::LosesRows,
    Flaw::ChangesLocked,
    Flaw::CheckDoesIt,
    Flaw::MakesOver,
    Flaw::ErrorsForUnknownPage,
    Flaw::ForgetsOrders,
    Flaw::ValuesFirst,
    Flaw::ListsAnyhow,
    Flaw::FeedsUnseen,
    Flaw::NamesNoObject,
    Flaw::KeepsTyped,
    Flaw::PassesOverTyped,
    Flaw::StopsWhatIsOver,
];

type Held = BTreeMap<String, (Data, u64)>;

#[derive(Clone, Default)]
struct State {
    /// By page and object; the object of a page without some is empty.
    places: BTreeMap<(String, String), Held>,
    count: u64,
}

#[derive(Default)]
struct Inner {
    state: State,
    /// What each request was answered.
    answers: BTreeMap<String, Data>,
    is_full: bool,
    is_unsaved: bool,
}

pub struct Shop {
    flaw: Flaw,
    inner: Mutex<Inner>,
}

const PASSWORD: &str = "door.password";
/// Is made of the price.
const TWICE: &str = "twice";

impl Shop {
    pub fn new(flaw: Flaw) -> Self {
        let shop = Self {
            flaw,
            inner: Mutex::default(),
        };
        let mut inner = shop.inner();
        let mut put = |page: &str, object: &str, values: Vec<(&str, Data)>| {
            inner.state.count += 1;
            let count = inner.state.count;
            let values = values.into_iter();
            let values = values
                .map(|(path, value)| (path.to_owned(), (value, count)))
                .collect();
            let place = (page.to_owned(), object.to_owned());
            inner.state.places.insert(place, values);
        };
        put(
            "shop",
            "",
            vec![
                ("open", true.into()),
                ("price", 10.into()),
                (TWICE, 20.into()),
                ("id", "shop-1".into()),
                (PASSWORD, "sesame-sesame-sesame".into()),
            ],
        );
        for (name, kind, weight) in [
            ("leo", "lion", 190),
            ("max", "ape", 60),
            ("tom", "lion", 200),
        ] {
            put(
                "animals",
                name,
                vec![("kind", kind.into()), ("weight", weight.into())],
            );
        }
        drop(inner);
        shop
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn fill_disk(&self, is_full: bool) {
        self.inner().is_full = is_full;
    }

    pub fn save(&self) {
        let mut inner = self.inner();
        inner.is_unsaved &= inner.is_full;
    }

    /// Somebody changes the price without a word.
    pub fn edit_price(&self) {
        let mut inner = self.inner();
        inner.state.count += 1;
        let count = inner.state.count;
        let place = ("shop".to_owned(), String::new());
        if let Some(shop) = inner.state.places.get_mut(&place) {
            shop.insert("price".to_owned(), (33.into(), count));
        }
    }

    pub fn description() -> Description {
        let mut animals = PageInfo::objects("animals", "Animals");
        animals.verbs = ["change", "make", "remove"].map(Into::into).into();
        animals.mark = Mark::Careful;
        let mut description = Description::new(vec![PageInfo::new("shop", "Shop"), animals]);
        description.can = [JUMP, CHOSEN, UNSAVED].map(str::to_owned).into();
        description
    }

    pub fn page(name: &str) -> Option<PageText> {
        let animals = ["lion", "ape"].map(|kind| Choice::new(kind).title(kind.to_uppercase()));
        let kind = Shape::word(animals);
        let weight = Shape::whole(1, 9000);
        Some(match name {
            "shop" => PageText::new(vec![
                Block::field("open", "Open", Shape::yes_no()).mark(Mark::Normal),
                Block::field("price", "Price", Shape::whole(1, 100))
                    .mark(Mark::Normal)
                    .default(10)
                    .sized(Size::Short)
                    .when(When::is("open", [true])),
                Block::field(TWICE, "Two of them", Shape::whole(2, 200))
                    .mark(Mark::Locked)
                    .made_of(["price"]),
                Block::field("id", "Id", Shape::text(1, None)).mark(Mark::Locked),
                Block::section(
                    "door",
                    "Door",
                    [Block::field(PASSWORD, "Password", Shape::text(8, Some(64))).secret()],
                ),
                Block::button("ring", "Ring the bell").mark(Mark::Normal),
            ]),
            "animals" => {
                let mut first = Column::new("kind", "Kind", kind.clone());
                let mut second = Column::new("weight", "Weight", weight.clone());
                (first.sort, second.sort, second.unit) = (true, true, Some("kg".to_owned()));
                let table = Block::table("all", [first, second]).filters(["kind"]);
                let table = table.order(Sequence::by("weight").within("kind"));
                let table = table.noun(Noun::new("animal", "animals"), "No animals yet.");
                let feed = Block::button("feed", "Feed").mark(Mark::Normal);
                let mut page = PageText::new(vec![table.for_chosen([feed])]);
                page.object = Some(vec![
                    Block::field("kind", "Kind", kind)
                        .mark(Mark::Normal)
                        .options(),
                    Block::field("weight", "Weight", weight)
                        .mark(Mark::Normal)
                        .unit("kg"),
                ]);
                page
            }
            _ => return None,
        })
    }

    fn stamped(&self, path: &str, held: &(Data, u64)) -> Stamped {
        let (value, count) = held;
        let version = version(*count);
        if path == PASSWORD && self.flaw != Flaw::ShowsSecret {
            Stamped::secret(true, version)
        } else {
            Stamped::new(value.clone(), version)
        }
    }

    fn values(
        &self,
        held: &Held,
        paths: Option<&[String]>,
    ) -> Result<BTreeMap<String, Stamped>, Refused> {
        let one = |path: &String| {
            let held = held.get(path).ok_or_else(|| Refused::not_found(path))?;
            Ok((path.clone(), self.stamped(path, held)))
        };
        match paths {
            Some(paths) => paths.iter().map(one).collect(),
            None => held.keys().map(one).collect(),
        }
    }

    fn read<Q: Value>(&self, request: &Data) -> Result<Q, Refused> {
        match self.flaw {
            Flaw::PassesOverUnknown => {
                Q::read(request, Unknown::Skipped).map_err(|wrong| not_understood(&wrong))
            }
            Flaw::RefusesHints if request.field("_later").is_some() => {
                Err(Refused::new(Reason::NotUnderstood, "what is _later?"))
            }
            _ => Asked::read(request).map(|(_, request)| request),
        }
    }

    fn answered(&self, function: &str, request: &Data) -> Result<Data, Refused> {
        Ok(match function {
            "describe" => Self::description().into_data(),
            "page" => {
                let PageAsk { page } = self.read(request)?;
                let text = Self::page(&page);
                text.ok_or_else(|| Refused::not_found("page"))?.into_data()
            }
            "read" => {
                let read: Read = self.read(request)?;
                let mut inner = self.inner();
                let place = place(&read.page, read.object.as_deref());
                let held = inner.state.places.get(&place);
                let held = held.ok_or_else(|| Refused::not_found("page or object"))?;
                let mut values = Values::new(self.values(held, read.paths.as_deref())?);
                values.version = read.object.is_some().then(|| whole(held));
                let price = match read.with {
                    Some(with) => self.typed(&read.page, &with)?,
                    None => None,
                };
                let price = price.or_else(|| held.get("price")?.0.to().ok());
                if let (Some(twice), Some(price)) = (values.values.get_mut(TWICE), price) {
                    *twice = Stamped::new(2 * price, version(price.unsigned_abs()));
                    if self.flaw == Flaw::KeepsTyped
                        && let Some(held) = inner.state.places.get_mut(&place)
                    {
                        held.insert("price".to_owned(), (price.into(), 99));
                    }
                }
                values.into_data()
            }
            "list" => self.list(self.read(request)?)?.into_data(),
            "options" => {
                let options: Options = self.read(request)?;
                let count = options.count.map_or(50, |count| count as usize);
                let words = ["lion", "ape"].into_iter().map(Choice::new).take(count);
                Proposals::new(words.collect()).into_data()
            }
            "check" => {
                let Check { changes } = self.read(request)?;
                let mut inner = self.inner();
                let (state, _) = self.changed(&mut inner.state, &changes)?;
                if self.flaw == Flaw::CheckDoesIt {
                    inner.state = state;
                }
                let would = changes
                    .into_iter()
                    .map(|one| Would::new(one.page, one.object));
                Checked::Fine(would.collect()).into_data()
            }
            "apply" => self.apply(self.read(request)?)?,
            "order" => self.order(&self.read(request)?)?.into_data(),
            "do" => {
                let press: Press = self.read(request)?;
                if (&*press.page, &*press.button) == ("animals", "feed") {
                    return self.feed(press);
                }
                if (&*press.page, &*press.button) != ("shop", "ring") {
                    return Err(Refused::not_found("button"));
                }
                Outcome::done(Pressed::text("Ding dong."), true).into_data()
            }
            _ => return Err(Refused::not_found("function")),
        })
    }

    /// The price somebody has typed, if they have typed one.
    fn typed(&self, page: &str, with: &BTreeMap<String, Data>) -> Result<Option<i64>, Refused> {
        let fields = Self::page(page).map(|page| page.values());
        for (path, value) in with {
            let field = fields.as_ref().and_then(|fields| fields.get(path));
            let field = field.filter(|field| !field.is_secret());
            let wrong = match field {
                Some(field) => field.check(value).err().map(|wrong| wrong.to_string()),
                None => Some("no such value".to_owned()),
            };
            if let Some(text) = wrong.filter(|_| self.flaw != Flaw::PassesOverTyped) {
                return Err(Refused::new(Reason::Invalid, text));
            }
        }
        Ok(with.get("price").and_then(|price| price.to().ok()))
    }

    /// Feeds the chosen ones, each for itself.
    fn feed(&self, press: Press) -> Result<Data, Refused> {
        let chosen = press.objects.unwrap_or_default();
        let mut names: Vec<_> = chosen.iter().map(|one| &one.object).collect();
        names.sort_unstable();
        names.dedup();
        if names.is_empty() || names.len() != chosen.len() {
            return Err(Refused::new(Reason::Invalid, "which ones, each once?"));
        }
        let mut inner = self.inner();
        if let Some(answer) = inner.answers.get(&press.id) {
            return Ok(answer.clone());
        }
        inner.state.count += 1;
        let count = inner.state.count;
        let mut all = Vec::new();
        for one in chosen {
            let place = place("animals", Some(&one.object));
            let Some(held) = inner.state.places.get_mut(&place) else {
                all.push(Each::refused(one.object, Refused::not_found("animal")));
                continue;
            };
            if whole(held) != one.version && self.flaw != Flaw::FeedsUnseen {
                let why = Refused::new(Reason::Conflict, "it is another one by now");
                all.push(Each::refused(one.object, why));
                continue;
            }
            let weight = held.get("weight").and_then(|(weight, _)| weight.to().ok());
            held.insert(
                "weight".to_owned(),
                ((weight.unwrap_or(0) + 1).into(), count),
            );
            let mut done = Each::done(one.object);
            done.version = Some(whole(held));
            all.push(done);
        }
        let mut done = Pressed::text("They have eaten.");
        done.objects = (self.flaw != Flaw::NamesNoObject).then_some(all);
        let answer = Outcome::done(done, true).into_data();
        inner.answers.insert(press.id, answer.clone());
        Ok(answer)
    }

    fn list(&self, list: List) -> Result<Rows, Refused> {
        if list.page != "animals" {
            return Err(Refused::not_found("page with objects"));
        }
        let inner = self.inner();
        let known = |path: &str| {
            let is_known = ["kind", "weight"].contains(&path);
            is_known
                .then_some(())
                .ok_or_else(|| Refused::not_found(path))
        };
        let mut all: Vec<_> = inner
            .state
            .places
            .iter()
            .filter(|((page, _), _)| *page == list.page)
            .collect();
        for one in &list.r#where {
            known(&one.path)?;
            if one.from.is_some() || one.to.is_some() {
                return Err(Refused::new(Reason::NotUnderstood, "only `is`"));
            }
            let is = one.is.clone().unwrap_or_default();
            all.retain(|(_, held)| {
                held.get(&one.path)
                    .is_some_and(|(value, _)| is.contains(value))
            });
        }
        let mut sort: Vec<_> = list.sort.iter().map(|by| (&*by.path, by.down)).collect();
        if sort.is_empty() && self.flaw != Flaw::ListsAnyhow {
            sort = vec![("kind", false), ("weight", false)];
        }
        // The last one first: what is equal there keeps its place.
        for (path, is_down) in sort.into_iter().rev() {
            known(path)?;
            let key = |held: &Held| {
                held.get(path)
                    .map(|(value, _)| (value.to::<i64>().ok(), value.to::<String>().ok()))
            };
            all.sort_by(|(_, one), (_, other)| {
                let order = key(one).cmp(&key(other));
                if is_down { order.reverse() } else { order }
            });
        }
        let after = list.after.and_then(|after| after.parse().ok()).unwrap_or(0);
        let start = after + list.skip.map_or(0, |skip| skip as usize);
        let count = list.count.map_or(2, |count| count as usize).clamp(1, 100);
        let end = start + count;
        let rows = all.iter().skip(start).take(count).map(|((_, name), held)| {
            let mut row = Row::new(name, self.values(held, list.paths.as_deref())?);
            row.version = Some(whole(held));
            Ok(row)
        });
        let mut rows = Rows::new(rows.collect::<Result<_, Refused>>()?);
        rows.total = u64::try_from(all.len()).ok();
        let step = usize::from(self.flaw == Flaw::LosesRows);
        rows.next = (end + step < all.len()).then(|| (end + step).to_string());
        Ok(rows)
    }

    /// The state after the changes, and what they have done.
    fn changed(
        &self,
        now: &mut State,
        changes: &[Change],
    ) -> Result<(State, Vec<Changed>), Refused> {
        let mut state = now.clone();
        let mut done = Vec::new();
        for (index, change) in changes.iter().enumerate() {
            let one = self.one(&mut state, index, change)?;
            done.push(one);
            if self.flaw == Flaw::HalfDone {
                *now = state.clone();
            }
        }
        Ok((state, done))
    }

    fn one(&self, state: &mut State, index: usize, change: &Change) -> Result<Changed, Refused> {
        change.verify().map_err(|wrong| not_understood(&wrong))?;
        let page = Self::page(&change.page).ok_or_else(|| Refused::not_found("page"))?;
        let fields = page.values();
        let place = place(&change.page, change.object.as_deref());
        let is_shop = change.page == "shop";
        if is_shop && (change.make.is_some() || change.remove.is_some()) {
            return Err(Refused::new(Reason::Invalid, "there is one shop"));
        }
        state.count += 1;
        let count = state.count;
        let at = |path: &str| At::new(index).path(path);
        let refused = |reason: Reason, text: &str, at: At| {
            let refused = Refused::new(reason, text);
            if self.flaw == Flaw::NamesNoPlace {
                refused
            } else {
                refused.at_places(vec![at])
            }
        };
        let check = |path: &str, value: &Data| {
            let block = fields.get(path);
            let block =
                block.ok_or_else(|| refused(Reason::NotFound, "no such value", at(path)))?;
            if block.power() == Mark::Locked && self.flaw != Flaw::ChangesLocked {
                return Err(refused(Reason::Invalid, "only in the file", at(path)));
            }
            let wrong = |wrong: crate::Wrong| {
                let text = wrong.to_string();
                refused(Reason::Invalid, "a value is wrong", at(path).text(text))
            };
            block.check(value).map_err(wrong)
        };
        let mut done = Changed::new(&*change.page, change.object.clone());
        if let Some(values) = &change.make {
            if state.places.contains_key(&place) && self.flaw != Flaw::MakesOver {
                return Err(Refused::new(Reason::Exists, "the name is taken"));
            }
            for (path, value) in values {
                check(path, value)?;
            }
            let held: Held = values
                .iter()
                .map(|(path, value)| (path.clone(), (value.clone(), count)))
                .collect();
            done.values = self.values(&held, None)?;
            done.version = Some(whole(&held));
            state.places.insert(place, held);
            return Ok(done);
        }
        let held = state.places.get_mut(&place);
        let held = held.ok_or_else(|| Refused::not_found("page or object"))?;
        if let Some(seen) = &change.remove {
            let now = whole(held);
            if *seen != now {
                let at = At::new(index).now(None, now);
                return Err(refused(Reason::Conflict, "it is another one by now", at));
            }
            state.places.remove(&place);
            done.version = Some(Version::none());
            return Ok(done);
        }
        for (path, set) in change.set.iter().flatten() {
            if !fields.contains_key(path) {
                return Err(refused(Reason::NotFound, "no such value", at(path)));
            }
            let (old, seen) = held.get(path).cloned().unwrap_or((Data::Null, 0));
            let is_right = self.flaw == Flaw::TellsSecretIsRight && old == set.value;
            if set.version != version(seen) && self.flaw != Flaw::IgnoresVersions && !is_right {
                if self.flaw == Flaw::ValuesFirst {
                    check(path, &set.value)?;
                }
                let is_secret = path == PASSWORD;
                let at = at(path).now((!is_secret).then_some(old), version(seen));
                return Err(refused(Reason::Conflict, "it is another one by now", at));
            }
            check(path, &set.value)?;
            if path != PASSWORD || self.flaw == Flaw::SecretBefore {
                done.before.insert(path.clone(), old);
            }
            held.insert(path.clone(), (set.value.clone(), count));
            done.values.insert(
                path.clone(),
                self.stamped(path, &(set.value.clone(), count)),
            );
        }
        if change.unset.is_some() || change.add.is_some() || change.take.is_some() {
            return Err(Refused::new(Reason::Invalid, "every value is always there"));
        }
        done.version = Some(whole(held));
        Ok(done)
    }

    fn apply(&self, apply: Apply) -> Result<Data, Refused> {
        let mut inner = self.inner();
        if let Some(answer) = inner
            .answers
            .get(&apply.id)
            .filter(|_| self.flaw != Flaw::DoesItTwice)
        {
            return Ok(answer.clone());
        }
        let (state, done) = self.changed(&mut inner.state, &apply.changes)?;
        inner.state = state;
        inner.is_unsaved = inner.is_full;
        let saved = !inner.is_full || self.flaw == Flaw::SaysSaved;
        let answer = Outcome::done(done, saved).into_data();
        inner.answers.insert(apply.id, answer.clone());
        Ok(answer)
    }

    fn order(&self, order: &Order) -> Result<Progress, Refused> {
        let inner = self.inner();
        let answer = inner
            .answers
            .get(&order.id)
            .filter(|_| self.flaw != Flaw::ForgetsOrders);
        let answer = answer.ok_or_else(|| Refused::not_found("order"))?;
        Ok(if inner.is_unsaved {
            Progress::going_on()
                .text("the disk is full")
                .can_stop(false)
        } else {
            let over = Progress::over(End::Done, Some(answer.clone()));
            if self.flaw == Flaw::StopsWhatIsOver {
                over.can_stop(true)
            } else {
                over
            }
        })
    }
}

fn place(page: &str, object: Option<&str>) -> (String, String) {
    (page.to_owned(), object.unwrap_or_default().to_owned())
}

fn version(count: u64) -> Version {
    match count {
        0 => Version::none(),
        count => count
            .to_string()
            .parse()
            .unwrap_or_else(|_| Version::none()),
    }
}

fn whole(held: &Held) -> Version {
    version(held.values().map(|(_, count)| *count).max().unwrap_or(0))
}

impl Owner for Shop {
    fn answer(&self, function: &str, request: &Data) -> Data {
        let answered = self.answered(function, request);
        answered.unwrap_or_else(|refused| match self.flaw {
            Flaw::ErrorsForUnknownPage if refused.reason == Reason::NotFound => Data::Null,
            _ => refused.into_data(),
        })
    }
}
