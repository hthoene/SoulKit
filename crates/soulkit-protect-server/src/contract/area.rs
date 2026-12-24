//! The answer for a whole box at once: what tools ask that change many blocks for a player.

use soulkit::pos::{BlockBox, BlockPos};
use soulkit_protect::{Action, Case, Ground as _, Spot as _, Subject, What};
use soulkit_server::sdk::WorldHandle;
use soulkit_server::sdk::abi::services::protection_limits::MAX_CHECKED_VOLUME;

use super::Answers;
use crate::Refusal;

/// A player's tool, such as a world editor, is about to change blocks in a box.
#[derive(Clone, Copy, Debug)]
pub struct Edit {
    /// For whom; `None` for nobody that is known.
    pub player: Option<u128>,
    /// [`Action::Break`] or [`Action::Place`].
    pub action: Action,
    /// In which world.
    pub world: WorldHandle,
    /// Where.
    pub within: BlockBox,
}

/// What holds in a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    /// The plugin has no say anywhere in it.
    Open,
    /// The plugin permits it everywhere.
    Allowed,
    /// The plugin refuses it everywhere.
    Refused,
    /// Not the same everywhere, or, if nobody takes the [`Parts`], not known.
    Mixed,
}

/// Takes the pieces of a [mixed](Area::Mixed) box, each with whether it may be changed. What no
/// piece covers, and what gets `None`, the plugin has no say in. A later piece counts over an
/// earlier one.
pub type Parts<'a> = &'a mut dyn FnMut(BlockBox, Option<bool>);

impl Edit {
    /// The same as a question for single blocks.
    pub fn case(&self) -> Case {
        let mut case = Case::new(self.action, What::Nothing);
        case.subject = self.player.map_or(Subject::Unknown, Subject::Player);
        case
    }
}

/// The same answer as with hands, found block by block: right for each plugin, and quick only where
/// nothing lies in the box.
pub fn by_block<A: Answers>(answers: &A, edit: &Edit, mut parts: Option<Parts<'_>>) -> Area {
    let (case, within) = (edit.case(), edit.within);
    let found = answers.ground(edit.world, |ground| {
        ground.spot(edit.action, within)?;
        if parts.is_none() && within.volume() > MAX_CHECKED_VOLUME.into() {
            return Some(Area::Mixed);
        }
        let may = |at: BlockPos| {
            let refused = |why| {
                let refusal = Refusal {
                    world: edit.world,
                    case: &case,
                    places: &[at],
                    why,
                };
                let is_overruled = |player| answers.overrule(player, &refusal);
                edit.player.is_some_and(is_overruled)
            };
            let spot = ground.spot(edit.action, BlockBox::new(at, at))?;
            Some(spot.answer(&case, at)?.map_or_else(refused, |()| true))
        };
        let (min, max) = (within.min(), within.max());
        let first = may(min);
        let mut is_mixed = false;
        for y in min.y..=max.y {
            for z in min.z..=max.z {
                let at = |x| BlockPos::new(x, y, z);
                let (mut start, mut last) = (min.x, may(at(min.x)));
                for x in min.x..=max.x {
                    let now = if x == min.x { last } else { may(at(x)) };
                    is_mixed |= now != first;
                    if is_mixed && parts.is_none() {
                        return Some(Area::Mixed);
                    }
                    if now != last {
                        if let Some(parts) = &mut parts {
                            parts(BlockBox::new(at(start), at(x - 1)), last);
                        }
                        (start, last) = (x, now);
                    }
                }
                if let Some(parts) = &mut parts {
                    parts(BlockBox::new(at(start), at(max.x)), last);
                }
            }
        }
        Some(match first {
            _ if is_mixed => Area::Mixed,
            None => Area::Open,
            Some(true) => Area::Allowed,
            Some(false) => Area::Refused,
        })
    });
    found.flatten().unwrap_or(Area::Open)
}
