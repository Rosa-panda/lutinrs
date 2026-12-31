use std::cell::Cell;

/// Adapter positions refer to the last completed layout, even when a
/// same-count refresh has already requested new row contents.
#[derive(Default)]
pub(super) struct RowLayout(Cell<bool>);

impl RowLayout {
    pub(super) fn invalidate(&self) {
        self.0.set(true);
    }

    pub(super) fn complete(&self) {
        self.0.set(false);
    }

    pub(super) fn dirty(&self) -> bool {
        self.0.get()
    }

    pub(super) fn accepts(&self, count: i32, index: u32) -> bool {
        !self.dirty() && count > 0 && index < count as u32
    }

    // Model contents are already refreshed. Invalidate every mounted list
    // even if an earlier notify returns an error or dispatches a callback.
    pub(super) fn refresh_all<T, E>(
        lists: &[T],
        layout: impl Fn(&T) -> &Self,
        mut notify: impl FnMut(&T) -> Result<(), E>,
    ) -> Result<(), E> {
        for list in lists {
            layout(list).invalidate();
        }
        for list in lists {
            notify(list)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn refreshed_rows_wait_for_layout() {
    let first = RowLayout::default();
    let second = RowLayout::default();
    assert!(first.accepts(10, 9));
    assert!(!first.accepts(10, 10));
    assert!(!first.accepts(0, 0));
    assert!(!first.accepts(-1, 0));
    // Same-count invalidation still makes both old layouts stale. A failed
    // notification must not accidentally make the old positions current.
    let mut notifications = 0;
    let failure = RowLayout::refresh_all(
        &[&first, &second],
        |row| row,
        |_| {
            notifications += 1;
            assert!(!first.accepts(10, 0));
            assert!(!second.accepts(10, 0));
            Err("notify failed")
        },
    );
    assert_eq!(failure, Err("notify failed"));
    assert_eq!(notifications, 1);
    assert!(!first.accepts(10, 0));
    assert!(!second.accepts(10, 0));
    first.complete();
    assert!(first.accepts(10, 0));
    assert!(!second.accepts(10, 0));
    first.invalidate();
    assert!(!first.accepts(10, 0));
    second.complete();
    assert!(second.accepts(10, 0));

    notifications = 0;
    RowLayout::refresh_all(&[&first, &second], |row| row, |_| {
        notifications += 1;
        assert!(!first.accepts(10, 0));
        assert!(!second.accepts(10, 0));
        Ok::<(), ()>(())
    })
    .unwrap();
    assert_eq!(notifications, 2);
}
