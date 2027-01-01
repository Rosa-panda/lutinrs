use lutin_android_bridge::{
    native::{AtomicFile, CancellableStagedPipe, NativeEventCounter},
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
    let mut stage = AtomicFile::begin(&directory, target).map_err(|_| 5)?;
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

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkPipeOccupancy(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::PipeOccupancy;
    use std::io::Read;

    let check = || -> Result<(), i32> {
        let (mut reader, mut writer) = io::pipe().map_err(|_| 1)?;
        let initial = PipeOccupancy::from_writer(&writer).map_err(|_| 2)?;
        if initial.queued_bytes != 0
            || PipeOccupancy::from_reader(&reader).map_err(|_| 2)? != initial
        {
            return Err(2);
        }
        writer.write_all(b"pipe").map_err(|_| 3)?;
        let filled = PipeOccupancy::from_reader(&reader).map_err(|_| 4)?;
        if filled.queued_bytes != 4
            || filled.capacity_bytes != initial.capacity_bytes
            || PipeOccupancy::from_writer(&writer).map_err(|_| 4)? != filled
        {
            return Err(4);
        }
        let mut first = [0_u8; 2];
        reader.read_exact(&mut first).map_err(|_| 5)?;
        if first != *b"pi"
            || PipeOccupancy::from_writer(&writer)
                .map_err(|_| 5)?
                .queued_bytes
                != 2
        {
            return Err(5);
        }
        let mut rest = [0_u8; 2];
        reader.read_exact(&mut rest).map_err(|_| 6)?;
        if rest != *b"pe" || PipeOccupancy::from_reader(&reader).map_err(|_| 6)? != initial {
            return Err(6);
        }
        Ok(())
    };
    check().err().unwrap_or_default()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkPipeCapacityRequest(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{
        request_pipe_capacity, PipeOccupancy, MAX_APP_PIPE_CAPACITY_REQUEST,
    };
    use std::{io::Read, num::NonZeroUsize};

    let check = || -> Result<(), i32> {
        let (mut reader, mut writer) = io::pipe().map_err(|_| 1)?;
        let before = PipeOccupancy::from_writer(&writer).map_err(|_| 2)?;
        let over = NonZeroUsize::new(MAX_APP_PIPE_CAPACITY_REQUEST + 1).ok_or(2)?;
        if request_pipe_capacity(&mut writer, over)
            .err()
            .map(|e| e.kind())
            != Some(io::ErrorKind::InvalidInput)
            || PipeOccupancy::from_writer(&writer).map_err(|_| 2)? != before
        {
            return Err(2);
        }
        writer.write_all(b"keep").map_err(|_| 3)?;
        let actual = request_pipe_capacity(&mut writer, NonZeroUsize::MIN).map_err(|_| 4)?;
        let observed = PipeOccupancy::from_reader(&reader).map_err(|_| 5)?;
        if observed.capacity_bytes != actual
            || actual > before.capacity_bytes
            || observed.queued_bytes != 4
        {
            return Err(5);
        }
        let mut bytes = [0_u8; 4];
        reader.read_exact(&mut bytes).map_err(|_| 6)?;
        if bytes != *b"keep" {
            return Err(6);
        }
        Ok(())
    };
    check().err().unwrap_or_default()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkPublishedSparseFile(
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
        .spawn(move || run_sparse_fixture(path))
        .ok()
        .and_then(|worker| worker.join().ok())
        .map_or(3, |result| result.err().unwrap_or_default())
}

fn run_sparse_fixture(cache: PathBuf) -> Result<(), i32> {
    use lutin_android_bridge::native::{AppFileDataRange, PublishedSparseFile};
    use std::{
        io::{Seek, SeekFrom},
        os::unix::fs::FileExt,
    };

    const NAME: &str = "extent";
    const DATA: u64 = 4 * 1024 * 1024;
    const LENGTH: u64 = 8 * 1024 * 1024;
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join(NAME));
            let _ = fs::remove_dir(&self.0);
        }
    }
    let path = cache.join(format!("lutinrs-sparse-file-{}", std::process::id()));
    fs::create_dir(&path).map_err(|_| 4)?;
    let _cleanup = Cleanup(path.clone());
    let dir = File::open(&path).map_err(|_| 4)?;
    let file_path = path.join(NAME);
    let file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&file_path)
        .map_err(|_| 4)?;
    file.set_len(LENGTH).map_err(|_| 4)?;
    file.write_all_at(b"extent", DATA).map_err(|_| 4)?;
    file.sync_data().map_err(|_| 4)?;
    drop(file);
    let name = OsStr::new(NAME);
    let mut reader = File::open(file_path).map_err(|_| 5)?;
    reader.seek(SeekFrom::Start(11)).map_err(|_| 5)?;
    let mut ranges = PublishedSparseFile::open(&dir, name).map_err(|_| 5)?;
    let AppFileDataRange::Data(span) = ranges.next_data_range(0).map_err(|_| 6)? else {
        return Err(6);
    };
    if span.start == 0
        || span.end >= LENGTH
        || !span.contains(&DATA)
        || ranges.len() != LENGTH
        || ranges.next_data_range(span.end).map_err(|_| 6)? != AppFileDataRange::End
        || ranges.next_data_range(LENGTH).map_err(|_| 6)? != AppFileDataRange::End
    {
        return Err(6);
    }

    let mut stage = AtomicFile::begin(&dir, name).map_err(|_| 7)?;
    stage.write_all(b"new").map_err(|_| 7)?;
    stage.commit().map_err(|_| 7)?;
    let mut contents = [0; 6];
    if ranges.read_at(DATA, &mut contents).map_err(|_| 8)? != 6
        || &contents != b"extent"
        || PublishedSparseFile::open(&dir, name).map_err(|_| 8)?.len() != 3
        || ranges.next_data_range(0).map_err(|_| 8)? != AppFileDataRange::Data(span)
        || reader.stream_position().map_err(|_| 8)? != 11
    {
        return Err(8);
    }
    Ok(())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkStagedClear(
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
        .spawn(move || run_stage_clear_fixture(path))
        .ok()
        .and_then(|worker| worker.join().ok())
        .map_or(3, |result| result.err().unwrap_or_default())
}

