//! Work done once for many requests, such as saving after changes.

use std::fmt::{self, Display};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use soulshale_plugin::{Ctx, Owner, error, info, scheduler};

use crate::target::SLICE;
use crate::trouble;

const TICK: Duration = Duration::from_millis(50);

/// How long [`Soon`] waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wait {
    /// So long without a new request.
    pub quiet: Duration,
    /// But never longer than this after the first one. Also the time until the next attempt
    /// after a failure.
    pub most: Duration,
}

/// Work done in the background once for many requests: when it has been quiet for a while, at
/// the latest after some time. Clones share it. Between requests there is no task.
///
/// If the work fails, the console says so once and it is tried again.
///
/// ```no_run
/// use std::time::Duration;
/// use soulkit_server::{Soon, Wait};
///
/// let wait = Wait { quiet: Duration::from_secs(1), most: Duration::from_secs(10) };
/// let saving = Soon::new("warps.json", wait, || std::fs::write("warps.json", "{}"));
/// saving.ask(); // after each change, from any thread
/// saving.finish(); // when the plugin stops
/// ```
#[derive(Clone)]
pub struct Soon(Arc<Shared>);

struct Shared {
    what: &'static str,
    /// Does the next piece and answers whether there are more.
    work: Box<dyn Fn() -> Result<bool, String> + Send + Sync>,
    started: Instant,
    plan: Mutex<Plan>,
    /// Told when the work has ended.
    ended: Condvar,
}

impl Soon {
    /// Work and what it writes, as the console names it if it fails.
    pub fn new<E: Display>(
        what: &'static str,
        wait: Wait,
        work: impl Fn() -> Result<(), E> + Send + Sync + 'static,
    ) -> Self {
        Self::pieces(what, wait, move || work().map(|()| false))
    }

    /// The same for work in pieces: `work` does the next one and answers whether there are more.
    /// In the sandbox the server gets a turn between, so there a piece takes 5 ms at most.
    pub fn pieces<E: Display>(
        what: &'static str,
        wait: Wait,
        work: impl Fn() -> Result<bool, E> + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Shared {
            what,
            work: Box::new(move || work().map_err(|error| error.to_string())),
            started: Instant::now(),
            plan: Mutex::new(Plan::new(wait)),
            ended: Condvar::new(),
        }))
    }

    /// There is something to do. Cheap, and from any thread.
    pub fn ask(&self) {
        let start = self.0.plan().ask(self.0.now());
        if let Some(delay) = start {
            self.0.schedule(delay);
        }
    }

    /// Asks, and answers a [`Pass`] that says when everything until now is done, such as when a
    /// change that was just made is on the disk. Cheap, and from any thread.
    ///
    /// ```no_run
    /// # let saving = soulkit_server::Soon::new("x", soulkit_server::Wait {
    /// #     quiet: std::time::Duration::ZERO, most: std::time::Duration::ZERO,
    /// # }, || Ok::<_, String>(()));
    /// use soulkit_server::soon::Passed;
    ///
    /// // The change is made; now:
    /// let pass = saving.after();
    /// saving.hurry(); // if somebody waits for it
    /// // Later, as often as somebody wants to know:
    /// match pass.state() {
    ///     Passed::Done => println!("saved"),
    ///     Passed::Failed(why) => println!("not yet: {why}"),
    ///     _ => println!("in a moment"),
    /// }
    /// ```
    pub fn after(&self) -> Pass {
        let (number, start) = self.0.plan().after(self.0.now());
        if let Some(delay) = start {
            self.0.schedule(delay);
        }
        let shared = Arc::clone(&self.0);
        Pass { shared, number }
    }

    /// Says when everything that was asked for until now is done, if it is not yet. Asks for nothing.
    pub(crate) fn pending(&self) -> Option<Pass> {
        let number = self.0.plan().pending()?;
        let shared = Arc::clone(&self.0);
        Some(Pass { shared, number })
    }

    /// Does what was asked for as soon as possible instead of after a quiet while, since somebody
    /// waits for it. Also after a failure. From any thread.
    pub fn hurry(&self) {
        if self.0.plan().hurry(self.0.now()) {
            self.0.schedule(Duration::ZERO);
        }
    }

    /// Does what is still to do, on this thread, and waits for work that runs. For `disable`.
    pub fn finish(&self) {
        let mut plan = self.0.plan();
        while plan.is_working {
            plan = self
                .0
                .ended
                .wait(plan)
                .unwrap_or_else(PoisonError::into_inner);
        }
        // Twice at most: to the end of what had begun, and once for whoever has asked since.
        for _ in 0..2 {
            if !plan.begin_now() {
                break;
            }
            drop(plan);
            // After a failure there is no later.
            let _ = self.0.work(None);
            plan = self.0.plan();
            if plan.failure.is_some() {
                break;
            }
        }
        // A server that sleeps stops the plugin with its tasks and wakes the same one again.
        plan.has_task = false;
    }
}

