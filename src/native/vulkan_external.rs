//! Optional public Vulkan Android-hardware-buffer memory import.
//! Own app allocations only. Binding does not perform queue/layout transfer
//! or read the image; a future explicit synchronization layer must do that.
use super::*;
use crate::native::{HardwareBuffer, PixelFormat};
use core::ffi::CStr;

const HANDLE_AHB: u32 = 0x400;
const IMPORTABLE: u32 = 4;
const RGBA: u32 = 37;
const RGBA_PACKED_10: u32 = 64;
const RGBA_FLOAT_16: u32 = 97;
const SAMPLED: u32 = 4;
const TRANSFER_SOURCE: u32 = 1;
const SAMPLED_FEATURE: u32 = 1;
const IMAGE_2D: u32 = 1;
const FORMAT_NOT_SUPPORTED: i32 = -11;
const EXT_AHB: &CStr = c"VK_ANDROID_external_memory_android_hardware_buffer";
const EXT_FOREIGN: &CStr = c"VK_EXT_queue_family_foreign";
type Proc = unsafe extern "C" fn();
type GetImageFormat =
    unsafe extern "C" fn(Handle, *const PhysicalImageFormat, *mut ImageFormat2) -> i32;
type GetBufferProps = unsafe extern "C" fn(Handle, *const c_void, *mut BufferProperties) -> i32;
#[repr(C, align(8))]
struct PhysicalProperties([u8; 1024]); // bounded actual ABI verified; only read first apiVersion
#[repr(C)]
#[derive(Clone, Copy)]
struct ExtensionProperties {
    name: [c_char; 256],
    version: u32,
}
#[repr(C)]
struct ExternalImageInfo {
    stype: u32,
    next: *const c_void,
    handle_type: u32,
}
#[repr(C)]
struct PhysicalImageFormat {
    stype: u32,
    next: *const c_void,
    format: u32,
    kind: u32,
    tiling: u32,
    usage: u32,
    flags: u32,
}
#[repr(C)]
#[derive(Default)]
struct ImageFormatProperties {
    max_extent: Extent,
    max_mips: u32,
    max_layers: u32,
    samples: u32,
    max_resource: u64,
}
#[repr(C)]
struct ImageFormat2 {
    stype: u32,
    next: *mut c_void,
    properties: ImageFormatProperties,
}
#[repr(C)]
struct AndroidUsage {
    stype: u32,
    next: *mut c_void,
    usage: u64,
}
#[repr(C)]
struct ExternalMemoryProperties {
    features: u32,
    export_from_imported: u32,
    compatible: u32,
}
#[repr(C)]
struct ExternalImageProperties {
    stype: u32,
    next: *mut c_void,
    properties: ExternalMemoryProperties,
}
#[repr(C)]
struct BufferFormatProperties {
    stype: u32,
    next: *mut c_void,
    format: u32,
    external_format: u64,
    features: u32,
    components: [u32; 4],
    model: u32,
    range: u32,
    chroma_x: u32,
    chroma_y: u32,
}
#[repr(C)]
struct BufferProperties {
    stype: u32,
    next: *mut c_void,
    allocation_size: u64,
    memory_types: u32,
}
#[repr(C)]
struct ExternalCreate {
    stype: u32,
    next: *const c_void,
    handles: u32,
}
#[repr(C)]
struct ImageCreate {
    stype: u32,
    next: *const c_void,
    flags: u32,
    kind: u32,
    format: u32,
    extent: Extent,
    mip_levels: u32,
    array_layers: u32,
    samples: u32,
    tiling: u32,
    usage: u32,
    sharing: u32,
    queue_count: u32,
    queues: *const u32,
    initial_layout: u32,
}
#[repr(C)]
struct DedicatedAllocate {
    stype: u32,
    next: *const c_void,
    image: NonDispatch,
    buffer: NonDispatch,
}
#[repr(C)]
struct ImportBuffer {
    stype: u32,
    next: *const c_void,
    buffer: *mut c_void,
}
#[repr(C)]
struct MemoryAllocate {
    stype: u32,
    next: *const c_void,
    size: u64,
    memory_type: u32,
}

