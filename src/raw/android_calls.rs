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
    copy_string_bounded(value, usize::MAX).map(|(text, _)| text)
}

pub(super) enum BoundedUtf16Region<'out> {
    Copied(&'out [u16]),
    TooLong(usize),
}

/// Copies exactly a complete String or leaves insufficient scratch unchanged.
/// SAFETY: the reference must be a live java.lang.String in this JNI frame.
pub(super) unsafe fn string_utf16_region_into<'out>(
    env: &Env<'_>, value: NonNull<c_void>, scratch: &'out mut [u16],
) -> Result<BoundedUtf16Region<'out>, Error> {
    let table = env.ready_table()?;
    // SAFETY: GetStringLength and GetStringRegion are exact stable JNI slots.
    let (len, copy) = unsafe {
        (addr_of!((*table).get_string_length).read(), addr_of!((*table).get_string_region).read())
    };
    let len = len.ok_or(Error::MissingFunction("GetStringLength"))?;
    let copy = copy.ok_or(Error::MissingFunction("GetStringRegion"))?;
    // SAFETY: the caller guarantees a live immutable Java String.
    let units = unsafe { len(env.ptr.as_ptr(), value.as_ptr()) };
    if env.exception_pending()? { return Err(Error::PendingException); }
    let size = usize::try_from(units).map_err(|_| Error::StringTooLong)?;
    let Some(output) = scratch.get_mut(..size) else { return Ok(BoundedUtf16Region::TooLong(size)); };
    if size != 0 {
        // SAFETY: exact code-unit count and a sufficiently large caller buffer.
        unsafe { copy(env.ptr.as_ptr(), value.as_ptr(), 0, units, output.as_mut_ptr()) };
        if env.exception_pending()? { return Err(Error::PendingException); }
    }
    Ok(BoundedUtf16Region::Copied(output))
}

/// Return decoded text and the exact Java UTF-16 length.
pub(super) fn copy_string_bounded(
    value: OwnedRef<'_, '_>,
    max_units: usize,
) -> Result<(String, usize), Error> {
    match copy_string_under_budget(value, max_units)? {
        BoundedJavaString::Copied(text, units) => Ok((text, units)),
        BoundedJavaString::OverBudget(_) => Err(Error::StringTooLong),
    }
}

pub(super) enum BoundedJavaString {
    Copied(String, usize),
    OverBudget(usize),
}

/// Return the original code-unit length before requesting any string region.
pub(super) fn copy_string_under_budget(
    value: OwnedRef<'_, '_>, max_units: usize,
) -> Result<BoundedJavaString, Error> {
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
    if size > max_units {
        return Ok(BoundedJavaString::OverBudget(size));
    }
    if size == 0 {
        return Ok(BoundedJavaString::Copied(String::new(), 0));
    }
    let copy = copy.ok_or(Error::MissingFunction("GetStringRegion"))?;
    with_string_scratch(size, |units| {
        // SAFETY: String is immutable; the length returned by the JVM
        // exactly matches this initialized temporary UTF-16 region.
        unsafe {
            copy(env.ptr.as_ptr(), value.ptr.as_ptr(), 0, len, units.as_mut_ptr());
        }
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        String::from_utf16(units)
            .map(|text| BoundedJavaString::Copied(text, size))
            .map_err(|_| Error::InvalidUtf16)
    })
}

const SHORT_STRING_UNITS: usize = 128;

fn with_string_scratch<T>(
    size: usize, copy: impl FnOnce(&mut [u16]) -> Result<T, Error>,
) -> Result<T, Error> {
    if size <= SHORT_STRING_UNITS {
        let mut stack = [0_u16; SHORT_STRING_UNITS];
        return copy(&mut stack[..size]);
    }
    let mut heap = Vec::new();
    heap.try_reserve_exact(size).map_err(|_| Error::ArrayAllocationFailed)?;
    heap.resize(size, 0_u16);
    copy(&mut heap)
}

#[cfg(test)]
#[test]
fn bounded_jni_string_scratch_keeps_exact_lengths_and_unicode() {
    for len in [SHORT_STRING_UNITS, SHORT_STRING_UNITS + 1] {
        let text = with_string_scratch(len, |units| {
            assert_eq!(units.len(), len);
            units.fill(b'x'.into());
            units[len - 2] = 0xd83d;
            units[len - 1] = 0xde80;
            String::from_utf16(units).map_err(|_| Error::InvalidUtf16)
        }).unwrap();
        assert_eq!(text.encode_utf16().count(), len);
        assert!(text.ends_with('🚀'));
    }
}

/// Caller supplies a live receiver with a matching zero-argument object signature.
pub(super) unsafe fn object_no_args<'env, 'thread>(
    env: &'env Env<'thread>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    name: &CStr,
    signature: &CStr,
    operation: &'static str,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let method = method_id(env, class, name, signature, operation)?;
    let table = env.table()?;
    // SAFETY: read the exact typed JNI slots already checked against the NDK.
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: callers supply a live receiver and a known zero-argument object signature.
    let value = unsafe {
        call(
            env.ptr.as_ptr(),
            receiver.as_ptr(),
            method.as_ptr(),
            core::ptr::null(),
        )
    };
    env.owned_ref(value, delete, operation)
}

/// Copy an owned Java String[] through bounded local references.
/// # Safety
/// array must be a live Java String[] in its Env.
pub(super) unsafe fn copy_string_array(
    array: OwnedRef<'_, '_>,
    max_elements: usize,
    max_utf16_units: usize,
) -> Result<Vec<Option<String>>, Error> {
    let env = array.env;
    let table = env.ready_table()?;
    // SAFETY: exact array slots.
    let (length, get, delete) = unsafe {
        (
            addr_of!((*table).get_array_length).read(),
            addr_of!((*table).get_object_array_element).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let length = length.ok_or(Error::MissingFunction("GetArrayLength"))?;
    let get = get.ok_or(Error::MissingFunction("GetObjectArrayElement"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: caller guarantees live String[].
    let len = unsafe { length(env.ptr.as_ptr(), array.ptr.as_ptr()) };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    let count = usize::try_from(len).map_err(|_| Error::ArrayTooLarge)?;
    if count > max_elements {
        return Err(Error::ArrayTooLarge);
    }
    let mut out = Vec::new();
    out.try_reserve_exact(count)
        .map_err(|_| Error::ArrayAllocationFailed)?;
    let mut remaining = max_utf16_units;
    for index in 0..len {
        // SAFETY: in-bounds index, valid String[] element or null.
        let raw = unsafe { get(env.ptr.as_ptr(), array.ptr.as_ptr(), index) };
        match env.owned_ref(raw, delete, "String[] element") {
            Ok(value) => {
                let (text, units) = copy_string_bounded(value, remaining)?;
                remaining -= units;
                out.push(Some(text));
            }
            Err(Error::NullResult(_)) => out.push(None),
            Err(error) => return Err(error),
        }
    }
    Ok(out)
}
