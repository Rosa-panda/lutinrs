//! Public NDK custom input backed by immutable, app-owned memory.
use super::{Extractor, MediaContainerError};
use core::{ffi::c_void, ptr::NonNull};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

#[repr(C)]
struct DataSource {
    _private: [u8; 0],
}

type ReadAt = unsafe extern "C" fn(*mut c_void, i64, *mut c_void, usize) -> isize;
type AvailableSize = unsafe extern "C" fn(*mut c_void, i64) -> isize;
type SetAvailableSize = unsafe extern "C" fn(*mut DataSource, AvailableSize);
type GetSize = unsafe extern "C" fn(*mut c_void) -> isize;
type Close = unsafe extern "C" fn(*mut c_void);
type New = unsafe extern "C" fn() -> *mut DataSource;
type Delete = unsafe extern "C" fn(*mut DataSource);
type SetUser = unsafe extern "C" fn(*mut DataSource, *mut c_void);
type SetRead = unsafe extern "C" fn(*mut DataSource, ReadAt);
type SetSize = unsafe extern "C" fn(*mut DataSource, GetSize);
type SetClose = unsafe extern "C" fn(*mut DataSource, Close);
type Attach = unsafe extern "C" fn(*mut Extractor, *mut DataSource) -> i32;

struct Api {
    new: New,
    delete: Delete,
    user: SetUser,
    read: SetRead,
    size: SetSize,
    close: SetClose,
    attach: Attach,
    available_size: Option<SetAvailableSize>,
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        macro_rules! symbol {
            ($name:literal, $kind:ty) => {{
                let ptr = crate::native::image_reader::lookup_optional(c"libmediandk.so", $name)?;
                // SAFETY: exact Android NDK API 28 signature, checked against its header.
                unsafe { core::mem::transmute::<*mut c_void, $kind>(ptr.as_ptr()) }
            }};
        }
        Some(Api {
            new: symbol!(c"AMediaDataSource_new", New),
            delete: symbol!(c"AMediaDataSource_delete", Delete),
            user: symbol!(c"AMediaDataSource_setUserdata", SetUser),
            read: symbol!(c"AMediaDataSource_setReadAt", SetRead),
            size: symbol!(c"AMediaDataSource_setGetSize", SetSize),
            close: symbol!(c"AMediaDataSource_setClose", SetClose),
            attach: symbol!(c"AMediaExtractor_setDataSourceCustom", Attach),
            available_size: crate::native::image_reader::lookup_optional(
                c"libmediandk.so",
                c"AMediaDataSource_setGetAvailableSize",
            )
            .map(|p| unsafe { core::mem::transmute::<*mut c_void, SetAvailableSize>(p.as_ptr()) }),
        })
    })
    .as_ref()
}

#[derive(Default)]
struct Probe {
    reads: AtomicUsize,
    copies: AtomicUsize,
    size_calls: AtomicUsize,
    available_calls: AtomicUsize,
    closed: AtomicUsize,
}

struct Input {
    data: Arc<[u8]>,
    probe: Arc<Probe>,
}

fn sources() -> &'static Mutex<HashMap<usize, Arc<Input>>> {
    static SOURCES: OnceLock<Mutex<HashMap<usize, Arc<Input>>>> = OnceLock::new();
    SOURCES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn input(token: *mut c_void) -> Option<Arc<Input>> {
    sources().lock().ok()?.get(&token.addr()).cloned()
}

fn forget(token: usize) -> Option<Arc<Input>> {
    sources()
        .lock()
        .ok()
        .and_then(|mut active| active.remove(&token))
}

