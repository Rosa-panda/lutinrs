//! Runtime virtual-memory page geometry for Android mappings.
use core::ffi::c_int;
use std::io;

unsafe extern "C" {
    fn getpagesize() -> c_int;
}

/// Page geometry reported by the running process's libc.
///
/// Not an APK or ELF alignment check, nor a claim about a host or physical
/// processor: an Android guest can emulate a different page size.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativePageSize(usize);

impl NativePageSize {
    /// Read the page size of this process, without assuming a 4 KiB system.
    pub fn current() -> io::Result<Self> {
        // SAFETY: getpagesize has no arguments and returns an integer by value.
        let bytes = usize::try_from(unsafe { getpagesize() })
            .ok()
            .filter(|bytes| bytes.is_power_of_two())
            .ok_or_else(|| io::Error::other("invalid native page size"))?;
        Ok(Self(bytes))
    }

    pub const fn bytes(self) -> usize {
        self.0
    }

    /// Position of an address or file offset within its containing page.
    pub const fn offset_in_page(self, offset: usize) -> usize {
        offset & (self.0 - 1)
    }

    /// Round a byte count upward to a whole page, or return None on overflow.
    pub const fn checked_round_up(self, bytes: usize) -> Option<usize> {
        let mask = self.0 - 1;
        match bytes.checked_add(mask) {
            Some(rounded) => Some(rounded & !mask),
            None => None,
        }
    }
}

#[cfg(test)]
#[test]
fn page_geometry_covers_aligned_unaligned_and_overflow_inputs() {
    assert!(NativePageSize::current().unwrap().bytes().is_power_of_two());
    for raw in [4096, 16384, 65536] {
        let page = NativePageSize(raw);
        assert_eq!(page.offset_in_page(raw * 2 - 1), raw - 1);
        assert_eq!(page.offset_in_page(raw * 2), 0);
        assert_eq!(page.checked_round_up(0), Some(0));
        assert_eq!(page.checked_round_up(raw), Some(raw));
        assert_eq!(page.checked_round_up(raw + 1), Some(raw * 2));
        let last = usize::MAX & !(raw - 1);
        assert_eq!(page.checked_round_up(last), Some(last));
        assert_eq!(page.checked_round_up(last + 1), None);
    }
}
