//! The orders other plugins have given.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use soulkit_api::{Event, Reason, Refused, Taken, Value};
use soulshale_plugin::{Ctx, Uuid};

use super::Tell;

/// How many orders of a plugin are remembered when they are over, and for how long.
const MOST_ENDED: usize = 1024;
const REMEMBERED_MS: u64 = 60 * 60 * 1000;

/// The orders of all plugins: which are open, and what has become of the others. `T` is what this
/// plugin needs to know of an open one, `E` what the event tells of its end.
///
/// - An id counts once for each plugin. The same one again does nothing.
/// - Each end is told exactly once, whatever happens, as the event given to [`new`](Self::new).
/// - The last 1,024 ends of a plugin are remembered for an hour, but not after a restart.
///
/// ```no_run
/// use std::sync::Arc;
///
/// use soulkit_api::{Event, Fault, Taken, record};
/// use soulkit_server::api::{Entered, Gate, Orders};
/// use soulkit_server::sdk::{Ctx, Uuid};
///
/// record! {
///     /// An animal is washed, or not.
///     pub struct Washed {
///         /// The id of the order.
///         id: Uuid,
///         /// The plugin that gave it.
///         plugin: String,
///         /// Whether it is clean.
///         is_clean: bool,
///     }
/// }
/// const DONE: Event<Washed> = Event::new("zoo:done", "An order is over.");
///
/// /// What the function for the order does. `animal` is all it takes to wash it.
/// fn wash(orders: &Orders<Arc<str>, Washed>, gate: &Gate, by: &str, id: Uuid, animal: Arc<str>)
/// -> Result<Taken<Washed>, Fault> {
///     let most = gate.most_open_orders();
///     if let Entered::Known(state) = orders.enter(by, id, most, animal)? {
///         return Ok(state.into());
///     }
///     // Begin with it. When it is over, on any thread:
///     let plugin = by.to_owned();
///     orders.end(by, id, Washed { id, plugin, is_clean: true });
///     Ok(Taken { end: None })
/// }
///
/// /// In `disable`, when all work has stopped.
/// fn stop(orders: &Orders<Arc<str>, Washed>, ctx: &Ctx<'_>) {
///     orders.finish(ctx, |open| Washed {
///         id: open.id,
///         plugin: open.by.to_string(),
///         is_clean: false,
///     });
/// }
/// ```
pub struct Orders<T, E: 'static> {
    tell: Tell<E>,
    started: Instant,
    list: Mutex<List<T, E>>,
}

impl<T, E> fmt::Debug for Orders<T, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Orders").field(&self.tell).finish()
    }
}

/// What is known of an order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State<T, E> {
    /// It waits or runs.
    Open(T),
    /// It is over.
    Ended(E),
}

/// What the function that takes the order answers.
impl<T, E> From<State<T, E>> for Taken<E> {
    fn from(state: State<T, E>) -> Self {
        let end = match state {
            State::Open(_) => None,
            State::Ended(end) => Some(end),
        };
        Self { end }
    }
}

/// What became of the wish to enter an order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entered<T, E> {
    /// It is new: begin with it.
    New,
    /// There is one with this id already, so do nothing.
    Known(State<T, E>),
}

/// An order that is not over.
#[derive(Clone, Debug)]
pub struct Open<T> {
    /// The plugin that gave it.
    pub by: Arc<str>,
    /// Its id.
    pub id: Uuid,
    /// What this plugin knows of it.
    pub work: T,
}

