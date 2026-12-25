//! Offering functions to other plugins, the side of the plugin that has them.
//!
//! What both sides share stands in `soulkit-api`: the types of requests and answers, refusals and
//! events. Here is what a plugin needs besides:
//!
//! | | For |
//! |---|---|
//! | [`Gate`], [`offer`] | functions that heed the section `[api]` of the settings: switched off, a plugin shut out, a line in the log for each change |
//! | [`Orders`] | what takes longer than a call: each id once, each end told once |
//! | [`Tell`] | the ends alone, for a plugin with a list of its own |
//! | [`LineEvent`] | events with lines of `key=value`, and whether somebody hears them |
//! | [`BothForms`] | the same events with fields as well, for plugins in every language |
//! | [`version`], [`Changers`] | versions of values, and who has changed one: [`soulkit_api::versions`] |
//! | [`Extensions`] | what other plugins add to this one |
//!
//! ```no_run
//! use std::sync::Arc;
//!
//! use soulkit::config::{self, Current};
//! use soulkit::settings;
//! use soulkit_api::{Function, record};
//! use soulkit_server::api::{Gate, offer};
//! use soulkit_server::sdk::{data_dir, prelude::*};
//!
//! settings! {
//!     /// Settings of the zoo.
//!     pub struct Settings {
//!         api: config::Api,
//!     }
//! }
//!
//! // These belong into a small crate, so that other plugins can use them.
//! record! {
//!     /// Who is there.
//!     pub struct Visitors {
//!         /// How many.
//!         count: u32,
//!     }
//! }
//! const VISITORS: Function<(), Visitors> = Function::open("visitors.get", "Who is there.");
//!
//! struct Zoo;
//!
//! impl Plugin for Zoo {
//!     fn load(load: &mut Load<Self>) -> Result<Self> {
//!         let (settings, _) = Current::<Settings>::open(data_dir()?.join("config.toml"));
//!         let gate = Gate::new(move || settings.get(), |settings| &settings.api);
//!         offer(load, "zoo", (1, 0), &gate)
//!             .function(&VISITORS, |_, _, _, ()| Ok(Visitors { count: 42 }))
//!             .register()?;
//!         Ok(Self)
//!     }
//! }
//! # fn main() {}
//! ```

mod changers;
mod extensions;
mod gate;
mod lines;
mod orders;
mod tell;

use soulkit::pos::BlockPos;
use soulkit::selection::Area;
use soulkit_api::Shape;

use crate::worlds::sdk_block;

pub use changers::{Changers, by, version};
pub use extensions::{Extensions, News};
pub use gate::{Gate, offer};
pub use lines::{BothForms, LineEvent};
pub use orders::{Entered, Open, Orders, State};
pub use tell::Tell;

/// The world and the blocks of an area another plugin has sent; `None` for one of a kind this
/// version does not know, which no request has.
pub fn area(shape: &Shape) -> Option<(&str, Area)> {
    match shape {
        Shape::Cuboid { world, corners } => {
            let corners = corners.map(|at| BlockPos::new(at.x, at.y, at.z));
            Some((world, Area::Cuboid(corners)))
        }
        Shape::Polygon {
            world,
            heights,
            corners,
        } => {
            let (heights, corners) = (*heights, corners.clone());
            Some((world, Area::Polygon { heights, corners }))
        }
        _ => None,
    }
}

/// An area of the world with this id as other plugins get it.
pub fn shape(world: &str, area: &Area) -> Shape {
    let world = world.to_owned();
    match area {
        Area::Cuboid(corners) => Shape::Cuboid {
            world,
            corners: corners.map(sdk_block),
        },
        Area::Polygon { heights, corners } => Shape::Polygon {
            world,
            heights: *heights,
            corners: corners.clone(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_go_both_ways() {
        let cuboid = Area::Cuboid([BlockPos::new(1, 2, 3), BlockPos::new(-4, 5, -6)]);
        let polygon = Area::Polygon {
            heights: [0, 9],
            corners: vec![[0, 0], [5, 0], [0, 5]],
        };
        for one in [cuboid, polygon] {
            let shape = shape("minecraft:overworld", &one);
            assert_eq!(area(&shape), Some(("minecraft:overworld", one)));
        }
        assert_eq!(area(&Shape::Other("sphere".to_owned())), None);
    }
}
