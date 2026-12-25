//! Orders: what a plugin asks another one to do, and that takes longer than a call.

use std::collections::BTreeMap;
use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::sync::{Mutex, MutexGuard, PoisonError};

use soulshale_plugin::calls::Data;
use soulshale_plugin::{
    Ctx, Error, ErrorCode, Load, Mode, Result as SdkResult, Uuid, error, event,
};

use crate::api::Api;
use crate::events::Event;
use crate::function::Function;
use crate::record::Reader;
use crate::refused::Fault;
use crate::value::{Field, Fields, Form, Unknown, Value, Wrong};

/// A new id for an order: a random UUID.
pub fn new_id() -> Uuid {
    // Each state has keys of its own, which come from the system's source of random numbers.
    let half = || RandomState::new().build_hasher().finish();
    let random = u128::from(half()) << 64 | u128::from(half());
    // Version 4 and the usual variant.
    let marks = (0xf_u128 << 76) | (0b11 << 62);
    Uuid::from_u128(random & !marks | (4 << 76) | (0b10 << 62))
}

/// What has become of an order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome<E> {
    /// It is over, and this is what the other plugin says of it.
    Ended(E),
    /// The other plugin was switched off or loaded anew before it told the end. Whether something
    /// has happened it may know by the id, if it comes back.
    Lost,
}

/// What a function that takes an order answers: whether the order is over already, as it is if the
/// same one was given before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken<E> {
    /// The end, as the event tells it. `None`: it waits or runs, and the event will come.
    pub end: Option<E>,
}

impl<E: Value> Fields for Taken<E> {}

impl<E: Value> Value for Taken<E> {
    fn form() -> Form {
        let mut form = Form::new("fields");
        form.fields.0.push('.');
        form.fields.1.push(Field {
            name: END,
            about: ABOUT_END,
            form: E::form(),
            missing: Some(String::new()),
        });
        form
    }

    fn schema() -> Data {
        crate::record::object([(END, ABOUT_END, E::schema(), Some(Data::Null))])
    }

    fn into_data(self) -> Data {
        let end = self.end.map(|end| (END.to_owned(), end.into_data()));
        Data::Fields(end.into_iter().collect())
    }

    fn read(data: &Data, unknown: Unknown) -> Result<Self, Wrong> {
        let end = Reader::new(data, &[END], unknown)?.take(END)?;
        Ok(Self { end })
    }

    fn size(&self) -> usize {
        10 + self.end.as_ref().map_or(0, Value::size)
    }
}

const END: &str = "end";
const ABOUT_END: &str = "How the order has ended, as the event says it. Missing: not yet.";

type End<E> = Box<dyn FnOnce(&Ctx<'_>, Outcome<E>) -> SdkResult<()> + Send>;

/// The orders this plugin has given another one, each with what shall happen at its end.
///
/// ```no_run
/// use soulkit_api::{Api, Event, Function, Orders, Outcome, Taken, orders::new_id, record};
/// use soulshale_plugin::prelude::*;
///
/// record! {
///     /// An animal to be washed.
///     pub struct Wash {
///         /// The id of the order.
///         id: Uuid,
///         /// Its name.
///         animal: String,
///     }
/// }
/// record! {
///     /// An animal is washed.
///     pub struct Washed {
///         /// The id of the order.
///         id: Uuid,
///     }
/// }
///
/// static ZOO: Api = Api::new("zoo", (1, 0));
/// const WASH: Function<Wash, Taken<Washed>> = Function::change("animal.wash", "Washes an animal.");
/// static ORDERS: Orders<Washed> =
///     Orders::new(&ZOO, Event::new("zoo:done", "An order is over."), |washed| washed.id);
///
/// // In `load`: ORDERS.listen(load)?;
/// fn wash_lion(ctx: &Ctx<'_>) -> Result<()> {
///     let id = new_id();
///     let lion = Wash { id, animal: "lion".to_owned() };
///     ORDERS.start(ctx, &WASH, id, lion, |_, outcome| {
///         if let Outcome::Ended(_) = outcome {
///             soulshale_plugin::info!("the lion is clean");
///         }
///         Ok(())
///     })?;
///     Ok(())
/// }
/// ```
pub struct Orders<E: 'static> {
    api: &'static Api,
    done: Event<E>,
    id: fn(&E) -> Uuid,
    open: Mutex<Waiting<End<E>>>,
}

impl<E> fmt::Debug for Orders<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Orders").field(&self.done).finish()
    }
}

