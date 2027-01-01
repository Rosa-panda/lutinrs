//! A private Vulkan RGBA8 image transfer, independent of Android imports.
use super::*;

const TRANSFER_SRC: u32 = 1;
const TRANSFER_DST_LAYOUT: u32 = 7;
const TRANSFER_SRC_LAYOUT: u32 = 6;
const TRANSFER_READ: u32 = 0x800;
const IGNORED_FAMILY: u32 = u32::MAX;

#[repr(C)]
struct ImageCreate {
    stype: u32,
    next: *const c_void,
    flags: u32,
    kind: u32,
    format: u32,
    extent: Extent,
    mips: u32,
    layers: u32,
    samples: u32,
    tiling: u32,
    usage: u32,
    sharing: u32,
    count: u32,
    families: *const u32,
    layout: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct ImageRange {
    aspect: u32,
    base_mip: u32,
    level_count: u32,
    base_layer: u32,
    layer_count: u32,
}
#[repr(C)]
struct ImageBarrier {
    stype: u32,
    next: *const c_void,
    from_access: u32,
    to_access: u32,
    old: u32,
    new: u32,
    from_family: u32,
    to_family: u32,
    image: NonDispatch,
    range: ImageRange,
}
#[repr(C)]
struct ImageLayers {
    aspect: u32,
    mip: u32,
    base_layer: u32,
    layer_count: u32,
}
#[repr(C)]
struct ImageCopy {
    buffer_offset: u64,
    row_length: u32,
    image_height: u32,
    layers: ImageLayers,
    image_offset: [i32; 3],
    extent: Extent,
}

#[link(name = "vulkan")]
unsafe extern "C" {
    fn vkCreateImage(
        device: Handle,
        info: *const ImageCreate,
        alloc: *const c_void,
        out: *mut NonDispatch,
    ) -> i32;
    fn vkDestroyImage(device: Handle, image: NonDispatch, alloc: *const c_void);
    fn vkGetImageMemoryRequirements(device: Handle, image: NonDispatch, info: *mut Requirements);
    fn vkBindImageMemory(
        device: Handle,
        image: NonDispatch,
        memory: NonDispatch,
        offset: u64,
    ) -> i32;
    fn vkCmdClearColorImage(
        command: Handle,
        image: NonDispatch,
        layout: u32,
        color: *const [f32; 4],
        count: u32,
        ranges: *const ImageRange,
    );
    fn vkCmdCopyImageToBuffer(
        command: Handle,
        image: NonDispatch,
        layout: u32,
        buffer: NonDispatch,
        count: u32,
        regions: *const ImageCopy,
    );
}

pub(in crate::native::vulkan) struct ImageTransfer {
    device: Handle,
    image: NonDispatch,
    memory: NonDispatch,
    extent: Extent,
}

impl ImageTransfer {
    pub(super) fn matches_extent(&self, width: u32, height: u32) -> bool {
        self.extent.width == width && self.extent.height == height
    }

    pub(super) fn new(
        device: Handle,
        physical: Handle,
        width: u32,
        height: u32,
    ) -> Result<Self, VulkanError> {
        let extent = Extent {
            width,
            height,
            depth: 1,
        };
        let create = ImageCreate {
            stype: 14,
            next: ptr::null(),
            flags: 0,
            kind: 1,
            format: 37,
            extent,
            mips: 1,
            layers: 1,
            samples: 1,
            tiling: 0,
            usage: TRANSFER_SRC | TRANSFER_DST,
            sharing: 0,
            count: 0,
            families: ptr::null(),
            layout: 0,
        };
        let mut result = Self {
            device,
            image: null_non_dispatch(),
            memory: null_non_dispatch(),
            extent,
        };
        let mut image = null_non_dispatch();
        let code = unsafe { vkCreateImage(device, &create, ptr::null(), &mut image) };
        if code == -11 {
            return Err(VulkanError::DeviceUnsupported { requires: "a Vulkan image of this format and size" });
        }
        check("vkCreateImage private RGBA8", code)?;
        if image == null_non_dispatch() {
            return Err(VulkanError::NullResult);
        }
        result.image = image;
        let mut requirements = Requirements::default();
        let mut properties = MemoryProperties::default();
        unsafe {
            vkGetImageMemoryRequirements(device, image, &mut requirements);
            vkGetPhysicalDeviceMemoryProperties(physical, &mut properties);
        }
        if requirements.size < u64::from(width) * u64::from(height) * 4
            || properties.type_count > 32
            || properties.heap_count > 16
        {
            return Err(VulkanError::ResourceLimit);
        }
        let kind = properties.types[..properties.type_count as usize]
            .iter()
            .enumerate()
            .filter(|(i, props)| {
                requirements.memory_types & (1 << i) != 0 && props.heap < properties.heap_count
            })
            .max_by_key(|(_, props)| props.flags & 1)
            .map(|(i, _)| i as u32)
            .ok_or(VulkanError::DeviceUnsupported { requires: "device-local Vulkan memory for this image" })?;
        let allocate = Allocate {
            stype: 5,
            next: ptr::null(),
            size: requirements.size,
            memory_type: kind,
        };
        let mut memory = null_non_dispatch();
        check("vkAllocateMemory private RGBA8", unsafe {
            vkAllocateMemory(device, &allocate, ptr::null(), &mut memory)
        })?;
        if memory == null_non_dispatch() {
            return Err(VulkanError::NullResult);
        }
        result.memory = memory;
        check("vkBindImageMemory private RGBA8", unsafe {
            vkBindImageMemory(device, image, memory, 0)
        })?;
        Ok(result)
    }

