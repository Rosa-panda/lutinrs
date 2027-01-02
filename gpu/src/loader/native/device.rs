//! Minimal Vulkan core graphics-device lifetime and private probe operations.
use super::{Library, VkVoidFunction};
use crate::{Backend, GpuError, GraphicsDeviceInfo};
use std::ffi::{c_char, c_void};
use std::ptr::{self, NonNull};

type Handle = *mut c_void;
type Allocator = *const c_void;
type Destroy = unsafe extern "system" fn(Handle, Allocator);
type CreateInstance = unsafe extern "system" fn(*const InstanceCreateInfo, Allocator, *mut Handle) -> i32;
type EnumeratePhysicalDevices = unsafe extern "system" fn(Handle, *mut u32, *mut Handle) -> i32;
type GetQueueFamilyProperties = unsafe extern "system" fn(Handle, *mut u32, *mut QueueFamilyProperties);
type CreateDevice = unsafe extern "system" fn(Handle, *const DeviceCreateInfo, Allocator, *mut Handle) -> i32;
type GetPhysicalDeviceFeatures = unsafe extern "system" fn(Handle, *mut PhysicalDeviceFeatures);
type GetDeviceQueue = unsafe extern "system" fn(Handle, u32, u32, *mut Handle);

#[repr(C)]
struct ApplicationInfo {
    s_type: i32,
    p_next: *const c_void,
    application_name: *const c_char,
    application_version: u32,
    engine_name: *const c_char,
    engine_version: u32,
    api_version: u32,
}

#[repr(C)]
struct InstanceCreateInfo {
    s_type: i32,
    p_next: *const c_void,
    flags: u32,
    application_info: *const ApplicationInfo,
    enabled_layer_count: u32,
    enabled_layer_names: *const *const c_char,
    enabled_extension_count: u32,
    enabled_extension_names: *const *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct QueueFamilyProperties {
    queue_flags: u32,
    queue_count: u32,
    timestamp_valid_bits: u32,
    min_image_transfer_granularity: [u32; 3],
}

#[repr(C)]
struct DeviceQueueCreateInfo {
    s_type: i32,
    p_next: *const c_void,
    flags: u32,
    queue_family_index: u32,
    queue_count: u32,
    queue_priorities: *const f32,
}

// Vulkan 1.0 VkPhysicalDeviceFeatures contains exactly 55 VkBool32 members.
 // Enable only reported ordinary array, blend, sampler and compressed-texture features.
 // https://docs.vulkan.org/refpages/latest/refpages/source/VkPhysicalDeviceFeatures.html
#[repr(C)]
struct PhysicalDeviceFeatures {
    robust_buffer_access: u32,
    full_draw_index_uint32: u32,
    image_cube_array: u32,
    independent_blend: u32,
    before_dual_src: [u32;2],
    sample_rate_shading:u32,
    dual_src_blend:u32,
    logic_op:u32,
    multi_draw_indirect: u32,
    draw_indirect_first_instance: u32,
    depth_clamp:u32,
    depth_bias_clamp:u32,
    fill_mode_non_solid: u32,
    depth_bounds:u32,
    wide_lines:u32,
    large_points: u32,
    alpha_to_one:u32,
    after_alpha_to_one: u32,
    sampler_anisotropy: u32,
    compression_etc2: u32,
    compression_astc: u32,
    compression_bc: u32,
    remaining: [u32; 32],
}
const _: () = {
    assert!(std::mem::size_of::<PhysicalDeviceFeatures>() == 55 * 4);
    assert!(std::mem::offset_of!(PhysicalDeviceFeatures, full_draw_index_uint32) == 4);
    assert!(std::mem::offset_of!(PhysicalDeviceFeatures, sample_rate_shading) == 6 * 4);
    assert!(std::mem::offset_of!(PhysicalDeviceFeatures, dual_src_blend) == 7 * 4);
    assert!(std::mem::offset_of!(PhysicalDeviceFeatures, alpha_to_one) == 17 * 4);
    assert!(std::mem::offset_of!(PhysicalDeviceFeatures, multi_draw_indirect) == 9 * 4);
    assert!(std::mem::offset_of!(PhysicalDeviceFeatures, draw_indirect_first_instance) == 10 * 4);
    assert!(std::mem::offset_of!(PhysicalDeviceFeatures, depth_clamp)==11*4);
    assert!(std::mem::offset_of!(PhysicalDeviceFeatures, depth_bias_clamp)==12*4);
    assert!(std::mem::offset_of!(PhysicalDeviceFeatures, depth_bounds)==14*4);
};
impl PhysicalDeviceFeatures {
    const fn empty() -> Self { Self { robust_buffer_access: 0, full_draw_index_uint32: 0, image_cube_array: 0, independent_blend: 0, before_dual_src:[0;2],sample_rate_shading:0,dual_src_blend:0,logic_op:0, multi_draw_indirect: 0, draw_indirect_first_instance: 0, depth_clamp:0,depth_bias_clamp:0, fill_mode_non_solid: 0, depth_bounds:0,wide_lines:0, large_points: 0, alpha_to_one:0,after_alpha_to_one:0, sampler_anisotropy: 0, compression_etc2: 0, compression_astc: 0, compression_bc: 0, remaining: [0; 32] } }
}

#[repr(C)]
struct DeviceCreateInfo {
    s_type: i32,
    p_next: *const c_void,
    flags: u32,
    queue_create_info_count: u32,
    queue_create_infos: *const DeviceQueueCreateInfo,
    enabled_layer_count: u32,
    enabled_layer_names: *const *const c_char,
    enabled_extension_count: u32,
    enabled_extension_names: *const *const c_char,
    enabled_features: *const c_void,
}

/// Owned dispatchable handle constrained by the loader lifetime. The device
/// handle is created after the instance and drops first. Neither submits work.
#[derive(Clone, Copy)]
struct DeviceRef<'a> { pointer: NonNull<c_void>, _library: &'a Library }
impl DeviceRef<'_> { fn as_ptr(self) -> Handle { self.pointer.as_ptr() } }

