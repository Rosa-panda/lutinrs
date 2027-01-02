//! Minimal Vulkan buffer allocation and coherent host mapping, no GPU submission.
use super::{result, Allocator, Handle, Library, DeviceRef, VkVoidFunction};
use crate::GpuError;
use std::ffi::c_void;
use std::ptr::{self, NonNull};

// Vulkan non-dispatchable handles have a 64-bit ABI on all supported targets.
// On 64-bit systems the corresponding opaque C pointer has the same ABI;
// on 32-bit systems the Vulkan C header defines a uint64_t handle.
#[cfg(target_pointer_width = "64")]
pub(super) type Resource = *mut c_void;
#[cfg(not(target_pointer_width = "64"))]
pub(super) type Resource = u64;
#[cfg(target_pointer_width = "64")]
pub(super) const NULL_RESOURCE: Resource = ptr::null_mut();
#[cfg(not(target_pointer_width = "64"))]
pub(super) const NULL_RESOURCE: Resource = 0;

pub(super) type DestroyResource = unsafe extern "system" fn(Handle, Resource, Allocator);
type CreateBuffer = unsafe extern "system" fn(Handle, *const BufferCreateInfo, Allocator, *mut Resource) -> i32;
type GetRequirements = unsafe extern "system" fn(Handle, Resource, *mut MemoryRequirements);
type GetMemoryProperties = unsafe extern "system" fn(Handle, *mut MemoryProperties);
type AllocateMemory = unsafe extern "system" fn(Handle, *const MemoryAllocateInfo, Allocator, *mut Resource) -> i32;
type BindBufferMemory = unsafe extern "system" fn(Handle, Resource, Resource, u64) -> i32;
type MapMemory = unsafe extern "system" fn(Handle, Resource, u64, u64, u32, *mut *mut c_void) -> i32;
pub(super) type UnmapMemory = unsafe extern "system" fn(Handle, Resource);

