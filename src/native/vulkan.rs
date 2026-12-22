//! Direct Vulkan 1.0 app-owned instance, graphics queue and synchronization
//! foundation. No display capture, foreign handles, shaders, or device control.
use core::{
    ffi::{c_char, c_void},
    marker::PhantomData,
    ptr::{self, NonNull},
};
use std::{rc::Rc, time::Duration};
type Handle = *mut c_void;
#[cfg(target_pointer_width = "64")]
type NonDispatch = *mut c_void;
#[cfg(target_pointer_width = "32")]
type NonDispatch = u64;
#[cfg(target_pointer_width = "64")]
fn null_non_dispatch() -> NonDispatch {
    ptr::null_mut()
}
#[cfg(target_pointer_width = "32")]
fn null_non_dispatch() -> NonDispatch {
    0
}

const SUCCESS: i32 = 0;
const TIMEOUT: i32 = 2;
const INCOMPLETE: i32 = 5;
const DEVICE_LOST: i32 = -4;
const INCOMPATIBLE_DRIVER: i32 = -9;
const GRAPHICS: u32 = 1;
const VK_API_1_0: u32 = 1 << 22;
const VK_API_1_1: u32 = (1 << 22) | (1 << 12);

#[repr(C)]
struct ApplicationInfo {
    stype: u32,
    next: *const c_void,
    app_name: *const c_char,
    app_version: u32,
    engine_name: *const c_char,
    engine_version: u32,
    api_version: u32,
}
#[repr(C)]
struct InstanceCreate {
    stype: u32,
    next: *const c_void,
    flags: u32,
    app_info: *const ApplicationInfo,
    layers: u32,
    layer_names: *const *const c_char,
    extensions: u32,
    extension_names: *const *const c_char,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Extent {
    width: u32,
    height: u32,
    depth: u32,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct QueueFamily {
    flags: u32,
    count: u32,
    timestamp_bits: u32,
    transfer_granularity: Extent,
}
#[repr(C)]
struct DeviceQueueCreate {
    stype: u32,
    next: *const c_void,
    flags: u32,
    family: u32,
    count: u32,
    priorities: *const f32,
}
#[repr(C)]
struct DeviceCreate {
    stype: u32,
    next: *const c_void,
    flags: u32,
    queue_count: u32,
    queues: *const DeviceQueueCreate,
    layers: u32,
    layer_names: *const *const c_char,
    extensions: u32,
    extension_names: *const *const c_char,
    enabled_features: *const c_void,
}
#[repr(C)]
struct CommandPoolCreate {
    stype: u32,
    next: *const c_void,
    flags: u32,
    family: u32,
}
#[repr(C)]
struct CommandBufferAllocate {
    stype: u32,
    next: *const c_void,
    pool: NonDispatch,
    level: u32,
    count: u32,
}
#[repr(C)]
struct CommandBufferBegin {
    stype: u32,
    next: *const c_void,
    flags: u32,
    inheritance: *const c_void,
}
#[repr(C)]
struct FenceCreate {
    stype: u32,
    next: *const c_void,
    flags: u32,
}
#[repr(C)]
struct SubmitInfo {
    stype: u32,
    next: *const c_void,
    wait_count: u32,
    wait_semaphores: *const NonDispatch,
    wait_stages: *const u32,
    command_count: u32,
    commands: *const Handle,
    signal_count: u32,
    signal_semaphores: *const NonDispatch,
}
// All called functions have only scalar integral or pointer parameters; in
// particular no by-value floating argument uses ARM32 Vulkan's hardfloat PCS.
#[link(name = "vulkan")]
unsafe extern "C" {
    fn vkCreateInstance(
        info: *const InstanceCreate,
        allocator: *const c_void,
        instance: *mut Handle,
    ) -> i32;
    fn vkDestroyInstance(instance: Handle, allocator: *const c_void);
    fn vkEnumeratePhysicalDevices(instance: Handle, count: *mut u32, devices: *mut Handle) -> i32;
    fn vkGetPhysicalDeviceQueueFamilyProperties(
        device: Handle,
        count: *mut u32,
        properties: *mut QueueFamily,
    );
    fn vkCreateDevice(
        physical: Handle,
        info: *const DeviceCreate,
        allocator: *const c_void,
        device: *mut Handle,
    ) -> i32;
    fn vkDestroyDevice(device: Handle, allocator: *const c_void);
    fn vkGetDeviceQueue(device: Handle, family: u32, index: u32, queue: *mut Handle);
    fn vkCreateCommandPool(
        device: Handle,
        info: *const CommandPoolCreate,
        allocator: *const c_void,
        pool: *mut NonDispatch,
    ) -> i32;
    fn vkDestroyCommandPool(device: Handle, pool: NonDispatch, allocator: *const c_void);
    fn vkResetCommandPool(device: Handle, pool: NonDispatch, flags: u32) -> i32;
    fn vkAllocateCommandBuffers(
        device: Handle,
        info: *const CommandBufferAllocate,
        commands: *mut Handle,
    ) -> i32;
    fn vkBeginCommandBuffer(command: Handle, info: *const CommandBufferBegin) -> i32;
    fn vkEndCommandBuffer(command: Handle) -> i32;
    fn vkCreateFence(
        device: Handle,
        info: *const FenceCreate,
        allocator: *const c_void,
        fence: *mut NonDispatch,
    ) -> i32;
    fn vkDestroyFence(device: Handle, fence: NonDispatch, allocator: *const c_void);
    fn vkResetFences(device: Handle, count: u32, fences: *const NonDispatch) -> i32;
    fn vkQueueSubmit(
        queue: Handle,
        count: u32,
        submit: *const SubmitInfo,
        fence: NonDispatch,
    ) -> i32;
    fn vkWaitForFences(
        device: Handle,
        count: u32,
        fences: *const NonDispatch,
        all: u32,
        timeout: u64,
    ) -> i32;
    fn vkDeviceWaitIdle(device: Handle) -> i32;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VulkanError {
    Unavailable,
    ResourceLimit,
    HardwareImageOutstanding,
    ReadbackNotPrepared,
    Pending,
    Poisoned,
    InvalidTimeout,
    NullResult,
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for VulkanError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for VulkanError {}
fn check(operation: &'static str, result: i32) -> Result<(), VulkanError> {
    if result == SUCCESS {
        Ok(())
    } else {
        Err(VulkanError::Native {
            operation,
            code: result,
        })
    }
}
struct InstanceInner {
    raw: NonNull<c_void>,
    api_version: u32,
    _thread: PhantomData<Rc<()>>,
}
impl Drop for InstanceInner {
    fn drop(&mut self) {
        unsafe {
            vkDestroyInstance(self.raw.as_ptr(), ptr::null());
        }
    }
}
/// Private Vulkan instance with bounded device enumeration. No hardware IDs,
/// driver names, external-memory import, surfaces or swapchains are exposed.
pub struct NativeVulkanInstance(Rc<InstanceInner>);
impl NativeVulkanInstance {
    pub fn new() -> Result<Self, VulkanError> {
        Self::new_api(VK_API_1_0)
    }
    fn new_api(api_version: u32) -> Result<Self, VulkanError> {
        let app = ApplicationInfo {
            stype: 0,
            next: ptr::null(),
            app_name: c"LutinRS".as_ptr(),
            app_version: 0,
            engine_name: c"LutinRS".as_ptr(),
            engine_version: 0,
            api_version,
        };
        let info = InstanceCreate {
            stype: 1,
            next: ptr::null(),
            flags: 0,
            app_info: &app,
            layers: 0,
            layer_names: ptr::null(),
            extensions: 0,
            extension_names: ptr::null(),
        };
        let mut raw = ptr::null_mut();
        let status = unsafe { vkCreateInstance(&info, ptr::null(), &mut raw) };
        if status == INCOMPATIBLE_DRIVER {
            return Err(VulkanError::Unavailable);
        }
        check("vkCreateInstance", status)?;
        Ok(Self(Rc::new(InstanceInner {
            raw: NonNull::new(raw).ok_or(VulkanError::NullResult)?,
            api_version,
            _thread: PhantomData,
        })))
    }
    fn physical_devices(&self) -> Result<Vec<Handle>, VulkanError> {
        // Device count may change between enumeration calls. Retry a bounded
        // number, and never allocate according to an unchecked native count.
        for _ in 0..2 {
            let mut count = 0;
            check("vkEnumeratePhysicalDevices count", unsafe {
                vkEnumeratePhysicalDevices(self.0.raw.as_ptr(), &mut count, ptr::null_mut())
            })?;
            if count == 0 {
                return Err(VulkanError::Unavailable);
            }
            if count > 16 {
                return Err(VulkanError::ResourceLimit);
            }
            let mut devices = vec![ptr::null_mut(); count as usize];
            let status = unsafe {
                vkEnumeratePhysicalDevices(self.0.raw.as_ptr(), &mut count, devices.as_mut_ptr())
            };
            if status == INCOMPLETE {
                continue;
            }
            check("vkEnumeratePhysicalDevices handles", status)?;
            if count as usize > devices.len() {
                return Err(VulkanError::ResourceLimit);
            }
            devices.truncate(count as usize);
            devices.retain(|device| !device.is_null());
            return if devices.is_empty() {
                Err(VulkanError::Unavailable)
            } else {
                Ok(devices)
            };
        }
        Err(VulkanError::ResourceLimit)
    }
    pub fn graphics_queue(&self) -> Result<NativeVulkanQueue, VulkanError> {
        for physical in self.physical_devices()? {
            if let Some(family) = graphics_family(physical)? {
                return NativeVulkanQueue::create(self.0.clone(), physical, family);
            }
        }
        Err(VulkanError::Unavailable)
    }
}
fn graphics_family(physical: Handle) -> Result<Option<u32>, VulkanError> {
    let mut count = 0;
    unsafe {
        vkGetPhysicalDeviceQueueFamilyProperties(physical, &mut count, ptr::null_mut());
    }
    if count == 0 {
        return Ok(None);
    }
    if count > 128 {
        return Err(VulkanError::ResourceLimit);
    }
    let mut families = vec![QueueFamily::default(); count as usize];
    unsafe {
        vkGetPhysicalDeviceQueueFamilyProperties(physical, &mut count, families.as_mut_ptr());
    }
    if count as usize > families.len() {
        return Err(VulkanError::ResourceLimit);
    }
    Ok(families[..count as usize]
        .iter()
        .position(|f| f.count > 0 && f.flags & GRAPHICS != 0)
        .map(|index| index as u32))
}
#[path = "vulkan_external.rs"]
mod external;
pub use external::{NativeVulkanImageDevice, VulkanHardwareImage};
#[path = "vulkan_readback.rs"]
mod readback;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VulkanFenceWait {
    Idle,
    Signaled,
    TimedOut,
}

/// A single app-owned logical GPU device/queue, reusable command pool,
/// command buffer and completion fence. No arbitrary foreign queues.
/// Explicit finite wait before drop avoids an implicit device-idle wait.
pub struct NativeVulkanQueue {
    owner: Rc<InstanceInner>,
    device: NonNull<c_void>,
    queue: Handle,
    physical: Handle,
    readback: Option<readback::Readback>,
    readback_image: Option<readback::ImageTransfer>,
    readback_result: bool,
    pool: NonDispatch,
    buffer: Handle,
    fence: NonDispatch,
    family: u32,
    pending: bool,
    poisoned: bool,
}
impl NativeVulkanQueue {
    fn create(
        owner: Rc<InstanceInner>,
        physical: Handle,
        family: u32,
    ) -> Result<Self, VulkanError> {
        let priority = 1.0f32;
        let qinfo = DeviceQueueCreate {
            stype: 2,
            next: ptr::null(),
            flags: 0,
            family,
            count: 1,
            priorities: &priority,
        };
        let info = DeviceCreate {
            stype: 3,
            next: ptr::null(),
            flags: 0,
            queue_count: 1,
            queues: &qinfo,
            layers: 0,
            layer_names: ptr::null(),
            extensions: 0,
            extension_names: ptr::null(),
            enabled_features: ptr::null(),
        };
        let mut device = ptr::null_mut();
        check("vkCreateDevice", unsafe {
            vkCreateDevice(physical, &info, ptr::null(), &mut device)
        })?;
        let mut result = Self {
            owner,
            device: NonNull::new(device).ok_or(VulkanError::NullResult)?,
            queue: ptr::null_mut(),
            physical,
            readback: None,
            readback_image: None,
            readback_result: false,
            pool: null_non_dispatch(),
            buffer: ptr::null_mut(),
            fence: null_non_dispatch(),
            family,
            pending: false,
            poisoned: false,
        };
        unsafe {
            vkGetDeviceQueue(device, family, 0, &mut result.queue);
        }
        if result.queue.is_null() {
            return Err(VulkanError::NullResult);
        }
        let pool_info = CommandPoolCreate {
            stype: 39,
            next: ptr::null(),
            flags: 1,
            family,
        };
        let mut pool = null_non_dispatch();
        check("vkCreateCommandPool", unsafe {
            vkCreateCommandPool(device, &pool_info, ptr::null(), &mut pool)
        })?;
        result.pool = pool;
        if result.pool == null_non_dispatch() {
            return Err(VulkanError::NullResult);
        }
        let alloc = CommandBufferAllocate {
            stype: 40,
            next: ptr::null(),
            pool: result.pool,
            level: 0,
            count: 1,
        };
        check("vkAllocateCommandBuffers", unsafe {
            vkAllocateCommandBuffers(device, &alloc, &mut result.buffer)
        })?;
        if result.buffer.is_null() {
            return Err(VulkanError::NullResult);
        }
        let fence_info = FenceCreate {
            stype: 8,
            next: ptr::null(),
            flags: 0,
        };
        let mut fence = null_non_dispatch();
        check("vkCreateFence", unsafe {
            vkCreateFence(device, &fence_info, ptr::null(), &mut fence)
        })?;
        result.fence = fence;
        if result.fence == null_non_dispatch() {
            return Err(VulkanError::NullResult);
        }
        Ok(result)
    }
    pub fn family_index(&self) -> u32 {
        self.family
    }
    /// Execute an empty, real command buffer on our private graphics queue.
    /// Establishes the reusable command/fence ownership seam without shaders,
    /// external memory, other queues or any externally supplied GPU command.
    pub fn submit_empty(&mut self) -> Result<(), VulkanError> {
        self.submit_private(None)
    }
    fn submit_private(&mut self, fill: Option<readback::Command>) -> Result<(), VulkanError> {
        if self.poisoned {
            return Err(VulkanError::Poisoned);
        }
        if self.pending {
            return Err(VulkanError::Pending);
        }
        if fill.is_some() && self.readback.is_none() {
            return Err(VulkanError::ReadbackNotPrepared);
        }
        self.readback_result = false;
        let device = self.device.as_ptr();
        let result = (|| {
            check("vkResetFences", unsafe {
                vkResetFences(device, 1, &self.fence)
            })?;
            check("vkResetCommandPool", unsafe {
                vkResetCommandPool(device, self.pool, 0)
            })?;
            let begin = CommandBufferBegin {
                stype: 42,
                next: ptr::null(),
                flags: 1,
                inheritance: ptr::null(),
            };
            check("vkBeginCommandBuffer", unsafe {
                vkBeginCommandBuffer(self.buffer, &begin)
            })?;
            match (&fill, &self.readback, &self.readback_image) {
                (Some(readback::Command::Fill(word)), Some(buffer), _) =>
                    readback::record_fill(buffer, self.buffer, *word),
                (Some(readback::Command::ClearImage(color)), Some(buffer), Some(image)) =>
                    image.record(self.buffer, buffer, *color),
                (None, _, _) => {},
                _ => return Err(VulkanError::ReadbackNotPrepared),
            }
            check("vkEndCommandBuffer", unsafe {
                vkEndCommandBuffer(self.buffer)
            })?;
            let submit = SubmitInfo {
                stype: 4,
                next: ptr::null(),
                wait_count: 0,
                wait_semaphores: ptr::null(),
                wait_stages: ptr::null(),
                command_count: 1,
                commands: &self.buffer,
                signal_count: 0,
                signal_semaphores: ptr::null(),
            };
            // If a driver error makes submission outcome uncertain, Drop
            // still waits for this private device before freeing resources.
            self.pending = true;
            check("vkQueueSubmit", unsafe {
                vkQueueSubmit(self.queue, 1, &submit, self.fence)
            })
        })();
        if result.is_err() {
            self.poisoned = true;
        } else {
            self.readback_result = fill.is_some();
        }
        result
    }
    /// Explicit caller-controlled timeout; the pending resource remains
    /// owned on timeout. It cannot be reset/submitted again until complete.
    pub fn wait(&mut self, timeout: Duration) -> Result<VulkanFenceWait, VulkanError> {
        if self.poisoned {
            return Err(VulkanError::Poisoned);
        }
        if !self.pending {
            return Ok(VulkanFenceWait::Idle);
        }
        let nanos = u64::try_from(timeout.as_nanos()).map_err(|_| VulkanError::InvalidTimeout)?;
        // Reserve UINT64_MAX (infinite) for the explicit final cleanup, not
        // normal wait. A caller may use Duration::ZERO to poll.
        if nanos == u64::MAX {
            return Err(VulkanError::InvalidTimeout);
        }
        let status = unsafe { vkWaitForFences(self.device.as_ptr(), 1, &self.fence, 1, nanos) };
        match status {
            SUCCESS => {
                self.pending = false;
                Ok(VulkanFenceWait::Signaled)
            }
            TIMEOUT => Ok(VulkanFenceWait::TimedOut),
            DEVICE_LOST => {
                self.pending = false;
                self.poisoned = true;
                Err(VulkanError::Native {
                    operation: "vkWaitForFences",
                    code: status,
                })
            }
            code => {
                self.poisoned = true;
                Err(VulkanError::Native {
                    operation: "vkWaitForFences",
                    code,
                })
            }
        }
    }
}
impl Drop for NativeVulkanQueue {
    fn drop(&mut self) {
        let device = self.device.as_ptr();
        if self.pending {
            let status = unsafe { vkDeviceWaitIdle(device) };
            if status != SUCCESS && status != DEVICE_LOST {
                // A driver has not established completion. Do not destroy
                // potentially in-use GPU objects or their instance parent.
                // Exceptional fail-closed leak, never a normal frame path.
                core::mem::forget(self.owner.clone());
                if let Some(buffer) = self.readback.take() {
                    core::mem::forget(buffer);
                }
                if let Some(image) = self.readback_image.take() {
                    core::mem::forget(image);
                }
                return;
            }
        }
        unsafe {
            if self.fence != null_non_dispatch() {
                vkDestroyFence(device, self.fence, ptr::null());
            }
            if self.pool != null_non_dispatch() {
                vkDestroyCommandPool(device, self.pool, ptr::null());
            }
            drop(self.readback_image.take());
            drop(self.readback.take());
            vkDestroyDevice(device, ptr::null());
        }
    }
}
