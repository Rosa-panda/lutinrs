//! Fixed-schema, strictly application-local Binder endpoint. No service
//! manager lookup, foreign Binder import, public raw transaction interface, system
//! service control, identity changes, or cross-process exposure.
use super::SealedAppMemory;
use core::{
    ffi::{c_char, c_void},
    marker::PhantomData,
    mem::MaybeUninit,
    num::NonZeroI32,
    ptr::{self, NonNull},
};
use std::{
    os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
    sync::{Arc, OnceLock, Weak},
};

#[repr(C)]
struct Binder {
    _opaque: [u8; 0],
}
#[repr(C)]
struct WeakBinder {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Class {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Parcel {
    _opaque: [u8; 0],
}
type Create = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type Destroy = unsafe extern "C" fn(*mut c_void);
type Transaction = unsafe extern "C" fn(*mut Binder, u32, *const Parcel, *mut Parcel) -> i32;
#[cfg(target_pointer_width = "64")]
const RTLD_NOW: i32 = 2;
#[cfg(target_pointer_width = "32")]
const RTLD_NOW: i32 = 0;
const CALL_BYTE_REPLY: u32 = 4;
const CALL_SEALED_REPLY: u32 = 5;
const REPLY_OK: i32 = 0;
const REPLY_REJECTED: i32 = 1;
const REPLY_OVER_BUDGET: i32 = 2;
const CALL_BYTES: u32 = 3; // private fixed bounded byte-array schema.
const CALL_FD: u32 = 2; // private fixed ParcelFileDescriptor schema.
const CALL: u32 = 1; // own private protocol; fixed public FIRST_CALL_TRANSACTION
const BAD_VALUE: i32 = -22;
const PERMISSION_DENIED: i32 = -1;
const UNKNOWN_TRANSACTION: i32 = -74;
const FAILED_TRANSACTION: i32 = i32::MIN + 2;

type Handler = dyn Fn(u16, i64) -> Result<i64, NonZeroI32> + Send + Sync + 'static;
type FdHandler = dyn Fn(u16, OwnedFd) -> Result<i64, NonZeroI32> + Send + Sync + 'static;
type BytesHandler = dyn Fn(u16, &[u8]) -> Result<i64, NonZeroI32> + Send + Sync + 'static;
type ByteReplyHandler = dyn Fn(u16, &[u8]) -> Result<Vec<u8>, NonZeroI32> + Send + Sync + 'static;
type SealedReplyHandler =
    dyn Fn(u16, SealedAppMemory) -> Result<SealedAppMemory, NonZeroI32> + Send + Sync + 'static;
const MAX_LOCAL_SEALED_BYTES: usize = 16 * 1024 * 1024;
struct BoundedSealedReplyHandler {
    handler: Box<SealedReplyHandler>,
    maximum: usize,
}
const MAX_LOCAL_BYTES: usize = 64 * 1024;
struct BoundedBytesHandler {
    handler: Box<BytesHandler>,
    maximum: usize,
}
struct BoundedByteReplyHandler {
    handler: Box<ByteReplyHandler>,
    request_maximum: usize,
    reply_maximum: usize,
}
struct State {
    handler: Box<Handler>,
    fd_handler: Option<Box<FdHandler>>,
    bytes_handler: Option<BoundedBytesHandler>,
    byte_reply_handler: Option<BoundedByteReplyHandler>,
    sealed_reply_handler: Option<BoundedSealedReplyHandler>,
}

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}
#[link(name = "c")]
unsafe extern "C" {
    fn getpid() -> i32;
}
type WriteFd = unsafe extern "C" fn(*mut Parcel, i32) -> i32;
type ReadFd = unsafe extern "C" fn(*const Parcel, *mut i32) -> i32;
type BytesAllocator = unsafe extern "C" fn(*mut c_void, i32, *mut *mut i8) -> bool;
type WriteBytes = unsafe extern "C" fn(*mut Parcel, *const i8, i32) -> i32;
type ReadBytes = unsafe extern "C" fn(*const Parcel, *mut c_void, BytesAllocator) -> i32;

struct Api {
    define: unsafe extern "C" fn(*const c_char, Create, Destroy, Transaction) -> *mut Class,
    new: unsafe extern "C" fn(*const Class, *mut c_void) -> *mut Binder,
    dec: unsafe extern "C" fn(*mut Binder),
    calling_pid: unsafe extern "C" fn() -> i32,
    get_class: unsafe extern "C" fn(*mut Binder) -> *const Class,
    weak_new: unsafe extern "C" fn(*mut Binder) -> *mut WeakBinder,
    weak_drop: unsafe extern "C" fn(*mut WeakBinder),
    weak_promote: unsafe extern "C" fn(*mut WeakBinder) -> *mut Binder,
    userdata: unsafe extern "C" fn(*mut Binder) -> *mut c_void,
    prepare: unsafe extern "C" fn(*mut Binder, *mut *mut Parcel) -> i32,
    transact:
        unsafe extern "C" fn(*mut Binder, u32, *mut *mut Parcel, *mut *mut Parcel, u32) -> i32,
    delete: unsafe extern "C" fn(*mut Parcel),
    write32: unsafe extern "C" fn(*mut Parcel, i32) -> i32,
    write64: unsafe extern "C" fn(*mut Parcel, i64) -> i32,
    read32: unsafe extern "C" fn(*const Parcel, *mut i32) -> i32,
    read64: unsafe extern "C" fn(*const Parcel, *mut i64) -> i32,
    fd: Option<(WriteFd, ReadFd)>,
    bytes: Option<(WriteBytes, ReadBytes)>,
}
static API: OnceLock<Option<Api>> = OnceLock::new();
struct ClassRef(NonNull<Class>);
// SAFETY: AIBinder_Class is process-lifetime immutable after definition;
// this module never alters class metadata or destroys it.
unsafe impl Send for ClassRef {}
unsafe impl Sync for ClassRef {}
static CLASS: OnceLock<Option<ClassRef>> = OnceLock::new();
fn api() -> Result<&'static Api, LocalBinderError> {
    API.get_or_init(|| {
        let handle = NonNull::new(unsafe { dlopen(c"libbinder_ndk.so".as_ptr(), RTLD_NOW) })?;
        struct DlGuard(NonNull<c_void>);
        impl Drop for DlGuard {
            fn drop(&mut self) {
                unsafe {
                    dlclose(self.0.as_ptr());
                }
            }
        }
        let guard = DlGuard(handle);
        macro_rules! symbol {
            ($name:expr, $signature:ty) => {{
                let ptr = NonNull::new(unsafe { dlsym(handle.as_ptr(), $name.as_ptr()) })?;
                // Each exact typed public symbol is fixed here, with no
                // caller-supplied symbol name or raw transaction method.
                unsafe { core::mem::transmute::<*mut c_void, $signature>(ptr.as_ptr()) }
            }};
        }
        let fd = (|| {
            Some((
                symbol!(c"AParcel_writeParcelFileDescriptor", WriteFd),
                symbol!(c"AParcel_readParcelFileDescriptor", ReadFd),
            ))
        })();
        let bytes = (|| {
            Some((
                symbol!(c"AParcel_writeByteArray", WriteBytes),
                symbol!(c"AParcel_readByteArray", ReadBytes),
            ))
        })();
        let api = Api {
            define: symbol!(
                c"AIBinder_Class_define",
                unsafe extern "C" fn(*const c_char, Create, Destroy, Transaction) -> *mut Class
            ),
            new: symbol!(
                c"AIBinder_new",
                unsafe extern "C" fn(*const Class, *mut c_void) -> *mut Binder
            ),
            dec: symbol!(c"AIBinder_decStrong", unsafe extern "C" fn(*mut Binder)),
            calling_pid: symbol!(c"AIBinder_getCallingPid", unsafe extern "C" fn() -> i32),
            get_class: symbol!(
                c"AIBinder_getClass",
                unsafe extern "C" fn(*mut Binder) -> *const Class
            ),
            weak_new: symbol!(
                c"AIBinder_Weak_new",
                unsafe extern "C" fn(*mut Binder) -> *mut WeakBinder
            ),
            weak_drop: symbol!(
                c"AIBinder_Weak_delete",
                unsafe extern "C" fn(*mut WeakBinder)
            ),
            weak_promote: symbol!(
                c"AIBinder_Weak_promote",
                unsafe extern "C" fn(*mut WeakBinder) -> *mut Binder
            ),
            userdata: symbol!(
                c"AIBinder_getUserData",
                unsafe extern "C" fn(*mut Binder) -> *mut c_void
            ),
            prepare: symbol!(
                c"AIBinder_prepareTransaction",
                unsafe extern "C" fn(*mut Binder, *mut *mut Parcel) -> i32
            ),
            transact: symbol!(
                c"AIBinder_transact",
                unsafe extern "C" fn(
                    *mut Binder,
                    u32,
                    *mut *mut Parcel,
                    *mut *mut Parcel,
                    u32,
                ) -> i32
            ),
            delete: symbol!(c"AParcel_delete", unsafe extern "C" fn(*mut Parcel)),
            write32: symbol!(
                c"AParcel_writeInt32",
                unsafe extern "C" fn(*mut Parcel, i32) -> i32
            ),
            write64: symbol!(
                c"AParcel_writeInt64",
                unsafe extern "C" fn(*mut Parcel, i64) -> i32
            ),
            read32: symbol!(
                c"AParcel_readInt32",
                unsafe extern "C" fn(*const Parcel, *mut i32) -> i32
            ),
            fd,
            bytes,
            read64: symbol!(
                c"AParcel_readInt64",
                unsafe extern "C" fn(*const Parcel, *mut i64) -> i32
            ),
        };
        // Keep one shared process-lifetime library reference while any class
        // or callback uses its function pointers.
        core::mem::forget(guard);
        Some(api)
    })
    .as_ref()
    .ok_or(LocalBinderError::DeviceUnsupported { requires: "AIBinder and AParcel (Android 10, API 29)" })
}
fn class(api: &Api) -> Result<*const Class, LocalBinderError> {
    let result = CLASS.get_or_init(|| {
        NonNull::new(unsafe {
            (api.define)(
                c"dev.lutinrs.LocalScalarEndpoint.v1".as_ptr(),
                on_create,
                on_destroy,
                on_transact,
            )
        })
        .map(ClassRef)
    });
    result
        .as_ref()
        .map(|class| class.0.as_ptr().cast_const())
        .ok_or(LocalBinderError::DeviceUnsupported { requires: "AIBinder_Class_define (Android 10, API 29)" })
}
unsafe extern "C" fn on_create(args: *mut c_void) -> *mut c_void {
    if args.is_null() {
        return ptr::null_mut();
    }
    // AIBinder_new calls onCreate synchronously. We clone the Arc rather
    // than retaining the temporary stack reference supplied as constructor args.
    let state = unsafe { &*args.cast::<Arc<State>>() };
    Box::into_raw(Box::new(state.clone())).cast()
}
unsafe extern "C" fn on_destroy(userdata: *mut c_void) {
    if !userdata.is_null() {
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: exactly one reference was allocated by on_create.
            drop(unsafe { Box::from_raw(userdata.cast::<Arc<State>>()) });
        })) {
            // A user-defined panic payload can itself panic on destruction.
            // Never let it unwind across the native destructor boundary.
            core::mem::forget(payload);
        }
    }
}
fn invoke<T>(
    call: impl FnOnce() -> Result<T, NonZeroI32>,
) -> Result<Result<T, NonZeroI32>, LocalBinderError> {
    match catch_unwind(AssertUnwindSafe(call)) {
        Ok(result) => Ok(result),
        Err(payload) => {
            // Do not drop a potentially panicking custom payload in an FFI callback.
            core::mem::forget(payload);
            Err(LocalBinderError::HandlerPanicked)
        }
    }
}
struct ByteRead {
    maximum: usize,
    value: Option<Vec<u8>>,
}

