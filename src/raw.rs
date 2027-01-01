//! Minimal direct JNI ABI boundary owned by LutinRS.
//!
//! This module has no jni-rs dependency. It exposes selected stable JNI
//! entries, with thread-bound ownership for class references.
use core::{
    ffi::{c_char, c_void, CStr},
    marker::PhantomData,
    ptr::NonNull,
};

#[path = "raw/android.rs"]
pub mod android;

type RawEnv = *const NativeInterface;
type VersionFn = unsafe extern "system" fn(*mut RawEnv) -> i32;
type FindClassFn = unsafe extern "system" fn(*mut RawEnv, *const c_char) -> *mut c_void;
type NewGlobalRefFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void) -> *mut c_void;
type DeleteRefFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void);
type GetDirectBufferAddressFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void) -> *mut c_void;
type GetDirectBufferCapacityFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void) -> i64;
type GetObjectRefTypeFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void) -> i32;
type RegisterNativesFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, *const NativeMethod, i32) -> i32;
type IsSameObjectFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void) -> u8;
type IsInstanceOfFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void) -> u8;
type GetMethodIdFn = unsafe extern "system" fn(
    *mut RawEnv,
    *mut c_void,
    *const c_char,
    *const c_char,
) -> *mut c_void;
type CallObjectMethodAFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void, *const JValue) -> *mut c_void;
type CallBooleanMethodAFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void, *const JValue) -> u8;
type CallFloatMethodAFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void, *const JValue) -> f32;
type CallDoubleMethodAFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void, *const JValue) -> f64;
type CallStaticFloatMethodAFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void, *const JValue) -> f32;
type CallLongMethodAFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void, *const JValue) -> i64;
type CallIntMethodAFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void, *const JValue) -> i32;
type NewStringFn = unsafe extern "system" fn(*mut RawEnv, *const u16, i32) -> *mut c_void;
type GetStringLengthFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void) -> i32;
type GetStringRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *mut u16);
type CallVoidMethodAFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void, *const JValue);
type GetObjectFieldFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void) -> *mut c_void;
type GetFloatFieldFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void) -> f32;
type GetBooleanFieldFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void) -> u8;
type GetLongFieldFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void) -> i64;
type GetIntFieldFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void) -> i32;
type GetStaticFieldIdFn = unsafe extern "system" fn(
    *mut RawEnv,
    *mut c_void,
    *const c_char,
    *const c_char,
) -> *mut c_void;
type GetStaticIntFieldFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void) -> i32;
type NewStringUtfFn = unsafe extern "system" fn(*mut RawEnv, *const c_char) -> *mut c_void;

#[repr(C)]
union JValue {
    object: *mut c_void,
    boolean: u8,
    int: i32,
    long: i64,
    float: f32,
    double: f64,
}

type AllocObjectFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void) -> *mut c_void;
type NewObjectAFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, *mut c_void, *const JValue) -> *mut c_void;
type GetArrayLengthFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void) -> i32;
type GetObjectArrayElementFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32) -> *mut c_void;
type NewObjectArrayFn =
    unsafe extern "system" fn(*mut RawEnv, i32, *mut c_void, *mut c_void) -> *mut c_void;
type SetObjectArrayElementFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, *mut c_void);
type NewPrimitiveArrayFn = unsafe extern "system" fn(*mut RawEnv, i32) -> *mut c_void;
type GetCharArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *mut u16);
type SetCharArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *const u16);
type GetShortArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *mut i16);
type SetShortArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *const i16);
type GetIntArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *mut i32);
type GetLongArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *mut i64);
type GetFloatArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *mut f32);
type SetFloatArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *const f32);
type GetDoubleArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *mut f64);
type SetDoubleArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *const f64);
type SetIntArrayRegionFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *const i32);
type SetLongArrayRegionFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *const i64);
type GetBooleanArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *mut u8);
type SetBooleanArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *const u8);
type GetByteArrayRegionFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *mut i8);
type SetByteArrayRegionFn =
    unsafe extern "system" fn(*mut RawEnv, *mut c_void, i32, i32, *const i8);

type RawVm = *const InvokeInterface;
type GetJavaVmFn = unsafe extern "system" fn(*mut RawEnv, *mut *mut RawVm) -> i32;
type AttachFn = unsafe extern "system" fn(*mut RawVm, *mut *mut RawEnv, *mut c_void) -> i32;
type DetachFn = unsafe extern "system" fn(*mut RawVm) -> i32;
type ThrowFn = unsafe extern "system" fn(*mut RawEnv, *mut c_void) -> i32;
type ExceptionOccurredFn = unsafe extern "system" fn(*mut RawEnv) -> *mut c_void;
type ExceptionClearFn = unsafe extern "system" fn(*mut RawEnv);
type GetEnvFn = unsafe extern "system" fn(*mut RawVm, *mut *mut c_void, i32) -> i32;
const JNI_VERSION_1_6: i32 = 0x0001_0006;
const JNI_EDETACHED: i32 = -2;

#[repr(C)]
struct InvokeInterface {
    reserved: [*mut c_void; 3],
    _destroy_java_vm: Slot,
    attach_current_thread: Option<AttachFn>,
    detach_current_thread: Option<DetachFn>,
    get_env: Option<GetEnvFn>,
}

type Slot = Option<unsafe extern "system" fn()>;
type ExceptionCheckFn = unsafe extern "system" fn(*mut RawEnv) -> u8;

#[repr(C)]
struct NativeInterface {
    reserved: [*mut c_void; 4],
    get_version: Option<VersionFn>,
    _define_class: Slot,
    find_class: Option<FindClassFn>,
    _before_throw: [Slot; 6],
    throw: Option<ThrowFn>,
    _throw_new: Slot,
    exception_occurred: Option<ExceptionOccurredFn>,
    exception_describe: Option<ExceptionClearFn>,
    exception_clear: Option<ExceptionClearFn>,
    _before_global_refs: [Slot; 3],
    new_global_ref: Option<NewGlobalRefFn>,
    delete_global_ref: Option<DeleteRefFn>,
    delete_local_ref: Option<DeleteRefFn>,
    is_same_object: Option<IsSameObjectFn>,
    new_local_ref: Option<NewGlobalRefFn>,
    _ensure_local_capacity: Slot,
    alloc_object: Option<AllocObjectFn>,
    _before_new_object_a: [Slot; 2],
    new_object_a: Option<NewObjectAFn>,
    _get_object_class: Slot,
    is_instance_of: Option<IsInstanceOfFn>,
    get_method_id: Option<GetMethodIdFn>,
    _before_call_object: [Slot; 2],
    call_object_method_a: Option<CallObjectMethodAFn>,
    _before_call_boolean: [Slot; 2],
    call_boolean_method_a: Option<CallBooleanMethodAFn>,
    _before_call_int: [Slot; 11],
    call_int_method_a: Option<CallIntMethodAFn>,
    _before_call_long: [Slot; 2],
    call_long_method_a: Option<CallLongMethodAFn>,
    _before_call_float: [Slot; 2],
    call_float_method_a: Option<CallFloatMethodAFn>,
    _before_call_double: [Slot; 2],
    call_double_method_a: Option<CallDoubleMethodAFn>,
    _before_call_void: [Slot; 2],
    call_void_method_a: Option<CallVoidMethodAFn>,
    _before_get_field_id: [Slot; 30],
    get_field_id: Option<GetStaticFieldIdFn>,
    get_object_field: Option<GetObjectFieldFn>,
    get_boolean_field: Option<GetBooleanFieldFn>,
    _before_get_int_field: [Slot; 3],
    get_int_field: Option<GetIntFieldFn>,
    get_long_field: Option<GetLongFieldFn>,
    get_float_field: Option<GetFloatFieldFn>,
    _before_get_static_method_id: [Slot; 10],
    get_static_method_id: Option<GetMethodIdFn>,
    _before_call_static_object: [Slot; 2],
    call_static_object_method_a: Option<CallObjectMethodAFn>,
    _before_call_static_boolean: [Slot; 2],
    call_static_boolean_method_a: Option<CallBooleanMethodAFn>,
    _before_call_static_int: [Slot; 11],
    call_static_int_method_a: Option<CallIntMethodAFn>,
    _before_call_static_long: [Slot; 2],
    call_static_long_method_a: Option<CallLongMethodAFn>,
    _before_call_static_float: [Slot; 2],
    call_static_float_method_a: Option<CallStaticFloatMethodAFn>,
    _before_get_static_field_id: [Slot; 6],
    get_static_field_id: Option<GetStaticFieldIdFn>,
    get_static_object_field: Option<GetObjectFieldFn>,
    _before_get_static_int_field: [Slot; 4],
    get_static_int_field: Option<GetStaticIntFieldFn>,
    _before_new_string: [Slot; 12],
    new_string: Option<NewStringFn>,
    get_string_length: Option<GetStringLengthFn>,
    _before_new_string_utf: [Slot; 2],
    new_string_utf: Option<NewStringUtfFn>,
    _before_array_length: [Slot; 3],
    get_array_length: Option<GetArrayLengthFn>,
    new_object_array: Option<NewObjectArrayFn>,
    get_object_array_element: Option<GetObjectArrayElementFn>,
    set_object_array_element: Option<SetObjectArrayElementFn>,
    _new_boolean_array: Slot,
    new_byte_array: Option<NewPrimitiveArrayFn>,
    _before_new_int_array: [Slot; 2],
    new_int_array: Option<NewPrimitiveArrayFn>,
    new_long_array: Option<NewPrimitiveArrayFn>,
    new_float_array: Option<NewPrimitiveArrayFn>,
    _before_get_boolean_array_region: [Slot; 17],
    get_boolean_array_region: Option<GetBooleanArrayRegionFn>,
    get_byte_array_region: Option<GetByteArrayRegionFn>,
    get_char_array_region: Option<GetCharArrayRegionFn>,
    get_short_array_region: Option<GetShortArrayRegionFn>,
    get_int_array_region: Option<GetIntArrayRegionFn>,
    get_long_array_region: Option<GetLongArrayRegionFn>,
    get_float_array_region: Option<GetFloatArrayRegionFn>,
    get_double_array_region: Option<GetDoubleArrayRegionFn>,
    set_boolean_array_region: Option<SetBooleanArrayRegionFn>,
    set_byte_array_region: Option<SetByteArrayRegionFn>,
    set_char_array_region: Option<SetCharArrayRegionFn>,
    set_short_array_region: Option<SetShortArrayRegionFn>,
    set_int_array_region: Option<SetIntArrayRegionFn>,
    set_long_array_region: Option<SetLongArrayRegionFn>,
    set_float_array_region: Option<SetFloatArrayRegionFn>,
    set_double_array_region: Option<SetDoubleArrayRegionFn>,
    register_natives: Option<RegisterNativesFn>,
    _before_get_java_vm: [Slot; 3],
    get_java_vm: Option<GetJavaVmFn>,
    get_string_region: Option<GetStringRegionFn>,
    _before_new_weak_global_ref: [Slot; 5],
    new_weak_global_ref: Option<NewGlobalRefFn>,
    delete_weak_global_ref: Option<DeleteRefFn>,
    exception_check: Option<ExceptionCheckFn>,
    _new_direct_byte_buffer: Slot,
    get_direct_buffer_address: Option<GetDirectBufferAddressFn>,
    get_direct_buffer_capacity: Option<GetDirectBufferCapacityFn>,
    get_object_ref_type: Option<GetObjectRefTypeFn>,
}

// Check the actual shipping Rust tables on every target, not a rewritten
// test-only table. The independent NDK C check validates the same indexes.
macro_rules! assert_jni_slots {
    ($table:ty; $($slot:ident = $index:literal),+ $(,)?) => {
        $(assert!(core::mem::offset_of!($table, $slot)
            == $index * core::mem::size_of::<*mut c_void>(), stringify!($slot));)+
    };
}