fn run_stage_clear_fixture(cache: PathBuf) -> Result<(), i32> {
    const NAME: &str = "published";
    const LENGTH: usize = 128 * 1024;
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join(NAME));
            let _ = fs::remove_dir(&self.0);
        }
    }
    let path = cache.join(format!("lutinrs-hole-stage-{}", std::process::id()));
    fs::create_dir(&path).map_err(|_| 4)?;
    let _cleanup = Cleanup(path.clone());
    let dir = File::open(&path).map_err(|_| 4)?;
    let target = path.join(NAME);
    fs::write(&target, b"old").map_err(|_| 4)?;
    let mut stage = AtomicFile::begin(&dir, OsStr::new(NAME)).map_err(|_| 5)?;
    let mut expected = vec![0x6b; LENGTH];
    stage.write_all(&expected).map_err(|_| 5)?;
    if stage
        .clear_staged_range(LENGTH as u64, 1)
        .err()
        .map(|e| e.kind())
        != Some(io::ErrorKind::InvalidInput)
    {
        return Err(6);
    }
    let clear = 17..LENGTH - 13;
    stage
        .clear_staged_range(clear.start as u64, clear.len() as u64)
        .map_err(|_| 7)?;
    if fs::read(&target).map_err(|_| 7)? != b"old" {
        return Err(7);
    }
    stage.write_all(b"!").map_err(|_| 8)?;
    stage.commit().map_err(|_| 8)?;
    expected[clear].fill(0);
    expected.push(b'!');
    if fs::read(&target).map_err(|_| 9)? != expected {
        return Err(9);
    }
    Ok(())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkSparseStageCopy(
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
        .spawn(move || run_sparse_copy_fixture(path))
        .ok()
        .and_then(|worker| worker.join().ok())
        .map_or(3, |result| result.err().unwrap_or_default())
}

