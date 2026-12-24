use lutin_android_bridge::native::{
    FdInterest, NativeLooper, PhaseAlignedTimer, PollEvent, TimerClock, TimerDeadline,
};
use std::{ffi::c_void, time::Duration};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkPhaseAlignedTimer(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    std::thread::Builder::new()
        .name("phase-timer-fixture".into())
        .spawn(check_phase)
        .ok()
        .and_then(|worker| worker.join().ok())
        .map_or(1, |result| result.err().unwrap_or_default())
}

fn check_phase() -> Result<(), i32> {
    let clock = TimerClock::Monotonic;
    let interval = Duration::from_millis(10);
    let when = clock
        .now()
        .map_err(|_| 2)?
        .checked_sub(Duration::from_millis(55))
        .ok_or(2)?;
    let anchor = TimerDeadline::at(clock, when).map_err(|_| 2)?;
    let mut timer = PhaseAlignedTimer::new(anchor, interval).map_err(|_| 3)?;
    let mut looper = NativeLooper::prepare().map_err(|_| 4)?;
    let token = looper
        .register(timer.try_clone_poll_fd().map_err(|_| 4)?, FdInterest::Read)
        .map_err(|_| 4)?;
    let mut ready = false;
    for _ in 0..5 {
        if matches!(
            looper.poll_once(Duration::from_millis(100)).map_err(|_| 5)?.event,
            PollEvent::Ready { token: actual, events } if actual == token && events.readable()
        ) {
            ready = true;
            break;
        }
    }
    if !ready {
        return Err(5);
    }
    let batch = timer.read_due().map_err(|_| 6)?.ok_or(6)?;
    let count = u32::try_from(batch.expirations.get()).map_err(|_| 7)?;
    if count < 5
        || batch.latest_due.elapsed_timestamp() != when + interval * (count - 1)
        || batch.next_due.elapsed_timestamp() != when + interval * count
        || batch.next_due.clock() != clock
    {
        return Err(7);
    }
    timer.stop().map_err(|_| 8)?;
    looper.remove(token).map_err(|_| 8)?;
    if timer.read_due().map_err(|_| 8)?.is_some() {
        return Err(8);
    }
    Ok(())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkPhaseTimerCancellation(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{NativeEventCounter, PeriodicTimerWait};
    use std::num::NonZeroU64;

    fn run() -> Result<(), i32> {
        let clock = TimerClock::Monotonic;
        let interval = Duration::from_millis(10);
        let when = clock
            .now()
            .map_err(|_| 2)?
            .checked_sub(Duration::from_millis(55))
            .ok_or(2)?;
        let first = TimerDeadline::at(clock, when).map_err(|_| 3)?;
        let mut timer = PhaseAlignedTimer::new(first, interval).map_err(|_| 3)?;
        let mut looper = NativeLooper::prepare().map_err(|_| 4)?;
        let token = looper
            .register(timer.try_clone_poll_fd().map_err(|_| 4)?, FdInterest::Read)
            .map_err(|_| 4)?;
        let mut ready = false;
        for _ in 0..5 {
            if matches!(looper.poll_once(Duration::from_millis(100)).map_err(|_| 5)?.event,
                PollEvent::Ready { token: actual, events } if actual == token && events.readable())
            {
                ready = true;
                break;
            }
        }
        if !ready {
            return Err(5);
        }
        let mut cancellation = NativeEventCounter::new().map_err(|_| 6)?;
        cancellation
            .sender()
            .and_then(|sender| sender.notify(NonZeroU64::MIN))
            .map_err(|_| 6)?;
        if timer
            .wait_due_cancellable(Duration::ZERO, &cancellation)
            .map_err(|_| 7)?
            != PeriodicTimerWait::Cancelled
            || cancellation.try_take().map_err(|_| 7)? != Some(NonZeroU64::MIN)
        {
            return Err(7);
        }
        let PeriodicTimerWait::Batch(batch) = timer
            .wait_due_cancellable(Duration::ZERO, &cancellation)
            .map_err(|_| 8)?
        else {
            return Err(8);
        };
        let count = u32::try_from(batch.expirations.get()).map_err(|_| 9)?;
        if count < 5
            || batch.latest_due.elapsed_timestamp() != when + interval * (count - 1)
            || batch.next_due.elapsed_timestamp() != when + interval * count
        {
            return Err(9);
        }
        timer.stop().map_err(|_| 10)?;
        looper.remove(token).map_err(|_| 10)?;
        if timer
            .wait_due_cancellable(Duration::ZERO, &cancellation)
            .map_err(|_| 10)?
            != PeriodicTimerWait::Stopped
        {
            return Err(10);
        }
        Ok(())
    }

    std::thread::Builder::new()
        .name("phase-timer-cancel-fixture".into())
        .spawn(run)
        .ok()
        .and_then(|worker| worker.join().ok())
        .map_or(1, |result| result.err().unwrap_or_default())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkWallClockTimer(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{WallClockTimer, WallClockTimerEvent};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn run() -> Result<(), i32> {
        let mut future = WallClockTimer::at(SystemTime::now() + Duration::from_secs(60))
            .map_err(|_| 2)?;
        if future.try_read().map_err(|_| 3)? != WallClockTimerEvent::Pending {
            return Err(3);
        }
        let mut past = WallClockTimer::at(UNIX_EPOCH + Duration::from_secs(1))
            .map_err(|_| 4)?;
        let mut looper = NativeLooper::prepare().map_err(|_| 5)?;
        let token = looper
            .register(past.try_clone_poll_fd().map_err(|_| 5)?, FdInterest::Read)
            .map_err(|_| 5)?;
        let mut delivered = false;
        for _ in 0..5 {
            if matches!(
                looper.poll_once(Duration::from_millis(100)).map_err(|_| 6)?.event,
                PollEvent::Ready { token: actual, events } if actual == token && events.readable()
            ) {
                delivered = past.try_read().map_err(|_| 7)? == WallClockTimerEvent::Expired;
                break;
            }
        }
        if !delivered || past.try_read().map_err(|_| 8)? != WallClockTimerEvent::Retired {
            return Err(8);
        }
        looper.remove(token).map_err(|_| 9)?;
        Ok(())
    }

    std::thread::Builder::new()
        .name("wall-clock-timer-fixture".into())
        .spawn(run)
        .ok()
        .and_then(|worker| worker.join().ok())
        .map_or(1, |result| result.err().unwrap_or_default())
}
