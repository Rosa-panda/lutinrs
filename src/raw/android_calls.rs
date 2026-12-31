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
    copy_string_under_budget_with_scratch(value, max_units, None)
}

pub(super) fn copy_string_under_budget_with_scratch(
    value: OwnedRef<'_, '_>, max_units: usize, scratch: Option<&mut Vec<u16>>,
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
    let read = |units: &mut [u16]| {
        // SAFETY: String is immutable; the length returned by the JVM
        // exactly matches this initialized temporary UTF-16 region.
        unsafe {
            copy(env.ptr.as_ptr(), value.ptr.as_ptr(), 0, len, units.as_mut_ptr());
        }
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        decode_java_utf16(units).map(|text| BoundedJavaString::Copied(text, size))
    };
    match scratch {
        Some(scratch) => with_array_string_scratch(size, scratch, read),
        None => with_string_scratch(size, read),
    }
}

const ASCII_FAST_MIN_UNITS: usize = 32;
const ASCII_BLOCK_UNITS: usize = 64;

#[inline]
fn ascii_unit_block(units: &[u16]) -> bool {
    units.iter().copied().fold(0_u16, |bits, unit| bits | unit) <= 0x7f
}

fn ascii_units(units: &[u16]) -> bool {
    // Fixed-size OR reductions permit bulk checks; checking from both
    // ends stops quickly for non-ASCII at either edge instead of always
    // scanning an entire mostly-ASCII string before falling back.
    let (blocks, tail) = units.as_chunks::<ASCII_BLOCK_UNITS>();
    if !ascii_unit_block(tail) { return false; }
    let mut blocks = blocks.iter();
    while let Some(front) = blocks.next() {
        if !ascii_unit_block(front) { return false; }
        if let Some(back) = blocks.next_back() {
            if !ascii_unit_block(back) { return false; }
        }
    }
    true
}

fn decode_java_utf16(units: &[u16]) -> Result<String, Error> {
    // For medium and long ASCII input, narrow in bulk. The OR reduction proves each
    // code unit fits a single ASCII byte. Sample the ends and interior
    // first to retain the ordinary decoder on common mixed text.
    let len = units.len();
    if len >= ASCII_FAST_MIN_UNITS
        && units[0] <= 0x7f
        && units[len / 4] <= 0x7f
        && units[len / 2] <= 0x7f
        && units[len - 1 - len / 4] <= 0x7f
        && units[len - 1] <= 0x7f
        && ascii_units(units)
    {
        let bytes: Vec<u8> = units.iter().map(|&unit| unit as u8).collect();
        return String::from_utf8(bytes).map_err(|_| Error::InvalidUtf16);
    }
    // Fixed-width BMP text is common for CJK. Never admit a surrogate;
    // malformed/mixed input still goes to the strict standard decoder.
    if len >= 128 && bmp3_unit(units[0]) && bmp3_unit(units[len / 4])
        && bmp3_unit(units[len / 2]) && bmp3_unit(units[len - 1 - len / 4])
        && bmp3_unit(units[len - 1]) && bmp3_units(units)
    {
        if let Some(size) = len.checked_mul(3).filter(|&size| size <= isize::MAX as usize) {
            let mut bytes = vec![0; size];
            for (&unit, slot) in units.iter().zip(bytes.as_chunks_mut::<3>().0) {
                *slot = [
                    (0xe0 | (unit >> 12)) as u8,
                    (0x80 | ((unit >> 6) & 0x3f)) as u8,
                    (0x80 | (unit & 0x3f)) as u8,
                ];
            }
            debug_assert!(std::str::from_utf8(&bytes).is_ok());
            // SAFETY: bmp3_units rejects every value outside the
            // three-byte BMP range and every surrogate. Each input
            // unit was written as its exact three-byte UTF-8 sequence,
            // with no extra bytes, so this Vec is well-formed UTF-8.
            return Ok(unsafe { String::from_utf8_unchecked(bytes) });
        }
    }
    // Preserve the platform's exact UTF-16 decoding and invalid-surrogate
    // rejection for all other strings, never replace malformed units.
    String::from_utf16(units).map_err(|_| Error::InvalidUtf16)
}