/// What was asked for with [`Soon::after`].
#[derive(Clone)]
pub struct Pass {
    shared: Arc<Shared>,
    number: u64,
}

/// What has become of a [`Pass`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Passed {
    /// It is still to come, or at work.
    Waiting,
    /// It is done.
    Done,
    /// The last attempt has failed, and there will be another one.
    Failed(String),
}

impl Pass {
    /// What has become of it. Cheap, and from any thread.
    pub fn state(&self) -> Passed {
        self.shared.plan().passed(self.number)
    }
}

impl fmt::Debug for Pass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = (self.shared.what, self.number);
        f.debug_tuple("Pass").field(&name).finish()
    }
}

impl Shared {
    fn plan(&self) -> MutexGuard<'_, Plan> {
        self.plan.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    fn schedule(self: &Arc<Self>, delay: Duration) {
        let ticks = u64::try_from(delay.as_millis().div_ceil(TICK.as_millis())).unwrap_or(1);
        // A plugin that is gone has finished before.
        let this: Weak<Self> = Arc::downgrade(self);
        let task = move |_: &Ctx<'_>| {
            if let Some(this) = this.upgrade() {
                this.due();
            }
            Ok(())
        };
        if let Err(e) = scheduler::run_on(Owner::Background, ticks, task) {
            // The next request tries again, and `finish` does the work in any case.
            self.plan().has_task = false;
            trouble::note(self.what, &e);
            error!("{} is not written yet: {e}", self.what);
        }
    }

    /// The task: works, or waits on if there were new requests.
    fn due(self: &Arc<Self>) {
        let step = self.plan().due(self.now());
        let next = match step {
            Step::Nothing => None,
            Step::Wait(delay) => Some(delay),
            Step::Work => self.work(SLICE),
        };
        if let Some(delay) = next {
            self.schedule(delay);
        }
    }

    /// Works, no longer than the slice if there is one, and answers when to look again.
    fn work(&self, slice: Option<Duration>) -> Option<Duration> {
        let slice = slice.map(|slice| (Instant::now(), slice));
        let result = loop {
            match (self.work)() {
                Ok(true) if slice.is_some_and(|(start, slice)| start.elapsed() >= slice) => {
                    let next = self.plan().paused(self.now());
                    self.ended.notify_all();
                    return next;
                }
                Ok(true) => {}
                Ok(false) => break Ok(()),
                Err(e) => break Err(e),
            }
        };
        let mut plan = self.plan();
        let had_failed = plan.failure.is_some();
        let next = plan.ended(self.now(), result.as_ref().err().cloned());
        drop(plan);
        self.ended.notify_all();
        match result {
            Err(e) if !had_failed => {
                trouble::note(self.what, &"not written");
                error!("{} cannot be written: {e}", self.what);
            }
            Ok(()) if had_failed => info!("{} is written again", self.what),
            _ => {}
        }
        next
    }
}

impl fmt::Debug for Soon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Soon").field(&self.0.what).finish()
    }
}

/// When to work, without a clock of its own: times are counted from any beginning.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each can be true with each other one"
)]
#[derive(Debug)]
struct Plan {
    wait: Wait,
    /// When to work, and until when new requests can put it off.
    asked: Option<(Duration, Duration)>,
    /// Whether a task will ask [`Plan::due`].
    has_task: bool,
    is_working: bool,
    /// Whether it goes on where it has stopped, and does not begin anew.
    is_paused: bool,
    /// Whether an additional task is on its way, for somebody who waits.
    is_hurried: bool,
    /// Why the last attempt has failed.
    failure: Option<String>,
    /// How often it has begun, and which of these was the last one that was done.
    begun: u64,
    done: u64,
    /// The latest one somebody wants to know of.
    awaited: u64,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Nothing,
    Wait(Duration),
    Work,
}

impl Plan {
    const fn new(wait: Wait) -> Self {
        Self {
            wait,
            asked: None,
            has_task: false,
            is_working: false,
            is_paused: false,
            is_hurried: false,
            failure: None,
            begun: 0,
            done: 0,
            awaited: 0,
        }
    }

    /// A request, and the number of the first work that begins after it. What has begun before may
    /// have missed the latest change.
    fn after(&mut self, now: Duration) -> (u64, Option<Duration>) {
        self.awaited = self.begun + 1;
        (self.awaited, self.ask(now))
    }

    /// The number of the work after which nothing is left of what was asked for.
    fn pending(&mut self) -> Option<u64> {
        if self.asked.is_some() {
            self.awaited = self.begun + 1;
            return Some(self.awaited);
        }
        self.is_working.then_some(self.begun)
    }

