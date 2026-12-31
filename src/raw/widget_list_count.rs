//! App-owned ListView count changes. Commit the declarative count only
//! after Android accepted the notification; a partial native update is
//! never mistaken for a completed patch.
use std::cell::Cell;

pub(super) fn update_list_count<E>(
    count: &Cell<i32>,
    jump: &Cell<Option<u32>>,
    requested: u32,
    first_visible: impl FnOnce() -> Result<u32, E>,
    invalidate: impl FnOnce(),
    notify: impl FnOnce() -> Result<(), E>,
    commit: impl FnOnce(u32),
) -> Result<(), E> {
    let next = requested.min(i32::MAX as u32);
    let old = count.get() as u32;
    // Read any required native anchor before changing the model. A failed
    // position query cannot leave half a count update behind.
    let next_jump = if next == 0 {
        None
    } else if let Some(index) = jump.get() {
        Some(index.min(next - 1))
    } else if next < old && first_visible()? >= next {
        Some(next - 1)
    } else {
        None
    };
    count.set(next as i32);
    invalidate();
    jump.set(next_jump);
    notify()?;
    commit(next);
    Ok(())
}

#[cfg(test)]
#[test]
fn count_update_only_commits_after_notification_and_preserves_anchor_rules() {
    let count = Cell::new(10);
    let jump = Cell::new(None);
    let dirty = Cell::new(false);
    let committed = Cell::new(None);
    let notify_count = Cell::new(0);
    let failure = update_list_count(
        &count, &jump, 3,
        || Err("position failed"),
        || panic!("invalidated before anchor read"),
        || panic!("notified before anchor read"),
        |_| panic!("committed after error"),
    );
    assert_eq!(failure, Err("position failed"));
    assert_eq!(count.get(), 10);
    assert_eq!(jump.get(), None);
    assert!(!dirty.get());

    let failure = update_list_count(
        &count, &jump, 3,
        || Ok(8),
        || dirty.set(true),
        || {
            notify_count.set(notify_count.get() + 1);
            assert_eq!(count.get(), 3);
            assert_eq!(jump.get(), Some(2));
            assert!(dirty.get());
            Err("notify failed")
        },
        |_| panic!("must not commit a failed notify"),
    );
    assert_eq!(failure, Err("notify failed"));
    assert_eq!(committed.get(), None);

    update_list_count(
        &count, &jump, 2,
        || panic!("existing jump does not require a position query"),
        || dirty.set(true),
        || {
            notify_count.set(notify_count.get() + 1);
            assert!(dirty.get());
            assert_eq!(jump.get(), Some(1));
            Ok::<(), ()>(())
        },
        |next| committed.set(Some(next)),
    ).unwrap();
    assert_eq!(committed.get(), Some(2));

    update_list_count(
        &count, &jump, 0,
        || panic!("zero count does not require a position query"),
        || dirty.set(true),
        || {
            assert_eq!(jump.get(), None);
            Ok::<(), ()>(())
        },
        |next| committed.set(Some(next)),
    ).unwrap();
    assert_eq!(committed.get(), Some(0));

    update_list_count(
        &count, &jump, u32::MAX,
        || panic!("growth does not require a position query"),
        || dirty.set(true),
        || Ok::<(), ()>(()),
        |next| committed.set(Some(next)),
    ).unwrap();
    assert_eq!(count.get(), i32::MAX);
    assert_eq!(committed.get(), Some(i32::MAX as u32));
    assert_eq!(notify_count.get(), 2);
}
