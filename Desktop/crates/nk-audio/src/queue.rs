//! Ordering, shuffle and repeat. Keeps the original item order and, when shuffled, a separate
//! play order (indices into `items`). Ported from DesktopNative PlaybackQueue.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    One,
    All,
}

pub struct Queue<T> {
    items: Vec<T>,
    /// Indices into `items`, in play order.
    order: Vec<usize>,
    /// Position within `order` (not within `items`).
    pos: Option<usize>,
    shuffle: bool,
    repeat: RepeatMode,
    rng: u64,
}

impl<T> Queue<T> {
    pub fn new(seed: u64) -> Self {
        Self { items: Vec::new(), order: Vec::new(), pos: None, shuffle: false, repeat: RepeatMode::Off, rng: seed | 1 }
    }

    pub fn items(&self) -> &[T] {
        &self.items
    }

    /// Edit items in place (e.g. late-arriving metadata); order and position are unchanged.
    pub fn items_mut(&mut self) -> &mut [T] {
        &mut self.items
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    pub fn set_repeat(&mut self, mode: RepeatMode) {
        self.repeat = mode;
    }

    pub fn current_index(&self) -> Option<usize> {
        self.pos.and_then(|p| self.order.get(p).copied())
    }

    pub fn current(&self) -> Option<&T> {
        self.current_index().and_then(|i| self.items.get(i))
    }

    pub fn set_items(&mut self, items: Vec<T>, start: usize) {
        self.items = items;
        if self.items.is_empty() {
            self.order.clear();
            self.pos = None;
            return;
        }
        let start = start.min(self.items.len() - 1);
        self.build_order(start);
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if self.shuffle == on {
            return;
        }
        self.shuffle = on;
        if let Some(current) = self.current_index() {
            self.build_order(current);
        }
    }

    pub fn next(&mut self) -> Option<&T> {
        let pos = self.pos?;
        match self.repeat {
            RepeatMode::One => {}
            _ if pos + 1 < self.order.len() => self.pos = Some(pos + 1),
            RepeatMode::All => self.pos = Some(0),
            RepeatMode::Off => return None,
        }
        self.current()
    }

    pub fn previous(&mut self) -> Option<&T> {
        let pos = self.pos?;
        match self.repeat {
            RepeatMode::One => {}
            _ if pos > 0 => self.pos = Some(pos - 1),
            RepeatMode::All => self.pos = Some(self.order.len() - 1),
            RepeatMode::Off => return None,
        }
        self.current()
    }

    pub fn jump_to(&mut self, index: usize) -> Option<&T> {
        let p = self.order.iter().position(|&i| i == index)?;
        self.pos = Some(p);
        self.current()
    }

    /// Item indices still to play after the current one, in play order (no Repeat-all wrap).
    pub fn upcoming(&self) -> Vec<usize> {
        self.pos.map_or_else(Vec::new, |p| self.order[p + 1..].to_vec())
    }

    /// Plays `item` right after the current one; returns its item index. An empty queue makes it
    /// the current item.
    pub fn insert_next(&mut self, item: T) -> usize {
        let Some(pos) = self.pos else { return self.seed(item) };
        let at = self.order[pos] + 1;
        self.items.insert(at, item);
        for i in &mut self.order {
            if *i >= at {
                *i += 1;
            }
        }
        self.order.insert(pos + 1, at);
        at
    }

    /// Plays `item` after everything else; returns its item index.
    pub fn push(&mut self, item: T) -> usize {
        if self.pos.is_none() {
            return self.seed(item);
        }
        self.items.push(item);
        self.order.push(self.items.len() - 1);
        self.items.len() - 1
    }

    /// Drops the item at `index`. The current item can't be removed.
    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.items.len() || self.current_index() == Some(index) {
            return false;
        }
        let Some(op) = self.order.iter().position(|&i| i == index) else { return false };
        self.items.remove(index);
        self.order.remove(op);
        for i in &mut self.order {
            if *i > index {
                *i -= 1;
            }
        }
        if let Some(p) = self.pos.filter(|&p| op < p) {
            self.pos = Some(p - 1);
        }
        true
    }

    /// Moves an upcoming entry (`from`, `to` are positions in `upcoming()`).
    pub fn move_upcoming(&mut self, from: usize, to: usize) -> bool {
        let Some(p) = self.pos else { return false };
        let n = self.order.len() - p - 1;
        if from >= n || to >= n {
            return false;
        }
        let (a, b) = (p + 1 + from, p + 1 + to);
        if self.shuffle {
            let v = self.order.remove(a);
            self.order.insert(b, v);
        } else {
            // Unshuffled play order is the item order: move the item itself, so turning shuffle
            // on and off again keeps the move.
            let it = self.items.remove(a);
            self.items.insert(b, it);
        }
        true
    }

    /// Drops everything after the current item; what already played stays.
    pub fn clear_upcoming(&mut self) {
        let mut up = self.upcoming();
        up.sort_unstable_by(|a, b| b.cmp(a));
        for i in up {
            self.remove(i);
        }
    }

    fn seed(&mut self, item: T) -> usize {
        self.items = vec![item];
        self.order = vec![0];
        self.pos = Some(0);
        0
    }

    fn build_order(&mut self, current: usize) {
        if self.shuffle {
            let mut rest: Vec<usize> = (0..self.items.len()).filter(|&i| i != current).collect();
            // Fisher–Yates with a small xorshift; no `rand` dependency.
            for i in (1..rest.len()).rev() {
                let j = (self.next_rand() % (i as u64 + 1)) as usize;
                rest.swap(i, j);
            }
            self.order = std::iter::once(current).chain(rest).collect();
            self.pos = Some(0);
        } else {
            self.order = (0..self.items.len()).collect();
            self.pos = Some(current);
        }
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }
}
