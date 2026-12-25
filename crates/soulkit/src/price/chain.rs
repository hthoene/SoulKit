//! What had happened to a balance when the server stopped.
//!
//! An account is saved by somebody else, so after a crash it is as it was at some moment before.
//! All changes in it by open payments stand in the ledger in their order, each with the balance
//! before it. Where the balance of today fits in, there the account was saved: what comes before
//! had taken place, what comes behind had not.

/// One change of a balance.
#[derive(Clone, Copy, Debug)]
pub(super) struct Step {
    /// Its place in the order of all changes.
    pub seq: u64,
    pub before: f64,
    pub by: f64,
    /// Whether it is known to have been saved.
    pub is_certain: bool,
}

/// How many of the steps, which are in their order, can have taken place. Several answers if the
/// balance was the same more than once, none if somebody else has changed it as well.
pub(super) fn possible(steps: &[Step], balance: f64) -> Vec<usize> {
    let certain = steps.iter().rposition(|step| step.is_certain);
    let certain = certain.map_or(0, |last| last + 1);
    if certain == steps.len() {
        return vec![certain];
    }
    let fits = |step: &Step, expected: f64| {
        // Economies round, but never by so much.
        (balance - expected).abs() <= (step.by.abs() / 4.0).min(0.005)
    };
    let is_there = |count: usize| {
        let after = count.checked_sub(1).and_then(|last| steps.get(last));
        after.is_some_and(|step| fits(step, step.before + step.by))
            || steps.get(count).is_some_and(|step| fits(step, step.before))
    };
    (certain..=steps.len()).filter(|&n| is_there(n)).collect()
}