const _: () = {
    let size = core::mem::size_of::<*mut c_void>();
    assert!(core::mem::size_of::<Slot>() == size);
    assert!(core::mem::size_of::<NativeInterface>() == 233 * size);
    assert!(core::mem::size_of::<InvokeInterface>() == 7 * size);
    assert_jni_slots!(NativeInterface;
        get_version = 4,
        find_class = 6,
        throw = 13,
        exception_occurred = 15,
        exception_describe = 16,
        exception_clear = 17,
        new_global_ref = 21,
        delete_global_ref = 22,
        delete_local_ref = 23,
        is_same_object = 24,
        new_local_ref = 25,
        alloc_object = 27,
        new_object_a = 30,
        is_instance_of = 32,
        get_method_id = 33,
        call_object_method_a = 36,
        call_boolean_method_a = 39,
        call_int_method_a = 51,
        call_long_method_a = 54,
        call_float_method_a = 57,
        call_double_method_a = 60,
        call_void_method_a = 63,
        get_field_id = 94,
        get_object_field = 95,
        get_boolean_field = 96,
        get_int_field = 100,
        get_long_field = 101,
        get_float_field = 102,
        get_static_method_id = 113,
        call_static_object_method_a = 116,
        call_static_boolean_method_a = 119,
        call_static_int_method_a = 131,
        call_static_long_method_a = 134,
        call_static_float_method_a = 137,
        get_static_field_id = 144,
        get_static_object_field = 145,
        get_static_int_field = 150,
        new_string = 163,
        get_string_length = 164,
        new_string_utf = 167,
        get_array_length = 171,
        new_object_array = 172,
        get_object_array_element = 173,
        set_object_array_element = 174,
        new_byte_array = 176,
        new_int_array = 179,
        new_long_array = 180,
        new_float_array = 181,
        get_boolean_array_region = 199,
        get_byte_array_region = 200,
        get_char_array_region = 201,
        get_short_array_region = 202,
        get_int_array_region = 203,
        get_long_array_region = 204,
        get_float_array_region = 205,
        get_double_array_region = 206,
        set_boolean_array_region = 207,
        set_byte_array_region = 208,
        set_char_array_region = 209,
        set_short_array_region = 210,
        set_int_array_region = 211,
        set_long_array_region = 212,
        set_float_array_region = 213,
        set_double_array_region = 214,
        register_natives = 215,
        get_java_vm = 219,
        get_string_region = 220,
        new_weak_global_ref = 226,
        delete_weak_global_ref = 227,
        exception_check = 228,
        get_direct_buffer_address = 230,
        get_direct_buffer_capacity = 231,
        get_object_ref_type = 232,
    );
    assert_jni_slots!(InvokeInterface;
        attach_current_thread = 4,
        detach_current_thread = 5,
        get_env = 6,
    );
    assert!(core::mem::size_of::<JValue>() == 8);
    assert!(core::mem::align_of::<JValue>() == core::mem::align_of::<i64>());
    assert!(core::mem::size_of::<NativeMethod<'_>>() == 3 * size);
    assert_jni_slots!(NativeMethod<'_>;
        name = 0,
        descriptor = 1,
        function = 2,
    );
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    NullEnv,
    NullVm,
    WrongVm,
    UnexpectedReferenceKind(i32),
    VmStatus { function: &'static str, code: i32 },
    NullTable,
    PendingException,
    AttachmentException,
    MissingFunction(&'static str),
    NullResult(&'static str),
    UnexpectedJavaType(&'static str),
    InvalidClassName,
    InvalidFieldName,
    StringTooLong,
    InvalidUtf16,
    InvalidDirectoryPath,
    InvalidStorageCapacity,
    InvalidComponentName,
    InvalidActivityResultCode,
    InvalidDocumentRequest,
    InvalidServiceRequest,
    InvalidLocaleTag,
    InvalidDocumentDescriptor,
    InvalidPreferenceName,
    InvalidPreferenceValue,
    InvalidNotification,
    InvalidPermissionRequest,
    InvalidPermissionResult,
    TooManyNativeMethods,
    WrongDefiningLoader,
    ByteBufferTooLarge,
    ArrayTooLarge,
    InvalidBooleanArrayValue,
    ArrayAllocationFailed,
    InvalidMemoryInfo,
    InvalidAudioOutputHint,
    InvalidWindowBounds,
    InvalidWindowInsetsAnimation,
    InvalidClockValue,
    InvalidCallbackDelay,
    CommunicationAudioBusy,
    CommunicationAudioClosed,
    CommunicationCleanupRequired,
    CommunicationOutputUnavailable,
    CommunicationRouteUnavailable,
    CommunicationFocusCallbackUnavailable,
    CommunicationPermissionUnavailable,
    CommunicationCleanupFailed(i32),
    RegisterNativesFailed(i32),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NullVm => f.write_str("JavaVM pointer is null"),
            Self::UnexpectedReferenceKind(kind) => {
                write!(f, "unexpected platform JNI reference kind {kind}")
            }
            Self::WrongVm => f.write_str("JNI reference belongs to a different JavaVM"),
            Self::VmStatus { function, code } => write!(f, "{function} returned JNI status {code}"),
            Self::NullEnv => f.write_str("JNIEnv pointer is null"),
            Self::NullTable => f.write_str("JNI function table is null"),
            Self::AttachmentException => {
                f.write_str("a Java exception remained on the owned native attachment")
            }
            Self::PendingException => f.write_str("JNI call requires no pending Java exception"),
            Self::MissingFunction(name) => write!(f, "JNI table does not contain {name}"),
            Self::NullResult(name) => write!(f, "{name} returned null without a Java exception"),
            Self::UnexpectedJavaType(expected) => write!(f, "expected Java type {expected}"),
            Self::StringTooLong => f.write_str("Java string length is outside the supported range"),
            Self::InvalidAudioOutputHint => f.write_str("Android returned a malformed low-latency output hint"),
            Self::InvalidWindowBounds => f.write_str("Android returned inverted window bounds"),
            Self::InvalidWindowInsetsAnimation => write!(f, "invalid Android window-inset animation progress"),
            Self::InvalidPermissionResult => f.write_str("invalid or mismatched Android permission result data"),
            Self::InvalidPermissionRequest => f.write_str(
                "expected non-empty, distinct permission names and a nonnegative request code",
            ),
            Self::InvalidNotification => {
                f.write_str("notification requires an app channel and valid label or icon")
            }
            Self::InvalidPreferenceValue => {
                f.write_str("preference string set contains a null value")
            }
            Self::InvalidPreferenceName => {
                f.write_str("expected a non-empty app-private preference filename")
            }
            Self::InvalidDocumentDescriptor => f.write_str("Android did not transfer a valid document file descriptor"),
            Self::InvalidServiceRequest => f.write_str("this foreground service or permission request is not declared or not valid now"),
            Self::InvalidLocaleTag => f.write_str("expected a nonempty single BCP47 language tag"),
            Self::InvalidDocumentRequest => f.write_str("check the MIME filter, save filename, picker selection limit and returned content URIs"),
            Self::InvalidActivityResultCode => {
                f.write_str("invalid Activity request or custom result code")
            }
            Self::InvalidComponentName => {
                f.write_str("expected a class name in the supplied app package")
            }
            Self::InvalidStorageCapacity => f.write_str("Android returned a negative storage byte count"),
            Self::InvalidDirectoryPath => {
                f.write_str("Android did not return a usable absolute directory path")
            }
            Self::InvalidUtf16 => f.write_str("Java string contains an unpaired UTF-16 surrogate"),
            Self::InvalidFieldName => f.write_str("expected a non-empty ASCII JNI field name"),
            Self::InvalidClassName => f.write_str("expected a non-empty ASCII JNI class name"),
            Self::InvalidBooleanArrayValue => {
                f.write_str("Java boolean region accepts only JNI_FALSE (0) or JNI_TRUE (1)")
            }
            Self::ArrayTooLarge => {
                f.write_str("array exceeds the caller-provided size limit or JNI jsize")
            }
            Self::CommunicationAudioBusy => f.write_str("app communication audio already has an owner or cleanup is unresolved"),
            Self::CommunicationCleanupRequired => f.write_str("uncertain app audio resource acquisition requires cleanup before reuse"),
            Self::CommunicationOutputUnavailable => f.write_str("audio output gate is already attached or its callback has ended"),
            Self::CommunicationFocusCallbackUnavailable => f.write_str("focus callback requires the active request and its exact app listener"),
            Self::CommunicationRouteUnavailable => f.write_str("communication route requires the same active authorized app session"),
            Self::CommunicationAudioClosed => f.write_str("communication audio session is closed"),
            Self::CommunicationPermissionUnavailable => f.write_str("app lacks its normal MODIFY_AUDIO_SETTINGS permission"),
            Self::CommunicationCleanupFailed(code) => write!(f, "Android communication focus cleanup returned {code}"),
            Self::InvalidCallbackDelay => f.write_str("callback delay exceeds Android long milliseconds"),
            Self::InvalidClockValue => f.write_str("Android returned a negative monotonic clock reading"),
            Self::InvalidMemoryInfo => {
                f.write_str("Android returned invalid negative or zero memory limits")
            }
            Self::ArrayAllocationFailed => {
                f.write_str("could not allocate storage for a Java array")
            }
            Self::ByteBufferTooLarge => f.write_str("byte buffer length exceeds JNI jsize"),
            Self::TooManyNativeMethods => f.write_str("too many native methods for JNI jint count"),
            Self::WrongDefiningLoader => {
                f.write_str("class was not defined by the supplied loader")
            }
            Self::RegisterNativesFailed(code) => {
                write!(f, "RegisterNatives failed with status {code}")
            }
        }
    }
}

impl std::error::Error for Error {}

/// View of a live JNI environment on the current thread. It cannot be
/// transferred or shared across threads.
///
/// ```compile_fail
/// fn requires_send_sync<T: Send + Sync>() {}
/// requires_send_sync::<lutin_android_bridge::raw::Env<'static>>();
/// ```
pub struct Env<'thread> {
    ptr: NonNull<RawEnv>,
    _thread: PhantomData<&'thread mut RawEnv>,
}

/// A borrowed, live JavaVM handle. The VM may be queried across threads,
/// but the environment returned by GetEnv is usable only on its own thread.
pub struct Vm<'vm> {
    ptr: NonNull<RawVm>,
    _lifetime: PhantomData<&'vm ()>,
}

// SAFETY: the JNI invocation interface expressly permits sharing JavaVM
// across threads. We never destroy it or expose a cross-thread Env.
unsafe impl Send for Vm<'_> {}
// SAFETY: no thread-affine state is stored in this wrapper.
unsafe impl Sync for Vm<'_> {}

// Only created for an attachment owned by this invocation, on this thread.
struct Attachment {
    vm: NonNull<RawVm>,
    detach: Option<DetachFn>,
}

impl Attachment {
    fn finish(&mut self) -> Result<(), Error> {
        let Some(detach) = self.detach.take() else {
            return Ok(());
        };
        // SAFETY: this guard still owns the current thread's attachment.
        // Taking the function out prevents an automatic second detach.
        let code = unsafe { detach(self.vm.as_ptr()) };
        if code == 0 {
            Ok(())
        } else {
            Err(Error::VmStatus {
                function: "DetachCurrentThread",
                code,
            })
        }
    }
}

impl Drop for Attachment {
    fn drop(&mut self) {
        // Best effort if Rust unwinds. The normal path returns status errors.
        let _ = self.finish();
    }
}

impl<'vm> Vm<'vm> {
    /// Borrow the raw JavaVM pointer. This does not extend its lifetime
    /// or transfer ownership of the VM.
    pub fn as_raw(&self) -> *mut c_void {
        self.ptr.as_ptr().cast()
    }

    /// Borrow a VM supplied by the Android app or the JVM.
    ///
    /// # Safety
    /// A non-null pointer must be a live, aligned JNI JavaVM* for the entire
    /// chosen lifetime, with an invocation interface supporting JNI 1.6.
    pub unsafe fn from_raw(ptr: *mut c_void) -> Result<Self, Error> {
        let ptr = NonNull::new(ptr.cast::<RawVm>()).ok_or(Error::NullVm)?;
        let vm = Self {
            ptr,
            _lifetime: PhantomData,
        };
        vm.table()?;
        Ok(vm)
    }

    fn table(&self) -> Result<*const InvokeInterface, Error> {
        // SAFETY: the supplied handle is a live JavaVM*.
        let table = unsafe { self.ptr.as_ptr().read() };
        if table.is_null() {
            Err(Error::NullTable)
        } else {
            Ok(table)
        }
    }

    fn current_ptr(&self) -> Result<Option<NonNull<c_void>>, Error> {
        let table = self.table()?;
        // SAFETY: JNI invocation interface slot 6 is GetEnv.
        let get_env = unsafe { core::ptr::addr_of!((*table).get_env).read() }
            .ok_or(Error::MissingFunction("GetEnv"))?;
        let mut env = core::ptr::null_mut();
        // SAFETY: the VM is live, and env is an out pointer to a writable slot.
        let status = unsafe { get_env(self.ptr.as_ptr(), &mut env, JNI_VERSION_1_6) };
        match status {
            JNI_EDETACHED => Ok(None),
            0 => NonNull::new(env).map(Some).ok_or(Error::NullEnv),
            code => Err(Error::VmStatus {
                function: "GetEnv",
                code,
            }),
        }
    }

    pub(crate) fn check_env(&self, env: &Env<'_>) -> Result<(), Error> {
        if env.java_vm()?.ptr == self.ptr {
            Ok(())
        } else {
            Err(Error::WrongVm)
        }
    }

    /// Keep a class reachable independently of the creating JNI frame.
    /// The owner VM must outlive this guard. Unlike the scoped GlobalClass,
    /// this reference is usable across attached Rust threads of that VM.
    pub fn keep_class<'owner>(
        &'owner self,
        class: &LocalClass<'_, '_>,
    ) -> Result<VmGlobalClass<'owner, 'vm>, Error> {
        self.keep_reference(&class.0, GlobalRefKind::Strong).map(VmGlobalClass)
    }

    /// Retain an app-owned object independently of its creating JNI frame.
    /// The reference can be duplicated on attached threads, but the object
    /// may still have Android-specific thread/lifecycle requirements.
    pub fn keep_instance<'owner>(
        &'owner self,
        instance: &LocalInstance<'_, '_>,
    ) -> Result<VmGlobalInstance<'owner, 'vm>, Error> {
        self.keep_reference(&instance.0, GlobalRefKind::Strong).map(VmGlobalInstance)
    }

    /// Hold an app-owned object without keeping it reachable. Use
    /// `VmWeakInstance::local` before any invocation. This does not
    /// change Android's thread ownership or lifecycle.
    pub fn keep_weak_instance<'owner>(
        &'owner self, instance: &LocalInstance<'_, '_>,
    ) -> Result<VmWeakInstance<'owner, 'vm>, Error> {
        self.keep_reference(&instance.0, GlobalRefKind::Weak).map(VmWeakInstance)
    }

    fn keep_reference<'owner>(
        &'owner self,
        value: &OwnedRef<'_, '_>,
        kind: GlobalRefKind,
    ) -> Result<VmOwnedRef<'owner, 'vm>, Error> {
        self.check_env(value.env)?;
        let env = value.env;
        let table = env.ready_table()?;
        // SAFETY: choose the checked JNI constructor and its matching destructor.
        let (new, delete, new_name, delete_name) = unsafe {
            match kind {
                GlobalRefKind::Strong => (
                    core::ptr::addr_of!((*table).new_global_ref).read(),
                    core::ptr::addr_of!((*table).delete_global_ref).read(),
                    "NewGlobalRef", "DeleteGlobalRef",
                ),
                GlobalRefKind::Weak => (
                    core::ptr::addr_of!((*table).new_weak_global_ref).read(),
                    core::ptr::addr_of!((*table).delete_weak_global_ref).read(),
                    "NewWeakGlobalRef", "DeleteWeakGlobalRef",
                ),
            }
        };
        let new = new.ok_or(Error::MissingFunction(new_name))?;
        let delete = delete.ok_or(Error::MissingFunction(delete_name))?;
        // SAFETY: live value is in the same VM as self.
        let ptr = unsafe { new(env.ptr.as_ptr(), value.ptr.as_ptr()) };
        let global = env.owned_ref(ptr, delete, new_name)?;
        let ptr = global.ptr;
        core::mem::forget(global);
        Ok(VmOwnedRef { vm: self, ptr: Some(ptr), kind })
    }

    /// Run with the current thread's already-attached JNI 1.6 environment.
    /// Returns None on a detached thread. Never attaches or detaches,
    /// changes no exception state, and cannot return a borrowed Env.
    pub fn with_current_env<T>(
        &self,
        run: impl for<'frame> FnOnce(&Env<'frame>) -> T,
    ) -> Result<Option<T>, Error> {
        let Some(ptr) = self.current_ptr()? else {
            return Ok(None);
        };
        // SAFETY: GetEnv succeeded on this thread and the callback cannot
        // retain the borrowed environment, which this method does not own.
        Ok(Some(run(&unsafe { Env::from_raw(ptr.as_ptr()) }?)))
    }

    /// Attach only if necessary, run on the current thread, and detach only
    /// an attachment created here. An already-attached caller keeps its JNI
    /// environment and pending Java exception state.
    ///
    /// On a newly attached thread, any exception left by the callback is
    /// cleared before detaching and reported as AttachmentException. Handle
    /// Java errors inside the callback if you need their details.
    pub fn with_attached_env<T>(
        &self,
        run: impl for<'frame> FnOnce(&Env<'frame>) -> T,
    ) -> Result<T, Error> {
        if let Some(ptr) = self.current_ptr()? {
            // SAFETY: live borrowed environment from GetEnv on this thread.
            return Ok(run(&unsafe { Env::from_raw(ptr.as_ptr()) }?));
        }
        let table = self.table()?;
        // SAFETY: invocation interface slots 4 and 5, checked together so
        // an attachment is never acquired without a cleanup operation.
        let (attach, detach) = unsafe {
            (
                core::ptr::addr_of!((*table).attach_current_thread).read(),
                core::ptr::addr_of!((*table).detach_current_thread).read(),
            )
        };
        let attach = attach.ok_or(Error::MissingFunction("AttachCurrentThread"))?;
        let detach = detach.ok_or(Error::MissingFunction("DetachCurrentThread"))?;
        let mut ptr = core::ptr::null_mut();
        // SAFETY: current thread is detached and output pointer is writable.
        let code = unsafe { attach(self.ptr.as_ptr(), &mut ptr, core::ptr::null_mut()) };
        if code != 0 {
            return Err(Error::VmStatus {
                function: "AttachCurrentThread",
                code,
            });
        }
        let mut guard = Attachment {
            vm: self.ptr,
            detach: Some(detach),
        };
        let result = (|| {
            // SAFETY: attach succeeded on this thread; guard outlives the Env.
            let env = unsafe { Env::from_raw(ptr.cast()) }?;
            let table = env.table()?;
            // SAFETY: exception cleanup is valid even when one is pending.
            let clear = unsafe { core::ptr::addr_of!((*table).exception_clear).read() }
                .ok_or(Error::MissingFunction("ExceptionClear"))?;
            let result = run(&env);
            if env.exception_pending()? {
                // Newly attached Rust threads have no Java caller to receive it.
                unsafe { clear(env.ptr.as_ptr()) };
                return Err(Error::AttachmentException);
            }
            Ok(result)
        })();
        guard.finish()?;
        result
    }
}

