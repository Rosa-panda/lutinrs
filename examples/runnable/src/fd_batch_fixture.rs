use lutin_android_bridge::native::{
    app_fd_batch_channel, FdInterest, NativeLooper, PollEvent, ReceivedAppFdBatch,
};
use std::{
    ffi::c_void,
    io::{Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    time::Duration,
};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkAppFdBatch(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    std::thread::Builder::new()
        .name("fd-batch-fixture".into())
        .spawn(check_batch)
        .ok()
        .and_then(|thread| thread.join().ok())
        .map_or(1, |result| result.err().unwrap_or_default())
}

fn check_batch() -> Result<(), i32> {
    let (sender, mut receiver) = app_fd_batch_channel().map_err(|_| 2)?;
    if !matches!(
        receiver.receive().map_err(|_| 3)?,
        ReceivedAppFdBatch::WouldBlock
    ) {
        return Err(3);
    }
    let mut looper = NativeLooper::prepare().map_err(|_| 4)?;
    let fd = receiver.try_clone_poll_fd().map_err(|_| 4)?;
    let token = looper.register(fd, FdInterest::Read).map_err(|_| 4)?;
    let (first, mut peer_a) = UnixStream::pair().map_err(|_| 5)?;
    let (second, mut peer_b) = UnixStream::pair().map_err(|_| 5)?;
    sender
        .send(&[first.as_fd(), second.as_fd()])
        .map_err(|_| 6)?;
    drop((first, second, sender));
    let mut ready = false;
    for _ in 0..5 {
        if matches!(looper.poll_once(Duration::from_millis(100)).map_err(|_| 7)?.event,
            PollEvent::Ready { token: actual, events } if actual == token && events.readable())
        {
            ready = true;
            break;
        }
    }
    looper.remove(token).map_err(|_| 7)?;
    if !ready {
        return Err(7);
    }
    let ReceivedAppFdBatch::Batch(batch) = receiver.receive().map_err(|_| 8)? else {
        return Err(8);
    };
    if batch.len() != 2 {
        return Err(8);
    }
    peer_a.write_all(b"first").map_err(|_| 9)?;
    peer_b.write_all(b"later").map_err(|_| 9)?;
    for (fd, expected) in batch.into_descriptors().zip([b"first", b"later"]) {
        let mut stream = UnixStream::from(fd);
        stream
            .set_read_timeout(Some(Duration::from_millis(400)))
            .map_err(|_| 9)?;
        let mut read = [0_u8; 5];
        stream.read_exact(&mut read).map_err(|_| 9)?;
        if &read != expected {
            return Err(9);
        }
    }
    if !matches!(
        receiver.receive().map_err(|_| 10)?,
        ReceivedAppFdBatch::Closed
    ) {
        return Err(10);
    }
    Ok(())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkAppFdBatchCancellation(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{AppFdBatchWait, NativeEventCounter};
    use std::num::NonZeroU64;
    let result = (|| -> Result<(), i32> {
        let (sender, mut receiver) = app_fd_batch_channel().map_err(|_| 1)?;
        let mut signal = NativeEventCounter::new().map_err(|_| 2)?;
        let writer = signal.sender().map_err(|_| 2)?;
        let (first, _peer_a) = UnixStream::pair().map_err(|_| 3)?;
        let (second, _peer_b) = UnixStream::pair().map_err(|_| 3)?;
        sender
            .send(&[first.as_fd(), second.as_fd()])
            .map_err(|_| 4)?;
        writer.notify(NonZeroU64::MIN).map_err(|_| 5)?;
        drop((first, second, sender));
        if !matches!(
            receiver
                .receive_cancellable(Duration::ZERO, &signal)
                .map_err(|_| 6)?,
            AppFdBatchWait::Cancelled
        ) || signal.try_take().map_err(|_| 6)? != Some(NonZeroU64::MIN)
        {
            return Err(6);
        }
        let AppFdBatchWait::Batch(batch) = receiver
            .receive_cancellable(Duration::ZERO, &signal)
            .map_err(|_| 7)?
        else {
            return Err(7);
        };
        if batch.len() != 2
            || !matches!(
                receiver
                    .receive_cancellable(Duration::ZERO, &signal)
                    .map_err(|_| 8)?,
                AppFdBatchWait::Closed
            )
        {
            return Err(8);
        }
        Ok(())
    })();
    result.err().unwrap_or_default()
}