fn run_sparse_copy_fixture(cache: PathBuf) -> Result<(), i32> {
    use lutin_android_bridge::native::{AppFileDataRange, PublishedSparseFile, StageSource};
    use std::os::unix::fs::FileExt;
    const SOURCE: &str = "source";
    const TARGET: &str = "published";
    const FIRST: u64 = 1024 * 1024;
    const SECOND: u64 = 4 * FIRST;
    const LENGTH: u64 = 8 * FIRST;
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join(SOURCE));
            let _ = fs::remove_file(self.0.join(TARGET));
            let _ = fs::remove_dir(&self.0);
        }
    }
    let path = cache.join(format!("lutinrs-sparse-copy-{}", std::process::id()));
    fs::create_dir(&path).map_err(|_| 4)?;
    let _cleanup = Cleanup(path.clone());
    let dir = File::open(&path).map_err(|_| 4)?;
    let input = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path.join(SOURCE))
        .map_err(|_| 4)?;
    input.set_len(LENGTH).map_err(|_| 4)?;
    input.write_all_at(b"first", FIRST).map_err(|_| 4)?;
    input.write_all_at(b"second", SECOND).map_err(|_| 4)?;
    input.sync_data().map_err(|_| 4)?;
    drop(input);
    let target = path.join(TARGET);
    fs::write(&target, b"old").map_err(|_| 5)?;
    let old = File::open(&target).map_err(|_| 5)?;
    let mut source = PublishedSparseFile::open(&dir, OsStr::new(SOURCE)).map_err(|_| 5)?;
    let name = OsStr::new(TARGET);
    let short_logical = StageSource::SparseGeneration { file: &mut source, max_logical_bytes: LENGTH - 1, max_data_extents: 2 };
    if AtomicFile::begin_with(&dir, name, short_logical, None)
        .err()
        .map(|e| e.kind())
        != Some(io::ErrorKind::InvalidInput)
        || AtomicFile::begin_with(&dir, name, StageSource::SparseGeneration {
            file: &mut source, max_logical_bytes: LENGTH, max_data_extents: 1,
        }, None)
            .err()
            .map(|e| e.kind())
            != Some(io::ErrorKind::InvalidInput)
        || fs::read(&target).map_err(|_| 6)? != b"old"
        || fs::read_dir(&path).map_err(|_| 6)?.count() != 2
    {
        return Err(6);
    }
    let whole = StageSource::SparseGeneration { file: &mut source, max_logical_bytes: LENGTH, max_data_extents: 2 };
    let mut stage = AtomicFile::begin_with(&dir, name, whole, None)
        .map_err(|_| 7)?
        .into_file()
        .ok_or(7)?;
    stage.write_all(b"!").map_err(|_| 7)?;
    if fs::read(&target).map_err(|_| 7)? != b"old" {
        return Err(7);
    }
    stage.commit().map_err(|_| 7)?;
    let mut written = PublishedSparseFile::open(&dir, name).map_err(|_| 8)?;
    let AppFileDataRange::Data(first) = written.next_data_range(0).map_err(|_| 8)? else {
        return Err(8);
    };
    let AppFileDataRange::Data(second) = written.next_data_range(first.end).map_err(|_| 8)? else {
        return Err(8);
    };
    let AppFileDataRange::Data(tail) = written.next_data_range(second.end).map_err(|_| 8)? else {
        return Err(8);
    };
    if first.start == 0
        || !first.contains(&FIRST)
        || !second.contains(&SECOND)
        || !tail.contains(&LENGTH)
        || written.len() != LENGTH + 1
    {
        return Err(8);
    }
    let output = File::open(target).map_err(|_| 9)?;
    let mut text = [0; 6];
    output.read_exact_at(&mut text, FIRST).map_err(|_| 9)?;
    if &text != b"first\0" {
        return Err(9);
    }
    output.read_exact_at(&mut text, SECOND).map_err(|_| 9)?;
    if &text != b"second" {
        return Err(9);
    }
    output
        .read_exact_at(&mut text, SECOND + FIRST)
        .map_err(|_| 9)?;
    if text != [0; 6] {
        return Err(9);
    }
    let mut tail_bytes = [0; 2];
    output
        .read_exact_at(&mut tail_bytes, LENGTH - 1)
        .map_err(|_| 9)?;
    let mut old_bytes = [0; 3];
    old.read_exact_at(&mut old_bytes, 0).map_err(|_| 9)?;
    if tail_bytes != [0, b'!'] || &old_bytes != b"old" {
        return Err(9);
    }
    Ok(())
}