unsafe extern "C" fn allocate_bytes(context: *mut c_void, length: i32, out: *mut *mut i8) -> bool {
    // SAFETY: the NDK invokes this synchronously with our stack context
    // and its writable pointer slot. Neither escapes AParcel_readByteArray.
    let Some(context) = (unsafe { context.cast::<ByteRead>().as_mut() }) else {
        return false;
    };
    if out.is_null() {
        return false;
    }
    let Ok(length) = usize::try_from(length) else {
        return false;
    };
    if context.value.is_some() || length > context.maximum {
        return false;
    }
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(length).is_err() {
        return false;
    }
    bytes.resize(length, 0);
    // The SDK's output slot may be uninitialized; do not borrow it as a reference.
    unsafe { out.write(bytes.as_mut_ptr().cast()) };
    context.value = Some(bytes);
    true
}

fn read_bounded(parcel: *const Parcel, read: ReadBytes, maximum: usize) -> Result<Vec<u8>, i32> {
    let mut state = ByteRead {
        maximum,
        value: None,
    };
    // Read only this live input/reply parcel using the synchronous allocator.
    let status = unsafe { read(parcel, (&mut state as *mut ByteRead).cast(), allocate_bytes) };
    if status != 0 {
        return Err(status);
    }
    state.value.ok_or(BAD_VALUE)
}