impl<T: Clone, E: Value + Clone + Send + 'static> Orders<T, E> {
    /// No orders yet. Their ends are told with this event.
    pub fn new(done: Event<E>) -> Self {
        Self {
            tell: Tell::new(done),
            started: Instant::now(),
            list: Mutex::default(),
        }
    }

    fn list(&self) -> (MutexGuard<'_, List<T, E>>, u64) {
        let now = self.started.elapsed().as_millis();
        let list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        (list, u64::try_from(now).unwrap_or(u64::MAX))
    }

    /// Takes an order of the plugin `by`, unless there is one with its id already, `most` are open,
    /// or this plugin stops.
    ///
    /// Look with [`state`](Self::state) before you check whether the order can be carried out at
    /// all. Otherwise a repeated call is refused although its order is known.
    pub fn enter(
        &self,
        by: &str,
        id: Uuid,
        most: usize,
        work: T,
    ) -> Result<Entered<T, E>, Refused> {
        let (mut list, now) = self.list();
        list.enter(by, id.to_u128(), (most, now), work)
    }

    /// What is known of an order; `None` if there was none with this id, or it ended long ago.
    pub fn state(&self, by: &str, id: Uuid) -> Option<State<T, E>> {
        let (mut list, now) = self.list();
        list.state(by, id.to_u128(), now)
    }

    /// An order is over: from now on that is its state, and the event follows. Answers `false`, and
    /// tells nothing, if it was over already.
    pub fn end(&self, by: &str, id: Uuid, ended: E) -> bool {
        let (mut list, now) = self.list();
        let is_new = list.end(by, id.to_u128(), now, ended.clone());
        drop(list);
        if is_new {
            self.tell.add(ended);
        }
        is_new
    }

    /// Takes no more orders and answers those that are open, so that their work can be stopped.
    pub fn stop(&self) -> Vec<Open<T>> {
        let (mut list, _) = self.list();
        list.is_stopping = true;
        list.open()
    }

    /// Ends what is still open as `ended` says, and tells all ends that have not been told. For
    /// `disable`, when no work goes on.
    pub fn finish(&self, ctx: &Ctx<'_>, ended: impl Fn(&Open<T>) -> E) {
        self.end_all(ended);
        self.tell.finish(ctx);
        // A server that sleeps stops the plugin and wakes the same one again.
        self.list().0.is_stopping = false;
    }

    fn end_all(&self, ended: impl Fn(&Open<T>) -> E) {
        for open in self.stop() {
            let end = ended(&open);
            self.end(&open.by, open.id, end);
        }
    }
}

/// The orders without a clock and without a server.
struct List<T, E> {
    plugins: HashMap<Arc<str>, Known<T, E>>,
    is_stopping: bool,
}

struct Known<T, E> {
    /// In the order they came.
    open: Vec<(u128, T)>,
    /// When they ended, the oldest first.
    ended: VecDeque<(u64, u128, E)>,
}

impl<T, E> Default for List<T, E> {
    fn default() -> Self {
        Self {
            plugins: HashMap::new(),
            is_stopping: false,
        }
    }
}

impl<T: Clone, E: Clone> List<T, E> {
    fn enter(
        &mut self,
        by: &str,
        id: u128,
        (most, now): (usize, u64),
        work: T,
    ) -> Result<Entered<T, E>, Refused> {
        if let Some(state) = self.state(by, id, now) {
            return Ok(Entered::Known(state));
        }
        if self.is_stopping {
            return Err(Refused::new(
                Reason::Stopping,
                "the plugin is about to stop",
            ));
        }
        let open = self.plugins.get(by).map_or(0, |known| known.open.len());
        if open >= most {
            let text = format!("{open} orders are open, at most {most} may be");
            let most = u64::try_from(most).unwrap_or(u64::MAX);
            return Err(Refused::new(Reason::Limit, text).with("limit", most));
        }
        if !self.plugins.contains_key(by) {
            let (open, ended) = (Vec::new(), VecDeque::new());
            self.plugins.insert(by.into(), Known { open, ended });
        }
        if let Some(known) = self.plugins.get_mut(by) {
            known.open.push((id, work));
        }
        Ok(Entered::New)
    }

    fn state(&mut self, by: &str, id: u128, now: u64) -> Option<State<T, E>> {
        let known = self.plugins.get_mut(by)?;
        known.forget(now);
        if let Some((_, work)) = known.open.iter().find(|(open, _)| *open == id) {
            return Some(State::Open(work.clone()));
        }
        let (.., ended) = known.ended.iter().find(|(_, ended, _)| *ended == id)?;
        Some(State::Ended(ended.clone()))
    }

    fn end(&mut self, by: &str, id: u128, now: u64, ended: E) -> bool {
        let Some(known) = self.plugins.get_mut(by) else {
            return false;
        };
        let Some(at) = known.open.iter().position(|(open, _)| *open == id) else {
            return false;
        };
        known.open.remove(at);
        known.ended.push_back((now, id, ended));
        known.forget(now);
        true
    }

    fn open(&self) -> Vec<Open<T>> {
        let all = self.plugins.iter();
        let all = all.flat_map(|(by, known)| known.open.iter().map(move |open| (by, open)));
        all.map(|(by, (id, work))| Open {
            by: Arc::clone(by),
            id: Uuid::from_u128(*id),
            work: work.clone(),
        })
        .collect()
    }
}

