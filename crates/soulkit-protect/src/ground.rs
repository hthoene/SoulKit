//! How a plugin answers.

use soulkit::pos::{BlockBox, BlockPos};

use crate::{Action, Case};

/// Where a plugin's rules hold: one world in one consistent state.
///
/// It is asked on hot paths and from many threads at once, so answering takes no lock and no
/// memory from the heap.
pub trait Ground {
    /// Why something may not be: a few numbers. The text is made only when it is shown.
    type Why: Copy;
    /// What lies in a box.
    type Spot<'a>: Spot<Why = Self::Why>
    where
        Self: 'a;

    /// What lies in this box. `None`: nothing here has a say in this action, and it happens.
    fn spot(&self, action: Action, within: BlockBox) -> Option<Self::Spot<'_>>;
}

/// What was found in a box, asked as often as needed without searching again.
pub trait Spot {
    /// As [`Ground::Why`].
    type Why: Copy;

    /// Whether it may happen at all of these places. One refusal refuses.
    fn may(&self, case: &Case, places: &[BlockPos]) -> Result<(), Self::Why>;

    /// The answer for one place, or `None` if nothing there has a say after all, so that others
    /// may answer. Asked for questions of other plugins; by default whatever permits has a say.
    fn answer(&self, case: &Case, place: BlockPos) -> Option<Result<(), Self::Why>> {
        Some(self.may(case, &[place]))
    }

    /// Each place on its own: `stay` gets the index of each one where it may not happen. An error
    /// refuses all of it, whatever `stay` got before.
    fn sift(
        &self,
        case: &Case,
        places: &[BlockPos],
        stay: impl FnMut(usize),
    ) -> Result<(), Self::Why>;
}
