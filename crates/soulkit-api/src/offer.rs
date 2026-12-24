//! Offering functions to other plugins.

use std::fmt;
use std::sync::Arc;

use soulshale_plugin::calls::{ApiHandle, ApiOffer, Call, Data};
use soulshale_plugin::{Concurrent, Ctx, Load, Mode, Owner, Result as SdkResult, Serialized};

use crate::function::{Access, Function};
use crate::refused::{Fault, Refused};
use crate::value::{Unknown, Value};

/// How the server calls the plugin: both kinds there are. Only a [`Concurrent`] plugin can be asked
/// while it is in the middle of a call of its own.
pub trait Threading<P: 'static>: Mode<P> {
    /// Lets the function added last run within a call the plugin itself is making.
    #[doc(hidden)]
    fn nested(offer: ApiOffer<'_, P, Self>) -> ApiOffer<'_, P, Self>;
}

impl<P: Send + 'static> Threading<P> for Serialized {
    fn nested(offer: ApiOffer<'_, P, Self>) -> ApiOffer<'_, P, Self> {
        offer
    }
}

impl<P: Send + Sync + 'static> Threading<P> for Concurrent {
    fn nested(offer: ApiOffer<'_, P, Self>) -> ApiOffer<'_, P, Self> {
        offer.nested()
    }
}

/// What a [`Watch`] sees of a call.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Called<'a> {
    /// The id of the plugin that calls.
    pub by: &'a str,
    /// The function.
    pub function: &'static str,
    /// Who may call it.
    pub access: Access,
    /// The request.
    pub request: &'a Data,
}

/// Stands before and behind the functions of a plugin.
pub trait Watch: Send + Sync + 'static {
    /// A plugin calls. Whoever refuses here keeps the function from running.
    fn before(&self, _call: &Called<'_>) -> Result<(), Refused> {
        Ok(())
    }

    /// The function has answered.
    fn after(&self, _call: &Called<'_>) {}
}

/// Everybody may call, and nobody hears of it.
impl Watch for () {}

/// Functions a plugin is about to offer, each with what it does. In `load`.
///
/// ```no_run
/// use soulkit_api::{Function, Offer, Refused, record};
/// use soulshale_plugin::prelude::*;
///
/// record! {
///     /// Which animal is meant.
///     pub struct Animal {
///         /// Its name.
///         name: String,
///     }
/// }
/// record! {
///     /// How hungry it is.
///     pub struct Hunger {
///         /// From 0 to 10.
///         hunger: u32,
///     }
/// }
///
/// const HUNGER: Function<Animal, Hunger> = Function::open("animal.hunger", "How hungry it is.");
///
/// struct Zoo;
///
/// impl Plugin for Zoo {
///     fn load(load: &mut Load<Self>) -> Result<Self> {
///         Offer::new(load, "zoo", (1, 0))
///             .function(&HUNGER, |_, _, _, animal| match animal.name.as_str() {
///                 "lion" => Ok(Hunger { hunger: 9 }),
///                 name => Err(Refused::not_found(&format!("animal {name}")).into()),
///             })
///             .register()?;
///         Ok(Self)
///     }
/// }
/// # fn main() {}
/// ```
#[must_use = "functions are offered only once `register` is called"]
pub struct Offer<'l, P: 'static, M: Mode<P> = Serialized> {
    offer: ApiOffer<'l, P, M>,
    watch: Arc<dyn Watch>,
}

impl<P: 'static, M: Mode<P>> fmt::Debug for Offer<'_, P, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.offer.fmt(f)
    }
}

impl<'l, P: Send + 'static, M: Threading<P>> Offer<'l, P, M> {
    /// An interface with a name and a version. The name is the plugin's id, alone or with `:` and
    /// a word behind it.
    pub fn new(load: &'l mut Load<P, M>, name: &str, version: (u32, u32)) -> Self {
        Self {
            offer: load.offer(name, version),
            watch: Arc::new(()),
        }
    }

    /// Sees every call of the functions added from now on.
    pub fn watched(mut self, watch: impl Watch) -> Self {
        self.watch = Arc::new(watch);
        self
    }

    /// Answers calls that do not wait for the answer in the background instead of on the global
    /// owner, so that functions that take their time hold up no tick. They get no world then.
    pub fn in_background(self) -> Self {
        let offer = self.offer.later_on(Owner::Background);
        Self { offer, ..self }
    }

    /// Adds a function. It answers at once: no files, no waiting. The request is read strictly, so
    /// that it never does something else than the caller wanted.
    ///
    /// A refusal is an answer for the caller. Any other error says that the call was wrong, or that
    /// something is broken.
    pub fn function<Q: Value, A: Value>(
        self,
        function: &Function<Q, A>,
        run: impl Fn(M::This<'_>, &Ctx<'_>, &Call<'_>, Q) -> Result<A, Fault> + Send + Sync + 'static,
    ) -> Self {
        let Self { offer, watch } = self;
        let (name, access) = (function.name(), function.access());
        let watching = Arc::clone(&watch);
        let run = move |this: M::This<'_>, ctx: &Ctx<'_>, call: &Call<'_>| {
            let called = Called {
                by: call.caller(),
                function: name,
                access,
                request: call.data(),
            };
            answer(&*watching, &called, |request| run(this, ctx, call, request))
        };
        let offer = match access {
            Access::Open => M::nested(offer.open(name, run)),
            Access::Restricted => M::nested(offer.restricted(name, run)),
            Access::Change => offer.restricted(name, run),
        };
        Self { offer, watch }
    }

    /// Offers the functions, until the plugin stops or withdraws them.
    pub fn register(self) -> SdkResult<ApiHandle> {
        self.offer.register()
    }
}