impl<T, E> Known<T, E> {
    fn forget(&mut self, now: u64) {
        let is_old = |&(at, ..): &(u64, u128, E)| now.saturating_sub(at) > REMEMBERED_MS;
        while self.ended.len() > MOST_ENDED || self.ended.front().is_some_and(is_old) {
            self.ended.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use super::*;

    type End = BTreeMap<String, u32>;
    const DONE: Event<End> = Event::new("zoo:done", "");

    fn over(number: u32) -> End {
        [("number".to_owned(), number)].into()
    }

    fn id(number: u128) -> Uuid {
        Uuid::from_u128(number)
    }

    #[test]
    fn the_same_id_twice_is_one_order() {
        let orders = Orders::new(DONE);
        let enter = |by: &str, number| orders.enter(by, id(number), 9, "work").unwrap();
        assert_eq!(enter("jobs", 1), Entered::New);
        assert_eq!(enter("jobs", 1), Entered::Known(State::Open("work")));
        // Another plugin may have made up the same one.
        assert_eq!(enter("shop", 1), Entered::New);
        assert!(orders.end("jobs", id(1), over(1)));
        assert!(!orders.end("jobs", id(1), over(2)) && !orders.end("jobs", id(3), over(3)));
        assert_eq!(enter("jobs", 1), Entered::Known(State::Ended(over(1))));
        assert_eq!(orders.state("shop", id(1)), Some(State::Open("work")));
        assert_eq!(orders.state("nobody", id(1)), None);
        assert_eq!(
            (orders.tell.next(), orders.tell.next()),
            (Some(over(1)), None)
        );
    }

    #[test]
    fn the_65th_open_order_is_refused() {
        let orders = Orders::new(DONE);
        for number in 0..64 {
            assert_eq!(orders.enter("jobs", id(number), 64, ()), Ok(Entered::New));
        }
        let full = orders.enter("jobs", id(64), 64, ()).unwrap_err();
        assert_eq!(
            (&full.reason, full.get("limit")),
            (&Reason::Limit, Some(64))
        );
        // A known one is no new one, and others have their own.
        assert!(orders.enter("jobs", id(5), 64, ()).is_ok());
        assert!(orders.enter("shop", id(64), 64, ()).is_ok());
        orders.end("jobs", id(5), over(0));
        assert_eq!(orders.enter("jobs", id(64), 64, ()), Ok(Entered::New));
    }

    #[test]
    fn an_end_is_told_once_whenever_the_plugin_stops() {
        // Two orders, one of which ends by itself, and the plugin stops before each step.
        for stops_at in 0..=5 {
            let orders = Orders::new(DONE);
            let (told, entered) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
            let enter = |number: u32| {
                let new = orders.enter("jobs", id(number.into()), 9, ());
                entered.borrow_mut().extend(new.ok().map(|_| over(number)));
            };
            let steps: [&dyn Fn(); 5] = [
                &|| enter(1),
                &|| enter(2),
                &|| _ = orders.end("jobs", id(1), over(1)),
                &|| told.borrow_mut().extend(orders.tell.next()),
                &|| _ = orders.end("jobs", id(1), over(1)),
            ];
            for (at, step) in steps.into_iter().enumerate() {
                if at == stops_at {
                    orders.stop();
                }
                step();
            }
            // The work that was stopped ends at the same time as the plugin.
            orders.end("jobs", id(2), over(2));
            orders.end_all(|open| over(u32::try_from(open.id.to_u128()).unwrap()));
            orders.end("jobs", id(2), over(2));
            let mut told = told.into_inner();
            told.extend(std::iter::from_fn(|| orders.tell.next()));
            told.sort_unstable();
            assert_eq!(told, entered.into_inner(), "stopped before step {stops_at}");
            let late = orders.enter("jobs", id(9), 9, ()).unwrap_err();
            assert_eq!(late.reason, Reason::Stopping);
        }
    }

    #[test]
    fn ends_are_forgotten_after_an_hour_or_a_thousand_others() {
        let mut list = List::default();
        let mut end = |number: u128, now| {
            list.enter("jobs", number, (9, now), ()).unwrap();
            list.end("jobs", number, now, number);
            (list.state("jobs", 0, now), list.plugins["jobs"].ended.len())
        };
        assert_eq!(end(0, 0), (Some(State::Ended(0)), 1));
        assert_eq!(end(1, REMEMBERED_MS), (Some(State::Ended(0)), 2));
        assert_eq!(end(2, REMEMBERED_MS + 1), (None, 2));
        for number in 3..3000 {
            assert!(end(number, REMEMBERED_MS + 1).1 <= MOST_ENDED);
        }
    }
}
