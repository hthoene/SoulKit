//! Work in the background for plugins with a stream of jobs: urgent ones first, and always a
//! worker free for them. For a job now and then `scheduler::run_async` of the SDK is enough.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use soulshale_plugin::{error, scheduler};

use crate::target::SLICE;
use crate::trouble;

type Work = dyn FnOnce(&mut Turn) -> Option<Job> + Send;

/// A job. What is left of it when its time is over is another one.
struct Job(Box<Work>);

/// The time a worker has before the server gets its turn. The native build never looks at the
/// clock.
struct Turn {
    /// When it began and when its last piece ended.
    times: Option<[Instant; 2]>,
}

/// The background workers. Clones share them. They are tasks of the server, not threads, and
/// there are none without work.
///
/// ```no_run
/// use soulkit_server::{Background, target};
///
/// let background = Background::new(target::default_workers());
/// background.run(false, || { /* compute an edit */ });
/// background.run(true, || { /* save what a player waits for */ });
/// ```
#[derive(Clone)]
pub struct Background(Arc<Shared>);

struct Shared {
    workers: usize,
    queue: Mutex<Queue>,
}

#[derive(Default)]
struct Queue {
    urgent: VecDeque<Job>,
    others: VecDeque<Job>,
    /// Workers at work, and how many of them have a job that is not urgent.
    busy: usize,
    busy_with_others: usize,
}

impl Background {
    /// At most so many workers at once.
    pub fn new(workers: usize) -> Self {
        Self(Arc::new(Shared {
            workers: workers.max(1),
            queue: Mutex::default(),
        }))
    }

    /// The number of workers.
    pub fn workers(&self) -> usize {
        self.0.workers
    }

    /// Runs a job as soon as a worker is free, urgent ones before all others.
    pub fn run(&self, urgent: bool, job: impl FnOnce() + Send + 'static) {
        self.add(urgent, Job::whole(job));
    }

    /// The same for a long job that comes in pieces: `job` does the next one and answers whether
    /// there are more. It gets the nanoseconds that its last piece took, 0 for the first one and
    /// always in the native build, which does all of them at once. In the sandbox, where the
    /// worlds wait meanwhile, the server gets a turn every few milliseconds, and urgent jobs go
    /// between; the pieces should be shorter than that.
    pub fn run_pieces(&self, urgent: bool, job: impl FnMut(u64) -> bool + Send + 'static) {
        self.add(urgent, Job::pieces(job, 0));
    }

    /// In the sandbox, does a part of the waiting work on this thread, urgent jobs first, and
    /// answers whether there was any. There no worker runs while a call into the plugin does, so
    /// whoever waits for a job within a call has to help. In the native build it does nothing and
    /// answers `false`.
    pub fn help(&self) -> bool {
        SLICE.is_some() && self.work_here()
    }

    /// The same in both builds. For `disable`, as long as it waits for jobs: the server starts no
    /// task of a plugin that is being switched off, so no worker would come for them.
    pub fn work_here(&self) -> bool {
        let mut queue = self.queue();
        let (job, urgent) = match queue.urgent.pop_front() {
            Some(job) => (job, true),
            None => match queue.others.pop_front() {
                Some(job) => (job, false),
                None => return false,
            },
        };
        drop(queue);
        if let Some(rest) = job.0(&mut Turn::new()) {
            self.queue().put_back(rest, urgent);
        }
        true
    }

    fn add(&self, urgent: bool, job: Job) {
        let mut queue = self.queue();
        if urgent {
            queue.urgent.push_back(job);
        } else {
            queue.others.push_back(job);
        }
        let start = queue.busy < self.0.workers && queue.has_work(self.0.workers);
        if start {
            queue.busy += 1;
        }
        drop(queue);
        if start {
            self.start_worker();
        }
    }

    fn start_worker(&self) {
        let this = self.clone();
        if let Err(e) = scheduler::run_async(move || this.work()) {
            self.queue().busy -= 1;
            trouble::note("background work", &e);
            error!("background work does not start: {e}");
        }
    }

