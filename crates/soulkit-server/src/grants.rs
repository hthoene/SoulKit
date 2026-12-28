//! Rights that an admin has to grant the WASM build. The native build has them all, and nothing of
//! this is in it.
//!
//! A plugin names in `package/wasm-plugin.toml`, under `[optional-permissions]`, those it can do
//! without. It is loaded all the same, asks here before it uses one, and tells the console what
//! does not work:
//!
//! ```no_run
//! use soulkit_server::Texts;
//! use soulkit_server::grants::{self, Grant};
//!
//! const ANSWERS: Grant = Grant {
//!     name: "services.provide",
//!     // Such as "Other plugins do not hear what is protected".
//!     without: "admin.without.answers",
//! };
//!
//! fn start(texts: &Texts) {
//!     grants::tell_missing(texts, [&ANSWERS]);
//! }
//! ```
//!
//! With a grant the plugin is loaded again, so what it was told at the start stays true. Only
//! `plugins.call.<plugin>` counts at once.

use soulkit::message::Message;
use soulshale_plugin::warn;

use crate::Texts;
use crate::target::{self, IS_WASM};

/// A right, and what it is for.
#[derive(Clone, Copy, Debug)]
pub struct Grant {
    /// As the admin types it, such as `services.provide`.
    pub name: &'static str,
    /// The key of the text that says what does not work without it, without a full stop.
    pub without: &'static str,
}

impl Grant {
    /// Whether the plugin does not have it. Never in the native build.
    pub fn is_missing(&self) -> bool {
        !has(self.name)
    }
}

/// Whether the plugin has a right. Always in the native build.
pub fn has(name: &str) -> bool {
    target::granted(name)
}

/// Tells the console a line for each that is missing: what does not work, and what to type.
pub fn tell_missing<'a>(texts: &Texts, grants: impl IntoIterator<Item = &'a Grant>) {
    if !IS_WASM {
        return;
    }
    for grant in grants.into_iter().filter(|grant| grant.is_missing()) {
        let line = Message::new("common.needs-grant")
            .arg(Message::new(grant.without))
            .arg(texts.plugin())
            .arg(grant.name);
        warn!("{}", texts.plain(&line));
    }
}
