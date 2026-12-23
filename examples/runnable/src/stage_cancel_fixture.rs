use lutin_android_bridge::{
    native::{AtomicAppFile, CancellableStagedPipe, NativeEventCounter},
    raw::Env,
};
use std::{
    ffi::{c_void, OsStr},
    fs::{self, File},
    io::{self, Write},
    num::NonZeroU64,
    path::PathBuf,
    ptr::NonNull,
    time::Duration,
};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkCancellableStage(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
) -> i32 {
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context)) else {
        return 1;
    };
    let Ok(path) = (unsafe { env.app_cache_dir(context) }) else {
        return 2;
    };
    std::thread::Builder::new()
        .spawn(move || run_fixture(path))
        .ok()
        .and_then(|worker| worker.join().ok())
        .map_or(3, |result| result.err().unwrap_or_default())
}

fn run_fixture(cache: PathBuf) -> Result<(), i32> {
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("published"));
            let _ = fs::remove_dir(&self.0);
        }
    }
    let path = cache.join(format!("lutinrs-stage-cancel-{}", std::process::id()));
    fs::create_dir(&path).map_err(|_| 4)?;
    let _cleanup = Cleanup(path.clone());
    let directory = File::open(&path).map_err(|_| 4)?;
    let target = OsStr::new("published");
    fs::write(path.join(target), b"old").map_err(|_| 4)?;
    let (mut incoming, mut producer) = io::pipe().map_err(|_| 5)?;
    let mut stage = AtomicAppFile::begin(&directory, target).map_err(|_| 5)?;
    stage.write_all(b"prefix:").map_err(|_| 5)?;
    let mut signal = NativeEventCounter::new().map_err(|_| 6)?;
    producer.write_all(b"body").map_err(|_| 6)?;
    drop(producer);
    signal
        .sender()
        .and_then(|sender| sender.notify(NonZeroU64::MIN))
        .map_err(|_| 6)?;
    if stage
        .stage_pipe_cancellable(&mut incoming, 8, Duration::ZERO, &signal)
        .map_err(|_| 7)?
        != CancellableStagedPipe::Cancelled
        || fs::read(path.join(target)).map_err(|_| 7)? != b"old"
        || signal.try_take().map_err(|_| 7)? != Some(NonZeroU64::MIN)
    {
        return Err(7);
    }
    let timeout = Duration::from_millis(300);
    if !matches!(stage.stage_pipe_cancellable(&mut incoming, 8, timeout, &signal).map_err(|_| 8)?,
        CancellableStagedPipe::Bytes(n) if n.get() == 4)
        || stage
            .stage_pipe_cancellable(&mut incoming, 8, timeout, &signal)
            .map_err(|_| 8)?
            != CancellableStagedPipe::EndOfStream
    {
        return Err(8);
    }
    stage.commit().map_err(|_| 9)?;
    if fs::read(path.join(target)).map_err(|_| 9)? != b"prefix:body" {
        return Err(9);
    }
    Ok(())
}