    fn passed(&self, number: u64) -> Passed {
        match &self.failure {
            _ if self.done >= number => Passed::Done,
            Some(why) => Passed::Failed(why.clone()),
            None => Passed::Waiting,
        }
    }

    /// Puts what is asked for first. Answers whether it needs a task of its own: the one there is
    /// comes later.
    fn hurry(&mut self, now: Duration) -> bool {
        let Some((at, latest)) = &mut self.asked else {
            return false;
        };
        (*at, *latest) = (now, now);
        !self.is_working && !std::mem::replace(&mut self.is_hurried, true)
    }

    /// A request. Answers when a task has to look, if there is none.
    fn ask(&mut self, now: Duration) -> Option<Duration> {
        let (at, latest) = match self.asked {
            // Until then it would fail again.
            Some(asked) if self.failure.is_some() => asked,
            Some((_, latest)) => (latest.min(now + self.wait.quiet), latest),
            None => {
                let latest = now + self.wait.most;
                (latest.min(now + self.wait.quiet), latest)
            }
        };
        self.asked = Some((at, latest));
        self.task(now)
    }

    /// The time until a new task has to look.
    fn task(&mut self, now: Duration) -> Option<Duration> {
        let (at, _) = self.asked?;
        if self.has_task || self.is_working {
            return None;
        }
        self.has_task = true;
        Some(at.saturating_sub(now))
    }

    /// What the task does.
    fn due(&mut self, now: Duration) -> Step {
        self.has_task = false;
        let Some((at, _)) = self.asked else {
            return Step::Nothing;
        };
        if at > now {
            self.task(now).map_or(Step::Nothing, Step::Wait)
        } else if self.begin_now() {
            Step::Work
        } else {
            Step::Nothing
        }
    }

    /// Whether there is work, which then begins.
    fn begin_now(&mut self) -> bool {
        if self.is_working || self.asked.is_none() {
            return false;
        }
        self.asked = None;
        self.is_working = true;
        self.is_hurried = false;
        if !std::mem::replace(&mut self.is_paused, false) {
            self.begun += 1;
        }
        true
    }

    /// The work goes on after a turn of the server. Answers when.
    fn paused(&mut self, now: Duration) -> Option<Duration> {
        self.is_working = false;
        self.is_paused = true;
        self.asked = Some((now, now));
        self.task(now)
    }

