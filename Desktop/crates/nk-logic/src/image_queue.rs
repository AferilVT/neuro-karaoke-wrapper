//! Cover download queue: newest first (the rows on screen now), and jobs from screens or lists
//! already left (older generations) are dropped instead of downloaded.
use std::sync::{Condvar, Mutex};

pub struct JobQueue<T> {
    inner: Mutex<Inner<T>>,
    ready: Condvar,
}

struct Inner<T> {
    jobs: Vec<(u64, T)>,
    min_gen: u64,
}

impl<T> Default for JobQueue<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> JobQueue<T> {
    pub fn new() -> Self {
        Self { inner: Mutex::new(Inner { jobs: Vec::new(), min_gen: 0 }), ready: Condvar::new() }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner<T>> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Queues `job`; a job from an already retired generation is dropped.
    pub fn push(&self, job: T, generation: u64) {
        let mut g = self.lock();
        if generation < g.min_gen {
            return;
        }
        g.jobs.push((generation, job));
        drop(g);
        self.ready.notify_one();
    }

    /// Waits for a job; the most recently pushed comes out first.
    pub fn pop_blocking(&self) -> T {
        let mut g = self.lock();
        loop {
            if let Some((_, job)) = g.jobs.pop() {
                return job;
            }
            g = self.ready.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Drops queued jobs older than `generation`, and any pushed later with an older one.
    pub fn retire_below(&self, generation: u64) {
        let mut g = self.lock();
        g.min_gen = g.min_gen.max(generation);
        let min = g.min_gen;
        g.jobs.retain(|(gen, _)| *gen >= min);
    }

    /// False once `generation` was retired (workers re-check before downloading).
    pub fn is_live(&self, generation: u64) -> bool {
        generation >= self.lock().min_gen
    }

    pub fn len(&self) -> usize {
        self.lock().jobs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
