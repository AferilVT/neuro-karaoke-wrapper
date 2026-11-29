//! Which list covers to request and which to drop. Decoded covers are held least recently
//! displayed first within a byte budget (never fewer than `min_held`, so everything on screen
//! stays put); evicted or cleared covers become requestable again (usually an ImageCache hit).
use std::collections::VecDeque;
use std::ops::Range;

pub struct CoverSlots {
    /// Image generation each item was last requested in (`None`: never, or dropped since).
    requested: Vec<Option<u64>>,
    /// Whether each item currently holds a decoded cover.
    is_held: Vec<bool>,
    /// (index, bytes) of covers held, least recently displayed first.
    held: VecDeque<(usize, usize)>,
    held_bytes: usize,
    budget: usize,
    min_held: usize,
}

impl CoverSlots {
    pub fn new(len: usize, budget_bytes: usize, min_held: usize) -> Self {
        Self { requested: vec![None; len], is_held: vec![false; len], held: VecDeque::new(), held_bytes: 0, budget: budget_bytes, min_held }
    }

    /// Whether to request `index` now, in image `generation`: true unless it holds a cover or
    /// was already requested in this generation. A request from an older generation counts as
    /// dropped (every view change retires queued jobs and bumps the generation).
    pub fn should_request(&mut self, index: usize, generation: u64) -> bool {
        if index >= self.requested.len() || self.is_held[index] {
            return false;
        }
        match self.requested[index] {
            Some(g) if g >= generation => false,
            _ => {
                self.requested[index] = Some(generation);
                true
            }
        }
    }

    /// Records a decoded cover; returns the indices whose covers must now be dropped.
    pub fn on_loaded(&mut self, index: usize, bytes: usize) -> Vec<usize> {
        if index >= self.requested.len() {
            return Vec::new();
        }
        if let Some(pos) = self.held.iter().position(|&(i, _)| i == index) {
            self.held_bytes -= self.held.remove(pos).map_or(0, |(_, b)| b);
        }
        self.held.push_back((index, bytes));
        self.held_bytes += bytes;
        self.is_held[index] = true;
        let mut evicted = Vec::new();
        while self.held_bytes > self.budget && self.held.len() > self.min_held {
            let Some((old, b)) = self.held.pop_front() else { break };
            self.held_bytes -= b;
            self.requested[old] = None;
            self.is_held[old] = false;
            evicted.push(old);
        }
        evicted
    }

    /// Adds `n` more (not yet requested) items at the end, e.g. a newly loaded page.
    pub fn grow(&mut self, n: usize) {
        self.requested.extend(std::iter::repeat_n(None, n));
        self.is_held.extend(std::iter::repeat_n(false, n));
    }

    /// Marks covers in `range` as just displayed.
    pub fn touch(&mut self, range: Range<usize>) {
        for i in range {
            if let Some(pos) = self.held.iter().position(|&(j, _)| j == i) {
                if let Some(e) = self.held.remove(pos) {
                    self.held.push_back(e);
                }
            }
        }
    }

    /// Drops everything (screen left); returns the indices that held a cover.
    pub fn clear(&mut self) -> Vec<usize> {
        self.requested.iter_mut().for_each(|r| *r = None);
        self.is_held.iter_mut().for_each(|h| *h = false);
        self.held_bytes = 0;
        self.held.drain(..).map(|(i, _)| i).collect()
    }
}