#[link(name = "vulkan")]
unsafe extern "C" {
    fn vkGetPhysicalDeviceProperties(physical: Handle, out: *mut PhysicalProperties);
    fn vkEnumerateDeviceExtensionProperties(
        physical: Handle,
        layer: *const c_char,
        count: *mut u32,
        out: *mut ExtensionProperties,
    ) -> i32;
    fn vkGetInstanceProcAddr(instance: Handle, name: *const c_char) -> Option<Proc>;
    fn vkGetDeviceProcAddr(device: Handle, name: *const c_char) -> Option<Proc>;
    fn vkCreateImage(
        device: Handle,
        info: *const ImageCreate,
        allocator: *const c_void,
        out: *mut NonDispatch,
    ) -> i32;
    fn vkDestroyImage(device: Handle, image: NonDispatch, allocator: *const c_void);
    fn vkAllocateMemory(
        device: Handle,
        info: *const MemoryAllocate,
        allocator: *const c_void,
        out: *mut NonDispatch,
    ) -> i32;
    fn vkFreeMemory(device: Handle, memory: NonDispatch, allocator: *const c_void);
    fn vkBindImageMemory(
        device: Handle,
        image: NonDispatch,
        memory: NonDispatch,
        offset: u64,
    ) -> i32;
}
fn supports_vulkan11(physical: Handle) -> bool {
    let mut properties = PhysicalProperties([0; 1024]);
    unsafe {
        vkGetPhysicalDeviceProperties(physical, &mut properties);
    }
    // The fixed VkPhysicalDeviceProperties ABI starts with apiVersion.
    // The remaining driver properties are neither exposed nor interpreted.
    let raw = u32::from_ne_bytes([
        properties.0[0],
        properties.0[1],
        properties.0[2],
        properties.0[3],
    ]);
    raw >= VK_API_1_1 && raw >> 29 == 0
}
fn supports_extensions(physical: Handle) -> Result<bool, VulkanError> {
    for _ in 0..2 {
        let mut count = 0;
        check("vkEnumerateDeviceExtensionProperties count", unsafe {
            vkEnumerateDeviceExtensionProperties(physical, ptr::null(), &mut count, ptr::null_mut())
        })?;
        if count == 0 {
            return Ok(false);
        }
        if count > 1024 {
            return Err(VulkanError::ResourceLimit);
        }
        let mut extensions = vec![
            ExtensionProperties {
                name: [0; 256],
                version: 0
            };
            count as usize
        ];
        let result = unsafe {
            vkEnumerateDeviceExtensionProperties(
                physical,
                ptr::null(),
                &mut count,
                extensions.as_mut_ptr(),
            )
        };
        if result == INCOMPLETE {
            continue;
        }
        check("vkEnumerateDeviceExtensionProperties", result)?;
        if count as usize > extensions.len() {
            return Err(VulkanError::ResourceLimit);
        }
        let (mut ahb, mut foreign) = (false, false);
        for extension in &extensions[..count as usize] {
            let Some(end) = extension.name.iter().position(|x| *x == 0) else {
                continue;
            };
            let bytes =
                unsafe { core::slice::from_raw_parts(extension.name.as_ptr().cast::<u8>(), end) };
            ahb |= bytes == EXT_AHB.to_bytes();
            foreign |= bytes == EXT_FOREIGN.to_bytes();
        }
        return Ok(ahb && foreign);
    }
    Err(VulkanError::ResourceLimit)
}