struct CallerReplyBuffer {
    ptr: *mut i8,
    capacity: usize,
    maximum: usize,
    offered: Option<usize>,
    insufficient: Option<usize>,
}
unsafe extern "C" fn allocate_caller_reply(
    context: *mut c_void, length: i32, out: *mut *mut i8,
) -> bool {
    // SAFETY: synchronous NDK allocator, with the stack state and native
    // pointer slot valid for the duration of AParcel_readByteArray.
    let Some(context) = (unsafe { context.cast::<CallerReplyBuffer>().as_mut() }) else {
        return false;
    };
    let Ok(length) = usize::try_from(length) else { return false; };
    if out.is_null() || context.offered.is_some() || context.insufficient.is_some()
        || length > context.maximum {
        return false;
    }
    if length > context.capacity {
        context.insufficient = Some(length);
        return false;
    }
    context.offered = Some(length);
    unsafe { out.write(context.ptr) };
    true
}

fn read_reply_into(
    parcel: *const Parcel,
    read: ReadBytes,
    maximum: usize,
    storage: &mut [MaybeUninit<u8>],
) -> Result<&[u8], LocalBinderError> {
    let mut state = CallerReplyBuffer {
        ptr: storage.as_mut_ptr().cast(),
        capacity: storage.len(),
        maximum,
        offered: None,
        insufficient: None,
    };
    let code = unsafe { read(parcel, (&mut state as *mut CallerReplyBuffer).cast(), allocate_caller_reply) };
    if let Some(required) = state.insufficient {
        return Err(LocalBinderError::ByteReplyDestinationTooSmall { required });
    }
    check("AParcel_readByteArray caller reply", code)?;
    let valid = state.offered.ok_or(LocalBinderError::InvalidByteReply)?;
    // SAFETY: exact successful AParcel_readByteArray after offering the
    // checked destination. Native filled this prefix synchronously; the
    // unused suffix might still be uninitialized and is not exposed.
    Ok(unsafe { core::slice::from_raw_parts(storage.as_ptr().cast(), valid) })
}

fn write_byte_reply(
    api: &Api,
    input: *const Parcel,
    output: *mut Parcel,
    operation: u16,
    handler: &BoundedByteReplyHandler,
) -> i32 {
    let Some((write, read)) = api.bytes else {
        return UNKNOWN_TRANSACTION;
    };
    let bytes = match read_bounded(input, read, handler.request_maximum) {
        Ok(bytes) => bytes,
        Err(status) => return status,
    };
    let reply = invoke(|| (handler.handler)(operation, &bytes));
    match reply {
        Ok(Ok(bytes)) if bytes.len() <= handler.reply_maximum => {
            let status = unsafe { (api.write32)(output, REPLY_OK) };
            if status != 0 {
                return status;
            }
            unsafe { write(output, bytes.as_ptr().cast(), bytes.len() as i32) }
        }
        Ok(Ok(_)) => unsafe { (api.write32)(output, REPLY_OVER_BUDGET) },
        Ok(Err(code)) => {
            let status = unsafe { (api.write32)(output, REPLY_REJECTED) };
            if status != 0 {
                return status;
            }
            unsafe { (api.write32)(output, code.get()) }
        }
        Err(_) => FAILED_TRANSACTION,
    }
}

fn read_sealed_descriptor(
    parcel: *const Parcel,
    read: ReadFd,
    maximum: usize,
) -> Result<SealedAppMemory, i32> {
    let mut result = -1;
    let status = unsafe { read(parcel, &mut result) };
    if status != 0 {
        return Err(status);
    }
    if result < 0 {
        return Err(BAD_VALUE);
    }
    // SAFETY: successful non-null NDK descriptor read transfers exactly one FD.
    let owned = unsafe { OwnedFd::from_raw_fd(result) };
    SealedAppMemory::from_owned_descriptor(owned, maximum).map_err(|_| BAD_VALUE)
}