impl<E: Value + Clone + 'static> Orders<E> {
    /// Orders to the plugin with this interface, which tells their ends with the event `done`; `id`
    /// is the order's id in it.
    pub const fn new(api: &'static Api, done: Event<E>, id: fn(&E) -> Uuid) -> Self {
        Self {
            api,
            done,
            id,
            open: Mutex::new(Waiting(BTreeMap::new())),
        }
    }

    fn open(&self) -> MutexGuard<'_, Waiting<End<E>>> {
        // Nothing in here can panic half done.
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hears the ends. Once, in `load`.
    pub fn listen<P: Send + 'static, M: Mode<P>>(
        &'static self,
        load: &mut Load<P, M>,
    ) -> SdkResult<()> {
        self.done.listen(load, |_, ctx, ended| {
            let end = self.open().take((self.id)(ended));
            let ended = |end: End<E>| end(ctx, Outcome::Ended((**ended).clone()));
            end.map_or(Ok(()), ended)
        })?;
        load.on::<event::PluginApiRemoved>()
            .handle(|_, ctx, gone| {
                if gone.name() == self.api.name() && gone.major() == self.api.version().0 {
                    let lost = self.open().take_all();
                    for end in lost {
                        if let Err(problem) = end(ctx, Outcome::Lost) {
                            error!("the end of an order: {problem}");
                        }
                    }
                }
                Ok(())
            })?;
        Ok(())
    }

    /// Gives an order by calling a function whose request holds `id`, a [new one](new_id). `end`
    /// runs exactly once, on whatever thread tells the end, which can be before this returns.
    ///
    /// After an error here it does not run any more. If the error [is
    /// unclear](Fault::is_unclear), the other plugin may have taken the order all the same. Give it
    /// again with the same id: it is not carried out twice, and if it is over by then, `end` runs at
    /// once.
    ///
    /// If this plugin itself stops first, `end` is dropped, and the order goes on all the same.
    pub fn start<Q: Value>(
        &self,
        ctx: &Ctx<'_>,
        function: &Function<Q, Taken<E>>,
        id: Uuid,
        request: Q,
        end: impl FnOnce(&Ctx<'_>, Outcome<E>) -> SdkResult<()> + Send + 'static,
    ) -> Result<(), Fault> {
        // Before the call, since the end can come first.
        if !self.open().put(id, Box::new(end)) {
            let what = "an order with this id is waiting for its end already";
            return Err(Error::new(ErrorCode::InvalidArgument, what).into());
        }
        let answer = self.api.call(ctx, function, request);
        if let Ok(Taken { end: None }) = answer {
            return Ok(());
        }
        // Without the lock from here on, since it may do and hold anything. Whatever the event tells
        // later finds nothing any more.
        let end = self.open().take(id);
        match (answer?.end, end) {
            (Some(ended), Some(end)) => Ok(end(ctx, Outcome::Ended(ended))?),
            _ => Ok(()),
        }
    }
}

/// What waits for the end of an order, by its id.
struct Waiting<F>(BTreeMap<u128, F>);

impl<F> Waiting<F> {
    /// Answers whether the id was free.
    fn put(&mut self, id: Uuid, end: F) -> bool {
        let id = id.to_u128();
        let is_free = !self.0.contains_key(&id);
        if is_free {
            self.0.insert(id, end);
        }
        is_free
    }

    fn take(&mut self, id: Uuid) -> Option<F> {
        self.0.remove(&id.to_u128())
    }

    fn take_all(&mut self) -> Vec<F> {
        std::mem::take(&mut self.0).into_values().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_end_is_told_exactly_once() {
        let mut waiting = Waiting(BTreeMap::new());
        let ids = [new_id(), new_id(), new_id()];
        for (number, id) in ids.into_iter().enumerate() {
            assert!(waiting.put(id, number));
        }
        // The same id again does not push the first one out.
        assert!(!waiting.put(ids[1], 9));
        // The end comes before the call has returned: the caller finds nothing left to take back.
        assert_eq!(waiting.take(ids[1]), Some(1));
        assert_eq!(waiting.take(ids[1]), None);
        // The other plugin goes, and tells an end behind that.
        let mut lost = waiting.take_all();
        lost.sort_unstable();
        assert_eq!(lost, [0, 2]);
        assert_eq!(waiting.take(ids[0]), None);
        assert_eq!(waiting.take_all().len(), 0);
    }

    #[test]
    fn ids_are_random_uuids() {
        let ids: std::collections::BTreeSet<_> = (0..1000).map(|_| new_id().to_u128()).collect();
        assert_eq!(ids.len(), 1000);
        for id in ids {
            let text = soulkit::uuid::write(id);
            assert_eq!(text.as_bytes()[14], b'4', "{text}");
            assert!(b"89ab".contains(&text.as_bytes()[19]), "{text}");
        }
    }
}
