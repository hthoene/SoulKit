//! Events with lines of `key=value`, and those that are told with fields as well.

use std::fmt;
use std::sync::mpsc::sync_channel;

use soulkit_api::{Event, Lines, Value};
use soulshale_plugin::abi::interop::interop_limits::MAX_DATA;
use soulshale_plugin::{Ctx, Error, Owner, Result, error, has_handlers, raw, scheduler};

use crate::{target, trouble};

/// An event of this plugin with lines of `key=value`, which the crate for others describes with
/// [`Event::of_lines`](soulkit_api::Event::of_lines). The server lets only this plugin tell it, so
/// whoever listens knows whom it comes from.
///
/// ```no_run
/// # use soulkit_server::api::LineEvent;
/// # use soulkit_server::sdk::prelude::*;
/// struct Zoo {
///     fed: LineEvent,
/// }
///
/// impl Plugin for Zoo {
///     fn load(_: &mut Load<Self>) -> Result<Self> {
///         let fed = LineEvent::new("zoo:fed")?;
///         Ok(Self { fed })
///     }
/// }
///
/// impl Zoo {
///     /// Whether another plugin keeps the animal hungry.
///     fn is_kept_hungry(&self, ctx: &Ctx<'_>, animal: &str) -> bool {
///         // Without a listener not even the text is written.
///         self.fed.is_heard() && self.fed.tell(ctx, &format!("animal={animal}\n"))
///     }
/// }
/// # fn main() {}
/// ```
#[derive(Clone, Copy, Debug)]
pub struct LineEvent {
    name: &'static str,
    /// The server's number for it.
    kind: u32,
}

impl LineEvent {
    /// How many bytes one event has at most.
    pub const MOST_BYTES: usize = MAX_DATA as usize;

    /// The event with this name, which begins with the plugin's id: `zoo:fed`. In `load`.
    pub fn new(name: &'static str) -> Result<Self> {
        let kind = raw::events::kind_of(name)?;
        Ok(Self { name, kind })
    }

    /// Whether another plugin hears it at the moment. From any thread, without a lock.
    /// `event::HandlersChanged` tells when that changes.
    #[inline]
    pub fn is_heard(self) -> bool {
        has_handlers(self.kind).unwrap_or(false)
    }

    /// Tells it to all who listen, on this thread. Answers whether somebody has cancelled it. If it
    /// cannot be told, nobody has, and the console says why. Never with a lock held.
    pub fn tell(self, ctx: &Ctx<'_>, lines: &str) -> bool {
        let told = raw::events::publish(ctx, 0, self.kind, lines.as_bytes());
        told.unwrap_or_else(|problem| {
            unheard(self.name, &problem);
            false
        })
    }

    /// Tells one event for each of these texts, in this order and a moment later, on the global
    /// owner. From any thread.
    pub fn tell_soon<T: AsRef<str> + Send + 'static>(self, texts: Vec<T>) {
        soon(self.name, texts, move |ctx, text| {
            self.tell(ctx, text);
        });
    }
}

fn unheard(name: &str, problem: &Error) {
    trouble::note("telling other plugins an event", problem);
    error!("other plugins do not hear {name}: {problem}");
}

fn soon<T: AsRef<str> + Send + 'static>(
    name: &str,
    texts: Vec<T>,
    tell: impl Fn(&Ctx<'_>, &str) + Send + 'static,
) {
    if texts.is_empty() {
        return;
    }
    let task = scheduler::run_on(Owner::Global, 0, move |ctx| {
        for text in &texts {
            tell(ctx, text.as_ref());
        }
        Ok(())
    });
    if let Err(problem) = task {
        unheard(name, &problem);
    }
}

