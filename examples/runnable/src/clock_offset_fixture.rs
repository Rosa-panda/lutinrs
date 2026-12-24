use lutin_android_bridge::native::{ClockOffsetChange, NativeClockCorrelation};
use std::{ffi::c_void, time::Duration};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkClockOffsetChange(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    let window = Duration::from_millis(250);
    let Ok(before) = NativeClockCorrelation::sample(window) else {
        return 1;
    };
    let Ok(after) = NativeClockCorrelation::sample(window) else {
        return 2;
    };
    if before.offset_change_since(before)
        != (ClockOffsetChange::Overlapping {
            at_most: before.uncertainty(),
        })
    {
        return 3;
    }
    match after.offset_change_since(before) {
        ClockOffsetChange::Overlapping { .. } => 0,
        ClockOffsetChange::Advanced { at_least, at_most }
            if !at_least.is_zero() && at_least <= at_most =>
        {
            0
        }
        _ => 4,
    }
}
