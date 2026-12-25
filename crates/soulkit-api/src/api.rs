//! Calling the functions of another plugin.

use soulshale_plugin::calls::{Data, PluginApi, apis};
use soulshale_plugin::{Ctx, Error, ErrorCode, Owner, Result as SdkResult};

use crate::function::Function;
use crate::refused::{Fault, Refused};
use crate::value::{Unknown, Value};

/// The interface of another plugin. Its functions are found when they are first called, and again
/// after the plugin was reloaded.
///
/// ```no_run
/// use soulkit_api::{Api, Fault, Function, record};
/// use soulshale_plugin::Ctx;
///
/// record! {
///     /// Who is there.
///     pub struct Visitors {
///         /// How many.
///         count: u32,
///     }
/// }
///
/// static ZOO: Api = Api::new("zoo", (1, 0));
/// const VISITORS: Function<(), Visitors> = Function::open("visitors.get", "Who is there.");
///
/// fn is_crowded(ctx: &Ctx<'_>) -> Result<bool, Fault> {
///     match ZOO.call(ctx, &VISITORS, ()) {
///         Ok(visitors) => Ok(visitors.count > 100),
///         // No zoo, no crowd.
///         Err(Fault::Missing(_)) => Ok(false),
///         Err(fault) => Err(fault),
///     }
/// }
/// ```
///
/// All calls are for the time from `enable` on. What an error means for the caller says
/// [`Fault`].
#[derive(Debug)]
pub struct Api {
    name: &'static str,
    version: (u32, u32),
    functions: PluginApi,
}

impl Api {
    /// The interface with this name, of this major version and at least this minor one.
    pub const fn new(name: &'static str, version: (u32, u32)) -> Self {
        Self {
            name,
            version,
            functions: PluginApi::new(name, version),
        }
    }

    /// Its name.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The version that is needed.
    pub const fn version(&self) -> (u32, u32) {
        self.version
    }

    /// The functions by names that are known only when the server runs.
    pub(crate) const fn functions(&self) -> &PluginApi {
        &self.functions
    }

    /// Whether the plugin runs and is new enough. Goes through the interfaces of all plugins, so
    /// not for each block or tick: a call says the same with [`Fault::Missing`].
    pub fn is_there(&self) -> bool {
        let (major, minor) = self.version;
        let fits = |version: (u32, u32)| version.0 == major && version.1 >= minor;
        let all = apis().unwrap_or_default();
        all.iter()
            .any(|api| api.name == self.name && fits(api.version))
    }

    /// Whether the plugin has a function, which an older one may not have.
    pub fn has<Q, A>(&self, function: &Function<Q, A>) -> bool {
        self.functions.has(function.name())
    }

    /// Calls a function and gives its answer. Inside a callback; the function may touch the world
    /// `ctx` is in.
    pub fn call<Q: Value, A: Value>(
        &self,
        ctx: &Ctx<'_>,
        function: &Function<Q, A>,
        request: Q,
    ) -> Result<A, Fault> {
        let request = request.into_data();
        answer(self.functions.call(ctx, function.name(), request))
    }

    /// [`call`](Self::call) on a thread of the plugin's own, or in the background. If a callback of
    /// the plugin waits for this thread, only
    /// [`try_call_from_thread`](Self::try_call_from_thread) will do.
    pub fn call_from_thread<Q: Value, A: Value>(
        &self,
        function: &Function<Q, A>,
        request: Q,
    ) -> Result<A, Fault> {
        let request = request.into_data();
        answer(self.functions.call_from_thread(function.name(), request))
    }

    /// [`call_from_thread`](Self::call_from_thread) that ends as `Busy` instead of waiting for
    /// another plugin.
    pub fn try_call_from_thread<Q: Value, A: Value>(
        &self,
        function: &Function<Q, A>,
        request: Q,
    ) -> Result<A, Fault> {
        let (name, request) = (function.name(), request.into_data());
        answer(self.functions.try_call_from_thread(name, request))
    }

    /// Calls a function in a task of its plugin; `reply` gets the answer on `owner`, exactly once
    /// and after 30 seconds at the latest. After an error here it does not run.
    pub fn call_later<Q: Value, A: Value + 'static>(
        &self,
        owner: Owner,
        function: &Function<Q, A>,
        request: Q,
        reply: impl FnOnce(&Ctx<'_>, Result<A, Fault>) -> SdkResult<()> + Send + 'static,
    ) -> Result<(), Fault> {
        let (name, request) = (function.name(), request.into_data());
        let reply = move |ctx: &Ctx<'_>, data| reply(ctx, answer(data));
        let called = self.functions.call_later(owner, name, request, reply);
        called.map_err(Fault::of)
    }
}

/// What an answer says.
pub(crate) fn answer<A: Value>(data: SdkResult<Data>) -> Result<A, Fault> {
    let data = data.map_err(Fault::of)?;
    if let Some(refused) = Refused::find(&data) {
        return Err(Fault::Refused(refused));
    }
    A::read(&data, Unknown::Skipped).map_err(|wrong| {
        // The function did run.
        let text = format!("the answer cannot be read: {wrong}");
        Fault::Failed(Error::new(ErrorCode::Unclear, text))
    })
}