fn write_sealed_reply(
    api: &Api,
    input: *const Parcel,
    output: *mut Parcel,
    operation: u16,
    handler: &BoundedSealedReplyHandler,
) -> i32 {
    let Some((write, read)) = api.fd else {
        return UNKNOWN_TRANSACTION;
    };
    let request = match read_sealed_descriptor(input, read, handler.maximum) {
        Ok(request) => request,
        Err(status) => return status,
    };
    match invoke(|| (handler.handler)(operation, request)) {
        Ok(Ok(reply)) if reply.len() <= handler.maximum => {
            let status = unsafe { (api.write32)(output, REPLY_OK) };
            if status != 0 {
                return status;
            }
            // The native parcel duplicates this live descriptor.
            unsafe { write(output, reply.as_fd().as_raw_fd()) }
        }
        Ok(Ok(_)) => unsafe { (api.write32)(output, REPLY_OVER_BUDGET) },
        Ok(Err(code)) => {
            let status = unsafe { (api.write32)(output, REPLY_REJECTED) };
            if status != 0 {
                return status;
            }
            unsafe { (api.write32)(output, code.get()) }
        }
        Err(_) => FAILED_TRANSACTION,
    }
}

unsafe extern "C" fn on_transact(
    binder: *mut Binder,
    code: u32,
    input: *const Parcel,
    output: *mut Parcel,
) -> i32 {
    if !matches!(code, CALL | CALL_FD | CALL_BYTES | CALL_BYTE_REPLY | CALL_SEALED_REPLY) {
        return UNKNOWN_TRANSACTION;
    }
    if binder.is_null() || input.is_null() || output.is_null() {
        return BAD_VALUE;
    }
    let Ok(api) = api() else {
        return FAILED_TRANSACTION;
    };
    // Keep the fixed app-owned protocol process-local even if Java or an
    // app component later forwards an alias that it should not have shared.
    // A missing caller PID, including an unattributed oneway, fails closed.
    if unsafe { (api.calling_pid)() != getpid() } {
        return PERMISSION_DENIED;
    }
    let data = unsafe { (api.userdata)(binder) };
    if data.is_null() {
        return BAD_VALUE;
    }
    // The class is registered only by this module for its own instances.
    let state = unsafe { &*data.cast::<Arc<State>>() };
    let mut operation = 0;
    let status = unsafe { (api.read32)(input, &mut operation) };
    if status != 0 {
        return status;
    }
    let Ok(operation) = u16::try_from(operation) else {
        return BAD_VALUE;
    };
    if code == CALL_BYTE_REPLY {
        let Some(handler) = &state.byte_reply_handler else {
            return UNKNOWN_TRANSACTION;
        };
        return write_byte_reply(api, input, output, operation, handler);
    }
    if code == CALL_SEALED_REPLY {
        let Some(handler) = &state.sealed_reply_handler else {
            return UNKNOWN_TRANSACTION;
        };
        return write_sealed_reply(api, input, output, operation, handler);
    }
    let response = if code == CALL {
        let mut value = 0;
        let status = unsafe { (api.read64)(input, &mut value) };
        if status != 0 {
            return status;
        }
        invoke(|| (state.handler)(operation, value))
    } else if code == CALL_FD {
        let (Some(handler), Some((_, read_fd))) = (&state.fd_handler, api.fd) else {
            return UNKNOWN_TRANSACTION;
        };
        let mut fd = -1;
        let status = unsafe { read_fd(input, &mut fd) };
        if status != 0 {
            return status;
        }
        if fd < 0 {
            return BAD_VALUE;
        }
        // SAFETY: on successful non-null read the NDK passes exactly one
        // owned descriptor to this callback, independent of parcel lifetime.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        invoke(move || handler(operation, fd))
    } else {
        let (Some(handler), Some((_, read_bytes))) = (&state.bytes_handler, api.bytes) else {
            return UNKNOWN_TRANSACTION;
        };
        let bytes = match read_bounded(input, read_bytes, handler.maximum) {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        invoke(|| (handler.handler)(operation, &bytes))
    };
    match response {
        Ok(Ok(value)) => {
            let code = unsafe { (api.write32)(output, 0) };
            if code != 0 {
                return code;
            }
            unsafe { (api.write64)(output, value) }
        }
        Ok(Err(code)) => unsafe { (api.write32)(output, code.get()) },
        Err(_) => FAILED_TRANSACTION,
    }
}
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[non_exhaustive]
pub enum LocalBinderError {
    UnexpectedEndpointClass,
    DeviceUnsupported { requires: &'static str },
    NullResult,
    HandlerPanicked,
    DescriptorHandlerNotConfigured,
    BytesHandlerNotConfigured,
    ByteReplyHandlerNotConfigured,
    ByteReplyTooLarge { maximum: usize },
    SealedReplyHandlerNotConfigured,
    InvalidSealedLimit,
    SealedPayloadTooLarge { maximum: usize },
    InvalidSealedReply,
    ByteReplyDestinationTooSmall { required: usize },
    InvalidByteReply,
    InvalidByteLimit,
    BytePayloadTooLarge { maximum: usize },
    Rejected(NonZeroI32),
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for LocalBinderError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::UnexpectedEndpointClass => f.write_str("The binder is not a lutinrs local endpoint from this process; pass a binder this library created"),
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::NullResult => f.write_str("Android returned a null binder or parcel; retry, and recreate the endpoint if it keeps happening"),
            Self::HandlerPanicked => f.write_str("The endpoint's handler panicked; fix the handler, the panic was caught at the binder boundary"),
            Self::DescriptorHandlerNotConfigured => f.write_str("Configure a file descriptor handler on the endpoint before sending descriptors"),
            Self::BytesHandlerNotConfigured => f.write_str("Configure a bytes handler on the endpoint before sending bytes"),
            Self::ByteReplyHandlerNotConfigured => f.write_str("Configure a byte reply handler on the endpoint before calling it"),
            Self::ByteReplyTooLarge { maximum } => write!(f, "The handler replied with more than {maximum} bytes; return a shorter reply"),
            Self::SealedReplyHandlerNotConfigured => f.write_str("Configure a sealed reply handler on the endpoint before calling it"),
            Self::InvalidSealedLimit => f.write_str("Pass a sealed payload limit from 1 byte to 16 MiB"),
            Self::SealedPayloadTooLarge { maximum } => write!(f, "Pass sealed memory of at most {maximum} bytes"),
            Self::InvalidSealedReply => f.write_str("The endpoint replied with sealed memory that is not valid; drop the reply"),
            Self::ByteReplyDestinationTooSmall { required } => write!(f, "Pass a reply buffer of at least {required} bytes"),
            Self::InvalidByteReply => f.write_str("The endpoint replied with malformed bytes; drop the reply"),
            Self::InvalidByteLimit => f.write_str("Pass a byte limit from 1 byte to 64 KiB"),
            Self::BytePayloadTooLarge { maximum } => write!(f, "Pass at most {maximum} bytes"),
            Self::Rejected(code) => write!(f, "The endpoint's handler rejected the call with code {code}"),
            Self::Native { operation, code } => write!(f, "{operation} failed with binder status {code}; the endpoint was probably dropped, so create a new one"),
        }
    }
}
impl std::error::Error for LocalBinderError {}
fn check(operation: &'static str, code: i32) -> Result<(), LocalBinderError> {
    if code == 0 {
        Ok(())
    } else {
        Err(LocalBinderError::Native { operation, code })
    }
}
struct OwnedParcel<'a> {
    api: &'a Api,
    raw: *mut Parcel,
}
impl Drop for OwnedParcel<'_> {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe {
                (self.api.delete)(self.raw);
            }
        }
    }
}
/// A private Binder instance created from an app-supplied scalar handler.
/// No Binder pointer leaves the library and no existing Binder is accepted.
/// No service is published and no IPC target is discovered. The direct
/// path avoids parceling; the serialized path tests this exact local schema.
pub struct AppLocalBinder {
    api: &'static Api,
    binder: NonNull<Binder>,
    state: Arc<State>,
    _thread: PhantomData<Rc<()>>,
}
/// A native weak reference created only from our own, fixed-schema endpoint.
/// It does not keep either the Binder or its Rust handler alive.
pub struct WeakAppLocalBinder {
    api: &'static Api,
    binder: NonNull<WeakBinder>,
    state: Weak<State>,
    _thread: PhantomData<Rc<()>>,
}