/// A class reference local to the current JNI call and local reference frame.
/// Dropping it releases the reference, even during a pending Java exception.
pub struct LocalClass<'env, 'thread>(OwnedRef<'env, 'thread>);

/// A global class reference that keeps the class reachable until dropped.
/// This initial API ties cleanup to the creating environment. It is not
/// a cross-thread or cross-attachment cache.
pub struct GlobalClass<'env, 'thread>(OwnedRef<'env, 'thread>);

/// A VM-owned global class reference, with no producer JNIEnv stored.
/// JNI global references are usable by attached threads of the same VM.
/// The guard keeps the class (and its defining loader) reachable; retaining
/// it indefinitely can prevent class unloading. Use a bounded owner.
///
/// ```compile_fail
/// use lutin_android_bridge::raw::{LocalClass, Vm, VmGlobalClass};
/// fn escape<'vm>(vm: Vm<'vm>, class: &LocalClass<'_, '_>) -> VmGlobalClass<'vm, 'vm> {
///     vm.keep_class(class).unwrap()
/// }
/// ```
pub struct VmGlobalClass<'owner, 'vm>(VmOwnedRef<'owner, 'vm>);

/// VM-owned app object reference. Reference ownership is independent of
/// a creating JNIEnv; invoking Android methods still requires the proper
/// app thread / lifecycle. Explicit close releases only the JNI reference,
/// not any outstanding Android callback or registration.
///
/// ```compile_fail
/// use lutin_android_bridge::raw::{LocalInstance, Vm, VmGlobalInstance};
/// fn escape<'vm>(vm: Vm<'vm>, instance: &LocalInstance<'_, '_>) -> VmGlobalInstance<'vm, 'vm> {
///     vm.keep_instance(instance).unwrap()
/// }
/// ```
pub struct VmGlobalInstance<'owner, 'vm>(VmOwnedRef<'owner, 'vm>);

/// Non-owning object reachability with VM-owned weak reference cleanup.
/// The reference does not extend the object's lifetime and has no raw
/// dereference operation. Release does not cancel any Android activity.
pub struct VmWeakInstance<'owner, 'vm>(VmOwnedRef<'owner, 'vm>);

#[derive(Clone, Copy)]
enum GlobalRefKind {
    Strong,
    Weak,
}

struct VmOwnedRef<'owner, 'vm> {
    vm: &'owner Vm<'vm>,
    ptr: Option<NonNull<c_void>>,
    kind: GlobalRefKind,
}

// SAFETY: this owns a JNI global reference, not a local reference or a
// JNIEnv. JNI permits global references on any attached thread of the VM.
// The referenced VM outlives all uses by the borrowed owner.
unsafe impl Send for VmOwnedRef<'_, '_> {}
// SAFETY: read-only access only duplicates the reference in the caller's
// own JNI frame. Destruction requires exclusive ownership.
unsafe impl Sync for VmOwnedRef<'_, '_> {}

impl VmGlobalClass<'_, '_> {
    /// Make a distinct frame-local class reference on an attached same-VM thread.
    pub fn local<'env, 'thread>(
        &self,
        env: &'env Env<'thread>,
    ) -> Result<LocalClass<'env, 'thread>, Error> {
        self.0.local(env).map(LocalClass)
    }
    /// Release the global class reference explicitly.
    pub fn close(self) -> Result<(), Error> {
        self.0.close()
    }
}

impl VmGlobalInstance<'_, '_> {
    /// Duplicate this reference into the attached caller's local JNI frame.
    pub fn local<'env, 'thread>(
        &self,
        env: &'env Env<'thread>,
    ) -> Result<LocalInstance<'env, 'thread>, Error> {
        self.0.local(env).map(LocalInstance)
    }
    /// Compare this owned strong global with a live same-VM callback object.
    /// No local promotion is necessary for IsSameObject.
    ///
    /// # Safety
    /// `value` must be a live strong JNI reference usable by this env.
    #[cfg(any(all(feature = "ui", target_os = "android"), test))]
    unsafe fn same_live_object(&self, env: &Env<'_>, value: NonNull<c_void>) -> Result<bool, Error> {
        self.0.vm.check_env(env)?;
        let global = self.0.ptr.ok_or(Error::NullResult("closed global reference"))?;
        // SAFETY: this guard retains a strong global from this VM until
        // the call ends; the caller guarantees the other live reference.
        unsafe { env.is_same_object(global, value) }
    }

    /// Release the global reference explicitly. Not a callback cancellation.
    pub fn close(self) -> Result<(), Error> {
        self.0.close()
    }
}

impl VmWeakInstance<'_, '_> {
    /// Try to acquire a strong local reference on this attached thread.
    /// None means the VM did not return a reference and no Java exception
    /// was pending. An active Java exception is never converted to None.
    pub fn local<'env, 'thread>(
        &self, env: &'env Env<'thread>,
    ) -> Result<Option<LocalInstance<'env, 'thread>>, Error> {
        Ok(self.0.try_local(env)?.map(LocalInstance))
    }

    /// Delete the weak global reference, not the object or app registration.
    pub fn close(self) -> Result<(), Error> {
        self.0.close()
    }
}

impl VmOwnedRef<'_, '_> {
    /// Make a distinct, frame-local reference on an attached thread.
    /// Reject the wrong VM before using the global reference there.
    fn local<'env, 'thread>(
        &self,
        env: &'env Env<'thread>,
    ) -> Result<OwnedRef<'env, 'thread>, Error> {
        self.try_local(env)?.ok_or(Error::NullResult("NewLocalRef"))
    }

    fn try_local<'env, 'thread>(
        &self, env: &'env Env<'thread>,
    ) -> Result<Option<OwnedRef<'env, 'thread>>, Error> {
        self.vm.check_env(env)?;
        let global = self.ptr.ok_or(Error::NullResult("closed global reference"))?;
        // SAFETY: global is a live strong or weak JNI handle from this VM.
        unsafe { env.try_promote_global_ref(global) }
    }

    /// Release the global reference explicitly and report VM errors.
    /// On a detached thread this temporarily attaches it; for frequent
    /// cleanup, prefer an already-attached thread.
    pub fn close(mut self) -> Result<(), Error> {
        self.release()
    }

    fn release(&mut self) -> Result<(), Error> {
        if self.ptr.is_none() {
            return Ok(());
        }
        // Do not call ready_table here: deletion is valid with a pending
        // Java exception, and a borrowed Java caller must keep that exception.
        self.vm.with_attached_env(|env| {
            let table = env.table()?;
            // SAFETY: each handle is released through its matching JNI slot.
            let (delete, name) = unsafe {
                match self.kind {
                    GlobalRefKind::Strong => (
                        core::ptr::addr_of!((*table).delete_global_ref).read(), "DeleteGlobalRef",
                    ),
                    GlobalRefKind::Weak => (
                        core::ptr::addr_of!((*table).delete_weak_global_ref).read(), "DeleteWeakGlobalRef",
                    ),
                }
            };
            let delete = delete.ok_or(Error::MissingFunction(name))?;
            if let Some(ptr) = self.ptr.take() {
                // SAFETY: guard owns the sole deletion responsibility.
                // Take before deletion, so a subsequent detach error never
                // results in a second attempt to delete the same reference.
                unsafe { delete(env.ptr.as_ptr(), ptr.as_ptr()) };
            }
            Ok(())
        })?
    }
}

impl Drop for VmOwnedRef<'_, '_> {
    fn drop(&mut self) {
        // A Drop cannot report failure; explicit close is the reliable
        // fallible path. Best effort cleanup never retains a producer Env.
        let _ = self.release();
    }
}

/// A live, frame-local Java object. Objects created via alloc_instance
/// do not run their constructor.
pub struct LocalInstance<'env, 'thread>(OwnedRef<'env, 'thread>);

impl LocalInstance<'_, '_> {
    /// Borrow a raw reference valid until this guard drops.
    pub fn as_raw(&self) -> *mut c_void {
        self.0.ptr.as_ptr()
    }

    /// Leave cleanup to the Java native-call frame or to the new owner.
    pub fn into_raw(self) -> *mut c_void {
        let this = core::mem::ManuallyDrop::new(self);
        this.0.ptr.as_ptr()
    }
}

/// One validated Java int[] in the current JNI frame. Each read and write
/// checks its region against the immutable length without looking up the
/// class, verifying the object type, or fetching the array length again.
/// The owned local ref does not pin or copy the array.
pub struct LocalIntArray<'env, 'thread> {
    array: OwnedRef<'env, 'thread>,
    length: usize,
    read: GetIntArrayRegionFn,
    write: SetIntArrayRegionFn,
}