impl NativeVulkanInstance {
    /// App-only Vulkan 1.1 instance for the concrete RGBA external-memory
    /// extension. Older/unsupported drivers are reported as unavailable.
    pub fn for_hardware_images() -> Result<Self, VulkanError> {
        Self::new_api(VK_API_1_1)
    }
    pub fn hardware_image_device(&self) -> Result<NativeVulkanImageDevice, VulkanError> {
        if self.0.api_version < VK_API_1_1 {
            return Err(VulkanError::DeviceUnsupported { requires: "Vulkan 1.1" });
        }
        let proc = unsafe {
            vkGetInstanceProcAddr(
                self.0.raw.as_ptr(),
                c"vkGetPhysicalDeviceImageFormatProperties2".as_ptr(),
            )
        }
        .ok_or(VulkanError::DeviceUnsupported { requires: "vkGetPhysicalDeviceImageFormatProperties2 (Vulkan 1.1)" })?;
        let get_image_format = unsafe { core::mem::transmute::<Proc, GetImageFormat>(proc) };
        for physical in self.physical_devices()? {
            if !supports_vulkan11(physical) || !supports_extensions(physical)? {
                continue;
            }
            let Some(family) = graphics_family(physical)? else {
                continue;
            };
            let priority = 1.0f32;
            let qinfo = DeviceQueueCreate {
                stype: 2,
                next: ptr::null(),
                flags: 0,
                family,
                count: 1,
                priorities: &priority,
            };
            let extensions = [EXT_AHB.as_ptr(), EXT_FOREIGN.as_ptr()];
            let info = DeviceCreate {
                stype: 3,
                next: ptr::null(),
                flags: 0,
                queue_count: 1,
                queues: &qinfo,
                layers: 0,
                layer_names: ptr::null(),
                extensions: 2,
                extension_names: extensions.as_ptr(),
                enabled_features: ptr::null(),
            };
            let mut raw = ptr::null_mut();
            check("vkCreateDevice AHB extensions", unsafe {
                vkCreateDevice(physical, &info, ptr::null(), &mut raw)
            })?;
            let device = NonNull::new(raw).ok_or(VulkanError::NullResult)?;
            let Some(proc) = (unsafe {
                vkGetDeviceProcAddr(raw, c"vkGetAndroidHardwareBufferPropertiesANDROID".as_ptr())
            }) else {
                unsafe {
                    vkDestroyDevice(raw, ptr::null());
                }
                return Err(VulkanError::DeviceUnsupported { requires: "VK_ANDROID_external_memory_android_hardware_buffer" });
            };
            let get_buffer = unsafe { core::mem::transmute::<Proc, GetBufferProps>(proc) };
            return Ok(NativeVulkanImageDevice {
                _instance: self.0.clone(),
                physical,
                device,
                family,
                get_image_format,
                get_buffer,
                active_image: null_non_dispatch(),
                active_memory: null_non_dispatch(),
            });
        }
        Err(VulkanError::DeviceUnsupported { requires: "a graphics queue family with VK_ANDROID_external_memory_android_hardware_buffer" })
    }
}
/// Private external-memory device with the exact Android extension and its
/// foreign queue-family dependency. No raw/foreign device is accepted.
pub struct NativeVulkanImageDevice {
    _instance: Rc<InstanceInner>,
    physical: Handle,
    device: NonNull<c_void>,
    family: u32,
    get_image_format: GetImageFormat,
    get_buffer: GetBufferProps,
    active_image: NonDispatch,
    active_memory: NonDispatch,
}
impl NativeVulkanImageDevice {
    /// Recover forgotten binding-only resources. A live image guard
    /// exclusively borrows this owner, so it cannot be reclaimed here.
    /// This type never submits image commands or exposes native handles.
    pub fn reclaim_unclaimed_binding(&mut self) -> bool {
        let image = core::mem::replace(&mut self.active_image, null_non_dispatch());
        let memory = core::mem::replace(&mut self.active_memory, null_non_dispatch());
        let raw = self.device.as_ptr();
        // SAFETY: these are the exclusively owned children of this live
        // device. No commands can reference them; drop image before memory.
        unsafe {
            if image != null_non_dispatch() {
                vkDestroyImage(raw, image, ptr::null());
            }
            if memory != null_non_dispatch() {
                vkFreeMemory(raw, memory, ptr::null());
            }
        }
        image != null_non_dispatch() || memory != null_non_dispatch()
    }
}
impl Drop for NativeVulkanImageDevice {
    fn drop(&mut self) {
        // Track native children here as well as in the Rust borrow. Safe
        // callers can forget a guard without invoking its destructor.
        self.reclaim_unclaimed_binding();
        // SAFETY: all native children were released, and no work is submitted.
        unsafe { vkDestroyDevice(self.device.as_ptr(), ptr::null()) };
    }
}
/// An app-owned imported RGBA image bound to dedicated Vulkan memory.
/// This guard intentionally does not expose the image for GPU reads/writes
/// until a subsequent explicit foreign queue ownership/layout protocol exists.
pub struct VulkanHardwareImage<'device, 'buffer> {
    device: &'device mut NativeVulkanImageDevice,
    allocation_size: u64,
    dimensions: (usize, usize),
    pixel_format: PixelFormat,
    _buffer: PhantomData<&'buffer mut HardwareBuffer>,
}
impl VulkanHardwareImage<'_, '_> {
    pub fn dimensions(&self) -> (usize, usize) {
        self.dimensions
    }
    pub fn pixel_format(&self) -> PixelFormat {
        self.pixel_format
    }
    pub fn allocation_size(&self) -> u64 {
        self.allocation_size
    }
}
impl Drop for VulkanHardwareImage<'_, '_> {
    fn drop(&mut self) {
        self.device.reclaim_unclaimed_binding();
    }
}