#[inline]
fn bmp3_unit(unit: u16) -> bool {
    (unit >= 0x800) & ((unit & 0xf800) != 0xd800)
}

fn bmp3_units(units: &[u16]) -> bool {
    let (blocks, tail) = units.as_chunks::<64>();
    blocks.iter().all(|block| block.iter().fold(true, |valid, &unit| valid & bmp3_unit(unit)))
        && tail.iter().copied().all(bmp3_unit)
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

// Reuse moderate temporary regions only within one bounded String[] or cursor batch.
// Very short strings already use the stack; very long strings keep the
// original exact allocation so one huge entry cannot retain a huge scratch
// buffer for the rest of the batch. Every offered unit starts initialized.
const ARRAY_SCRATCH_MAX_UNITS: usize = 4096;
fn with_array_string_scratch<T>(
    size: usize, scratch: &mut Vec<u16>, copy: impl FnOnce(&mut [u16]) -> Result<T, Error>,
) -> Result<T, Error> {
    if !(SHORT_STRING_UNITS + 1..=ARRAY_SCRATCH_MAX_UNITS).contains(&size) {
        return with_string_scratch(size, copy);
    }
    scratch.clear();
    scratch.try_reserve_exact(size).map_err(|_| Error::ArrayAllocationFailed)?;
    scratch.resize(size, 0_u16);
    copy(scratch)
}

#[cfg(test)]
#[test]
fn array_string_scratch_reuses_only_moderate_initialized_regions() {
    let mut scratch = Vec::new();
    for len in [128, 129, 256, 256, 129, 4096, 4097, 128, 1024, 4096, 8192] {
        let previous_capacity = scratch.capacity();
        let previous_pointer = scratch.as_ptr();
        let text = with_array_string_scratch(len, &mut scratch, |units| {
            assert_eq!(units.len(), len);
            assert!(units.iter().all(|&unit| unit == 0));
            units.fill(0x4e2d);
            units[len - 2] = 0xd83d;
            units[len - 1] = 0xde80;
            decode_java_utf16(units)
        }).unwrap();
        assert_eq!(text.encode_utf16().count(), len);
        assert!(text.ends_with('🚀'));
        if (SHORT_STRING_UNITS + 1..=ARRAY_SCRATCH_MAX_UNITS).contains(&len) {
            assert!(scratch.capacity() >= len);
            if previous_capacity >= len {
                assert_eq!(scratch.as_ptr(), previous_pointer);
                assert_eq!(scratch.capacity(), previous_capacity);
            }
        } else {
            assert_eq!(scratch.capacity(), previous_capacity);
            assert_eq!(scratch.as_ptr(), previous_pointer);
        }
    }
    // A failed JNI read cannot leak partially written scratch into the
    // next initialized read, and strict UTF-16 decoding still rejects it.
    let failed = with_array_string_scratch(129, &mut scratch, |units| {
        units[0] = 0xd800;
        decode_java_utf16(units)
    });
    assert!(matches!(failed, Err(Error::InvalidUtf16)));
    with_array_string_scratch(129, &mut scratch, |units| {
        assert!(units.iter().all(|&unit| unit == 0));
        Ok(())
    }).unwrap();
}

#[cfg(test)]
#[test]
fn cursor_string_scratch_keeps_budget_and_strict_errors_in_jni_order() {
    use super::super::{NativeInterface, RawEnv};
    use core::sync::atomic::{AtomicUsize, Ordering};
    static REGIONS: AtomicUsize = AtomicUsize::new(0);
    unsafe extern "system" fn no_exception(_: *mut RawEnv) -> u8 { 0 }
    unsafe extern "system" fn length(_: *mut RawEnv, value: *mut c_void) -> i32 {
        unsafe { (&*value.cast::<Vec<u16>>()).len() as i32 }
    }
    unsafe extern "system" fn region(_: *mut RawEnv, value: *mut c_void, start: i32, len: i32, output: *mut u16) {
        REGIONS.fetch_add(1, Ordering::Relaxed);
        let units = unsafe { &*value.cast::<Vec<u16>>() };
        unsafe { core::ptr::copy_nonoverlapping(units.as_ptr().add(start as usize), output, len as usize) };
    }
    unsafe extern "system" fn release(_: *mut RawEnv, _: *mut c_void) {}
    // All slots are nullable or raw C pointers, and the fixture owns the
    // in-memory UTF-16 vectors. No Android provider or JNI VM is opened.
    let mut table: NativeInterface = unsafe { core::mem::zeroed() };
    table.get_string_length = Some(length);
    table.get_string_region = Some(region);
    table.exception_check = Some(no_exception);
    table.delete_local_ref = Some(release);
    let mut raw: RawEnv = &table;
    let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(raw).cast()) }.unwrap();
    let mut scratch = Vec::new();
    let mut values = [vec![0x4e2d; 512], vec![b'x' as u16; 129], vec![b'y' as u16; 128],
        vec![0x4e2d; 4097], vec![0xd800; 129], vec![b'z' as u16; 256]];
    for (i, units) in values.iter_mut().enumerate() {
        let ptr = NonNull::from(&mut *units).cast();
        let owned = || OwnedRef { env: &env, ptr, delete: release };
        let capacity = scratch.capacity();
        let previous = scratch.as_ptr();
        let before = REGIONS.load(Ordering::Relaxed);
        assert!(matches!(copy_string_under_budget_with_scratch(owned(), units.len() - 1, Some(&mut scratch)),
            Ok(BoundedJavaString::OverBudget(n)) if n == units.len()));
        assert_eq!(REGIONS.load(Ordering::Relaxed), before);
        let actual = copy_string_under_budget_with_scratch(owned(), units.len(), Some(&mut scratch));
        match String::from_utf16(units) {
            Ok(text) => assert!(matches!(actual, Ok(BoundedJavaString::Copied(value, n)) if value == text && n == units.len())),
            Err(_) => assert!(matches!(actual, Err(Error::InvalidUtf16))),
        }
        assert_eq!(REGIONS.load(Ordering::Relaxed), before + 1);
        if i != 0 {
            // Larger than our reuse bound and stack-sized values must not
            // retain extra memory; the later valid read reuses the same Vec.
            assert_eq!(scratch.capacity(), capacity);
            assert_eq!(scratch.as_ptr(), previous);
        }
    }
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
    // SAFETY: same live String[] contract as this wrapper.
    unsafe { copy_string_array_map(array, max_elements, max_utf16_units, Some) }
}

