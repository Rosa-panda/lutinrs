//! Android Bionic's process allocator accounting, separate from RSS/PSS.

#[repr(C)]
#[derive(Default)]
struct BionicMallInfo {
    arena: usize,
    ordblks: usize,
    smblks: usize,
    hblks: usize,
    hblkhd: usize,
    usmblks: usize,
    fsmblks: usize,
    uordblks: usize,
    fordblks: usize,
    keepcost: usize,
}
const _: () = {
    assert!(usize::BITS <= u64::BITS);
    assert!(core::mem::size_of::<BionicMallInfo>() == 10 * core::mem::size_of::<usize>());
    assert!(core::mem::offset_of!(BionicMallInfo, usmblks) == 5 * core::mem::size_of::<usize>());
    assert!(core::mem::offset_of!(BionicMallInfo, uordblks) == 7 * core::mem::size_of::<usize>());
    assert!(core::mem::offset_of!(BionicMallInfo, fordblks) == 8 * core::mem::size_of::<usize>());
};

#[cfg(target_os = "android")]
#[link(name = "c")]
unsafe extern "C" {
    fn mallinfo() -> BionicMallInfo;
}

/// Native allocator-level counts corresponding to Android's public
/// Debug.getNativeHeap* methods. Counts depend on Bionic's allocator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeHeapSnapshot {
    pub reported_size_bytes: u64,
    pub allocated_bytes: u64,
    pub free_bytes: u64,
}

impl NativeHeapSnapshot {
    /// Sample the app process's Bionic accounting in a single call.
    /// These fields are not RSS/PSS, the managed heap, or proof of a leak.
    /// The allocator can synchronize; avoid real-time callback threads.
    #[cfg(target_os = "android")]
    pub fn snapshot() -> Self {
        // SAFETY: Android's C mallinfo has ten size_t words on all NDK ABIs,
        // unlike the old glibc mallinfo ABI. No input or raw handle crosses.
        Self::from_bionic(unsafe { mallinfo() })
    }

    fn from_bionic(raw: BionicMallInfo) -> Self {
        Self {
            reported_size_bytes: raw.usmblks as u64,
            allocated_bytes: raw.uordblks as u64,
            free_bytes: raw.fordblks as u64,
        }
    }
}

#[cfg(test)]
#[test]
fn native_heap_uses_bionic_fields_without_inferred_totals() {
    let sample = NativeHeapSnapshot::from_bionic(BionicMallInfo {
        arena: 17, hblkhd: 18, usmblks: 91, uordblks: 73, fordblks: 21,
        ..BionicMallInfo::default()
    });
    assert_eq!(sample, NativeHeapSnapshot {
        reported_size_bytes: 91, allocated_bytes: 73, free_bytes: 21,
    });
}