impl NativeVulkanImageDevice {
    /// Bind a concrete sampled RGBA8888 app-owned AHardwareBuffer to dedicated
    /// Vulkan memory. Does not read pixels or transition image layout.
    /// # Safety
    /// The app owns the buffer and all prior CPU/GPU/fence access has
    /// completed. No external producer may mutate while the guard holds it.
    pub unsafe fn bind_rgba_buffer<'device, 'buffer>(
        &'device mut self,
        buffer: &'buffer mut HardwareBuffer,
    ) -> Result<VulkanHardwareImage<'device, 'buffer>, VulkanError> {
        // SAFETY: forwarded exact ownership/synchronization preconditions.
        unsafe { self.bind_packed_color(buffer, PixelFormat::Rgba8888, RGBA) }
    }

    /// Bind the application's dedicated packed R10G10B10A2 allocation
    /// as the exact Vulkan A2B10G10R10_UNORM_PACK32 format. No format
    /// reinterpretation, queue transition, shader access or pixel reading.
    ///
    /// # Safety
    /// As for bind_rgba_buffer: the buffer is app-owned, no foreign
    /// producer can access it, and all prior CPU/GPU/fence work completed.
    pub unsafe fn bind_rgba10_buffer<'device, 'buffer>(
        &'device mut self, buffer: &'buffer mut HardwareBuffer,
    ) -> Result<VulkanHardwareImage<'device, 'buffer>, VulkanError> {
        // SAFETY: forwarded exact ownership/synchronization preconditions.
        unsafe { self.bind_packed_color(buffer, PixelFormat::Rgba1010102, RGBA_PACKED_10) }
    }

    /// Bind an exact-format Android RGBA_F16 buffer as
    /// VK_FORMAT_R16G16B16A16_SFLOAT. This only binds ownership and
    /// memory; usage and synchronization still belong to the app.
    ///
    /// # Safety
    /// As for bind_rgba_buffer: the buffer has no external writer and
    /// all prior CPU writes/device work have completed.
    pub unsafe fn bind_f16_buffer<'device, 'buffer>(
        &'device mut self,
        buffer: &'buffer mut HardwareBuffer,
    ) -> Result<VulkanHardwareImage<'device, 'buffer>, VulkanError> {
        // SAFETY: forwarded exact ownership/synchronization preconditions.
        unsafe { self.bind_packed_color(buffer, PixelFormat::RgbaF16, RGBA_FLOAT_16) }
    }

