//! Queue behaviour: order walk, repeat modes, shuffle. Pure logic, no IO,
//! shared as the behaviour spec with the Kotlin app.

/// What happens when the queue walk runs past the last (or before the
/// first) item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// Play order over a list of items the caller owns by index. `position`
/// indexes `items` (not the shuffled order) so seek-back and UI highlight
/// stay stable.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueueModel {
    pub position: Option<usize>,
    pub repeat: Repeat,
    pub shuffle: bool,
    order: Vec<usize>,
}

impl QueueModel {
    pub fn new(len: usize) -> Self {
        let mut q = Self {
            position: None,
            repeat: Repeat::Off,
            shuffle: false,
            order: (0..len).collect(),
        };
        q.position = if len > 0 { Some(0) } else { None };
        q
    }

    /// Replace the items; keep the position if the song still exists.
    pub fn set_len(&mut self, len: usize) {
        let current = self.position.take().filter(|p| *p < len);
        self.order = (0..len).collect();
        self.rebuild_order();
        self.position = current.or(if len > 0 { Some(0) } else { None });
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn set_repeat(&mut self, repeat: Repeat) {
        self.repeat = repeat;
    }

    /// Toggle shuffle. Enabling reshuffles the play order but keeps the
    /// current song first so playback does not jump.
    pub fn set_shuffle(&mut self, shuffle: bool, seed: u64) {
        self.shuffle = shuffle;
        self.rebuild_order_with(seed);
        if shuffle
            && let Some(p) = self.position
            && let Some(at) = self.order.iter().position(|i| *i == p)
        {
            // rotate the shuffled order so `position` lands first
            self.order.rotate_left(at);
        }
    }

    fn rebuild_order(&mut self) {
        self.rebuild_order_with(0x2545F4914F6CDD1D);
    }

    fn rebuild_order_with(&mut self, seed: u64) {
        let mut order: Vec<usize> = (0..self.order.len()).collect();
        if self.shuffle {
            // xorshift64* in-place Fisher-Yates: deterministic per seed,
            // no rng dependency in a logic crate
            let mut s = seed | 1;
            let mut rand = move || {
                s ^= s >> 12;
                s ^= s << 25;
                s ^= s >> 27;
                s.wrapping_mul(0x2545F4914F6CDD1D)
            };
            for i in (1..order.len()).rev() {
                let j = (rand() % (i as u64 + 1)) as usize;
                order.swap(i, j);
            }
        }
        self.order = order;
    }

    /// The play index (into the caller's items) at `steps` from now.
    /// Repeat::One always returns the current item. Returns None at the
    /// ends when repeat is Off.
    pub fn peek(&self, steps: isize) -> Option<usize> {
        let pos = self.position?;
        if self.repeat == Repeat::One && steps != 0 {
            return Some(pos);
        }
        let at = self.order.iter().position(|i| *i == pos)?;
        let target = at as isize + steps;
        let last = self.order.len() as isize - 1;
        let wrapped = match self.repeat {
            Repeat::All => target.rem_euclid(self.order.len() as isize),
            _ if target < 0 || target > last => return None,
            _ => target,
        };
        self.order.get(wrapped as usize).copied()
    }

    /// Advance and update the position. Returns the new play index.
    pub fn advance(&mut self) -> Option<usize> {
        let next = self.peek(1)?;
        self.position = Some(next);
        Some(next)
    }

    /// Go back and update the position. Returns the new play index.
    pub fn back(&mut self) -> Option<usize> {
        let prev = self.peek(-1)?;
        self.position = Some(prev);
        Some(prev)
    }

    /// Jump to an item (by play index in the caller's items).
    pub fn jump(&mut self, index: usize) -> bool {
        if index < self.order.len() && self.order.contains(&index) {
            self.position = Some(index);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_walk_then_stop() {
        let mut q = QueueModel::new(3);
        assert_eq!(q.position, Some(0));
        assert_eq!(q.advance(), Some(1));
        assert_eq!(q.advance(), Some(2));
        assert_eq!(q.advance(), None, "repeat off stops at the end");
        assert_eq!(q.back(), Some(1));
        q.jump(0);
        assert_eq!(q.back(), None, "repeat off stops at the start");
    }

    #[test]
    fn repeat_all_wraps() {
        let mut q = QueueModel::new(3);
        q.set_repeat(Repeat::All);
        q.jump(2);
        assert_eq!(q.advance(), Some(0), "wraps to the start");
        assert_eq!(q.back(), Some(2), "wraps back to the end");
    }

    #[test]
    fn repeat_one_stays() {
        let mut q = QueueModel::new(3);
        q.set_repeat(Repeat::One);
        assert_eq!(q.advance(), Some(0));
        assert_eq!(q.advance(), Some(0));
    }

    #[test]
    fn empty_queue_walks_nowhere() {
        let mut q = QueueModel::new(0);
        assert!(q.is_empty());
        assert_eq!(q.advance(), None);
        assert_eq!(q.back(), None);
    }

    #[test]
    fn shuffle_keeps_every_item_and_starts_at_current() {
        let mut q = QueueModel::new(6);
        q.jump(3);
        q.set_shuffle(true, 42);
        assert_eq!(q.position, Some(3), "current song stays first");
        let mut walked = vec![q.position.unwrap()];
        for _ in 0..5 {
            walked.push(q.advance().unwrap());
        }
        assert_eq!(q.advance(), None, "shuffle still ends without repeat");
        walked.sort_unstable();
        walked.dedup();
        assert_eq!(walked.len(), 6, "every item played exactly once");
    }

    #[test]
    fn shuffle_seed_changes_order() {
        let mut a = QueueModel::new(10);
        a.set_shuffle(true, 1);
        let mut b = QueueModel::new(10);
        b.set_shuffle(true, 2);
        let oa: Vec<usize> = a.order.clone();
        let ob: Vec<usize> = b.order.clone();
        assert_ne!(oa, ob, "different seeds give different orders");
    }

    #[test]
    fn set_len_keeps_position_for_surviving_item() {
        let mut q = QueueModel::new(5);
        q.jump(2);
        q.set_len(3);
        assert_eq!(q.position, Some(2));
        assert_eq!(q.len(), 3);
    }
}