#[repr(C)]
struct BufferCreateInfo {
    s_type: i32,
    p_next: *const c_void,
    flags: u32,
    size: u64,
    usage: u32,
    sharing_mode: i32,
    queue_family_index_count: u32,
    queue_family_indices: *const u32,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct MemoryRequirements {
    pub(super) size: u64,
    pub(super) alignment: u64,
    pub(super) memory_type_bits: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MemoryType {
    property_flags: u32,
    heap_index: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MemoryHeap {
    size: u64,
    flags: u32,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct MemoryProperties {
    memory_type_count: u32,
    memory_types: [MemoryType; 32],
    memory_heap_count: u32,
    memory_heaps: [MemoryHeap; 16],
}

#[repr(C)]
pub(super) struct MemoryAllocateInfo {
    pub(super) s_type: i32,
    pub(super) p_next: *const c_void,
    pub(super) allocation_size: u64,
    pub(super) memory_type_index: u32,
}

// The temporary native resource never outlives its borrowed device.
pub(super) struct OwnedResource<'a> {
    pub(super) handle: Resource,
    destroy: DestroyResource,
    device: DeviceRef<'a>,
}

impl<'a> OwnedResource<'a> {
    pub(super) fn new(handle: Resource, destroy: DestroyResource, device: DeviceRef<'a>, command: &'static str) -> Result<Self, GpuError> {
        if handle == NULL_RESOURCE { return Err(GpuError::InvalidNativeHandle(command)); }
        Ok(Self { handle, destroy, device })
    }

    pub(super) fn into_raw(self) -> RawResource {
        let owner = RawResource { handle: self.handle, destroy: self.destroy };
        std::mem::forget(self);
        owner
    }
}

pub(super) struct RawResource { pub(super) handle: Resource, destroy: DestroyResource }
impl RawResource {
    /// SAFETY: caller owns this native resource, no pending work uses it, and
    /// the owning context keeps its device and loader alive.
    pub(super) unsafe fn release(self, device: Handle) {
        unsafe { (self.destroy)(device, self.handle, ptr::null()) };
    }
}

impl Drop for OwnedResource<'_> {
    fn drop(&mut self) {
        // SAFETY: resource is uniquely owned and never submitted, or completed;
        // borrowed device remains live and uses the default allocator.
        unsafe { (self.destroy)(self.device.as_ptr(), self.handle, ptr::null()) };
    }
}

pub(super) struct BufferAllocation<'a> {
    // Rust drops fields in declaration order, so the bound buffer is destroyed
    // before freeing its backing memory.
    pub(super) buffer: OwnedResource<'a>,
    pub(super) memory: OwnedResource<'a>,
    pub(super) memory_flags:u32,
    size: u64,
}

pub(super) struct Mapping<'a, 'b> {
    memory: &'a OwnedResource<'b>,
    unmap: UnmapMemory,
    pub(super) ptr: NonNull<u8>,
}

impl Mapping<'_, '_> {
    /// Transfer the active map to a persistent owner which will unmap exactly
    /// once before freeing its allocation.
    pub(super) fn into_raw(self) -> (NonNull<u8>, UnmapMemory) {
        let result = (self.ptr, self.unmap);
        std::mem::forget(self);
        result
    }
}
impl Drop for Mapping<'_, '_> {
    fn drop(&mut self) {
        // SAFETY: this guard represents an active mapping of the borrowed
        // memory, and no GPU work is pending on it.
        unsafe { (self.unmap)(self.memory.device.as_ptr(), self.memory.handle) };
    }
}

const HOST_VISIBLE_COHERENT: u32 = 0x2 | 0x4;
pub(super) const MAX_ALLOCATION: u64 = 16 * 1024 * 1024;

fn choose_memory_type(properties: &MemoryProperties, bits: u32, size: u64) -> Result<u32, GpuError> {
    if properties.memory_type_count > 32 || properties.memory_heap_count > 16 { return Err(GpuError::EnumerationLimit); }
    choose_type(properties, bits, size, HOST_VISIBLE_COHERENT).ok_or(GpuError::NoCoherentHostMemory)
}

fn choose_type(properties: &MemoryProperties, bits: u32, size: u64, required_flags: u32) -> Option<u32> {
    choose_type_without(properties,bits,size,required_flags,0)
}
fn choose_type_without(properties:&MemoryProperties,bits:u32,size:u64,required_flags:u32,forbidden_flags:u32)->Option<u32>{
    if properties.memory_type_count > 32 || properties.memory_heap_count > 16 {
        return None;
    }
    for index in 0..properties.memory_type_count {
        if bits & (1 << index) == 0 { continue; }
        let ty = properties.memory_types[index as usize];
        if ty.property_flags & !0xf != 0 { continue; } // avoid lazy, protected, and optional memory features
        if ty.heap_index >= properties.memory_heap_count { return None; }
        let heap = properties.memory_heaps[ty.heap_index as usize];
        if ty.property_flags & required_flags == required_flags && ty.property_flags&forbidden_flags==0 && heap.size >= size {
            return Some(index);
        }
    }
    None
}

pub(super) fn allocate_buffer<'a>(library: &Library, physical: Handle, device: DeviceRef<'a>, size: u64) -> Result<BufferAllocation<'a>, GpuError> {
    allocate_buffer_with_usage(library, physical, device, size, 1 | 2)
}

pub(super) fn allocate_buffer_with_usage<'a>(library: &Library, physical: Handle, device: DeviceRef<'a>, size: u64, usage: u32) -> Result<BufferAllocation<'a>, GpuError> {
    allocate_buffer_with_limit(library, physical, device, size, usage, MAX_ALLOCATION)
}