    /// Check whether this exact app-owned F16 allocation is eligible for a
    /// concrete sampled Vulkan image with TRANSFER_SRC enabled.
    ///
    /// The driver checks the requested usage combination, extent and
    /// dedicated-import parameters against the actual Android buffer.
    /// No image is created, queue ownership changed, or pixels read.
    pub fn f16_transfer_source_eligible(&self, buffer: &HardwareBuffer) -> Result<bool, VulkanError> {
        match self.packed_binding_info(buffer, PixelFormat::RgbaF16, RGBA_FLOAT_16, SAMPLED | TRANSFER_SOURCE) {
            Ok(_) => Ok(true),
            Err(VulkanError::DeviceUnsupported { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn packed_binding_info(
        &self,
        buffer: &HardwareBuffer,
        pixel_format: PixelFormat,
        vk_format: u32,
        image_usage: u32,
    ) -> Result<(u64, u32), VulkanError> {
        let layout = buffer.layout();
        if !buffer.gpu_importable() || layout.format() != pixel_format {
            return Err(VulkanError::DeviceUnsupported { requires: "Vulkan import of this HardwareBuffer (it must be GPU-importable and in the requested format)" });
        }
        let external = ExternalImageInfo {
            stype: 1000071000,
            next: ptr::null(),
            handle_type: HANDLE_AHB,
        };
        let input = PhysicalImageFormat {
            stype: 1000059004,
            next: (&external as *const ExternalImageInfo).cast(),
            format: vk_format,
            kind: IMAGE_2D,
            tiling: 0,
            usage: image_usage,
            flags: 0,
        };
        let mut usage = AndroidUsage {
            stype: 1000129000,
            next: ptr::null_mut(),
            usage: 0,
        };
        let mut ep = ExternalImageProperties {
            stype: 1000071001,
            next: (&mut usage as *mut AndroidUsage).cast(),
            properties: ExternalMemoryProperties {
                features: 0,
                export_from_imported: 0,
                compatible: 0,
            },
        };
        let mut out = ImageFormat2 {
            stype: 1000059003,
            next: (&mut ep as *mut ExternalImageProperties).cast(),
            properties: ImageFormatProperties::default(),
        };
        let status = unsafe { (self.get_image_format)(self.physical, &input, &mut out) };
        if status == FORMAT_NOT_SUPPORTED {
            return Err(VulkanError::DeviceUnsupported { requires: "Vulkan import of this HardwareBuffer format and usage" });
        }
        check("vkGetPhysicalDeviceImageFormatProperties2 AHB", status)?;
        if ep.properties.features & IMPORTABLE == 0
            || ep.properties.compatible & HANDLE_AHB == 0
            || out.properties.max_extent.width < layout.width() as u32
            || out.properties.max_extent.height < layout.height() as u32
            || out.properties.max_extent.depth < 1
            || out.properties.max_mips == 0
            || out.properties.max_layers == 0
            || out.properties.samples & 1 == 0
            || buffer.usage_flags() & usage.usage != usage.usage
        {
            return Err(VulkanError::DeviceUnsupported { requires: "Vulkan import of this HardwareBuffer format and usage" });
        }
        let mut format = BufferFormatProperties {
            stype: 1000129002,
            next: ptr::null_mut(),
            format: 0,
            external_format: 0,
            features: 0,
            components: [0; 4],
            model: 0,
            range: 0,
            chroma_x: 0,
            chroma_y: 0,
        };
        let mut props = BufferProperties {
            stype: 1000129001,
            next: (&mut format as *mut BufferFormatProperties).cast(),
            allocation_size: 0,
            memory_types: 0,
        };
        let raw = self.device.as_ptr();
        check("vkGetAndroidHardwareBufferPropertiesANDROID", unsafe {
            (self.get_buffer)(raw, buffer.as_raw().as_ptr().cast_const(), &mut props)
        })?;
        if format.format != vk_format
            || format.features & SAMPLED_FEATURE == 0
            || props.allocation_size == 0
            || props.allocation_size > out.properties.max_resource
            || props.memory_types == 0
        {
            return Err(VulkanError::DeviceUnsupported { requires: "Vulkan import of this HardwareBuffer format and usage" });
        }
        Ok((props.allocation_size, props.memory_types))
    }

    unsafe fn bind_packed_color<'device, 'buffer>(
        &'device mut self,
        buffer: &'buffer mut HardwareBuffer,
        pixel_format: PixelFormat,
        vk_format: u32,
    ) -> Result<VulkanHardwareImage<'device, 'buffer>, VulkanError> {
        if self.active_image != null_non_dispatch() || self.active_memory != null_non_dispatch() {
            return Err(VulkanError::HardwareImageOutstanding);
        }
        let layout = buffer.layout();
        let allocation_size = self.install_packed_color(buffer, pixel_format, vk_format, SAMPLED)?;
        Ok(VulkanHardwareImage {
            device: self,
            allocation_size,
            dimensions: (layout.width(), layout.height()),
            pixel_format,
            _buffer: PhantomData,
        })
    }

    fn install_packed_color(
        &mut self,
        buffer: &HardwareBuffer,
        pixel_format: PixelFormat,
        vk_format: u32,
        usage_flags: u32,
    ) -> Result<u64, VulkanError> {
        if self.active_image != null_non_dispatch() || self.active_memory != null_non_dispatch() {
            return Err(VulkanError::HardwareImageOutstanding);
        }
        let result = self.install_new_packed_color(buffer, pixel_format, vk_format, usage_flags);
        if result.is_err() {
            self.reclaim_unclaimed_binding();
        }
        result
    }

    fn install_new_packed_color(
        &mut self,
        buffer: &HardwareBuffer,
        pixel_format: PixelFormat,
        vk_format: u32,
        usage_flags: u32,
    ) -> Result<u64, VulkanError> {
        let layout = buffer.layout();
        let (allocation_size, memory_types) =
            self.packed_binding_info(buffer, pixel_format, vk_format, usage_flags)?;
        let raw = self.device.as_ptr();
        let external_create = ExternalCreate {
            stype: 1000072001,
            next: ptr::null(),
            handles: HANDLE_AHB,
        };
        let create = ImageCreate {
            stype: 14,
            next: (&external_create as *const ExternalCreate).cast(),
            flags: 0,
            kind: IMAGE_2D,
            format: vk_format,
            extent: Extent {
                width: layout.width() as u32,
                height: layout.height() as u32,
                depth: 1,
            },
            mip_levels: 1,
            array_layers: 1,
            samples: 1,
            tiling: 0,
            usage: usage_flags,
            sharing: 0,
            queue_count: 0,
            queues: ptr::null(),
            initial_layout: 0,
        };
        let mut image = null_non_dispatch();
        check("vkCreateImage AHB", unsafe {
            vkCreateImage(raw, &create, ptr::null(), &mut image)
        })?;
        if image == null_non_dispatch() {
            return Err(VulkanError::NullResult);
        }
        self.active_image = image;
        // Vulkan forbids querying image memory requirements before a
        // hardware-buffer image is bound. Use actual AHB allocation size and
        // import-compatible memoryTypeBits with a dedicated image allocation.
        let dedicated = DedicatedAllocate {
            stype: 1000127001,
            next: ptr::null(),
            image,
            buffer: null_non_dispatch(),
        };
        let import = ImportBuffer {
            stype: 1000129003,
            next: (&dedicated as *const DedicatedAllocate).cast(),
            buffer: buffer.as_raw().as_ptr(),
        };
        let allocate = MemoryAllocate {
            stype: 5,
            next: (&import as *const ImportBuffer).cast(),
            size: allocation_size,
            memory_type: memory_types.trailing_zeros(),
        };
        let mut memory = null_non_dispatch();
        check("vkAllocateMemory dedicated AHB", unsafe {
            vkAllocateMemory(raw, &allocate, ptr::null(), &mut memory)
        })?;
        if memory == null_non_dispatch() {
            return Err(VulkanError::NullResult);
        }
        self.active_memory = memory;
        check("vkBindImageMemory AHB", unsafe {
            vkBindImageMemory(raw, image, memory, 0)
        })?;
        Ok(allocation_size)
    }
}

#[path = "vulkan_f16_roundtrip.rs"]
mod f16_roundtrip;
pub use f16_roundtrip::{NativeVulkanF16Transfer, VulkanF16TransferError};
