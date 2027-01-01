//! Direct Vulkan 1.0 app-owned instance, graphics queue and synchronization
//! foundation. No display capture, foreign handles, shaders, or device control.
use super::VulkanQueueFamilyProperties;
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
#[non_exhaustive]
pub enum VulkanError {
    DeviceUnsupported { requires: &'static str },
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
        match self {
            Self::DeviceUnsupported { requires } => write!(f, "This device's GPU does not support {requires}; use another format or skip this Vulkan path"),
            Self::ResourceLimit => f.write_str("The driver reported more devices, extensions or memory types than this library accepts; report this device"),
            Self::HardwareImageOutstanding => f.write_str("Drop the current imported hardware image before importing another on this device"),
            Self::ReadbackNotPrepared => f.write_str("Prepare the readback before submitting or reading it"),
            Self::Pending => f.write_str("The previous GPU submission has not finished; wait for it before submitting again"),
            Self::Poisoned => f.write_str("A previous Vulkan call failed and left this queue unusable; drop it and create a new one"),
            Self::InvalidTimeout => f.write_str("Pass a wait timeout shorter than u64::MAX nanoseconds"),
            Self::NullResult => f.write_str("The driver returned a null Vulkan handle; retry, and drop the device if it keeps happening"),
            Self::Native { operation, code } => write!(f, "{operation} failed with VkResult {code}; if it is -4 (device lost), drop the device and create a new one"),
        }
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
            return Err(VulkanError::DeviceUnsupported { requires: "a Vulkan driver" });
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
                return Err(VulkanError::DeviceUnsupported { requires: "a Vulkan physical device" });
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
                Err(VulkanError::DeviceUnsupported { requires: "a Vulkan physical device" })
            } else {
                Ok(devices)
            };
        }
        Err(VulkanError::ResourceLimit)
    }
    pub fn graphics_queue(&self) -> Result<NativeVulkanQueue, VulkanError> {
        for physical in self.physical_devices()? {
            if let Some((family, properties)) = selected_graphics_family(physical)? {
                return NativeVulkanQueue::create(self.0.clone(), physical, family, properties);
            }
        }
        Err(VulkanError::DeviceUnsupported { requires: "a Vulkan graphics queue" })
    }
}
fn graphics_family(physical: Handle) -> Result<Option<u32>, VulkanError> {
    Ok(selected_graphics_family(physical)?.map(|(index, _)| index))
}
fn selected_graphics_family(physical: Handle) -> Result<Option<(u32, VulkanQueueFamilyProperties)>, VulkanError> {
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
        .enumerate()
        .find(|(_, f)| f.count > 0 && f.flags & GRAPHICS != 0)
        .map(|(index, f)| {
            let Extent { width, height, depth } = f.transfer_granularity;
            (index as u32, VulkanQueueFamilyProperties {
                flags: f.flags,
                queues: f.count,
                timestamp_bits: f.timestamp_bits,
                granularity: [width, height, depth],
            })
        }))
}
#[path = "vulkan_external.rs"]
mod external;
pub use external::{NativeVulkanF16Transfer, NativeVulkanImageDevice, VulkanF16TransferError, VulkanHardwareImage};
#[path = "vulkan_readback.rs"]
mod readback;
#[path = "vulkan_timestamp.rs"]
mod timestamp;
pub use timestamp::VulkanTimestampSample;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VulkanFenceWait {
    Idle,
    Signaled,
    TimedOut,
}

/// Queue objects are reusable for a device created by this module. Retiring
/// them is separate from destroying the device or releasing any resource a
/// submitted command may still reference.
struct DeviceCommands {
    device: NonNull<c_void>,
    queue: Handle,
    pool: NonDispatch,
    buffer: Handle,
    fence: NonDispatch,
    pending: bool,
    poisoned: bool,
}
impl DeviceCommands {
    fn new(device: NonNull<c_void>, family: u32) -> Result<Self, VulkanError> {
        let raw = device.as_ptr();
        let mut result = Self {
            device,
            queue: ptr::null_mut(),
            pool: null_non_dispatch(),
            buffer: ptr::null_mut(),
            fence: null_non_dispatch(),
            pending: false,
            poisoned: false,
        };
        unsafe { vkGetDeviceQueue(raw, family, 0, &mut result.queue) };
        if result.queue.is_null() {
            return Err(VulkanError::NullResult);
        }
        let pool_info = CommandPoolCreate {
            stype: 39, next: ptr::null(), flags: 1, family,
        };
        let mut pool = null_non_dispatch();
        check("vkCreateCommandPool", unsafe {
            vkCreateCommandPool(raw, &pool_info, ptr::null(), &mut pool)
        })?;
        if pool == null_non_dispatch() {
            return Err(VulkanError::NullResult);
        }
        result.pool = pool;
        let allocate = CommandBufferAllocate {
            stype: 40, next: ptr::null(), pool, level: 0, count: 1,
        };
        check("vkAllocateCommandBuffers", unsafe {
            vkAllocateCommandBuffers(raw, &allocate, &mut result.buffer)
        })?;
        if result.buffer.is_null() {
            return Err(VulkanError::NullResult);
        }
        let fence_info = FenceCreate { stype: 8, next: ptr::null(), flags: 0 };
        let mut fence = null_non_dispatch();
        check("vkCreateFence", unsafe {
            vkCreateFence(raw, &fence_info, ptr::null(), &mut fence)
        })?;
        if fence == null_non_dispatch() {
            return Err(VulkanError::NullResult);
        }
        result.fence = fence;
        Ok(result)
    }