/// Decode into the caller's final Rust element type. Mapping may omit null
/// entries, but all remaining elements and their UTF-16 budgets are still
/// validated in their original order before returning.
/// # Safety
/// array must be a live Java String[] in its Env.
pub(super) unsafe fn copy_string_array_map<T>(
    array: OwnedRef<'_, '_>,
    max_elements: usize,
    max_utf16_units: usize,
    mut map: impl FnMut(Option<String>) -> Option<T>,
) -> Result<Vec<T>, Error> {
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
    let mut scratch = Vec::new();
    for index in 0..len {
        // SAFETY: in-bounds index, valid String[] element or null.
        let raw = unsafe { get(env.ptr.as_ptr(), array.ptr.as_ptr(), index) };
        let value = match env.owned_ref(raw, delete, "String[] element") {
            Ok(value) => {
                let (text, units) = match copy_string_under_budget_with_scratch(
                    value, remaining, Some(&mut scratch),
                )? {
                    BoundedJavaString::Copied(text, units) => (text, units),
                    BoundedJavaString::OverBudget(_) => return Err(Error::StringTooLong),
                };
                remaining -= units;
                Some(text)
            }
            Err(Error::NullResult(_)) => None,
            Err(error) => return Err(error),
        };
        if let Some(value) = map(value) {
            out.push(value);
        }
    }
    Ok(out)
}