    /// A worker: runs jobs until there are none or its turn is over.
    fn work(&self) {
        let mut turn = Turn::new();
        while !turn.is_over() {
            let mut queue = self.queue();
            let Some((job, urgent)) = queue.take(self.0.workers) else {
                queue.busy -= 1;
                return;
            };
            drop(queue);
            let rest = job.0(&mut turn);
            if rest.is_some() || !urgent {
                let mut queue = self.queue();
                queue.busy_with_others -= usize::from(!urgent);
                if let Some(rest) = rest {
                    queue.put_back(rest, urgent);
                }
            }
        }
        self.start_worker();
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.0.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Job {
    fn whole(job: impl FnOnce() + Send + 'static) -> Self {
        Self(Box::new(|turn| {
            job();
            turn.lap();
            None
        }))
    }

    fn pieces(mut job: impl FnMut(u64) -> bool + Send + 'static, mut took_ns: u64) -> Self {
        Self(Box::new(move |turn| {
            while job(took_ns) {
                took_ns = turn.lap();
                if turn.is_over() {
                    return Some(Self::pieces(job, took_ns));
                }
            }
            turn.lap();
            None
        }))
    }
}

impl Turn {
    fn new() -> Self {
        Self {
            times: SLICE.map(|_| [Instant::now(); 2]),
        }
    }

    /// The nanoseconds since the last piece ended, or 0 if nobody counts.
    fn lap(&mut self) -> u64 {
        let Some([_, last]) = &mut self.times else {
            return 0;
        };
        let now = Instant::now();
        let took = now.duration_since(std::mem::replace(last, now));
        u64::try_from(took.as_nanos()).unwrap_or(u64::MAX)
    }

    /// Whether the time was over when the last piece ended.
    fn is_over(&self) -> bool {
        let times = SLICE.zip(self.times);
        times.is_some_and(|(slice, [start, last])| last.duration_since(start) >= slice)
    }
}

impl Queue {
    /// The rest of a job goes before those that have not begun.
    fn put_back(&mut self, rest: Job, urgent: bool) {
        if urgent {
            self.urgent.push_front(rest);
        } else {
            self.others.push_front(rest);
        }
    }

    /// With several workers one never takes a job that is not urgent.
    fn others_allowed(&self, workers: usize) -> bool {
        self.busy_with_others < workers.saturating_sub(1).max(1)
    }

    fn has_work(&self, workers: usize) -> bool {
        !self.urgent.is_empty() || !self.others.is_empty() && self.others_allowed(workers)
    }

    fn take(&mut self, workers: usize) -> Option<(Job, bool)> {
        if let Some(job) = self.urgent.pop_front() {
            return Some((job, true));
        }
        if !self.others_allowed(workers) {
            return None;
        }
        let job = self.others.pop_front()?;
        self.busy_with_others += 1;
        Some((job, false))
    }
}

impl fmt::Debug for Background {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Background")
            .field("workers", &self.0.workers)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urgent_jobs_go_first_and_keep_a_worker() {
        let mut queue = Queue::default();
        for _ in 0..3 {
            queue.others.push_back(Job::whole(|| {}));
        }
        queue.urgent.push_back(Job::whole(|| {}));
        let mut taken = || queue.take(3).map(|(_, urgent)| urgent);
        assert_eq!(
            [taken(), taken(), taken()],
            [Some(true), Some(false), Some(false)]
        );
        // The third worker waits for an urgent one.
        assert_eq!(taken(), None);
        assert!(!queue.has_work(3) && queue.has_work(4));
        // A single worker takes both kinds.
        queue.busy_with_others = 0;
        assert!(queue.has_work(1) && queue.take(1).is_some());
    }

    #[test]
    fn the_rest_of_a_job_goes_on_where_it_was() {
        let (sender, pieces) = std::sync::mpsc::channel();
        let mut left = 3;
        let job = Job::pieces(
            move |took_ns| {
                let _ = sender.send(took_ns);
                left -= 1;
                left > 0
            },
            0,
        );
        // A turn that is over from the start: every piece is the last one.
        let long_ago = || Instant::now().checked_sub(std::time::Duration::from_secs(1));
        let mut rest = Some(job);
        let mut turns = 0;
        while let Some(job) = rest {
            let start = long_ago().unwrap();
            let mut turn = Turn {
                times: Some([start; 2]),
            };
            rest = job.0(&mut turn);
            assert!(SLICE.is_none() || turn.is_over());
            turns += 1;
        }
        // The native build does all at once.
        assert_eq!(turns, if SLICE.is_some() { 3 } else { 1 });
        let pieces: Vec<u64> = pieces.iter().collect();
        assert_eq!(pieces.len(), 3);
        assert!(pieces[0] == 0 && pieces[1] >= 1_000_000_000);

        let mut queue = Queue::default();
        queue.others.push_back(Job::whole(|| {}));
        queue.put_back(Job::pieces(|_| false, 7), false);
        assert_eq!(queue.others.len(), 2);
    }
}