    fn ensure_idle(&self) -> Result<(), VulkanError> {
        if self.poisoned {
            Err(VulkanError::Poisoned)
        } else if self.pending {
            Err(VulkanError::Pending)
        } else {
            Ok(())
        }
    }

    /// Internal only: the enclosing resource owner keeps everything
    /// mentioned by the recorder alive until this queue is settled.
    fn submit(
        &mut self,
        record: impl FnOnce(Handle) -> Result<(), VulkanError>,
    ) -> Result<(), VulkanError> {
        self.ensure_idle()?;
        let device = self.device.as_ptr();
        let result = (|| {
            check("vkResetFences", unsafe { vkResetFences(device, 1, &self.fence) })?;
            check("vkResetCommandPool", unsafe { vkResetCommandPool(device, self.pool, 0) })?;
            let begin = CommandBufferBegin {
                stype: 42, next: ptr::null(), flags: 1, inheritance: ptr::null(),
            };
            check("vkBeginCommandBuffer", unsafe { vkBeginCommandBuffer(self.buffer, &begin) })?;
            record(self.buffer)?;
            check("vkEndCommandBuffer", unsafe { vkEndCommandBuffer(self.buffer) })?;
            let submit = SubmitInfo {
                stype: 4, next: ptr::null(), wait_count: 0, wait_semaphores: ptr::null(),
                wait_stages: ptr::null(), command_count: 1, commands: &self.buffer,
                signal_count: 0, signal_semaphores: ptr::null(),
            };
            // Even an error may leave submission outcome uncertain.
            self.pending = true;
            check("vkQueueSubmit", unsafe { vkQueueSubmit(self.queue, 1, &submit, self.fence) })
        })();
        if result.is_err() {
            self.poisoned = true;
        }
        result
    }

    fn wait(&mut self, timeout: Duration) -> Result<VulkanFenceWait, VulkanError> {
        if self.poisoned { return Err(VulkanError::Poisoned); }
        if !self.pending { return Ok(VulkanFenceWait::Idle); }
        let nanos = u64::try_from(timeout.as_nanos()).map_err(|_| VulkanError::InvalidTimeout)?;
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
            code => {
                if code == DEVICE_LOST {
                    self.pending = false;
                }
                self.poisoned = true;
                Err(VulkanError::Native { operation: "vkWaitForFences", code })
            }
        }
    }

    /// The overall resource owner calls this before dropping any child of
    /// the device. Failure means it must retain all potentially live handles.
    fn settle_for_drop(&mut self) -> bool {
        if self.pending {
            let result = unsafe { vkDeviceWaitIdle(self.device.as_ptr()) };
            if result != SUCCESS && result != DEVICE_LOST {
                return false;
            }
            self.pending = false;
        }
        true
    }
}
impl Drop for DeviceCommands {
    fn drop(&mut self) {
        // Normal owners settle first. A partially built recorder never has work.
        if self.pending { return; }
        let device = self.device.as_ptr();
        unsafe {
            if self.fence != null_non_dispatch() {
                vkDestroyFence(device, self.fence, ptr::null());
            }
            if self.pool != null_non_dispatch() {
                vkDestroyCommandPool(device, self.pool, ptr::null());
            }
        }
    }
}

