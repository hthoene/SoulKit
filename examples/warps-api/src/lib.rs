//! What other plugins can do with Warps, the example of SoulKit. Warps itself uses the same
//! descriptions, so both sides always fit together. `reference.md` is made from them, for authors
//! who use another language.
//!
//! A crate like this one is all a plugin needs to use another one: no logic, no state.

#![forbid(unsafe_code)]

use soulkit_api::extension::{Description, extend};
use soulkit_api::sdk::{BlockPos, Load, Uuid};
use soulkit_api::{Api, Event, Function, Offer, Orders, Taken, Threading, record, words};

/// The version of the interface, not that of the plugin.
pub const VERSION: (u32, u32) = (1, 0);

/// The functions of Warps.
pub static WARPS: Api = Api::new("warps", VERSION);

record! {
    /// A place to look around.
    pub struct Around {
        /// The id of the world.
        world: String,
        /// The middle.
        at: BlockPos,
        /// How many blocks away a warp may be, along each axis.
        radius: u32 = 16,
    }
}

record! {
    /// The warps near a place.
    #[non_exhaustive]
    pub struct Near {
        /// Their names.
        names: Vec<String>,
    }
}

impl Near {
    /// These warps.
    pub const fn new(names: Vec<String>) -> Self {
        Self { names }
    }
}

/// The warps near a place.
pub const NEAR: Function<Around, Near> = Function::open("warps.near", "The warps near a place.");

record! {
    /// A warp to be made.
    pub struct Warp {
        /// Its name. A warp that has it already moves.
        name: String,
        /// The id of the world.
        world: String,
        /// The block to stand in.
        at: BlockPos,
        /// What kind of place it is: one that a plugin has [added](add_kinds).
        kind: Option<String>,
    }
}

/// Makes a warp or moves one.
pub const SET: Function<Warp, ()> = Function::change("warp.set", "Makes a warp or moves one.");

record! {
    /// A warp that is made later.
    pub struct Open {
        /// The id of the order, made up by whoever gives it. The same one again does nothing.
        id: Uuid,
        /// The warp.
        warp: Warp,
        /// In how many seconds. With 0 at once.
        seconds: u32,
    }
}

/// Orders a warp for later. [`start`](Orders::start) it with [`OPENINGS`].
pub const OPEN: Function<Open, Taken<Done>> = Function::change(
    "opening.start",
    "Orders a warp for later. The event `warps:done` tells the end.",
);

record! {
    /// Which order is meant.
    pub struct Which {
        /// Its id.
        id: Uuid,
    }
}

/// What has become of an order.
pub const OPENING: Function<Which, Taken<Done>> =
    Function::restricted("opening.get", "What has become of an order of the caller.");

words! {
    /// How an order has ended.
    pub enum End {
        /// The warp is there.
        Done = "done",
        /// There is no warp, as `text` says.
        Failed = "failed",
        /// Warps was switched off before.
        Stopped = "stopped",
    }
}

record! {
    /// An order is over.
    #[non_exhaustive]
    pub struct Done {
        /// Its id.
        id: Uuid,
        /// The plugin that gave it.
        plugin: String,
        /// How it has ended.
        end: End,
        /// Why, for a log.
        text: Option<String>,
    }
}

impl Done {
    /// The end of the order `id` of `plugin`.
    pub const fn new(id: Uuid, plugin: String, end: End, text: Option<String>) -> Self {
        Self {
            id,
            plugin,
            end,
            text,
        }
    }
}

/// An order is over.
pub const DONE: Event<Done> = Event::new("warps:done", "An order of a plugin is over.");

/// The orders of this plugin. `OPENINGS.listen(load)?` in `load` hears their ends.
pub static OPENINGS: Orders<Done> = Orders::new(&WARPS, DONE, |done| done.id);

record! {
    /// A plugin makes a warp.
    #[non_exhaustive]
    pub struct Making {
        /// The plugin that makes it.
        plugin: String,
        /// Its name.
        name: String,
        /// The id of the world.
        world: String,
        /// The block to stand in.
        at: BlockPos,
    }
}

impl Making {
    /// `plugin` makes this warp.
    pub fn new(plugin: &str, warp: &Warp) -> Self {
        Self {
            plugin: plugin.to_owned(),
            name: warp.name.clone(),
            world: warp.world.clone(),
            at: warp.at,
        }
    }
}

/// A plugin makes a warp or moves one. Whoever cancels it prevents that.
pub const MAKING: Event<Making> = Event::new(
    "warps:making",
    "A plugin makes a warp or moves one. Cancelling prevents it.",
);

record! {
    /// A kind of places, such as shops or arenas.
    pub struct Kind {
        /// Its name, as in `kind` of a warp.
        name: String,
        /// What players read.
        label: String,
    }
}

record! {
    /// The kinds of places a plugin adds.
    pub struct Kinds {
        /// The kinds.
        kinds: Vec<Kind>,
    }
}

impl Description for Kinds {
    fn names(&self) -> Vec<&str> {
        self.kinds.iter().map(|kind| kind.name.as_str()).collect()
    }
}

/// Adds kinds of places to Warps, from the plugin with this id, which is the one that calls. In
/// `load`; works without Warps as well. End it with [`register`](Offer::register).
pub fn add_kinds<'l, P: Send + 'static, M: Threading<P>>(
    load: &'l mut Load<P, M>,
    plugin: &str,
    kinds: Vec<Kind>,
) -> Offer<'l, P, M> {
    extend(load, plugin, "warps", VERSION, Kinds { kinds })
}

#[cfg(test)]
mod tests {
    use soulkit::testing::Reference;
    use soulkit_api::extension::describe;
    use soulkit_api::testing::Interface as _;

    use super::*;

    #[test]
    fn the_reference_is_up_to_date() {
        let mut page = Reference::plain("Interface of Warps", "Version 1.0.");
        page.section("Functions", "");
        page.function(&NEAR);
        page.function(&SET);
        page.function(&OPEN);
        page.function(&OPENING);
        page.section("Events", "");
        page.event(&MAKING);
        page.event(&DONE);
        page.section(
            "Adding kinds of places",
            "Offer the interface `<your id>:warps`, version 1.0, with this function.",
        );
        page.function(&describe::<Kinds>());
        page.check(concat!(env!("CARGO_MANIFEST_DIR"), "/reference.md"));
    }
}