struct RawHandle { pointer: NonNull<c_void>, destroy: Destroy }
impl RawHandle { fn as_ptr(&self) -> Handle { self.pointer.as_ptr() } }
impl Drop for RawHandle {
    fn drop(&mut self) {
        // SAFETY: persistent context owns the sole handle and keeps its loader alive.
        unsafe { (self.destroy)(self.as_ptr(), ptr::null()) };
    }
}

struct OwnedHandle<'a> {
    pointer: NonNull<c_void>,
    destroy: Destroy,
    _library: &'a Library,
}

impl<'a> OwnedHandle<'a> {
    fn new(pointer: Handle, destroy: Destroy, library: &'a Library, name: &'static str) -> Result<Self, GpuError> {
        let pointer = NonNull::new(pointer).ok_or(GpuError::InvalidNativeHandle(name))?;
        Ok(Self { pointer, destroy, _library: library })
    }
    fn as_ptr(&self) -> Handle { self.pointer.as_ptr() }
    fn reference(&self) -> DeviceRef<'_> { DeviceRef { pointer: self.pointer, _library: self._library } }
    fn into_raw(self) -> RawHandle {
        let owner = RawHandle { pointer: self.pointer, destroy: self.destroy };
        std::mem::forget(self);
        owner
    }
}

impl Drop for OwnedHandle<'_> {
    fn drop(&mut self) {
        // SAFETY: uniquely owned instance/device; submitted probe work must
        // be completed or device-lost. Ambiguous completion quarantines
        // handles instead of dropping them. Children drop first.
        unsafe { (self.destroy)(self.as_ptr(), ptr::null()) };
    }
}

fn result(code: i32) -> Result<(), GpuError> {
    if code == 0 { Ok(()) } else { Err(GpuError::NativeError(code)) }
}

const MAX_DEVICES: u32 = 64;
const MAX_QUEUE_FAMILIES: u32 = 256;
const VK_QUEUE_GRAPHICS_BIT: u32 = 1;