impl LocalIntArray<'_, '_> {
    pub fn len(&self) -> usize {
        self.length
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    fn extent(&self, offset: usize, count: usize) -> Result<(i32, i32), Error> {
        if offset.checked_add(count).ok_or(Error::ArrayTooLarge)? > self.length {
            return Err(Error::ArrayTooLarge);
        }
        // The immutable length originated from a nonnegative JNI jsize.
        Ok((offset as i32, count as i32))
    }

    /// Copy a bounded region into caller storage, preserving exact-end
    /// empty ranges. JNI exceptions remain pending.
    pub fn read_region(&self, offset: usize, output: &mut [i32]) -> Result<(), Error> {
        let (start, count) = self.extent(offset, output.len())?;
        let env = self.array.env;
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        if count != 0 {
            // SAFETY: the guard owns a live int[] of the checked length,
            // exposes no array storage, and output has count writable i32s.
            unsafe { (self.read)(env.ptr.as_ptr(), self.array.ptr.as_ptr(), start, count, output.as_mut_ptr()) };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Write a bounded region without touching surrounding elements.
    /// The caller's synchronization contract remains in effect.
    pub fn write_region(&mut self, offset: usize, input: &[i32]) -> Result<(), Error> {
        let (start, count) = self.extent(offset, input.len())?;
        let env = self.array.env;
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        if count != 0 {
            // SAFETY: exact class and range, initialized input, no overlap
            // with the Java array's undisclosed native storage.
            unsafe { (self.write)(env.ptr.as_ptr(), self.array.ptr.as_ptr(), start, count, input.as_ptr()) };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }
}

/// A fresh private float[] for repeated exact-size Canvas uploads. Its
/// length and type come from the direct JNI constructor and cannot change.
#[cfg(any(all(feature = "ui", target_os = "android"), test))]
struct LocalFloatScratch<'env, 'thread> {
    array: OwnedRef<'env, 'thread>,
    length: i32,
    write: SetFloatArrayRegionFn,
}

#[cfg(any(all(feature = "ui", target_os = "android"), test))]
impl LocalFloatScratch<'_, '_> {
    fn write_exact(&mut self, input: &[f32]) -> Result<(), Error> {
        if input.len() != self.length as usize { return Err(Error::ArrayTooLarge); }
        let env = self.array.env;
        if env.exception_pending()? { return Err(Error::PendingException); }
        if self.length != 0 {
            // SAFETY: constructor created this exact float[] and length.
            // The private Canvas scratch is only used synchronously; input
            // is initialized Rust memory, not an alias of the Java array.
            unsafe { (self.write)(env.ptr.as_ptr(), self.array.ptr.as_ptr(), 0, self.length, input.as_ptr()) };
            if env.exception_pending()? { return Err(Error::PendingException); }
        }
        Ok(())
    }
}

/// A Java-owned byte buffer referenced by the current JNI local frame.
/// The buffer never borrows the Rust slice used to initialize it.
pub struct LocalByteBuffer<'env, 'thread>(OwnedRef<'env, 'thread>);

impl LocalByteBuffer<'_, '_> {
    /// Leave cleanup to the current Java native-call frame. Use this only
    /// when returning this object to Java or taking over its JNI ownership.
    /// On explicitly attached threads, the caller must arrange cleanup.
    pub fn into_raw(self) -> *mut c_void {
        let this = core::mem::ManuallyDrop::new(self);
        this.0.ptr.as_ptr()
    }
}

pub(crate) struct OwnedRef<'env, 'thread> {
    env: &'env Env<'thread>,
    ptr: NonNull<c_void>,
    delete: DeleteRefFn,
}

impl Drop for OwnedRef<'_, '_> {
    fn drop(&mut self) {
        // SAFETY: this is the matching deletion operation for the owned
        // reference. Both deletion operations are allowed during exceptions.
        unsafe { (self.delete)(self.env.ptr.as_ptr(), self.ptr.as_ptr()) };
    }
}

impl<'env, 'thread> LocalClass<'env, 'thread> {
    /// Create a distinct, owned global reference to this class.
    pub fn to_global(&self) -> Result<GlobalClass<'env, 'thread>, Error> {
        let env = self.0.env;
        let table = env.ready_table()?;
        // SAFETY: fixed slots 21/22 in the live JNI table.
        let new = unsafe { core::ptr::addr_of!((*table).new_global_ref).read() }
            .ok_or(Error::MissingFunction("NewGlobalRef"))?;
        let delete = unsafe { core::ptr::addr_of!((*table).delete_global_ref).read() }
            .ok_or(Error::MissingFunction("DeleteGlobalRef"))?;
        // SAFETY: self owns a valid local reference in this environment.
        let ptr = unsafe { new(env.ptr.as_ptr(), self.0.ptr.as_ptr()) };
        env.owned_ref(ptr, delete, "NewGlobalRef").map(GlobalClass)
    }
}

/// A JNI native method table entry. Metadata is borrowed until registration
/// returns; the function itself must remain valid while the JVM can call it.
#[repr(C)]
pub struct NativeMethod<'decl> {
    name: *const c_char,
    descriptor: *const c_char,
    function: NonNull<c_void>,
    _decl: PhantomData<&'decl CStr>,
}

impl<'decl> NativeMethod<'decl> {
    /// Construct an entry with valid ASCII metadata and a non-null pointer.
    /// The ABI and the correspondence to the Java declaration are checked by
    /// the caller of `LocalClass::register_natives`, not here.
    pub fn new(
        name: &'decl CStr,
        descriptor: &'decl CStr,
        function: NonNull<c_void>,
    ) -> Option<Self> {
        let valid = |s: &CStr| !s.to_bytes().is_empty() && s.to_bytes().is_ascii();
        (valid(name) && valid(descriptor)).then_some(Self {
            name: name.as_ptr(),
            descriptor: descriptor.as_ptr(),
            function,
            _decl: PhantomData,
        })
    }
}

impl LocalClass<'_, '_> {
    /// Check assignability using JNI slot 32 without invoking Java code.
    ///
    /// # Safety
    /// The non-null object must be a live, strong reference in this class's VM,
    /// usable by the current thread.
    pub unsafe fn is_instance(&self, object: NonNull<c_void>) -> Result<bool, Error> {
        let env = self.0.env;
        let table = env.ready_table()?;
        let test = unsafe { core::ptr::addr_of!((*table).is_instance_of).read() }
            .ok_or(Error::MissingFunction("IsInstanceOf"))?;
        let matches = unsafe { test(env.ptr.as_ptr(), object.as_ptr(), self.0.ptr.as_ptr()) };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(matches != 0)
    }

    /// Read a Java static int field by ASCII name and exact JNI descriptor
    /// `I`. The JVM may initialize the class as part of field lookup.
    /// Exceptions, including missing/wrong-type fields, are preserved.
    pub fn static_int(&self, name: &CStr) -> Result<i32, Error> {
        if name.to_bytes().is_empty() || !name.to_bytes().is_ascii() {
            return Err(Error::InvalidFieldName);
        }
        let env = self.0.env;
        let table = env.ready_table()?;
        // SAFETY: fixed JNI slots 144/150.
        let (field, value) = unsafe {
            (
                core::ptr::addr_of!((*table).get_static_field_id).read(),
                core::ptr::addr_of!((*table).get_static_int_field).read(),
            )
        };
        let field = field.ok_or(Error::MissingFunction("GetStaticFieldID"))?;
        let value = value.ok_or(Error::MissingFunction("GetStaticIntField"))?;
        // SAFETY: class and strings are live; descriptor requires static int.
        let id = unsafe {
            field(
                env.ptr.as_ptr(),
                self.0.ptr.as_ptr(),
                name.as_ptr(),
                c"I".as_ptr(),
            )
        };
        let id = env.checked_pointer(id, "GetStaticFieldID")?;
        // SAFETY: this exact class supplied the valid int field ID.
        let value = unsafe { value(env.ptr.as_ptr(), self.0.ptr.as_ptr(), id.as_ptr()) };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(value)
        }
    }

    /// Invoke this exact class's no-argument constructor with JNI NewObjectA.
    /// Keeps any Java exception pending. No reference escapes on failure.
    ///
    /// # Safety
    /// The caller must authorize executing this class's Java constructor
    /// and initialization and uphold its app-thread and reentrancy contract.
    pub unsafe fn construct_no_args(&self) -> Result<LocalInstance<'_, '_>, Error> {
        let env = self.0.env;
        let table = env.ready_table()?;
        // SAFETY: exact constructor lookup, allocation, and deletion slots.
        let (get_method, new, delete) = unsafe {
            (
                core::ptr::addr_of!((*table).get_method_id).read(),
                core::ptr::addr_of!((*table).new_object_a).read(),
                core::ptr::addr_of!((*table).delete_local_ref).read(),
            )
        };
        let get_method = get_method.ok_or(Error::MissingFunction("GetMethodID"))?;
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: the constructor and signature are resolved on this exact class.
        let ctor = unsafe {
            get_method(
                env.ptr.as_ptr(), self.0.ptr.as_ptr(), c"<init>".as_ptr(), c"()V".as_ptr(),
            )
        };
        let ctor = env.checked_pointer(ctor, "no-arg constructor")?;
        // SAFETY: exact constructor with no arguments and current env.
        let object = unsafe {
            new(env.ptr.as_ptr(), self.0.ptr.as_ptr(), ctor.as_ptr(), core::ptr::null())
        };
        env.owned_ref(object, delete, "NewObjectA").map(LocalInstance)
    }

    /// Allocate an instance without executing any Java constructor.
    ///
    /// # Safety
    /// Only use this when the class can be used with zero-initialized fields
    /// without breaking its invariants. LutinRS-generated interface classes
    /// have no instance state; arbitrary Java classes may not be safe.
    pub unsafe fn alloc_instance(&self) -> Result<LocalInstance<'_, '_>, Error> {
        let env = self.0.env;
        let table = env.ready_table()?;
        // SAFETY: exact JNI slots and current environment.
        let (alloc, delete) = unsafe {
            (
                core::ptr::addr_of!((*table).alloc_object).read(),
                core::ptr::addr_of!((*table).delete_local_ref).read(),
            )
        };
        let alloc = alloc.ok_or(Error::MissingFunction("AllocObject"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: class is live and caller ensures construction invariants.
        let object = unsafe { alloc(env.ptr.as_ptr(), self.0.ptr.as_ptr()) };
        env.owned_ref(object, delete, "AllocObject")
            .map(LocalInstance)
    }

    /// Register methods on an app-owned class. Zero entries are a no-op.
    /// A failed batch may have registered earlier entries; no rollback is
    /// attempted, and any pending Java exception is preserved.
    ///
    /// # Safety
    /// Each pointer must use the platform JNI ABI, including the correct
    /// static/instance receiver, argument and return types for the declared
    /// method. Callbacks must not unwind and remain valid while callable,
    /// even if a later entry fails. The class must be intended for this
    /// registration; the caller must ensure loader identity and serialize
    /// registration or replacement.
    pub unsafe fn register_natives(&self, methods: &[NativeMethod<'_>]) -> Result<(), Error> {
        if methods.is_empty() {
            return Ok(());
        }
        let count = i32::try_from(methods.len()).map_err(|_| Error::TooManyNativeMethods)?;
        let env = self.0.env;
        let table = env.ready_table()?;
        // SAFETY: JNI owns this fixed function table and slot 215.
        let register = unsafe { core::ptr::addr_of!((*table).register_natives).read() }
            .ok_or(Error::MissingFunction("RegisterNatives"))?;
        // SAFETY: this is a live class in env; methods and borrowed strings
        // live through the call; the caller guarantees the callback ABI.
        let code = unsafe {
            register(
                env.ptr.as_ptr(),
                self.0.ptr.as_ptr(),
                methods.as_ptr(),
                count,
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else if code != 0 {
            Err(Error::RegisterNativesFailed(code))
        } else {
            Ok(())
        }
    }
}

impl GlobalClass<'_, '_> {
    /// Borrow the raw JNI reference. It becomes invalid when this guard drops.
    /// The caller must not delete it or transfer ownership.
    pub fn as_raw(&self) -> *mut c_void {
        self.0.ptr.as_ptr()
    }
}

impl<'thread> Env<'thread> {
    /// Borrow the environment supplied by Android/the JVM to this native call.
    ///
    /// # Safety
    /// Non-null `ptr` must be a valid, properly aligned `JNIEnv*` for the
    /// current attached thread, using the platform JNI ABI with support for
    /// JNI 1.2 or later. It must remain valid for the requested lifetime.
    /// Do not give this wrapper a lifetime longer than the attachment or use
    /// it after detachment. Do not pop the current JNI local frame or return
    /// from the native call while a local reference created here is live.
    /// On a thread attached without a Java caller, FindClass has different
    /// loader semantics; it does not automatically see Android app classes.
    pub unsafe fn from_raw(ptr: *mut c_void) -> Result<Self, Error> {
        let ptr = NonNull::new(ptr.cast::<RawEnv>()).ok_or(Error::NullEnv)?;
        let env = Self {
            ptr,
            _thread: PhantomData,
        };
        env.table()?;
        Ok(env)
    }

    fn table(&self) -> Result<*const NativeInterface, Error> {
        // SAFETY: from_raw requires a live aligned JNIEnv* on this thread.
        // Read only the table pointer, not a reference to the foreign table.
        let table = unsafe { self.ptr.as_ptr().read() };
        if table.is_null() {
            Err(Error::NullTable)
        } else {
            Ok(table)
        }
    }

    fn ready_table(&self) -> Result<*const NativeInterface, Error> {
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        self.table()
    }

    /// Own a platform-produced local reference or copy its still-live borrowed
    /// global reference. Never delete a platform-owned global handle.
    ///
    /// # Safety
    /// The argument is null or is a live reference returned by a platform API
    /// whose ownership is either a transferred local or a borrowed strong
    /// global. Any borrowed reference must outlive this normalization call.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) unsafe fn own_platform_object_ref(
        &self,
        object: *mut c_void,
        operation: &'static str,
    ) -> Result<LocalInstance<'_, 'thread>, Error> {
        let object = self.checked_pointer(object, operation)?;
        let table = self.ready_table()?;
        // SAFETY: known stable JNI interface entries, including slot 232.
        let (kind, new, delete) = unsafe {
            (
                core::ptr::addr_of!((*table).get_object_ref_type).read(),
                core::ptr::addr_of!((*table).new_local_ref).read(),
                core::ptr::addr_of!((*table).delete_local_ref).read(),
            )
        };
        let kind = kind.ok_or(Error::MissingFunction("GetObjectRefType"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: caller promises the handle is alive in this VM.
        let local = match unsafe { kind(self.ptr.as_ptr(), object.as_ptr()) } {
            1 => object.as_ptr(),
            2 => {
                let new = new.ok_or(Error::MissingFunction("NewLocalRef"))?;
                // The original global stays owned by the platform.
                unsafe { new(self.ptr.as_ptr(), object.as_ptr()) }
            }
            unexpected => return Err(Error::UnexpectedReferenceKind(unexpected)),
        };
        self.owned_ref(local, delete, operation).map(LocalInstance)
    }

    /// Compare two live strong references in this VM without resolving
    /// identifiers or invoking Java equality methods.
    ///
    /// # Safety
    /// Both objects must be valid strong JNI references on this thread.
    pub unsafe fn is_same_object(
        &self,
        first: NonNull<c_void>,
        second: NonNull<c_void>,
    ) -> Result<bool, Error> {
        let table = self.ready_table()?;
        let compare = unsafe { core::ptr::addr_of!((*table).is_same_object).read() }
            .ok_or(Error::MissingFunction("IsSameObject"))?;
        let same = unsafe { compare(self.ptr.as_ptr(), first.as_ptr(), second.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(same != 0)
    }

    /// Copy exactly the requested Java byte-array region to existing
    /// Rust storage. The output length is the byte bound. JNI writes
    /// directly into that slice; no temporary vector or pinned view is kept.
    /// Wrong types and invalid ranges are rejected before any copy.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference valid in this
    /// JNI frame. Prevent concurrent writes for a stable snapshot.
    pub unsafe fn byte_array_region_into(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        output: &mut [u8],
    ) -> Result<(), Error> {
        // SAFETY: the caller guarantees a live reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, output.len(), c"[B", "byte[]")? };
        if count != 0 {
            // SAFETY: the slot was checked against the JNI layout and NDK header.
            let copy = unsafe { core::ptr::addr_of!((*table).get_byte_array_region).read() }
                .ok_or(Error::MissingFunction("GetByteArrayRegion"))?;
            // SAFETY: range fits the Java array and output has count writable bytes.
            unsafe {
                copy(self.ptr.as_ptr(), array.as_ptr(), start, count, output.as_mut_ptr().cast());
            }
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy Rust bytes directly into a bounded region of an existing Java
    /// byte array. This does not allocate or pin a Java array or clear a
    /// Java exception. Rejects wrong types and invalid ranges before writing.
    /// A zero-length input at the end of the array is valid.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference valid in this
    /// JNI frame. The caller must exclude concurrent access to the target
    /// range and ensure `input` does not alias its storage.
    pub unsafe fn byte_array_region_from(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        input: &[u8],
    ) -> Result<(), Error> {
        // SAFETY: the caller guarantees a live reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, input.len(), c"[B", "byte[]")? };
        if count != 0 {
            // SAFETY: the slot was checked against the JNI layout and NDK header.
            let copy = unsafe { core::ptr::addr_of!((*table).set_byte_array_region).read() }
                .ok_or(Error::MissingFunction("SetByteArrayRegion"))?;
            // SAFETY: bounds were checked, input is initialized and does not alias the array.
            unsafe {
                copy(self.ptr.as_ptr(), array.as_ptr(), start, count, input.as_ptr().cast());
            }
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy the requested Java long-array region into existing Rust storage.
    /// Offset and length count 64-bit elements, not bytes. The source is
    /// type-checked and bounded before the direct JNI region copy.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Prevent concurrent source writes for a stable snapshot.
    pub unsafe fn long_array_region_into(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        output: &mut [i64],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, output.len(), c"[J", "long[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).get_long_array_region).read() }
                .ok_or(Error::MissingFunction("GetLongArrayRegion"))?;
            // SAFETY: checked [J type and element range, plus a live count-element i64 destination.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, output.as_mut_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy Rust long elements directly into a bounded region on an
    /// existing Java long array. End-of-array empty writes are valid.
    /// No buffer is allocated or pinned, and Java exceptions are preserved.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Exclude concurrent access to the target region and do not alias it
    /// with `input`.
    pub unsafe fn long_array_region_from(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        input: &[i64],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, input.len(), c"[J", "long[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).set_long_array_region).read() }
                .ok_or(Error::MissingFunction("SetLongArrayRegion"))?;
            // SAFETY: checked [J type and element range, initialized, non-overlapping input.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, input.as_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Retain one checked app-owned int[] for repeated region copies.
    /// Type, size and both method slots are verified at this boundary.
    ///
    /// # Safety
    /// The input must be a live app-owned JNI strong reference usable in
    /// this frame during construction. For the guard's use, coordinate
    /// concurrent Java access and do not alias the array's underlying
    /// storage with Rust slices. Keep the current JNI local frame active.
    pub unsafe fn local_int_array(
        &self,
        array: NonNull<c_void>,
    ) -> Result<LocalIntArray<'_, 'thread>, Error> {
        let class = self.find_class(c"[I")?;
        if !unsafe { class.is_instance(array) }? {
            return Err(Error::UnexpectedJavaType("int[]"));
        }
        let table = self.ready_table()?;
        let (length, duplicate, delete, read, write) = unsafe {
            (
                core::ptr::addr_of!((*table).get_array_length).read(),
                core::ptr::addr_of!((*table).new_local_ref).read(),
                core::ptr::addr_of!((*table).delete_local_ref).read(),
                core::ptr::addr_of!((*table).get_int_array_region).read(),
                core::ptr::addr_of!((*table).set_int_array_region).read(),
            )
        };
        let length = length.ok_or(Error::MissingFunction("GetArrayLength"))?;
        let duplicate = duplicate.ok_or(Error::MissingFunction("NewLocalRef"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let read = read.ok_or(Error::MissingFunction("GetIntArrayRegion"))?;
        let write = write.ok_or(Error::MissingFunction("SetIntArrayRegion"))?;
        // SAFETY: this exact strong reference was checked as int[].
        let length = unsafe { length(self.ptr.as_ptr(), array.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let length = usize::try_from(length).map_err(|_| Error::ArrayTooLarge)?;
        // SAFETY: original reference is still valid; the duplicate belongs
        // to this environment and its matching local-frame deletion slot.
        let local = unsafe { duplicate(self.ptr.as_ptr(), array.as_ptr()) };
        let array = self.owned_ref(local, delete, "local int array reference")?;
        Ok(LocalIntArray { array, length, read, write })
    }

    /// Copy the requested Java int-array region into existing Rust storage.
    /// Offset and length count 32-bit elements, not bytes. The source is
    /// type-checked and bounded before the direct JNI region copy.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Prevent concurrent source writes for a stable snapshot.
    pub unsafe fn int_array_region_into(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        output: &mut [i32],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, output.len(), c"[I", "int[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).get_int_array_region).read() }
                .ok_or(Error::MissingFunction("GetIntArrayRegion"))?;
            // SAFETY: checked [I type and element range, plus a live count-element i32 destination.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, output.as_mut_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy Rust int elements directly into a bounded region on an
    /// existing Java int array. End-of-array empty writes are valid.
    /// No buffer is allocated or pinned, and Java exceptions are preserved.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Exclude concurrent access to the target region and do not alias it
    /// with `input`.
    pub unsafe fn int_array_region_from(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        input: &[i32],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, input.len(), c"[I", "int[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).set_int_array_region).read() }
                .ok_or(Error::MissingFunction("SetIntArrayRegion"))?;
            // SAFETY: checked [I type and element range, initialized, non-overlapping input.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, input.as_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy the requested Java boolean-array region into existing Rust storage.
    /// Returns JNI representation (0 or 1), not a Rust `bool` slice.
    /// Offsets count elements; the exact class and bounds are checked first.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Prevent concurrent source writes for a stable snapshot.
    pub unsafe fn boolean_array_region_into(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        output: &mut [u8],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, output.len(), c"[Z", "boolean[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).get_boolean_array_region).read() }
                .ok_or(Error::MissingFunction("GetBooleanArrayRegion"))?;
            // SAFETY: checked [Z type and element range, plus a live count-element u8 destination.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, output.as_mut_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy Rust boolean bytes directly into a bounded region on an
    /// existing Java boolean array. End-of-array empty writes are valid.
    /// Rejects all values other than the JNI false/true constants before
    /// writing. No array is allocated or pinned and exceptions are preserved.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Exclude concurrent access to the target region and do not alias it
    /// with `input`.
    pub unsafe fn boolean_array_region_from(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        input: &[u8],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, input.len(), c"[Z", "boolean[]")? };
        if input.iter().any(|value| *value > 1) {
            return Err(Error::InvalidBooleanArrayValue);
        }
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).set_boolean_array_region).read() }
                .ok_or(Error::MissingFunction("SetBooleanArrayRegion"))?;
            // SAFETY: checked [Z type and element range, initialized, non-overlapping input.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, input.as_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy the requested Java char-array region into existing Rust storage.
    /// Offsets count UTF-16 code units, not Unicode scalars or bytes.
    /// Unpaired surrogates and embedded zero units are preserved.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Prevent concurrent source writes for a stable snapshot.
    pub unsafe fn char_array_region_into(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        output: &mut [u16],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, output.len(), c"[C", "char[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).get_char_array_region).read() }
                .ok_or(Error::MissingFunction("GetCharArrayRegion"))?;
            // SAFETY: checked [C type and element range, plus a live count-element u16 destination.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, output.as_mut_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy Rust char code units directly into a bounded region on an
    /// existing Java char array. End-of-array empty writes are valid.
    /// No buffer is allocated or pinned, and Java exceptions are preserved.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Exclude concurrent access to the target region and do not alias it
    /// with `input`.
    pub unsafe fn char_array_region_from(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        input: &[u16],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, input.len(), c"[C", "char[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).set_char_array_region).read() }
                .ok_or(Error::MissingFunction("SetCharArrayRegion"))?;
            // SAFETY: checked [C type and element range, initialized, non-overlapping input.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, input.as_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy the requested Java short-array region into existing Rust storage.
    /// Offset and length count 16-bit elements, not bytes. The source is
    /// type-checked and bounded before the direct JNI region copy.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Prevent concurrent source writes for a stable snapshot.
    pub unsafe fn short_array_region_into(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        output: &mut [i16],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, output.len(), c"[S", "short[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).get_short_array_region).read() }
                .ok_or(Error::MissingFunction("GetShortArrayRegion"))?;
            // SAFETY: checked [S type and element range, plus a live count-element i16 destination.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, output.as_mut_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy Rust short elements directly into a bounded region on an
    /// existing Java short array. End-of-array empty writes are valid.
    /// No buffer is allocated or pinned, and Java exceptions are preserved.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Exclude concurrent access to the target region and do not alias it
    /// with `input`.
    pub unsafe fn short_array_region_from(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        input: &[i16],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, input.len(), c"[S", "short[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).set_short_array_region).read() }
                .ok_or(Error::MissingFunction("SetShortArrayRegion"))?;
            // SAFETY: checked [S type and element range, initialized, non-overlapping input.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, input.as_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy the requested Java float-array region into existing Rust storage.
    /// Offset and length count 32-bit elements, not bytes. The source is
    /// type-checked and bounded before the direct JNI region copy.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Prevent concurrent source writes for a stable snapshot.
    pub unsafe fn float_array_region_into(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        output: &mut [f32],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, output.len(), c"[F", "float[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).get_float_array_region).read() }
                .ok_or(Error::MissingFunction("GetFloatArrayRegion"))?;
            // SAFETY: checked [F type and element range, plus a live count-element f32 destination.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, output.as_mut_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy Rust float elements directly into a bounded region on an
    /// existing Java float array. End-of-array empty writes are valid.
    /// No buffer is allocated or pinned, and Java exceptions are preserved.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Exclude concurrent access to the target region and do not alias it
    /// with `input`.
    pub unsafe fn float_array_region_from(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        input: &[f32],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, input.len(), c"[F", "float[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).set_float_array_region).read() }
                .ok_or(Error::MissingFunction("SetFloatArrayRegion"))?;
            // SAFETY: checked [F type and element range, initialized, non-overlapping input.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, input.as_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy the requested Java double-array region into existing Rust storage.
    /// Offset and length count 64-bit elements, not bytes. The source is
    /// type-checked and bounded before the direct JNI region copy.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Prevent concurrent source writes for a stable snapshot.
    pub unsafe fn double_array_region_into(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        output: &mut [f64],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, output.len(), c"[D", "double[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).get_double_array_region).read() }
                .ok_or(Error::MissingFunction("GetDoubleArrayRegion"))?;
            // SAFETY: checked [D type and element range, plus a live count-element f64 destination.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, output.as_mut_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    /// Copy Rust double elements directly into a bounded region on an
    /// existing Java double array. End-of-array empty writes are valid.
    /// No buffer is allocated or pinned, and Java exceptions are preserved.
    ///
    /// # Safety
    /// `array` must be a live app-owned strong reference in this JNI frame.
    /// Exclude concurrent access to the target region and do not alias it
    /// with `input`.
    pub unsafe fn double_array_region_from(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        input: &[f64],
    ) -> Result<(), Error> {
        // SAFETY: caller supplies a live JNI reference in this frame.
        let (table, start, count) = unsafe { self.checked_primitive_region(array, offset, input.len(), c"[D", "double[]")? };
        if count != 0 {
            let copy = unsafe { core::ptr::addr_of!((*table).set_double_array_region).read() }
                .ok_or(Error::MissingFunction("SetDoubleArrayRegion"))?;
            // SAFETY: checked [D type and element range, initialized, non-overlapping input.
            unsafe { copy(self.ptr.as_ptr(), array.as_ptr(), start, count, input.as_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }

    // JNI specification, Set/Get<PrimitiveType>ArrayRegion; ART
    // runtime/jni/jni_internal.cc, Get/SetPrimitiveArrayRegion.
    // Caller supplies a live strong ref and a fixed primitive array descriptor.
    unsafe fn checked_primitive_region(
        &self,
        array: NonNull<c_void>,
        offset: usize,
        count: usize,
        descriptor: &CStr,
        type_name: &'static str,
    ) -> Result<(*const NativeInterface, i32, i32), Error> {
        let start = i32::try_from(offset).map_err(|_| Error::ArrayTooLarge)?;
        let count = i32::try_from(count).map_err(|_| Error::ArrayTooLarge)?;
        let end = start.checked_add(count).ok_or(Error::ArrayTooLarge)?;
        let class = self.find_class(descriptor)?;
        // SAFETY: the caller supplies a live strong reference valid in this frame.
        if !unsafe { class.is_instance(array) }? {
            return Err(Error::UnexpectedJavaType(type_name));
        }
        let table = self.ready_table()?;
        // SAFETY: the slot was checked against the JNI layout and NDK header.
        let length = unsafe { core::ptr::addr_of!((*table).get_array_length).read() }
            .ok_or(Error::MissingFunction("GetArrayLength"))?;
        // SAFETY: the strong primitive array instance was checked above.
        let length = unsafe { length(self.ptr.as_ptr(), array.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        if end > length {
            return Err(Error::ArrayTooLarge);
        }
        Ok((table, start, count))
    }

    /// Copy an entire Java float array into caller storage. A short slice
    /// is rejected before copying; storage after the array is untouched.
    /// No Java buffer elements are pinned or kept after this call.
    ///
    /// # Safety
    /// `array` must be a live `jfloatArray` belonging to this JNI environment.
    /// The caller must prevent concurrent mutation while copying.
    pub unsafe fn float_array_into(
        &self,
        array: NonNull<c_void>,
        output: &mut [f32],
    ) -> Result<usize, Error> {
        let table = self.ready_table()?;
        let (length, read) = unsafe {
            (
                core::ptr::addr_of!((*table).get_array_length).read(),
                core::ptr::addr_of!((*table).get_float_array_region).read(),
            )
        };
        let length = length.ok_or(Error::MissingFunction("GetArrayLength"))?;
        let read = read.ok_or(Error::MissingFunction("GetFloatArrayRegion"))?;
        let count = unsafe { length(self.ptr.as_ptr(), array.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let usable = usize::try_from(count).map_err(|_| Error::ArrayTooLarge)?;
        if usable > output.len() {
            return Err(Error::ArrayTooLarge);
        }
        if count != 0 {
            unsafe { read(self.ptr.as_ptr(), array.as_ptr(), 0, count, output.as_mut_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(usable)
    }

    /// Get the live VM underlying this current JNI environment. The handle
    /// may be shared with scoped Rust threads while the caller keeps it live.
    pub fn java_vm(&self) -> Result<Vm<'_>, Error> {
        let table = self.ready_table()?;
        // SAFETY: fixed JNI slot 219.
        let get_vm = unsafe { core::ptr::addr_of!((*table).get_java_vm).read() }
            .ok_or(Error::MissingFunction("GetJavaVM"))?;
        let mut vm = core::ptr::null_mut();
        // SAFETY: env is live, and vm is writable storage for the out parameter.
        let status = unsafe { get_vm(self.ptr.as_ptr(), &mut vm) };
        if status != 0 {
            return Err(Error::VmStatus {
                function: "GetJavaVM",
                code: status,
            });
        }
        let ptr = NonNull::new(vm).ok_or(Error::NullVm)?;
        let vm = Vm {
            ptr,
            _lifetime: PhantomData,
        };
        vm.table()?;
        Ok(vm)
    }

    /// Find a class from the current native call using an ASCII JNI name,
    /// for example `c"java/lang/String"`. This uses the JVM's current
    /// class-loader context, not an explicitly supplied app class loader.
    /// A Java exception is reported without clearing it.
    pub fn find_class(&self, name: &CStr) -> Result<LocalClass<'_, 'thread>, Error> {
        if name.to_bytes().is_empty() || !name.to_bytes().is_ascii() {
            return Err(Error::InvalidClassName);
        }
        let table = self.ready_table()?;
        // SAFETY: fixed slots 6/23 in the live JNI table.
        let find = unsafe { core::ptr::addr_of!((*table).find_class).read() }
            .ok_or(Error::MissingFunction("FindClass"))?;
        let delete = unsafe { core::ptr::addr_of!((*table).delete_local_ref).read() }
            .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: the C string is live and ASCII is valid modified UTF-8.
        let ptr = unsafe { find(self.ptr.as_ptr(), name.as_ptr()) };
        self.owned_ref(ptr, delete, "FindClass").map(LocalClass)
    }

    /// Load an ASCII binary name (for example `c"dev.example.Callback"`)
    /// with an explicit class loader and require that exact loader to be
    /// its defining loader. A parent-provided class is rejected.
    ///
    /// # Safety
    /// `loader` must be a live, non-null JNI reference to a
    /// `java.lang.ClassLoader` in this VM, usable on the current thread
    /// throughout this call.
    pub unsafe fn load_owned_class(
        &self,
        loader: NonNull<c_void>,
        binary_name: &CStr,
    ) -> Result<LocalClass<'_, 'thread>, Error> {
        if binary_name.to_bytes().split(|b| *b == b'.').any(|part| {
            part.is_empty()
                || part
                    .iter()
                    .any(|b| !b.is_ascii_alphanumeric() && !matches!(*b, b'_' | b'$'))
        }) {
            return Err(Error::InvalidClassName);
        }

        let table = self.ready_table()?;
        // SAFETY: all of these exact JNI slots are checked against the headers.
        let (new_string, get_method, call, same, delete) = unsafe {
            (
                core::ptr::addr_of!((*table).new_string_utf).read(),
                core::ptr::addr_of!((*table).get_method_id).read(),
                core::ptr::addr_of!((*table).call_object_method_a).read(),
                core::ptr::addr_of!((*table).is_same_object).read(),
                core::ptr::addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new_string = new_string.ok_or(Error::MissingFunction("NewStringUTF"))?;
        let get_method = get_method.ok_or(Error::MissingFunction("GetMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let same = same.ok_or(Error::MissingFunction("IsSameObject"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;

        let loader_class = self.find_class(c"java/lang/ClassLoader")?;
        let class_class = self.find_class(c"java/lang/Class")?;
        let env = self.ptr.as_ptr();

        // SAFETY: both classes were found above; signatures correspond to
        // their Java declarations. Results are used only without an exception.
        let load = unsafe {
            get_method(
                env,
                loader_class.0.ptr.as_ptr(),
                c"loadClass".as_ptr(),
                c"(Ljava/lang/String;)Ljava/lang/Class;".as_ptr(),
            )
        };
        let load = self.checked_pointer(load, "ClassLoader.loadClass method ID")?;
        let owner_of = unsafe {
            get_method(
                env,
                class_class.0.ptr.as_ptr(),
                c"getClassLoader".as_ptr(),
                c"()Ljava/lang/ClassLoader;".as_ptr(),
            )
        };
        let owner_of = self.checked_pointer(owner_of, "Class.getClassLoader method ID")?;
        // SAFETY: ASCII is valid modified UTF-8 and the C string is live.
        let name = unsafe { new_string(env, binary_name.as_ptr()) };
        let name = self.owned_ref(name, delete, "NewStringUTF")?;
        let args = [JValue {
            object: name.ptr.as_ptr(),
        }];
        // SAFETY: caller guarantees loader type and validity; the single
        // argument is a Java String of the type expected by loadClass.
        let class = unsafe { call(env, loader.as_ptr(), load.as_ptr(), args.as_ptr()) };
        let class = self.owned_ref(class, delete, "ClassLoader.loadClass")?;
        // SAFETY: class is the Java Class returned above. No arguments needed.
        let defining = unsafe {
            call(
                env,
                class.ptr.as_ptr(),
                owner_of.as_ptr(),
                core::ptr::null(),
            )
        };
        // A null defining loader is valid for bootstrap classes. It can never
        // match the non-null supplied loader, but preserve exceptions first.
        let defining = match self.owned_ref(defining, delete, "Class.getClassLoader") {
            Err(Error::NullResult(_)) => return Err(Error::WrongDefiningLoader),
            other => other?,
        };
        // SAFETY: both references are valid; JNI identity is not pointer equality.
        if unsafe { same(env, loader.as_ptr(), defining.ptr.as_ptr()) } == 0 {
            return Err(Error::WrongDefiningLoader);
        }
        Ok(LocalClass(class))
    }

    fn checked_pointer(
        &self,
        ptr: *mut c_void,
        name: &'static str,
    ) -> Result<NonNull<c_void>, Error> {
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        NonNull::new(ptr).ok_or(Error::NullResult(name))
    }

    /// Allocate an exact-length JVM-owned float[] directly, without a
    /// temporary FloatBuffer or any borrowed native memory.
    #[cfg(any(all(feature = "ui", target_os = "android"), test))]
    fn new_float_array(&self, length: usize) -> Result<LocalFloatScratch<'_, 'thread>, Error> {
        let length = i32::try_from(length).map_err(|_| Error::ArrayTooLarge)?;
        let table = self.ready_table()?;
        // SAFETY: fixed JNI constructor, region setter and local deletion slots.
        let (new, write, delete) = unsafe {
            (
                core::ptr::addr_of!((*table).new_float_array).read(),
                core::ptr::addr_of!((*table).set_float_array_region).read(),
                core::ptr::addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewFloatArray"))?;
        let write = write.ok_or(Error::MissingFunction("SetFloatArrayRegion"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: the nonnegative jsize and current JNIEnv match the constructor.
        let array = unsafe { new(self.ptr.as_ptr(), length) };
        let array = self.owned_ref(array, delete, "NewFloatArray")?;
        Ok(LocalFloatScratch { array, length, write })
    }

    /// Copy bytes into a JVM-owned array and wrap it in a ByteBuffer with
    /// position zero and limit equal to the input length. There is no
    /// borrowed direct-buffer backing memory or second payload copy here.
    pub fn copy_byte_buffer(&self, bytes: &[u8]) -> Result<LocalByteBuffer<'_, 'thread>, Error> {
        let len = i32::try_from(bytes.len()).map_err(|_| Error::ByteBufferTooLarge)?;
        let table = self.ready_table()?;
        // SAFETY: these exact JNI slots are checked against the headers.
        let (new_array, set_array, get_static, call_static, delete) = unsafe {
            (
                core::ptr::addr_of!((*table).new_byte_array).read(),
                core::ptr::addr_of!((*table).set_byte_array_region).read(),
                core::ptr::addr_of!((*table).get_static_method_id).read(),
                core::ptr::addr_of!((*table).call_static_object_method_a).read(),
                core::ptr::addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new_array = new_array.ok_or(Error::MissingFunction("NewByteArray"))?;
        let set_array = set_array.ok_or(Error::MissingFunction("SetByteArrayRegion"))?;
        let get_static = get_static.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let call_static = call_static.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let buffer_class = self.find_class(c"java/nio/ByteBuffer")?;
        let vm = self.ptr.as_ptr();

        // SAFETY: class and method signature identify the standard ByteBuffer.wrap(byte[]) method.
        let wrap = unsafe {
            get_static(
                vm,
                buffer_class.0.ptr.as_ptr(),
                c"wrap".as_ptr(),
                c"([B)Ljava/nio/ByteBuffer;".as_ptr(),
            )
        };
        let wrap = self.checked_pointer(wrap, "ByteBuffer.wrap method ID")?;
        // SAFETY: len is nonnegative and fits JNI jsize.
        let array = unsafe { new_array(vm, len) };
        let array = self.owned_ref(array, delete, "NewByteArray")?;
        if len != 0 {
            // SAFETY: the source and destination each have len bytes. JNI
            // copies synchronously and reads the same bits as signed jbyte.
            unsafe { set_array(vm, array.ptr.as_ptr(), 0, len, bytes.as_ptr().cast()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        let args = [JValue {
            object: array.ptr.as_ptr(),
        }];
        // SAFETY: the live byte array matches the method's only parameter.
        let buffer = unsafe {
            call_static(
                vm,
                buffer_class.0.ptr.as_ptr(),
                wrap.as_ptr(),
                args.as_ptr(),
            )
        };
        self.owned_ref(buffer, delete, "ByteBuffer.wrap")
            .map(LocalByteBuffer)
    }

    /// Load an app-owned class from a trusted, build-time DEX image using
    /// Android's InMemoryDexClassLoader. The returned class is
    /// frame-local; this call does not register native methods or cache it.
    /// If Android cannot load the class, any Java exception is preserved.
    ///
    /// # Safety
    /// `parent` must be a live JNI reference to an app ClassLoader (or None
    /// for Java null), usable on this thread. Supply only trusted DEX built
    /// for the app: loading creates executable Java class definitions.
    pub unsafe fn load_embedded_dex_class(
        &self,
        parent: Option<NonNull<c_void>>,
        dex: &[u8],
        binary_name: &CStr,
    ) -> Result<LocalClass<'_, 'thread>, Error> {
        let loader_class = self.find_class(c"dalvik/system/InMemoryDexClassLoader")?;
        let buffer = self.copy_byte_buffer(dex)?;
        // SAFETY: a platform ClassLoader subclass was found above, the parent
        // is validated by the caller, and the byte buffer belongs to this VM.
        let loader = unsafe { self.new_buffer_loader(&loader_class, parent, &buffer) }?;
        // SAFETY: loader is the live local ClassLoader constructed here.
        unsafe { self.load_owned_class(loader.ptr, binary_name) }
    }

    // This helper is private to the crate. Its caller supplies a known
    // ClassLoader subclass and live references from the current frame.
    pub(crate) unsafe fn new_buffer_loader(
        &self,
        class: &LocalClass<'_, '_>,
        parent: Option<NonNull<c_void>>,
        buffer: &LocalByteBuffer<'_, '_>,
    ) -> Result<OwnedRef<'_, 'thread>, Error> {
        let table = self.ready_table()?;
        // SAFETY: these exact JNI slots are checked against the headers.
        let (get_method, new, delete) = unsafe {
            (
                core::ptr::addr_of!((*table).get_method_id).read(),
                core::ptr::addr_of!((*table).new_object_a).read(),
                core::ptr::addr_of!((*table).delete_local_ref).read(),
            )
        };
        let get_method = get_method.ok_or(Error::MissingFunction("GetMethodID"))?;
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let env = self.ptr.as_ptr();
        // SAFETY: the vtable and the class are valid per caller; GetMethodID
        // validates that the constructor exists before it is invoked.
        let ctor = unsafe {
            get_method(
                env,
                class.0.ptr.as_ptr(),
                c"<init>".as_ptr(),
                c"(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V".as_ptr(),
            )
        };
        let ctor = self.checked_pointer(ctor, "buffer ClassLoader constructor")?;
        let args = [
            JValue {
                object: buffer.0.ptr.as_ptr(),
            },
            JValue {
                object: parent.map_or(core::ptr::null_mut(), NonNull::as_ptr),
            },
        ];
        // SAFETY: use the constructor just resolved for this exact class and
        // matching arguments. Java copies or retains its own ByteBuffer.
        let loader = unsafe { new(env, class.0.ptr.as_ptr(), ctor.as_ptr(), args.as_ptr()) };
        self.owned_ref(loader, delete, "NewObjectA")
    }

    // global is a live strong or weak global reference belonging to this VM.
    unsafe fn try_promote_global_ref(
        &self, global: NonNull<c_void>,
    ) -> Result<Option<OwnedRef<'_, 'thread>>, Error> {
        let table = self.ready_table()?;
        // SAFETY: exact NewLocalRef/DeleteLocalRef slots from this live table.
        let (new, delete) = unsafe {
            (
                core::ptr::addr_of!((*table).new_local_ref).read(),
                core::ptr::addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewLocalRef"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: NewLocalRef promotes the weak reference atomically, or
        // returns null; checking IsSameObject first would leave a GC race.
        let local = unsafe { new(self.ptr.as_ptr(), global.as_ptr()) };
        match self.owned_ref(local, delete, "NewLocalRef") {
            Ok(local) => Ok(Some(local)),
            Err(Error::NullResult(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn owned_ref(
        &self,
        ptr: *mut c_void,
        delete: DeleteRefFn,
        name: &'static str,
    ) -> Result<OwnedRef<'_, 'thread>, Error> {
        let owned = NonNull::new(ptr).map(|ptr| OwnedRef {
            env: self,
            ptr,
            delete,
        });
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        owned.ok_or(Error::NullResult(name))
    }

    /// Query the VM's JNI version, refusing to call through a pending exception.
    pub fn version(&self) -> Result<i32, Error> {
        let table = self.ready_table()?;
        // SAFETY: this slot and its ABI are fixed by JNI; we verify offsets
        // against Android NDK headers. The returned pointer lives in the VM.
        let function = unsafe { core::ptr::addr_of!((*table).get_version).read() }
            .ok_or(Error::MissingFunction("GetVersion"))?;
        Ok(unsafe { function(self.ptr.as_ptr()) })
    }

    /// Consume the pending Java exception and return a scoped reference to it.
    /// Only for native boundaries which own exception handling. Resolve all
    /// three JNI slots before clearing anything, even on a partial table.
    #[cfg(all(target_os = "android", any(feature = "ui", feature = "network")))]
    pub(crate) fn take_pending_exception(&self) -> Result<Option<LocalInstance<'_, 'thread>>, Error> {
        let table = self.table()?;
        // SAFETY: ExceptionOccurred and ExceptionClear may run with a pending
        // exception. A non-null result is a fresh local on this JNI thread.
        unsafe {
            let take = core::ptr::addr_of!((*table).exception_occurred).read()
                .ok_or(Error::MissingFunction("ExceptionOccurred"))?;
            let clear = core::ptr::addr_of!((*table).exception_clear).read()
                .ok_or(Error::MissingFunction("ExceptionClear"))?;
            let delete = core::ptr::addr_of!((*table).delete_local_ref).read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let raw = take(self.ptr.as_ptr());
            if raw.is_null() { return Ok(None); }
            clear(self.ptr.as_ptr());
            self.owned_ref(raw, delete, "ExceptionOccurred").map(LocalInstance).map(Some)
        }
    }

    /// Explicitly consume a pending Java exception at a native boundary.
    /// Returns false if none was pending. Do not use this when the Java
    /// caller is meant to receive the exception.
    pub fn discard_pending_exception(&self) -> Result<bool, Error> {
        if !self.exception_pending()? {
            return Ok(false);
        }
        let table = self.table()?;
        // SAFETY: ExceptionClear is legal with a pending exception.
        let clear = unsafe { core::ptr::addr_of!((*table).exception_clear).read() }
            .ok_or(Error::MissingFunction("ExceptionClear"))?;
        unsafe { clear(self.ptr.as_ptr()) };
        Ok(true)
    }

    /// Print the pending exception and its stack trace to logcat, then clear it.
    /// Returns whether there was one.
    #[cfg(all(target_os = "android", feature = "ui"))]
    pub(crate) fn log_pending_exception(&self) -> Result<bool, Error> {
        if !self.exception_pending()? {
            return Ok(false);
        }
        let table = self.table()?;
        // SAFETY: ExceptionDescribe is legal with a pending exception and has
        // the same void(JNIEnv*) signature as ExceptionClear.
        if let Some(describe) = unsafe { core::ptr::addr_of!((*table).exception_describe).read() } {
            unsafe { describe(self.ptr.as_ptr()) };
        }
        self.discard_pending_exception()?;
        Ok(true)
    }

    /// Call a known zero-arg cleanup method, retaining any original Java
    /// exception. Resolve the cleanup method before the fallible read.
    ///
    /// # Safety
    /// The receiver and method must belong to this frame and describe the
    /// exact void JNI call. Cleanup must be valid after a failed read.
    unsafe fn finish_void_preserving_exception(
        &self,
        receiver: NonNull<c_void>,
        method: NonNull<c_void>,
    ) -> Result<(), Error> {
        let table = self.table()?;
        let call = unsafe { core::ptr::addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        if !self.exception_pending()? {
            unsafe { call(self.ptr.as_ptr(), receiver.as_ptr(), method.as_ptr(), core::ptr::null()) };
            return if self.exception_pending()? { Err(Error::PendingException) } else { Ok(()) };
        }

        let (occurred, clear, throw, delete) = unsafe {
            (
                core::ptr::addr_of!((*table).exception_occurred).read(),
                core::ptr::addr_of!((*table).exception_clear).read(),
                core::ptr::addr_of!((*table).throw).read(),
                core::ptr::addr_of!((*table).delete_local_ref).read(),
            )
        };
        let occurred = occurred.ok_or(Error::MissingFunction("ExceptionOccurred"))?;
        let clear = clear.ok_or(Error::MissingFunction("ExceptionClear"))?;
        let throw = throw.ok_or(Error::MissingFunction("Throw"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: ExceptionOccurred is permitted with a pending throwable.
        // Keep its local reference live while cleanup temporarily clears it.
        let pending = NonNull::new(unsafe { occurred(self.ptr.as_ptr()) })
            .ok_or(Error::NullResult("ExceptionOccurred"))?;
        let saved = OwnedRef { env: self, ptr: pending, delete };
        unsafe {
            clear(self.ptr.as_ptr());
            call(self.ptr.as_ptr(), receiver.as_ptr(), method.as_ptr(), core::ptr::null());
            // A secondary close exception must not replace the primary read error.
            clear(self.ptr.as_ptr());
        }
        let status = unsafe { throw(self.ptr.as_ptr(), saved.ptr.as_ptr()) };
        if status == 0 {
            Err(Error::PendingException)
        } else {
            Err(Error::VmStatus { function: "Throw", code: status })
        }
    }

    /// Run JNI destructor cleanup without replacing the Java caller's
    /// original throwable. A secondary cleanup throwable is discarded.
    /// Ordinary explicit close paths should continue to surface errors.
    pub(crate) fn with_preserved_drop_exception(
        &self,
        cleanup: impl FnOnce(),
    ) -> Result<(), Error> {
        type Clear = unsafe extern "system" fn(*mut RawEnv);
        type Throw = unsafe extern "system" fn(*mut RawEnv, *mut c_void) -> i32;
        struct Restore<'env, 'thread> {
            env: &'env Env<'thread>,
            clear: Clear,
            saved: Option<(OwnedRef<'env, 'thread>, Throw)>,
        }
        impl Drop for Restore<'_, '_> {
            fn drop(&mut self) {
                // SAFETY: same live JNI thread; clearing is allowed with
                // an exception pending. The saved throwable remains local.
                unsafe { (self.clear)(self.env.ptr.as_ptr()) };
                if let Some((throwable, throw)) = &self.saved {
                    let _ = unsafe { throw(self.env.ptr.as_ptr(), throwable.ptr.as_ptr()) };
                }
            }
        }

        let table = self.table()?;
        let clear = unsafe { core::ptr::addr_of!((*table).exception_clear).read() }
            .ok_or(Error::MissingFunction("ExceptionClear"))?;
        let saved = if self.exception_pending()? {
            let (occurred, throw, delete) = unsafe {
                (
                    core::ptr::addr_of!((*table).exception_occurred).read(),
                    core::ptr::addr_of!((*table).throw).read(),
                    core::ptr::addr_of!((*table).delete_local_ref).read(),
                )
            };
            let occurred = occurred.ok_or(Error::MissingFunction("ExceptionOccurred"))?;
            let throw = throw.ok_or(Error::MissingFunction("Throw"))?;
            let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            // SAFETY: legal with a pending exception on the current frame.
            let ptr = NonNull::new(unsafe { occurred(self.ptr.as_ptr()) })
                .ok_or(Error::NullResult("ExceptionOccurred"))?;
            Some((OwnedRef { env: self, ptr, delete }, throw))
        } else {
            None
        };
        let guard = Restore { env: self, clear, saved };
        if guard.saved.is_some() {
            unsafe { clear(self.ptr.as_ptr()) };
        }
        cleanup();
        drop(guard);
        Ok(())
    }

    /// Check the pending-exception flag without creating a local reference.
    pub fn exception_pending(&self) -> Result<bool, Error> {
        let table = self.table()?;
        // SAFETY: slot 228 is JNI 1.2 ExceptionCheck, verified against the NDK.
        let function = unsafe { core::ptr::addr_of!((*table).exception_check).read() }
            .ok_or(Error::MissingFunction("ExceptionCheck"))?;
        Ok(unsafe { function(self.ptr.as_ptr()) } != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "system" fn fake_version(_: *mut RawEnv) -> i32 {
        0x0001_0006
    }
    unsafe extern "system" fn fake_exception(_: *mut RawEnv) -> u8 {
        0
    }
    unsafe extern "system" fn pending(_: *mut RawEnv) -> u8 {
        1
    }

    #[test]
    fn weak_local_promotion_preserves_missing_and_pending_distinction() {
        use core::sync::atomic::{AtomicUsize, Ordering};
        static DELETED: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "system" fn promote(_: *mut RawEnv, object: *mut c_void) -> *mut c_void {
            object
        }
        unsafe extern "system" fn cleared(_: *mut RawEnv, _: *mut c_void) -> *mut c_void {
            core::ptr::null_mut()
        }
        unsafe extern "system" fn release(_: *mut RawEnv, _: *mut c_void) {
            DELETED.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: the C table's fields are raw pointers or nullable JNI
        // fn pointers; zero represents null for every unused test slot.
        let mut table: NativeInterface = unsafe { core::mem::zeroed() };
        table.new_local_ref = Some(promote);
        table.delete_local_ref = Some(release);
        table.exception_check = Some(fake_exception);
        let mut raw: RawEnv = &table;
        let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(raw).cast()) }.unwrap();
        let simulated = NonNull::<u8>::dangling().cast();
        let local = unsafe { env.try_promote_global_ref(simulated) }.unwrap().unwrap();
        assert_eq!(local.ptr, simulated);
        drop(local);
        assert_eq!(DELETED.load(Ordering::Relaxed), 1);

        table.new_local_ref = Some(cleared);
        let mut raw: RawEnv = &table;
        let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(raw).cast()) }.unwrap();
        assert!(unsafe { env.try_promote_global_ref(simulated) }.unwrap().is_none());

        table.exception_check = Some(pending);
        let mut raw: RawEnv = &table;
        let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(raw).cast()) }.unwrap();
        assert!(matches!(unsafe { env.try_promote_global_ref(simulated) }, Err(Error::PendingException)));
        assert_eq!(DELETED.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn strong_global_identity_skips_local_promotion_and_checks_vm_and_exceptions() {
        use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};
        static CURRENT_VM: AtomicPtr<RawVm> = AtomicPtr::new(core::ptr::null_mut());
        static COMPARES: AtomicUsize = AtomicUsize::new(0);
        static PENDING: AtomicBool = AtomicBool::new(false);
        static FAIL_COMPARE: AtomicBool = AtomicBool::new(false);
        unsafe extern "system" fn vm_of(_: *mut RawEnv, out: *mut *mut RawVm) -> i32 {
            unsafe { out.write(CURRENT_VM.load(Ordering::Relaxed)) };
            0
        }
        unsafe extern "system" fn exception(_: *mut RawEnv) -> u8 {
            u8::from(PENDING.load(Ordering::Relaxed))
        }
        unsafe extern "system" fn same(_: *mut RawEnv, first: *mut c_void, second: *mut c_void) -> u8 {
            COMPARES.fetch_add(1, Ordering::Relaxed);
            if FAIL_COMPARE.load(Ordering::Relaxed) { PENDING.store(true, Ordering::Relaxed); }
            u8::from(first == second)
        }
        // These are mock VM and JNI tables; no JNI handle leaves this test.
        let invoke: InvokeInterface = unsafe { core::mem::zeroed() };
        let mut raw_vm: RawVm = &invoke;
        let mut other_vm: RawVm = &invoke;
        let vm = Vm { ptr: NonNull::from(&mut raw_vm), _lifetime: PhantomData };
        CURRENT_VM.store(&mut raw_vm, Ordering::Relaxed);
        let mut table: NativeInterface = unsafe { core::mem::zeroed() };
        table.get_java_vm = Some(vm_of);
        table.exception_check = Some(exception);
        table.is_same_object = Some(same);
        // Deliberately leave NewLocalRef/DeleteLocalRef absent.
        let mut raw: RawEnv = &table;
        let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(raw).cast()) }.unwrap();
        let mut first = 0u8;
        let mut second = 0u8;
        let first = NonNull::from(&mut first).cast();
        let second = NonNull::from(&mut second).cast();
        let mut global = core::mem::ManuallyDrop::new(VmGlobalInstance(VmOwnedRef {
            vm: &vm, ptr: Some(first), kind: GlobalRefKind::Strong,
        }));
        assert!(unsafe { global.same_live_object(&env, first) }.unwrap());
        assert!(!unsafe { global.same_live_object(&env, second) }.unwrap());
        assert_eq!(COMPARES.load(Ordering::Relaxed), 2);
        CURRENT_VM.store(&mut other_vm, Ordering::Relaxed);
        assert!(matches!(unsafe { global.same_live_object(&env, first) }, Err(Error::WrongVm)));
        CURRENT_VM.store(&mut raw_vm, Ordering::Relaxed);
        PENDING.store(true, Ordering::Relaxed);
        assert!(matches!(unsafe { global.same_live_object(&env, first) }, Err(Error::PendingException)));
        assert_eq!(COMPARES.load(Ordering::Relaxed), 2);
        PENDING.store(false, Ordering::Relaxed);
        FAIL_COMPARE.store(true, Ordering::Relaxed);
        assert!(matches!(unsafe { global.same_live_object(&env, first) }, Err(Error::PendingException)));
        assert_eq!(COMPARES.load(Ordering::Relaxed), 3);
        PENDING.store(false, Ordering::Relaxed);
        FAIL_COMPARE.store(false, Ordering::Relaxed);
        global.0.ptr = None;
        assert!(matches!(unsafe { global.same_live_object(&env, first) }, Err(Error::NullResult("closed global reference"))));
        assert_eq!(COMPARES.load(Ordering::Relaxed), 3);
        CURRENT_VM.store(core::ptr::null_mut(), Ordering::Relaxed);
    }

    #[test]
    fn new_float_array_checks_slots_length_exception_and_local_ownership() {
        use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        static PENDING: AtomicBool = AtomicBool::new(false);
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        static LENGTH: AtomicUsize = AtomicUsize::new(0);
        static DELETES: AtomicUsize = AtomicUsize::new(0);
        static WRITES: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "system" fn write(_: *mut RawEnv, object: *mut c_void, start: i32, count: i32, input: *const f32) {
            assert_eq!(object, NonNull::<u8>::dangling().cast().as_ptr());
            assert_eq!((start, count), (0, 3));
            let words = unsafe { core::slice::from_raw_parts(input, count as usize) };
            assert_eq!(words.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), [1.5f32.to_bits(), (-0.0f32).to_bits(), 0x7fc0_0001]);
            if WRITES.fetch_add(1, Ordering::Relaxed) == 2 { PENDING.store(true, Ordering::Relaxed); }
        }
        unsafe extern "system" fn exception(_: *mut RawEnv) -> u8 {
            u8::from(PENDING.load(Ordering::Relaxed))
        }
        unsafe extern "system" fn allocate(_: *mut RawEnv, length: i32) -> *mut c_void {
            CALLS.fetch_add(1, Ordering::Relaxed);
            LENGTH.store(length as usize, Ordering::Relaxed);
            if matches!(length, 17 | 18) { PENDING.store(true, Ordering::Relaxed); }
            if matches!(length, 17 | 19) { core::ptr::null_mut() } else { NonNull::<u8>::dangling().cast().as_ptr() }
        }
        unsafe extern "system" fn delete(_: *mut RawEnv, object: *mut c_void) {
            assert_eq!(object, NonNull::<u8>::dangling().cast().as_ptr());
            DELETES.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: unused slots are null pointers; the installed callbacks
        // emulate only the exactly typed JNI operations this helper needs.
        let mut table: NativeInterface = unsafe { core::mem::zeroed() };
        table.exception_check = Some(exception);
        let run = |table: &NativeInterface, length| {
            let mut raw: RawEnv = table;
            let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(raw).cast()) }.unwrap();
            env.new_float_array(length).map(|array| {
                assert_eq!(array.array.ptr, NonNull::<u8>::dangling().cast());
                drop(array);
            })
        };
        assert_eq!(run(&table, 0), Err(Error::MissingFunction("NewFloatArray")));
        table.new_float_array = Some(allocate);
        assert_eq!(run(&table, 1), Err(Error::MissingFunction("SetFloatArrayRegion")));
        table.set_float_array_region = Some(write);
        assert_eq!(run(&table, 1), Err(Error::MissingFunction("DeleteLocalRef")));
        table.delete_local_ref = Some(delete);
        assert_eq!(run(&table, i32::MAX as usize + 1), Err(Error::ArrayTooLarge));
        PENDING.store(true, Ordering::Relaxed);
        assert_eq!(run(&table, 1), Err(Error::PendingException));
        assert_eq!(CALLS.load(Ordering::Relaxed), 0);
        PENDING.store(false, Ordering::Relaxed);
        for length in [0, 65_536] {
            assert_eq!(run(&table, length), Ok(()));
            assert_eq!(LENGTH.load(Ordering::Relaxed), length);
        }
        assert_eq!(DELETES.load(Ordering::Relaxed), 2);
        assert_eq!(run(&table, 17), Err(Error::PendingException));
        assert_eq!(DELETES.load(Ordering::Relaxed), 2);
        PENDING.store(false, Ordering::Relaxed);
        assert_eq!(run(&table, 18), Err(Error::PendingException));
        assert_eq!(DELETES.load(Ordering::Relaxed), 3);
        PENDING.store(false, Ordering::Relaxed);
        assert_eq!(run(&table, 19), Err(Error::NullResult("NewFloatArray")));
        assert_eq!(CALLS.load(Ordering::Relaxed), 5);
        assert_eq!(DELETES.load(Ordering::Relaxed), 3);
        let mut raw: RawEnv = &table;
        let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(raw).cast()) }.unwrap();
        let mut scratch = env.new_float_array(3).unwrap();
        assert_eq!(scratch.write_exact(&[1.5]), Err(Error::ArrayTooLarge));
        assert_eq!(WRITES.load(Ordering::Relaxed), 0);
        let exact = [1.5, -0.0, f32::from_bits(0x7fc0_0001)];
        assert_eq!(scratch.write_exact(&exact), Ok(()));
        assert_eq!(scratch.write_exact(&exact), Ok(()));
        assert_eq!(scratch.write_exact(&exact), Err(Error::PendingException));
        assert_eq!(scratch.write_exact(&exact), Err(Error::PendingException));
        assert_eq!(WRITES.load(Ordering::Relaxed), 3);
        drop(scratch);
        assert_eq!(DELETES.load(Ordering::Relaxed), 4);
        PENDING.store(false, Ordering::Relaxed);
        let mut empty = env.new_float_array(0).unwrap();
        assert_eq!(empty.write_exact(&[]), Ok(()));
        assert_eq!(WRITES.load(Ordering::Relaxed), 3);
        drop(empty);
        assert_eq!(DELETES.load(Ordering::Relaxed), 5);
    }

    #[test]
    fn invokes_only_the_selected_slots() {
        let table = NativeInterface {
            reserved: [core::ptr::null_mut(); 4],
            get_version: Some(fake_version),
            _define_class: None,
            find_class: None,
            _before_throw: [None; 6],
            throw: None,
            _throw_new: None,
            exception_occurred: None,
            exception_describe: None,
            exception_clear: None,
            _before_global_refs: [None; 3],
            new_global_ref: None,
            delete_global_ref: None,
            delete_local_ref: None,
            is_same_object: None,
            new_local_ref: None,
            _ensure_local_capacity: None,
            alloc_object: None,
            _before_new_object_a: [None; 2],
            new_object_a: None,
            _get_object_class: None,
            is_instance_of: None,
            get_method_id: None,
            _before_call_object: [None; 2],
            call_object_method_a: None,
            _before_call_boolean: [None; 2],
            call_boolean_method_a: None,
            _before_call_int: [None; 11],
            call_int_method_a: None,
            _before_call_long: [None; 2],
            call_long_method_a: None,
            _before_call_float: [None; 2],
            call_float_method_a: None,
            _before_call_double: [None; 2],
            call_double_method_a: None,
            _before_call_void: [None; 2],
            call_void_method_a: None,
            _before_get_field_id: [None; 30],
            get_field_id: None,
            get_object_field: None,
            get_boolean_field: None,
            _before_get_int_field: [None; 3],
            get_int_field: None,
            get_long_field: None,
            get_float_field: None,
            _before_get_static_method_id: [None; 10],
            get_static_method_id: None,
            _before_call_static_object: [None; 2],
            call_static_object_method_a: None,
            _before_call_static_boolean: [None; 2],
            call_static_boolean_method_a: None,
            _before_call_static_int: [None; 11],
            call_static_int_method_a: None,
            _before_call_static_long: [None; 2],
            call_static_long_method_a: None,
            _before_call_static_float: [None; 2],
            call_static_float_method_a: None,
            _before_get_static_field_id: [None; 6],
            get_static_field_id: None,
            get_static_object_field: None,
            _before_get_static_int_field: [None; 4],
            get_static_int_field: None,
            _before_new_string: [None; 12],
            new_string: None,
            get_string_length: None,
            _before_new_string_utf: [None; 2],
            new_string_utf: None,
            _before_array_length: [None; 3],
            get_array_length: None,
            new_object_array: None,
            get_object_array_element: None,
            set_object_array_element: None,
            _new_boolean_array: None,
            new_byte_array: None,
            _before_new_int_array: [None; 2],
            new_int_array: None,
            new_long_array: None,
            new_float_array: None,
            _before_get_boolean_array_region: [None; 17],
            get_boolean_array_region: None,
            get_byte_array_region: None,
            get_char_array_region: None,
            get_short_array_region: None,
            get_int_array_region: None,
            get_long_array_region: None,
            get_float_array_region: None,
            get_double_array_region: None,
            set_boolean_array_region: None,
            set_byte_array_region: None,
            set_char_array_region: None,
            set_short_array_region: None,
            set_int_array_region: None,
            set_long_array_region: None,
            set_float_array_region: None,
            set_double_array_region: None,
            register_natives: None,
            _before_get_java_vm: [None; 3],
            get_java_vm: None,
            get_string_region: None,
            _before_new_weak_global_ref: [None; 5],
            new_weak_global_ref: None,
            delete_weak_global_ref: None,
            exception_check: Some(fake_exception),
            _new_direct_byte_buffer: None,
            get_direct_buffer_address: None,
            get_direct_buffer_capacity: None,
            get_object_ref_type: None,
        };
        let mut ptr: RawEnv = &table;
        let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(ptr).cast()) }.unwrap();
        assert_eq!(env.version().unwrap(), 0x0001_0006);
        assert!(!env.exception_pending().unwrap());
        let table = NativeInterface {
            exception_check: Some(pending),
            ..table
        };
        let mut ptr: RawEnv = &table;
        let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(ptr).cast()) }.unwrap();
        assert!(env.exception_pending().unwrap());
        assert_eq!(env.version(), Err(Error::PendingException));
    }

    #[test]
    fn rejects_null_handles_and_missing_entries() {
        assert!(matches!(
            unsafe { Env::from_raw(core::ptr::null_mut()) },
            Err(Error::NullEnv)
        ));
        let mut ptr: RawEnv = core::ptr::null();
        assert!(matches!(
            unsafe { Env::from_raw(core::ptr::addr_of_mut!(ptr).cast()) },
            Err(Error::NullTable)
        ));
        let table = NativeInterface {
            reserved: [core::ptr::null_mut(); 4],
            get_version: None,
            _define_class: None,
            find_class: None,
            _before_throw: [None; 6],
            throw: None,
            _throw_new: None,
            exception_occurred: None,
            exception_describe: None,
            exception_clear: None,
            _before_global_refs: [None; 3],
            new_global_ref: None,
            delete_global_ref: None,
            delete_local_ref: None,
            is_same_object: None,
            new_local_ref: None,
            _ensure_local_capacity: None,
            alloc_object: None,
            _before_new_object_a: [None; 2],
            new_object_a: None,
            _get_object_class: None,
            is_instance_of: None,
            get_method_id: None,
            _before_call_object: [None; 2],
            call_object_method_a: None,
            _before_call_boolean: [None; 2],
            call_boolean_method_a: None,
            _before_call_int: [None; 11],
            call_int_method_a: None,
            _before_call_long: [None; 2],
            call_long_method_a: None,
            _before_call_float: [None; 2],
            call_float_method_a: None,
            _before_call_double: [None; 2],
            call_double_method_a: None,
            _before_call_void: [None; 2],
            call_void_method_a: None,
            _before_get_field_id: [None; 30],
            get_field_id: None,
            get_object_field: None,
            get_boolean_field: None,
            _before_get_int_field: [None; 3],
            get_int_field: None,
            get_long_field: None,
            get_float_field: None,
            _before_get_static_method_id: [None; 10],
            get_static_method_id: None,
            _before_call_static_object: [None; 2],
            call_static_object_method_a: None,
            _before_call_static_boolean: [None; 2],
            call_static_boolean_method_a: None,
            _before_call_static_int: [None; 11],
            call_static_int_method_a: None,
            _before_call_static_long: [None; 2],
            call_static_long_method_a: None,
            _before_call_static_float: [None; 2],
            call_static_float_method_a: None,
            _before_get_static_field_id: [None; 6],
            get_static_field_id: None,
            get_static_object_field: None,
            _before_get_static_int_field: [None; 4],
            get_static_int_field: None,
            _before_new_string: [None; 12],
            new_string: None,
            get_string_length: None,
            _before_new_string_utf: [None; 2],
            new_string_utf: None,
            _before_array_length: [None; 3],
            get_array_length: None,
            new_object_array: None,
            get_object_array_element: None,
            set_object_array_element: None,
            _new_boolean_array: None,
            new_byte_array: None,
            _before_new_int_array: [None; 2],
            new_int_array: None,
            new_long_array: None,
            new_float_array: None,
            _before_get_boolean_array_region: [None; 17],
            get_boolean_array_region: None,
            get_byte_array_region: None,
            get_char_array_region: None,
            get_short_array_region: None,
            get_int_array_region: None,
            get_long_array_region: None,
            get_float_array_region: None,
            get_double_array_region: None,
            set_boolean_array_region: None,
            set_byte_array_region: None,
            set_char_array_region: None,
            set_short_array_region: None,
            set_int_array_region: None,
            set_long_array_region: None,
            set_float_array_region: None,
            set_double_array_region: None,
            register_natives: None,
            _before_get_java_vm: [None; 3],
            get_java_vm: None,
            get_string_region: None,
            _before_new_weak_global_ref: [None; 5],
            new_weak_global_ref: None,
            delete_weak_global_ref: None,
            exception_check: None,
            _new_direct_byte_buffer: None,
            get_direct_buffer_address: None,
            get_direct_buffer_capacity: None,
            get_object_ref_type: None,
        };
        ptr = &table;
        let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(ptr).cast()) }.unwrap();
        assert_eq!(env.version(), Err(Error::MissingFunction("ExceptionCheck")));
        assert_eq!(
            env.exception_pending(),
            Err(Error::MissingFunction("ExceptionCheck"))
        );
    }
}