/// An event of this plugin in both forms: with lines under its old name, and with fields under the one
/// of [`Event::and_fields`], which plugins in every language can read. The plugin writes only the
/// lines; the fields come from them, so both always say the same. Each form costs nothing while
/// nobody listens to it.
///
/// If a listener of the lines cancels it, those of the fields do not hear it any more: it is
/// decided.
///
/// ```no_run
/// use soulkit_api::{Event, record};
/// use soulkit_server::api::BothForms;
/// use soulkit_server::sdk::prelude::*;
///
/// record! {
///     /// An animal was fed.
///     pub struct Fed {
///         /// Its name.
///         animal: String,
///     }
/// }
///
/// const FED: Event<Fed> = Event::of_lines("zoo:fed", "An animal was fed.", |lines| {
///     let animal = lines.need("animal")?;
///     Ok(Fed { animal })
/// })
/// .and_fields("zoo:fed-fields");
///
/// struct Zoo {
///     fed: BothForms<Fed>,
/// }
///
/// impl Plugin for Zoo {
///     fn load(_: &mut Load<Self>) -> Result<Self> {
///         Ok(Self { fed: BothForms::new(&FED)? })
///     }
/// }
/// # fn main() {}
/// ```
pub struct BothForms<E: 'static> {
    event: &'static Event<E>,
    /// The server's numbers for its two names.
    lines: u32,
    fields: u32,
}

impl<E> Clone for BothForms<E> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<E> Copy for BothForms<E> {}

impl<E> fmt::Debug for BothForms<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("BothForms").field(self.event).finish()
    }
}

impl<E: Value + 'static> BothForms<E> {
    /// The event with these two names. In `load`.
    pub fn new(event: &'static Event<E>) -> Result<Self> {
        let fields = event.with_fields();
        let fields = fields.ok_or_else(|| Error::msg("the event has no name for its fields"))?;
        Ok(Self {
            event,
            lines: LineEvent::new(event.name())?.kind,
            fields: LineEvent::new(fields.name())?.kind,
        })
    }

    const fn lines(self) -> LineEvent {
        let (name, kind) = (self.event.name(), self.lines);
        LineEvent { name, kind }
    }

    #[inline]
    fn has_fields_heard(self) -> bool {
        has_handlers(self.fields).unwrap_or(false)
    }

    /// Its name, that of the lines.
    pub const fn name(&self) -> &'static str {
        self.event.name()
    }

    /// Whether another plugin hears one of the two at the moment. As [`LineEvent::is_heard`].
    #[inline]
    pub fn is_heard(self) -> bool {
        self.lines().is_heard() || self.has_fields_heard()
    }

    /// Whether the server takes an event with these lines. Fields can be a little larger.
    pub fn fits(self, lines: &str) -> bool {
        let most = LineEvent::MOST_BYTES;
        lines.len() <= most && (!self.has_fields_heard() || lines.len() <= most / 16 * 15)
    }

    /// Tells it to all who listen to one of the two, on this thread. Answers whether somebody has
    /// cancelled it. What cannot be told stands on the console. Never with a lock held.
    pub fn tell(self, ctx: &Ctx<'_>, lines: &str) -> bool {
        if self.lines().is_heard() && self.lines().tell(ctx, lines) {
            return true;
        }
        self.has_fields_heard() && self.tell_fields(ctx, lines)
    }

    fn tell_fields(self, ctx: &Ctx<'_>, lines: &str) -> bool {
        let read = Lines::new(lines.as_bytes()).and_then(|lines| self.event.read(&lines));
        let told = read.map_err(Error::from).and_then(|says| {
            let data = says.into_data().encode()?;
            raw::events::publish(ctx, 0, self.fields, &data)
        });
        told.unwrap_or_else(|problem| {
            unheard(self.name(), &problem);
            false
        })
    }

    /// Tells one event for each of these texts, in this order and a moment later, on the global
    /// owner. From any thread.
    pub fn tell_soon<T: AsRef<str> + Send + 'static>(self, texts: Vec<T>) {
        soon(self.name(), texts, move |ctx, text| {
            self.tell(ctx, text);
        });
    }

    /// Tells it and answers whether somebody has cancelled it, also from the background, where there
    /// is no context: then a tick is waited for, if somebody listens.
    pub fn ask(self, ctx: Option<&Ctx<'_>>, lines: &str) -> Result<bool> {
        if let Some(ctx) = ctx {
            return Ok(self.tell(ctx, lines));
        }
        let Some(patience) = target::PATIENCE.filter(|_| self.is_heard()) else {
            return Ok(false);
        };
        let (answer, waits) = sync_channel(1);
        let lines = lines.to_owned();
        scheduler::run_on(Owner::Global, 0, move |ctx| {
            // Fails only if nobody waits any more.
            let _ = answer.send(self.tell(ctx, &lines));
            Ok(())
        })?;
        let answer = waits.recv_timeout(patience);
        answer.map_err(|_| Error::msg("the server does not answer"))
    }
}