    /// The work has ended. Answers when a task has to look again.
    fn ended(&mut self, now: Duration, failure: Option<String>) -> Option<Duration> {
        self.is_working = false;
        if failure.is_some() {
            let again = now + self.wait.most;
            self.asked = Some((again, again));
        } else {
            self.done = self.begun;
            // Asked for in a pause of this work, which may have passed that place already.
            if self.awaited > self.begun && self.asked.is_none() {
                self.asked = Some((now, now));
            }
        }
        self.failure = failure;
        self.task(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn secs(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    fn plan() -> Plan {
        Plan::new(Wait {
            quiet: secs(2),
            most: secs(5),
        })
    }

    #[allow(clippy::unnecessary_wraps, reason = "as the plan takes it")]
    fn failure() -> Option<String> {
        Some("the disk is full".to_owned())
    }

    #[test]
    fn many_requests_are_one_work_after_a_quiet_while() {
        let mut plan = plan();
        assert_eq!(plan.ask(secs(10)), Some(secs(2)));
        assert_eq!(plan.ask(secs(11)), None);
        assert_eq!(plan.due(secs(12)), Step::Wait(secs(1)));
        assert_eq!(plan.due(secs(13)), Step::Work);
        assert_eq!(plan.ended(secs(13), None), None);
        assert_eq!(plan.due(secs(14)), Step::Nothing);
    }

    #[test]
    fn it_never_waits_longer_than_most() {
        let mut plan = plan();
        plan.ask(secs(0));
        for now in 1..5 {
            plan.ask(secs(now));
        }
        assert_eq!(plan.due(secs(4)), Step::Wait(secs(1)));
        assert_eq!(plan.due(secs(5)), Step::Work);
    }

    #[test]
    fn a_request_during_the_work_is_not_lost() {
        let mut plan = plan();
        plan.ask(secs(0));
        assert_eq!(plan.due(secs(2)), Step::Work);
        assert_eq!(plan.ask(secs(3)), None);
        // `finish` waits for the end and then finds the new one.
        assert!(!plan.begin_now());
        assert_eq!(plan.ended(secs(4), None), Some(secs(1)));
        assert!(plan.begin_now());
        assert_eq!(plan.ended(secs(4), None), None);
        assert_eq!(plan.due(secs(5)), Step::Nothing);
    }

    #[test]
    fn work_in_pieces_goes_on_at_once_and_ends_with_the_plugin() {
        let mut plan = plan();
        plan.ask(secs(0));
        assert_eq!(plan.due(secs(2)), Step::Work);
        assert_eq!(plan.paused(secs(2)), Some(secs(0)));
        // A request meanwhile does not put it off.
        assert_eq!(plan.ask(secs(2)), None);
        assert_eq!(plan.due(secs(2)), Step::Work);

        let left = Mutex::new(3);
        let soon = Soon::pieces("x", plan.wait, move || {
            let mut left = left.lock().unwrap();
            *left -= 1;
            if *left == 0 { Err("the end") } else { Ok(true) }
        });
        soon.0.plan().ask(secs(0));
        // Three pieces, one a turn, and the last one fails.
        for _ in 0..2 {
            assert_eq!(soon.0.plan().due(secs(9)), Step::Work);
            assert_eq!(soon.0.work(Some(secs(0))), Some(secs(0)));
            assert!(soon.0.plan().failure.is_none());
        }
        soon.finish();
        assert!(soon.0.plan().failure.is_some());
    }

    #[test]
    fn it_goes_on_after_its_task_was_dropped() {
        let soon = Soon::new("x", plan().wait, || Ok::<_, String>(()));
        soon.0.plan().ask(secs(0));
        soon.finish();
        assert!(soon.0.plan().ask(secs(1)).is_some());
    }

    #[test]
    fn a_failure_is_tried_again_and_not_sooner_when_asked() {
        let mut plan = plan();
        plan.ask(secs(0));
        plan.due(secs(2));
        assert_eq!(plan.ended(secs(2), failure()), Some(secs(5)));
        assert_eq!(plan.ask(secs(3)), None);
        assert_eq!(plan.due(secs(7)), Step::Work);
        assert_eq!(plan.ended(secs(7), None), None);
        assert!(plan.failure.is_none());
    }

    #[test]
    fn whoever_waits_hears_of_the_work_that_began_after_their_change() {
        let mut plan = plan();
        let (first, _) = plan.after(secs(0));
        assert_eq!(plan.passed(first), Passed::Waiting);
        assert_eq!(plan.due(secs(2)), Step::Work);
        // It may have missed this one.
        let (second, _) = plan.after(secs(2));
        assert_eq!(plan.ended(secs(3), None), Some(secs(1)));
        assert_eq!(plan.passed(first), Passed::Done);
        assert_eq!(plan.passed(second), Passed::Waiting);
        assert_eq!(plan.due(secs(4)), Step::Work);
        plan.ended(secs(4), failure());
        assert_eq!(plan.passed(first), Passed::Done);
        assert_eq!(
            plan.passed(second),
            Passed::Failed("the disk is full".to_owned())
        );
        assert_eq!(plan.due(secs(9)), Step::Work);
        assert_eq!(plan.ended(secs(9), None), None);
        assert_eq!(plan.passed(second), Passed::Done);
    }

    #[test]
    fn a_request_in_a_pause_gets_work_of_its_own() {
        let mut plan = plan();
        plan.ask(secs(0));
        assert_eq!(plan.due(secs(2)), Step::Work);
        plan.paused(secs(2));
        let (number, _) = plan.after(secs(2));
        assert_eq!(plan.due(secs(2)), Step::Work);
        assert_eq!(plan.ended(secs(2), None), Some(secs(0)));
        assert_eq!(plan.passed(number), Passed::Waiting);
        assert_eq!(plan.due(secs(2)), Step::Work);
        assert_eq!(plan.ended(secs(2), None), None);
        assert_eq!(plan.passed(number), Passed::Done);

        // The same when the plugin stops in the pause.
        let soon = Soon::new("x", plan.wait, || Ok::<_, String>(()));
        soon.0.plan().ask(secs(0));
        assert_eq!(soon.0.plan().due(secs(9)), Step::Work);
        soon.0.plan().paused(secs(9));
        let (number, _) = soon.0.plan().after(secs(9));
        soon.finish();
        assert_eq!(soon.0.plan().passed(number), Passed::Done);
    }

    #[test]
    fn whoever_is_in_a_hurry_gets_one_task_more() {
        let mut plan = plan();
        assert!(!plan.hurry(secs(0)));
        assert_eq!(plan.ask(secs(0)), Some(secs(2)));
        assert!(plan.hurry(secs(1)) && !plan.hurry(secs(1)));
        assert_eq!(plan.due(secs(1)), Step::Work);
        assert!(!plan.hurry(secs(1)));
        assert_eq!(plan.ended(secs(1), failure()), Some(secs(5)));
        assert!(plan.hurry(secs(2)));
        assert_eq!(plan.due(secs(2)), Step::Work);
        plan.ended(secs(2), None);
        // The task from before finds nothing.
        assert_eq!(plan.due(secs(6)), Step::Nothing);
    }
}
