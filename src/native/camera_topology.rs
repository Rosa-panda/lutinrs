//! Bounded owned result of the public Android logical multi-camera query.
use core::ffi::{c_char, CStr};
use std::ffi::CString;

const MAX_MEMBERS: usize = 64;
const MAX_ID_BYTES: usize = 256;

/// Static membership of one app-visible Android camera.
#[derive(Debug, PartialEq, Eq)]
pub enum CameraLogicalTopology {
    /// The public NDK symbol is not available on this device.
    Unsupported,
    /// Android did not report logical multi-camera membership.
    NotLogical,
    /// Reported static membership. These IDs do not indicate that a
    /// physical camera can be opened independently or used simultaneously.
    Logical(PhysicalCameraIds),
}

/// Owned opaque camera IDs; does not borrow the platform metadata.
#[derive(PartialEq, Eq)]
pub struct PhysicalCameraIds(Vec<CString>);

impl core::fmt::Debug for PhysicalCameraIds {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PhysicalCameraIds").field("count", &self.len()).finish()
    }
}

impl PhysicalCameraIds {
    pub fn len(&self) -> usize { self.0.len() }

    pub fn is_empty(&self) -> bool { self.0.is_empty() }

    pub fn get(&self, index: usize) -> Option<&CStr> {
        self.0.get(index).map(CString::as_c_str)
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &CStr> + '_ {
        self.0.iter().map(CString::as_c_str)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidLogicalCameraMembers;

/// # Safety
/// When count is valid the native pointer table must be readable, and each
/// nonnull string must be NUL-terminated and live for this copy.
pub(super) unsafe fn copy_physical_ids(
    ids: *const *const c_char,
    count: usize,
) -> Result<PhysicalCameraIds, InvalidLogicalCameraMembers> {
    if !(2..=MAX_MEMBERS).contains(&count) || ids.is_null() || !ids.is_aligned() {
        return Err(InvalidLogicalCameraMembers);
    }
    let mut output = Vec::new();
    output.try_reserve_exact(count).map_err(|_| InvalidLogicalCameraMembers)?;
    // SAFETY: storage is from a successful, live NDK query; count is capped.
    for &id in unsafe { core::slice::from_raw_parts(ids, count) } {
        if id.is_null() {
            return Err(InvalidLogicalCameraMembers);
        }
        // Read one byte at a time until the documented terminator. Never
        // create a MAX_ID_BYTES-long slice for a shorter allocation.
        let mut len = 0;
        while len <= MAX_ID_BYTES && unsafe { id.add(len).read() } != 0 {
            len += 1;
        }
        if len == 0 || len > MAX_ID_BYTES {
            return Err(InvalidLogicalCameraMembers);
        }
        let bytes = unsafe { core::slice::from_raw_parts(id.cast::<u8>(), len + 1) };
        let candidate = CStr::from_bytes_with_nul(bytes).map_err(|_| InvalidLogicalCameraMembers)?;
        if output.iter().any(|other: &CString| other.as_c_str() == candidate) {
            return Err(InvalidLogicalCameraMembers);
        }
        output.push(candidate.to_owned());
    }
    Ok(PhysicalCameraIds(output))
}

#[cfg(test)]
#[test]
fn logical_topology_owns_opaque_ids_and_rejects_ambiguous_results() {
    let result = {
        let first = CString::new(vec![b'0', b'a']).unwrap();
        let second = CString::new(vec![0xff, b'1']).unwrap();
        let table = [first.as_ptr(), second.as_ptr()];
        unsafe { copy_physical_ids(table.as_ptr(), table.len()) }.unwrap()
    };
    assert_eq!(result.get(0).unwrap().to_bytes(), b"0a");
    assert_eq!(result.get(1).unwrap().to_bytes(), &[0xff, b'1']);
    assert_eq!(result.get(2), None);
    assert_eq!(result.iter().len(), 2);
    assert!(unsafe { copy_physical_ids(core::ptr::null(), 2) }.is_err());
    assert!(unsafe { copy_physical_ids(core::ptr::null(), MAX_MEMBERS + 1) }.is_err());
    let long = CString::new(vec![b'x'; MAX_ID_BYTES + 1]).unwrap();
    for table in [
        [c"dup".as_ptr(), c"dup".as_ptr()],
        [c"".as_ptr(), c"valid".as_ptr()],
        [core::ptr::null(), c"valid".as_ptr()],
        [long.as_ptr(), c"valid".as_ptr()],
    ] {
        assert!(unsafe { copy_physical_ids(table.as_ptr(), table.len()) }.is_err());
    }
}