// Only fixed core Vulkan 1.0 commands are named in this private module.
// Khronos specifies exact signatures, including VKAPI_CALL on Windows.
macro_rules! direct_command {
    ($library:expr, $symbol:literal, $label:literal, $ty:ty) => {{
        let p = $library.symbol($symbol).ok_or(GpuError::MissingNativeCommand($label))?;
        // SAFETY: this fixed exported Vulkan command has the declared ABI.
        unsafe { std::mem::transmute::<VkVoidFunction, $ty>(p) }
    }};
}

macro_rules! instance_command {
    ($get:expr, $instance:expr, $symbol:literal, $label:literal, $ty:ty) => {{
        // SAFETY: instance is null for a global command or remains live for an
        // instance command; the name is fixed and NUL-terminated.
        let p = unsafe { $get($instance, $symbol.as_ptr()) }.ok_or(GpuError::MissingNativeCommand($label))?;
        // SAFETY: the fixed command has the declared Vulkan ABI.
        unsafe { std::mem::transmute::<VkVoidFunction, $ty>(p) }
    }};
}

mod buffer;
mod limits;
mod offscreen;
#[cfg(any(target_os = "windows", target_os = "android"))]
mod wsi;
pub(crate) mod persistent;

pub(super) enum Operation<'a> {
    Device,
    Buffer(&'a [u8]),
    Offscreen(&'a mut Vec<u8>),
    Triangle(&'a mut Vec<u8>),
    Open(crate::native_device::AdapterChoice, &'a mut Option<persistent::PersistentDevice>),
    #[cfg(any(target_os = "windows", target_os = "android"))]
    OpenWindow(crate::native_device::AdapterChoice, &'a wsi::PlatformWindow, &'a mut Option<persistent::PersistentDevice>),
}

pub(super) fn probe(operation: Operation<'_>) -> Result<GraphicsDeviceInfo, GpuError> {
    let library = Library::open()?;
    let get = library.entry()?;
    // Load destruction functions before any resource creation so every later
    // error path can unwind without leaking successfully created objects.
    let destroy_instance = direct_command!(library, c"vkDestroyInstance", "vkDestroyInstance", Destroy);
    let destroy_device = direct_command!(library, c"vkDestroyDevice", "vkDestroyDevice", Destroy);
    let get_queue = direct_command!(library, c"vkGetDeviceQueue", "vkGetDeviceQueue", GetDeviceQueue);
    let create_instance = instance_command!(get, ptr::null_mut(), c"vkCreateInstance", "vkCreateInstance", CreateInstance);
    let application = ApplicationInfo {
        s_type: 0, p_next: ptr::null(), application_name: c"lutinrs-gpu".as_ptr(),
        application_version: 0, engine_name: ptr::null(), engine_version: 0, api_version: 1 << 22,
    };
    // CI may explicitly require the fixed Khronos validation layer. No
    // arbitrary layer name is accepted by the public API.
    let validation = std::env::var_os("LUTINRS_GPU_REQUIRE_VALIDATION").is_some();
    let layer = c"VK_LAYER_KHRONOS_validation".as_ptr();
    #[cfg(any(target_os = "windows", target_os = "android"))]
    let window = match &operation { Operation::OpenWindow(_, window, _) => Some(*window), _ => None };
    #[cfg(any(target_os = "windows", target_os = "android"))]
    let windowed = window.is_some();
    #[cfg(any(target_os = "windows", target_os = "android"))]
    if windowed { wsi::require_instance_extensions(get)?; }
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    let windowed = false;
    #[cfg(not(target_os = "android"))]
    let surface_extensions = [c"VK_KHR_surface".as_ptr(), c"VK_KHR_win32_surface".as_ptr()];
    #[cfg(target_os = "android")]
    let surface_extensions = [c"VK_KHR_surface".as_ptr(), c"VK_KHR_android_surface".as_ptr()];
    let instance_info = InstanceCreateInfo {
        s_type: 1, p_next: ptr::null(), flags: 0, application_info: &application,
        enabled_layer_count: u32::from(validation), enabled_layer_names: if validation { &layer } else { ptr::null() },
        enabled_extension_count: if windowed { 2 } else { 0 }, enabled_extension_names: if windowed { surface_extensions.as_ptr() } else { ptr::null() },
    };
    let mut instance = ptr::null_mut();
    // SAFETY: all borrowed structures and output storage remain valid; no
    // fixed platform extensions are enabled only for an owned window; no
    // custom allocator; the optional fixed validation layer name remains live.
    result(unsafe { create_instance(&instance_info, ptr::null(), &mut instance) })?;
    let instance = OwnedHandle::new(instance, destroy_instance, &library, "vkCreateInstance")?;
    #[cfg(any(target_os = "windows", target_os = "android"))]
    let mut presentation = window.map(|window| wsi::SurfaceOwner::create(get, instance.as_ptr(), window)).transpose()?;
    let enumerate = instance_command!(get, instance.as_ptr(), c"vkEnumeratePhysicalDevices", "vkEnumeratePhysicalDevices", EnumeratePhysicalDevices);
    let queue_properties = instance_command!(get, instance.as_ptr(), c"vkGetPhysicalDeviceQueueFamilyProperties", "vkGetPhysicalDeviceQueueFamilyProperties", GetQueueFamilyProperties);
    let create_device = instance_command!(get, instance.as_ptr(), c"vkCreateDevice", "vkCreateDevice", CreateDevice);
    let mut count = 0u32;
    // SAFETY: null array asks for the required count.
    result(unsafe { enumerate(instance.as_ptr(), &mut count, ptr::null_mut()) })?;
    if count > MAX_DEVICES { return Err(GpuError::EnumerationLimit); }
    if count == 0 { return Err(GpuError::NoGraphicsQueue); }
    let mut physical_devices = vec![ptr::null_mut(); count as usize];
    // SAFETY: the array contains count writable handles, and allocation stays live.
    result(unsafe { enumerate(instance.as_ptr(), &mut count, physical_devices.as_mut_ptr()) })?;
    if count as usize > physical_devices.len() { return Err(GpuError::EnumerationLimit); }
    physical_devices.truncate(count as usize);

    let selected = match &operation {
        Operation::Open(crate::native_device::AdapterChoice::Ordinal(index), _) => Some(*index as usize),
        #[cfg(any(target_os = "windows", target_os = "android"))]
        Operation::OpenWindow(crate::native_device::AdapterChoice::Ordinal(index), _, _) => Some(*index as usize),
        _ => None,
    };
    if selected.is_some_and(|index| index >= physical_devices.len()) { return Err(GpuError::InvalidDescriptor("Vulkan adapter ordinal outside enumeration")); }
    for (index, physical) in physical_devices.into_iter().enumerate() {
        if selected.is_some_and(|wanted| index != wanted) { continue; }
        if physical.is_null() { return Err(GpuError::InvalidNativeHandle("vkEnumeratePhysicalDevices")); }
        let mut families = 0u32;
        // SAFETY: valid physical handle borrowed from the live instance.
        unsafe { queue_properties(physical, &mut families, ptr::null_mut()) };
        if families > MAX_QUEUE_FAMILIES { return Err(GpuError::EnumerationLimit); }
        if families == 0 { continue; }
        let mut properties = vec![QueueFamilyProperties::default(); families as usize];
        // SAFETY: count and backing storage are both writable for the query.
        unsafe { queue_properties(physical, &mut families, properties.as_mut_ptr()) };
        if families as usize > properties.len() { return Err(GpuError::EnumerationLimit); }
        properties.truncate(families as usize);
        #[cfg(any(target_os = "windows", target_os = "android"))]
        let family = if let Some(surface) = &presentation {
            if !wsi::supports_swapchain(get, instance.as_ptr(), physical)? { continue; }
            let mut family = None;
            for (index, props) in properties.iter().enumerate() {
                if props.queue_count != 0 && props.queue_flags & VK_QUEUE_GRAPHICS_BIT != 0 && surface.supports(physical, index as u32)? {
                    family = Some(index as u32); break;
                }
            }
            family
        } else { pick_graphics_family(&properties) };
        #[cfg(not(any(target_os = "windows", target_os = "android")))]
        let family = pick_graphics_family(&properties);
        let Some(family) = family else { continue; };

        let priority = 1.0f32;
        let queue_info = DeviceQueueCreateInfo {
            s_type: 2, p_next: ptr::null(), flags: 0, queue_family_index: family,
            queue_count: 1, queue_priorities: &priority,
        };
        let mut enabled = PhysicalDeviceFeatures::empty();
        let persistent = matches!(&operation, Operation::Open(..)) || windowed;
        if persistent {
            let features = instance_command!(get, instance.as_ptr(), c"vkGetPhysicalDeviceFeatures", "vkGetPhysicalDeviceFeatures", GetPhysicalDeviceFeatures);
            let mut supported = PhysicalDeviceFeatures::empty();
            // SAFETY: physical comes from the live instance; the output has the complete Vulkan 1.0 feature layout.
            unsafe { features(physical, &mut supported) };
            enabled.full_draw_index_uint32 = u32::from(supported.full_draw_index_uint32 != 0);
            enabled.image_cube_array = u32::from(supported.image_cube_array != 0);
            enabled.independent_blend = u32::from(supported.independent_blend != 0);
    enabled.dual_src_blend=u32::from(supported.dual_src_blend!=0);
    enabled.logic_op=u32::from(supported.logic_op!=0);
    enabled.depth_clamp=u32::from(supported.depth_clamp!=0);
    enabled.depth_bias_clamp=u32::from(supported.depth_bias_clamp!=0);
    enabled.depth_bounds=u32::from(supported.depth_bounds!=0);
    enabled.sample_rate_shading=u32::from(supported.sample_rate_shading!=0);
    enabled.alpha_to_one=u32::from(supported.alpha_to_one!=0);
            enabled.multi_draw_indirect = u32::from(supported.multi_draw_indirect != 0);
            enabled.draw_indirect_first_instance = u32::from(supported.draw_indirect_first_instance != 0);
            enabled.fill_mode_non_solid = u32::from(supported.fill_mode_non_solid != 0);
            enabled.large_points = u32::from(supported.large_points != 0);
            enabled.sampler_anisotropy = u32::from(supported.sampler_anisotropy != 0);
            enabled.compression_etc2 = u32::from(supported.compression_etc2 != 0);
            enabled.compression_astc = u32::from(supported.compression_astc != 0);
            enabled.compression_bc = u32::from(supported.compression_bc != 0);
        }
        let swapchain_extension = c"VK_KHR_swapchain".as_ptr();
        let device_info = DeviceCreateInfo {
            s_type: 3, p_next: ptr::null(), flags: 0, queue_create_info_count: 1,
            queue_create_infos: &queue_info, enabled_layer_count: 0,
            enabled_layer_names: ptr::null(), enabled_extension_count: u32::from(windowed),
            enabled_extension_names: if windowed { &swapchain_extension } else { ptr::null() }, enabled_features: if persistent { (&enabled as *const PhysicalDeviceFeatures).cast() } else { ptr::null() },
        };
        let mut device = ptr::null_mut();
        // SAFETY: queue index/count were verified; borrowed structures and
        // priority stay live; only reported ordinary graphics features are enabled.
        result(unsafe { create_device(physical, &device_info, ptr::null(), &mut device) })?;
        let device = OwnedHandle::new(device, destroy_device, &library, "vkCreateDevice")?;
        let mut queue = ptr::null_mut();
        // SAFETY: device requested exactly one queue in this family.
        unsafe { get_queue(device.as_ptr(), family, 0, &mut queue) };
        if queue.is_null() { return Err(GpuError::InvalidNativeHandle("vkGetDeviceQueue")); }
        let checked = match operation {
            Operation::Device => Ok(()),
            Operation::Buffer(bytes) => buffer::roundtrip(&library, physical, device.reference(), bytes),
            Operation::Offscreen(output) => offscreen::render(&library, physical, device.reference(), queue, family, output, false),
            Operation::Triangle(output) => offscreen::render(&library, physical, device.reference(), queue, family, output, true),
            #[cfg(any(target_os = "windows", target_os = "android"))]
            Operation::OpenWindow(_, _, output) => {
                let surface = presentation.take().ok_or(GpuError::InvalidNativeHandle("owned presentation surface"))?;
                let device = device.into_raw();
                let instance = instance.into_raw();
                *output = Some(persistent::PersistentDevice::from_parts(library, instance, device, physical, queue, family,
                    (properties[family as usize].queue_flags, enabled.image_cube_array != 0, enabled.independent_blend != 0, enabled.fill_mode_non_solid != 0, enabled.large_points != 0, enabled.sampler_anisotropy != 0, [enabled.compression_etc2 != 0, enabled.compression_astc != 0, enabled.compression_bc != 0], [enabled.multi_draw_indirect != 0, enabled.draw_indirect_first_instance != 0, enabled.full_draw_index_uint32 != 0, enabled.dual_src_blend!=0, enabled.logic_op!=0,enabled.depth_clamp!=0,enabled.depth_bias_clamp!=0,enabled.depth_bounds!=0,enabled.sample_rate_shading!=0,enabled.alpha_to_one!=0],properties[family as usize].timestamp_valid_bits)).with_window(surface));
                return Ok(GraphicsDeviceInfo { backend: Backend::Vulkan, graphics_queue_family: Some(family) });
            }
            Operation::Open(_, output) => {
                let device = device.into_raw();
                let instance = instance.into_raw();
                *output = Some(persistent::PersistentDevice::from_parts(library, instance, device, physical, queue, family,
                    (properties[family as usize].queue_flags, enabled.image_cube_array != 0, enabled.independent_blend != 0, enabled.fill_mode_non_solid != 0, enabled.large_points != 0, enabled.sampler_anisotropy != 0, [enabled.compression_etc2 != 0, enabled.compression_astc != 0, enabled.compression_bc != 0], [enabled.multi_draw_indirect != 0, enabled.draw_indirect_first_instance != 0, enabled.full_draw_index_uint32 != 0, enabled.dual_src_blend!=0, enabled.logic_op!=0,enabled.depth_clamp!=0,enabled.depth_bias_clamp!=0,enabled.depth_bounds!=0,enabled.sample_rate_shading!=0,enabled.alpha_to_one!=0],properties[family as usize].timestamp_valid_bits)));
                return Ok(GraphicsDeviceInfo { backend: Backend::Vulkan, graphics_queue_family: Some(family) });
            }
        };
        if let Err(GpuError::SubmissionCompletionUnknown(code)) = checked {
            // The offscreen module quarantined all native resources. Retain
            // their parent handles and loader so they cannot be destroyed
            // while uncertain work may still reference them.
            std::mem::forget(device);
            std::mem::forget(instance);
            std::mem::forget(library);
            return Err(GpuError::SubmissionCompletionUnknown(code));
        }
        checked?;
        // Queue is owned by the device and must not be separately destroyed.
        // The device drops here before its enclosing instance.
        return Ok(GraphicsDeviceInfo { backend: Backend::Vulkan, graphics_queue_family: Some(family) });
    }
    Err(GpuError::NoGraphicsQueue)
}

fn pick_graphics_family(properties: &[QueueFamilyProperties]) -> Option<u32> {
    properties.iter().position(|props| {
        props.queue_count > 0 && props.queue_flags & VK_QUEUE_GRAPHICS_BIT != 0
    }).map(|index| index as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_nonempty_graphics_family() {
        let families = [
            QueueFamilyProperties { queue_flags: 1, queue_count: 0, ..Default::default() },
            QueueFamilyProperties { queue_flags: 2, queue_count: 3, ..Default::default() },
            QueueFamilyProperties { queue_flags: 3, queue_count: 1, ..Default::default() },
        ];
        assert_eq!(pick_graphics_family(&families), Some(2));
        assert_eq!(pick_graphics_family(&families[..2]), None);
        assert_eq!(pick_graphics_family(&[]), None);
        assert_eq!(std::mem::size_of::<QueueFamilyProperties>(), 24);
        assert_eq!(std::mem::align_of::<QueueFamilyProperties>(), 4);
    }
}
