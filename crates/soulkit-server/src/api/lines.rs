//! Events with lines of `key=value`.

use soulshale_plugin::abi::interop::interop_limits::MAX_DATA;
use soulshale_plugin::{Ctx, Owner, Result, error, has_handlers, raw, scheduler};

use crate::trouble;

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
            trouble::note("telling other plugins an event", &problem);
            error!("other plugins do not hear {}: {problem}", self.name);
            false
        })
    }

    /// Tells one event for each of these texts, in this order and a moment later, on the global
    /// owner. From any thread.
    pub fn tell_soon<T: AsRef<str> + Send + 'static>(self, texts: Vec<T>) {
        if texts.is_empty() {
            return;
        }
        let task = scheduler::run_on(Owner::Global, 0, move |ctx| {
            for text in &texts {
                self.tell(ctx, text.as_ref());
            }
            Ok(())
        });
        if let Err(problem) = task {
            trouble::note("telling other plugins an event", &problem);
            error!("other plugins do not hear {}: {problem}", self.name);
        }
    }
}
