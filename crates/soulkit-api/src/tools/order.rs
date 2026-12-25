//! Work that goes on after the answer: how far it is, and how it ends.

use soulshale_plugin::calls::Data;
use soulshale_plugin::{Ctx, Owner, Result as SdkResult};

use super::{By, signed};
use crate::api::Api;
use crate::refused::{Fault, Refused};
use crate::value::{Fields, Unknown, Value};

/// The function of the interface that says how far an order is. It is described nowhere, like
/// `describe`.
pub(super) const ORDER: &str = "order";

/// How many letters the id of an order has at most.
pub const MOST_ORDER: usize = 64;

crate::record! {
    /// What is asked of an order.
    pub struct Follow {
        /// Its id, as the function has answered it.
        order: String,
        /// Whether it shall stop. It does so when it can, and the answer may still be that it runs.
        cancel: bool = false,
    }
}

crate::words! {
    /// How an order has ended.
    pub enum End {
        /// All is done.
        Done = "done",
        /// It has failed or was stopped, and may have done a part.
        Failed = "failed",
    }
}

crate::record! {
    /// How far an order is.
    #[non_exhaustive]
    pub struct Progress {
        /// The share that is done, from 0 to 1, if that is known.
        share: Option<f64>,
        /// What it is doing, in a few words; why it has failed.
        text: Option<String>,
        /// How it has ended. Missing: it goes on.
        end: Option<End>,
        /// The answer of the function, if it is done.
        answer: Option<Data>,
        /// How many blocks have changed until now, from a function that heeds
        /// [`Caller::blocks`](super::Caller::blocks). Missing at the end: perhaps all it may.
        blocks: Option<u64>,
    }
}

impl Progress {
    /// It goes on, with the share that is done, if that is known.
    pub fn at(share: Option<f64>) -> Self {
        Self {
            share,
            text: None,
            end: None,
            answer: None,
            blocks: None,
        }
    }

    /// Says how many blocks have changed until now.
    #[must_use]
    pub const fn changed(mut self, blocks: u64) -> Self {
        self.blocks = Some(blocks);
        self
    }

    /// Says what it is doing.
    #[must_use]
    pub fn doing(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// It is done, and this is the answer the function would have given.
    pub fn done(answer: impl Fields) -> Self {
        Self {
            end: Some(End::Done),
            answer: Some(answer.into_data()),
            ..Self::at(None)
        }
    }

    /// It has failed or was stopped.
    pub fn failed(why: impl Into<String>) -> Self {
        Self {
            end: Some(End::Failed),
            ..Self::at(None).doing(why)
        }
    }
}

/// Asks an interface `<plugin>:tools` how far an order is, from any thread, or tells it to stop. For
/// one that runs once a second is often enough. `reply` gets the answer as with
/// [`call_later`](super::call_later). [`Fault::Refused`] and [`Fault::Missing`]: the plugin knows
/// nothing of it any more, and it may have happened in part.
pub fn follow_later(
    api: &Api,
    owner: Owner,
    follow: Follow,
    by: By,
    reply: impl FnOnce(&Ctx<'_>, Result<Progress, Fault>) -> SdkResult<()> + Send + 'static,
) -> Result<(), Fault> {
    let request = signed(follow.into_data(), by)?;
    let reply = move |ctx: &Ctx<'_>, answer| reply(ctx, read(answer));
    let called = api.functions().call_later(owner, ORDER, request, reply);
    called.map_err(Fault::of)
}

/// Reads what came back.
pub(super) fn read(answer: SdkResult<Data>) -> Result<Progress, Fault> {
    let answer = answer.map_err(Fault::of)?;
    if let Some(refused) = Refused::find(&answer) {
        return Err(refused.into());
    }
    Ok(Progress::read(&answer, Unknown::Skipped)?)
}
