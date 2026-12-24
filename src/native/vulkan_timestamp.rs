//! One app-private Vulkan timestamp query. No clock correlation or calibration.
use super::{check, null_non_dispatch, Handle, NonDispatch, VulkanError};
use core::{ffi::c_void, mem::size_of, ptr};

const QUERY_POOL_CREATE_INFO: u32 = 11;
const QUERY_TIMESTAMP: u32 = 2;
const BOTTOM_OF_PIPE: u32 = 0x2000;
const RESULT_64_BIT: u32 = 1;
const NOT_READY: i32 = 1;

#[repr(C)]
struct QueryPoolCreate {
    stype: u32,
    next: *const c_void,
    flags: u32,
    kind: u32,
    count: u32,
    statistics: u32,
}

#[link(name = "vulkan")]
unsafe extern "C" {
    fn vkCreateQueryPool(
        device: Handle, info: *const QueryPoolCreate, allocator: *const c_void,
        out: *mut NonDispatch,
    ) -> i32;
    fn vkDestroyQueryPool(device: Handle, pool: NonDispatch, allocator: *const c_void);
    fn vkCmdResetQueryPool(command: Handle, pool: NonDispatch, first: u32, count: u32);
    fn vkCmdWriteTimestamp(command: Handle, stage: u32, pool: NonDispatch, index: u32);
    fn vkGetQueryPoolResults(
        device: Handle, pool: NonDispatch, first: u32, count: u32, data_len: usize,
        output: *mut c_void, stride: u64, flags: u32,
    ) -> i32;
}

/// A single device-relative timestamp. It is not convertible to wall time
/// and cannot be used for cross-submission timing or GPU benchmarks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VulkanTimestampSample {
    pub ticks: u64,
    pub valid_bits: u32,
}

pub(super) struct TimestampPool {
    device: Handle,
    pool: NonDispatch,
}

impl TimestampPool {
    pub(super) fn new(device: Handle) -> Result<Self, VulkanError> {
        let info = QueryPoolCreate {
            stype: QUERY_POOL_CREATE_INFO, next: ptr::null(), flags: 0,
            kind: QUERY_TIMESTAMP, count: 1, statistics: 0,
        };
        let mut pool = null_non_dispatch();
        // SAFETY: live private device and exact initialized NDK structure.
        check("vkCreateQueryPool", unsafe {
            vkCreateQueryPool(device, &info, ptr::null(), &mut pool)
        })?;
        if pool == null_non_dispatch() {
            return Err(VulkanError::NullResult);
        }
        Ok(Self { device, pool })
    }

    pub(super) fn record(&self, command: Handle) {
        // SAFETY: this device owns both the one-slot pool and the recording
        // command buffer; the caller gates on queue timestamp capability.
        unsafe {
            vkCmdResetQueryPool(command, self.pool, 0, 1);
            vkCmdWriteTimestamp(command, BOTTOM_OF_PIPE, self.pool, 0);
        }
    }

    // The parent only requests this once its specific submit fence completes.
    pub(super) fn read(&self) -> Result<Option<u64>, VulkanError> {
        let mut ticks = 0_u64;
        // SAFETY: exact single-query layout, aligned initialized output,
        // byte stride equal to u64 size. No WAIT_BIT or partial result.
        let status = unsafe {
            vkGetQueryPoolResults(self.device, self.pool, 0, 1, size_of::<u64>(),
                ptr::from_mut(&mut ticks).cast(), 8, RESULT_64_BIT)
        };
        if status == NOT_READY {
            return Ok(None);
        }
        check("vkGetQueryPoolResults", status)?;
        Ok(Some(ticks))
    }
}

impl Drop for TimestampPool {
    fn drop(&mut self) {
        // SAFETY: the enclosing queue settles the command owner or retains
        // this pool and parents when GPU completion is uncertain.
        unsafe { vkDestroyQueryPool(self.device, self.pool, ptr::null()) };
    }
}