/// Reads a request, runs the function and writes what it answers.
fn answer<Q: Value, A: Value>(
    watch: &dyn Watch,
    called: &Called<'_>,
    run: impl FnOnce(Q) -> Result<A, Fault>,
) -> SdkResult<Data> {
    let answered = watch.before(called).map_err(Fault::from).and_then(|()| {
        let request = Q::read(called.request, Unknown::Refused)?;
        let answer = run(request)?;
        watch.after(called);
        Ok(answer)
    });
    match answered {
        Ok(answer) => Ok(answer.into_data()),
        Err(Fault::Refused(refused)) => Ok(refused.into_data()),
        Err(fault) => Err(fault.into()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use soulshale_plugin::data;

    use super::*;
    use crate::api;
    use crate::refused::Reason;

    crate::record! {
        /// What to feed.
        struct Feed {
            /// Which animal.
            animal: String,
        }
    }

    /// Shuts one plugin out and notes what has happened.
    #[derive(Default)]
    struct Door(Mutex<Vec<String>>);

    impl Watch for Door {
        fn before(&self, call: &Called<'_>) -> Result<(), Refused> {
            if call.by == "thief" {
                return Err(Refused::new(Reason::Off, "not for thieves"));
            }
            Ok(())
        }

        fn after(&self, call: &Called<'_>) {
            let (by, function) = (call.by, call.function);
            self.0.lock().unwrap().push(format!("{by} {function}"));
        }
    }

    #[test]
    fn a_call_ends_as_an_answer_a_refusal_or_an_error() {
        let door = Door::default();
        // What the caller gets, after both ways.
        let call = |by: &str, request: Data| -> Result<u32, Fault> {
            let called = Called {
                by,
                function: "animal.feed",
                access: Access::Change,
                request: &request,
            };
            let answered = answer(&door, &called, |feed: Feed| match feed.animal.as_str() {
                "lion" => Ok(9),
                "gate" => Err(soulshale_plugin::Error::msg("it is stuck").into()),
                name => Err(Refused::not_found(name).with("near", 3).into()),
            });
            let wire = |data: Data| Data::decode(&data.encode().unwrap()).unwrap();
            api::answer(answered.map(wire))
        };
        assert_eq!(call("jobs", data!({ "animal": "lion" })), Ok(9));
        let nobody = call("jobs", data!({ "animal": "yeti" })).unwrap_err();
        let refused = nobody.refused().unwrap();
        assert_eq!(
            (&refused.reason, refused.text.as_str()),
            (&Reason::NotFound, "there is no yeti")
        );
        assert_eq!(refused.get("what"), Some("yeti".to_owned()));
        assert_eq!(
            (refused.get("near"), refused.get::<bool>("near")),
            (Some(3), None)
        );
        let shut = call("thief", data!({ "wrong": 1 })).unwrap_err();
        assert_eq!(shut.refused().map(|no| &no.reason), Some(&Reason::Off));
        let wrong = call("jobs", data!({ "animal": "lion", "meat": 5 })).unwrap_err();
        assert!(wrong.to_string().starts_with("the field meat: "), "{wrong}");
        assert!(matches!(
            call("jobs", data!({ "animal": "gate" })),
            Err(Fault::Failed(_))
        ));
        // Only what has really been done.
        assert_eq!(*door.0.lock().unwrap(), ["jobs animal.feed"]);
    }

    #[test]
    fn an_answer_that_cannot_be_read_is_unclear() {
        let fault = api::answer::<Feed>(Ok(data!({ "animal": 1 }))).unwrap_err();
        assert!(fault.is_unclear(), "{fault}");
        let gone = soulshale_plugin::Error::from(soulshale_plugin::ErrorCode::Disabled);
        assert!(matches!(
            api::answer::<Feed>(Err(gone)),
            Err(Fault::Missing(_))
        ));
    }
}