impl WeakAppLocalBinder {
    /// Promote the original native endpoint while a strong owner still
    /// exists. Android supplies one strong reference on success. The result
    /// never accepts or discovers another Binder.
    pub fn upgrade(&self) -> Result<Option<AppLocalBinder>, LocalBinderError> {
        // SAFETY: this guard owns a live weak reference; the NDK promotes
        // it atomically and issues one strong ref on success.
        let Some(binder) = NonNull::new(unsafe { (self.api.weak_promote)(self.binder.as_ptr()) })
        else {
            return Ok(None);
        };
        let Some(state) = self.state.upgrade() else {
            // A live Binder from this class owns a clone of its callback
            // state. If that invariant is broken, give back exactly the
            // strong ref just acquired rather than constructing an owner.
            unsafe {
                (self.api.dec)(binder.as_ptr());
            }
            return Err(LocalBinderError::NullResult);
        };
        Ok(Some(AppLocalBinder {
            api: self.api,
            binder,
            state,
            _thread: PhantomData,
        }))
    }
}

impl Drop for WeakAppLocalBinder {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner of that weak allocation.
        unsafe {
            (self.api.weak_drop)(self.binder.as_ptr());
        }
    }
}

/// Configure independent fixed-schema operations before creating the
/// private endpoint. Byte payloads are opt-in and bounded at both ends.
pub struct AppLocalBinderBuilder {
    state: State,
}
impl AppLocalBinderBuilder {
    pub fn with_fd_handler(
        mut self,
        handler: impl Fn(u16, OwnedFd) -> Result<i64, NonZeroI32> + Send + Sync + 'static,
    ) -> Self {
        self.state.fd_handler = Some(Box::new(handler));
        self
    }

    /// Choose a nonzero byte limit up to 64 KiB for this local protocol.
    /// The limit is internal policy, not a claim about Binder's OS maximum.
    pub fn with_bytes_handler(
        mut self,
        maximum: usize,
        handler: impl Fn(u16, &[u8]) -> Result<i64, NonZeroI32> + Send + Sync + 'static,
    ) -> Result<Self, LocalBinderError> {
        if !(1..=MAX_LOCAL_BYTES).contains(&maximum) {
            return Err(LocalBinderError::InvalidByteLimit);
        }
        self.state.bytes_handler = Some(BoundedBytesHandler {
            maximum,
            handler: Box::new(handler),
        });
        Ok(self)
    }

    /// Enable a separate byte request/reply protocol with independent
    /// transport limits. The application owns any work/allocations inside
    /// its handler; an over-budget response is never written to a parcel.
    pub fn with_byte_reply_handler(
        mut self,
        request_maximum: usize,
        reply_maximum: usize,
        handler: impl Fn(u16, &[u8]) -> Result<Vec<u8>, NonZeroI32> + Send + Sync + 'static,
    ) -> Result<Self, LocalBinderError> {
        if !(1..=MAX_LOCAL_BYTES).contains(&request_maximum)
            || !(1..=MAX_LOCAL_BYTES).contains(&reply_maximum)
        {
            return Err(LocalBinderError::InvalidByteLimit);
        }
        self.state.byte_reply_handler = Some(BoundedByteReplyHandler {
            handler: Box::new(handler),
            request_maximum,
            reply_maximum,
        });
        Ok(self)
    }

