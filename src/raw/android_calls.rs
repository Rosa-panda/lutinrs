//! Shared helpers for Android APIs using known JNI signatures.
use super::super::{Env, Error, LocalClass, OwnedRef};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

pub(super) fn method_id(
    env: &Env<'_>,
    class: &LocalClass<'_, '_>,
    name: &CStr,
    signature: &CStr,
    operation: &'static str,
) -> Result<NonNull<c_void>, Error> {
    let table = env.ready_table()?;
    // SAFETY: slot 33 is GetMethodID and all private callers pass a class
    // from this env with live JNI C strings for the known descriptors.
    let get = unsafe { addr_of!((*table).get_method_id).read() }
        .ok_or(Error::MissingFunction("GetMethodID"))?;
    let id = unsafe {
        get(
            env.ptr.as_ptr(),
            class.0.ptr.as_ptr(),
            name.as_ptr(),
            signature.as_ptr(),
        )
    };
    env.checked_pointer(id, operation)
}

pub(super) fn copy_string(value: OwnedRef<'_, '_>) -> Result<String, Error> {
    let env = value.env;
    let table = env.ready_table()?;
    // SAFETY: the caller obtained a String via an exact return descriptor.
    let (len, copy) = unsafe {
        (
            addr_of!((*table).get_string_length).read(),
            addr_of!((*table).get_string_region).read(),
        )
    };
    let len = len.ok_or(Error::MissingFunction("GetStringLength"))?;
    let len = unsafe { len(env.ptr.as_ptr(), value.ptr.as_ptr()) };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    let size = usize::try_from(len).map_err(|_| Error::StringTooLong)?;
    if size == 0 {
        return Ok(String::new());
    }
    let copy = copy.ok_or(Error::MissingFunction("GetStringRegion"))?;
    let mut units = vec![0_u16; size];
    // SAFETY: String is immutable; the region length just returned by the
    // JVM fits in the live output buffer of size UTF-16 units.
    unsafe {
        copy(
            env.ptr.as_ptr(),
            value.ptr.as_ptr(),
            0,
            len,
            units.as_mut_ptr(),
        )
    };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    String::from_utf16(&units).map_err(|_| Error::InvalidUtf16)
}
