//! Bounded undo and redo for document snapshots.

use std::collections::VecDeque;

/// Keeps the current state and at most `limit` other snapshots, without cloning them.
///
/// Keep large immutable assets separate or share them by `Arc`. Commit a completed
/// gesture, not its individual pointer events. The limit bounds entries, not bytes.
///
/// ```
/// use lutin_android_bridge::history::EditHistory;
/// let mut clip = EditHistory::new(0..48000, 32);
/// clip.commit(100..24000);
/// assert!(clip.undo());
/// assert_eq!(clip.current(), &(0..48000));
/// assert!(clip.redo());
/// ```
#[derive(Debug)]
pub struct EditHistory<T> {
    states: VecDeque<T>,
    cursor: usize,
    limit: usize,
}

impl<T> EditHistory<T> {
    /// A zero limit retains only the current state. Storage grows on demand.
    pub fn new(initial: T, limit: usize) -> Self {
        Self {
            states: VecDeque::from([initial]),
            cursor: 0,
            limit,
        }
    }

    pub fn current(&self) -> &T {
        &self.states[self.cursor]
    }

    /// Replace the current state, dropping the redo branch and evicting the
    /// oldest snapshot if needed. Every call records a step, even for equal values.
    pub fn commit(&mut self, next: T) {
        self.states.truncate(self.cursor + 1);
        self.states.push_back(next);
        if self.cursor == self.limit {
            self.states.pop_front();
        } else {
            self.cursor += 1;
        }
    }

    pub fn can_undo(&self) -> bool {
        self.cursor != 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.states.len()
    }

    /// Return false without changing the state at the oldest retained step.
    pub fn undo(&mut self) -> bool {
        if !self.can_undo() {
            return false;
        }
        self.cursor -= 1;
        true
    }

    /// Return false without changing the state at the newest step.
    pub fn redo(&mut self) -> bool {
        if !self.can_redo() {
            return false;
        }
        self.cursor += 1;
        true
    }
}

#[cfg(test)]
#[test]
fn eviction_and_branching_do_not_resurrect_old_edits() {
    let mut h = EditHistory::new(0, 2);
    for n in 1..=3 {
        h.commit(n);
    }
    assert!(h.undo() && h.undo() && !h.undo());
    assert_eq!(*h.current(), 1);
    assert!(h.redo());
    h.commit(4);
    assert!(!h.redo());
    assert!(h.undo());
    assert_eq!(*h.current(), 2);
    let mut single = EditHistory::new(0, 0);
    single.commit(1);
    assert_eq!(*single.current(), 1);
    assert!(!single.undo() && !single.redo());
}
