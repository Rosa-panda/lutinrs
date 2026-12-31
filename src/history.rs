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
        if self.cursor == self.limit {
            // Reuse the occupied ring slot instead of temporarily growing the
            // queue beyond its limit. Retain the evicted value until the new
            // current snapshot is installed: its Drop is caller-defined.
            let evicted = self.states.pop_front();
            self.states.push_back(next);
            drop(evicted);
        } else {
            self.states.push_back(next);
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

#[cfg(test)]
#[test]
fn full_history_commit_reuses_capacity_without_extra_growth() {
    for limit in [0, 1, 3, 7, 31, 32, 63, 127] {
        let mut history = EditHistory::new(0, limit);
        for value in 1..=limit {
            history.commit(value);
        }
        let capacity = history.states.capacity();
        for value in limit + 1..=limit + 5 {
            history.commit(value);
            assert_eq!(history.states.capacity(), capacity, "limit {limit}");
            assert_eq!(history.states.len(), limit + 1);
            assert_eq!(*history.current(), value);
        }
    }
}

#[cfg(test)]
#[test]
fn bounded_history_matches_reference_for_edits_undo_and_redo() {
    for limit in 0..=7 {
        for mut actions in 0..3_usize.pow(8) {
            let mut history = EditHistory::new(0, limit);
            let mut reference = vec![0];
            let mut cursor = 0;
            for value in 1..=8 {
                match actions % 3 {
                    0 => {
                        history.commit(value);
                        reference.truncate(cursor + 1);
                        reference.push(value);
                        if reference.len() > limit + 1 {
                            reference.remove(0);
                        } else {
                            cursor += 1;
                        }
                    }
                    1 => {
                        let expected = cursor != 0;
                        assert_eq!(history.undo(), expected);
                        if expected { cursor -= 1; }
                    }
                    _ => {
                        let expected = cursor + 1 < reference.len();
                        assert_eq!(history.redo(), expected);
                        if expected { cursor += 1; }
                    }
                }
                actions /= 3;
                assert_eq!(*history.current(), reference[cursor]);
                assert_eq!(history.can_undo(), cursor != 0);
                assert_eq!(history.can_redo(), cursor + 1 < reference.len());
            }
        }
    }
}

#[cfg(test)]
#[test]
fn eviction_drop_panic_keeps_new_current_and_valid_history() {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    struct Snapshot { id: usize, panic_on_drop: bool }
    impl Drop for Snapshot {
        fn drop(&mut self) {
            assert!(!self.panic_on_drop, "expected eviction panic");
        }
    }

    for limit in [0, 1, 3] {
        let mut history = EditHistory::new(Snapshot { id: 0, panic_on_drop: true }, limit);
        for id in 1..=limit {
            history.commit(Snapshot { id, panic_on_drop: false });
        }
        let next = limit + 1;
        let result = catch_unwind(AssertUnwindSafe(|| {
            history.commit(Snapshot { id: next, panic_on_drop: false });
        }));
        assert!(result.is_err());
        assert_eq!(history.current().id, next);
        assert!(!history.can_redo());
        for id in (1..next).rev() {
            assert!(history.undo());
            assert_eq!(history.current().id, id);
        }
        assert!(!history.undo());
        for id in 2..=next {
            assert!(history.redo());
            assert_eq!(history.current().id, id);
        }
        assert!(!history.redo());
        history.commit(Snapshot { id: next + 1, panic_on_drop: false });
        assert_eq!(history.current().id, next + 1);
    }
}
