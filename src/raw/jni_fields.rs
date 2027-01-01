//! Small JNI field and reference helpers shared by the Android component,
//! attachment provider and VoIP code. They used to live in the VoIP files.
use super::super::{Env, Error, JValue, LocalClass, LocalInstance, OwnedRef, Vm, VmGlobalInstance};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

pub(super) fn field(
    env: &Env<'_>,
    class: &LocalClass<'_, '_>,
    name: &CStr,
    sig: &CStr,
) -> Result<NonNull<c_void>, Error> {
    let table = env.ready_table()?;
    let get = unsafe { addr_of!((*table).get_field_id).read() }
        .ok_or(Error::MissingFunction("GetFieldID"))?;
    let raw = unsafe {
        get(
            env.ptr.as_ptr(),
            class.0.ptr.as_ptr(),
            name.as_ptr(),
            sig.as_ptr(),
        )
    };
    env.checked_pointer(raw, "Android component metadata field")
}

pub(super) unsafe fn object_field<'env, 'thread>(
    env: &'env Env<'thread>,
    receiver: NonNull<c_void>,
    field: NonNull<c_void>,
) -> Result<Option<OwnedRef<'env, 'thread>>, Error> {
    let table = env.ready_table()?;
    let (get, delete) = unsafe {
        (
            addr_of!((*table).get_object_field).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let get = get.ok_or(Error::MissingFunction("GetObjectField"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let raw = unsafe { get(env.ptr.as_ptr(), receiver.as_ptr(), field.as_ptr()) };
    if raw.is_null() && !env.exception_pending()? {
        return Ok(None);
    }
    env.owned_ref(raw, delete, "Android component metadata object field")
        .map(Some)
}

pub(super) unsafe fn boolean_field(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    field: NonNull<c_void>,
) -> Result<bool, Error> {
    let table = env.ready_table()?;
    let get = unsafe { addr_of!((*table).get_boolean_field).read() }
        .ok_or(Error::MissingFunction("GetBooleanField"))?;
    let value = unsafe { get(env.ptr.as_ptr(), receiver.as_ptr(), field.as_ptr()) };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    Ok(value != 0)
}

/// Retain an already verified strong reference from the current frame.
pub(super) unsafe fn retain_object<'owner, 'vm>(
    env: &Env<'_>,
    vm: &'owner Vm<'vm>,
    object: NonNull<c_void>,
) -> Result<VmGlobalInstance<'owner, 'vm>, Error> {
    vm.check_env(env)?;
    let table = env.ready_table()?;
    let (duplicate, delete) = unsafe {
        (
            addr_of!((*table).new_local_ref).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let duplicate = duplicate.ok_or(Error::MissingFunction("NewLocalRef"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: called after validating the borrowed object in this JNI frame.
    let local = LocalInstance(env.owned_ref(
        unsafe { duplicate(env.ptr.as_ptr(), object.as_ptr()) },
        delete,
        "VoIP control object",
    )?);
    vm.keep_instance(&local)
}

/// Call an object-returning Java method with exact arguments.
pub(super) unsafe fn object<'env, 'thread>(
    env: &'env Env<'thread>,
    receiver: NonNull<c_void>,
    id: NonNull<c_void>,
    args: &[JValue],
    op: &'static str,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let table = env.ready_table()?;
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let p = if args.is_empty() {
        core::ptr::null()
    } else {
        args.as_ptr()
    };
    // SAFETY: private caller supplies exact method and live objects.
    env.owned_ref(
        unsafe { call(env.ptr.as_ptr(), receiver.as_ptr(), id.as_ptr(), p) },
        delete,
        op,
    )
}