pub(super) fn allocate_buffer_with_limit<'a>(library: &Library, physical: Handle, device: DeviceRef<'a>, size: u64, usage: u32, limit: u64) -> Result<BufferAllocation<'a>, GpuError> {
    allocate_buffer_config(library, physical, device, size, usage, limit,MemoryPolicy::Host(crate::native_device::HostBufferPreference::Default))
}
pub(super) fn allocate_device_buffer<'a>(library: &Library, physical: Handle, device: DeviceRef<'a>, size: u64, usage: u32) -> Result<BufferAllocation<'a>, GpuError> {
    allocate_buffer_config(library, physical, device, size, usage, u64::MAX,MemoryPolicy::DeviceLocal)
}
pub(super) fn allocate_host_buffer_preferred<'a>(library:&Library,physical:Handle,device:DeviceRef<'a>,size:u64,usage:u32,limit:u64,preference:crate::native_device::HostBufferPreference)->Result<BufferAllocation<'a>,GpuError>{
    allocate_buffer_config(library,physical,device,size,usage,limit,MemoryPolicy::Host(preference))
}
enum MemoryPolicy{DeviceLocal,Host(crate::native_device::HostBufferPreference)}
fn allocate_buffer_config<'a>(library: &Library, physical: Handle, device: DeviceRef<'a>, size: u64, usage: u32, limit: u64, policy:MemoryPolicy) -> Result<BufferAllocation<'a>, GpuError> {
    let create = direct_command!(library, c"vkCreateBuffer", "vkCreateBuffer", CreateBuffer);
    let destroy = direct_command!(library, c"vkDestroyBuffer", "vkDestroyBuffer", DestroyResource);
    let requirements = direct_command!(library, c"vkGetBufferMemoryRequirements", "vkGetBufferMemoryRequirements", GetRequirements);
    let memory_properties = direct_command!(library, c"vkGetPhysicalDeviceMemoryProperties", "vkGetPhysicalDeviceMemoryProperties", GetMemoryProperties);
    let allocate = direct_command!(library, c"vkAllocateMemory", "vkAllocateMemory", AllocateMemory);
    let free = direct_command!(library, c"vkFreeMemory", "vkFreeMemory", DestroyResource);
    let bind = direct_command!(library, c"vkBindBufferMemory", "vkBindBufferMemory", BindBufferMemory);
    let buffer_info = BufferCreateInfo {
        s_type: 12, p_next: ptr::null(), flags: 0, size, usage,
        sharing_mode: 0, queue_family_index_count: 0, queue_family_indices: ptr::null(),
    };
    let mut buffer = NULL_RESOURCE;
    // SAFETY: valid device, nonzero bounded size, ordinary transfer usages,
    // exclusive queue ownership, default allocator and writable handle output.
    result(unsafe { create(device.as_ptr(), &buffer_info, ptr::null(), &mut buffer) })?;
    let buffer = OwnedResource::new(buffer, destroy, device, "vkCreateBuffer")?;

    let mut required = MemoryRequirements::default();
    // SAFETY: live device and buffer, writable exact Vulkan structure.
    unsafe { requirements(device.as_ptr(), buffer.handle, &mut required) };
    if required.size < size || required.size > limit || required.alignment == 0 {
        return Err(GpuError::InvalidDescriptor("native buffer allocation requirements outside probe bounds"));
    }
    let mut properties = MemoryProperties::default();
    // SAFETY: physical device belongs to the live instance; exact writable C structure.
    unsafe { memory_properties(physical, &mut properties) };
    let ty = match policy{
        MemoryPolicy::DeviceLocal=>choose_type(&properties,required.memory_type_bits,required.size,1).ok_or(GpuError::InvalidDescriptor("no compatible device-local buffer memory"))?,
        MemoryPolicy::Host(preference)=>{
        use crate::native_device::HostBufferPreference;
        let preferred=match preference{
            HostBufferPreference::Default=>None,
            HostBufferPreference::PreferReadCached=>choose_type(&properties,required.memory_type_bits,required.size,HOST_VISIBLE_COHERENT|0x8),
            HostBufferPreference::PreferUpload=>choose_type_without(&properties,required.memory_type_bits,required.size,HOST_VISIBLE_COHERENT,0x8),
        };
        match preferred{Some(index)=>index,None=>choose_memory_type(&properties,required.memory_type_bits,required.size)?}
        }
    };
    let allocation = MemoryAllocateInfo {
        s_type: 5, p_next: ptr::null(), allocation_size: required.size, memory_type_index: ty,
    };
    let mut memory = NULL_RESOURCE;
    // SAFETY: selected supported type with sufficient reported heap size;
    // Vulkan still reports its own allocation failure if necessary.
    result(unsafe { allocate(device.as_ptr(), &allocation, ptr::null(), &mut memory) })?;
    let memory = OwnedResource::new(memory, free, device, "vkAllocateMemory")?;
    // SAFETY: allocation meets selected buffer requirements; zero offset is
    // aligned, no external/dedicated extensions used, and binding is once-only.
    result(unsafe { bind(device.as_ptr(), buffer.handle, memory.handle, 0) })?;
    Ok(BufferAllocation { buffer, memory, memory_flags:properties.memory_types[ty as usize].property_flags,size })
}