pub(super) struct ByteSource {
    raw: NonNull<DataSource>,
    token: usize,
    api: &'static Api,
    probe: Arc<Probe>,
}
impl ByteSource {
    pub(super) fn new(data: Arc<[u8]>) -> Result<Self, MediaContainerError> {
        if data.is_empty() || data.len() > isize::MAX as usize {
            return Err(MediaContainerError::InvalidFormat);
        }
        let api = api().ok_or(MediaContainerError::Unsupported)?;
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        // Cookie values are never recycled, even after an extractor closes.
        let mut token = NEXT.load(Ordering::Relaxed);
        loop {
            let next = token
                .checked_add(1)
                .ok_or(MediaContainerError::Unsupported)?;
            match NEXT.compare_exchange_weak(token, next, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break,
                Err(current) => token = current,
            }
        }
        let raw = NonNull::new(unsafe { (api.new)() }).ok_or(MediaContainerError::Unsupported)?;
        let probe = Arc::new(Probe::default());
        let result = Self {
            raw,
            token,
            api,
            probe: probe.clone(),
        };
        sources()
            .lock()
            .map_err(|_| MediaContainerError::Poisoned)?
            .insert(token, Arc::new(Input { data, probe }));
        // The opaque user value is an identity, not an address to dereference.
        unsafe {
            (api.user)(raw.as_ptr(), core::ptr::without_provenance_mut(token));
            (api.read)(raw.as_ptr(), read_at);
            (api.size)(raw.as_ptr(), get_size);
            (api.close)(raw.as_ptr(), close);
            if let Some(set) = api.available_size {
                set(raw.as_ptr(), available_size);
            }
        }
        Ok(result)
    }

    pub(super) fn attach(&self, extractor: NonNull<Extractor>) -> Result<(), MediaContainerError> {
        let code = unsafe { (self.api.attach)(extractor.as_ptr(), self.raw.as_ptr()) };
        if code == 0 {
            Ok(())
        } else {
            Err(MediaContainerError::CustomSourceRejected {
                code,
                reads: self.probe.reads.load(Ordering::Relaxed),
                copied: self.probe.copies.load(Ordering::Relaxed),
                size_queries: self.probe.size_calls.load(Ordering::Relaxed),
                available_queries: self.probe.available_calls.load(Ordering::Relaxed),
                closed: self.probe.closed.load(Ordering::Relaxed) != 0,
            })
        }
    }
}
impl Drop for ByteSource {
    fn drop(&mut self) {
        // The parent extractor is destroyed before this field. A native
        // source copy can still only look up an un-recycled identity.
        drop(forget(self.token));
        unsafe { (self.api.delete)(self.raw.as_ptr()) };
    }
}

unsafe extern "C" fn read_at(
    token: *mut c_void,
    offset: i64,
    destination: *mut c_void,
    count: usize,
) -> isize {
    if count == 0 {
        return 0;
    }
    if destination.is_null() {
        return -1;
    }
    let Ok(offset) = usize::try_from(offset) else {
        return -1;
    };
    let Some(input) = input(token) else {
        return -1;
    };
    input.probe.reads.fetch_add(1, Ordering::Relaxed);
    let Some(tail) = input.data.get(offset..).filter(|tail| !tail.is_empty()) else {
        return -1;
    };
    let written = count.min(tail.len());
    // SAFETY: NDK supplies count writable bytes, independent of the
    // immutable Rust source. The lookup holds the source through the copy.
    unsafe { core::ptr::copy_nonoverlapping(tail.as_ptr(), destination.cast(), written) };
    input.probe.copies.fetch_add(written, Ordering::Relaxed);
    written as isize
}

unsafe extern "C" fn get_size(token: *mut c_void) -> isize {
    input(token).map_or(-1, |input| {
        input.probe.size_calls.fetch_add(1, Ordering::Relaxed);
        input.data.len() as isize
    })
}

unsafe extern "C" fn available_size(token: *mut c_void, offset: i64) -> isize {
    let Ok(offset) = usize::try_from(offset) else {
        return -1;
    };
    input(token).map_or(-1, |input| {
        input.probe.available_calls.fetch_add(1, Ordering::Relaxed);
        input.data.len().saturating_sub(offset) as isize
    })
}

unsafe extern "C" fn close(token: *mut c_void) {
    if let Some(input) = forget(token.addr()) {
        input.probe.closed.store(1, Ordering::Relaxed);
    }
}