#[cfg(test)]
#[test]
fn ascii_decode_preserves_every_utf16_unit_and_malformed_surrogates() {
    fn check(units:&[u16]) {
        let expected=String::from_utf16(units);
        let actual=decode_java_utf16(units);
        match expected {
            Ok(text)=>assert_eq!(actual.unwrap(),text),
            Err(_)=>assert!(matches!(actual,Err(Error::InvalidUtf16))),
        }
    }
    for len in [0,1,31,32,33,63,64,65,127,128,129,1024,65536] {
        let units:Vec<_>=(0..len).map(|i| (i%128) as u16).collect();
        check(&units);
    }
    // Every position at the new medium-length boundary must either be
    // proven ASCII or fall back to the strict UTF-16 decoder.
    for len in [31, 32, 33, 63, 64, 65, 127] {
        let mut units = vec![b'x' as u16; len];
        for index in 0..len {
            for unit in [0x80, 0x1234, 0xd800, 0xdc00, 0xffff] {
                units[index] = unit;
                check(&units);
            }
            units[index] = b'x' as u16;
        }
        for index in 0..len - 1 {
            units[index] = 0xd83d;
            units[index + 1] = 0xde80;
            check(&units);
            units[index] = b'x' as u16;
            units[index + 1] = b'x' as u16;
        }
    }
    let mut units=vec![b'x' as u16;130];
    for index in [0,65,129] {
        for unit in 0..=u16::MAX {
            units[index]=unit;
            check(&units);
        }
        units[index]=b'x' as u16;
    }
    for index in [1,31,63,64,66,96,127,128] {
        for unit in [0x80,0x1234,0xd800,0xdc00,0xffff] {
            units[index]=unit;
            check(&units);
        }
        units[index]=b'x' as u16;
    }
    for index in [0,64,128] {
        units[index]=0xd83d;units[index+1]=0xde00;
        check(&units);
        units[index]=b'x' as u16;units[index+1]=b'x' as u16;
    }
    let mut seed=1_u32;
    for _ in 0..4096 {
        for unit in &mut units {
            seed=seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *unit=(seed>>16) as u16;
        }
        check(&units);
    }
}

#[cfg(test)]
#[test]
fn three_byte_java_decode_matches_std_and_rejects_every_surrogate_position() {
    let all: Vec<u16> = (0x800..=u16::MAX).filter(|&unit| (unit & 0xf800) != 0xd800).collect();
    for chunk in all.chunks(511) {
        assert!(bmp3_units(chunk));
        assert_eq!(decode_java_utf16(chunk).unwrap(), String::from_utf16(chunk).unwrap());
    }
    for unit in 0..=u16::MAX {
        assert_eq!(bmp3_unit(unit), unit >= 0x800 && !(0xd800..=0xdfff).contains(&unit));
    }
    // Invalid surrogates and other scalar widths at every alignment
    // must never enter unchecked UTF-8 construction.
    for len in [127usize,128,129,191,192,193,255,256,257] {
        let mut units=vec![0x4e2d;len];
        for index in 0..len {
            for replacement in [0,0x7f,0x80,0x7ff,0xd800,0xdbff,0xdc00,0xdfff,0xe000,0xffff] {
                units[index]=replacement;
                assert_eq!(decode_java_utf16(&units).ok(),String::from_utf16(&units).ok());
                units[index]=0x4e2d;
            }
        }
    }
    for index in 0..=256 {
        let mut units = vec![0x4e2d;256];
        units.splice(index..index,[0xd83d,0xde00]);
        assert_eq!(decode_java_utf16(&units).unwrap(),String::from_utf16(&units).unwrap());
    }
}