pub(super) fn map_buffer<'a, 'b>(library: &Library, allocation: &'a BufferAllocation<'b>, size: u64) -> Result<Mapping<'a, 'b>, GpuError> {
    if size == 0 || size > allocation.size { return Err(GpuError::InvalidDescriptor("mapped buffer range outside allocation")); }
    let map = direct_command!(library, c"vkMapMemory", "vkMapMemory", MapMemory);
    let unmap = direct_command!(library, c"vkUnmapMemory", "vkUnmapMemory", UnmapMemory);
    let device = allocation.memory.device;
    let mut mapped = ptr::null_mut();
    // SAFETY: selected host-visible memory, mapped range in bounds, never
    // mapped previously, no GPU work is pending.
    result(unsafe { map(device.as_ptr(), allocation.memory.handle, 0, size, 0, &mut mapped) })?;
    // A successful native map must return a valid pointer; unmap even if a
    // nonconforming loader reports success with a null pointer.
    let Some(mapped) = NonNull::new(mapped.cast::<u8>()) else {
        // SAFETY: successful map operation was returned by the implementation.
        unsafe { unmap(device.as_ptr(), allocation.memory.handle) };
        return Err(GpuError::InvalidNativeHandle("vkMapMemory"));
    };
    Ok(Mapping { memory: &allocation.memory, unmap, ptr: mapped })
}

pub(super) fn roundtrip(library: &Library, physical: Handle, device: DeviceRef<'_>, bytes: &[u8]) -> Result<(), GpuError> {
    let allocation = allocate_buffer(library, physical, device, bytes.len() as u64)?;
    let mapping = map_buffer(library, &allocation, bytes.len() as u64)?;
    // SAFETY: nonoverlapping, ordinary RAM mapping of at least bytes.len()
    // writable bytes; caller data is borrowed and not mutated.
    unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), mapping.ptr.as_ptr(), bytes.len()) };
    // SAFETY: those exact bytes were initialized above, no GPU commands exist,
    // host access is coherent, and the guard keeps the mapping alive.
    let copied = unsafe { std::slice::from_raw_parts(mapping.ptr.as_ptr(), bytes.len()) };
    if copied != bytes { return Err(GpuError::BufferRoundtripMismatch); }
    Ok(())
}

pub(super) fn image_memory_type(properties: &MemoryProperties, bits: u32, size: u64) -> Result<u32, GpuError> {
    if properties.memory_type_count > 32 || properties.memory_heap_count > 16 { return Err(GpuError::EnumerationLimit); }
    choose_type(properties, bits, size, 1 /* DEVICE_LOCAL */)
        .or_else(|| choose_type(properties, bits, size, 0))
        .ok_or(GpuError::InvalidDescriptor("image has no compatible memory type"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_memory_type_selection() {
        let mut props = MemoryProperties { memory_type_count: 3, memory_heap_count: 1, ..Default::default() };
        props.memory_heaps[0].size = 1024;
        props.memory_types[0].property_flags = 2;
        props.memory_types[1].property_flags = HOST_VISIBLE_COHERENT;
        props.memory_types[2].property_flags = HOST_VISIBLE_COHERENT;
        assert_eq!(choose_memory_type(&props, 7, 1024), Ok(1));
        assert_eq!(choose_memory_type(&props, 4, 1024), Ok(2));
        assert_eq!(choose_memory_type(&props, 1, 1024), Err(GpuError::NoCoherentHostMemory));
        assert_eq!(choose_memory_type(&props, 7, 1025), Err(GpuError::NoCoherentHostMemory));
        props.memory_type_count = 33;
        assert_eq!(choose_memory_type(&props, 7, 1), Err(GpuError::EnumerationLimit));
    }
}