    /// Opt into a same-process protocol that exchanges immutable anonymous
    /// memory. Only fully sealed, bounded descriptors can reach its handler.
    pub fn with_sealed_reply_handler(
        mut self,
        maximum: usize,
        handler: impl Fn(u16, SealedAppMemory) -> Result<SealedAppMemory, NonZeroI32>
            + Send + Sync + 'static,
    ) -> Result<Self, LocalBinderError> {
        if !(1..=MAX_LOCAL_SEALED_BYTES).contains(&maximum) {
            return Err(LocalBinderError::InvalidSealedLimit);
        }
        self.state.sealed_reply_handler = Some(BoundedSealedReplyHandler {
            handler: Box::new(handler), maximum,
        });
        Ok(self)
    }

    pub fn build(self) -> Result<AppLocalBinder, LocalBinderError> {
        AppLocalBinder::from_state(self.state)
    }
}
impl AppLocalBinder {
    /// Internal only: used by the checked private Service onBind adapter.
    pub(crate) fn as_native_binder(&self) -> NonNull<c_void> {
        self.binder.cast()
    }

    pub fn new(
        handler: impl Fn(u16, i64) -> Result<i64, NonZeroI32> + Send + Sync + 'static,
    ) -> Result<Self, LocalBinderError> {
        Self::builder(handler).build()
    }

    pub fn builder(
        handler: impl Fn(u16, i64) -> Result<i64, NonZeroI32> + Send + Sync + 'static,
    ) -> AppLocalBinderBuilder {
        AppLocalBinderBuilder {
            state: State {
                handler: Box::new(handler),
                fd_handler: None,
                bytes_handler: None,
                byte_reply_handler: None,
                sealed_reply_handler: None,
            },
        }
    }

    /// Enable the opt-in, fixed-schema, same-process descriptor transaction.
    /// The Rust handler owns the independent descriptor read from the parcel.
    /// No native Binder or descriptor is made discoverable outside this app.
    pub fn new_with_fd_handler(
        handler: impl Fn(u16, i64) -> Result<i64, NonZeroI32> + Send + Sync + 'static,
        fd_handler: impl Fn(u16, OwnedFd) -> Result<i64, NonZeroI32> + Send + Sync + 'static,
    ) -> Result<Self, LocalBinderError> {
        Self::builder(handler).with_fd_handler(fd_handler).build()
    }

    fn from_state(state: State) -> Result<Self, LocalBinderError> {
        let api = api()?;
        if ((state.fd_handler.is_some() || state.sealed_reply_handler.is_some()) && api.fd.is_none())
            || ((state.bytes_handler.is_some() || state.byte_reply_handler.is_some())
                && api.bytes.is_none())
        {
            return Err(LocalBinderError::DeviceUnsupported {
                requires: "AParcel_writeParcelFileDescriptor and AParcel_writeByteArray (Android 10, API 29)",
            });
        }
        let class = class(api)?;
        let state = Arc::new(state);
        let args = (&state as *const Arc<State>).cast_mut().cast();
        let binder =
            NonNull::new(unsafe { (api.new)(class, args) }).ok_or(LocalBinderError::NullResult)?;
        Ok(Self {
            api,
            binder,
            state,
            _thread: PhantomData,
        })
    }
    /// Create a native weak owner without extending the endpoint's lifetime.
    pub fn downgrade(&self) -> Result<WeakAppLocalBinder, LocalBinderError> {
        // SAFETY: the borrow keeps the original native Binder strongly
        // held until the NDK creates its independent weak reference.
        let binder = NonNull::new(unsafe { (self.api.weak_new)(self.binder.as_ptr()) })
            .ok_or(LocalBinderError::NullResult)?;
        Ok(WeakAppLocalBinder {
            api: self.api,
            binder,
            state: Arc::downgrade(&self.state),
            _thread: PhantomData,
        })
    }

    pub fn call_direct(&self, operation: u16, value: i64) -> Result<i64, LocalBinderError> {
        invoke(|| (self.state.handler)(operation, value))?.map_err(LocalBinderError::Rejected)
    }
    pub fn call_serialized(&self, operation: u16, value: i64) -> Result<i64, LocalBinderError> {
        self.transport().scalar(operation, value)
    }

    /// Pass one app-owned descriptor as a borrow. Android writes a
    /// duplicate and the opt-in handler receives an independent owner.
    /// The two descriptors may share an offset; this does not reopen the file.
    pub fn call_with_fd(
        &self,
        operation: u16,
        fd: BorrowedFd<'_>,
    ) -> Result<i64, LocalBinderError> {
        if self.state.fd_handler.is_none() {
            return Err(LocalBinderError::DescriptorHandlerNotConfigured);
        }
        let (write_fd, _) = self.api.fd.ok_or(LocalBinderError::DeviceUnsupported {
            requires: "AParcel_writeParcelFileDescriptor (Android 10, API 29)",
        })?;
        let transport = self.transport();
        let input = transport.prepare(operation)?;
        check("AParcel_writeParcelFileDescriptor", unsafe {
            write_fd(input.raw, fd.as_raw_fd())
        })?;
        transport.transact(input, CALL_FD)
    }

