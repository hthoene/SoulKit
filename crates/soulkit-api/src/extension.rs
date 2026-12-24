//! Adding something to another plugin: flags, patterns, brushes, whatever it takes.
//!
//! A plugin that adds something offers a small interface of its own, `<its id>:<the other id>`, with
//! a function [`describe`](DESCRIBE). The other plugin finds it, whichever of the two starts first
//! and whichever is loaded anew.

use soulshale_plugin::Load;

use crate::function::Function;
use crate::offer::{Offer, Threading};
use crate::value::Fields;

/// The name of the function that says what a plugin adds.
pub const DESCRIBE: &str = "describe";

/// How many things a plugin can add to another one.
pub const MOST_ENTRIES: usize = 256;

/// How many letters a name of such a thing has at most.
pub const MOST_LETTERS: usize = 64;

/// What a plugin adds to another one, as it describes it.
pub trait Description: Fields + 'static {
    /// The names of all it adds. There are at most [`MOST_ENTRIES`], with 1 to [`MOST_LETTERS`]
    /// letters each.
    fn names(&self) -> Vec<&str>;
}

/// The function that says what a plugin adds. Everybody may call it, for it gives no power.
pub const fn describe<D: Description>() -> Function<(), D> {
    Function::open(DESCRIBE, "What the plugin adds.")
}

/// The name of the interface by which `plugin` adds something to `to`.
pub fn name(plugin: &str, to: &str) -> String {
    format!("{plugin}:{to}")
}

/// Adds something to the plugin `to`, from `plugin`, which is this one. In `load`; works without
/// the other plugin as well, since nobody asks then. Functions that compute something can follow
/// behind it.
///
/// ```no_run
/// use soulkit_api::extension::{Description, extend};
/// use soulkit_api::record;
/// use soulshale_plugin::prelude::*;
///
/// record! {
///     /// Animals for the zoo.
///     pub struct Animals {
///         /// Their kinds.
///         kinds: Vec<String>,
///     }
/// }
///
/// impl Description for Animals {
///     fn names(&self) -> Vec<&str> {
///         self.kinds.iter().map(String::as_str).collect()
///     }
/// }
///
/// struct Arctic;
///
/// impl Plugin for Arctic {
///     fn load(load: &mut Load<Self>) -> Result<Self> {
///         let animals = Animals { kinds: vec!["polar-bear".to_owned()] };
///         extend(load, "arctic", "zoo", (1, 0), animals).register()?;
///         Ok(Self)
///     }
/// }
/// # fn main() {}
/// ```
pub fn extend<'l, P: Send + 'static, M: Threading<P>, D: Description + Clone + Send + Sync>(
    load: &'l mut Load<P, M>,
    plugin: &str,
    to: &str,
    version: (u32, u32),
    adds: D,
) -> Offer<'l, P, M> {
    let offer = Offer::new(load, &name(plugin, to), version);
    offer.function(&describe(), move |_, _, _, ()| Ok(adds.clone()))
}

/// What is wrong with a description beyond its form.
pub fn check(adds: &impl Description) -> Result<(), String> {
    let names = adds.names();
    if names.len() > MOST_ENTRIES {
        let count = names.len();
        return Err(format!("it adds {count} things, at most {MOST_ENTRIES}"));
    }
    let is_name = |name: &str| {
        (1..=MOST_LETTERS).contains(&name.chars().count()) && !name.chars().any(char::is_control)
    };
    match names.into_iter().find(|name| !is_name(name)) {
        Some(name) => Err(format!(
            "\"{}\" is no name: it has 1 to {MOST_LETTERS} letters",
            crate::record::short(name)
        )),
        None => Ok(()),
    }
}