/// A single app-owned logical GPU device/queue, reusable command pool,
/// command buffer and completion fence. No arbitrary foreign queues.
/// Explicit finite wait before drop avoids an implicit device-idle wait.
pub struct NativeVulkanQueue {
    owner: Rc<InstanceInner>,
    device: NonNull<c_void>,
    physical: Handle,
    readback: Option<readback::Readback>,
    readback_image: Option<readback::ImageTransfer>,
    readback_result: bool,
    commands: Option<DeviceCommands>,
    family: u32,
    properties: VulkanQueueFamilyProperties,
    timestamps: Option<timestamp::TimestampPool>,
    timestamp_result: bool,
}
impl NativeVulkanQueue {
    fn create(
        owner: Rc<InstanceInner>,
        physical: Handle,
        family: u32,
        properties: VulkanQueueFamilyProperties,
    ) -> Result<Self, VulkanError> {
        let priority = 1.0f32;
        let qinfo = DeviceQueueCreate {
            stype: 2, next: ptr::null(), flags: 0, family, count: 1, priorities: &priority,
        };
        let info = DeviceCreate {
            stype: 3, next: ptr::null(), flags: 0, queue_count: 1, queues: &qinfo,
            layers: 0, layer_names: ptr::null(), extensions: 0, extension_names: ptr::null(),
            enabled_features: ptr::null(),
        };
        let mut raw = ptr::null_mut();
        check("vkCreateDevice", unsafe { vkCreateDevice(physical, &info, ptr::null(), &mut raw) })?;
        let device = NonNull::new(raw).ok_or(VulkanError::NullResult)?;
        let mut result = Self {
            owner, device, physical, family, properties, commands: None,
            readback: None, readback_image: None, readback_result: false,
            timestamps: None, timestamp_result: false,
        };
        result.commands = Some(DeviceCommands::new(device, family)?);
        Ok(result)
    }
    pub fn family_index(&self) -> u32 {
        self.family
    }
    /// Retained properties from the exact queue family this device opened.
    /// No new native query or request is issued by this getter.
    pub fn family_properties(&self) -> VulkanQueueFamilyProperties {
        self.properties
    }
    /// Execute an empty command buffer on the private graphics queue.
    pub fn submit_empty(&mut self) -> Result<(), VulkanError> {
        self.submit_private(None)
    }
    /// Record one timestamp on the app's graphics queue. Call wait on
    /// this same queue before retrieving its completed sample.
    pub fn submit_timestamp_probe(&mut self) -> Result<(), VulkanError> {
        self.ensure_idle()?;
        if self.properties.elapsed_timestamp_ticks(0, 0).is_none() {
            return Err(VulkanError::DeviceUnsupported { requires: "Vulkan timestamp queries on the graphics queue" });
        }
        if self.timestamps.is_none() {
            self.timestamps = Some(timestamp::TimestampPool::new(self.device.as_ptr())?);
        }
        let pool = self.timestamps.as_ref().expect("created timestamp pool");
        self.readback_result = false;
        self.timestamp_result = false;
        self.commands.as_mut().expect("returned queue has command resources")
            .submit(|command| {
                pool.record(command);
                Ok(())
            })?;
        self.timestamp_result = true;
        Ok(())
    }

    /// Read the sample only after its fence was observed complete. This
    /// never waits inside Vulkan and a later accepted submit invalidates
    /// the old result before issuing new work.
    pub fn timestamp_probe_sample(&self) -> Result<Option<VulkanTimestampSample>, VulkanError> {
        if !self.timestamp_result {
            return Ok(None);
        }
        match self.ensure_idle() {
            Err(VulkanError::Pending) => return Ok(None),
            other => other?,
        }
        let Some(raw) = self.timestamps.as_ref().expect("submitted timestamp pool").read()? else {
            return Ok(None);
        };
        Ok(self.properties.elapsed_timestamp_ticks(0, raw).map(|ticks| VulkanTimestampSample {
            ticks, valid_bits: self.properties.timestamp_valid_bits(),
        }))
    }

    fn submit_private(&mut self, fill: Option<readback::Command>) -> Result<(), VulkanError> {
        let commands = self.commands.as_mut().expect("returned queue has command resources");
        commands.ensure_idle()?;
        let output = self.readback.as_ref();
        let image = self.readback_image.as_ref();
        if fill.is_some() && output.is_none() {
            return Err(VulkanError::ReadbackNotPrepared);
        }
        self.readback_result = false;
        self.timestamp_result = false;
        commands.submit(|command| {
            match (&fill, output, image) {
                (Some(readback::Command::Fill(word)), Some(buffer), _) =>
                    readback::record_fill(buffer, command, *word),
                (Some(readback::Command::ClearImage(color)), Some(buffer), Some(image)) =>
                    image.record(command, buffer, *color),
                (None, _, _) => {},
                _ => return Err(VulkanError::ReadbackNotPrepared),
            }
            Ok(())
        })?;
        self.readback_result = fill.is_some();
        Ok(())
    }
    /// Explicit finite wait; work remains pending on timeout.
    pub fn wait(&mut self, timeout: Duration) -> Result<VulkanFenceWait, VulkanError> {
        let status = self.commands.as_mut().expect("returned queue has command resources").wait(timeout)?;
        let visibility = if status == VulkanFenceWait::Signaled && self.readback_result {
            self.readback.as_ref().expect("submitted readback").make_completed_transfer_visible()
        } else {
            Ok(())
        };
        if let Err(error) = visibility {
            // The fence alone cannot authorize host access after an
            // unsuccessful cache invalidate. Do not expose stale bytes.
            self.readback_result = false;
            return Err(error);
        }
        Ok(status)
    }
    fn ensure_idle(&self) -> Result<(), VulkanError> {
        self.commands.as_ref().expect("returned queue has command resources").ensure_idle()
    }
}
impl Drop for NativeVulkanQueue {
    fn drop(&mut self) {
        if let Some(mut commands) = self.commands.take() {
            if !commands.settle_for_drop() {
                // Don't destroy potentially in-use GPU objects or their
                // device and instance parents if completion is unknown.
                core::mem::forget(self.owner.clone());
                core::mem::forget(self.readback.take());
                core::mem::forget(self.readback_image.take());
                core::mem::forget(self.timestamps.take());
                core::mem::forget(commands);
                return;
            }
        }
        drop(self.readback_image.take());
        drop(self.readback.take());
        drop(self.timestamps.take());
        unsafe { vkDestroyDevice(self.device.as_ptr(), ptr::null()); }
    }
}