    /// Serialize a non-null bounded byte array to the same-process handler.
    /// Oversized payloads fail before any parcel is prepared.
    pub fn call_with_bytes(&self, operation: u16, bytes: &[u8]) -> Result<i64, LocalBinderError> {
        let handler = self
            .state
            .bytes_handler
            .as_ref()
            .ok_or(LocalBinderError::BytesHandlerNotConfigured)?;
        if bytes.len() > handler.maximum {
            return Err(LocalBinderError::BytePayloadTooLarge {
                maximum: handler.maximum,
            });
        }
        let size = bytes.len() as i32; // checked against the configured 64 KiB maximum.
        let (write, _) = self.api.bytes.ok_or(LocalBinderError::DeviceUnsupported {
            requires: "AParcel_writeByteArray (Android 10, API 29)",
        })?;
        let transport = self.transport();
        let input = transport.prepare(operation)?;
        check("AParcel_writeByteArray", unsafe {
            write(input.raw, bytes.as_ptr().cast(), size)
        })?;
        transport.transact(input, CALL_BYTES)
    }

    /// Call the bounded same-process byte reply handler. A successful reply
    /// owns its bytes independently of the native reply parcel and endpoint.
    pub fn exchange_bytes(
        &self,
        operation: u16,
        bytes: &[u8],
    ) -> Result<Vec<u8>, LocalBinderError> {
        self.exchange_bytes_using(operation, bytes, |parcel, read, maximum| {
            read_bounded(parcel, read, maximum).map_err(|code| LocalBinderError::Native {
                operation: "AParcel_readByteArray reply",
                code,
            })
        })
    }

    /// Copy a bounded same-process reply directly into caller storage,
    /// without allocating the caller's Rust reply vector. The handler
    /// still creates its reply and Binder still serializes the byte array.
    /// The same-process handler runs synchronously on this calling thread:
    /// do not hold locks it can re-enter or do unbounded work on the UI thread.
    /// Only a successful native copy returns an initialized prefix. Do not assume a returned error
    /// initializes any portion of the destination; the unused tail is never read.
    pub fn exchange_bytes_into<'out>(
        &self,
        operation: u16,
        bytes: &[u8],
        reply: &'out mut [MaybeUninit<u8>],
    ) -> Result<&'out [u8], LocalBinderError> {
        self.exchange_bytes_using(operation, bytes, |parcel, read, maximum| {
            read_reply_into(parcel, read, maximum, reply)
        })
    }

    fn exchange_bytes_using<T>(
        &self,
        operation: u16,
        bytes: &[u8],
        receive: impl FnOnce(*const Parcel, ReadBytes, usize) -> Result<T, LocalBinderError>,
    ) -> Result<T, LocalBinderError> {
        let handler = self
            .state
            .byte_reply_handler
            .as_ref()
            .ok_or(LocalBinderError::ByteReplyHandlerNotConfigured)?;
        if bytes.len() > handler.request_maximum {
            return Err(LocalBinderError::BytePayloadTooLarge {
                maximum: handler.request_maximum,
            });
        }
        let (write, read) = self.api.bytes.ok_or(LocalBinderError::DeviceUnsupported {
            requires: "AParcel_writeByteArray (Android 10, API 29)",
        })?;
        let transport = self.transport();
        let input = transport.prepare(operation)?;
        check("AParcel_writeByteArray", unsafe {
            write(input.raw, bytes.as_ptr().cast(), bytes.len() as i32)
        })?;
        let output = transport.transact_parcel(input, CALL_BYTE_REPLY)?;
        let mut envelope = 0;
        check("AParcel_readInt32 byte reply envelope", unsafe {
            (self.api.read32)(output.raw, &mut envelope)
        })?;
        match envelope {
            REPLY_OK => receive(output.raw, read, handler.reply_maximum),
            REPLY_REJECTED => {
                let mut code = 0;
                check("AParcel_readInt32 application status", unsafe {
                    (self.api.read32)(output.raw, &mut code)
                })?;
                Err(NonZeroI32::new(code).map_or(
                    LocalBinderError::InvalidByteReply,
                    LocalBinderError::Rejected,
                ))
            }
            REPLY_OVER_BUDGET => Err(LocalBinderError::ByteReplyTooLarge {
                maximum: handler.reply_maximum,
            }),
            _ => Err(LocalBinderError::InvalidByteReply),
        }
    }

    /// Exchange checked anonymous memory with this private endpoint. Binder
    /// transfers independent FD ownership; both sides recheck the complete
    /// immutable and non-executable seals before a descriptor is exposed.
    /// This is synchronous on the calling thread, not a Binder worker.
    pub fn exchange_sealed_memory(
        &self,
        operation: u16,
        memory: &SealedAppMemory,
    ) -> Result<SealedAppMemory, LocalBinderError> {
        let handler = self.state.sealed_reply_handler.as_ref()
            .ok_or(LocalBinderError::SealedReplyHandlerNotConfigured)?;
        self.transport().sealed_memory(operation, memory, handler.maximum)
    }

    fn transport(&self) -> LocalParcelTransport {
        LocalParcelTransport {
            api: self.api,
            binder: self.binder,
        }
    }
}

// A raw transport is internal only and never escapes the strong owner
// that constructs it. It does not receive a caller-chosen transaction code.
struct LocalParcelTransport {
    api: &'static Api,
    binder: NonNull<Binder>,
}

