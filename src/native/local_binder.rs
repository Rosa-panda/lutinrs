//! Fixed-schema, strictly application-local Binder endpoint. No service
//! manager lookup, foreign Binder import, raw transaction interface, system
//! service control, identity changes, or cross-process exposure.
use core::{
    ffi::{c_char, c_void},
    marker::PhantomData,
    num::NonZeroI32,
    ptr::{self, NonNull},
};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
    sync::{Arc, OnceLock},
};

#[repr(C)]
struct Binder {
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
const CALL: u32 = 1; // own private protocol; fixed public FIRST_CALL_TRANSACTION
const BAD_VALUE: i32 = -22;
const UNKNOWN_TRANSACTION: i32 = -74;
const FAILED_TRANSACTION: i32 = i32::MIN + 2;

type Handler = dyn Fn(u16, i64) -> Result<i64, NonZeroI32> + Send + Sync + 'static;
struct State {
    handler: Box<Handler>,
}

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}
struct Api {
    define: unsafe extern "C" fn(*const c_char, Create, Destroy, Transaction) -> *mut Class,
    new: unsafe extern "C" fn(*const Class, *mut c_void) -> *mut Binder,
    dec: unsafe extern "C" fn(*mut Binder),
    userdata: unsafe extern "C" fn(*mut Binder) -> *mut c_void,
    prepare: unsafe extern "C" fn(*mut Binder, *mut *mut Parcel) -> i32,
    transact:
        unsafe extern "C" fn(*mut Binder, u32, *mut *mut Parcel, *mut *mut Parcel, u32) -> i32,
    delete: unsafe extern "C" fn(*mut Parcel),
    write32: unsafe extern "C" fn(*mut Parcel, i32) -> i32,
    write64: unsafe extern "C" fn(*mut Parcel, i64) -> i32,
    read32: unsafe extern "C" fn(*const Parcel, *mut i32) -> i32,
    read64: unsafe extern "C" fn(*const Parcel, *mut i64) -> i32,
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
        let handle = NonNull::new(unsafe { dlopen(c"libbinder_ndk.so".as_ptr(), 2) })?;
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
    .ok_or(LocalBinderError::Unsupported)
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
        .ok_or(LocalBinderError::Unsupported)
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
fn invoke(
    state: &State,
    operation: u16,
    value: i64,
) -> Result<Result<i64, NonZeroI32>, LocalBinderError> {
    match catch_unwind(AssertUnwindSafe(|| (state.handler)(operation, value))) {
        Ok(result) => Ok(result),
        Err(payload) => {
            // Do not drop a potentially panicking custom payload in an FFI callback.
            core::mem::forget(payload);
            Err(LocalBinderError::HandlerPanicked)
        }
    }
}
unsafe extern "C" fn on_transact(
    binder: *mut Binder,
    code: u32,
    input: *const Parcel,
    output: *mut Parcel,
) -> i32 {
    if code != CALL {
        return UNKNOWN_TRANSACTION;
    }
    if binder.is_null() || input.is_null() || output.is_null() {
        return BAD_VALUE;
    }
    let Ok(api) = api() else {
        return FAILED_TRANSACTION;
    };
    let data = unsafe { (api.userdata)(binder) };
    if data.is_null() {
        return BAD_VALUE;
    }
    // The class is registered only by this module for its own instances.
    let state = unsafe { &*data.cast::<Arc<State>>() };
    let (mut operation, mut value) = (0, 0);
    let code = unsafe { (api.read32)(input, &mut operation) };
    if code != 0 {
        return code;
    }
    let code = unsafe { (api.read64)(input, &mut value) };
    if code != 0 {
        return code;
    }
    let Ok(operation) = u16::try_from(operation) else {
        return BAD_VALUE;
    };
    match invoke(state, operation, value) {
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
pub enum LocalBinderError {
    Unsupported,
    NullResult,
    HandlerPanicked,
    Rejected(NonZeroI32),
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for LocalBinderError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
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
impl AppLocalBinder {
    pub fn new(
        handler: impl Fn(u16, i64) -> Result<i64, NonZeroI32> + Send + Sync + 'static,
    ) -> Result<Self, LocalBinderError> {
        let api = api()?;
        let class = class(api)?;
        let state = Arc::new(State {
            handler: Box::new(handler),
        });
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
    pub fn call_direct(&self, operation: u16, value: i64) -> Result<i64, LocalBinderError> {
        invoke(&self.state, operation, value)?.map_err(LocalBinderError::Rejected)
    }
    pub fn call_serialized(&self, operation: u16, value: i64) -> Result<i64, LocalBinderError> {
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
        check("AParcel_writeInt64", unsafe {
            (self.api.write64)(input.raw, value)
        })?;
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
                CALL,
                &mut transferred,
                &mut output.raw,
                0,
            )
        })?;
        if output.raw.is_null() {
            return Err(LocalBinderError::NullResult);
        }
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
impl Drop for AppLocalBinder {
    fn drop(&mut self) {
        unsafe {
            (self.api.dec)(self.binder.as_ptr());
        }
    }
}