    pub(in crate::native::vulkan) fn record(
        &self,
        command: Handle,
        output: &Readback,
        rgba: [u8; 4],
    ) {
        let color = rgba.map(|sample| f32::from(sample) / 255.0);
        let range = ImageRange {
            aspect: 1,
            base_mip: 0,
            level_count: 1,
            base_layer: 0,
            layer_count: 1,
        };
        // Each submission clears every pixel; prior contents may be discarded.
        let acquire = ImageBarrier {
            stype: 45,
            next: ptr::null(),
            from_access: 0,
            to_access: TRANSFER_WRITE,
            old: 0,
            new: TRANSFER_DST_LAYOUT,
            from_family: IGNORED_FAMILY,
            to_family: IGNORED_FAMILY,
            image: self.image,
            range,
        };
        let read = ImageBarrier {
            from_access: TRANSFER_WRITE,
            to_access: TRANSFER_READ,
            old: TRANSFER_DST_LAYOUT,
            new: TRANSFER_SRC_LAYOUT,
            ..acquire
        };
        let region = ImageCopy {
            buffer_offset: 0,
            row_length: 0,
            image_height: 0,
            layers: ImageLayers {
                aspect: 1,
                mip: 0,
                base_layer: 0,
                layer_count: 1,
            },
            image_offset: [0; 3],
            extent: self.extent,
        };
        unsafe {
            vkCmdPipelineBarrier(
                command,
                1,
                TRANSFER_STAGE,
                0,
                0,
                ptr::null(),
                0,
                ptr::null(),
                1,
                &acquire as *const ImageBarrier as *const c_void,
            );
            vkCmdClearColorImage(command, self.image, TRANSFER_DST_LAYOUT, &color, 1, &range);
            vkCmdPipelineBarrier(
                command,
                TRANSFER_STAGE,
                TRANSFER_STAGE,
                0,
                0,
                ptr::null(),
                0,
                ptr::null(),
                1,
                &read as *const ImageBarrier as *const c_void,
            );
            vkCmdCopyImageToBuffer(
                command,
                self.image,
                TRANSFER_SRC_LAYOUT,
                output.buffer,
                1,
                &region,
            );
        }
        Readback::record_host_visibility(command);
    }
}

impl Drop for ImageTransfer {
    fn drop(&mut self) {
        unsafe {
            if self.image != null_non_dispatch() {
                vkDestroyImage(self.device, self.image, ptr::null());
            }
            if self.memory != null_non_dispatch() {
                vkFreeMemory(self.device, self.memory, ptr::null());
            }
        }
    }
}

const LAYOUT_GENERAL: u32 = 1;
const QUEUE_FAMILY_FOREIGN: u32 = !2;
const TOP_OF_PIPE: u32 = 1;
const BOTTOM_OF_PIPE: u32 = 0x2000;
const ALL_COMMANDS: u32 = 0x10000;
const MEMORY_WRITE: u32 = 0x10000;

fn color_range() -> ImageRange {
    ImageRange { aspect: 1, base_mip: 0, level_count: 1, base_layer: 0, layer_count: 1 }
}
fn image_barrier(command: Handle, stages: (u32, u32), barrier: &ImageBarrier) {
    unsafe {
        vkCmdPipelineBarrier(command, stages.0, stages.1, 0, 0, ptr::null(),
            0, ptr::null(), 1, (barrier as *const ImageBarrier).cast());
    }
}

pub(in crate::native::vulkan) fn release_uninitialized_image(
    command: Handle, image: NonDispatch, family: u32,
) {
    let initial = ImageBarrier {
        stype: 45, next: ptr::null(), from_access: 0, to_access: 0,
        old: 0, new: LAYOUT_GENERAL, from_family: QUEUE_FAMILY_FOREIGN,
        to_family: family, image, range: color_range(),
    };
    image_barrier(command, (TOP_OF_PIPE, ALL_COMMANDS), &initial);
    let release = ImageBarrier {
        from_access: MEMORY_WRITE, to_access: 0,
        old: LAYOUT_GENERAL, new: LAYOUT_GENERAL, from_family: family,
        to_family: QUEUE_FAMILY_FOREIGN, ..initial
    };
    image_barrier(command, (ALL_COMMANDS, BOTTOM_OF_PIPE), &release);
}

pub(in crate::native::vulkan) fn copy_foreign_f16_image(
    command: Handle, image: NonDispatch, family: u32, offset: [i32; 3], extent: Extent, output: &Readback,
) {
    let acquire = ImageBarrier {
        stype: 45, next: ptr::null(), from_access: 0, to_access: TRANSFER_READ,
        old: LAYOUT_GENERAL, new: TRANSFER_SRC_LAYOUT, from_family: QUEUE_FAMILY_FOREIGN,
        to_family: family, image, range: color_range(),
    };
    image_barrier(command, (TOP_OF_PIPE, TRANSFER_STAGE), &acquire);
    let copy = ImageCopy {
        buffer_offset: 0, row_length: 0, image_height: 0,
        layers: ImageLayers { aspect: 1, mip: 0, base_layer: 0, layer_count: 1 },
        image_offset: offset, extent,
    };
    unsafe {
        vkCmdCopyImageToBuffer(command, image, TRANSFER_SRC_LAYOUT, output.buffer, 1, &copy);
    }
    let release = ImageBarrier {
        from_access: TRANSFER_READ, to_access: 0,
        old: TRANSFER_SRC_LAYOUT, new: LAYOUT_GENERAL, from_family: family,
        to_family: QUEUE_FAMILY_FOREIGN, ..acquire
    };
    image_barrier(command, (TRANSFER_STAGE, BOTTOM_OF_PIPE), &release);
    Readback::record_host_visibility(command);
}