impl LocalParcelTransport {
    fn scalar(&self, operation: u16, value: i64) -> Result<i64, LocalBinderError> {
        let input = self.prepare(operation)?;
        check("AParcel_writeInt64", unsafe {
            (self.api.write64)(input.raw, value)
        })?;
        self.transact(input, CALL)
    }
    fn sealed_memory(
        &self,
        operation: u16,
        memory: &SealedAppMemory,
        maximum: usize,
    ) -> Result<SealedAppMemory, LocalBinderError> {
        if memory.len() > maximum {
            return Err(LocalBinderError::SealedPayloadTooLarge { maximum });
        }
        let (write, read) = self.api.fd.ok_or(LocalBinderError::DeviceUnsupported {
            requires: "AParcel_writeParcelFileDescriptor (Android 10, API 29)",
        })?;
        let input = self.prepare(operation)?;
        check("AParcel_writeParcelFileDescriptor sealed request", unsafe {
            write(input.raw, memory.as_fd().as_raw_fd())
        })?;
        let output = self.transact_parcel(input, CALL_SEALED_REPLY)?;
        let mut envelope = 0;
        check("AParcel_readInt32 sealed reply envelope", unsafe {
            (self.api.read32)(output.raw, &mut envelope)
        })?;
        match envelope {
            REPLY_OK => read_sealed_descriptor(output.raw, read, maximum)
                .map_err(|_| LocalBinderError::InvalidSealedReply),
            REPLY_REJECTED => {
                let mut code = 0;
                check("AParcel_readInt32 sealed application status", unsafe {
                    (self.api.read32)(output.raw, &mut code)
                })?;
                Err(NonZeroI32::new(code).map_or(
                    LocalBinderError::InvalidSealedReply,
                    LocalBinderError::Rejected,
                ))
            }
            REPLY_OVER_BUDGET => Err(LocalBinderError::SealedPayloadTooLarge {
                maximum,
            }),
            _ => Err(LocalBinderError::InvalidSealedReply),
        }
    }

    fn prepare(&self, operation: u16) -> Result<OwnedParcel<'_>, LocalBinderError> {
        let mut input = OwnedParcel {
            api: self.api,
            raw: ptr::null_mut(),
        };
        check("AIBinder_prepareTransaction", unsafe {
            (self.api.prepare)(self.binder.as_ptr(), &mut input.raw)
        })?;
        if input.raw.is_null() {
            return Err(LocalBinderError::NullResult);
        }
        check("AParcel_writeInt32", unsafe {
            (self.api.write32)(input.raw, i32::from(operation))
        })?;
        Ok(input)
    }

    fn transact_parcel<'parcel>(
        &'parcel self,
        mut input: OwnedParcel<'parcel>,
        code: u32,
    ) -> Result<OwnedParcel<'parcel>, LocalBinderError> {
        let mut output = OwnedParcel {
            api: self.api,
            raw: ptr::null_mut(),
        };
        // NDK takes ownership of the input parcel even on a failed transact.
        // Prevent Drop from deleting that same reference.
        let mut transferred = core::mem::replace(&mut input.raw, ptr::null_mut());
        check("AIBinder_transact own endpoint", unsafe {
            (self.api.transact)(
                self.binder.as_ptr(),
                code,
                &mut transferred,
                &mut output.raw,
                0,
            )
        })?;
        if output.raw.is_null() {
            return Err(LocalBinderError::NullResult);
        }
        Ok(output)
    }

    fn transact(&self, input: OwnedParcel<'_>, code: u32) -> Result<i64, LocalBinderError> {
        let output = self.transact_parcel(input, code)?;
        let mut reply = 0;
        check("AParcel_readInt32", unsafe {
            (self.api.read32)(output.raw, &mut reply)
        })?;
        if let Some(code) = NonZeroI32::new(reply) {
            return Err(LocalBinderError::Rejected(code));
        }
        let mut value = 0;
        check("AParcel_readInt64", unsafe {
            (self.api.read64)(output.raw, &mut value)
        })?;
        Ok(value)
    }
}
// SAFETY: callers retain a live strong reference and have already verified
// the native endpoint is same-process. Never associate a foreign endpoint:
// only compare with the exact existing native class object.
unsafe fn with_checked_app_transport<R>(
    binder: NonNull<c_void>,
    call: impl FnOnce(&LocalParcelTransport) -> Result<R, LocalBinderError>,
) -> Result<R, LocalBinderError> {
    let api = api()?;
    let binder = binder.cast();
    let Some(Some(expected)) = CLASS.get() else {
        return Err(LocalBinderError::UnexpectedEndpointClass);
    };
    if !ptr::eq(unsafe { (api.get_class)(binder.as_ptr()) }, expected.0.as_ptr()) {
        return Err(LocalBinderError::UnexpectedEndpointClass);
    }
    call(&LocalParcelTransport { api, binder })
}

pub(crate) unsafe fn call_scoped_app_binder(
    binder: NonNull<c_void>,
    operation: u16,
    value: i64,
) -> Result<i64, LocalBinderError> {
    unsafe { with_checked_app_transport(binder, |transport| transport.scalar(operation, value)) }
}

pub(crate) unsafe fn exchange_scoped_app_binder_memory(
    binder: NonNull<c_void>,
    operation: u16,
    memory: &SealedAppMemory,
) -> Result<SealedAppMemory, LocalBinderError> {
    unsafe {
        with_checked_app_transport(binder, |transport| {
            // The precise native class was checked above. Its immutable
            // user data belongs to on_create, and our strong native owner
            // prevents on_destroy. Read only the handler limit, not the
            // handler itself, so the call still traverses the NDK Parcel.
            let data = (transport.api.userdata)(transport.binder.as_ptr());
            let state = NonNull::new(data.cast::<Arc<State>>()).ok_or(LocalBinderError::NullResult)?;
            let maximum = state
                .as_ref()
                .sealed_reply_handler
                .as_ref()
                .ok_or(LocalBinderError::SealedReplyHandlerNotConfigured)?
                .maximum;
            transport.sealed_memory(operation, memory, maximum)
        })
    }
}

impl Drop for AppLocalBinder {
    fn drop(&mut self) {
        unsafe {
            (self.api.dec)(self.binder.as_ptr());
        }
    }
}
