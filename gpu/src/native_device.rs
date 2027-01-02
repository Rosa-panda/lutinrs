//! Concrete persistent native resource foundation.
//! Currently Metal owns device/queue, shared buffers, private 2D textures,
//! views, samplers and MSL libraries; Vulkan owns a persistent device/queue,
//! coherent mapped buffers, textures/views, samplers and SPIR-V modules.
//! A synchronous copy path submits real native commands; general retained encoder/pipeline submission remains pending.
use crate::{Backend, BufferDescriptor, BufferUsage, GpuError, TextureDescriptor, TextureUsage};
use crate::api::{SamplerDescriptor, ShaderSource, TextureViewDescriptor, DrawRange, IndexFormat};
use crate::render_plan::{GraphRenderDescriptor, RenderPlan};
use std::{rc::Rc, cell::RefCell};
type ComputeCountCache = Rc<RefCell<Option<Rc<NativeBuffer>>>>;

#[derive(Clone)]
pub struct NativeDevice {
    backend: Backend,
    compute_count: ComputeCountCache,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    metal: crate::metal::PersistentDevice,
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    vulkan: crate::loader::PersistentDevice,
}

 
/// Read-only Vulkan core device capability limits, not the bridge's smaller
/// portable admission caps. Driver identity and cache UUID are not exposed.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct VulkanDeviceLimits{
    pub max_image_dimensions:[u32;4],pub max_image_array_layers:u32,
    pub max_uniform_buffer_range:u32,pub max_storage_buffer_range:u32,pub max_bound_descriptor_sets:u32,
    pub max_per_stage_storage_buffers:u32,pub max_per_stage_sampled_images:u32,
    pub max_per_stage_samplers:u32,pub max_per_stage_uniform_buffers:u32,pub max_per_stage_storage_images:u32,pub max_per_stage_resources:u32,
    pub max_descriptor_set_samplers:u32,pub max_descriptor_set_uniform_buffers:u32,pub max_descriptor_set_storage_buffers:u32,
    pub max_descriptor_set_sampled_images:u32,pub max_descriptor_set_storage_images:u32,
    pub max_vertex_attributes:u32,pub max_vertex_bindings:u32,pub max_vertex_stride:u32,pub max_vertex_attribute_offset:u32,pub max_fragment_color_outputs:u32,
    pub max_compute_workgroups:[u32;3],pub max_compute_workgroup_size:[u32;3],pub max_compute_invocations:u32,pub max_compute_shared_memory:u32,
    pub max_draw_indirect_count:u32,pub max_draw_indexed_index_value:u32,
    pub max_framebuffer_extent:[u32;3],pub max_color_attachments:u32,
    pub framebuffer_color_sample_counts:u32,pub framebuffer_depth_sample_counts:u32,pub framebuffer_stencil_sample_counts:u32,
    pub sampled_image_color_sample_counts:u32,pub sampled_image_depth_sample_counts:u32,
    pub min_uniform_buffer_offset_alignment:u64,pub min_storage_buffer_offset_alignment:u64,
    pub optimal_buffer_copy_offset_alignment:u64,pub optimal_buffer_copy_row_pitch_alignment:u64,
    pub non_coherent_atom_size:u64,pub max_sampler_anisotropy:f32,pub timestamp_period_ns:Option<f32>,
}

/// Actual optional Apple GPU scalar capability limits. None is a missing
/// native selector, not a reported zero or inferred hardware capability.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct MetalDeviceLimits{
    pub max_buffer_length:Option<u64>,
    pub max_threadgroup_memory_length:Option<u64>,
    pub recommended_working_set_size:Option<u64>,
    pub read_write_texture_tier:Option<u32>,
    pub argument_buffers_tier:Option<u32>,
    pub has_unified_memory:Option<bool>,
}

/// Actual native GPU timestamp interval when explicitly requested.
/// Vulkan values remain raw modular ticks; no nanosecond conversion or
/// guarantee about multiple counter wraps without a timestamp period.
#[derive(Clone,Copy,Debug,PartialEq)]
pub enum NativeGpuTiming{VulkanTicks{modular_ticks:u64,valid_bits:u32},MetalSeconds(f64)}
/// Native fence ticket retaining both resources and owner. Drop establishes
/// completion or quarantines the device instead of freeing in-use objects.
#[must_use = "dropping an unfinished submission may wait for completion"]
pub struct NativeBufferCopySubmission{
    _private:std::marker::PhantomData<Rc<()>>,
    #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
    native:crate::loader::PersistentBufferCopySubmission,
    #[cfg(any(target_os="macos",target_os="ios"))]
    native:crate::metal::PersistentBufferCopySubmission,
}
/// Completion ticket also used by ordered fill/copy batches.
pub type NativeBufferSubmission=NativeBufferCopySubmission;
impl NativeBufferCopySubmission{
    pub fn poll(&mut self)->Result<bool,GpuError>{self.wait(0)}
    /// Available after a profiled ticket completes; timing errors are distinct
    /// from operation completion. None means no timing result yet/requested.
    pub fn gpu_timing(&self)->Option<Result<NativeGpuTiming,GpuError>>{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios"))]
        {self.native.gpu_timing()}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {None}
    }
    /// Wait up to timeout_ns nanoseconds; false means still busy, not failure.
    pub fn wait(&mut self,timeout_ns:u64)->Result<bool,GpuError>{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios"))]
        {self.native.wait(timeout_ns)}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {let _=timeout_ns;Err(GpuError::NotImplemented(crate::Backend::Metal))}
    }
}

/// Device-owned native pipeline cache status. Cache presence is not an
/// assertion of a driver cache hit or a measured timing improvement.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum NativePipelineCacheStatus{Unsupported,NotCreated,Available,Unavailable}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BufferPlacement { #[default] HostVisible, DeviceLocal }

/// Explicit host-visible allocation preference. Default preserves existing
/// behavior; preferred caching is advisory on Vulkan and native cache mode
/// is selected at creation on Metal.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum HostBufferPreference{#[default]Default,PreferReadCached,PreferUpload}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum HostBufferCacheMode{VulkanCoherentCached,VulkanCoherentUncached,MetalDefaultCache,MetalWriteCombined,Unknown}
pub struct HostBufferAllocation{pub buffer:NativeBuffer,pub cache_mode:HostBufferCacheMode}

#[derive(Clone)]
pub struct NativeBuffer {
    backend: Backend,
    descriptor: BufferDescriptor,
    placement: BufferPlacement,
    immutable_indices: Option<Rc<crate::render_plan::ImmutableIndexData>>,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    metal: Rc<crate::metal::PersistentResource>,
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    vulkan: Rc<crate::loader::PersistentBuffer>,
}

/// Generation-like monotonically issued token into an app-owned buffer arena.
/// The token is checked by every slice read/write/release operation.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct ArenaBufferSlice{arena:u64,ticket:u64,offset:u64,size:u64}
impl ArenaBufferSlice{pub const fn offset(self)->u64{self.offset}pub const fn size(self)->u64{self.size}}

/// Explicit suballocation of one ordinary native mutable graphics buffer.
/// No raw/native addresses are exposed; free spans merge on return. Slice
/// metadata is not a sandbox for arbitrary external binding ranges.
pub struct NativeBufferArena{
    id:u64,next_ticket:u64,buffer:NativeBuffer,
    free:std::collections::BTreeMap<u64,u64>,
    live:std::collections::BTreeMap<u64,(u64,u64)>,
}
static NEXT_BUFFER_ARENA:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
impl NativeBufferArena{
    pub fn buffer(&self)->&NativeBuffer{&self.buffer}
    pub fn available_bytes(&self)->u64{self.free.values().sum()}
    pub fn live_count(&self)->usize{self.live.len()}
    fn validate_slice(&self,slice:ArenaBufferSlice)->Result<(),GpuError>{
        if slice.arena!=self.id||self.live.get(&slice.offset)!=Some(&(slice.ticket,slice.size)){return Err(GpuError::InvalidDescriptor("stale or foreign arena slice"));}Ok(())
    }
    /// Metadata-only allocation; a recycled span must be overwritten before use.
    /// Use NativeDevice::allocate_zeroed_arena_slice when explicit zero is needed.
    pub fn allocate(&mut self,size:u64,alignment:u64)->Result<ArenaBufferSlice,GpuError>{
        if size==0||!size.is_multiple_of(4)||!(4..=4096).contains(&alignment)||!alignment.is_power_of_two()||self.live.len()>=4096{return Err(GpuError::InvalidDescriptor("arena slice requires nonempty aligned bytes and bounded live count"));}
        let (start,span,offset)=self.free.iter().find_map(|(&start,&span)|{
            let offset=start.checked_add(alignment-1)?&!(alignment-1);
            (offset.checked_add(size)?<=start.checked_add(span)?).then_some((start,span,offset))
        }).ok_or(GpuError::InvalidDescriptor("arena has no sufficiently large aligned span"))?;
        let ticket=self.next_ticket;self.next_ticket=self.next_ticket.checked_add(1).ok_or(GpuError::SizeOverflow)?;
        self.free.remove(&start);if offset>start{self.free.insert(start,offset-start);}
        let end=offset+size;let span_end=start+span;if end<span_end{self.free.insert(end,span_end-end);}
        self.live.insert(offset,(ticket,size));Ok(ArenaBufferSlice{arena:self.id,ticket,offset,size})
    }
    /// Release exact live token, coalescing adjacent free spans.
    pub fn release(&mut self,slice:ArenaBufferSlice)->Result<(),GpuError>{
        self.validate_slice(slice)?;self.live.remove(&slice.offset);
        let mut start=slice.offset;let mut end=slice.offset+slice.size;
        if let Some((&prior,&length))=self.free.range(..start).next_back(){if prior+length==start{self.free.remove(&prior);start=prior;}}
        if let Some(&length)=self.free.get(&end){self.free.remove(&end);end+=length;}
        self.free.insert(start,end-start);Ok(())
    }
    pub fn slice_range(&self,slice:ArenaBufferSlice)->Result<(u64,u64),GpuError>{self.validate_slice(slice)?;Ok((slice.offset,slice.size))}
}

/// Bounded explicit pool of mutable native graphics buffers. Exclusive
/// returned buffers are reinitialized to zero before reuse; immutable index
/// buffers and shared handles never enter the pool.
pub struct NativeBufferPool{entries:Vec<(NativeBuffer,u64)>,maximum_entries:usize,maximum_bytes:u64,cached_bytes:u64}
impl NativeBufferPool{
    pub fn new(maximum_entries:usize,maximum_bytes:u64)->Result<Self,GpuError>{
        if !(1..=128).contains(&maximum_entries)||maximum_bytes==0||maximum_bytes>512*1024*1024{return Err(GpuError::InvalidDescriptor("buffer pool requires bounded count and bytes"));}
        Ok(Self{entries:Vec::new(),maximum_entries,maximum_bytes,cached_bytes:0})
    }
    pub fn cached_count(&self)->usize{self.entries.len()}
    pub const fn cached_bytes(&self)->u64{self.cached_bytes}
    pub fn clear(&mut self){self.entries.clear();self.cached_bytes=0;}
}

#[derive(Clone)]
pub struct NativeTexture {
    backend: Backend,
    descriptor: TextureDescriptor,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    metal: Rc<crate::metal::PersistentResource>,
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    vulkan: Rc<crate::loader::PersistentTexture>,
}

/// Bounded explicit pool of exclusively returned owned native textures.
/// Cached contents are discarded logically, not securely zeroed. Owners
/// remain distinct and the logical byte budget is not actual allocation size.
pub struct NativeTexturePool{entries:Vec<(NativeTexture,u64)>,maximum_entries:usize,maximum_logical_bytes:u64,cached_logical_bytes:u64}
impl NativeTexturePool{
    pub fn new(maximum_entries:usize,maximum_logical_bytes:u64)->Result<Self,GpuError>{
        if !(1..=128).contains(&maximum_entries)||maximum_logical_bytes==0||maximum_logical_bytes>512*1024*1024{return Err(GpuError::InvalidDescriptor("texture pool requires bounded count and logical bytes"));}
        Ok(Self{entries:Vec::new(),maximum_entries,maximum_logical_bytes,cached_logical_bytes:0})
    }
    pub fn cached_count(&self)->usize{self.entries.len()}
    pub const fn cached_logical_bytes(&self)->u64{self.cached_logical_bytes}
    pub fn clear(&mut self){self.entries.clear();self.cached_logical_bytes=0;}
}

#[derive(Clone)]
pub struct NativeTextureView {
    backend: Backend,
    descriptor: TextureViewDescriptor,
    swizzle:crate::image::ViewSwizzle,
    format:crate::TextureFormat,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    metal: Rc<crate::metal::PersistentResource>,
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    vulkan: Rc<crate::loader::PersistentResource>,
    // Drop the native view before releasing its parent texture owner.
    texture: NativeTexture,
}

/// Owned multidimensional sampled/transfer color image (no raw handles).
#[derive(Clone)]
pub struct NativeImage {
    backend: Backend,
    descriptor: crate::image::ImageDescriptor,
    initialized: Rc<Vec<std::cell::Cell<bool>>>,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    metal: Rc<crate::metal::PersistentResource>,
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    vulkan: Rc<crate::loader::ShapedImage>,
}
impl NativeImage {
    pub const fn backend(&self) -> Backend { self.backend }
    pub const fn descriptor(&self) -> crate::image::ImageDescriptor { self.descriptor }
}

/// Bounded cache of exact app-owned native shaped resources. Contents are
/// discarded logically on exclusive return; the byte budget is logical.
pub struct NativeImagePool{entries:Vec<(NativeImage,u64)>,maximum_entries:usize,maximum_logical_bytes:u64,cached_logical_bytes:u64}
impl NativeImagePool{
    pub fn new(maximum_entries:usize,maximum_logical_bytes:u64)->Result<Self,GpuError>{
        if !(1..=128).contains(&maximum_entries)||maximum_logical_bytes==0||maximum_logical_bytes>512*1024*1024{return Err(GpuError::InvalidDescriptor("image pool requires bounded count and logical bytes"));}
        Ok(Self{entries:Vec::new(),maximum_entries,maximum_logical_bytes,cached_logical_bytes:0})
    }
    pub fn cached_count(&self)->usize{self.entries.len()}
    pub const fn cached_logical_bytes(&self)->u64{self.cached_logical_bytes}
    pub fn clear(&mut self){self.entries.clear();self.cached_logical_bytes=0;}
}

/// Native descriptor report; no allocation is performed and free device memory
/// or successful later creation is not guaranteed by this report.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct NativeImageLimits{pub maximum_extent:[u32;3],pub maximum_mips:u32,pub maximum_layers:u32,pub sample_count_mask:u32,pub maximum_resource_bytes:u64}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum NativeImageConfigurationSupport{Reported(NativeImageLimits),Unsupported,Unconfirmed}
/// Native optimal-tiling format feature report. Individual flags alone do not
/// guarantee a specific image configuration or enabled shader feature.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct NativeFormatFeatures{pub sampled:bool,pub linear_filter:bool,pub storage:bool,pub color_attachment:bool,pub color_blend:bool,pub depth_stencil_attachment:bool,pub blit_source:bool,pub blit_destination:bool}


#[derive(Clone)]
pub struct NativeImageView {
    // Native view drops before its retained parent image.
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    _metal: Rc<crate::metal::PersistentResource>,
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    _vulkan: Rc<crate::loader::ShapedView>,
    image: NativeImage,
    descriptor: crate::image::ImageViewDescriptor,
    format: crate::image::ImageFormat,
    swizzle: crate::image::ViewSwizzle,
}
impl NativeImageView {
    pub const fn descriptor(&self) -> crate::image::ImageViewDescriptor { self.descriptor }
    pub const fn format(&self) -> crate::image::ImageFormat { self.format }
    pub const fn swizzle(&self) -> crate::image::ViewSwizzle { self.swizzle }
    pub fn image(&self) -> &NativeImage { &self.image }
}

#[derive(Clone)]
pub struct NativeSampler {
    backend: Backend,
    descriptor: SamplerDescriptor,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    metal: Rc<crate::metal::PersistentResource>,
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    vulkan: Rc<crate::loader::PersistentResource>,
}

#[derive(Clone)]
pub struct NativeShader {
    backend: Backend,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    _metal: Rc<crate::metal::PersistentResource>,
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    _vulkan: Rc<crate::loader::PersistentResource>,
}

/// Explicit bounded retained graph pipeline cache for one native owner.
/// Exact validated plan and backend-native shader source equality, not a
/// hash-only key; external cloned pipelines remain valid after eviction.
pub struct NativeRenderPipelineCache{
    device:NativeDevice,
    entries:std::collections::VecDeque<RenderCacheEntry>,
    maximum_entries:usize,maximum_shader_bytes:usize,shader_bytes:usize,
    hits:u64,misses:u64,evictions:u64,
}
struct RenderCacheEntry{pipeline:NativeRenderPipeline,sources:RenderCacheSources,bytes:usize}
enum RenderCacheSources{Vulkan(Box<[u32]>,Box<[u32]>),Metal(Box<str>,Box<str>)}
impl RenderCacheSources{
    fn bytes(descriptor:GraphRenderDescriptor<'_>,backend:Backend)->Option<usize>{
        match backend{
            Backend::Vulkan=>descriptor.vertex.spirv().len().checked_add(descriptor.fragment.spirv().len())?.checked_mul(4),
            Backend::Metal=>descriptor.vertex.metal().len().checked_add(descriptor.fragment.metal().len()),
        }
    }
    fn new(descriptor:GraphRenderDescriptor<'_>,backend:Backend)->Self{
        match backend{
            Backend::Vulkan=>Self::Vulkan(descriptor.vertex.spirv().into(),descriptor.fragment.spirv().into()),
            Backend::Metal=>Self::Metal(descriptor.vertex.metal().into(),descriptor.fragment.metal().into()),
        }
    }
    fn matches(&self,descriptor:GraphRenderDescriptor<'_>)->bool{
        match self{
            Self::Vulkan(vertex,fragment)=>vertex.as_ref()==descriptor.vertex.spirv()&&fragment.as_ref()==descriptor.fragment.spirv(),
            Self::Metal(vertex,fragment)=>vertex.as_ref()==descriptor.vertex.metal()&&fragment.as_ref()==descriptor.fragment.metal(),
        }
    }
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct RenderPipelineCacheStats{pub entries:usize,pub retained_shader_bytes:usize,pub hits:u64,pub misses:u64,pub evictions:u64}
impl NativeRenderPipelineCache{
    /// Validate descriptor/options on every admission. Exact-cache hit
    /// returns the retained native pipeline without recompiling either stage.
    /// Over-budget pipelines still compile normally but are not retained.
    pub fn get_or_create(&mut self,descriptor:GraphRenderDescriptor<'_>,options:crate::api::GraphPipelineOptions)->Result<NativeRenderPipeline,GpuError>{
        self.device.check_native_active()?;
        let plan=NativeDevice::graph_plan_with_options(descriptor,options)?;
        if let Some(index)=self.entries.iter().position(|entry|entry.pipeline.plan.as_ref()==&plan&&entry.sources.matches(descriptor)){
            let entry=self.entries.remove(index).expect("matched cache entry");
            let pipeline=entry.pipeline.clone();self.entries.push_back(entry);
            self.hits=self.hits.saturating_add(1);
            return Ok(pipeline);
        }
        self.misses=self.misses.saturating_add(1);
        let pipeline=self.device.finish_graph_pipeline(descriptor,plan)?;
        if let Some(bytes)=RenderCacheSources::bytes(descriptor,self.device.backend).filter(|bytes|*bytes<=self.maximum_shader_bytes){
            while self.entries.len()>=self.maximum_entries||self.shader_bytes>self.maximum_shader_bytes-bytes{
                let Some(entry)=self.entries.pop_front()else{break;};
                self.shader_bytes-=entry.bytes;self.evictions=self.evictions.saturating_add(1);
            }
            self.entries.push_back(RenderCacheEntry{pipeline:pipeline.clone(),sources:RenderCacheSources::new(descriptor,self.device.backend),bytes});
            self.shader_bytes+=bytes;
        }
        Ok(pipeline)
    }
    pub fn stats(&self)->RenderPipelineCacheStats{RenderPipelineCacheStats{entries:self.entries.len(),retained_shader_bytes:self.shader_bytes,hits:self.hits,misses:self.misses,evictions:self.evictions}}
    /// Releases cache-held references, preserving observation counters.
    pub fn clear(&mut self){self.entries.clear();self.shader_bytes=0;}
}

#[derive(Clone)]
pub struct NativeRenderPipeline {
    backend: Backend,
    plan: Rc<RenderPlan>,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    metal: Rc<crate::metal::PersistentGraphPipeline>,
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    vulkan: Rc<crate::loader::PersistentRenderPipeline>,
}

impl NativeRenderPipeline {
    pub const fn backend(&self) -> Backend { self.backend }
    pub fn plan(&self) -> &RenderPlan { &self.plan }
}
/// Retained ordinary color-filter graph pipeline for repeated image/effect passes.
#[derive(Clone)]
pub struct NativeColorFilter{pipeline:NativeRenderPipeline,extent:crate::Extent2d,source_extent:crate::Extent2d,format:crate::TextureFormat}
impl NativeColorFilter{
    pub const fn extent(&self)->crate::Extent2d{self.extent}
    pub const fn source_extent(&self)->crate::Extent2d{self.source_extent}
    pub const fn format(&self)->crate::TextureFormat{self.format}
}
/// One app-owned regular or shaped color mip used by an ordinary image filter.
#[derive(Clone,Copy)]
pub enum ColorFilterMip<'a>{Texture(&'a NativeTexture,u32),Shaped(&'a NativeImage,u32,u32)}


/// Reusable native element-compute pipeline, compiled once and owned by its device.
/// Explicit bounded native compute retention, for the existing sealed
/// buffer/image graph shaders only. Source bytes are already retained by
/// native pipelines, so cache keys need no duplicate shader copy.
pub struct NativeComputePipelineCache{
    device:NativeDevice,entries:std::collections::VecDeque<(ComputeCacheEntry,usize)>,
    maximum_entries:usize,maximum_shader_bytes:usize,shader_bytes:usize,
    hits:u64,misses:u64,evictions:u64,
}
#[derive(Clone)]
enum ComputeCacheEntry{Buffer(NativeComputePipeline),Image(NativeImageComputePipeline)}
impl NativeComputePipelineCache{
    fn insert(&mut self,entry:ComputeCacheEntry,bytes:Option<usize>){
        let Some(bytes)=bytes.filter(|bytes|*bytes<=self.maximum_shader_bytes)else{return;};
        while self.entries.len()>=self.maximum_entries||self.shader_bytes>self.maximum_shader_bytes-bytes{
            let Some((_,old_bytes))=self.entries.pop_front()else{break;};
            self.shader_bytes-=old_bytes;self.evictions=self.evictions.saturating_add(1);
        }
        self.entries.push_back((entry,bytes));self.shader_bytes+=bytes;
    }
    fn touch(&mut self,index:usize)->ComputeCacheEntry{
        let entry=self.entries.remove(index).expect("matched compute cache entry");
        let result=entry.0.clone();self.entries.push_back(entry);
        self.hits=self.hits.saturating_add(1);result
    }
    fn bytes(words:&[u32],metal:&str)->Option<usize>{words.len().checked_mul(4)?.checked_add(metal.len())}
    pub fn get_buffer_or_create(&mut self,shader:&crate::shader::ComputeMapShader)->Result<NativeComputePipeline,GpuError>{
        self.device.check_native_active()?;
        if let Some(i)=self.entries.iter().position(|(entry,_)|matches!(entry,ComputeCacheEntry::Buffer(pipeline) if pipeline.shader()==shader)){
            return match self.touch(i){ComputeCacheEntry::Buffer(pipeline)=>Ok(pipeline),ComputeCacheEntry::Image(_)=>unreachable!("matched buffer cache entry")};
        }
        self.misses=self.misses.saturating_add(1);
        let pipeline=self.device.create_compute_pipeline(shader)?;
        self.insert(ComputeCacheEntry::Buffer(pipeline.clone()),Self::bytes(shader.spirv(),shader.metal()));
        Ok(pipeline)
    }
    pub fn get_image_or_create(&mut self,shader:&crate::shader::ComputeImageMapShader)->Result<NativeImageComputePipeline,GpuError>{
        self.device.check_native_active()?;
        if let Some(i)=self.entries.iter().position(|(entry,_)|matches!(entry,ComputeCacheEntry::Image(pipeline) if pipeline.shader()==shader)){
            return match self.touch(i){ComputeCacheEntry::Image(pipeline)=>Ok(pipeline),ComputeCacheEntry::Buffer(_)=>unreachable!("matched image cache entry")};
        }
        self.misses=self.misses.saturating_add(1);
        let pipeline=self.device.create_image_compute_pipeline(shader)?;
        self.insert(ComputeCacheEntry::Image(pipeline.clone()),Self::bytes(shader.spirv(),shader.metal()));
        Ok(pipeline)
    }
    pub fn stats(&self)->RenderPipelineCacheStats{RenderPipelineCacheStats{entries:self.entries.len(),retained_shader_bytes:self.shader_bytes,hits:self.hits,misses:self.misses,evictions:self.evictions}}
    pub fn clear(&mut self){self.entries.clear();self.shader_bytes=0;}
}

#[derive(Clone)]
pub struct NativeComputePipeline {
    backend: Backend,
    shader: Rc<crate::shader::ComputeMapShader>,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    metal: Rc<crate::metal::PersistentResource>,
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    vulkan: Rc<crate::loader::PersistentComputePipeline>,
}
impl NativeComputePipeline {
    pub const fn backend(&self) -> Backend { self.backend }
    pub fn shader(&self) -> &crate::shader::ComputeMapShader { &self.shader }
}

/// One bounded typed vec4 buffer transform (e.g. ordinary mesh/color data).
#[derive(Clone,Copy)]
pub struct NativeBufferComputePass<'a> {
    pub pipeline:&'a NativeComputePipeline,
    pub source:&'a NativeBuffer,
    pub second:Option<&'a NativeBuffer>,
    pub destination:&'a NativeBuffer,
    pub elements:u32,
}

/// A bounded typed stream range begins at an aligned offset in an owned buffer.
#[derive(Clone,Copy)]
pub struct NativeBufferComputeSlicePass<'a>{pub pipeline:&'a NativeComputePipeline,pub source:(&'a NativeBuffer,u64),pub second:Option<(&'a NativeBuffer,u64)>,pub destination:(&'a NativeBuffer,u64),pub elements:u32}
/// Conservative portable storage descriptor offset alignment.
pub const COMPUTE_STORAGE_ALIGNMENT:u64=256;

#[cfg(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows"))]
pub(crate) struct PreparedBufferComputePass<'a,P,T> {
    pub pipeline:&'a Rc<P>,pub source:&'a Rc<T>,pub second:Option<&'a Rc<T>>,pub destination:&'a Rc<T>,pub count:&'a Rc<T>,
    pub elements:u32,pub groups:[u32;3],pub threads:u32,pub strides:[u64;3],pub offsets:[u64;3],
}

/// Reusable native same-coordinate typed RGBA storage-image pipeline.
#[derive(Clone)]
pub struct NativeImageComputePipeline {
    backend: Backend,
    shader: Rc<crate::shader::ComputeImageMapShader>,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    metal: Rc<crate::metal::PersistentResource>,
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    vulkan: Rc<crate::loader::PersistentComputePipeline>,
}
impl NativeImageComputePipeline {
    pub const fn backend(&self) -> Backend { self.backend }
    pub fn shader(&self) -> &crate::shader::ComputeImageMapShader { &self.shader }
}

/// One ordinary owned image-map dispatch. Between passes a destination
/// may be the initialized source of a later pass.
#[derive(Clone,Copy)]
pub struct NativeImageComputePass<'a> {
    pub pipeline:&'a NativeImageComputePipeline,
    pub source:(&'a NativeTexture,u32),
    pub second:Option<(&'a NativeTexture,u32)>,
    pub destination:(&'a NativeTexture,u32),
}

#[derive(Clone,Copy)]
pub struct ImageComputeRect {pub x:u32,pub y:u32,pub extent:crate::Extent2d}
#[derive(Clone,Copy)]
pub struct NativeImageRegionComputePass<'a>{pub pass:NativeImageComputePass<'a>,pub rect:ImageComputeRect}
/// Checked matching-size rectangle in each bound texture; work remains one local texel per invocation.
#[derive(Clone,Copy)]
pub struct ImageComputeMapping {pub source_origin:[u32;2],pub destination_origin:[u32;2],pub second_origin:Option<[u32;2]>,pub extent:crate::Extent2d}
#[derive(Clone,Copy)]
pub struct NativeImageMappedComputePass<'a>{pub pass:NativeImageComputePass<'a>,pub mapping:ImageComputeMapping}
/// A selected app-owned 2D array layer or cube face per input/output.
#[derive(Clone,Copy)]
pub struct NativeShapedImageComputePass<'a>{pub pipeline:&'a NativeImageComputePipeline,pub source:(&'a NativeImage,u32,u32),pub second:Option<(&'a NativeImage,u32,u32)>,pub destination:(&'a NativeImage,u32,u32),pub mapping:Option<ImageComputeMapping>}
struct ShapedStorageProxy<'a>{image:&'a NativeImage,mip:u32,layer:u32,index:usize,texture:NativeTexture}
/// A regular owned storage texture mip or a selected owned array/cube mip/layer.
#[derive(Clone,Copy)]
pub enum NativeImageComputeTarget<'a>{Texture(&'a NativeTexture,u32),Shaped(&'a NativeImage,u32,u32)}
/// Ordered typed transformations may mix regular 2D and shaped storage resources.
#[derive(Clone,Copy)]
pub struct NativeMixedImageComputePass<'a>{pub pipeline:&'a NativeImageComputePipeline,pub source:NativeImageComputeTarget<'a>,pub second:Option<NativeImageComputeTarget<'a>>,pub destination:NativeImageComputeTarget<'a>,pub mapping:Option<ImageComputeMapping>}
#[derive(Clone,Copy)]
enum StorageTargetRef<'a>{Texture(&'a NativeTexture,u32),Proxy(usize)}
impl<'a> StorageTargetRef<'a>{
    fn resolve<'b>(self,proxies:&'b [ShapedStorageProxy<'_>])->(&'b NativeTexture,u32) where 'a:'b {
        match self{Self::Texture(texture,mip)=>(texture,mip),Self::Proxy(slot)=>(&proxies[slot].texture,0)}
    }
}

#[cfg(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows"))]
pub(crate) struct PreparedImageComputePass<'a,P,T,B> {
    pub pipeline:&'a Rc<P>,
    pub source:(&'a Rc<T>,TextureDescriptor,u32),
    pub second:Option<(&'a Rc<T>,TextureDescriptor,u32)>,
    pub destination:(&'a Rc<T>,TextureDescriptor,u32),
    pub formats:[Option<crate::TextureFormat>;3],
    pub groups:[u32;3],pub bounds:&'a Rc<B>,pub partial:bool,
}

#[derive(Clone, Copy)]
pub struct VertexBufferBinding<'a> { pub buffer: &'a NativeBuffer, pub offset: u64 }

#[derive(Clone, Copy)]
pub struct IndexBufferBinding<'a> { pub buffer: &'a NativeBuffer, pub offset: u64, pub format: IndexFormat }

#[derive(Clone, Copy)]
pub enum GraphBindingResource<'a> { Uniform(&'a NativeBuffer), UniformAt { buffer: &'a NativeBuffer, offset: u64 }, Texture(&'a NativeTextureView), ShapedTexture(&'a NativeImageView), Sampler(&'a NativeSampler) }

/// Conservative common uniform offset alignment; Vulkan required limits cap it at 256 bytes.
pub const GRAPH_UNIFORM_OFFSET_ALIGNMENT: u64 = 256;

#[derive(Clone, Copy)]
pub struct GraphBinding<'a> { pub binding: u8, pub resource: GraphBindingResource<'a> }

fn same_native_texture(a: &NativeTexture, b: &NativeTexture) -> bool {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    { Rc::ptr_eq(&a.metal, &b.metal) }
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    { Rc::ptr_eq(&a.vulkan, &b.vulkan) }
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
    { let _ = (a, b); false }
}

#[derive(Clone, Copy)]
pub struct ColorClear<'a> { pub texture: &'a NativeTexture, pub mip: u32, pub color: [f32; 4] }

#[derive(Clone, Copy)]
pub struct ColorCopy<'a> {
    pub source: &'a NativeTexture, pub source_region: ColorRegion,
    pub destination: &'a NativeTexture, pub destination_region: ColorRegion,
}

/// Complete equal-extent depth-only transfer between distinct owned textures.
#[derive(Clone,Copy)]
pub struct DepthCopy<'a> {pub source:&'a NativeTexture,pub source_mip:u32,pub destination:&'a NativeTexture,pub destination_mip:u32}
#[derive(Clone,Copy)]
pub struct DepthRegionCopy<'a>{pub source:&'a NativeTexture,pub source_region:DepthRegion,pub destination:&'a NativeTexture,pub destination_region:DepthRegion}

/// Ordered color commands may depend on earlier writes in the same submission.
#[derive(Clone, Copy)]
pub enum ColorCommand<'a> { Clear(ColorClear<'a>), Copy(ColorCopy<'a>) }

#[derive(Clone, Copy)]
pub struct ColorTarget<'a> { pub texture: &'a NativeTexture, pub mip: u32, pub clear: [f32; 4], pub resolve: Option<(&'a NativeTexture, u32)> }
#[derive(Clone,Copy)]
pub struct ShapedColorTarget<'a>{pub image:&'a NativeImage,pub mip:u32,pub layer:u32,pub clear:[f32;4]}
#[derive(Clone,Copy)]
pub struct ShapedDepthTarget<'a>{pub image:&'a NativeImage,pub mip:u32,pub layer:u32,pub clear:f32}
#[derive(Clone,Copy)]
pub struct ShapedDepthStencilTarget<'a>{pub image:&'a NativeImage,pub mip:u32,pub layer:u32,pub clear:f32,pub stencil_clear:u8}
#[derive(Clone, Copy)]
pub struct DepthTarget<'a> { pub texture: &'a NativeTexture, pub mip: u32, pub clear: f32, pub stencil_clear: u8 }
/// One regular 2D color target or one selected shaped color layer.
#[derive(Clone,Copy)]
pub enum MixedColorTarget<'a>{Texture(ColorTarget<'a>),Shaped(ShapedColorTarget<'a>)}
#[derive(Clone,Copy)]
pub enum MixedDepthTarget<'a>{Texture(DepthTarget<'a>),Shaped(ShapedDepthTarget<'a>),ShapedStencil(ShapedDepthStencilTarget<'a>)}
/// Single-sample native resolve destination, either regular mip or shaped face.
#[derive(Clone,Copy)]
pub enum ColorResolveTarget<'a>{Texture(&'a NativeTexture,u32),Shaped(&'a NativeImage,u32,u32)}
/// Regular multisample color attachment with an explicitly selected resolve target.
#[derive(Clone,Copy)]
pub struct MsaaColorTarget<'a>{pub texture:&'a NativeTexture,pub mip:u32,pub clear:[f32;4],pub resolve:ColorResolveTarget<'a>}
#[derive(Clone,Copy)]
pub enum LayeredMsaaSource<'a>{Texture(&'a NativeTexture,u32),Shaped(&'a NativeImage,u32)}
#[derive(Clone,Copy)]
pub struct LayeredMsaaColorTarget<'a>{pub source:LayeredMsaaSource<'a>,pub clear:[f32;4],pub resolve:ColorResolveTarget<'a>}
/// Native color resolve-only attachment pair, no geometry/shader required.
#[derive(Clone,Copy)]
pub struct NativeColorResolve<'a>{pub source:LayeredMsaaSource<'a>,pub destination:ColorResolveTarget<'a>}
#[cfg(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows"))]
pub(crate) type PreparedColorResolve<'a,T>=(&'a Rc<T>,u32,&'a Rc<T>,u32);





/// Portable native indirect argument values. Only typed CPU-owned arguments
/// are admitted; no unvalidated mutable or GPU-authored command buffers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndirectDrawArguments { pub range: DrawRange, pub instances: DrawRange, pub base_vertex: i32 }

#[derive(Clone)]
pub struct NativeIndirectDraws {
    buffer: NativeBuffer,
    commands: Rc<[IndirectDrawArguments]>,
    indexed: bool,
    stride: u32,
    maximum_range_last: u32,
    maximum_instance_last: u32,
}
impl NativeIndirectDraws {
    pub fn count(&self) -> u32 { self.commands.len() as u32 }
    pub const fn indexed(&self) -> bool { self.indexed }
}

#[derive(Clone, Copy)]
pub struct DrawSpan<'a> {
    /// None restores the initial geometry; Some can choose indexed or non-indexed geometry.
    pub geometry: Option<DrawGeometry<'a>>,
    /// Replace the full typed material binding set; None restores initial bindings.
    pub bindings: Option<&'a [GraphBinding<'a>]>,
    pub range: DrawRange, pub instances: DrawRange, pub base_vertex: i32,
    pub stencil_reference: Option<u8>,
    pub blend_constant: Option<[f32; 4]>,
    /// Override this span's area; None restores the initial request area.
    pub viewport: Option<crate::api::Viewport>, pub scissor: Option<crate::api::Scissor>,
}

/// One graph pipeline and its ordinary draw state in a shared render pass.
#[derive(Clone, Copy)]
pub struct PipelineDraw<'a> { pub pipeline: &'a NativeRenderPipeline, pub request: DrawRequest<'a> }

/// One material pipeline and its sealed ordinary indirect draw arguments.
#[derive(Clone, Copy)]
pub struct PipelineIndirectDraw<'a> { pub pipeline: &'a NativeRenderPipeline, pub request: DrawRequest<'a>, pub arguments: &'a NativeIndirectDraws }

#[derive(Clone, Copy)]
pub struct DrawGeometry<'a> {
    pub vertex_buffers: &'a [VertexBufferBinding<'a>],
    pub index: Option<IndexBufferBinding<'a>>,
}

#[derive(Clone, Copy)]
pub struct DrawRequest<'a> {
    pub vertex_buffers: &'a [VertexBufferBinding<'a>],
    pub index: Option<IndexBufferBinding<'a>>,
    /// Vertex range for non-indexed draw, index range for indexed draw.
    pub range: DrawRange,
    pub instances: DrawRange,
    pub base_vertex: i32,
    /// Override only this draw's stencil reference; None uses the pipeline default.
    pub stencil_reference: Option<u8>,
    /// Override blend constant for this request; extra spans may override independently.
    pub blend_constant: Option<[f32; 4]>,
    pub bindings: &'a [GraphBinding<'a>],
    pub depth: Option<DepthTarget<'a>>,
    pub second_color: Option<ColorTarget<'a>>,
    pub additional_colors: &'a [ColorTarget<'a>],
    /// Required single-sample destination for multisample color rendering.
    pub resolve: Option<(&'a NativeTexture, u32)>,
    pub viewport: Option<crate::api::Viewport>,
    pub scissor: Option<crate::api::Scissor>,
}

#[derive(Clone, Copy)]
pub struct ImageUpload<'a> { pub region: crate::image::ImageRegion, pub bytes: &'a [u8] }
#[derive(Clone, Copy)]
pub struct ColorUpload<'a> { pub region: ColorRegion, pub bytes: &'a [u8] }
pub struct ColorRead<'a> { pub region: ColorRegion, pub output: &'a mut [u8] }
pub struct ImageRead<'a> { pub region: crate::image::ImageRegion, pub output: &'a mut [u8] }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageCopyRegion { pub source: crate::image::ImageRegion, pub destination: crate::image::ImageRegion }
#[derive(Clone,Copy)]
pub struct DepthImageClear<'a>{pub image:&'a NativeImage,pub mip:u32,pub layer:u32,pub depth:f32}
#[derive(Clone,Copy)]
pub struct ColorImageClear<'a>{pub image:&'a NativeImage,pub mip:u32,pub layer:u32,pub color:[f32;4]}
#[cfg(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows"))]
pub(crate) type PreparedShapedColorClear<'a,I>=(&'a Rc<I>,crate::image::ImageDescriptor,u32,u32,[f32;4]);
#[cfg(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows"))]
pub(crate) type PreparedShapedDepthClear<'a,I>=(&'a Rc<I>,crate::image::ImageDescriptor,u32,u32,f32);

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TextureImageCopyDirection {TextureToImage,ImageToTexture}
#[derive(Clone,Copy)]
pub struct TextureImageCopy<'a> {pub texture:&'a NativeTexture,pub texture_mip:u32,pub image:&'a NativeImage,pub image_mip:u32,pub layer:u32,pub direction:TextureImageCopyDirection}
#[derive(Clone,Copy)]
pub struct TextureImageRegionCopy<'a>{pub texture:&'a NativeTexture,pub texture_region:ColorRegion,pub image:&'a NativeImage,pub image_region:crate::image::ImageRegion,pub direction:TextureImageCopyDirection}
#[derive(Clone,Copy)]
pub struct DepthTextureImageRegionCopy<'a>{pub texture:&'a NativeTexture,pub texture_region:DepthRegion,pub image:&'a NativeImage,pub image_region:crate::image::ImageRegion,pub direction:TextureImageCopyDirection}
#[cfg(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows"))]
pub(crate) struct PreparedTextureImageCopy<'a,T,I> {pub texture:&'a T,pub texture_mip:u32,pub image:&'a I,pub image_mip:u32,pub layer:u32,pub extent:crate::Extent2d,pub to_image:bool,pub texture_origin:[u32;2],pub image_origin:[u32;2],pub full_texture:bool}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferCopyRegion { pub source_offset: u64, pub destination_offset: u64, pub size: u64 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferFillRegion { pub offset: u64, pub size: u64, pub value: u8 }

/// Ordered buffer operations with explicitly aligned owned ranges.
#[derive(Clone, Copy)]
pub enum BufferCommand<'a> {
    Fill { buffer: &'a NativeBuffer, region: BufferFillRegion },
    Copy { source: &'a NativeBuffer, destination: &'a NativeBuffer, region: BufferCopyRegion },
}

/// Ordered heterogeneous transfer commands. All data belongs to this device.
#[derive(Clone, Copy)]
pub enum TransferCommand<'a> {
    Buffer(BufferCommand<'a>),
    Color(ColorCommand<'a>),
    BufferToTexture { buffer: &'a NativeBuffer, layout: BufferTextureLayout, texture: &'a NativeTexture, region: ColorRegion },
    TextureToBuffer { texture: &'a NativeTexture, region: ColorRegion, buffer: &'a NativeBuffer, layout: BufferTextureLayout },
}

#[derive(Clone, Copy)]
pub struct BufferWrite<'a> { pub offset: u64, pub bytes: &'a [u8] }
pub struct BufferRead<'a> { pub offset: u64, pub output: &'a mut [u8] }
#[derive(Clone,Copy)]
pub struct ArenaBufferWrite<'a>{pub slice:ArenaBufferSlice,pub offset:u64,pub bytes:&'a [u8]}
pub struct ArenaBufferRead<'a>{pub slice:ArenaBufferSlice,pub offset:u64,pub output:&'a mut [u8]}
#[derive(Clone,Copy)]
pub struct ArenaBufferCopy{pub source:ArenaBufferSlice,pub source_offset:u64,pub destination:ArenaBufferSlice,pub destination_offset:u64,pub size:u64}
#[derive(Clone,Copy)]
pub struct ArenaBufferFill{pub slice:ArenaBufferSlice,pub offset:u64,pub size:u64,pub value:u8}


/// A bounded rectangle of one single-sample 2D color mip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorRegion { pub mip: u32, pub x: u32, pub y: u32, pub extent: crate::Extent2d }
/// A checked rectangle within a single-sample pure depth mip; no host byte API.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct DepthRegion {pub mip:u32,pub x:u32,pub y:u32,pub extent:crate::Extent2d}
/// Conservative programmable reduction for native depth mip generation.
/// Choose minimum or maximum according to the caller's depth convention.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum DepthMipReduction{Minimum,Maximum}
/// Native multisample pure-depth resolve filter (explicit caller convention).
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum DepthResolveMode{SampleZero,Minimum,Maximum}
#[derive(Clone,Copy)]
pub struct NativeDepthResolve<'a>{pub source:&'a NativeTexture,pub destination:&'a NativeTexture,pub destination_mip:u32,pub mode:DepthResolveMode}
#[derive(Clone,Copy)]
pub enum DepthResolveDestination<'a>{Texture(&'a NativeTexture,u32),Shaped(&'a NativeImage,u32,u32)}
#[derive(Clone,Copy)]
pub struct NativeDepthResolveTarget<'a>{pub source:&'a NativeTexture,pub destination:DepthResolveDestination<'a>,pub mode:DepthResolveMode}


/// Component-wise native color mip reduction in shader-visible color space.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ColorMipReduction{Minimum,Maximum,Average,NormalMapRgb,NormalMapRg}
/// Explicit component-wise reduction in shader-visible color space.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ColorSampleReduction{SampleZero,Minimum,Maximum,Average}
 
/// Retained native graph pipeline for repeated exact-format, exact-extent
/// programmable multisample resolves. Constructed by the owning device.
pub struct NativeProgrammableResolve{
    pipeline:NativeRenderPipeline,
    format:crate::TextureFormat,
    samples:u32,
    extent:crate::Extent2d,
}
impl NativeProgrammableResolve{
    pub fn format(&self)->crate::TextureFormat{self.format}
    pub fn samples(&self)->u32{self.samples}
    pub fn extent(&self)->crate::Extent2d{self.extent}
}

/// Small separable 1D kernel for native image filtering (e.g. blur/sharpen).
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum FilterAxis{Horizontal,Vertical}
/// Pixel-center aligned ordinary native image resampling.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ColorResampleFilter{Nearest,Linear,CatmullRom}
#[derive(Clone,Debug)]
pub struct ColorFilterKernel{axis:FilterAxis,weights:Vec<f32>}
impl ColorFilterKernel{
    /// Odd, finite weights with an explicit center sample. The caller chooses
    /// normalization; signed kernels are admitted for ordinary sharpening.
    pub fn new(axis:FilterAxis,weights:&[f32])->Result<Self,GpuError>{
        if weights.is_empty()||weights.len()>15||weights.len().is_multiple_of(2)||weights.iter().all(|weight|*weight==0.)||weights.iter().any(|weight|!weight.is_finite()||weight.abs()>64.0){return Err(GpuError::InvalidDescriptor("color filter requires 1..15 odd finite bounded coefficients"));}
        Ok(Self{axis,weights:weights.to_vec()})
    }
    pub const fn axis(&self)->FilterAxis{self.axis}
    pub fn weights(&self)->&[f32]{&self.weights}
}
/// Small rectangular native graphics convolution; odd dimensions and row-major coefficients.
#[derive(Clone,Debug)]
pub struct ColorMatrixKernel{width:u32,height:u32,weights:Vec<f32>}
impl ColorMatrixKernel{
    pub fn new(width:u32,height:u32,weights:&[f32])->Result<Self,GpuError>{
        if !(1..=7).contains(&width)||!(1..=7).contains(&height)||width.is_multiple_of(2)||height.is_multiple_of(2)||weights.len()!=(width*height) as usize||weights.iter().all(|weight|*weight==0.)||weights.iter().any(|weight|!weight.is_finite()||weight.abs()>64.){return Err(GpuError::InvalidDescriptor("color matrix filter needs odd 1..7 dimensions and exact finite bounded coefficients"));}
        Ok(Self{width,height,weights:weights.to_vec()})
    }
    pub const fn width(&self)->u32{self.width}
    pub const fn height(&self)->u32{self.height}
    pub fn weights(&self)->&[f32]{&self.weights}
}




/// Pitched byte layout in an application-owned graphics buffer. The portable
/// baseline requires 256-byte rows and a 16-byte offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferTextureLayout { pub offset: u64, pub row_pitch: u32 }
impl BufferTextureLayout {
    pub fn byte_span(self, region: ColorRegion, descriptor: TextureDescriptor) -> Result<u64, GpuError> {
        region.validate(descriptor)?;
        let texel = descriptor.format().bytes_per_texel();
        let row = u64::from(region.extent.width()).checked_mul(texel).ok_or(GpuError::SizeOverflow)?;
        if !self.offset.is_multiple_of(16) || self.row_pitch == 0 || !self.row_pitch.is_multiple_of(256)
            || !u64::from(self.row_pitch).is_multiple_of(texel) || u64::from(self.row_pitch) < row {
            return Err(GpuError::InvalidDescriptor("buffer texture copy requires aligned sufficient row pitch and offset"));
        }
        u64::from(self.row_pitch).checked_mul(u64::from(region.extent.height())).ok_or(GpuError::SizeOverflow)
    }
}

impl ColorRegion {
    pub fn packed_bytes(self, descriptor: TextureDescriptor) -> Result<usize, GpuError> {
        self.validate(descriptor)?;
        let bytes = u64::from(self.extent.width()).checked_mul(u64::from(self.extent.height()))
            .and_then(|n| n.checked_mul(descriptor.format().bytes_per_texel())).ok_or(GpuError::SizeOverflow)?;
        let bytes = usize::try_from(bytes).map_err(|_| GpuError::SizeOverflow)?;
        if bytes > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
        Ok(bytes)
    }
    pub fn validate(self, descriptor: TextureDescriptor) -> Result<bool, GpuError> {
        if descriptor.format().is_depth(){return Err(GpuError::InvalidDescriptor("invalid color region format"));}
        self.validate_bounds(descriptor)
    }
    fn validate_bounds(self,descriptor:TextureDescriptor)->Result<bool,GpuError>{
        if self.mip>=descriptor.mip_levels()||descriptor.samples()!=1{return Err(GpuError::InvalidDescriptor("invalid texture rectangle mip/sample"));}
        let mip_extent = descriptor.extent().mip(self.mip)?;
        let right = self.x.checked_add(self.extent.width()).ok_or(GpuError::SizeOverflow)?;
        let bottom = self.y.checked_add(self.extent.height()).ok_or(GpuError::SizeOverflow)?;
        if right > mip_extent.width() || bottom > mip_extent.height() || right > i32::MAX as u32 || bottom > i32::MAX as u32 {
            return Err(GpuError::InvalidDescriptor("color region outside mip extent"));
        }
        Ok(self.x == 0 && self.y == 0 && self.extent == mip_extent)
    }
}

impl NativeBuffer {
    pub const fn backend(&self) -> Backend { self.backend }
    pub const fn descriptor(&self) -> BufferDescriptor { self.descriptor }
    pub const fn placement(&self) -> BufferPlacement { self.placement }
    pub fn immutable_index_count(&self) -> Option<u32> { self.immutable_indices.as_ref().map(|data| data.count()) }
}

impl NativeTexture {
    pub const fn backend(&self) -> Backend { self.backend }
    pub const fn descriptor(&self) -> TextureDescriptor { self.descriptor }
}
impl NativeTextureView {
    pub const fn backend(&self) -> Backend { self.backend }
    pub const fn descriptor(&self) -> TextureViewDescriptor { self.descriptor }
    pub const fn texture_descriptor(&self) -> TextureDescriptor { self.texture.descriptor }
    pub const fn swizzle(&self)->crate::image::ViewSwizzle {self.swizzle}
    pub const fn format(&self)->crate::TextureFormat{self.format}
}
impl NativeSampler {
    pub const fn backend(&self) -> Backend { self.backend }
    pub const fn descriptor(&self) -> SamplerDescriptor { self.descriptor }
}
impl NativeShader {
    pub const fn backend(&self) -> Backend { self.backend }
}

/// Graphics adapter selection. Ordinals are process-local enumeration order,
/// not stable hardware identities; default selects the platform baseline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AdapterChoice { #[default] Default, Ordinal(u32) }

impl NativeDevice {
    /// Release device-wrapper-owned reusable staging, count and framebuffer
    /// caches during app memory pressure. Live caller resources and their
    /// own descriptor/view caches remain valid. Only known-idle command
    /// resources are released; a quarantined device reports its error.
    pub fn trim_caches(&self) -> Result<(),GpuError> {
        #[cfg(any(target_os="macos",target_os="ios"))]
        self.metal.trim_caches()?;
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        self.vulkan.trim_caches()?;
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        return Err(GpuError::NotImplemented(self.backend));
        #[cfg(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows"))]
        { drop(self.compute_count.borrow_mut().take());Ok(()) }
    }

    /// Evict reusable views/framebuffers rooted in this owned texture and
    /// any matching shared device-wrapper framebuffer. The texture itself
    /// and existing user-created views remain valid.
    pub fn trim_texture_caches(&self,texture:&NativeTexture) -> Result<(),GpuError> {
        self.require_backend(texture.backend)?;
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.trim_texture_caches(&texture.metal)}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.trim_texture_caches(&texture.vulkan)}
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }

    /// Release internal descriptor/framebuffer reuse associated with an
    /// owned render pipeline. Texture-owned framebuffers may be trimmed
    /// separately with trim_texture_caches.
    pub fn trim_render_pipeline_caches(&self,pipeline:&NativeRenderPipeline)->Result<(),GpuError>{
        self.require_backend(pipeline.backend)?;
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.trim_render_pipeline_caches(&pipeline.metal)}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.trim_render_pipeline_caches(&pipeline.vulkan)}
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }

    pub fn trim_compute_pipeline_caches(&self,pipeline:&NativeComputePipeline)->Result<(),GpuError>{
        self.require_backend(pipeline.backend)?;
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.trim_compute_pipeline_caches(&pipeline.metal)}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.trim_compute_pipeline_caches(&pipeline.vulkan)}
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }

    pub fn trim_image_compute_pipeline_caches(&self,pipeline:&NativeImageComputePipeline)->Result<(),GpuError>{
        self.require_backend(pipeline.backend)?;
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.trim_compute_pipeline_caches(&pipeline.metal)}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.trim_compute_pipeline_caches(&pipeline.vulkan)}
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }

    /// Open a persistent graphics device and queue on an available Metal or
    /// Vulkan backend. No mock device is returned when native graphics is absent.
    pub fn open(backend: Backend) -> Result<Self, GpuError> { Self::open_adapter(backend, AdapterChoice::Default) }

    /// Create a Vulkan device with a real retained surface for one application-owned Win32 window.
    /// Requires one queue family supporting both graphics and presentation.
    #[cfg(target_os = "windows")]
    pub fn open_win32(window: &crate::win32_window::Win32Window, choice: AdapterChoice) -> Result<Self, GpuError> {
        Ok(Self { backend: Backend::Vulkan, compute_count: Rc::new(RefCell::new(None)), vulkan: crate::loader::PersistentDevice::open_window(window, choice)? })
    }

    #[cfg(target_os = "windows")]
    pub fn window_extent(&self) -> Result<Option<crate::Extent2d>, GpuError> { self.vulkan.window_extent() }

    /// Open Vulkan for a retained application-owned Android native window.
    #[cfg(target_os = "android")]
    pub fn open_android(window: &crate::android_window::AndroidWindow, choice: AdapterChoice) -> Result<Self, GpuError> {
        Ok(Self { backend: Backend::Vulkan, compute_count: Rc::new(RefCell::new(None)), vulkan: crate::loader::PersistentDevice::open_window(window, choice)? })
    }
    #[cfg(target_os = "android")]
    pub fn window_extent(&self) -> Result<Option<crate::Extent2d>, GpuError> { self.vulkan.window_extent() }

    /// Create a Vulkan swapchain session for an application-owned Android surface.
    #[cfg(target_os = "android")]
    pub fn create_android_surface(&self) -> Result<NativeAndroidSurface, crate::api::SurfaceError> {
        Ok(NativeAndroidSurface { inner: self.vulkan.create_window_surface()? })
    }

    /// Create the exclusive synchronous presentation session for this owned window.
    #[cfg(target_os = "windows")]
    pub fn create_win32_surface(&self) -> Result<NativeWin32Surface, crate::api::SurfaceError> {
        Ok(NativeWin32Surface { inner: self.vulkan.create_window_surface()? })
    }

    #[cfg(any(target_os = "macos", target_os = "ios"))]
    pub fn create_metal_surface(&self, window: &crate::MetalLayerWindow) -> Result<NativeMetalSurface, crate::api::SurfaceError> {
        Ok(NativeMetalSurface { inner: self.metal.create_metal_surface(window)? })
    }

    pub fn open_adapter(backend: Backend, choice: AdapterChoice) -> Result<Self, GpuError> {
        match backend {
            Backend::Metal => {
                #[cfg(any(target_os = "macos", target_os = "ios"))]
                { Ok(Self { backend, compute_count: Rc::new(RefCell::new(None)), metal: crate::metal::PersistentDevice::open(choice)? }) }
                #[cfg(not(any(target_os = "macos", target_os = "ios")))]
                { let _ = choice; Err(GpuError::UnsupportedPlatform(backend)) }
            }
            Backend::Vulkan => {
                #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
                { Ok(Self { backend, compute_count: Rc::new(RefCell::new(None)), vulkan: crate::loader::PersistentDevice::open(choice)? }) }
                #[cfg(not(any(target_os = "android", target_os = "linux", target_os = "windows")))]
                { let _ = choice; Err(GpuError::UnsupportedPlatform(backend)) }
            }
        }
    }

    pub const fn backend(&self) -> Backend { self.backend }

    fn check_host_borrow_allowed(&self)->Result<(),GpuError>{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.check_host_borrow_allowed()}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.check_host_borrow_allowed()}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }
    fn check_native_active(&self)->Result<(),GpuError>{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.check_active()}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.check_active()}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }
    fn require_backend(&self, actual: Backend) -> Result<(), GpuError> {
        if self.backend != actual { return Err(GpuError::InvalidDescriptor("native resource backend mismatch")); }
        Ok(())
    }

    /// Allocate CPU-visible storage, initialized to zero before returning a safe
    /// owner. Native GPU-only storage and general asynchronous submission remain pending.
    /// Allocate one actual native buffer for aligned ordinary graphics suballocation.
    /// No mutable aliases are created; individual ranges are validated by tokens.
    pub fn create_buffer_arena(&self,descriptor:BufferDescriptor,placement:BufferPlacement)->Result<NativeBufferArena,GpuError>{
        if !descriptor.size().is_multiple_of(4)||!descriptor.usage().contains(BufferUsage::COPY_DESTINATION){return Err(GpuError::InvalidDescriptor("arena requires aligned COPY_DESTINATION buffer"));}
        let id=crate::resource::allocate_id(&NEXT_BUFFER_ARENA)?;
        let buffer=self.create_buffer_with_placement(descriptor,placement)?;
        let mut free=std::collections::BTreeMap::new();free.insert(0,descriptor.size());
        Ok(NativeBufferArena{id,next_ticket:1,buffer,free,live:std::collections::BTreeMap::new()})
    }

    /// Grow an exclusive app-owned native arena while preserving every live
    /// token's offset and contents. One native copy batch transfers only
    /// live spans into a newly zero-initialized larger buffer; no CPU readback.
    /// Existing clones prevent replacement. Source must declare COPY_SOURCE.
    pub fn grow_buffer_arena(&self,arena:&mut NativeBufferArena,new_size:u64)->Result<(),GpuError>{
        if !self.owns_native_buffer(&arena.buffer)?{return Err(GpuError::InvalidDescriptor("foreign native buffer arena"));}
        let old=arena.buffer.descriptor;
        if new_size<=old.size()||!new_size.is_multiple_of(4)||!old.usage().contains(BufferUsage::COPY_SOURCE|BufferUsage::COPY_DESTINATION){return Err(GpuError::InvalidDescriptor("arena growth requires larger aligned transfer-capable buffer"));}
        #[cfg(any(target_os="macos",target_os="ios"))]
        let exclusive=Rc::strong_count(&arena.buffer.metal)==1;
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        let exclusive=Rc::strong_count(&arena.buffer.vulkan)==1;
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        let exclusive=false;
        if !exclusive{return Err(GpuError::InvalidDescriptor("cannot replace an arena buffer with outstanding clones"));}
        let new_buffer=self.create_buffer_with_placement(BufferDescriptor::new(new_size,old.usage())?,arena.buffer.placement)?;
        let copies:Vec<_>=arena.live.iter().map(|(&offset,&(_,size))|BufferCopyRegion{source_offset:offset,destination_offset:offset,size}).collect();
        if !copies.is_empty(){self.copy_buffer_batch(&arena.buffer,&new_buffer,&copies)?;}
        arena.buffer=new_buffer;
        let mut start=old.size();
        if let Some((&prior,&length))=arena.free.range(..start).next_back(){if prior+length==start{arena.free.remove(&prior);start=prior;}}
        arena.free.insert(start,new_size-start);Ok(())
    }

    /// Allocate and initialize the actual owned graphics byte range to zero.
    pub fn allocate_zeroed_arena_slice(&self,arena:&mut NativeBufferArena,size:u64,alignment:u64)->Result<ArenaBufferSlice,GpuError>{
        if !self.owns_native_buffer(&arena.buffer)?{return Err(GpuError::InvalidDescriptor("foreign native buffer arena"));}
        let slice=arena.allocate(size,alignment)?;
        if let Err(error)=self.fill_buffer(&arena.buffer,slice.offset,slice.size,0){arena.release(slice)?;return Err(error);}
        Ok(slice)
    }
    pub fn write_arena_slice(&self,arena:&NativeBufferArena,slice:ArenaBufferSlice,offset:u64,bytes:&[u8])->Result<(),GpuError>{
        arena.validate_slice(slice)?;
        let len=u64::try_from(bytes.len()).map_err(|_|GpuError::SizeOverflow)?;
        if offset.checked_add(len).is_none_or(|end|end>slice.size){return Err(GpuError::InvalidDescriptor("write outside live arena slice"));}
        self.write_buffer(&arena.buffer,slice.offset+offset,bytes)
    }
    pub fn read_arena_slice(&self,arena:&NativeBufferArena,slice:ArenaBufferSlice,offset:u64,bytes:&mut [u8])->Result<(),GpuError>{
        arena.validate_slice(slice)?;
        let len=u64::try_from(bytes.len()).map_err(|_|GpuError::SizeOverflow)?;
        if offset.checked_add(len).is_none_or(|end|end>slice.size){return Err(GpuError::InvalidDescriptor("read outside live arena slice"));}
        self.read_buffer(&arena.buffer,slice.offset+offset,bytes)
    }

    fn checked_arena_range(arena:&NativeBufferArena,slice:ArenaBufferSlice,offset:u64,size:u64)->Result<u64,GpuError>{
        arena.validate_slice(slice)?;
        if size==0||offset.checked_add(size).is_none_or(|end|end>slice.size){return Err(GpuError::InvalidDescriptor("range outside live arena slice"));}
        slice.offset.checked_add(offset).ok_or(GpuError::SizeOverflow)
    }

    /// Validate all token/ranges before the existing native batched upload.
    pub fn write_arena_slices(&self,arena:&NativeBufferArena,writes:&[ArenaBufferWrite<'_>])->Result<(),GpuError>{
        if writes.is_empty()||writes.len()>4096{return Err(GpuError::InvalidDescriptor("arena write count limit"));}
        let regions:Result<Vec<_>,GpuError>=writes.iter().map(|write|Ok(BufferWrite{offset:Self::checked_arena_range(arena,write.slice,write.offset,u64::try_from(write.bytes.len()).map_err(|_|GpuError::SizeOverflow)?)?,bytes:write.bytes})).collect();
        self.write_buffer_regions(&arena.buffer,&regions?)
    }

    /// Native batched readback; device-local alignment expansion stays inside
    /// the arena's four-byte aligned slices.
    pub fn read_arena_slices(&self,arena:&NativeBufferArena,reads:&mut [ArenaBufferRead<'_>])->Result<(),GpuError>{
        if reads.is_empty()||reads.len()>4096{return Err(GpuError::InvalidDescriptor("arena read count limit"));}
        let mut regions=Vec::with_capacity(reads.len());
        for read in reads.iter_mut(){let offset=Self::checked_arena_range(arena,read.slice,read.offset,u64::try_from(read.output.len()).map_err(|_|GpuError::SizeOverflow)?)?;regions.push(BufferRead{offset,output:&mut *read.output});}
        self.read_buffer_regions(&arena.buffer,&mut regions)
    }

    /// Independent native fills within checked live arena spans.
    pub fn fill_arena_slices(&self,arena:&NativeBufferArena,fills:&[ArenaBufferFill])->Result<(),GpuError>{
        if fills.is_empty()||fills.len()>4096{return Err(GpuError::InvalidDescriptor("arena fill count limit"));}
        let regions:Result<Vec<_>,GpuError>=fills.iter().map(|fill|Ok(BufferFillRegion{offset:Self::checked_arena_range(arena,fill.slice,fill.offset,fill.size)?,size:fill.size,value:fill.value})).collect();
        self.fill_buffer_regions(&arena.buffer,&regions?)
    }

    /// Independent checked native copies between arena subranges, including
    /// same-arena copies only when all source/destination ranges are disjoint.
    pub fn copy_arena_slices(&self,source:&NativeBufferArena,destination:&NativeBufferArena,copies:&[ArenaBufferCopy])->Result<(),GpuError>{
        if copies.is_empty()||copies.len()>4096{return Err(GpuError::InvalidDescriptor("arena copy count limit"));}
        let regions:Result<Vec<_>,GpuError>=copies.iter().map(|copy|Ok(BufferCopyRegion{source_offset:Self::checked_arena_range(source,copy.source,copy.source_offset,copy.size)?,destination_offset:Self::checked_arena_range(destination,copy.destination,copy.destination_offset,copy.size)?,size:copy.size})).collect();
        self.copy_buffer_batch(&source.buffer,&destination.buffer,&regions?)
    }

    fn owns_native_buffer(&self,buffer:&NativeBuffer)->Result<bool,GpuError>{
        if self.backend!=buffer.backend{return Ok(false);}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.owns_texture(&buffer.metal)}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.owns_buffer(&buffer.vulkan)}
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        {Ok(false)}
    }
    /// Reuse exact-descriptor, exact-placement zero-initialized mutable native buffer.
    pub fn acquire_pooled_buffer(&self,pool:&mut NativeBufferPool,descriptor:BufferDescriptor,placement:BufferPlacement)->Result<NativeBuffer,GpuError>{
        for index in (0..pool.entries.len()).rev(){
            if pool.entries[index].0.descriptor==descriptor&&pool.entries[index].0.placement==placement&&self.owns_native_buffer(&pool.entries[index].0)?{
                let (buffer,bytes)=pool.entries.remove(index);pool.cached_bytes-=bytes;return Ok(buffer);
            }
        }
        self.create_buffer_with_placement(descriptor,placement)
    }

    /// Prefer pooled host buffers with actual selected cache mode matching
    /// the requested CPU access pattern. Mismatched pooled entries remain
    /// available for other callers; if no match, fresh allocation may report
    /// the compatible fallback selected by the native driver.
    pub fn acquire_pooled_host_buffer_with_preference(&self,pool:&mut NativeBufferPool,descriptor:BufferDescriptor,preference:HostBufferPreference)->Result<HostBufferAllocation,GpuError>{
        for index in (0..pool.entries.len()).rev(){
            let entry=&pool.entries[index].0;
            if entry.descriptor!=descriptor||entry.placement!=BufferPlacement::HostVisible||!self.owns_native_buffer(entry)?{continue;}
            let Some(mode)=self.host_buffer_cache_mode(entry)?else{continue;};
            let matches=match preference{
                HostBufferPreference::Default=>true,
                HostBufferPreference::PreferReadCached=>matches!(mode,HostBufferCacheMode::VulkanCoherentCached|HostBufferCacheMode::MetalDefaultCache),
                HostBufferPreference::PreferUpload=>matches!(mode,HostBufferCacheMode::VulkanCoherentUncached|HostBufferCacheMode::MetalWriteCombined),
            };
            if matches{let (buffer,bytes)=pool.entries.remove(index);pool.cached_bytes-=bytes;return Ok(HostBufferAllocation{buffer,cache_mode:mode});}
        }
        self.create_host_buffer_with_preference(descriptor,preference)
    }

    /// Query actual cache mode of this host-visible app-owned buffer,
    /// including default and pooled allocations; device-local yields None.
    pub fn host_buffer_cache_mode(&self,buffer:&NativeBuffer)->Result<Option<HostBufferCacheMode>,GpuError>{
        if !self.owns_native_buffer(buffer)?{return Err(GpuError::InvalidDescriptor("foreign buffer cache query"));}
        if buffer.placement!=BufferPlacement::HostVisible{return Ok(None);}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.host_buffer_cache_mode(&buffer.vulkan).map(Some)}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.host_buffer_cache_mode(&buffer.metal).map(Some)}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }

    /// Consume an exclusive mutable graphics buffer and zero its entire
    /// described range before caching; private buffers use a normal native
    /// fill. This is ordinary reinitialization, not a secure-erasure claim.
    /// A false result drops only the passed handle.
    pub fn recycle_pooled_buffer(&self,pool:&mut NativeBufferPool,buffer:NativeBuffer)->Result<bool,GpuError>{
        if !self.owns_native_buffer(&buffer)?{return Err(GpuError::InvalidDescriptor("cannot recycle foreign buffer"));}
        let bytes=buffer.descriptor.size();
        if bytes>pool.maximum_bytes||buffer.immutable_indices.is_some(){return Ok(false);}
        #[cfg(any(target_os="macos",target_os="ios"))]
        let exclusive=Rc::strong_count(&buffer.metal)==1;
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        let exclusive=Rc::strong_count(&buffer.vulkan)==1;
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        let exclusive=false;
        if !exclusive{return Ok(false);}
        match buffer.placement{
            BufferPlacement::HostVisible=>{
                #[cfg(any(target_os="macos",target_os="ios"))]
                self.metal.initialize_buffer(&buffer.metal,bytes)?;
                #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
                self.vulkan.initialize_pooled_buffer(&buffer.vulkan,bytes)?;
            }
            BufferPlacement::DeviceLocal=>{
                self.fill_buffer(&buffer,0,bytes,0)?;
            }
        }
        while pool.entries.len()>=pool.maximum_entries||pool.cached_bytes+bytes>pool.maximum_bytes{
            let (_,removed)=pool.entries.remove(0);pool.cached_bytes-=removed;
        }
        pool.entries.push((buffer,bytes));pool.cached_bytes+=bytes;Ok(true)
    }

    pub fn create_buffer(&self, descriptor: BufferDescriptor) -> Result<NativeBuffer, GpuError> {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            let metal = self.metal.create_buffer(descriptor)?;
            self.metal.initialize_buffer(&metal, descriptor.size())?;
            Ok(NativeBuffer { backend: self.backend, descriptor, placement: BufferPlacement::HostVisible, immutable_indices: None, metal })
        }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { Ok(NativeBuffer { backend: self.backend, descriptor, placement: BufferPlacement::HostVisible, immutable_indices: None, vulkan: self.vulkan.create_buffer(descriptor)? }) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { let _ = descriptor; Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Create an ordinary zero-initialized host-visible graphics buffer with
    /// explicit CPU usage preference and actual selected cache-mode report.
    /// Coherent Vulkan memory remains mandatory; no noncoherent alias mapping.
    pub fn create_host_buffer_with_preference(&self,descriptor:BufferDescriptor,preference:HostBufferPreference)->Result<HostBufferAllocation,GpuError>{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {
            let (vulkan,flags)=self.vulkan.create_host_buffer_with_preference(descriptor,preference)?;
            let cache_mode=if flags&0x8!=0{HostBufferCacheMode::VulkanCoherentCached}else{HostBufferCacheMode::VulkanCoherentUncached};
            Ok(HostBufferAllocation{buffer:NativeBuffer{backend:self.backend,descriptor,placement:BufferPlacement::HostVisible,immutable_indices:None,vulkan},cache_mode})
        }
        #[cfg(any(target_os="macos",target_os="ios"))]
        {
            let (metal,cache_mode)=self.metal.create_host_buffer_with_preference(descriptor,preference)?;
            self.metal.initialize_buffer(&metal,descriptor.size())?;
            Ok(HostBufferAllocation{buffer:NativeBuffer{backend:self.backend,descriptor,placement:BufferPlacement::HostVisible,immutable_indices:None,metal},cache_mode})
        }
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {let _=(descriptor,preference);Err(GpuError::NotImplemented(self.backend))}
    }

    /// Borrow one bounded slice of an ordinary app-owned host-visible buffer
    /// for CPU reads without an extra staging copy. All native work on this
    /// same owner is Busy during the callback, including reentrant clones.
    /// The slice cannot escape the callback and no address is exposed.
    pub fn with_host_buffer_bytes<R,F>(&self,buffer:&NativeBuffer,offset:u64,length:usize,callback:F)->Result<R,GpuError>
    where F:for<'a> FnOnce(&'a [u8])->R{
        self.require_backend(buffer.backend)?;
        if buffer.placement!=BufferPlacement::HostVisible||length==0{return Err(GpuError::InvalidDescriptor("host borrow requires nonempty host-visible buffer range"));}
        buffer.descriptor.validate_range(offset,u64::try_from(length).map_err(|_|GpuError::SizeOverflow)?)?;
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.with_host_buffer_bytes(&buffer.vulkan,offset,length,callback)}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.with_host_buffer_bytes(&buffer.metal,offset,length,callback)}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {let _=callback;Err(GpuError::NotImplemented(self.backend))}
    }

    /// Mutable counterpart for dynamic owned vertex/uniform/storage data;
    /// immutable index owners are rejected. Exclusive owner guard restores
    /// availability even if application callback unwinds.
    pub fn with_host_buffer_bytes_mut<R,F>(&self,buffer:&NativeBuffer,offset:u64,length:usize,callback:F)->Result<R,GpuError>
    where F:for<'a> FnOnce(&'a mut [u8])->R{
        self.require_backend(buffer.backend)?;
        if buffer.placement!=BufferPlacement::HostVisible||buffer.immutable_indices.is_some()||length==0{return Err(GpuError::InvalidDescriptor("host mutable borrow requires ordinary mutable host-visible buffer range"));}
        buffer.descriptor.validate_range(offset,u64::try_from(length).map_err(|_|GpuError::SizeOverflow)?)?;
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.with_host_buffer_bytes_mut(&buffer.vulkan,offset,length,callback)}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.with_host_buffer_bytes_mut(&buffer.metal,offset,length,callback)}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {let _=callback;Err(GpuError::NotImplemented(self.backend))}
    }

    /// Fill a zero-initialized pooled transfer buffer directly, then native
    /// copy into an ordinary owned destination. No intermediate CPU Vec or
    /// write-buffer copy; callback completes before GPU submission.
    pub fn upload_buffer_from_staged_bytes<R,F>(&self,pool:&mut NativeBufferPool,destination:&NativeBuffer,destination_offset:u64,length:usize,callback:F)->Result<R,GpuError>
    where F:for<'a> FnOnce(&'a mut [u8])->R{
        self.check_host_borrow_allowed()?;
        if !self.owns_native_buffer(destination)?||destination.immutable_indices.is_some(){return Err(GpuError::InvalidDescriptor("staged upload requires owned mutable destination"));}
        let length64=u64::try_from(length).map_err(|_|GpuError::SizeOverflow)?;
        if length64>pool.maximum_bytes||!length64.is_multiple_of(4)||!destination_offset.is_multiple_of(4){return Err(GpuError::InvalidDescriptor("staged upload exceeds pool byte budget or alignment"));}
        let descriptor=BufferDescriptor::new(length64,BufferUsage::COPY_SOURCE)?;
        crate::command_state::validate_buffer_copy(descriptor,0,destination.descriptor,destination_offset,length64,false)?;
        let staging=self.acquire_pooled_host_buffer_with_preference(pool,descriptor,HostBufferPreference::PreferUpload)?;
        let result=self.with_host_buffer_bytes_mut(&staging.buffer,0,length,callback)?;
        self.copy_buffer(&staging.buffer,0,destination,destination_offset,length64)?;
        // Completed operation is not invalidated by optional cache admission.
        let _=self.recycle_pooled_buffer(pool,staging.buffer);
        Ok(result)
    }

    /// Native copy from an app-owned source to cached host-visible staging;
    /// callback reads the exact initialized range without a second host copy.
    pub fn read_buffer_with_staged_bytes<R,F>(&self,pool:&mut NativeBufferPool,source:&NativeBuffer,source_offset:u64,length:usize,callback:F)->Result<R,GpuError>
    where F:for<'a> FnOnce(&'a [u8])->R{
        self.check_host_borrow_allowed()?;
        if !self.owns_native_buffer(source)?{return Err(GpuError::InvalidDescriptor("staged readback requires owned source"));}
        let length64=u64::try_from(length).map_err(|_|GpuError::SizeOverflow)?;
        if length64>pool.maximum_bytes||!length64.is_multiple_of(4)||!source_offset.is_multiple_of(4){return Err(GpuError::InvalidDescriptor("staged readback exceeds pool byte budget or alignment"));}
        let descriptor=BufferDescriptor::new(length64,BufferUsage::COPY_DESTINATION)?;
        crate::command_state::validate_buffer_copy(source.descriptor,source_offset,descriptor,0,length64,false)?;
        let staging=self.acquire_pooled_host_buffer_with_preference(pool,descriptor,HostBufferPreference::PreferReadCached)?;
        self.copy_buffer(source,source_offset,&staging.buffer,0,length64)?;
        let result=self.with_host_buffer_bytes(&staging.buffer,0,length,callback)?;
        let _=self.recycle_pooled_buffer(pool,staging.buffer);
        Ok(result)
    }

    /// Device-local graphics storage, initialized to zero on the native GPU.
    /// No direct map is exposed. Explicit staging uploads require 4-byte alignment.
    pub fn create_buffer_with_placement(&self, descriptor: BufferDescriptor, placement: BufferPlacement) -> Result<NativeBuffer, GpuError> {
        if placement == BufferPlacement::HostVisible { return self.create_buffer(descriptor); }
        if !descriptor.size().is_multiple_of(4) || !descriptor.usage().contains(BufferUsage::COPY_DESTINATION) {
            return Err(GpuError::InvalidDescriptor("device-local buffer requires aligned size and copy destination usage"));
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { Ok(NativeBuffer { backend: self.backend, descriptor, placement, immutable_indices: None, metal: self.metal.create_device_buffer(descriptor)? }) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { Ok(NativeBuffer { backend: self.backend, descriptor, placement, immutable_indices: None, vulkan: self.vulkan.create_device_buffer(descriptor)? }) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Upload owned native-endian index bytes once and make the returned buffer
    /// read-only through the public API. Retained CPU bounds avoid index GPU
    /// readback during validation of subsequent draw spans.
    pub fn create_immutable_index_buffer(&self, mut bytes: Vec<u8>, format: crate::api::IndexFormat, placement: BufferPlacement) -> Result<NativeBuffer, GpuError> {
        let length = bytes.len();
        if length == 0 || length > 256 * 1024 * 1024 || !length.is_multiple_of(format.bytes() as usize) {
            return Err(GpuError::InvalidDescriptor("immutable index bytes must be nonempty, complete and at most 256 MiB"));
        }
        let native_size = if placement == BufferPlacement::DeviceLocal { length.checked_add(3).ok_or(GpuError::SizeOverflow)? & !3 } else { length };
        bytes.resize(native_size, 0);
        let mut buffer = self.create_buffer_with_placement(BufferDescriptor::new(native_size as u64,
            BufferUsage::INDEX | BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?, placement)?;
        self.write_buffer(&buffer, 0, &bytes)?;
        bytes.truncate(length);
        buffer.immutable_indices = Some(Rc::new(crate::render_plan::ImmutableIndexData::new(bytes, format)?));
        // No writable alias was ever published. All public write/fill/copy/compute
        // destinations require COPY_DESTINATION or STORAGE, neither of which remains.
        buffer.descriptor = BufferDescriptor::new(native_size as u64, BufferUsage::INDEX | BufferUsage::COPY_SOURCE)?;
        Ok(buffer)
    }

    /// Internal only: wrap an exclusive reusable staging lease with the
    /// exact requested descriptor, not the potentially larger native capacity.
    fn private_staging(&self, size: u64) -> Result<NativeBuffer, GpuError> {
        let descriptor = BufferDescriptor::new(size, BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?;
        let bytes = usize::try_from(size).map_err(|_| GpuError::SizeOverflow)?;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { Ok(NativeBuffer { backend: self.backend, descriptor, placement: BufferPlacement::HostVisible, immutable_indices: None, metal: self.metal.staging(bytes)? }) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { Ok(NativeBuffer { backend: self.backend, descriptor, placement: BufferPlacement::HostVisible, immutable_indices: None, vulkan: self.vulkan.staging(bytes)? }) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { let _ = (descriptor, bytes); Err(GpuError::NotImplemented(self.backend)) }
    }

    pub fn write_buffer(&self, buffer: &NativeBuffer, offset: u64, bytes: &[u8]) -> Result<(), GpuError> {
        self.require_backend(buffer.backend)?;
        if !buffer.descriptor.usage().contains(BufferUsage::COPY_DESTINATION) {
            return Err(GpuError::InvalidDescriptor("native buffer lacks copy destination usage"));
        }
        let length = u64::try_from(bytes.len()).map_err(|_| GpuError::SizeOverflow)?;
        buffer.descriptor.validate_range(offset, length)?;
        if buffer.placement == BufferPlacement::DeviceLocal {
            if length == 0 { return Ok(()); }
            if !offset.is_multiple_of(4) || !length.is_multiple_of(4) {
                return Err(GpuError::InvalidDescriptor("device-local upload must be 4-byte aligned"));
            }
            let staging = self.private_staging(length)?;
            self.write_buffer(&staging, 0, bytes)?;
            return self.copy_buffer(&staging, 0, buffer, offset, length);
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { self.metal.write_buffer(&buffer.metal, offset, bytes) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { self.vulkan.write_buffer(&buffer.vulkan, offset, bytes) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    pub fn read_buffer(&self, buffer: &NativeBuffer, offset: u64, bytes: &mut [u8]) -> Result<(), GpuError> {
        self.require_backend(buffer.backend)?;
        if !buffer.descriptor.usage().contains(BufferUsage::COPY_SOURCE) {
            return Err(GpuError::InvalidDescriptor("native buffer lacks copy source usage"));
        }
        let length = u64::try_from(bytes.len()).map_err(|_| GpuError::SizeOverflow)?;
        buffer.descriptor.validate_range(offset, length)?;
        if buffer.placement == BufferPlacement::DeviceLocal {
            if length == 0 { return Ok(()); }
            let aligned = offset & !3;
            let end = offset.checked_add(length).and_then(|n| n.checked_add(3)).ok_or(GpuError::SizeOverflow)? & !3;
            let span = end - aligned;
            let staging = self.private_staging(span)?;
            self.copy_buffer(buffer, aligned, &staging, 0, span)?;
            return self.read_buffer(&staging, offset - aligned, bytes);
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { self.metal.read_buffer(&buffer.metal, offset, bytes) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { self.vulkan.read_buffer(&buffer.vulkan, offset, bytes) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Upload independent caller byte slices into one owned buffer. Device-local
    /// ranges share one CPU-visible staging allocation and one native batch copy.
    pub fn write_buffer_regions(&self, buffer: &NativeBuffer, writes: &[BufferWrite<'_>]) -> Result<(), GpuError> {
        self.require_backend(buffer.backend)?;
        if writes.is_empty() || writes.len() > 4096 || !buffer.descriptor.usage().contains(BufferUsage::COPY_DESTINATION) {
            return Err(GpuError::InvalidDescriptor("buffer write batch requires 1..4096 regions and destination usage"));
        }
        let mut spans = Vec::with_capacity(writes.len());
        let mut copies = Vec::with_capacity(writes.len());
        let mut total = 0u64;
        for write in writes {
            let size = u64::try_from(write.bytes.len()).map_err(|_| GpuError::SizeOverflow)?;
            buffer.descriptor.validate_range(write.offset, size)?;
            if size == 0 || buffer.placement == BufferPlacement::DeviceLocal && (!write.offset.is_multiple_of(4) || !size.is_multiple_of(4)) {
                return Err(GpuError::InvalidDescriptor("buffer write regions must be nonempty and device-local uploads aligned to four bytes"));
            }
            spans.push((write.offset, write.offset + size));
            copies.push(BufferCopyRegion { source_offset: total, destination_offset: write.offset, size });
            total = total.checked_add(size).ok_or(GpuError::SizeOverflow)?;
        }
        spans.sort_unstable();
        if spans.windows(2).any(|pair| pair[0].1 > pair[1].0) { return Err(GpuError::InvalidDescriptor("overlapping buffer write destinations")); }
        if buffer.placement != BufferPlacement::DeviceLocal {
            for write in writes { self.write_buffer(buffer, write.offset, write.bytes)?; }
            return Ok(());
        }
        let staging = self.private_staging(total)?;
        for (write, copy) in writes.iter().zip(&copies) { self.write_buffer(&staging, copy.source_offset, write.bytes)?; }
        self.copy_buffer_batch(&staging, buffer, &copies)
    }

    /// Read independent byte slices from one initialized owned native buffer.
    /// Device-local regions expand only to the native four-byte copy alignment;
    /// no alignment prefix/suffix is copied into the caller's output.
    pub fn read_buffer_regions(&self, buffer: &NativeBuffer, reads: &mut [BufferRead<'_>]) -> Result<(), GpuError> {
        self.require_backend(buffer.backend)?;
        if reads.is_empty() || reads.len() > 4096 || !buffer.descriptor.usage().contains(BufferUsage::COPY_SOURCE) {
            return Err(GpuError::InvalidDescriptor("buffer read batch requires 1..4096 regions and source usage"));
        }
        let mut prefixes = Vec::with_capacity(reads.len());
        let mut copies = Vec::with_capacity(reads.len());
        let mut total = 0u64;
        for read in reads.iter() {
            let size = u64::try_from(read.output.len()).map_err(|_| GpuError::SizeOverflow)?;
            buffer.descriptor.validate_range(read.offset, size)?;
            if size == 0 { return Err(GpuError::InvalidDescriptor("buffer read regions must be nonempty")); }
            if buffer.placement == BufferPlacement::DeviceLocal {
                let start = read.offset & !3;
                let end = read.offset.checked_add(size).and_then(|v| v.checked_add(3)).ok_or(GpuError::SizeOverflow)? & !3;
                let aligned = end - start;
                buffer.descriptor.validate_range(start, aligned)?;
                prefixes.push(read.offset - start);
                copies.push(BufferCopyRegion { source_offset: start, destination_offset: total, size: aligned });
                total = total.checked_add(aligned).ok_or(GpuError::SizeOverflow)?;
            }
        }
        if buffer.placement != BufferPlacement::DeviceLocal {
            for read in reads.iter_mut() { self.read_buffer(buffer, read.offset, read.output)?; }
            return Ok(());
        }
        let staging = self.private_staging(total)?;
        self.copy_buffer_batch(buffer, &staging, &copies)?;
        for ((read, copy), prefix) in reads.iter_mut().zip(&copies).zip(prefixes) {
            self.read_buffer(&staging, copy.destination_offset + prefix, read.output)?;
        }
        Ok(())
    }

    /// Submit one real native buffer copy and wait for completion before
    /// returning. The portable initial path requires 4-byte-aligned regions.
    /// Submit an ordinary native buffer copy without immediately waiting.
    /// One outstanding operation per owner; other work returns DeviceBusy.
    pub fn copy_buffer_async(&self,source:&NativeBuffer,source_offset:u64,destination:&NativeBuffer,destination_offset:u64,size:u64)->Result<NativeBufferCopySubmission,GpuError>{
        self.require_backend(source.backend)?;self.require_backend(destination.backend)?;
        if !source_offset.is_multiple_of(4)||!destination_offset.is_multiple_of(4)||!size.is_multiple_of(4){return Err(GpuError::InvalidDescriptor("async buffer copy alignment"));}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {
            crate::command_state::validate_buffer_copy(source.descriptor,source_offset,destination.descriptor,destination_offset,size,Rc::ptr_eq(&source.vulkan,&destination.vulkan))?;
            Ok(NativeBufferCopySubmission{_private:std::marker::PhantomData,native:self.vulkan.copy_buffer_async(&source.vulkan,source_offset,&destination.vulkan,destination_offset,size)?})
        }
        #[cfg(any(target_os="macos",target_os="ios"))]
        {
            crate::command_state::validate_buffer_copy(source.descriptor,source_offset,destination.descriptor,destination_offset,size,Rc::ptr_eq(&source.metal,&destination.metal))?;
            Ok(NativeBufferCopySubmission{_private:std::marker::PhantomData,native:self.metal.copy_buffer_async(&source.metal,source_offset,&destination.metal,destination_offset,size)?})
        }
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }

    /// Bounded owner-local native pipeline retention, distinct from the
    /// Vulkan driver-internal cache. Budget covers retained source bytes;
    /// driver pipeline object allocation and external clones are not counted.
    pub fn create_render_pipeline_cache(&self,maximum_entries:usize,maximum_shader_bytes:usize)->Result<NativeRenderPipelineCache,GpuError>{
        if !(1..=64).contains(&maximum_entries)||maximum_shader_bytes==0||maximum_shader_bytes>64*1024*1024{return Err(GpuError::InvalidDescriptor("render pipeline cache limits"));}
        Ok(NativeRenderPipelineCache{device:self.clone(),entries:std::collections::VecDeque::with_capacity(maximum_entries),maximum_entries,maximum_shader_bytes,shader_bytes:0,hits:0,misses:0,evictions:0})
    }


    /// Bound retained storage-buffer and storage-image graph pipelines on
    /// this owner. Exact shader metadata and both generated source forms
    /// participate in equality, not a hash or arbitrary caller shader.
    pub fn create_compute_pipeline_cache(&self,maximum_entries:usize,maximum_shader_bytes:usize)->Result<NativeComputePipelineCache,GpuError>{
        if !(1..=64).contains(&maximum_entries)||maximum_shader_bytes==0||maximum_shader_bytes>64*1024*1024{return Err(GpuError::InvalidDescriptor("compute pipeline cache limits"));}
        Ok(NativeComputePipelineCache{device:self.clone(),entries:std::collections::VecDeque::with_capacity(maximum_entries),maximum_entries,maximum_shader_bytes,shader_bytes:0,hits:0,misses:0,evictions:0})
    }

    pub fn pipeline_cache_status(&self)->NativePipelineCacheStatus{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.pipeline_cache_status()}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows")))]
        {NativePipelineCacheStatus::Unsupported}
    }
    /// Drop the driver-owned in-memory cache; existing pipelines remain valid.
    /// The next graphics/compute pipeline lazily creates a fresh empty cache.
    pub fn reset_pipeline_cache(&self)->Result<(),GpuError>{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.reset_pipeline_cache()}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }

    pub fn supports_async_buffer_copy(&self)->bool{matches!(self.backend,Backend::Vulkan|Backend::Metal)}

    pub fn copy_buffer(&self, source: &NativeBuffer, source_offset: u64,
        destination: &NativeBuffer, destination_offset: u64, size: u64) -> Result<(), GpuError> {
        self.require_backend(source.backend)?;
        self.require_backend(destination.backend)?;
        if !source_offset.is_multiple_of(4) || !destination_offset.is_multiple_of(4) || !size.is_multiple_of(4) {
            return Err(GpuError::InvalidDescriptor("native buffer copy must be 4-byte aligned"));
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            crate::command_state::validate_buffer_copy(source.descriptor, source_offset, destination.descriptor,
                destination_offset, size, Rc::ptr_eq(&source.metal, &destination.metal))?;
            self.metal.copy_buffer(&source.metal, source_offset, &destination.metal, destination_offset, size)
        }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        {
            crate::command_state::validate_buffer_copy(source.descriptor, source_offset, destination.descriptor,
                destination_offset, size, Rc::ptr_eq(&source.vulkan, &destination.vulkan))?;
            self.vulkan.copy_buffer(&source.vulkan, source_offset, &destination.vulkan, destination_offset, size)
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    /// One native submission for several aligned copies between distinct buffers.
    /// Destination regions must not overlap; source read ranges may overlap.
    fn validate_buffer_copy_batch(&self, source: &NativeBuffer, destination: &NativeBuffer, regions: &[BufferCopyRegion]) -> Result<(), GpuError> {
        self.require_backend(source.backend)?; self.require_backend(destination.backend)?;
        if regions.is_empty() || regions.len() > 4096 { return Err(GpuError::InvalidDescriptor("buffer copy batch count limit")); }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let same = Rc::ptr_eq(&source.metal, &destination.metal);
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        let same = Rc::ptr_eq(&source.vulkan, &destination.vulkan);
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        let same = false;
        let mut destinations = Vec::with_capacity(regions.len());
        let mut sources = Vec::new();
        for region in regions {
            if !region.source_offset.is_multiple_of(4) || !region.destination_offset.is_multiple_of(4) || !region.size.is_multiple_of(4) {
                return Err(GpuError::InvalidDescriptor("buffer copy batch alignment"));
            }
            crate::command_state::validate_buffer_copy(source.descriptor, region.source_offset, destination.descriptor,
                region.destination_offset, region.size, same)?;
            if same{
                // Metal's native same-buffer copy documentation requires a gap
                // at least as large as the region; keep exact adjacency conservative.
                if self.backend==Backend::Metal&&region.source_offset.abs_diff(region.destination_offset)<=region.size{return Err(GpuError::InvalidDescriptor("Metal same-buffer batch requires nonadjacent copy spans"));}
                sources.push((region.source_offset,region.source_offset+region.size));
            }
            destinations.push((region.destination_offset, region.destination_offset + region.size));
        }
        destinations.sort_unstable();
        if destinations.windows(2).any(|pair| pair[0].1 > pair[1].0) { return Err(GpuError::InvalidDescriptor("overlapping buffer copy destinations")); }
        if same{
            // Each source interval must be disjoint from every destination
            // interval in a same-resource native batch (not just its own).
            sources.sort_unstable();let mut j=0;
            for (start,end) in sources{
                while j<destinations.len()&&destinations[j].1<=start{j+=1;}
                if j<destinations.len()&&destinations[j].0<end{return Err(GpuError::InvalidDescriptor("same-buffer copy source and destination sets overlap"));}
            }
        }
        Ok(())
    }

    /// Synchronous native batch with common checked ranges.
    pub fn copy_buffer_batch(&self,source:&NativeBuffer,destination:&NativeBuffer,regions:&[BufferCopyRegion])->Result<(),GpuError>{
        self.validate_buffer_copy_batch(source,destination,regions)?;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { self.metal.copy_buffer_batch(&source.metal, &destination.metal, regions) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { self.vulkan.copy_buffer_batch(&source.vulkan, &destination.vulkan, regions) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }


    /// Actual asynchronous native copy of several checked independent regions.
    /// One ticket owns both resources and all recorded copies; no overlap or
    /// second owner submission is admitted before completion.
    pub fn copy_buffer_batch_async(&self,source:&NativeBuffer,destination:&NativeBuffer,regions:&[BufferCopyRegion])->Result<NativeBufferCopySubmission,GpuError>{
        self.validate_buffer_copy_batch(source,destination,regions)?;
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {Ok(NativeBufferCopySubmission{_private:std::marker::PhantomData,native:self.vulkan.copy_buffer_batch_async(&source.vulkan,&destination.vulkan,regions)?})}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {Ok(NativeBufferCopySubmission{_private:std::marker::PhantomData,native:self.metal.copy_buffer_batch_async(&source.metal,&destination.metal,regions)?})}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }
    /// Fill one checked owned buffer range with a repeated byte, without staging.
    pub fn fill_buffer(&self, buffer: &NativeBuffer, offset: u64, size: u64, value: u8) -> Result<(), GpuError> {
        self.fill_buffer_regions(buffer, &[BufferFillRegion { offset, size, value }])
    }

    /// Fill up to 4096 independent aligned buffer ranges in one native submission.
    /// Overlap is rejected; bytes outside the submitted ranges are preserved.
    pub fn fill_buffer_regions(&self, buffer: &NativeBuffer, regions: &[BufferFillRegion]) -> Result<(), GpuError> {
        self.require_backend(buffer.backend)?;
        if regions.is_empty() || regions.len() > 4096 || !buffer.descriptor.usage().contains(BufferUsage::COPY_DESTINATION) {
            return Err(GpuError::InvalidDescriptor("buffer fill requires 1..4096 ranges and destination usage"));
        }
        let mut spans = Vec::with_capacity(regions.len());
        for region in regions {
            if region.size == 0 || !region.offset.is_multiple_of(4) || !region.size.is_multiple_of(4) {
                return Err(GpuError::InvalidDescriptor("buffer fill requires nonempty four-byte-aligned ranges"));
            }
            buffer.descriptor.validate_range(region.offset, region.size)?;
            spans.push((region.offset, region.offset + region.size));
        }
        spans.sort_unstable();
        if spans.windows(2).any(|pair| pair[0].1 > pair[1].0) {
            return Err(GpuError::InvalidDescriptor("buffer fill ranges overlap"));
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { self.metal.fill_buffer_regions(&buffer.metal, regions) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { self.vulkan.fill_buffer_regions(&buffer.vulkan, regions) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Execute 1..64 ordered fills and copies in one native submission.
    /// Each operation may consume bytes previously written in this same batch.
    /// Buffer copies are restricted to independently owned buffers.
    pub fn execute_buffer_commands(&self, commands: &[BufferCommand<'_>]) -> Result<(), GpuError> {
        if commands.is_empty() || commands.len() > 64 { return Err(GpuError::InvalidDescriptor("ordered buffer command count must be 1..64")); }
        self.execute_transfer_commands(&commands.iter().copied().map(TransferCommand::Buffer).collect::<Vec<_>>())
    }

    /// Native asynchronously submitted 1..64 ordered ordinary buffer fills
    /// and copies. Dependency barriers/order match the synchronous executor;
    /// ticket holds every referenced owner until completion.
    pub fn execute_buffer_commands_async(&self,commands:&[BufferCommand<'_>])->Result<NativeBufferSubmission,GpuError>{
        self.execute_buffer_commands_async_inner(commands,false)
    }
    /// Profile the queue interval of this ordinary owned buffer batch.
    pub fn execute_buffer_commands_profiled_async(&self,commands:&[BufferCommand<'_>])->Result<NativeBufferSubmission,GpuError>{
        self.execute_buffer_commands_async_inner(commands,true)
    }
    /// Documented native Metal scalar limits; no synthetic Vulkan equivalent.
    pub fn metal_limits(&self)->Result<Option<MetalDeviceLimits>,GpuError>{
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.native_limits().map(Some)}
        #[cfg(not(any(target_os="macos",target_os="ios")))]
        {Ok(None)}
    }

    /// Actual Vulkan core capability query (cached on this physical owner).
    /// None denotes a non-Vulkan backend, not zero feature support.
    pub fn vulkan_limits(&self)->Result<Option<VulkanDeviceLimits>,GpuError>{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.native_limits().map(Some)}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows")))]
        {Ok(None)}
    }
    /// Actual device tick period where finite and positive. With raw modular
    /// timestamp ticks this gives an interval estimate only within one wrap.
    pub fn vulkan_timestamp_period_ns(&self)->Result<Option<f32>,GpuError>{Ok(self.vulkan_limits()?.and_then(|limits|limits.timestamp_period_ns))}
    pub fn vulkan_timestamp_valid_bits(&self)->Option<u32>{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.timestamp_valid_bits()}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows")))]
        {None}
    }
    fn execute_buffer_commands_async_inner(&self,commands:&[BufferCommand<'_>],profiled:bool)->Result<NativeBufferSubmission,GpuError>{
        if commands.is_empty()||commands.len()>64{return Err(GpuError::InvalidDescriptor("async ordered buffer command count must be 1..64"));}
        for command in commands{self.validate_transfer_buffer(*command)?;}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios"))]
        macro_rules! prepared_buffer_commands{
            ($backend:ident)=>{{
                use crate::render_plan::{PreparedTransferCommand as Transfer,PreparedBufferCommand as Buffer};
                commands.iter().map(|command|match *command{
                    BufferCommand::Fill{buffer,region}=>Transfer::Buffer(Buffer::Fill(&buffer.$backend,region)),
                    BufferCommand::Copy{source,destination,region}=>Transfer::Buffer(Buffer::Copy(&source.$backend,&destination.$backend,region)),
                }).collect::<Vec<_>>()
            }};
        }
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {Ok(NativeBufferCopySubmission{_private:std::marker::PhantomData,native:self.vulkan.execute_buffer_commands_async(&prepared_buffer_commands!(vulkan),profiled)?})}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {Ok(NativeBufferCopySubmission{_private:std::marker::PhantomData,native:self.metal.execute_buffer_commands_async(&prepared_buffer_commands!(metal),profiled)?})}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }

    /// Dispatch a graph-generated bounded vec4 compute map through the native
    /// pipeline. The map source is immutable and created only by the typed
    /// graph; arbitrary unvalidated shader execution is not accepted here.
    pub fn create_image_compute_pipeline(&self, shader: &crate::shader::ComputeImageMapShader) -> Result<NativeImageComputePipeline, GpuError> {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { Ok(NativeImageComputePipeline { backend: self.backend, shader: Rc::new(shader.clone()), metal: self.metal.create_image_compute_pipeline(shader)? }) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { Ok(NativeImageComputePipeline { backend: self.backend, shader: Rc::new(shader.clone()), vulkan: self.vulkan.create_image_compute_pipeline(shader)? }) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { let _ = shader; Err(GpuError::NotImplemented(self.backend)) }
    }

    pub fn dispatch_image_compute(&self, shader: &crate::shader::ComputeImageMapShader, source: &NativeTexture, destination: &NativeTexture) -> Result<(), GpuError> {
        let pipeline = self.create_image_compute_pipeline(shader)?;
        self.dispatch_image_compute_pipeline(&pipeline, source, destination)
    }

    /// Transform every pixel through the bounded typed storage-image shader.
    /// All textures must be distinct owned storage resources with matching declared formats; this entry selects base mip.
    pub fn dispatch_image_compute_pipeline(&self, pipeline: &NativeImageComputePipeline, source: &NativeTexture, destination: &NativeTexture) -> Result<(), GpuError> {
        self.dispatch_image_compute_inner(pipeline, (source,0), None, (destination,0))
    }

    pub fn dispatch_image_compute_zip(&self, shader: &crate::shader::ComputeImageMapShader, sources: [&NativeTexture; 2], destination: &NativeTexture) -> Result<(), GpuError> {
        let pipeline = self.create_image_compute_pipeline(shader)?;
        self.dispatch_image_compute_pipeline_zip(&pipeline, sources, destination)
    }

    pub fn dispatch_image_compute_pipeline_zip(&self, pipeline: &NativeImageComputePipeline, sources: [&NativeTexture; 2], destination: &NativeTexture) -> Result<(), GpuError> {
        self.dispatch_image_compute_inner(pipeline, (sources[0],0), Some((sources[1],0)), (destination,0))
    }

    /// Same-coordinate storage map over explicitly selected mip levels of owned textures.
    pub fn dispatch_image_compute_pipeline_level(&self,pipeline:&NativeImageComputePipeline,source:(&NativeTexture,u32),destination:(&NativeTexture,u32)) -> Result<(),GpuError> {
        self.dispatch_image_compute_inner(pipeline,source,None,destination)
    }

    pub fn dispatch_image_compute_pipeline_zip_levels(&self,pipeline:&NativeImageComputePipeline,sources:[(&NativeTexture,u32);2],destination:(&NativeTexture,u32)) -> Result<(),GpuError> {
        self.dispatch_image_compute_inner(pipeline,sources[0],Some(sources[1]),destination)
    }

    fn dispatch_image_compute_inner(&self,pipeline:&NativeImageComputePipeline,source:(&NativeTexture,u32),second:Option<(&NativeTexture,u32)>,destination:(&NativeTexture,u32)) -> Result<(),GpuError> {
        self.execute_image_compute_passes(&[NativeImageComputePass { pipeline,source,second,destination }])
    }

    fn validate_image_compute_pass(&self,pass:NativeImageComputePass<'_>) -> Result<[crate::Extent2d;3],GpuError> {
        let NativeImageComputePass { pipeline,source,second,destination }=pass;
        let (source,source_mip)=source; let (destination,destination_mip)=destination;
        self.require_backend(pipeline.backend)?; self.require_backend(source.backend)?; self.require_backend(destination.backend)?;
        if pipeline.shader.source_count()!=1+u8::from(second.is_some()) || (same_native_texture(source,destination)&&source_mip==destination_mip) || second.is_some_and(|(texture,level)| (same_native_texture(source,texture)&&source_mip==level)||(same_native_texture(texture,destination)&&level==destination_mip)) {
            return Err(GpuError::InvalidDescriptor("image map requires distinct owned mip subresources"));
        }
        let extent=source.descriptor.extent().mip(source_mip)?;
        let dest_extent=destination.descriptor.extent().mip(destination_mip)?;
        let second_extent=second.map(|(texture,level)|texture.descriptor.extent().mip(level)).transpose()?.unwrap_or(extent);
        for (texture,level,expected) in [(source,source_mip,pipeline.shader.source_format()),(destination,destination_mip,pipeline.shader.format())].into_iter().chain(second.map(|(texture,level)|(texture,level,pipeline.shader.second_format().unwrap_or(pipeline.shader.source_format())))) {
            self.require_backend(texture.backend)?;
            let descriptor=texture.descriptor;
            if descriptor.format()!=expected || descriptor.samples()!=1 || level>=descriptor.mip_levels() || !descriptor.usage().contains(TextureUsage::STORAGE) {
                return Err(GpuError::InvalidDescriptor("image map requires exact typed storage mip formats"));
            }
        }
        Ok([extent,dest_extent,second_extent])
    }

    /// Execute 1..64 dependent ordinary image-map passes in one native
    /// submission. Every pass is fully preflighted before encoding. Mip subresources
    /// remain distinct within a pass; later passes may consume earlier outputs.
    pub fn execute_image_compute_passes(&self,passes:&[NativeImageComputePass<'_>])->Result<(),GpuError>{
        if passes.is_empty()||passes.len()>64{return Err(GpuError::InvalidDescriptor("image compute sequence requires 1..64 passes"));}
        let rectangles=passes.iter().map(|&pass|Ok(NativeImageRegionComputePass{pass,rect:ImageComputeRect{x:0,y:0,extent:pass.source.0.descriptor.extent().mip(pass.source.1)?}})).collect::<Result<Vec<_>,GpuError>>()?;
        self.execute_image_compute_regions(&rectangles)
    }
    /// Same-coordinate transforms restricted to an explicitly bounded rectangle.
    /// Partial writes preserve surrounding initialized pixels; later passes may
    /// consume earlier outputs. One submission with immutable per-rect uniforms.
    pub fn execute_image_compute_regions(&self,passes:&[NativeImageRegionComputePass<'_>])->Result<(),GpuError>{
        if passes.is_empty()||passes.len()>64{return Err(GpuError::InvalidDescriptor("image compute sequence requires 1..64 passes"));}
        let mut mapped=Vec::with_capacity(passes.len());
        for region in passes{
            let extents=self.validate_image_compute_pass(region.pass)?;if extents[0]!=extents[1]||extents[0]!=extents[2]{return Err(GpuError::InvalidDescriptor("legacy image maps require matched mip extents"));}
            let origin=[region.rect.x,region.rect.y];mapped.push(NativeImageMappedComputePass{pass:region.pass,mapping:ImageComputeMapping{source_origin:origin,destination_origin:origin,second_origin:region.pass.second.map(|_|origin),extent:region.rect.extent}});
        }
        self.execute_image_compute_mapped_regions(&mapped)
    }
    /// Same local rectangle with independently checked source/dest origins and
    /// texture extents. No scaling, random indexing, or read-write aliasing.
    pub fn execute_image_compute_mapped_regions(&self,passes:&[NativeImageMappedComputePass<'_>])->Result<(),GpuError>{
        if passes.is_empty()||passes.len()>64{return Err(GpuError::InvalidDescriptor("image compute sequence requires 1..64 passes"));}
        let mut plans=Vec::with_capacity(passes.len());
        for region in passes{
            let full=self.validate_image_compute_pass(region.pass)?;let mapping=region.mapping;
            if mapping.second_origin.is_some()!=region.pass.second.is_some(){return Err(GpuError::InvalidDescriptor("mapped rectangle requires origin for each source"));}
            for (origin,extent) in [mapping.source_origin,mapping.destination_origin,mapping.second_origin.unwrap_or([0;2])].into_iter().zip(full).take(2+usize::from(region.pass.second.is_some())){
                if origin[0].checked_add(mapping.extent.width()).is_none_or(|x|x>extent.width()) || origin[1].checked_add(mapping.extent.height()).is_none_or(|y|y>extent.height()){return Err(GpuError::InvalidDescriptor("image compute rectangle outside mip"));}
            }
            let second=mapping.second_origin.unwrap_or([0;2]);let key=[mapping.source_origin[0],mapping.source_origin[1],mapping.destination_origin[0],mapping.destination_origin[1],second[0],second[1],mapping.extent.width(),mapping.extent.height()];
            let partial=mapping.destination_origin!=[0;2]||mapping.extent!=full[1];
            plans.push((key,partial,region.pass.pipeline.shader.dispatch_groups(mapping.extent)?));
        }
        let descriptor=BufferDescriptor::new(32,BufferUsage::UNIFORM|BufferUsage::COPY_DESTINATION)?;
        let mut bounds=std::collections::BTreeMap::new();
        for &(key,_,_) in &plans {
            if let std::collections::btree_map::Entry::Vacant(entry)=bounds.entry(key){
                let mut bytes=[0;32];for (chunk,value) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(key){chunk.copy_from_slice(&value.to_ne_bytes());}
                entry.insert(self.compute_uniform_buffer(descriptor,&bytes)?);
            }
        }
        #[cfg(any(target_os="macos",target_os="ios"))]
        {let native:Vec<_>=passes.iter().zip(plans).map(|(region,(key,partial,groups))|{let pass=&region.pass;PreparedImageComputePass{
            pipeline:&pass.pipeline.metal,source:(&pass.source.0.metal,pass.source.0.descriptor,pass.source.1),
            second:pass.second.map(|(texture,level)|(&texture.metal,texture.descriptor,level)),destination:(&pass.destination.0.metal,pass.destination.0.descriptor,pass.destination.1),
            formats:[Some(pass.pipeline.shader.source_format()),Some(pass.pipeline.shader.format()),pass.pipeline.shader.second_format()],groups,bounds:&bounds[&key].metal,partial,
        }}).collect();self.metal.dispatch_image_compute_passes(&native)}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {let native:Vec<_>=passes.iter().zip(plans).map(|(region,(key,partial,groups))|{let pass=&region.pass;PreparedImageComputePass{
            pipeline:&pass.pipeline.vulkan,source:(&pass.source.0.vulkan,pass.source.0.descriptor,pass.source.1),
            second:pass.second.map(|(texture,level)|(&texture.vulkan,texture.descriptor,level)),destination:(&pass.destination.0.vulkan,pass.destination.0.descriptor,pass.destination.1),
            formats:[Some(pass.pipeline.shader.source_format()),Some(pass.pipeline.shader.format()),pass.pipeline.shader.second_format()],groups,bounds:&bounds[&key].vulkan,partial,
        }}).collect();self.vulkan.dispatch_image_compute_passes(&native)}
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        {let _=(plans,bounds);Err(GpuError::NotImplemented(self.backend))}
    }

    fn shaped_storage_proxy<'a>(&self,proxies:&mut Vec<ShapedStorageProxy<'a>>,reference:(&'a NativeImage,u32,u32))->Result<usize,GpuError>{
        use crate::image::{ImageShape,ImageUsage};let (image,mip,layer)=reference;
        if let Some(index)=proxies.iter().position(|prior|Rc::ptr_eq(&prior.image.initialized,&image.initialized)&&prior.mip==mip&&prior.layer==layer){return Ok(index);}
        self.require_backend(image.backend)?;let d=image.descriptor;
        let format=d.format().color_texture_format().filter(|format|format.supports_graph_storage()).ok_or(GpuError::InvalidDescriptor("unsupported shaped storage format"))?;
        if d.samples()!=1||!matches!(d.shape(),ImageShape::D2{..}|ImageShape::Cube{..})||!d.usage().contains(ImageUsage::STORAGE){return Err(GpuError::InvalidDescriptor("shaped compute requires typed single-sample owned 2D storage layer"));}
        let index=d.subresource_index(mip,layer)?;let e=d.extent().mip(mip)?;let descriptor=TextureDescriptor::new(crate::Extent2d::new(e.width(),e.height())?,format,1,1,TextureUsage::STORAGE)?;
        #[cfg(any(target_os="macos",target_os="ios"))]
        let texture=NativeTexture{backend:self.backend,descriptor,metal:self.metal.shaped_subresource_proxy(&image.metal,mip,layer,descriptor,image.initialized[index].get())?};
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        let texture=NativeTexture{backend:self.backend,descriptor,vulkan:self.vulkan.shaped_subresource_proxy(&image.vulkan,mip,layer,descriptor)?};
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        let texture={let _=descriptor;return Err(GpuError::NotImplemented(self.backend));};
        let slot=proxies.len();proxies.push(ShapedStorageProxy{image,mip,layer,index,texture});Ok(slot)
    }
    fn mixed_storage_target<'a>(&self,proxies:&mut Vec<ShapedStorageProxy<'a>>,target:NativeImageComputeTarget<'a>)->Result<StorageTargetRef<'a>,GpuError>{
        match target {
            NativeImageComputeTarget::Texture(texture,mip)=>Ok(StorageTargetRef::Texture(texture,mip)),
            NativeImageComputeTarget::Shaped(image,mip,layer)=>Ok(StorageTargetRef::Proxy(self.shaped_storage_proxy(proxies,(image,mip,layer))?)),
        }
    }

    /// Native typed storage transforms on selected shaped mip/layers, no copy.
    /// Distinct subresources per pass; ordered passes may consume prior outputs.
    pub fn execute_shaped_image_compute_passes(&self,passes:&[NativeShapedImageComputePass<'_>])->Result<(),GpuError>{
        if passes.is_empty()||passes.len()>64{return Err(GpuError::InvalidDescriptor("shaped image compute requires 1..64 passes"));}
        let mixed:Vec<_>=passes.iter().map(|pass|NativeMixedImageComputePass{
            pipeline:pass.pipeline,
            source:NativeImageComputeTarget::Shaped(pass.source.0,pass.source.1,pass.source.2),
            second:pass.second.map(|(image,mip,layer)|NativeImageComputeTarget::Shaped(image,mip,layer)),
            destination:NativeImageComputeTarget::Shaped(pass.destination.0,pass.destination.1,pass.destination.2),
            mapping:pass.mapping,
        }).collect();self.execute_mixed_image_compute_passes(&mixed)
    }

    /// Direct typed native operations between regular 2D mips and shaped layers, with
    /// optional per-input rectangle origins. No intermediate allocation or image copy.
    pub fn execute_mixed_image_compute_passes(&self,passes:&[NativeMixedImageComputePass<'_>])->Result<(),GpuError>{
        if passes.is_empty()||passes.len()>64{return Err(GpuError::InvalidDescriptor("mixed image compute requires 1..64 passes"));}
        let mut proxies=Vec::with_capacity(passes.len()*3);let mut indices=Vec::with_capacity(passes.len());
        for pass in passes{
            let source=self.mixed_storage_target(&mut proxies,pass.source)?;
            let destination=self.mixed_storage_target(&mut proxies,pass.destination)?;
            let second=pass.second.map(|target|self.mixed_storage_target(&mut proxies,target)).transpose()?;
            indices.push((source,destination,second));
        }
        let mut native=Vec::with_capacity(passes.len());
        for (pass,&(source,destination,second)) in passes.iter().zip(&indices){
            let source=source.resolve(&proxies);let destination=destination.resolve(&proxies);let second=second.map(|slot|slot.resolve(&proxies));
            let native_pass=NativeImageComputePass{pipeline:pass.pipeline,source,destination,second};
            let extents=self.validate_image_compute_pass(native_pass)?;
            let region=if let Some(mapping)=pass.mapping{mapping}else{
                if extents[0]!=extents[1]||extents[0]!=extents[2]{return Err(GpuError::InvalidDescriptor("whole mixed image compute requires matching extents"));}
                ImageComputeMapping{source_origin:[0;2],destination_origin:[0;2],second_origin:second.map(|_|[0;2]),extent:extents[0]}
            };
            native.push(NativeImageMappedComputePass{pass:native_pass,mapping:region});
        }
        let result=self.execute_image_compute_mapped_regions(&native);
        if result.is_ok(){
            for (_,destination,_) in indices{if let StorageTargetRef::Proxy(slot)=destination{let proxy=&proxies[slot];proxy.image.initialized[proxy.index].set(true);}}
        }else{for proxy in proxies{proxy.image.initialized[proxy.index].set(false);}}
        result
    }

    pub fn create_compute_pipeline(&self, shader: &crate::shader::ComputeMapShader) -> Result<NativeComputePipeline, GpuError> {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { Ok(NativeComputePipeline { backend: self.backend, shader: Rc::new(shader.clone()), metal: self.metal.create_compute_pipeline(shader)? }) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { Ok(NativeComputePipeline { backend: self.backend, shader: Rc::new(shader.clone()), vulkan: self.vulkan.create_compute_pipeline(shader)? }) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { let _ = shader; Err(GpuError::NotImplemented(self.backend)) }
    }

    pub fn dispatch_compute_map(&self, shader: &crate::shader::ComputeMapShader,
        source: &NativeBuffer, destination: &NativeBuffer, elements: u32) -> Result<(), GpuError> {
        let pipeline = self.create_compute_pipeline(shader)?;
        self.dispatch_compute_pipeline_map(&pipeline, source, destination, elements)
    }

    /// Private host-visible element-count uniform. Only the cache's own
    /// strong reference may remain before its bytes can be rewritten.
    fn compute_count_buffer(&self, descriptor: BufferDescriptor, elements: u32) -> Result<Rc<NativeBuffer>, GpuError> {
        self.compute_uniform_buffer(descriptor,&elements.to_ne_bytes())
    }
    fn compute_uniform_buffer(&self,descriptor:BufferDescriptor,bytes:&[u8])->Result<Rc<NativeBuffer>,GpuError>{
        let mut cache = self.compute_count.borrow_mut();
        if let Some(buffer) = cache.as_ref() {
            if Rc::strong_count(buffer)==1&&buffer.descriptor==descriptor {
                self.write_buffer(buffer,0,bytes)?;
                return Ok(Rc::clone(buffer));
            }
        }
        let buffer = Rc::new(self.create_buffer(descriptor)?);
        self.write_buffer(&buffer,0,bytes)?;
        if cache.as_ref().is_none_or(|prior| Rc::strong_count(prior) == 1) { *cache = Some(Rc::clone(&buffer)); }
        Ok(buffer)
    }

    pub fn dispatch_compute_pipeline_map(&self,pipeline:&NativeComputePipeline,source:&NativeBuffer,destination:&NativeBuffer,elements:u32) -> Result<(),GpuError> {
        self.execute_buffer_compute_passes(&[NativeBufferComputePass { pipeline,source,second:None,destination,elements }])
    }

    /// Combine matching elements from two owned streams into a distinct destination.
    pub fn dispatch_compute_zip(&self,shader:&crate::shader::ComputeMapShader,sources:[&NativeBuffer;2],destination:&NativeBuffer,elements:u32) -> Result<(),GpuError> {
        let pipeline=self.create_compute_pipeline(shader)?;
        self.dispatch_compute_pipeline_zip(&pipeline,sources,destination,elements)
    }

    pub fn dispatch_compute_pipeline_zip(&self,pipeline:&NativeComputePipeline,sources:[&NativeBuffer;2],destination:&NativeBuffer,elements:u32) -> Result<(),GpuError> {
        self.execute_buffer_compute_passes(&[NativeBufferComputePass { pipeline,source:sources[0],second:Some(sources[1]),destination,elements }])
    }

    /// Execute up to 64 graph-generated vec4 buffer transforms in order in one
    /// native command submission. Each pass consumes the caller's initialized
    /// buffer contents or previous outputs. Per-pass count uniforms are immutable
    /// for the submission; identical counts reuse one private buffer.
    pub fn execute_buffer_compute_passes(&self,passes:&[NativeBufferComputePass<'_>])->Result<(),GpuError>{
        if passes.is_empty()||passes.len()>64{return Err(GpuError::InvalidDescriptor("buffer compute sequence requires 1..64 passes"));}
        self.execute_buffer_compute_slice_passes(&passes.iter().map(|p|NativeBufferComputeSlicePass{pipeline:p.pipeline,source:(p.source,0),second:p.second.map(|buffer|(buffer,0)),destination:(p.destination,0),elements:p.elements}).collect::<Vec<_>>())
    }

    /// Up to 64 ordered compute passes on aligned bounded owned-buffer slices.
    /// Count and stride determine each exact byte range; no arbitrary pointers.
    pub fn execute_buffer_compute_slice_passes(&self,passes:&[NativeBufferComputeSlicePass<'_>])->Result<(),GpuError>{
        if passes.is_empty() || passes.len()>64 { return Err(GpuError::InvalidDescriptor("buffer compute sequence requires 1..64 passes")); }
        let count_descriptor=BufferDescriptor::new(16,BufferUsage::UNIFORM|BufferUsage::COPY_DESTINATION)?;
        let mut groups=Vec::with_capacity(passes.len());
        let same_buffer=|a:&NativeBuffer,b:&NativeBuffer|{
            #[cfg(any(target_os="macos",target_os="ios"))]
            {Rc::ptr_eq(&a.metal,&b.metal)}
            #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
            {Rc::ptr_eq(&a.vulkan,&b.vulkan)}
            #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
            {let _=(a,b);false}
        };
        for pass in passes {
            let NativeBufferComputeSlicePass{pipeline,source,second,destination,elements}=*pass;
            self.require_backend(pipeline.backend)?;self.require_backend(source.0.backend)?;self.require_backend(destination.0.backend)?;
            let shaders=&pipeline.shader;
            if let Some(second)=second {
                self.require_backend(second.0.backend)?;
                shaders.validate_zip_buffers(elements,[source.0.descriptor,second.0.descriptor],destination.0.descriptor,count_descriptor)?;
            } else {shaders.validate_buffers(elements,source.0.descriptor,destination.0.descriptor,count_descriptor)?;}
            let dst_len=u64::from(elements)*shaders.element_stride();
            let src_len=u64::from(elements)*shaders.source_stride();
            let second_len=u64::from(elements)*shaders.second_stride();
            for (slice,len) in [(Some(source),src_len),(Some(destination),dst_len),(second,second_len)]{
                if let Some((buffer,offset))=slice {
                    if !offset.is_multiple_of(COMPUTE_STORAGE_ALIGNMENT){return Err(GpuError::InvalidDescriptor("compute storage slice offset must be 256-byte aligned"));}
                    buffer.descriptor.validate_range(offset,len)?;
                }
            }
            let overlaps=|slice:(&NativeBuffer,u64),len:u64|same_buffer(slice.0,destination.0)&&slice.1<destination.1+dst_len&&destination.1<slice.1+len;
            if overlaps(source,src_len) && (second.is_some()||source.1!=destination.1||shaders.source_kind()!=shaders.element_kind()) || second.is_some_and(|slice|overlaps(slice,second_len)){
                return Err(GpuError::InvalidDescriptor("compute slice output overlaps an incompatible input"));
            }
            groups.push(shaders.dispatch_groups(elements)?);
        }
        let mut counts=std::collections::BTreeMap::new();
        for pass in passes {
            if let std::collections::btree_map::Entry::Vacant(entry)=counts.entry(pass.elements) {
                entry.insert(self.compute_count_buffer(count_descriptor,pass.elements)?);
            }
        }
        #[cfg(any(target_os="macos",target_os="ios"))]
        {
            let native:Vec<_>=passes.iter().zip(groups).map(|(pass,groups)|PreparedBufferComputePass {
                pipeline:&pass.pipeline.metal,source:&pass.source.0.metal,second:pass.second.map(|(buffer,_)|&buffer.metal),
                destination:&pass.destination.0.metal,count:&counts[&pass.elements].metal,elements:pass.elements,groups,threads:pass.pipeline.shader.workgroup_size(),
                strides:[pass.pipeline.shader.source_stride(),pass.pipeline.shader.element_stride(),pass.pipeline.shader.second_stride()],
                offsets:[pass.source.1,pass.destination.1,pass.second.map_or(0,|(_,offset)|offset)],
            }).collect();
            self.metal.dispatch_compute_passes(&native)
        }
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {
            let native:Vec<_>=passes.iter().zip(groups).map(|(pass,groups)|PreparedBufferComputePass {
                pipeline:&pass.pipeline.vulkan,source:&pass.source.0.vulkan,second:pass.second.map(|(buffer,_)|&buffer.vulkan),
                destination:&pass.destination.0.vulkan,count:&counts[&pass.elements].vulkan,elements:pass.elements,groups,threads:pass.pipeline.shader.workgroup_size(),
                strides:[pass.pipeline.shader.source_stride(),pass.pipeline.shader.element_stride(),pass.pipeline.shader.second_stride()],
                offsets:[pass.source.1,pass.destination.1,pass.second.map_or(0,|(_,offset)|offset)],
            }).collect();
            self.vulkan.dispatch_compute_passes(&native)
        }
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        { let _=groups;Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Create an actual native private-storage 2D texture. Its initial contents
    /// are not defined; upload/clear or future render commands must initialize it.
    fn owns_native_texture(&self,texture:&NativeTexture)->Result<bool,GpuError>{
        if self.backend!=texture.backend{return Ok(false);}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.owns_texture(&texture.metal)}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.owns_texture(&texture.vulkan)}
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        {Ok(false)}
    }
    /// Take an exact-descriptor texture from this owner's cache or allocate it.
    /// All returned textures are logically uninitialized.
    pub fn acquire_pooled_texture(&self,pool:&mut NativeTexturePool,descriptor:TextureDescriptor)->Result<NativeTexture,GpuError>{
        for index in (0..pool.entries.len()).rev(){
            if pool.entries[index].0.descriptor==descriptor&&self.owns_native_texture(&pool.entries[index].0)?{
                let (texture,bytes)=pool.entries.remove(index);pool.cached_logical_bytes-=bytes;return Ok(texture);
            }
        }
        self.create_texture(descriptor)
    }
    /// Consume an owned texture and return it to the bounded cache only when
    /// its native object is uniquely retained by the caller. Outstanding
    /// views/clones prevent reuse; a false result drops just the given handle.
    /// The next client must fully initialize it before sampling/loading.
    pub fn recycle_pooled_texture(&self,pool:&mut NativeTexturePool,texture:NativeTexture)->Result<bool,GpuError>{
        if !self.owns_native_texture(&texture)?{return Err(GpuError::InvalidDescriptor("cannot recycle a foreign texture"));}
        let bytes=texture.descriptor.logical_texel_bytes()?;
        if bytes>pool.maximum_logical_bytes{return Ok(false);}
        #[cfg(any(target_os="macos",target_os="ios"))]
        let reusable=self.metal.discard_texture_for_pool(&texture.metal)?;
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        let reusable=self.vulkan.discard_texture_for_pool(&texture.vulkan)?;
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        let reusable=false;
        if !reusable{return Ok(false);}
        while pool.entries.len()>=pool.maximum_entries||pool.cached_logical_bytes+bytes>pool.maximum_logical_bytes{
            let (_,removed)=pool.entries.remove(0);pool.cached_logical_bytes-=removed;
        }
        pool.entries.push((texture,bytes));pool.cached_logical_bytes+=bytes;Ok(true)
    }

    pub fn create_texture(&self, descriptor: TextureDescriptor) -> Result<NativeTexture, GpuError> {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { Ok(NativeTexture { backend: self.backend, descriptor, metal: self.metal.create_texture(descriptor)? }) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { Ok(NativeTexture { backend: self.backend, descriptor, vulkan: self.vulkan.create_texture(descriptor)? }) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { let _ = descriptor; Err(GpuError::NotImplemented(self.backend)) }
    }

    fn texture_copy_size(&self, texture: &NativeTexture, mip: u32, usage: TextureUsage) -> Result<usize, GpuError> {
        self.require_backend(texture.backend)?;
        let descriptor = texture.descriptor;
        if mip >= descriptor.mip_levels() || descriptor.samples() != 1 || descriptor.format().is_depth()
            || !descriptor.usage().contains(usage) {
            return Err(GpuError::InvalidDescriptor("texture color transfer requires valid single-sample mip and copy usage"));
        }
        let extent = descriptor.extent().mip(mip)?;
        let bytes = u64::from(extent.width()).checked_mul(u64::from(extent.height()))
            .and_then(|pixels| pixels.checked_mul(descriptor.format().bytes_per_texel())).ok_or(GpuError::SizeOverflow)?;
        let bytes = usize::try_from(bytes).map_err(|_| GpuError::SizeOverflow)?;
        if bytes > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
        Ok(bytes)
    }

    /// Upload a complete tightly packed color mip through an owned staging
    /// buffer and real native copy. Initialization is tracked per mip.
    pub fn upload_texture(&self, texture: &NativeTexture, mip: u32, bytes: &[u8]) -> Result<(), GpuError> {
        self.upload_texture_region(texture, ColorRegion { mip, x: 0, y: 0, extent: texture.descriptor.extent().mip(mip)? }, bytes)
    }

    /// Upload a tightly packed color rectangle; partial writes require previously initialized mip.
    pub fn upload_texture_region(&self, texture: &NativeTexture, region: ColorRegion, bytes: &[u8]) -> Result<(), GpuError> {
        self.upload_texture_regions(texture, &[ColorUpload { region, bytes }])
    }

    /// Upload 1..32 distinct color mips in one aligned staging allocation and submission.
    /// Partial writes require previously initialized contents of their mip.
    pub fn upload_texture_regions(&self, texture: &NativeTexture, uploads: &[ColorUpload<'_>]) -> Result<(), GpuError> {
        self.require_backend(texture.backend)?;
        if uploads.is_empty() || uploads.len() > 32 || !texture.descriptor.usage().contains(TextureUsage::COPY_DESTINATION) {
            return Err(GpuError::InvalidDescriptor("texture upload batch requires 1..32 regions and destination usage"));
        }
        let mut seen = 0u32;
        for upload in uploads {
            if upload.bytes.len() != upload.region.packed_bytes(texture.descriptor)? {
                return Err(GpuError::InvalidDescriptor("texture upload must exactly match mip region byte size"));
            }
            let mask = 1u32 << upload.region.mip;
            if seen & mask != 0 { return Err(GpuError::InvalidDescriptor("texture upload repeats mip")); }
            seen |= mask;
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { self.metal.upload_texture_regions(&texture.metal, texture.descriptor, uploads) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { self.vulkan.upload_texture_regions(&texture.vulkan, uploads) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Native readback of one initialized tightly packed color mip. No
    /// unwritten row padding or uninitialized image data is exposed.
    pub fn read_texture(&self, texture: &NativeTexture, mip: u32, output: &mut [u8]) -> Result<(), GpuError> {
        self.read_texture_region(texture, ColorRegion { mip, x: 0, y: 0, extent: texture.descriptor.extent().mip(mip)? }, output)
    }

    pub fn read_texture_region(&self, texture: &NativeTexture, region: ColorRegion, output: &mut [u8]) -> Result<(), GpuError> {
        self.read_texture_regions(texture, &mut [ColorRead { region, output }])
    }

    /// Read 1..32 distinct initialized color mip regions from one owned texture,
    /// sharing one native staging allocation and submission (never exposing row padding).
    pub fn read_texture_regions(&self, texture: &NativeTexture, reads: &mut [ColorRead<'_>]) -> Result<(), GpuError> {
        self.require_backend(texture.backend)?;
        if reads.is_empty() || reads.len() > 32 || !texture.descriptor.usage().contains(TextureUsage::COPY_SOURCE) {
            return Err(GpuError::InvalidDescriptor("texture read batch requires 1..32 regions and source usage"));
        }
        let mut seen = 0u32;
        for read in reads.iter() {
            if read.output.len() != read.region.packed_bytes(texture.descriptor)? {
                return Err(GpuError::InvalidDescriptor("texture readback must exactly match mip byte size"));
            }
            let mask = 1u32 << read.region.mip;
            if seen & mask != 0 { return Err(GpuError::InvalidDescriptor("texture read batch repeats mip")); }
            seen |= mask;
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { self.metal.read_texture_regions(&texture.metal, texture.descriptor, reads) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { self.vulkan.read_texture_regions(&texture.vulkan, reads) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Clear one color mip on the native backend. The initial portable path
    /// requires both copy-destination and render-attachment usage.
    pub fn clear_texture(&self, texture: &NativeTexture, mip: u32, color: [f32; 4]) -> Result<(), GpuError> {
        self.clear_textures(&[ColorClear { texture, mip, color }])
    }

    /// Clear up to 64 distinct owned texture subresources in one submission.
    pub fn clear_textures(&self, clears: &[ColorClear<'_>]) -> Result<(), GpuError> {
        if clears.is_empty() || clears.len() > 64 { return Err(GpuError::InvalidDescriptor("texture clear batch requires 1..64 entries")); }
        for (index, clear) in clears.iter().enumerate() {
            self.texture_copy_size(clear.texture, clear.mip, TextureUsage::COPY_DESTINATION | TextureUsage::RENDER_ATTACHMENT)?;
            if clear.color.iter().any(|value| !value.is_finite()) || clears[..index].iter().any(|prior| prior.mip == clear.mip && same_native_texture(prior.texture, clear.texture)) {
                return Err(GpuError::InvalidDescriptor("non-finite clear color or repeated texture subresource"));
            }
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { self.metal.clear_textures(&clears.iter().map(|clear| (&clear.texture.metal, clear.mip, clear.color)).collect::<Vec<_>>()) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { self.vulkan.clear_textures(&clears.iter().map(|clear| (&clear.texture.vulkan, clear.mip, clear.color)).collect::<Vec<_>>()) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Native clear-only ordinary color attachment pass, including multisample
    /// render targets. No transfer usage or graphics pipeline is needed.
    pub fn clear_color_attachments(&self,clears:&[ColorClear<'_>])->Result<(),GpuError>{
        if clears.is_empty()||clears.len()>64{return Err(GpuError::InvalidDescriptor("color attachment clear requires 1..64 entries"));}
        for (index,clear) in clears.iter().enumerate(){
            self.require_backend(clear.texture.backend)?;let d=clear.texture.descriptor;
            if d.format().is_depth()||!d.usage().contains(TextureUsage::RENDER_ATTACHMENT)||clear.mip>=d.mip_levels()||clear.color.iter().any(|value|!value.is_finite())||clears[..index].iter().any(|prior|prior.mip==clear.mip&&same_native_texture(prior.texture,clear.texture)){return Err(GpuError::InvalidDescriptor("invalid or repeated color attachment clear"));}
        }
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.clear_textures(&clears.iter().map(|c|(&c.texture.metal,c.mip,c.color)).collect::<Vec<_>>())}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.clear_color_attachments(&clears.iter().map(|c|(&c.texture.vulkan,c.mip,c.color)).collect::<Vec<_>>())}
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }

    /// Clear an owned depth attachment (and its stencil aspect, if present)
    /// without a shader pipeline, geometry or copy-destination usage.
    pub fn clear_depth_texture(&self, target: DepthTarget<'_>) -> Result<(), GpuError> {
        self.clear_depth_textures(&[target])
    }

    /// Clear 1..64 independently addressed depth/stencil subresources in one
    /// native submission, without geometry, shaders or copy usage.
    pub fn clear_depth_textures(&self, targets: &[DepthTarget<'_>]) -> Result<(), GpuError> {
        if targets.is_empty() || targets.len() > 64 { return Err(GpuError::InvalidDescriptor("depth clear batch count must be 1..64")); }
        for (index, target) in targets.iter().enumerate() {
            self.require_backend(target.texture.backend)?;
            let descriptor = target.texture.descriptor;
            if !descriptor.format().is_depth() || !descriptor.usage().contains(TextureUsage::RENDER_ATTACHMENT)
                || target.mip >= descriptor.mip_levels() || !target.clear.is_finite() || !(0.0..=1.0).contains(&target.clear)
                || !descriptor.format().has_stencil() && target.stencil_clear != 0
                || targets[..index].iter().any(|prior| prior.mip == target.mip && same_native_texture(prior.texture, target.texture)) {
                return Err(GpuError::InvalidDescriptor("invalid or repeated depth/stencil clear target or value"));
            }
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { self.metal.clear_depth_textures(&targets.iter().map(|t| (&t.texture.metal, t.texture.descriptor, t.mip, t.clear, t.stencil_clear)).collect::<Vec<_>>()) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { self.vulkan.clear_depth_textures(&targets.iter().map(|t| (&t.texture.vulkan, t.texture.descriptor, t.mip, t.clear, t.stencil_clear)).collect::<Vec<_>>()) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Stored multisample color resolves are native on Vulkan and admitted
    /// Metal store-and-resolve families.
    pub fn supports_color_resolve(&self)->bool{
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.supports_color_resolve()}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {true}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {false}
    }

    /// Resolve already initialized owned multisample color attachments to
    /// regular or selected native single-sample color layers, preserving the
    /// multisample source. One native submission, no draw or CPU copy.
    pub fn resolve_color_attachments(&self,resolves:&[NativeColorResolve<'_>])->Result<(),GpuError>{
        if resolves.is_empty()||resolves.len()>64{return Err(GpuError::InvalidDescriptor("native color resolve requires 1..64 pairs"));}
        if !self.supports_color_resolve(){return Err(GpuError::NotImplemented(self.backend));}
        let mut accepted:Vec<(&NativeImage,usize)>=Vec::with_capacity(resolves.len()*2);
        let mut sources=Vec::with_capacity(resolves.len());let mut destinations=Vec::with_capacity(resolves.len());
        for r in resolves{
            sources.push(match r.source{LayeredMsaaSource::Texture(..)=>None,LayeredMsaaSource::Shaped(image,layer)=>Some(self.prepare_layered_attachment(&mut accepted,(image,0,layer,false),&[],&[])?)});
            destinations.push(match r.destination{ColorResolveTarget::Texture(..)=>None,ColorResolveTarget::Shaped(image,mip,layer)=>Some(self.prepare_layered_attachment(&mut accepted,(image,mip,layer,false),&[],&[])?)});
        }
        let mut pairs=Vec::with_capacity(resolves.len());let mut used:Vec<(&NativeTexture,u32)>=Vec::with_capacity(resolves.len()*2);
        for ((r,source),destination) in resolves.iter().zip(&sources).zip(&destinations){
            let (source,src_mip)=match r.source{LayeredMsaaSource::Texture(texture,mip)=>(texture,mip),LayeredMsaaSource::Shaped(..)=>(source.as_ref().ok_or(GpuError::InvalidDescriptor("missing shaped color resolve source"))?,0)};
            let (destination,dst_mip)=match r.destination{ColorResolveTarget::Texture(texture,mip)=>(texture,mip),ColorResolveTarget::Shaped(..)=>(destination.as_ref().ok_or(GpuError::InvalidDescriptor("missing shaped color resolve destination"))?,0)};
            self.require_backend(source.backend)?;self.require_backend(destination.backend)?;let src=source.descriptor;let dst=destination.descriptor;
            if src.format().is_depth()||src.format()!=dst.format()||src.samples()<=1||dst.samples()!=1||src_mip>=src.mip_levels()||dst_mip>=dst.mip_levels()||src.extent().mip(src_mip)?!=dst.extent().mip(dst_mip)?||!src.usage().contains(TextureUsage::RENDER_ATTACHMENT)||!dst.usage().contains(TextureUsage::RENDER_ATTACHMENT){return Err(GpuError::InvalidDescriptor("color resolve requires equal format/extent multisample and single-sample attachments"));}
            for (texture,mip) in [(source,src_mip),(destination,dst_mip)]{
                if used.iter().any(|(prior,level)|same_native_texture(texture,prior)&&mip==*level){return Err(GpuError::InvalidDescriptor("color resolve repeats a native subresource"));}
                used.push((texture,mip));
            }
            pairs.push((source,src_mip,destination,dst_mip));
        }
        #[cfg(any(target_os="macos",target_os="ios"))]
        let result=self.metal.resolve_color_attachments(&pairs.iter().map(|(s,sm,d,dm)|(&s.metal,*sm,&d.metal,*dm)).collect::<Vec<_>>());
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        let result=self.vulkan.resolve_color_attachments(&pairs.iter().map(|(s,sm,d,dm)|(&s.vulkan,*sm,&d.vulkan,*dm)).collect::<Vec<_>>());
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        let result=Err(GpuError::NotImplemented(self.backend));
        for (image,index) in accepted{image.initialized[index].set(result.is_ok());}result
    }

    /// Depth resolve is natively connected on admitted Metal families. The
    /// baseline Vulkan render-pass API lacks native depth resolve, so returns false.
    pub fn supports_depth_resolve(&self)->bool{
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.supports_depth_resolve()}
        #[cfg(not(any(target_os="macos",target_os="ios")))]
        {false}
    }

    /// Native resolved depth of already initialized multisampled pure-depth
    /// textures. Stores the original samples as well as the new resolved mip.
    /// No color reinterpretation, host depth access or combined stencil.
    pub fn resolve_depth_textures(&self,resolves:&[NativeDepthResolve<'_>])->Result<(),GpuError>{
        if resolves.is_empty()||resolves.len()>64{return Err(GpuError::InvalidDescriptor("depth resolve batch requires 1..64 pairs"));}
        if !self.supports_depth_resolve(){return Err(GpuError::NotImplemented(self.backend));}
        let mut accepted:Vec<(&NativeTexture,u32)>=Vec::with_capacity(resolves.len()*2);
        for r in resolves{
            self.require_backend(r.source.backend)?;self.require_backend(r.destination.backend)?;
            let src=r.source.descriptor;let dst=r.destination.descriptor;
            if !matches!(src.format(),crate::TextureFormat::Depth16Unorm|crate::TextureFormat::Depth32Float)||src.format()!=dst.format()||src.samples()<=1||dst.samples()!=1||r.destination_mip>=dst.mip_levels()||src.extent()!=dst.extent().mip(r.destination_mip)?||!src.usage().contains(TextureUsage::RENDER_ATTACHMENT)||!dst.usage().contains(TextureUsage::RENDER_ATTACHMENT){return Err(GpuError::InvalidDescriptor("depth resolve requires matching multisampled source and single-sample pure depth attachment"));}
            for (texture,mip) in [(r.source,0),(r.destination,r.destination_mip)]{
                if accepted.iter().any(|(prior,level)|same_native_texture(texture,prior)&&mip==*level){return Err(GpuError::InvalidDescriptor("depth resolve batch repeats a subresource"));}
                accepted.push((texture,mip));
            }
        }
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.resolve_depth_textures(&resolves.iter().map(|r|(&r.source.metal,&r.destination.metal,r.destination_mip,r.mode)).collect::<Vec<_>>())}
        #[cfg(not(any(target_os="macos",target_os="ios")))]
        {Err(GpuError::NotImplemented(self.backend))}
    }

    /// Native Metal depth resolve directly into ordinary or selected owned
    /// pure depth array/cube layer, no intermediate 2D copy. Source remains a
    /// regular initialized multisampled depth texture.
    pub fn resolve_depth_targets(&self,resolves:&[NativeDepthResolveTarget<'_>])->Result<(),GpuError>{
        if resolves.is_empty()||resolves.len()>64{return Err(GpuError::InvalidDescriptor("depth resolve target batch requires 1..64 pairs"));}
        if !self.supports_depth_resolve(){return Err(GpuError::NotImplemented(self.backend));}
        let mut accepted:Vec<(&NativeImage,usize)>=Vec::with_capacity(resolves.len());let mut proxies=Vec::with_capacity(resolves.len());
        for resolve in resolves{
            let proxy=match resolve.destination{
                DepthResolveDestination::Texture(..)=>None,
                DepthResolveDestination::Shaped(image,mip,layer)=>{
                    if image.descriptor.format().depth_texture_format().is_none()||image.descriptor.samples()!=1{return Err(GpuError::InvalidDescriptor("resolved shaped target requires single-sample pure depth format"));}
                    let (proxy,index)=self.shaped_attachment_proxy(image,mip,layer,true)?;
                    if accepted.iter().any(|(prior,slot)|Rc::ptr_eq(&prior.initialized,&image.initialized)&&*slot==index){return Err(GpuError::InvalidDescriptor("depth resolve repeats shaped destination"));}
                    accepted.push((image,index));Some(proxy)
                }
            };
            proxies.push(proxy);
        }
        let prepared:Result<Vec<_>,GpuError>=resolves.iter().zip(&proxies).map(|(resolve,proxy)|{
            let (destination,destination_mip)=match resolve.destination{DepthResolveDestination::Texture(texture,mip)=>(texture,mip),DepthResolveDestination::Shaped(..)=>(proxy.as_ref().ok_or(GpuError::InvalidDescriptor("missing shaped depth resolve proxy"))?,0)};
            Ok(NativeDepthResolve{source:resolve.source,destination,destination_mip,mode:resolve.mode})
        }).collect();
        let result=self.resolve_depth_textures(&prepared?);
        for (image,index) in accepted{image.initialized[index].set(result.is_ok());}result
    }

    /// Copy one complete initialized depth-only mip between distinct, owned
    /// single-sample textures. No color reinterpretation, resolve or stencil copy.
    pub fn copy_depth_mip(&self,source:&NativeTexture,source_mip:u32,destination:&NativeTexture,destination_mip:u32)->Result<(),GpuError>{
        self.copy_depth_mips(&[DepthCopy {source,source_mip,destination,destination_mip}])
    }

    /// Independent depth copies in one submission; suitable for copying
    /// several shadow-map snapshots without one CPU completion wait each.
    /// No repeated subresource, aliasing, or dependency within this batch.
    pub fn copy_depth_mips(&self,copies:&[DepthCopy<'_>])->Result<(),GpuError>{
        if copies.is_empty() || copies.len()>64 { return Err(GpuError::InvalidDescriptor("depth copy batch count must be 1..64")); }
        let mut accepted:Vec<(&NativeTexture,u32)>=Vec::with_capacity(copies.len()*2);
        let mut regions=Vec::with_capacity(copies.len());
        for &DepthCopy {source,source_mip,destination,destination_mip} in copies {
            self.require_backend(source.backend)?;self.require_backend(destination.backend)?;
            let src=source.descriptor;let dst=destination.descriptor;
            if !matches!(src.format(),crate::TextureFormat::Depth16Unorm|crate::TextureFormat::Depth32Float) || src.format()!=dst.format() || src.samples()!=1 || dst.samples()!=1 || source_mip>=src.mip_levels() || destination_mip>=dst.mip_levels() || same_native_texture(source,destination) || !src.usage().contains(TextureUsage::COPY_SOURCE) || !dst.usage().contains(TextureUsage::COPY_DESTINATION) {
                return Err(GpuError::InvalidDescriptor("depth copy requires distinct equal-format single-sample depth textures and declared transfer usages"));
            }
            let extent=src.extent().mip(source_mip)?;
            if dst.extent().mip(destination_mip)?!=extent {return Err(GpuError::InvalidDescriptor("depth mip extents must match"));}
            for (texture,mip) in [(source,source_mip),(destination,destination_mip)] {
                if accepted.iter().any(|(prior,level)|same_native_texture(texture,prior)&&mip==*level) {
                    return Err(GpuError::InvalidDescriptor("depth copy batch repeats a subresource"));
                }
                accepted.push((texture,mip));
            }
            regions.push((ColorRegion {mip:source_mip,x:0,y:0,extent},ColorRegion {mip:destination_mip,x:0,y:0,extent}));
        }
        #[cfg(any(target_os="macos",target_os="ios"))]
        { self.metal.copy_textures(&copies.iter().zip(regions).map(|(copy,(src,dst))|(&copy.source.metal,src,&copy.destination.metal,dst,true)).collect::<Vec<_>>()) }
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        { self.vulkan.copy_textures(&copies.iter().zip(regions).map(|(copy,(src,dst))|(&copy.source.vulkan,src,&copy.destination.vulkan,dst,true)).collect::<Vec<_>>()) }
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        {let _=regions;Err(GpuError::NotImplemented(self.backend))}
    }

    /// Copy matching color regions between owned single-sample textures.
    /// Same-texture copies only between distinct mip subresources.
    /// Partial writes require initialized destination contents.
    pub fn copy_texture(&self, source: &NativeTexture, source_region: ColorRegion,
        destination: &NativeTexture, destination_region: ColorRegion) -> Result<(), GpuError> {
        self.copy_textures(&[ColorCopy { source, source_region, destination, destination_region }])
    }

    /// Batch up to 64 independent color copies in one submission. All source
    /// and destination subresources must be distinct across the batch.
    pub fn copy_textures(&self, copies: &[ColorCopy<'_>]) -> Result<(), GpuError> {
        self.copy_texture_regions_inner(copies,false)
    }
    /// Native pure depth16/32 region copies, independent mip subresources,
    /// equal extents and initialized partial destinations.
    pub fn copy_depth_regions(&self,copies:&[DepthRegionCopy<'_>])->Result<(),GpuError>{
        if copies.is_empty()||copies.len()>64{return Err(GpuError::InvalidDescriptor("depth rectangle batch requires 1..64 copies"));}
        let to_region=|region:DepthRegion|ColorRegion{mip:region.mip,x:region.x,y:region.y,extent:region.extent};
        let regions:Vec<_>=copies.iter().map(|c|ColorCopy{source:c.source,source_region:to_region(c.source_region),destination:c.destination,destination_region:to_region(c.destination_region)}).collect();
        self.copy_texture_regions_inner(&regions,true)
    }
    fn copy_texture_regions_inner(&self,copies:&[ColorCopy<'_>],depth:bool)->Result<(),GpuError>{
        if copies.is_empty() || copies.len() > 64 { return Err(GpuError::InvalidDescriptor("texture copy batch count must be 1..64")); }
        let mut accepted: Vec<(&NativeTexture, u32)> = Vec::with_capacity(copies.len() * 2);
        let mut whole = Vec::with_capacity(copies.len());
        for copy in copies {
            let (source, src, destination, dst) = (copy.source, copy.source_region, copy.destination, copy.destination_region);
            self.require_backend(source.backend)?;
            self.require_backend(destination.backend)?;
            if depth{
                if !matches!(source.descriptor.format(),crate::TextureFormat::Depth16Unorm|crate::TextureFormat::Depth32Float)||!matches!(destination.descriptor.format(),crate::TextureFormat::Depth16Unorm|crate::TextureFormat::Depth32Float){return Err(GpuError::InvalidDescriptor("native depth rectangle copy requires pure depth formats"));}
                src.validate_bounds(source.descriptor)?;whole.push(dst.validate_bounds(destination.descriptor)?);
            }else{src.validate(source.descriptor)?;whole.push(dst.validate(destination.descriptor)?);}
            if (same_native_texture(source, destination) && src.mip==dst.mip) || source.descriptor.format() != destination.descriptor.format() || src.extent != dst.extent
                || !source.descriptor.usage().contains(TextureUsage::COPY_SOURCE)
                || !destination.descriptor.usage().contains(TextureUsage::COPY_DESTINATION) {
                return Err(GpuError::InvalidDescriptor("texture copy format, extent, owner or usage mismatch"));
            }
            for (texture, mip) in [(source, src.mip), (destination, dst.mip)] {
                if accepted.iter().any(|(other, level)| same_native_texture(texture, other) && mip == *level) {
                    return Err(GpuError::InvalidDescriptor("texture copy batch repeats a subresource"));
                }
                accepted.push((texture, mip));
            }
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { self.metal.copy_textures(&copies.iter().zip(whole).map(|(c, whole)| (&c.source.metal, c.source_region, &c.destination.metal, c.destination_region, whole)).collect::<Vec<_>>()) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { self.vulkan.copy_textures(&copies.iter().zip(whole).map(|(c, whole)| (&c.source.vulkan, c.source_region, &c.destination.vulkan, c.destination_region, whole)).collect::<Vec<_>>()) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { let _ = whole; Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Submit 1..64 ordered color commands in one native command buffer. Earlier
    /// full clears/copies initialize later reads, unlike independent batches.
    /// Each copy requires distinct source and destination mip subresources.
    pub fn execute_color_commands(&self, commands: &[ColorCommand<'_>]) -> Result<(), GpuError> {
        if commands.is_empty() || commands.len() > 64 { return Err(GpuError::InvalidDescriptor("ordered color command count must be 1..64")); }
        self.execute_transfer_commands(&commands.iter().copied().map(TransferCommand::Color).collect::<Vec<_>>())
    }

    /// Direct copy from an owned GPU buffer into an owned color texture region,
    /// without creating a CPU staging allocation. Partial writes need initialized mip.
    pub fn copy_buffer_to_texture(&self, buffer: &NativeBuffer, layout: BufferTextureLayout, texture: &NativeTexture, region: ColorRegion) -> Result<(), GpuError> {
        self.execute_transfer_commands(&[TransferCommand::BufferToTexture { buffer, layout, texture, region }])
    }

    /// Copy initialized color texels to an owned GPU buffer; pitch padding and
    /// unrelated buffer ranges are not written by the native operation.
    pub fn copy_texture_to_buffer(&self, texture: &NativeTexture, region: ColorRegion, buffer: &NativeBuffer, layout: BufferTextureLayout) -> Result<(), GpuError> {
        self.execute_transfer_commands(&[TransferCommand::TextureToBuffer { texture, region, buffer, layout }])
    }

    fn validate_transfer_buffer(&self, command: BufferCommand<'_>) -> Result<(), GpuError> {
            match command {
                BufferCommand::Fill { buffer, region } => {
                    self.require_backend(buffer.backend)?;
                    if !buffer.descriptor.usage().contains(BufferUsage::COPY_DESTINATION) || region.size == 0
                        || !region.offset.is_multiple_of(4) || !region.size.is_multiple_of(4) {
                        return Err(GpuError::InvalidDescriptor("ordered buffer fill requires aligned destination usage"));
                    }
                    buffer.descriptor.validate_range(region.offset, region.size)?;
                }
                BufferCommand::Copy { source, destination, region } => {
                    self.require_backend(source.backend)?; self.require_backend(destination.backend)?;
                    #[cfg(any(target_os = "macos", target_os = "ios"))]
                    let same = Rc::ptr_eq(&source.metal, &destination.metal);
                    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
                    let same = Rc::ptr_eq(&source.vulkan, &destination.vulkan);
                    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
                    let same = false;
                    if same || !region.size.is_multiple_of(4) || !region.source_offset.is_multiple_of(4) || !region.destination_offset.is_multiple_of(4) {
                        return Err(GpuError::InvalidDescriptor("ordered buffer copy requires aligned distinct buffers"));
                    }
                    crate::command_state::validate_buffer_copy(source.descriptor, region.source_offset, destination.descriptor, region.destination_offset, region.size, false)?;
                }
            }
        Ok(())
    }
    fn validate_transfer_color(&self, command: ColorCommand<'_>) -> Result<(), GpuError> {
            match command {
                ColorCommand::Clear(clear) => {
                    self.texture_copy_size(clear.texture, clear.mip, TextureUsage::COPY_DESTINATION | TextureUsage::RENDER_ATTACHMENT)?;
                    if clear.color.iter().any(|v| !v.is_finite()) { return Err(GpuError::InvalidDescriptor("non-finite clear color")); }
                }
                ColorCommand::Copy(copy) => {
                    let (source, src, destination, dst) = (copy.source, copy.source_region, copy.destination, copy.destination_region);
                    self.require_backend(source.backend)?;
                    self.require_backend(destination.backend)?;
                    src.validate(source.descriptor)?;
                    dst.validate(destination.descriptor)?;
                    if (same_native_texture(source, destination) && src.mip==dst.mip) || source.descriptor.format() != destination.descriptor.format() || src.extent != dst.extent
                        || !source.descriptor.usage().contains(TextureUsage::COPY_SOURCE)
                        || !destination.descriptor.usage().contains(TextureUsage::COPY_DESTINATION) {
                        return Err(GpuError::InvalidDescriptor("ordered color copy format, extent, owner or usage mismatch"));
                    }
                }
            }
        Ok(())
    }
    fn validate_transfer_image_buffer(&self, buffer: &NativeBuffer, layout: BufferTextureLayout, texture: &NativeTexture, region: ColorRegion, upload: bool) -> Result<u64, GpuError> {
        self.require_backend(texture.backend)?; self.require_backend(buffer.backend)?;
        let bytes = layout.byte_span(region, texture.descriptor)?;
        buffer.descriptor.validate_range(layout.offset, bytes)?;
        if upload {
            if !buffer.descriptor.usage().contains(BufferUsage::COPY_SOURCE) || !texture.descriptor.usage().contains(TextureUsage::COPY_DESTINATION) {
                return Err(GpuError::InvalidDescriptor("buffer to texture copy usage mismatch"));
            }
        } else if !texture.descriptor.usage().contains(TextureUsage::COPY_SOURCE) || !buffer.descriptor.usage().contains(BufferUsage::COPY_DESTINATION) {
            return Err(GpuError::InvalidDescriptor("texture to buffer copy usage mismatch"));
        }
        Ok(bytes)
    }
    /// Execute 1..64 heterogeneous native transfer commands in one submission.
    /// Ordered writes may initialize later reads across buffers and textures.
    /// Source/destination resources are owned by this device, and partial image
    /// writes preserve initialized contents. Invalid commands are rejected
    /// before recording or executing any operation.
    pub fn execute_transfer_commands(&self, commands: &[TransferCommand<'_>]) -> Result<(), GpuError> {
        if commands.is_empty() || commands.len() > 64 { return Err(GpuError::InvalidDescriptor("transfer command count must be 1..64")); }
        let mut spans = Vec::with_capacity(commands.len());
        for command in commands {
            spans.push(match *command {
                TransferCommand::Buffer(command) => { self.validate_transfer_buffer(command)?; 0 }
                TransferCommand::Color(command) => { self.validate_transfer_color(command)?; 0 }
                TransferCommand::BufferToTexture { buffer, layout, texture, region } => self.validate_transfer_image_buffer(buffer, layout, texture, region, true)?,
                TransferCommand::TextureToBuffer { buffer, layout, texture, region } => self.validate_transfer_image_buffer(buffer, layout, texture, region, false)?,
            });
        }
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux", target_os = "android", target_os = "windows"))]
        macro_rules! prepared {
            ($backend:ident) => {{
                use crate::render_plan::{PreparedTransferCommand as Transfer, PreparedBufferCommand as Buffer, PreparedColorCommand as Color};
                commands.iter().zip(spans).map(|(command, bytes)| Ok(match *command {
                    TransferCommand::Buffer(BufferCommand::Fill { buffer, region }) => Transfer::Buffer(Buffer::Fill(&buffer.$backend, region)),
                    TransferCommand::Buffer(BufferCommand::Copy { source, destination, region }) => Transfer::Buffer(Buffer::Copy(&source.$backend, &destination.$backend, region)),
                    TransferCommand::Color(ColorCommand::Clear(clear)) => Transfer::Color(Color::Clear(&clear.texture.$backend, clear.mip, clear.color)),
                    TransferCommand::Color(ColorCommand::Copy(copy)) => Transfer::Color(Color::Copy((&copy.source.$backend, copy.source_region, &copy.destination.$backend, copy.destination_region,
                        copy.destination_region.validate(copy.destination.descriptor)?))),
                    TransferCommand::BufferToTexture { buffer, layout, texture, region } => Transfer::BufferTexture(&buffer.$backend, layout, &texture.$backend, texture.descriptor, region, bytes, true),
                    TransferCommand::TextureToBuffer { buffer, layout, texture, region } => Transfer::BufferTexture(&buffer.$backend, layout, &texture.$backend, texture.descriptor, region, bytes, false),
                })).collect::<Result<Vec<_>, GpuError>>()?
            }};
        }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { self.vulkan.execute_transfer_commands(&prepared!(vulkan)) }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { self.metal.execute_transfer_commands(&prepared!(metal)) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { let _ = spans; Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Generate the complete color mip chain from initialized level zero.
    /// This uses native linear filtering; exact rounding is backend-specific.
    pub fn generate_mips(&self, texture: &NativeTexture) -> Result<(), GpuError> {
        self.require_backend(texture.backend)?;
        let descriptor = texture.descriptor;
        if descriptor.samples() != 1 || descriptor.mip_levels() < 2 || descriptor.format().is_depth()
            || !descriptor.usage().contains(TextureUsage::COPY_SOURCE | TextureUsage::COPY_DESTINATION | TextureUsage::SAMPLED)
            || descriptor.extent().width() > i32::MAX as u32 || descriptor.extent().height() > i32::MAX as u32 {
            return Err(GpuError::InvalidDescriptor("mip generation needs a single-sample color texture with transfer and sampling usage"));
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { self.metal.generate_mips(&texture.metal, descriptor) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { self.vulkan.generate_mips(&texture.vulkan) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Native 1D/2D/3D array or cube color allocation. The general Image
    /// descriptor vocabulary includes formats/usages not yet supported here.
    fn owns_native_image(&self,image:&NativeImage)->Result<bool,GpuError>{
        if self.backend!=image.backend{return Ok(false);}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.owns_texture(&image.metal)}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.owns_shaped_image(&image.vulkan)}
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        {Ok(false)}
    }
    /// Reuse an exact-descriptor native array/cube/volume etc. from this owner.
    /// Every returned mip/layer is logically uninitialized.
    pub fn acquire_pooled_image(&self,pool:&mut NativeImagePool,descriptor:crate::image::ImageDescriptor)->Result<NativeImage,GpuError>{
        descriptor.validate_native_baseline()?;
        for index in (0..pool.entries.len()).rev(){
            if pool.entries[index].0.descriptor==descriptor&&self.owns_native_image(&pool.entries[index].0)?{
                let (image,bytes)=pool.entries.remove(index);pool.cached_logical_bytes-=bytes;return Ok(image);
            }
        }
        self.create_image(descriptor)
    }
    /// Consume an exclusive shaped resource and cache it; outstanding native
    /// views/clones prevent reuse. A false result drops just this handle.
    pub fn recycle_pooled_image(&self,pool:&mut NativeImagePool,image:NativeImage)->Result<bool,GpuError>{
        if !self.owns_native_image(&image)?{return Err(GpuError::InvalidDescriptor("cannot recycle a foreign image"));}
        let bytes=image.descriptor.logical_bytes()?;
        if bytes>pool.maximum_logical_bytes||Rc::strong_count(&image.initialized)!=1{return Ok(false);}
        #[cfg(any(target_os="macos",target_os="ios"))]
        let reusable=self.metal.discard_texture_for_pool(&image.metal)?;
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        let reusable=self.vulkan.discard_shaped_image_for_pool(&image.vulkan)?;
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        let reusable=false;
        if !reusable{return Ok(false);}
        for initialized in image.initialized.iter(){initialized.set(false);}
        while pool.entries.len()>=pool.maximum_entries||pool.cached_logical_bytes+bytes>pool.maximum_logical_bytes{
            let (_,removed)=pool.entries.remove(0);pool.cached_logical_bytes-=removed;
        }
        pool.entries.push((image,bytes));pool.cached_logical_bytes+=bytes;Ok(true)
    }

    /// Report graphics format feature bits for an ordinary native 2D format.
    /// Vulkan reports optimal-tiling properties; Metal returns None rather
    /// than inventing unsupported per-format feature bits.
    pub fn query_texture_format_features(&self,format:crate::TextureFormat)->Result<Option<NativeFormatFeatures>,GpuError>{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.query_texture_format_features(format).map(Some)}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows")))]
        {let _=format;Ok(None)}
    }
    /// Same exact native format report for normal shaped/compressed image formats.
    pub fn query_image_format_features(&self,format:crate::image::ImageFormat)->Result<Option<NativeFormatFeatures>,GpuError>{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.query_image_format_features(format).map(Some)}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows")))]
        {let _=format;Ok(None)}
    }

    /// Exact Vulkan image configuration query for the selected native backend.
    /// Metal has no matching stateless query; it returns Unconfirmed rather
    /// than allocating an image or falsely promising format support.
    pub fn query_texture_configuration(&self,descriptor:TextureDescriptor)->Result<NativeImageConfigurationSupport,GpuError>{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.query_texture_configuration(descriptor)}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows")))]
        {let _=descriptor;Ok(NativeImageConfigurationSupport::Unconfirmed)}
    }
    /// Exact shape, format, samples, usage and mutable-format flags are checked.
    pub fn query_image_configuration(&self,descriptor:crate::image::ImageDescriptor)->Result<NativeImageConfigurationSupport,GpuError>{
        descriptor.validate_native_baseline()?;
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.query_image_configuration(descriptor)}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows")))]
        {Ok(NativeImageConfigurationSupport::Unconfirmed)}
    }

    pub fn create_image(&self, descriptor: crate::image::ImageDescriptor) -> Result<NativeImage, GpuError> {
        descriptor.validate_native_baseline()?;
        let initialized = Rc::new((0..descriptor.subresource_count()?).map(|_| std::cell::Cell::new(false)).collect());
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { Ok(NativeImage { backend: self.backend, descriptor, initialized, metal: self.metal.create_shaped_image(descriptor)? }) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { Ok(NativeImage { backend: self.backend, descriptor, initialized, vulkan: self.vulkan.create_shaped_image(descriptor)? }) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { let _ = initialized; Err(GpuError::NotImplemented(self.backend)) }
    }

    pub fn create_image_view(&self, image: &NativeImage, descriptor: crate::image::ImageViewDescriptor) -> Result<NativeImageView, GpuError> {
        self.create_image_view_with_format(image, descriptor, image.descriptor.format())
    }

    /// Create a view of the same bytes in an explicitly compatible format.
    pub fn create_image_view_with_format(&self, image: &NativeImage, descriptor: crate::image::ImageViewDescriptor, format: crate::image::ImageFormat) -> Result<NativeImageView, GpuError> {
        self.create_image_view_with_swizzle(image, descriptor, format, crate::image::ViewSwizzle::IDENTITY)
    }

    /// Native swizzled color view of existing bytes; no upload or layout conversion.
    /// The admitted nonidentity baseline is a sampled 2D view of one 2D image layer.
    pub fn create_image_view_with_swizzle(&self, image: &NativeImage, descriptor: crate::image::ImageViewDescriptor, format: crate::image::ImageFormat,
        swizzle: crate::image::ViewSwizzle) -> Result<NativeImageView, GpuError> {
        self.require_backend(image.backend)?;
        if image.descriptor.format().has_stencil(){return Err(GpuError::InvalidDescriptor("combined depth/stencil views are private attachment-only"));}
        if image.descriptor.samples()>1{
            use crate::image::{ImageUsage,ViewDimension};
            if self.backend!=Backend::Vulkan{return Err(GpuError::NotImplemented(self.backend));}
            if !matches!(descriptor.dimension,ViewDimension::D2|ViewDimension::D2Array)||descriptor.mip_count!=1||descriptor.base_mip!=0||!swizzle.is_identity()||!image.descriptor.usage().contains(ImageUsage::SAMPLED){
                return Err(GpuError::InvalidDescriptor("multisample sampled view requires native 2D layer/array, exact aspect/format and sampled usage"));
            }
        }
        descriptor.validate(image.descriptor)?;
        image.descriptor.validate_view_format(format)?;
        // Both native sampled image-view APIs support component mapping on
        // descriptor-compatible array/volume/cube shapes as well as 2D.
        // No depth, storage or attachment interpretation is admitted.
        if !swizzle.is_identity() && (descriptor.aspect != crate::image::ImageAspect::Color
            || !image.descriptor.usage().contains(crate::image::ImageUsage::SAMPLED)) {
            return Err(GpuError::InvalidDescriptor("swizzled views require sampled color images"));
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { Ok(NativeImageView { _metal: self.metal.create_shaped_view(&image.metal, image.descriptor, descriptor, format, swizzle)?, image: image.clone(), descriptor, format, swizzle }) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { Ok(NativeImageView { _vulkan: self.vulkan.create_shaped_view(&image.vulkan, descriptor, format, swizzle)?, image: image.clone(), descriptor, format, swizzle }) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Upload a complete, tightly packed single layer/mip (or 3D volume).
    pub fn upload_image(&self, image: &NativeImage, mip: u32, layer: u32, bytes: &[u8]) -> Result<(), GpuError> {
        self.upload_image_region(image, crate::image::ImageRegion::full(image.descriptor, mip, layer, 1)?, bytes)
    }

    /// Upload a tightly packed region of an owned image; partial writes preserve initialized surrounding texels.
    pub fn upload_image_region(&self, image: &NativeImage, region: crate::image::ImageRegion, bytes: &[u8]) -> Result<(), GpuError> {
        if region.layer_count != 1 { return Err(GpuError::InvalidDescriptor("single image region upload requires one layer")); }
        self.upload_image_regions(image, &[ImageUpload { region, bytes }])
    }

    /// Upload consecutive full layers of one mip from a tightly packed byte stream.
    pub fn upload_image_layers(&self, image: &NativeImage, mip: u32, base_layer: u32, layer_count: u32, bytes: &[u8]) -> Result<(), GpuError> {
        let region = crate::image::ImageRegion::full(image.descriptor, mip, base_layer, layer_count)?;
        self.upload_image_regions(image, &[ImageUpload { region, bytes }])
    }

    /// Upload 1..64 independent regions of the same image in a single native
    /// staging allocation and command submission. Entries may span mips and
    /// consecutive layers; each destination subresource appears once.
    pub fn upload_image_regions(&self, image: &NativeImage, uploads: &[ImageUpload<'_>]) -> Result<(), GpuError> {
        self.require_backend(image.backend)?;
        let descriptor = image.descriptor;
        if uploads.is_empty() || uploads.len() > 64 || !descriptor.usage().contains(crate::image::ImageUsage::COPY_DESTINATION) {
            return Err(GpuError::InvalidDescriptor("image upload batch requires 1..64 regions and destination usage"));
        }
        let mut accepted = std::collections::BTreeSet::new();
        for upload in uploads {
            let region = upload.region;
            region.validate(descriptor)?;
            let single = crate::image::ImageRegion { layer_count: 1, ..region };
            let one = single.native_packed_bytes(descriptor)?;
            let full = single.is_full_subresource(descriptor)?;
            let size = one.checked_mul(region.layer_count as usize).ok_or(GpuError::SizeOverflow)?;
            if size > isize::MAX as usize || upload.bytes.len() != size {
                return Err(GpuError::InvalidDescriptor("image region batch requires exact tightly packed bytes"));
            }
            for layer in region.base_layer..region.base_layer + region.layer_count {
                let index = descriptor.subresource_index(region.mip, layer)?;
                if !accepted.insert(index) || !full && !image.initialized[index].get() {
                    return Err(GpuError::InvalidDescriptor("image region batch repeats subresource or partial destination is uninitialized"));
                }
            }
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let result = self.metal.upload_shaped_images(&image.metal, descriptor, uploads);
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        let result = self.vulkan.upload_shaped_images(&image.vulkan, uploads);
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        let result = Err(GpuError::NotImplemented(self.backend));
        for index in accepted { image.initialized[index].set(result.is_ok()); }
        result
    }

    /// Read a complete initialized mip/layer (or 3D volume) without row padding.
    pub fn read_image(&self, image: &NativeImage, mip: u32, layer: u32, output: &mut [u8]) -> Result<(), GpuError> {
        self.read_image_region(image, crate::image::ImageRegion::full(image.descriptor, mip, layer, 1)?, output)
    }

    pub fn read_image_region(&self, image: &NativeImage, region: crate::image::ImageRegion, output: &mut [u8]) -> Result<(), GpuError> {
        if region.layer_count != 1 { return Err(GpuError::InvalidDescriptor("single image region read requires one layer")); }
        self.read_image_regions(image, &mut [ImageRead { region, output }])
    }

    /// Read consecutive initialized full layers of one mip with one native submission.
    pub fn read_image_layers(&self, image: &NativeImage, mip: u32, base_layer: u32, layer_count: u32, output: &mut [u8]) -> Result<(), GpuError> {
        let region = crate::image::ImageRegion::full(image.descriptor, mip, base_layer, layer_count)?;
        self.read_image_regions(image, &mut [ImageRead { region, output }])
    }

    /// Read 1..64 initialized, non-repeating regions across mips/layers.
    /// The caller receives tight payloads only, never native staging padding.
    pub fn read_image_regions(&self, image: &NativeImage, reads: &mut [ImageRead<'_>]) -> Result<(), GpuError> {
        self.require_backend(image.backend)?;
        let descriptor = image.descriptor;
        if reads.is_empty() || reads.len() > 64 || !descriptor.usage().contains(crate::image::ImageUsage::COPY_SOURCE) {
            return Err(GpuError::InvalidDescriptor("image read batch requires 1..64 regions and source usage"));
        }
        let mut accepted = std::collections::BTreeSet::new();
        for read in reads.iter() {
            let region = read.region;
            region.validate(descriptor)?;
            let one = crate::image::ImageRegion { layer_count: 1, ..region }.native_packed_bytes(descriptor)?;
            let size = one.checked_mul(region.layer_count as usize).ok_or(GpuError::SizeOverflow)?;
            if size > isize::MAX as usize || read.output.len() != size {
                return Err(GpuError::InvalidDescriptor("image region read requires exact tightly packed size"));
            }
            for layer in region.base_layer..region.base_layer + region.layer_count {
                let index = descriptor.subresource_index(region.mip, layer)?;
                if !accepted.insert(index) || !image.initialized[index].get() {
                    return Err(GpuError::InvalidDescriptor("image read repeats subresource or source is uninitialized"));
                }
            }
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let result = self.metal.read_shaped_images(&image.metal, descriptor, reads);
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        let result = self.vulkan.read_shaped_images(&image.vulkan, reads);
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        let result = Err(GpuError::NotImplemented(self.backend));
        if result.is_err() { for index in accepted { image.initialized[index].set(false); } }
        result
    }

    /// Copy one full initialized mip/layer or depth volume between distinct shaped images.
    pub fn copy_image(&self, source: &NativeImage, source_mip: u32, source_layer: u32,
        destination: &NativeImage, destination_mip: u32, destination_layer: u32) -> Result<(), GpuError> {
        self.copy_image_region(source, crate::image::ImageRegion::full(source.descriptor, source_mip, source_layer, 1)?,
            destination, crate::image::ImageRegion::full(destination.descriptor, destination_mip, destination_layer, 1)?)
    }

    /// Direct native copy of matching rectangles in consecutive layers or a 3D box.
    /// A partial destination update requires initialized surrounding texels.
    pub fn copy_image_region(&self, source: &NativeImage, source_region: crate::image::ImageRegion,
        destination: &NativeImage, destination_region: crate::image::ImageRegion) -> Result<(), GpuError> {
        self.copy_image_regions(source, destination, &[ImageCopyRegion { source: source_region, destination: destination_region }])
    }

    /// Directly clear selected sampled/renderable uncompressed color array/cube layers.
    pub fn clear_color_image_layers(&self,clears:&[ColorImageClear<'_>])->Result<(),GpuError>{
        if clears.is_empty()||clears.len()>64{return Err(GpuError::InvalidDescriptor("color image clear requires 1..64 targets"));}
        let mut accepted:Vec<(&NativeImage,usize)>=Vec::with_capacity(clears.len());
        for c in clears{self.require_backend(c.image.backend)?;let d=c.image.descriptor;
            if d.format().color_texture_format().is_none()||!d.usage().contains(crate::image::ImageUsage::COLOR_ATTACHMENT)||c.color.iter().any(|v|!v.is_finite()){return Err(GpuError::InvalidDescriptor("color image clear requires an uncompressed color attachment and finite clear value"));}
            let index=d.subresource_index(c.mip,c.layer)?;if accepted.iter().any(|(image,prior)|Rc::ptr_eq(&image.initialized,&c.image.initialized)&&index==*prior){return Err(GpuError::InvalidDescriptor("color image clear repeats a subresource"));}accepted.push((c.image,index));}
        #[cfg(any(target_os="macos",target_os="ios"))]
        let result=self.metal.clear_shaped_color_layers(&clears.iter().map(|c|(&c.image.metal,c.image.descriptor,c.mip,c.layer,c.color)).collect::<Vec<_>>());
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        let result=self.vulkan.clear_shaped_color_layers(&clears.iter().map(|c|(&c.image.vulkan,c.image.descriptor,c.mip,c.layer,c.color)).collect::<Vec<_>>());
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        let result=Err(GpuError::NotImplemented(self.backend));
        for (image,index) in accepted{image.initialized[index].set(result.is_ok());}result
    }

    /// Initialize selected depth array/cube layers directly with native clear-only attachment passes.
    pub fn clear_depth_image_layers(&self,clears:&[DepthImageClear<'_>])->Result<(),GpuError>{
        if clears.is_empty()||clears.len()>64{return Err(GpuError::InvalidDescriptor("depth image clear requires 1..64 targets"));}
        let mut accepted:Vec<(&NativeImage,usize)>=Vec::with_capacity(clears.len());
        for c in clears{
            self.require_backend(c.image.backend)?;let d=c.image.descriptor;
            if d.format().depth_texture_format().is_none()||!d.usage().contains(crate::image::ImageUsage::DEPTH_STENCIL_ATTACHMENT)||!c.depth.is_finite()||!(0.0..=1.0).contains(&c.depth){return Err(GpuError::InvalidDescriptor("depth image clear requires depth-only attachment and normalized value"));}
            let index=d.subresource_index(c.mip,c.layer)?;
            if accepted.iter().any(|(image,prior)|Rc::ptr_eq(&image.initialized,&c.image.initialized)&&index==*prior){return Err(GpuError::InvalidDescriptor("depth image clear repeats a subresource"));}
            accepted.push((c.image,index));
        }
        #[cfg(any(target_os="macos",target_os="ios"))]
        let result=self.metal.clear_shaped_depth_layers(&clears.iter().map(|c|(&c.image.metal,c.image.descriptor,c.mip,c.layer,c.depth)).collect::<Vec<_>>());
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        let result=self.vulkan.clear_shaped_depth_layers(&clears.iter().map(|c|(&c.image.vulkan,c.image.descriptor,c.mip,c.layer,c.depth)).collect::<Vec<_>>());
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        let result=Err(GpuError::NotImplemented(self.backend));
        for (image,index) in accepted{image.initialized[index].set(result.is_ok());}result
    }

    /// Copy a rendered depth-only 2D mip into a selected shadow-map array layer.
    pub fn copy_depth_texture_to_image(&self,texture:&NativeTexture,texture_mip:u32,image:&NativeImage,image_mip:u32,layer:u32)->Result<(),GpuError>{self.copy_depth_texture_image_batch(&[TextureImageCopy{texture,texture_mip,image,image_mip,layer,direction:TextureImageCopyDirection::TextureToImage}])}
    pub fn copy_depth_image_to_texture(&self,image:&NativeImage,image_mip:u32,layer:u32,texture:&NativeTexture,texture_mip:u32)->Result<(),GpuError>{self.copy_depth_texture_image_batch(&[TextureImageCopy{texture,texture_mip,image,image_mip,layer,direction:TextureImageCopyDirection::ImageToTexture}])}
    /// One submission for independent depth-only full-mip transfers, e.g.
    /// cascaded shadow maps. No duplicate mip/layer or partial depth writes.
    pub fn copy_depth_texture_image_batch(&self,copies:&[TextureImageCopy<'_>])->Result<(),GpuError>{
        use crate::image::{ImageShape,ImageUsage};
        if copies.is_empty()||copies.len()>64{return Err(GpuError::InvalidDescriptor("depth texture/image batch requires 1..64 copies"));}
        let mut accepted_textures:Vec<(&NativeTexture,u32)>=Vec::with_capacity(copies.len());
        let mut accepted_images:Vec<(&NativeImage,usize)>=Vec::with_capacity(copies.len());
        let mut extents=Vec::with_capacity(copies.len());
        for &TextureImageCopy{texture,texture_mip,image,image_mip,layer,direction} in copies{
            let to_image=direction==TextureImageCopyDirection::TextureToImage;
            self.require_backend(texture.backend)?;self.require_backend(image.backend)?;
            let tex=texture.descriptor;let img=image.descriptor;
            if !matches!(img.shape(),ImageShape::D2{..}|ImageShape::Cube{..})||img.format().depth_texture_format()!=Some(tex.format())||tex.samples()!=1||texture_mip>=tex.mip_levels()||image_mip>=img.mips(){return Err(GpuError::InvalidDescriptor("depth texture/array requires exact single-sample depth formats"));}
            let tex_usage=if to_image{TextureUsage::COPY_SOURCE}else{TextureUsage::COPY_DESTINATION};let img_usage=if to_image{ImageUsage::COPY_DESTINATION}else{ImageUsage::COPY_SOURCE};
            if !tex.usage().contains(tex_usage)||!img.usage().contains(img_usage){return Err(GpuError::InvalidDescriptor("depth texture/array copy usage missing"));}
            let index=img.subresource_index(image_mip,layer)?;let extent=tex.extent().mip(texture_mip)?;let other=img.extent().mip(image_mip)?;
            if extent.width()!=other.width()||extent.height()!=other.height()||!to_image&&!image.initialized[index].get(){return Err(GpuError::InvalidDescriptor("depth texture/array copy requires equal extents and initialized source"));}
            if accepted_textures.iter().any(|(prior,mip)|same_native_texture(texture,prior)&&texture_mip==*mip)||accepted_images.iter().any(|(prior,slot)|Rc::ptr_eq(&image.initialized,&prior.initialized)&&index==*slot){return Err(GpuError::InvalidDescriptor("depth texture/array batch repeats a subresource"));}
            accepted_textures.push((texture,texture_mip));accepted_images.push((image,index));extents.push(extent);
        }
        #[cfg(any(target_os="macos",target_os="ios"))]
        let result=self.metal.copy_texture_shaped_batch(&copies.iter().zip(extents).map(|(c,extent)|PreparedTextureImageCopy{texture:&c.texture.metal,texture_mip:c.texture_mip,image:&c.image.metal,image_mip:c.image_mip,layer:c.layer,extent,to_image:c.direction==TextureImageCopyDirection::TextureToImage,texture_origin:[0;2],image_origin:[0;2],full_texture:true}).collect::<Vec<_>>());
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        let result=self.vulkan.copy_texture_shaped_batch(&copies.iter().zip(extents).map(|(c,extent)|PreparedTextureImageCopy{texture:&c.texture.vulkan,texture_mip:c.texture_mip,image:&c.image.vulkan,image_mip:c.image_mip,layer:c.layer,extent,to_image:c.direction==TextureImageCopyDirection::TextureToImage,texture_origin:[0;2],image_origin:[0;2],full_texture:true}).collect::<Vec<_>>());
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        let result={let _=extents;Err(GpuError::NotImplemented(self.backend))};
        for (copy,(image,index)) in copies.iter().zip(accepted_images){if copy.direction==TextureImageCopyDirection::TextureToImage||result.is_err(){image.initialized[index].set(result.is_ok());}}
        result
    }

    /// Transfer a complete rendered/processed 2D color mip into an exact-format
    /// array layer or cube face, directly on the GPU with no host staging.
    pub fn copy_texture_to_image(&self,texture:&NativeTexture,texture_mip:u32,image:&NativeImage,image_mip:u32,layer:u32)->Result<(),GpuError>{
        self.copy_texture_image_batch(&[TextureImageCopy{texture,texture_mip,image,image_mip,layer,direction:TextureImageCopyDirection::TextureToImage}])
    }
    /// Reverse native transfer: a sampled shaped layer into a 2D target.
    pub fn copy_image_to_texture(&self,image:&NativeImage,image_mip:u32,layer:u32,texture:&NativeTexture,texture_mip:u32)->Result<(),GpuError>{
        self.copy_texture_image_batch(&[TextureImageCopy{texture,texture_mip,image,image_mip,layer,direction:TextureImageCopyDirection::ImageToTexture}])
    }
    /// 1..64 independent 2D target/array layer transfers, one submission.
    /// Every texture mip and shaped image subresource must be unique.
    pub fn copy_texture_image_batch(&self,copies:&[TextureImageCopy<'_>])->Result<(),GpuError>{
        if copies.is_empty()||copies.len()>64{return Err(GpuError::InvalidDescriptor("texture/image batch requires 1..64 copies"));}
        let mut regions=Vec::with_capacity(copies.len());
        for c in copies{
            let extent=c.texture.descriptor.extent().mip(c.texture_mip)?;
            let image_region=crate::image::ImageRegion::full(c.image.descriptor,c.image_mip,c.layer,1)?;
            regions.push(TextureImageRegionCopy{texture:c.texture,texture_region:ColorRegion{mip:c.texture_mip,x:0,y:0,extent},image:c.image,image_region,direction:c.direction});
        }
        self.copy_texture_image_regions(&regions)
    }
    /// Direct same-format 2D/array face region blits. Partial writes require
    /// the destination subresource already initialized; no region overlap/dependency.
    pub fn copy_texture_image_regions(&self,copies:&[TextureImageRegionCopy<'_>])->Result<(),GpuError>{
        self.copy_texture_image_regions_inner(copies,false)
    }
    /// Bounded native rectangle copy between a pure depth16/32 texture and an
    /// exact-format depth array/cube layer. Partial destinations must be initialized.
    /// Neither host byte transfer nor combined depth/stencil is admitted.
    pub fn copy_depth_texture_image_regions(&self,copies:&[DepthTextureImageRegionCopy<'_>])->Result<(),GpuError>{
        if copies.is_empty()||copies.len()>64{return Err(GpuError::InvalidDescriptor("depth region batch requires 1..64 copies"));}
        let regions:Vec<_>=copies.iter().map(|c|TextureImageRegionCopy{texture:c.texture,texture_region:ColorRegion{mip:c.texture_region.mip,x:c.texture_region.x,y:c.texture_region.y,extent:c.texture_region.extent},image:c.image,image_region:c.image_region,direction:c.direction}).collect();
        self.copy_texture_image_regions_inner(&regions,true)
    }
    fn copy_texture_image_regions_inner(&self,copies:&[TextureImageRegionCopy<'_>],depth:bool)->Result<(),GpuError>{
        use crate::image::{ImageShape,ImageUsage};
        if copies.is_empty()||copies.len()>64{return Err(GpuError::InvalidDescriptor("texture/image batch requires 1..64 copies"));}
        let mut accepted_textures:Vec<(&NativeTexture,u32)>=Vec::with_capacity(copies.len());
        let mut accepted_images:Vec<(&NativeImage,usize)>=Vec::with_capacity(copies.len());
        let mut full_flags=Vec::with_capacity(copies.len());
        for &TextureImageRegionCopy{texture,texture_region,image,image_region,direction} in copies{
            let to_image=direction==TextureImageCopyDirection::TextureToImage;
            self.require_backend(texture.backend)?;self.require_backend(image.backend)?;
            let tex=texture.descriptor;let img=image.descriptor;
            let exact_format=if depth{img.format().depth_texture_format()}else{img.format().color_texture_format()};
            if !matches!(img.shape(),ImageShape::D2{..}|ImageShape::Cube{..}) || exact_format!=Some(tex.format()) || tex.samples()!=1 || image_region.layer_count!=1{
                return Err(GpuError::InvalidDescriptor("texture/image copy requires exact format and single-sample 2D layer"));
            }
            let tex_usage=if to_image {TextureUsage::COPY_SOURCE}else{TextureUsage::COPY_DESTINATION};
            let img_usage=if to_image {ImageUsage::COPY_DESTINATION}else{ImageUsage::COPY_SOURCE};
            if !tex.usage().contains(tex_usage)||!img.usage().contains(img_usage){return Err(GpuError::InvalidDescriptor("texture/image transfer usage missing"));}
            let full_texture=texture_region.validate_bounds(tex)?;image_region.validate(img)?;
            if [image_region.origin.x,image_region.origin.y,image_region.extent.width(),image_region.extent.height()].into_iter().any(|v|v>i32::MAX as u32){return Err(GpuError::InvalidDescriptor("image rectangle outside native offset range"));}
            let full_image=image_region.is_full_subresource(img)?;
            let index=img.subresource_index(image_region.mip,image_region.base_layer)?;
            let extent=texture_region.extent;let other_extent=image_region.extent;
            if extent.width()!=other_extent.width()||extent.height()!=other_extent.height()||other_extent.depth()!=1 || (!to_image||!full_image)&&!image.initialized[index].get(){return Err(GpuError::InvalidDescriptor("texture/image transfer requires matching region extents and initialized source/partial destination"));}
            if accepted_textures.iter().any(|(prior,mip)|same_native_texture(texture,prior)&&texture_region.mip==*mip) || accepted_images.iter().any(|(prior,slot)|Rc::ptr_eq(&image.initialized,&prior.initialized)&&index==*slot){return Err(GpuError::InvalidDescriptor("texture/image batch repeats a subresource"));}
            accepted_textures.push((texture,texture_region.mip));accepted_images.push((image,index));full_flags.push(full_texture);
        }
        #[cfg(any(target_os="macos",target_os="ios"))]
        let result=self.metal.copy_texture_shaped_batch(&copies.iter().zip(full_flags).map(|(c,full_texture)|PreparedTextureImageCopy{texture:&c.texture.metal,texture_mip:c.texture_region.mip,image:&c.image.metal,image_mip:c.image_region.mip,layer:c.image_region.base_layer,extent:c.texture_region.extent,to_image:c.direction==TextureImageCopyDirection::TextureToImage,texture_origin:[c.texture_region.x,c.texture_region.y],image_origin:[c.image_region.origin.x,c.image_region.origin.y],full_texture}).collect::<Vec<_>>());
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        let result=self.vulkan.copy_texture_shaped_batch(&copies.iter().zip(full_flags).map(|(c,full_texture)|PreparedTextureImageCopy{texture:&c.texture.vulkan,texture_mip:c.texture_region.mip,image:&c.image.vulkan,image_mip:c.image_region.mip,layer:c.image_region.base_layer,extent:c.texture_region.extent,to_image:c.direction==TextureImageCopyDirection::TextureToImage,texture_origin:[c.texture_region.x,c.texture_region.y],image_origin:[c.image_region.origin.x,c.image_region.origin.y],full_texture}).collect::<Vec<_>>());
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        let result={let _=full_flags;Err(GpuError::NotImplemented(self.backend))};
        for (copy,(image,index)) in copies.iter().zip(accepted_images){
            if copy.direction==TextureImageCopyDirection::TextureToImage || result.is_err(){image.initialized[index].set(result.is_ok());}
        }
        result
    }

    /// Copy 1..64 independent matching regions between owned images in one native submission.
    /// For a same-image copy, source and destination mip/layer sets must be disjoint.
    /// No source or destination subresource may repeat within its image.
    pub fn copy_image_regions(&self, source: &NativeImage, destination: &NativeImage, copies: &[ImageCopyRegion]) -> Result<(), GpuError> {
        use crate::image::{ImageShape, ImageUsage};
        self.require_backend(source.backend)?; self.require_backend(destination.backend)?;
        let shape_kind = |shape| match shape { ImageShape::D1 { .. } => 0, ImageShape::D2 { .. } | ImageShape::Cube { .. } => 1, ImageShape::D3(_) => 2 };
        let same_image=Rc::ptr_eq(&source.initialized,&destination.initialized);
        if copies.is_empty() || copies.len() > 64
            || source.descriptor.format() != destination.descriptor.format()
            || shape_kind(source.descriptor.shape()) != shape_kind(destination.descriptor.shape())
            || !source.descriptor.usage().contains(ImageUsage::COPY_SOURCE) || !destination.descriptor.usage().contains(ImageUsage::COPY_DESTINATION) {
            return Err(GpuError::InvalidDescriptor("image copy batch requires 1..64 regions, matching format/shape/usage"));
        }
        let depth=source.descriptor.format().depth_texture_format().is_some();
        let mut sources = std::collections::BTreeSet::new();
        let mut destinations = std::collections::BTreeSet::new();
        for copy in copies {
            let (src, dst) = (copy.source, copy.destination);
            src.validate(source.descriptor)?; dst.validate(destination.descriptor)?;
            let source_single = crate::image::ImageRegion { layer_count: 1, ..src };
            let destination_single = crate::image::ImageRegion { layer_count: 1, ..dst };
            let full=destination_single.is_full_subresource(destination.descriptor)?;
            if depth {
                for region in [source_single,destination_single]{
                    if [region.origin.x,region.origin.y,region.origin.z,region.extent.width(),region.extent.height(),region.extent.depth()].into_iter().any(|value|value>i32::MAX as u32){return Err(GpuError::InvalidDescriptor("depth region outside native offset/extent range"));}
                }
            }else{source_single.native_packed_bytes(source.descriptor)?;destination_single.native_packed_bytes(destination.descriptor)?;}
            if src.layer_count != dst.layer_count || src.extent != dst.extent {
                return Err(GpuError::InvalidDescriptor("image copy layer counts and extents must match"));
            }
            for offset in 0..src.layer_count {
                let src_index = source.descriptor.subresource_index(src.mip, src.base_layer + offset)?;
                let dst_index = destination.descriptor.subresource_index(dst.mip, dst.base_layer + offset)?;
                if !sources.insert(src_index) || !destinations.insert(dst_index) || !source.initialized[src_index].get() || !full && !destination.initialized[dst_index].get() {
                    return Err(GpuError::InvalidDescriptor("image copy repeats a subresource or uses uninitialized source/partial destination"));
                }
            }
        }
        if same_image && !sources.is_disjoint(&destinations) {return Err(GpuError::InvalidDescriptor("same-image copy source and destination subresources overlap"));}
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let result = self.metal.copy_shaped_images(&source.metal, &destination.metal, copies);
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        let result = self.vulkan.copy_shaped_images(&source.vulkan, &destination.vulkan, copies);
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        let result = Err(GpuError::NotImplemented(self.backend));
        for index in destinations { destination.initialized[index].set(result.is_ok()); }
        if result.is_err() { for index in sources { source.initialized[index].set(false); } }
        result
    }

    fn depth_reduction_vertex()->Result<crate::shader::VertexShader,GpuError>{
        use crate::shader::{Float,Graph,ScalarComparison};
        let mut g=Graph::new()?;
        let index=g.vertex_index_as_float()?;
        let zero=g.constant::<Float>(&[0.])?;let one=g.constant::<Float>(&[1.])?;let two=g.constant::<Float>(&[2.])?;
        let low=g.constant::<Float>(&[-1.])?;let high=g.constant::<Float>(&[3.])?;
        let x=g.select(ScalarComparison::Equal,index,one,high,low)?;
        let y=g.select(ScalarComparison::Equal,index,two,high,low)?;
        let position=g.vec4(x,y,zero,one)?;g.vertex(position,&[])

    }
    fn depth_reduction_request()->DrawRequest<'static>{
        use crate::api::DrawRange;
        DrawRequest{vertex_buffers:&[],index:None,range:DrawRange{first:0,count:3},instances:DrawRange{first:0,count:1},base_vertex:0,stencil_reference:None,blend_constant:None,bindings:&[],depth:None,second_color:None,additional_colors:&[],resolve:None,viewport:None,scissor:None}
    }
    fn depth_reduction_pipeline(&self,vertex:&crate::shader::VertexShader,format:crate::TextureFormat,source:crate::Extent2d,target:crate::Extent2d,reduction:DepthMipReduction)->Result<NativeRenderPipeline,GpuError>{
        use crate::api::{CompareFunction,CullMode,DepthState,FrontFace,PrimitiveTopology};
        use crate::shader::{Float,Graph,ScalarComparison};
            let mut graph=Graph::new()?;
            let input=graph.depth_texture2d(0)?;
            let window=graph.fragment_position()?;
            let px=graph.extract(window,0)?;let py=graph.extract(window,1)?;
            let px=graph.floor(px)?;let py=graph.floor(py)?;
            let two=graph.constant::<Float>(&[2.])?;
            let base_x=graph.mul(px,two)?;let base_y=graph.mul(py,two)?;
            // For 1/2/3-wide source bins, always cover every source pixel exactly
            // in a destination bin. The odd final bin receives its third pixel.
            let coord_axis=|graph:&mut Graph,coord:crate::shader::Expr<Float>,base:crate::shader::Expr<Float>,source_size:u32,target_size:u32|->Result<Vec<crate::shader::Expr<Float>>,GpuError>{
                let mut coords=vec![base];
                if source_size>1{
                    let one=graph.constant::<Float>(&[1.])?;
                    coords.push(graph.add(base,one)?);
                    if !source_size.is_multiple_of(2){
                        let two=graph.constant::<Float>(&[2.])?;
                        let third=graph.add(base,two)?;
                        let last=graph.constant::<Float>(&[(target_size-1) as f32])?;
                        coords.push(graph.select(ScalarComparison::Equal,coord,last,third,coords[1])?);
                    }
                }
                Ok(coords)
            };
            let xs=coord_axis(&mut graph,px,base_x,source.width(),target.width())?;
            let ys=coord_axis(&mut graph,py,base_y,source.height(),target.height())?;
            let mut result=graph.fetch_depth2d_dynamic(input,xs[0],ys[0],source.width(),source.height(),0)?;
            for (row,&y) in ys.iter().enumerate(){for (column,&x) in xs.iter().enumerate(){
                if row==0&&column==0{continue;}
                let sample=graph.fetch_depth2d_dynamic(input,x,y,source.width(),source.height(),0)?;
                result=match reduction{DepthMipReduction::Minimum=>graph.min(result,sample)?,DepthMipReduction::Maximum=>graph.max(result,sample)?};
            }}
            let fragment=graph.depth_output(result,None)?;
            self.create_depth_output_graph_pipeline(crate::render_plan::GraphDepthDescriptor{vertex,vertex_buffers:&[],depth:DepthState{format,write:true,compare:CompareFunction::Always},depth_bias:None,stencil:None,preserve_depth:false,topology:PrimitiveTopology::TriangleList,front_face:FrontFace::CounterClockwise,cull:CullMode::None},&fragment)

    }

    fn color_filter_pipeline(&self,vertex:&crate::shader::VertexShader,format:crate::TextureFormat,extent:crate::Extent2d,taps:&[(i32,i32,f32)])->Result<NativeRenderPipeline,GpuError>{
        use crate::api::{ColorTargetState,CullMode,FrontFace,PrimitiveTopology};
        use crate::shader::{Float,Float4,Graph};
        let mut graph=Graph::new()?;
        let input=graph.texture2d(0)?;let window=graph.fragment_position()?;
        let x=graph.extract(window,0)?;let y=graph.extract(window,1)?;
        let x=graph.floor(x)?;let y=graph.floor(y)?;
        let mut sum=graph.constant::<Float4>(&[0.;4])?;
        for &(dx,dy,weight) in taps{
            if weight==0.{continue;}
            let sx=if dx==0{x}else{let offset=graph.constant::<Float>(&[dx as f32])?;graph.add(x,offset)?};
            let sy=if dy==0{y}else{let offset=graph.constant::<Float>(&[dy as f32])?;graph.add(y,offset)?};
            let pixel=graph.fetch_texel2d_dynamic(input,sx,sy,extent.width(),extent.height(),0)?;
            let coefficient=graph.constant::<Float>(&[weight])?;
            let contribution=graph.scale(pixel,coefficient)?;sum=graph.add(sum,contribution)?;
        }
        let fragment=graph.fragment(sum)?;
        self.create_graph_pipeline(crate::render_plan::GraphRenderDescriptor{vertex,fragment:&fragment,vertex_buffers:&[],color:ColorTargetState{format,blend:None,write_mask:15},second_color:None,additional_colors:&[],blend_constant:[0.;4],alpha_to_coverage:false,depth:None,depth_bias:None,stencil:None,samples:1,preserve_color:false,preserve_depth:false,topology:PrimitiveTopology::TriangleList,front_face:FrontFace::CounterClockwise,cull:CullMode::None})
    }

    /// Compile a filter once for repeated ordinary frame/material effect passes.
    pub fn create_color_filter(&self,format:crate::TextureFormat,extent:crate::Extent2d,kernel:&ColorFilterKernel)->Result<NativeColorFilter,GpuError>{
        if format.is_depth()||extent.width()>4096||extent.height()>4096{return Err(GpuError::InvalidDescriptor("color filter requires bounded color target extent"));}
        let center=kernel.weights.len() as i32/2;
        let taps:Vec<_>=kernel.weights.iter().enumerate().map(|(index,&weight)|{let offset=index as i32-center;match kernel.axis{FilterAxis::Horizontal=>(offset,0,weight),FilterAxis::Vertical=>(0,offset,weight)}}).collect();
        self.create_color_filter_from_taps(format,extent,&taps)
    }

    /// Compile a general bounded 1x1..7x7 odd row-major color kernel.
    /// Coefficients are explicit (not implicitly normalized).
    pub fn create_color_matrix_filter(&self,format:crate::TextureFormat,extent:crate::Extent2d,kernel:&ColorMatrixKernel)->Result<NativeColorFilter,GpuError>{
        let center_x=kernel.width as i32/2;let center_y=kernel.height as i32/2;
        let taps:Vec<_>=kernel.weights.iter().enumerate().map(|(index,&weight)|((index%kernel.width as usize) as i32-center_x,(index/kernel.width as usize) as i32-center_y,weight)).collect();
        self.create_color_filter_from_taps(format,extent,&taps)
    }
    fn create_color_filter_from_taps(&self,format:crate::TextureFormat,extent:crate::Extent2d,taps:&[(i32,i32,f32)])->Result<NativeColorFilter,GpuError>{
        if format.is_depth()||extent.width()>4096||extent.height()>4096{return Err(GpuError::InvalidDescriptor("color filter requires bounded color target extent"));}
        let vertex=Self::depth_reduction_vertex()?;
        let pipeline=self.color_filter_pipeline(&vertex,format,extent,taps)?;
        Ok(NativeColorFilter{pipeline,extent,source_extent:extent,format})
    }

    /// Compile a native nearest/linear/Catmull-Rom resampling pipeline with
    /// explicit source/destination extents. Reuse it through filter_color_mip.
    /// Edge taps are clamped; bicubic overshoot follows target-format conversion.
    pub fn create_color_resampler(&self,format:crate::TextureFormat,source_extent:crate::Extent2d,extent:crate::Extent2d,filter:ColorResampleFilter)->Result<NativeColorFilter,GpuError>{
        use crate::api::{ColorTargetState,CullMode,FrontFace,PrimitiveTopology};
        use crate::shader::{Expr,Float,Float4,Graph};
        if format.is_depth()||[source_extent.width(),source_extent.height(),extent.width(),extent.height()].into_iter().any(|n|n>4096){return Err(GpuError::InvalidDescriptor("resampler requires bounded color extents"));}
        let vertex=Self::depth_reduction_vertex()?;
        let mut graph=Graph::new()?;let input=graph.texture2d(0)?;let position=graph.fragment_position()?;
        let px=graph.extract(position,0)?;let py=graph.extract(position,1)?;
        let ratio_x=graph.constant::<Float>(&[source_extent.width() as f32/extent.width() as f32])?;
        let ratio_y=graph.constant::<Float>(&[source_extent.height() as f32/extent.height() as f32])?;
        let px=graph.mul(px,ratio_x)?;let py=graph.mul(py,ratio_y)?;
        let half=graph.constant::<Float>(&[0.5])?;let px=graph.sub(px,half)?;let py=graph.sub(py,half)?;
        type WeightedAxis=Vec<(Expr<Float>,Expr<Float>)>;
        let axis=|g:&mut Graph,coordinate:Expr<Float>|->Result<WeightedAxis,GpuError>{
            let one=g.constant::<Float>(&[1.])?;
            if filter==ColorResampleFilter::Nearest{
                let rounded=g.add(coordinate,half)?;let sample=g.floor(rounded)?;return Ok(vec![(sample,one)]);
            }
            let base=g.floor(coordinate)?;let t=g.sub(coordinate,base)?;let next=g.add(base,one)?;
            if filter==ColorResampleFilter::Linear {let left=g.sub(one,t)?;return Ok(vec![(base,left),(next,t)]);}
            // Standard Catmull-Rom weights for four neighboring texels.
            let two=g.constant::<Float>(&[2.])?;let one_half=g.constant::<Float>(&[1.5])?;let two_half=g.constant::<Float>(&[2.5])?;
            let t2=g.mul(t,t)?;let t3=g.mul(t2,t)?;
            let ht=g.mul(half,t)?;let ht2=g.mul(half,t2)?;let ht3=g.mul(half,t3)?;
            let w0=g.sub(t2,ht)?;let w0=g.sub(w0,ht3)?;
            let a=g.mul(two_half,t2)?;let b=g.mul(one_half,t3)?;let w1=g.sub(one,a)?;let w1=g.add(w1,b)?;
            let a=g.mul(two,t2)?;let w2=g.add(ht,a)?;let w2=g.sub(w2,b)?;
            let w3=g.sub(ht3,ht2)?;
            let prior=g.sub(base,one)?;let far=g.add(base,two)?;
            Ok(vec![(prior,w0),(base,w1),(next,w2),(far,w3)])
        };
        let xs=axis(&mut graph,px)?;let ys=axis(&mut graph,py)?;
        let mut output=graph.constant::<Float4>(&[0.;4])?;
        for &(y,yweight) in &ys{for &(x,xweight) in &xs{
            let pixel=graph.fetch_texel2d_dynamic(input,x,y,source_extent.width(),source_extent.height(),0)?;
            let weight=graph.mul(xweight,yweight)?;let tap=graph.scale(pixel,weight)?;output=graph.add(output,tap)?;
        }}
        let fragment=graph.fragment(output)?;
        let pipeline=self.create_graph_pipeline(crate::render_plan::GraphRenderDescriptor{vertex:&vertex,fragment:&fragment,vertex_buffers:&[],color:ColorTargetState{format,blend:None,write_mask:15},second_color:None,additional_colors:&[],blend_constant:[0.;4],alpha_to_coverage:false,depth:None,depth_bias:None,stencil:None,samples:1,preserve_color:false,preserve_depth:false,topology:PrimitiveTopology::TriangleList,front_face:FrontFace::CounterClockwise,cull:CullMode::None})?;
        Ok(NativeColorFilter{pipeline,extent,source_extent,format})
    }

    /// Native clamp-edge separable convolution between owned regular 2D mips.
    /// For repeated work prefer retaining the compiled filter and using
    /// filter_color_mip rather than compiling on each call.
    pub fn filter_color_texture(&self,source:&NativeTexture,source_mip:u32,destination:&NativeTexture,destination_mip:u32,kernel:&ColorFilterKernel)->Result<(),GpuError>{
        let filter=self.create_color_filter(destination.descriptor.format(),destination.descriptor.extent().mip(destination_mip)?,kernel)?;
        self.filter_color_mip(&filter,ColorFilterMip::Texture(source,source_mip),ColorFilterMip::Texture(destination,destination_mip))
    }

    /// Execute a reusable native graph filter with ordinary or array/cube
    /// source and destination mip/face selections. Same native subresource
    /// feedback is forbidden. There is no hidden intermediate image.
    pub fn filter_color_mip(&self,filter:&NativeColorFilter,source:ColorFilterMip<'_>,destination:ColorFilterMip<'_>)->Result<(),GpuError>{
        use crate::api::{TextureAspect,TextureViewDescriptor};
        use crate::image::{ImageAspect,ImageShape,ImageUsage,ImageViewDescriptor,ViewDimension};
        self.require_backend(filter.pipeline.backend)?;
        let texture_view;let image_view;
        let resource=match source{
            ColorFilterMip::Texture(texture,mip)=>{
                self.require_backend(texture.backend)?;let d=texture.descriptor;
                if d.format().is_depth()||mip>=d.mip_levels()||d.samples()!=1||!d.usage().contains(TextureUsage::SAMPLED)||d.extent().mip(mip)?!=filter.source_extent{return Err(GpuError::InvalidDescriptor("filter source requires matching single-sample sampled color extent"));}
                texture_view=self.create_texture_view(texture,TextureViewDescriptor{base_mip:mip,mip_count:1,aspect:TextureAspect::Color})?;
                GraphBindingResource::Texture(&texture_view)
            }
            ColorFilterMip::Shaped(image,mip,layer)=>{
                self.require_backend(image.backend)?;let d=image.descriptor;
                if d.format().has_depth()||d.format().has_stencil()||!matches!(d.shape(),ImageShape::D2{..}|ImageShape::Cube{..})||d.samples()!=1||!d.usage().contains(ImageUsage::SAMPLED){return Err(GpuError::InvalidDescriptor("filter source requires sampled shaped color layer"));}
                d.subresource_index(mip,layer)?;let extent=d.extent().mip(mip)?;
                if extent.width()!=filter.source_extent.width()||extent.height()!=filter.source_extent.height(){return Err(GpuError::InvalidDescriptor("filter source extent mismatch"));}
                image_view=self.create_image_view(image,ImageViewDescriptor{dimension:ViewDimension::D2,aspect:ImageAspect::Color,base_mip:mip,mip_count:1,base_layer:layer,layer_count:1})?;
                GraphBindingResource::ShapedTexture(&image_view)
            }
        };
        let bindings=[GraphBinding{binding:0,resource}];let request=DrawRequest{bindings:&bindings,..Self::depth_reduction_request()};
        match destination{
            ColorFilterMip::Texture(texture,mip)=>{
                self.require_backend(texture.backend)?;let d=texture.descriptor;
                if d.format()!=filter.format||mip>=d.mip_levels()||d.samples()!=1||!d.usage().contains(TextureUsage::RENDER_ATTACHMENT)||d.extent().mip(mip)?!=filter.extent{return Err(GpuError::InvalidDescriptor("filter target format/extent/usage mismatch"));}
                self.draw_graph(&filter.pipeline,texture,mip,request,[0.;4])
            }
            ColorFilterMip::Shaped(image,mip,layer)=>{
                self.require_backend(image.backend)?;let d=image.descriptor;
                if d.format().color_texture_format()!=Some(filter.format)||!matches!(d.shape(),ImageShape::D2{..}|ImageShape::Cube{..})||d.samples()!=1||!d.usage().contains(ImageUsage::COLOR_ATTACHMENT){return Err(GpuError::InvalidDescriptor("filter target requires matching shaped renderable color layer"));}
                d.subresource_index(mip,layer)?;let extent=d.extent().mip(mip)?;
                if extent.width()!=filter.extent.width()||extent.height()!=filter.extent.height(){return Err(GpuError::InvalidDescriptor("filter target extent mismatch"));}
                self.draw_graph_image_layer(&filter.pipeline,image,mip,layer,request,&[],[0.;4])
            }
        }
    }

    fn color_reduction_pipeline(&self,vertex:&crate::shader::VertexShader,format:crate::TextureFormat,source:crate::Extent2d,target:crate::Extent2d,reduction:ColorMipReduction)->Result<NativeRenderPipeline,GpuError>{
        use crate::api::{ColorTargetState,CullMode,FrontFace,PrimitiveTopology};
        use crate::shader::{Expr,Float,Float3,Float4,Graph,ScalarComparison};
        use crate::TextureFormat;
        if reduction==ColorMipReduction::NormalMapRgb&&!matches!(format,TextureFormat::Rgba8Unorm|TextureFormat::Bgra8Unorm|TextureFormat::Rgba16Unorm|TextureFormat::Rgb10a2Unorm)||reduction==ColorMipReduction::NormalMapRg&&!matches!(format,TextureFormat::Rg8Unorm|TextureFormat::Rg16Unorm){return Err(GpuError::InvalidDescriptor("normal map reduction requires matching linear UNORM RGB/RG format"));}
        let mut graph=Graph::new()?;
        let input=graph.texture2d(0)?;
        let window=graph.fragment_position()?;
        let px=graph.extract(window,0)?;let py=graph.extract(window,1)?;
        let px=graph.floor(px)?;let py=graph.floor(py)?;
        let zero=graph.constant::<Float>(&[0.])?;let one=graph.constant::<Float>(&[1.])?;let two=graph.constant::<Float>(&[2.])?;
        let base_x=graph.mul(px,two)?;let base_y=graph.mul(py,two)?;
        type WeightedAxis=Vec<(Expr<Float>,Expr<Float>)>;
        let axis=|g:&mut Graph,coord:Expr<Float>,base:Expr<Float>,source_size:u32,target_size:u32|->Result<WeightedAxis,GpuError>{
            let mut values=vec![(base,one)];
            if source_size>1{
                values.push((g.add(base,one)?,one));
                if !source_size.is_multiple_of(2){
                    let third=g.add(base,two)?;
                    let last=g.constant::<Float>(&[(target_size-1) as f32])?;
                    values.push((g.select(ScalarComparison::Equal,coord,last,third,values[1].0)?,g.select(ScalarComparison::Equal,coord,last,one,zero)?));
                }
            }
            Ok(values)
        };
        let xs=axis(&mut graph,px,base_x,source.width(),target.width())?;
        let ys=axis(&mut graph,py,base_y,source.height(),target.height())?;
        let normal_map=matches!(reduction,ColorMipReduction::NormalMapRgb|ColorMipReduction::NormalMapRg);
        let decode=|g:&mut Graph,sample:Expr<Float4>|->Result<Expr<Float4>,GpuError>{
            if !normal_map{return Ok(sample);}
            let alpha=g.extract(sample,3)?;
            let value=if reduction==ColorMipReduction::NormalMapRg{
                let x=g.extract(sample,0)?;let y=g.extract(sample,1)?;
                let x=g.mul(x,two)?;let y=g.mul(y,two)?;
                let x=g.sub(x,one)?;let y=g.sub(y,one)?;
                let xx=g.mul(x,x)?;let yy=g.mul(y,y)?;let xy=g.add(xx,yy)?;
                let zz=g.sub(one,xy)?;let zz=g.max(zz,zero)?;let z=g.sqrt(zz)?;
                g.vec3(x,y,z)?
            }else{let rgb=g.xyz(sample)?;let rgb=g.scale(rgb,two)?;let ones=g.splat::<Float3>(one)?;g.sub(rgb,ones)?};
            g.rgba(value,alpha)
        };
        let first=graph.fetch_texel2d_dynamic(input,xs[0].0,ys[0].0,source.width(),source.height(),0)?;
        let mut result=decode(&mut graph,first)?;
        let mut weight_sum=one;
        for (row,&(y,yweight)) in ys.iter().enumerate(){for (column,&(x,xweight)) in xs.iter().enumerate(){
            if row==0&&column==0{continue;}
            let sample=graph.fetch_texel2d_dynamic(input,x,y,source.width(),source.height(),0)?;
            let sample=decode(&mut graph,sample)?;
            result=match reduction{
                ColorMipReduction::Minimum=>graph.min(result,sample)?,
                ColorMipReduction::Maximum=>graph.max(result,sample)?,
                ColorMipReduction::Average|ColorMipReduction::NormalMapRgb|ColorMipReduction::NormalMapRg=>{let weight=graph.mul(xweight,yweight)?;weight_sum=graph.add(weight_sum,weight)?;let contribution=graph.scale(sample,weight)?;graph.add(result,contribution)?}
            };
        }}
        if reduction==ColorMipReduction::Average||normal_map{let denominator=graph.splat::<Float4>(weight_sum)?;result=graph.div(result,denominator)?;}
        if normal_map{
            let alpha=graph.extract(result,3)?;let normal=graph.xyz(result)?;
            let len_sq=graph.dot(normal,normal)?;let epsilon=graph.constant::<Float>(&[1e-12])?;
            let safe_len=graph.max(len_sq,epsilon)?;let safe_len=graph.sqrt(safe_len)?;
            let reciprocal=graph.div(one,safe_len)?;let normalized=graph.scale(normal,reciprocal)?;
            let fallback=graph.constant::<Float3>(&[0.,0.,1.])?;
            let normalized=graph.select(ScalarComparison::Greater,len_sq,epsilon,normalized,fallback)?;
            let ones=graph.splat::<Float3>(one)?;let biased=graph.add(normalized,ones)?;
            let half=graph.constant::<Float>(&[0.5])?;let encoded=graph.scale(biased,half)?;
            result=graph.rgba(encoded,alpha)?;
        }
        let fragment=graph.fragment(result)?;
        self.create_graph_pipeline(crate::render_plan::GraphRenderDescriptor{vertex,fragment:&fragment,vertex_buffers:&[],color:ColorTargetState{format,blend:None,write_mask:15},second_color:None,additional_colors:&[],blend_constant:[0.;4],alpha_to_coverage:false,depth:None,depth_bias:None,stencil:None,samples:1,preserve_color:false,preserve_depth:false,topology:PrimitiveTopology::TriangleList,front_face:FrontFace::CounterClockwise,cull:CullMode::None})
    }

    /// Programmable native color mip min/max/box-average, including odd tail
    /// pixels, for one ordinary owned single-sample sampled/render texture.
    /// Operates in shader-visible color space, not compressed storage bytes.
    pub fn reduce_color_texture_mips(&self,texture:&NativeTexture,reduction:ColorMipReduction)->Result<(),GpuError>{
        use crate::api::{TextureAspect,TextureViewDescriptor};
        self.require_backend(texture.backend)?;let d=texture.descriptor;
        if d.format().is_depth()||d.samples()!=1||d.mip_levels()<2||!d.usage().contains(TextureUsage::SAMPLED|TextureUsage::RENDER_ATTACHMENT)||d.extent().width()>4096||d.extent().height()>4096{return Err(GpuError::InvalidDescriptor("color reduction requires sampled/render color mip chain"));}
        let vertex=Self::depth_reduction_vertex()?;
        for mip in 1..d.mip_levels(){
            let pipeline=self.color_reduction_pipeline(&vertex,d.format(),d.extent().mip(mip-1)?,d.extent().mip(mip)?,reduction)?;
            let view=self.create_texture_view(texture,TextureViewDescriptor{base_mip:mip-1,mip_count:1,aspect:TextureAspect::Color})?;
            let bindings=[GraphBinding{binding:0,resource:GraphBindingResource::Texture(&view)}];
            self.draw_graph(&pipeline,texture,mip,DrawRequest{bindings:&bindings,..Self::depth_reduction_request()},[0.;4])?;
        }
        Ok(())
    }

    /// Native same-coordinate shader resolve of an initialized color MSAA
    /// attachment into a single-sample color texture. Explicitly choose sample
    /// zero, component min/max or the arithmetic average. Unlike attachment
    /// resolve, the source must also have sampled usage.
    pub fn resolve_color_texture_programmable(&self,source:&NativeTexture,destination:&NativeTexture,destination_mip:u32,mode:ColorSampleReduction)->Result<(),GpuError>{
        self.validate_programmable_resolve_pair(source,destination,destination_mip)?;
        let d=source.descriptor;
        let program=self.create_color_resolve_program(d.format(),d.samples(),d.extent(),mode)?;
        self.resolve_with_program(&program,source,destination,destination_mip)
    }

    /// Compile once and retain the native color per-sample resolve graph for
    /// repeated attachments of exactly the same format, extent and sample count.
    pub fn create_color_resolve_program(&self,format:crate::TextureFormat,samples:u32,extent:crate::Extent2d,mode:ColorSampleReduction)->Result<NativeProgrammableResolve,GpuError>{
        use crate::api::{ColorTargetState,CullMode,FrontFace,PrimitiveTopology};
        use crate::shader::{Float4,Graph};
        if format.is_depth()||!matches!(samples,2|4|8)||extent.width()>4096||extent.height()>4096{
            return Err(GpuError::InvalidDescriptor("invalid programmable color resolve format, extent or samples"));
        }
        let vertex=Self::depth_reduction_vertex()?;
        let mut graph=Graph::new()?;
        let input=graph.multisample_color_texture2d(0,samples as u8)?;
        let pos=graph.fragment_position()?;
        let x=graph.extract(pos,0)?;let y=graph.extract(pos,1)?;
        let coordinates=[graph.floor(x)?,graph.floor(y)?];let extent_words=[extent.width(),extent.height()];
        let mut value=graph.fetch_color_ms2d_dynamic(input,coordinates,extent_words,0)?;
        if mode!=ColorSampleReduction::SampleZero{
            for sample in 1..samples as u8{
                let next=graph.fetch_color_ms2d_dynamic(input,coordinates,extent_words,sample)?;
                value=match mode{ColorSampleReduction::Minimum=>graph.min(value,next)?,ColorSampleReduction::Maximum=>graph.max(value,next)?,ColorSampleReduction::Average=>graph.add(value,next)?,ColorSampleReduction::SampleZero=>value};
            }
            if mode==ColorSampleReduction::Average{
                let reciprocal=graph.constant::<Float4>(&[1.0/samples as f32;4])?;
                value=graph.mul(value,reciprocal)?;
            }
        }
        let fragment=graph.fragment(value)?;
        let pipeline=self.create_graph_pipeline(crate::render_plan::GraphRenderDescriptor{vertex:&vertex,fragment:&fragment,vertex_buffers:&[],color:ColorTargetState{format,blend:None,write_mask:15},second_color:None,additional_colors:&[],blend_constant:[0.;4],alpha_to_coverage:false,depth:None,depth_bias:None,stencil:None,samples:1,preserve_color:false,preserve_depth:false,topology:PrimitiveTopology::TriangleList,front_face:FrontFace::CounterClockwise,cull:CullMode::None})?;
        Ok(NativeProgrammableResolve{pipeline,format,samples,extent})
    }
    /// Same shader resolve directly to an admitted native single-sample
    /// color image layer/cube face.
    pub fn resolve_color_image_layer_programmable(&self,source:&NativeTexture,image:&NativeImage,mip:u32,layer:u32,mode:ColorSampleReduction)->Result<(),GpuError>{
        let (target,index)=self.shaped_attachment_proxy(image,mip,layer,false)?;
        let result=self.resolve_color_texture_programmable(source,&target,0,mode);
        image.initialized[index].set(result.is_ok());
        result
    }

    /// Native color reduction directly within selected array layers/cube faces.
    /// Every level reuses its graph pipeline across the selected layers.
    pub fn reduce_color_image_layer_mips(&self,image:&NativeImage,base_layer:u32,layer_count:u32,reduction:ColorMipReduction)->Result<(),GpuError>{
        use crate::image::{ImageAspect,ImageShape,ImageUsage,ImageViewDescriptor,ViewDimension};
        self.require_backend(image.backend)?;let d=image.descriptor;
        let format=d.format().color_texture_format().ok_or(GpuError::InvalidDescriptor("renderable exact color image required"))?;
        let end=base_layer.checked_add(layer_count).ok_or(GpuError::SizeOverflow)?;
        if !matches!(d.shape(),ImageShape::D2{..}|ImageShape::Cube{..})||d.samples()!=1||layer_count==0||end>d.layers()||d.mips()<2||layer_count.checked_mul(d.mips()-1).is_none_or(|n|n>256)||!d.usage().contains(ImageUsage::SAMPLED|ImageUsage::COLOR_ATTACHMENT)||d.extent().width()>4096||d.extent().height()>4096{return Err(GpuError::InvalidDescriptor("color reduction requires sampled/render 2D/cube color and 1..256 selected mip draws"));}
        for layer in base_layer..end{if !image.initialized[d.subresource_index(0,layer)?].get(){return Err(GpuError::InvalidDescriptor("every selected base color layer must be initialized"));}}
        let vertex=Self::depth_reduction_vertex()?;
        for mip in 1..d.mips(){
            let source=d.extent().mip(mip-1)?;let target=d.extent().mip(mip)?;
            let pipeline=self.color_reduction_pipeline(&vertex,format,crate::Extent2d::new(source.width(),source.height())?,crate::Extent2d::new(target.width(),target.height())?,reduction)?;
            for layer in base_layer..end{
                let view=self.create_image_view(image,ImageViewDescriptor{dimension:ViewDimension::D2,aspect:ImageAspect::Color,base_mip:mip-1,mip_count:1,base_layer:layer,layer_count:1})?;
                let bindings=[GraphBinding{binding:0,resource:GraphBindingResource::ShapedTexture(&view)}];
                self.draw_graph_image_layer(&pipeline,image,mip,layer,DrawRequest{bindings:&bindings,..Self::depth_reduction_request()},&[],[0.;4])?;
            }
        }
        Ok(())
    }

    /// Build an ordinary pure depth texture's mip chain by rendering a
    /// full-screen triangle into each next mip; no CPU pixel access. Odd
    /// source dimensions include the trailing texels in the final output bin.
    /// The caller selects minimum/maximum according to its depth convention.
    pub fn generate_depth_texture_mips(&self,texture:&NativeTexture,reduction:DepthMipReduction)->Result<(),GpuError>{
        use crate::api::{TextureAspect,TextureViewDescriptor};
        self.require_backend(texture.backend)?;
        let desc=texture.descriptor;
        if !matches!(desc.format(),crate::TextureFormat::Depth16Unorm|crate::TextureFormat::Depth32Float)||desc.samples()!=1||desc.mip_levels()<2||!desc.usage().contains(TextureUsage::SAMPLED|TextureUsage::RENDER_ATTACHMENT)||desc.extent().width()>4096||desc.extent().height()>4096{return Err(GpuError::InvalidDescriptor("depth mip reduction requires sampled/attachment pure single-sample depth with bounded mip chain"));}
        let vertex=Self::depth_reduction_vertex()?;
        for mip in 1..desc.mip_levels(){
            let source=desc.extent().mip(mip-1)?;let target=desc.extent().mip(mip)?;
            let pipeline=self.depth_reduction_pipeline(&vertex,desc.format(),source,target,reduction)?;
            let view=self.create_texture_view(texture,TextureViewDescriptor{base_mip:mip-1,mip_count:1,aspect:TextureAspect::Depth})?;
            let bindings=[GraphBinding{binding:0,resource:GraphBindingResource::Texture(&view)}];
            self.draw_depth_graph(&pipeline,DepthTarget{texture,mip,clear:1.,stencil_clear:0},DrawRequest{bindings:&bindings,..Self::depth_reduction_request()},&[])?;
        }
        Ok(())
    }

    /// Resolve each pixel of an initialized, sampled pure-depth multisample
    /// texture by explicitly selecting sample zero or reducing all samples.
    /// This is a native depth-output draw, not a fixed-function resolve.
    pub fn resolve_depth_texture_programmable(&self,source:&NativeTexture,destination:&NativeTexture,destination_mip:u32,mode:DepthResolveMode)->Result<(),GpuError>{
        self.validate_programmable_resolve_pair(source,destination,destination_mip)?;
        let d=source.descriptor;
        let program=self.create_depth_resolve_program(d.format(),d.samples(),d.extent(),mode)?;
        self.resolve_with_program(&program,source,destination,destination_mip)
    }

    /// Compile once and retain the native depth per-sample resolve graph for
    /// repeated attachments of exactly the same format, extent and sample count.
    pub fn create_depth_resolve_program(&self,format:crate::TextureFormat,samples:u32,extent:crate::Extent2d,mode:DepthResolveMode)->Result<NativeProgrammableResolve,GpuError>{
        use crate::api::{CompareFunction,CullMode,DepthState,FrontFace,PrimitiveTopology};
        use crate::shader::Graph;
        if !matches!(format,crate::TextureFormat::Depth16Unorm|crate::TextureFormat::Depth32Float)||!matches!(samples,2|4|8)||extent.width()>4096||extent.height()>4096{
            return Err(GpuError::InvalidDescriptor("invalid programmable depth resolve format, extent or samples"));
        }
        let vertex=Self::depth_reduction_vertex()?;
        let mut graph=Graph::new()?;
        let input=graph.multisample_depth_texture2d(0,samples as u8)?;
        let pos=graph.fragment_position()?;
        let x=graph.extract(pos,0)?;let y=graph.extract(pos,1)?;
        let coordinates=[graph.floor(x)?,graph.floor(y)?];
        let extent_words=[extent.width(),extent.height()];
        let mut value=graph.fetch_depth_ms2d_dynamic(input,coordinates,extent_words,0)?;
        if mode!=DepthResolveMode::SampleZero{
            for sample in 1..samples as u8{
                let next=graph.fetch_depth_ms2d_dynamic(input,coordinates,extent_words,sample)?;
                value=match mode{DepthResolveMode::Minimum=>graph.min(value,next)?,DepthResolveMode::Maximum=>graph.max(value,next)?,DepthResolveMode::SampleZero=>value};
            }
        }
        let fragment=graph.depth_output(value,None)?;
        let pipeline=self.create_depth_output_graph_pipeline(crate::render_plan::GraphDepthDescriptor{vertex:&vertex,vertex_buffers:&[],depth:DepthState{format,write:true,compare:CompareFunction::Always},depth_bias:None,stencil:None,preserve_depth:false,topology:PrimitiveTopology::TriangleList,front_face:FrontFace::CounterClockwise,cull:CullMode::None},&fragment)?;
        Ok(NativeProgrammableResolve{pipeline,format,samples,extent})
    }
    fn validate_programmable_resolve_pair(&self,source:&NativeTexture,destination:&NativeTexture,destination_mip:u32)->Result<(),GpuError>{
        self.require_backend(source.backend)?;
        self.require_backend(destination.backend)?;
        let src=source.descriptor;let dst=destination.descriptor;let extent=src.extent();
        if !matches!(src.samples(),2|4|8)||dst.samples()!=1||src.format()!=dst.format()
            ||!src.usage().contains(TextureUsage::SAMPLED|TextureUsage::RENDER_ATTACHMENT)
            ||!dst.usage().contains(TextureUsage::RENDER_ATTACHMENT)
            ||destination_mip>=dst.mip_levels()||extent!=dst.extent().mip(destination_mip)?
            ||extent.width()>4096||extent.height()>4096{
            return Err(GpuError::InvalidDescriptor("programmable resolve requires equal-extent exact-format sampled MS source and single sample attachment destination"));
        }
        Ok(())
    }

    /// Reuse a retained native resolve pipeline. The source is checked for
    /// initialization/ownership by the ordinary graph binding path; sample
    /// and shape metadata cannot differ from compiled intent.
    pub fn resolve_with_program(&self,program:&NativeProgrammableResolve,source:&NativeTexture,destination:&NativeTexture,destination_mip:u32)->Result<(),GpuError>{
        use crate::api::{TextureAspect,TextureViewDescriptor};
        self.require_backend(program.pipeline.backend)?;
        self.validate_programmable_resolve_pair(source,destination,destination_mip)?;
        let src=source.descriptor;
        if src.format()!=program.format||src.samples()!=program.samples||src.extent()!=program.extent{
            return Err(GpuError::InvalidDescriptor("resolve program resource mismatch"));
        }
        let depth=program.format.is_depth();
        let view=self.create_texture_view(source,TextureViewDescriptor{base_mip:0,mip_count:1,aspect:if depth{TextureAspect::Depth}else{TextureAspect::Color}})?;
        self.resolve_program_binding(program,GraphBindingResource::Texture(&view),destination,destination_mip)
    }

    fn resolve_program_binding(&self,program:&NativeProgrammableResolve,resource:GraphBindingResource<'_>,destination:&NativeTexture,destination_mip:u32)->Result<(),GpuError>{
        self.require_backend(program.pipeline.backend)?;
        self.require_backend(destination.backend)?;
        let dst=destination.descriptor;
        if dst.samples()!=1||dst.format()!=program.format||!dst.usage().contains(TextureUsage::RENDER_ATTACHMENT)
            ||destination_mip>=dst.mip_levels()||dst.extent().mip(destination_mip)?!=program.extent{
            return Err(GpuError::InvalidDescriptor("resolve program destination mismatch"));
        }
        let bindings=[GraphBinding{binding:0,resource}];
        let request=DrawRequest{bindings:&bindings,..Self::depth_reduction_request()};
        if program.format.is_depth(){
            self.draw_depth_graph(&program.pipeline,DepthTarget{texture:destination,mip:destination_mip,clear:1.,stencil_clear:0},request,&[])
        }else{
            self.draw_graph(&program.pipeline,destination,destination_mip,request,[0.;4])
        }
    }

    /// Resolve a selected sampled multisample 2D view of a native Vulkan
    /// array layer using the same retained program as ordinary textures.
    pub fn resolve_image_view_with_program(&self,program:&NativeProgrammableResolve,source:&NativeImageView,destination:&NativeTexture,destination_mip:u32)->Result<(),GpuError>{
        use crate::image::{ImageAspect,ImageUsage,ViewDimension};
        self.require_backend(source.image.backend)?;
        if self.backend!=Backend::Vulkan{return Err(GpuError::NotImplemented(self.backend));}
        let d=source.image.descriptor;
        let depth=program.format.is_depth();
        let format=if depth{source.format.depth_texture_format()}else{source.format.color_texture_format()};
        let extent=d.extent();
        source.descriptor.validate(d)?;
        if d.samples()!=program.samples||format!=Some(program.format)||extent.width()!=program.extent.width()||extent.height()!=program.extent.height()
            ||source.descriptor.dimension!=ViewDimension::D2||source.descriptor.base_mip!=0||source.descriptor.mip_count!=1||source.descriptor.layer_count!=1
            ||source.descriptor.aspect!=if depth{ImageAspect::Depth}else{ImageAspect::Color}
            ||!source.swizzle.is_identity()||!d.usage().contains(ImageUsage::SAMPLED){
            return Err(GpuError::InvalidDescriptor("multisample image view does not match retained resolve program"));
        }
        self.resolve_program_binding(program,GraphBindingResource::ShapedTexture(source),destination,destination_mip)
    }

    /// Reuse a retained resolve program for a regular sampled source and
    /// selected native shaped single-sample attachment destination.
    pub fn resolve_image_layer_with_program(&self,program:&NativeProgrammableResolve,source:&NativeTexture,destination:&NativeImage,mip:u32,layer:u32)->Result<(),GpuError>{
        let (target,index)=self.shaped_attachment_proxy(destination,mip,layer,program.format.is_depth())?;
        let result=self.resolve_with_program(program,source,&target,0);
        destination.initialized[index].set(result.is_ok());result
    }

    /// Both source and destination are direct native selected layers. Source
    /// must be sampled MSAA, destination a single-sample attachment; never
    /// read or write another layer implicitly.
    pub fn resolve_image_view_to_layer_with_program(&self,program:&NativeProgrammableResolve,source:&NativeImageView,destination:&NativeImage,mip:u32,layer:u32)->Result<(),GpuError>{
        let (target,index)=self.shaped_attachment_proxy(destination,mip,layer,program.format.is_depth())?;
        let result=self.resolve_image_view_with_program(program,source,&target,0);
        destination.initialized[index].set(result.is_ok());result
    }
    /// Programmable pure-depth per-sample resolve to a selected native single
    /// sample array layer or cube face; no intermediate attachment or readback.
    pub fn resolve_depth_image_layer_programmable(&self,source:&NativeTexture,image:&NativeImage,mip:u32,layer:u32,mode:DepthResolveMode)->Result<(),GpuError>{
        let (target,index)=self.shaped_attachment_proxy(image,mip,layer,true)?;
        let result=self.resolve_depth_texture_programmable(source,&target,0,mode);
        if result.is_ok(){image.initialized[index].set(true);}
        result
    }

    /// Same native min/max hierarchy for selected owned depth array layers or
    /// cube faces. Each stage reuses one pipeline across the selected layers;
    /// no staging/ordinary depth texture or implicit cross-face filtering.
    pub fn generate_depth_image_layer_mips(&self,image:&NativeImage,base_layer:u32,layer_count:u32,reduction:DepthMipReduction)->Result<(),GpuError>{
        use crate::image::{ImageAspect,ImageShape,ImageUsage,ImageViewDescriptor,ViewDimension};
        self.require_backend(image.backend)?;let d=image.descriptor;
        let format=d.format().depth_texture_format().ok_or(GpuError::InvalidDescriptor("pure depth image required"))?;
        let end=base_layer.checked_add(layer_count).ok_or(GpuError::SizeOverflow)?;
        if !matches!(d.shape(),ImageShape::D2{..}|ImageShape::Cube{..})||d.samples()!=1||layer_count==0||end>d.layers()||d.mips()<2||layer_count.checked_mul(d.mips()-1).is_none_or(|count|count>256)||!d.usage().contains(ImageUsage::SAMPLED|ImageUsage::DEPTH_STENCIL_ATTACHMENT)||d.extent().width()>4096||d.extent().height()>4096{return Err(GpuError::InvalidDescriptor("depth layer hierarchy requires sampled/attachment 2D/cube depth and 1..256 selected mip draws"));}
        for layer in base_layer..end{if !image.initialized[d.subresource_index(0,layer)?].get(){return Err(GpuError::InvalidDescriptor("every selected base depth layer must be initialized"));}}
        let vertex=Self::depth_reduction_vertex()?;
        for mip in 1..d.mips(){
            let source=d.extent().mip(mip-1)?;let target=d.extent().mip(mip)?;
            let pipeline=self.depth_reduction_pipeline(&vertex,format,crate::Extent2d::new(source.width(),source.height())?,crate::Extent2d::new(target.width(),target.height())?,reduction)?;
            for layer in base_layer..end{
                let view=self.create_image_view(image,ImageViewDescriptor{dimension:ViewDimension::D2,aspect:ImageAspect::Depth,base_mip:mip-1,mip_count:1,base_layer:layer,layer_count:1})?;
                let bindings=[GraphBinding{binding:0,resource:GraphBindingResource::ShapedTexture(&view)}];
                self.draw_depth_graph_image_layer(&pipeline,image,mip,layer,DrawRequest{bindings:&bindings,..Self::depth_reduction_request()},&[],1.)?;
            }
        }
        Ok(())
    }

    /// Generate all layer/face mip chains (including full 3D volumes) from
    /// initialized base levels. Exact filtering/rounding is backend-specific.
    pub fn generate_image_mips(&self, image: &NativeImage) -> Result<(), GpuError> {
        if image.descriptor.format().has_depth(){return Err(GpuError::InvalidDescriptor("depth image mip generation is not implemented"));}
        use crate::image::ImageUsage;
        self.require_backend(image.backend)?;
        let descriptor = image.descriptor;
        if descriptor.format().compressed() || descriptor.mips() < 2 || !descriptor.usage().contains(ImageUsage::SAMPLED | ImageUsage::COPY_SOURCE | ImageUsage::COPY_DESTINATION)
            || [descriptor.extent().width(), descriptor.extent().height(), descriptor.extent().depth()].into_iter().any(|n| n > i32::MAX as u32) {
            return Err(GpuError::InvalidDescriptor("shaped mip generation requires a bounded sampled transfer chain"));
        }
        for layer in 0..descriptor.layers() {
            if !image.initialized[descriptor.subresource_index(0, layer)?].get() {
                return Err(GpuError::InvalidDescriptor("every base layer must be initialized before mip generation"));
            }
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let result = self.metal.generate_shaped_mips(&image.metal, descriptor);
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        let result = self.vulkan.generate_shaped_mips(&image.vulkan);
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        let result = Err(GpuError::NotImplemented(self.backend));
        for layer in 0..descriptor.layers() {
            for mip in 1..descriptor.mips() { image.initialized[descriptor.subresource_index(mip, layer)?].set(result.is_ok()); }
        }
        result
    }

    pub fn create_texture_view(&self, texture: &NativeTexture, descriptor: TextureViewDescriptor) -> Result<NativeTextureView, GpuError> {
        self.create_texture_view_swizzle(texture,descriptor,crate::image::ViewSwizzle::IDENTITY)
    }
    /// Sample-only color channel mapping on an ordinary render/texture target.
    pub fn create_texture_view_swizzle(&self,texture:&NativeTexture,descriptor:TextureViewDescriptor,swizzle:crate::image::ViewSwizzle)->Result<NativeTextureView,GpuError>{
        self.create_texture_view_format(texture,descriptor,texture.descriptor.format(),swizzle)
    }
    /// Same-byte, explicitly enabled paired linear/sRGB sampled view.
    pub fn create_texture_view_format(&self,texture:&NativeTexture,descriptor:TextureViewDescriptor,format:crate::TextureFormat,swizzle:crate::image::ViewSwizzle)->Result<NativeTextureView,GpuError>{
        self.require_backend(texture.backend)?;
        descriptor.validate(texture.descriptor)?;texture.descriptor.validate_view_format(format)?;
        if !swizzle.is_identity()&&(descriptor.aspect!=crate::api::TextureAspect::Color||texture.descriptor.samples()!=1||!texture.descriptor.usage().contains(TextureUsage::SAMPLED)){return Err(GpuError::InvalidDescriptor("swizzle requires sampled single-sample color view"));}
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            let metal = self.metal.create_view_format(&texture.metal,texture.descriptor,descriptor,format,swizzle)?;
            Ok(NativeTextureView { backend: self.backend, descriptor, swizzle, format, texture: texture.clone(), metal })
        }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        {
            let vulkan = self.vulkan.create_view_format(&texture.vulkan,texture.descriptor,descriptor,format,swizzle)?;
            Ok(NativeTextureView { backend: self.backend, descriptor, swizzle, format, texture: texture.clone(), vulkan })
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Create a reusable color-only pipeline from immutable typed graph stages.
    /// Both native backends support this bounded color-only path.
    pub fn create_graph_pipeline(&self, descriptor: GraphRenderDescriptor<'_>) -> Result<NativeRenderPipeline, GpuError> {
        self.create_graph_pipeline_mode(descriptor, crate::api::PolygonMode::Fill)
    }

    /// Ordinary triangle fill or one-pixel wireframe, feature-gated natively.
    pub fn create_graph_pipeline_mode(&self, descriptor: GraphRenderDescriptor<'_>, polygon_mode: crate::api::PolygonMode) -> Result<NativeRenderPipeline, GpuError> {
        self.create_graph_pipeline_inner(descriptor, false, polygon_mode, false)
    }

    pub fn create_depth_graph_pipeline(&self, descriptor: crate::render_plan::GraphDepthDescriptor<'_>) -> Result<NativeRenderPipeline, GpuError> {
        // The empty fragment is an internal plan-link placeholder only; native
        // depth-only pipelines omit color attachments and the fragment stage.
        let mut empty = crate::shader::Graph::new()?;
        let output = empty.constant::<crate::shader::Float4>(&[0.0; 4])?;
        let fragment = empty.fragment(output)?;
        self.create_graph_pipeline_inner(GraphRenderDescriptor { vertex: descriptor.vertex, fragment: &fragment,
            vertex_buffers: descriptor.vertex_buffers, color: crate::api::ColorTargetState { format: crate::TextureFormat::Rgba8Unorm, blend: None, write_mask: 0 },
            second_color: None, additional_colors: &[], blend_constant: [0.0; 4], alpha_to_coverage: false, depth: Some(descriptor.depth), depth_bias: descriptor.depth_bias, stencil: descriptor.stencil, samples: 1, preserve_color: false, preserve_depth: descriptor.preserve_depth,
            topology: descriptor.topology, front_face: descriptor.front_face, cull: descriptor.cull }, true, crate::api::PolygonMode::Fill, false)
    }

    /// Opaque native depth-only MSAA pipeline without a color attachment or
    /// forced color resolve. Produces stored multisample pure-depth content.
    /// Existing sample-format checks and optional native depth controls apply.
    pub fn create_depth_multisample_graph_pipeline(&self,descriptor:crate::render_plan::GraphDepthDescriptor<'_>,samples:u32,options:crate::api::DepthRasterOptions)->Result<NativeRenderPipeline,GpuError>{
        if !matches!(samples,2|4|8)||!matches!(descriptor.depth.format,crate::TextureFormat::Depth16Unorm|crate::TextureFormat::Depth32Float)||descriptor.stencil.is_some(){return Err(GpuError::InvalidDescriptor("opaque depth MSAA requires pure depth16/32 and 2/4/8 samples"));}
        let mut empty=crate::shader::Graph::new()?;let output=empty.constant::<crate::shader::Float4>(&[0.;4])?;let fragment=empty.fragment(output)?;
        let graph=GraphRenderDescriptor{vertex:descriptor.vertex,fragment:&fragment,vertex_buffers:descriptor.vertex_buffers,color:crate::api::ColorTargetState{format:crate::TextureFormat::Rgba8Unorm,blend:None,write_mask:0},second_color:None,additional_colors:&[],blend_constant:[0.;4],alpha_to_coverage:false,depth:Some(descriptor.depth),depth_bias:descriptor.depth_bias,stencil:None,samples,preserve_color:false,preserve_depth:descriptor.preserve_depth,topology:descriptor.topology,front_face:descriptor.front_face,cull:descriptor.cull};
        let mut plan=graph.validate_for_depth(true)?;plan.mark_depth_only();plan.set_depth_raster_options(options)?;
        self.finish_graph_pipeline(graph,plan)
    }

    /// Depth-only alpha-tested geometry with a typed no-color fragment graph.
    /// The opaque depth-only path stays fragment-free.
    pub fn create_depth_cutout_graph_pipeline(&self, descriptor: crate::render_plan::GraphDepthDescriptor<'_>,
        fragment: &crate::shader::FragmentShader) -> Result<NativeRenderPipeline, GpuError> {
        if fragment.color_outputs() != 0 || fragment.writes_depth() { return Err(GpuError::InvalidDescriptor("depth cutoff pipeline requires a depth_cutout fragment graph")); }
        self.create_graph_pipeline_inner(GraphRenderDescriptor { vertex: descriptor.vertex, fragment,
            vertex_buffers: descriptor.vertex_buffers, color: crate::api::ColorTargetState { format: crate::TextureFormat::Rgba8Unorm, blend: None, write_mask: 0 },
            second_color: None, additional_colors: &[], blend_constant: [0.0; 4], alpha_to_coverage: false, depth: Some(descriptor.depth), depth_bias: descriptor.depth_bias, stencil: descriptor.stencil, samples: 1, preserve_color: false, preserve_depth: descriptor.preserve_depth,
            topology: descriptor.topology, front_face: descriptor.front_face, cull: descriptor.cull }, true, crate::api::PolygonMode::Fill, false)
    }

    /// Native multisample depth-only alpha-tested graph. Keeps the ordinary
    /// fragment discard/sampling stage active without allocating a color
    /// attachment; stores pure depth samples for later depth resolve.
    pub fn create_depth_cutout_multisample_graph_pipeline(&self,descriptor:crate::render_plan::GraphDepthDescriptor<'_>,fragment:&crate::shader::FragmentShader,samples:u32,options:crate::api::GraphPipelineOptions)->Result<NativeRenderPipeline,GpuError>{
        if fragment.color_outputs()!=0||fragment.writes_depth()||!matches!(samples,2|4|8)||!matches!(descriptor.depth.format,crate::TextureFormat::Depth16Unorm|crate::TextureFormat::Depth32Float)||descriptor.stencil.is_some()
            ||options.logic_operation.is_some()||options.retain_multisample_color||options.multisample_raster.alpha_to_one{
            return Err(GpuError::InvalidDescriptor("depth MSAA cutout needs pure depth fragment without custom depth, color or stencil options"));
        }
        let graph=GraphRenderDescriptor{vertex:descriptor.vertex,fragment,vertex_buffers:descriptor.vertex_buffers,color:crate::api::ColorTargetState{format:crate::TextureFormat::Rgba8Unorm,blend:None,write_mask:0},second_color:None,additional_colors:&[],blend_constant:[0.;4],alpha_to_coverage:false,depth:Some(descriptor.depth),depth_bias:descriptor.depth_bias,stencil:None,samples,preserve_color:false,preserve_depth:descriptor.preserve_depth,topology:descriptor.topology,front_face:descriptor.front_face,cull:descriptor.cull};
        let mut plan=graph.validate_for_depth(true)?;
        plan.mark_depth_only();
        plan.set_polygon_mode(options.polygon_mode)?;
        plan.set_primitive_restart(options.primitive_restart)?;
        plan.set_depth_raster_options(options.depth_raster)?;
        plan.set_sample_mask(options.sample_mask)?;
        plan.set_multisample_raster(options.multisample_raster)?;
        self.finish_graph_pipeline(graph,plan)
    }

    /// Native depth-only pass with typed custom normalized fragment depth and
    /// optional fragment coverage. There are no color attachments or output.
    pub fn create_depth_output_graph_pipeline(&self,descriptor:crate::render_plan::GraphDepthDescriptor<'_>,fragment:&crate::shader::FragmentShader) -> Result<NativeRenderPipeline,GpuError> {
        if fragment.color_outputs()!=0 || !fragment.writes_depth() {return Err(GpuError::InvalidDescriptor("custom depth pipeline requires depth_output fragment graph"));}
        self.create_graph_pipeline_inner(GraphRenderDescriptor {vertex:descriptor.vertex,fragment,vertex_buffers:descriptor.vertex_buffers,
            color:crate::api::ColorTargetState {format:crate::TextureFormat::Rgba8Unorm,blend:None,write_mask:0},
            second_color:None,additional_colors:&[],blend_constant:[0.0;4],alpha_to_coverage:false,depth:Some(descriptor.depth),depth_bias:descriptor.depth_bias,stencil:descriptor.stencil,samples:1,preserve_color:false,preserve_depth:descriptor.preserve_depth,
            topology:descriptor.topology,front_face:descriptor.front_face,cull:descriptor.cull},true,crate::api::PolygonMode::Fill,false)
    }

    /// Fixed maximum-index primitive restart for ordinary line/triangle strips.
    pub fn create_graph_strip_restart_pipeline(&self, descriptor: GraphRenderDescriptor<'_>) -> Result<NativeRenderPipeline, GpuError> {
        self.create_graph_pipeline_inner(descriptor, false, crate::api::PolygonMode::Fill, true)
    }

    /// Compose ordinary optional raster/logic/primitive-restart/MSAA controls
    /// with one native color pipeline, retaining each backend feature gate.
    pub fn create_graph_pipeline_with_options(&self,descriptor:GraphRenderDescriptor<'_>,options:crate::api::GraphPipelineOptions)->Result<NativeRenderPipeline,GpuError>{
        let plan=Self::graph_plan_with_options(descriptor,options)?;
        self.finish_graph_pipeline(descriptor,plan)
    }
    fn graph_plan_with_options(descriptor:GraphRenderDescriptor<'_>,options:crate::api::GraphPipelineOptions)->Result<RenderPlan,GpuError>{
        let mut plan=descriptor.validate_for_depth(false)?;
        plan.set_polygon_mode(options.polygon_mode)?;
        plan.set_primitive_restart(options.primitive_restart)?;
        plan.set_depth_raster_options(options.depth_raster)?;
        if let Some(operation)=options.logic_operation{plan.set_logic_operation(operation)?;}
        plan.set_retain_multisample_color(options.retain_multisample_color)?;
        plan.set_sample_mask(options.sample_mask)?;
        plan.set_multisample_raster(options.multisample_raster)?;
        Ok(plan)
    }
    /// Preserve source multisample color after its ordinary render-pass resolve.
    /// Metal requires admitted combined store/resolve support; Vulkan already stores.
    pub fn create_graph_pipeline_retained_msaa(&self,descriptor:GraphRenderDescriptor<'_>)->Result<NativeRenderPipeline,GpuError>{
        self.create_graph_pipeline_with_options(descriptor,crate::api::GraphPipelineOptions{retain_multisample_color:true,..crate::api::GraphPipelineOptions::default()})
    }

    /// Ordinary color+depth pipeline with explicit optional native depth clamp,
    /// depth-bounds test and bias clamp. Feature support is checked by backend.
    pub fn create_graph_pipeline_depth_options(&self,descriptor:GraphRenderDescriptor<'_>,options:crate::api::DepthRasterOptions)->Result<NativeRenderPipeline,GpuError>{
        let mut plan=descriptor.validate_for_depth(false)?;
        plan.set_depth_raster_options(options)?;self.finish_graph_pipeline(descriptor,plan)
    }
    /// Vulkan core static sample mask; Metal fixed-function equivalent is not admitted.
    pub fn supports_sample_mask(&self)->bool{self.backend==Backend::Vulkan}
    /// Shader sample-id is a separate native capability from Metal's absent
    /// fixed minimum sample shading fraction.
    pub fn supports_fragment_sample_index(&self)->bool{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.multisample_raster_support().sample_shading}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.supports_fragment_sample_index()}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {false}
    }
    pub fn multisample_raster_support(&self)->crate::api::MultisampleRasterSupport{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.multisample_raster_support()}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.multisample_raster_support()}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {crate::api::MultisampleRasterSupport::default()}
    }

    pub fn depth_raster_support(&self)->crate::api::DepthRasterSupport{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.depth_raster_support()}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.depth_raster_support()}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {crate::api::DepthRasterSupport::default()}
    }

    /// Vulkan fixed-function logical framebuffer operation on admitted linear
    /// UNORM targets, not an emulated blend or unrestricted shader memory path.
    pub fn create_graph_pipeline_logic(&self,descriptor:GraphRenderDescriptor<'_>,operation:crate::api::LogicOperation)->Result<NativeRenderPipeline,GpuError>{
        let mut plan=descriptor.validate_for_depth(false)?;
        plan.set_logic_operation(operation)?;
        self.finish_graph_pipeline(descriptor,plan)
    }

    fn create_graph_pipeline_inner(&self, descriptor: GraphRenderDescriptor<'_>, depth_only: bool, polygon_mode: crate::api::PolygonMode, restart: bool) -> Result<NativeRenderPipeline, GpuError> {
        let mut plan = descriptor.validate_for_depth(depth_only)?;
        plan.set_polygon_mode(polygon_mode)?;
        plan.set_primitive_restart(restart)?;
        if depth_only { plan.mark_depth_only(); }
        self.finish_graph_pipeline(descriptor,plan)
    }
    fn finish_graph_pipeline(&self,descriptor:GraphRenderDescriptor<'_>,plan:RenderPlan)->Result<NativeRenderPipeline,GpuError>{
        let plan=Rc::new(plan);
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            if plan.bindings().iter().any(|binding|matches!(binding.shader.kind,crate::shader::BindingKind::ColorTexture2dMsArray(_)|crate::shader::BindingKind::DepthTexture2dMsArray(_))){return Err(GpuError::NotImplemented(Backend::Metal));}
            if plan.sample_mask().is_some(){return Err(GpuError::NotImplemented(Backend::Metal));}
            let metal = self.metal.create_graph_pipeline(descriptor, &plan)?;
            Ok(NativeRenderPipeline { backend: self.backend, plan, metal })
        }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        {
            let vulkan = self.vulkan.create_graph_pipeline(descriptor, &plan)?;
            Ok(NativeRenderPipeline { backend: self.backend, plan, vulkan })
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { let _ = plan; Err(GpuError::NotImplemented(self.backend)) }
    }

    fn validate_graph_bindings(&self, plan: &RenderPlan, attachments: &[(&NativeTexture,u32)], entries: &[GraphBinding<'_>]) -> Result<(), GpuError> {
        use crate::api::TextureAspect;
        use crate::shader::BindingKind;
        if entries.len() != plan.bindings().len() { return Err(GpuError::InvalidDescriptor("graph binding count mismatch")); }
        let mut seen = [false; 32];
        for entry in entries {
            let index = usize::from(entry.binding);
            let expected = plan.binding(entry.binding).ok_or(GpuError::InvalidDescriptor("unknown graph binding"))?;
            if index >= seen.len() || seen[index] { return Err(GpuError::InvalidDescriptor("duplicate graph binding")); }
            seen[index] = true;
            match (expected.shader.kind, entry.resource) {
                (BindingKind::Uniform(_) | BindingKind::UniformMat3 | BindingKind::UniformMat4 | BindingKind::UniformMat4Array(_) | BindingKind::UniformMat3Array(_) | BindingKind::UniformVec4Array(_), GraphBindingResource::Uniform(buffer)) => {
                    self.require_backend(buffer.backend)?;
                    let size = expected.shader.minimum_uniform_bytes().ok_or(GpuError::InvalidDescriptor("uniform size unavailable"))?;
                    if !buffer.descriptor.usage().contains(BufferUsage::UNIFORM) { return Err(GpuError::InvalidDescriptor("graph uniform buffer usage")); }
                    buffer.descriptor.validate_range(0, size)?;
                }
                (BindingKind::Uniform(_) | BindingKind::UniformMat3 | BindingKind::UniformMat4 | BindingKind::UniformMat4Array(_) | BindingKind::UniformMat3Array(_) | BindingKind::UniformVec4Array(_), GraphBindingResource::UniformAt { buffer, offset }) => {
                    self.require_backend(buffer.backend)?;
                    let size = expected.shader.minimum_uniform_bytes().ok_or(GpuError::InvalidDescriptor("uniform size unavailable"))?;
                    if !buffer.descriptor.usage().contains(BufferUsage::UNIFORM) || !offset.is_multiple_of(GRAPH_UNIFORM_OFFSET_ALIGNMENT) {
                        return Err(GpuError::InvalidDescriptor("graph uniform buffer usage or alignment mismatch"));
                    }
                    buffer.descriptor.validate_range(offset, size)?;
                }
                (BindingKind::ColorTexture2d | BindingKind::DepthTexture2d | BindingKind::ColorTexture2dMs(_) | BindingKind::DepthTexture2dMs(_), GraphBindingResource::Texture(view)) => {
                    self.require_backend(view.backend)?;
                    let depth=matches!(expected.shader.kind,BindingKind::DepthTexture2d|BindingKind::DepthTexture2dMs(_));
                    let samples=match expected.shader.kind{BindingKind::ColorTexture2dMs(samples)|BindingKind::DepthTexture2dMs(samples)=>u32::from(samples),_=>1};
                    let descriptor = view.texture.descriptor;
                    view.descriptor.validate(descriptor)?;
                    let required = expected.shader.fetch_minimum;
                    let base_extent = descriptor.extent().mip(view.descriptor.base_mip)?;
                    if base_extent.width() < required[0] || base_extent.height() < required[1] || view.descriptor.mip_count < required[3].max(expected.shader.minimum_query_mips) {
                        return Err(GpuError::InvalidDescriptor("sampled view too small for fixed texel fetch or mip query"));
                    }
                    if descriptor.samples()!=samples || !descriptor.usage().contains(TextureUsage::SAMPLED)
                        || descriptor.format().is_depth() != depth
                        || view.descriptor.aspect != if depth { TextureAspect::Depth } else { TextureAspect::Color } {
                        return Err(GpuError::InvalidDescriptor("graph sampled texture aspect/usage mismatch"));
                    }
                    #[cfg(any(target_os = "macos", target_os = "ios"))]
                    if matches!(descriptor.format(), crate::TextureFormat::R32Float | crate::TextureFormat::Rg32Float | crate::TextureFormat::Rgba32Float)
                        && !self.metal.supports_float32_filtering() && entries.iter().any(|entry| matches!(entry.resource, GraphBindingResource::Sampler(s) if s.descriptor.min_filter == crate::api::FilterMode::Linear || s.descriptor.mag_filter == crate::api::FilterMode::Linear || s.descriptor.mip_filter == crate::api::FilterMode::Linear)) {
                        return Err(GpuError::NotImplemented(Backend::Metal));
                    }
                    let same=attachments.iter().any(|(texture,mip)|same_native_texture(&view.texture,texture)&&view.descriptor.contains_mip(*mip));
                    if same { return Err(GpuError::InvalidDescriptor("graph sampling from the attached mip is unsupported")); }
                }
                (BindingKind::ColorTexture1d | BindingKind::ColorTexture1dArray | BindingKind::ColorTexture2d | BindingKind::ColorTexture2dMs(_) | BindingKind::ColorTexture2dMsArray(_) | BindingKind::ColorTexture3d | BindingKind::ColorTextureCube | BindingKind::ColorTexture2dArray | BindingKind::ColorTextureCubeArray | BindingKind::DepthTexture2d | BindingKind::DepthTexture2dMs(_) | BindingKind::DepthTexture2dMsArray(_) | BindingKind::DepthTexture2dArray | BindingKind::DepthTextureCube | BindingKind::DepthTextureCubeArray, GraphBindingResource::ShapedTexture(view)) => {
                    use crate::image::{ViewDimension, ImageUsage, ImageAspect};
                    self.require_backend(view.image.backend)?;
                    let dimension = match expected.shader.kind { BindingKind::ColorTexture1d => ViewDimension::D1, BindingKind::ColorTexture1dArray => ViewDimension::D1Array, BindingKind::ColorTexture3d => ViewDimension::D3,
                        BindingKind::ColorTexture2d | BindingKind::DepthTexture2d | BindingKind::ColorTexture2dMs(_) | BindingKind::DepthTexture2dMs(_) => ViewDimension::D2, BindingKind::ColorTextureCube | BindingKind::DepthTextureCube => ViewDimension::Cube, BindingKind::ColorTextureCubeArray | BindingKind::DepthTextureCubeArray => ViewDimension::CubeArray, _ => ViewDimension::D2Array };
                    let samples=match expected.shader.kind{BindingKind::ColorTexture2dMs(samples)|BindingKind::DepthTexture2dMs(samples)|BindingKind::ColorTexture2dMsArray(samples)|BindingKind::DepthTexture2dMsArray(samples)=>u32::from(samples),_=>1};
                    if view.image.descriptor.samples()!=samples||view.descriptor.dimension != dimension || matches!(dimension, ViewDimension::D1 | ViewDimension::D1Array) && view.descriptor.mip_count != 1
                        || view.descriptor.layer_count < expected.shader.minimum_layers || view.descriptor.aspect != if matches!(expected.shader.kind,BindingKind::DepthTexture2d|BindingKind::DepthTexture2dMs(_)|BindingKind::DepthTexture2dMsArray(_)|BindingKind::DepthTexture2dArray|BindingKind::DepthTextureCube|BindingKind::DepthTextureCubeArray){ImageAspect::Depth}else{ImageAspect::Color}
                        || !view.image.descriptor.usage().contains(ImageUsage::SAMPLED) {
                        return Err(GpuError::InvalidDescriptor("shaped graph view dimension/usage mismatch"));
                    }
                    view.descriptor.validate(view.image.descriptor)?;
                    if !view.swizzle.is_identity() && entries.iter().any(|entry| matches!(entry.resource, GraphBindingResource::Sampler(s) if s.descriptor.uses_border())) {
                        return Err(GpuError::InvalidDescriptor("swizzled views and border samplers are not combined in the portable graph path"));
                    }
                    let required = expected.shader.fetch_minimum;
                    if view.image.descriptor.format().compressed() && required[3] != 0 {
                        return Err(GpuError::InvalidDescriptor("compressed texture graph requires sampled access, not unfiltered fetch"));
                    }
                    let extent = view.image.descriptor.extent().mip(view.descriptor.base_mip)?;
                    if extent.width() < required[0] || extent.height() < required[1] || extent.depth() < required[2] || view.descriptor.mip_count < required[3].max(expected.shader.minimum_query_mips) {
                        return Err(GpuError::InvalidDescriptor("shaped view too small for fixed texel fetch or mip query"));
                    }
                    for layer in view.descriptor.base_layer..view.descriptor.base_layer + view.descriptor.layer_count {
                        for mip in view.descriptor.base_mip..view.descriptor.base_mip + view.descriptor.mip_count {
                            if !view.image.initialized[view.image.descriptor.subresource_index(mip, layer)?].get() {
                                return Err(GpuError::InvalidDescriptor("sampling uninitialized shaped subresource"));
                            }
                        }
                    }
                    #[cfg(any(target_os = "macos", target_os = "ios"))]
                    if matches!(view.format, crate::image::ImageFormat::R32Float | crate::image::ImageFormat::Rg32Float | crate::image::ImageFormat::Rgba32Float)
                        && !self.metal.supports_float32_filtering() && entries.iter().any(|entry| matches!(entry.resource, GraphBindingResource::Sampler(s) if
                            s.descriptor.min_filter == crate::api::FilterMode::Linear || s.descriptor.mag_filter == crate::api::FilterMode::Linear
                            || s.descriptor.mip_filter == crate::api::FilterMode::Linear)) {
                        return Err(GpuError::NotImplemented(Backend::Metal));
                    }
                }
                (BindingKind::Sampler | BindingKind::ComparisonSampler, GraphBindingResource::Sampler(sampler)) => {
                    self.require_backend(sampler.backend)?;
                    if sampler.descriptor.compare.is_some() != (expected.shader.kind == BindingKind::ComparisonSampler) {
                        return Err(GpuError::InvalidDescriptor("graph sampler comparison mismatch"));
                    }
                }
                _ => return Err(GpuError::InvalidDescriptor("graph binding resource type mismatch")),
            }
        }
        Ok(())
    }

    fn validate_draw(&self, pipeline: &NativeRenderPipeline, target: &NativeTexture, mip: u32,
        request: DrawRequest<'_>, additional: &[DrawSpan<'_>], clear: [f32; 4]) -> Result<(crate::Extent2d, u32), GpuError> {
        self.require_backend(pipeline.backend)?;
        self.require_backend(target.backend)?;
        let extent = if pipeline.plan.is_depth_only() {
            let extent = target.descriptor.extent().mip(mip)?;
            pipeline.plan.validate_depth(target.descriptor, mip, clear[0], extent)?;
            if extent.width() > 4096 || extent.height() > 4096 { return Err(GpuError::InvalidDescriptor("depth target exceeds portable viewport")); }
            extent
        } else { pipeline.plan.validate_target(target.descriptor, mip, clear)? };
        match (pipeline.plan.depth(), request.depth) {
            (Some(_), Some(depth)) => {
                self.require_backend(depth.texture.backend)?;
                pipeline.plan.validate_depth(depth.texture.descriptor, depth.mip, depth.clear, extent)?;
            }
            (None, None) => {}
            _ => return Err(GpuError::InvalidDescriptor("pipeline and draw depth attachment mismatch")),
        }
        if pipeline.plan.second_color().is_some() != request.second_color.is_some()
            || pipeline.plan.additional_colors().len() != request.additional_colors.len() {
            return Err(GpuError::InvalidDescriptor("pipeline and draw color attachment count mismatch"));
        }
        let mut attachments=vec![(target,mip)];
        if !pipeline.plan.is_depth_only() {
            if let Some(depth) = request.depth { attachments.push((depth.texture,depth.mip)); }
        }
        for (slot, color) in request.second_color.iter().chain(request.additional_colors).enumerate() {
            let slot = slot + 1;
            self.require_backend(color.texture.backend)?;
            pipeline.plan.validate_color_at(slot, color.texture.descriptor, color.mip, color.clear, extent)?;
            attachments.push((color.texture,color.mip));
            match color.resolve {
                Some((texture, mip)) => {
                    self.require_backend(texture.backend)?;
                    pipeline.plan.validate_resolve_at(slot, texture.descriptor, mip, extent)?;
                    attachments.push((texture,mip));
                }
                None if pipeline.plan.samples() != 1 => return Err(GpuError::InvalidDescriptor("multisample color needs resolve destination")),
                None => {}
            }
        }
        match request.resolve {
            Some((texture, mip)) => {
                self.require_backend(texture.backend)?;
                pipeline.plan.validate_resolve(texture.descriptor, mip, extent)?;
                attachments.push((texture,mip));
            }
            None if !pipeline.plan.is_depth_only()&&pipeline.plan.samples() != 1 => return Err(GpuError::InvalidDescriptor("multisample color draw needs resolve destination")),
            None => {}
        }
        for (index,(texture,_)) in attachments.iter().enumerate(){
            if attachments[..index].iter().any(|(other,_)|same_native_texture(texture,other)) {
                return Err(GpuError::InvalidDescriptor("render and resolve attachments must be distinct native textures"));
            }
        }
        self.validate_graph_bindings(&pipeline.plan, &attachments, request.bindings)?;
        for entries in additional.iter().filter_map(|span| span.bindings) {
            self.validate_graph_bindings(&pipeline.plan, &attachments, entries)?;
        }
        let maximum_vertex = self.validate_geometry(pipeline, request)?;
        Ok((extent, maximum_vertex))
    }

    fn geometry_maximum_vertex(&self, pipeline: &NativeRenderPipeline, request: DrawRequest<'_>) -> Result<u32, GpuError> {
        request.range.validate()?;
        request.instances.validate()?;
        if request.vertex_buffers.len() != pipeline.plan.vertex_buffer_count() {
            return Err(GpuError::InvalidDescriptor("draw vertex buffer count does not match pipeline"));
        }
        let maximum_vertex = if let Some(index) = request.index {
            self.require_backend(index.buffer.backend)?;
            if pipeline.plan.primitive_restart() && request.base_vertex != 0 {
                return Err(GpuError::InvalidDescriptor("portable strip restart requires zero base vertex"));
            }
            let (mut start, mut length) = crate::render_plan::index_byte_range(index.buffer.descriptor, index.offset, index.format, request.range)?;
            if let Some(data) = &index.buffer.immutable_indices {
                // Native ownership is checked even when the immutable CPU proof
                // means no native buffer readback is needed here.
                #[cfg(any(target_os = "macos", target_os = "ios"))]
                self.metal.validate_index_buffer_owner(&index.buffer.metal)?;
                #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
                self.vulkan.validate_index_buffer_owner(&index.buffer.vulkan)?;
                data.maximum_vertex(start, length, index.format, request.base_vertex, pipeline.plan.primitive_restart(), self.backend == Backend::Metal)?
            } else {
            // The initial non-robust native devices inspect actual index bytes
            // before submission; caller claims about maximum indices are not trusted.
            // Bounded scratch avoids a full index-buffer clone.
            let mut scratch = [0u8; 4096];
            let mut maximum = 0u32;
            while length != 0 {
                let take = length.min(scratch.len() as u64) as usize;
                self.read_buffer(index.buffer, start, &mut scratch[..take])?;
                maximum = maximum.max(crate::render_plan::scan_index_chunk_mode(&scratch[..take], index.format, request.base_vertex,
                    pipeline.plan.primitive_restart(), self.backend == Backend::Metal)?);
                start += take as u64;
                length -= take as u64;
            }
            maximum
            }
        } else {
            if request.base_vertex != 0 { return Err(GpuError::InvalidDescriptor("base vertex only valid for indexed draw")); }
            request.range.first.checked_add(request.range.count - 1).ok_or(GpuError::SizeOverflow)?
        };
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        if request.index.is_some_and(|index| index.format == IndexFormat::Uint32) && !self.vulkan.supports_full_u32_indices() {
            // The scan proves the maximum accessed vertex after baseVertex.
            // Recover the raw maximum for Vulkan's feature-dependent index
            // limit. All-restart strips have zero base and zero conservative
            // vertex, and do not require any actual maximum index.
            let raw_max = i64::from(maximum_vertex) - i64::from(request.base_vertex);
            // Khronos guarantees at least 2^24-1 without fullDrawIndexUint32.
            if raw_max > 0x00ff_ffff {
                return Err(GpuError::InvalidDescriptor("u32 index exceeds conservative Vulkan limit without fullDrawIndexUint32"));
            }
        }
        Ok(maximum_vertex)
    }

    fn validate_vertex_buffers(&self, pipeline: &NativeRenderPipeline, request: DrawRequest<'_>, maximum_vertex: u32) -> Result<(), GpuError> {
        for (slot, binding) in request.vertex_buffers.iter().enumerate() {
            self.require_backend(binding.buffer.backend)?;
            pipeline.plan.validate_vertex_range(slot, binding.buffer.descriptor, binding.offset, maximum_vertex, request.instances)?;
        }
        Ok(())
    }

    fn validate_geometry(&self, pipeline: &NativeRenderPipeline, request: DrawRequest<'_>) -> Result<u32, GpuError> {
        let maximum_vertex = self.geometry_maximum_vertex(pipeline, request)?;
        self.validate_vertex_buffers(pipeline, request, maximum_vertex)?;
        Ok(maximum_vertex)
    }

    /// Clear and draw a typed graph pipeline into one persistent color mip,
    /// then wait for completion. Indexed draws require a readable index buffer
    /// so the adapter can prove all accessed vertices are in range.
    fn shaped_attachment_proxy(&self,image:&NativeImage,mip:u32,layer:u32,depth:bool)->Result<(NativeTexture,usize),GpuError>{
        use crate::image::{ImageShape,ImageUsage};self.require_backend(image.backend)?;let d=image.descriptor;
        let format=if depth{d.format().depth_attachment_texture_format()}else{d.format().color_texture_format()}.ok_or(GpuError::InvalidDescriptor("invalid shaped attachment format"))?;
        let usage=if depth{ImageUsage::DEPTH_STENCIL_ATTACHMENT}else{ImageUsage::COLOR_ATTACHMENT};
        if !matches!(d.shape(),ImageShape::D2{..}|ImageShape::Cube{..})||!d.usage().contains(usage){return Err(GpuError::InvalidDescriptor("shaped render target needs exact attachment usage"));}
        let index=d.subresource_index(mip,layer)?;let extent=d.extent().mip(mip)?;let descriptor=TextureDescriptor::new(crate::Extent2d::new(extent.width(),extent.height())?,format,1,d.samples(),TextureUsage::RENDER_ATTACHMENT)?;
        #[cfg(any(target_os="macos",target_os="ios"))]
        {Ok((NativeTexture{backend:self.backend,descriptor,metal:self.metal.shaped_subresource_proxy(&image.metal,mip,layer,descriptor,image.initialized[index].get())?},index))}
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {Ok((NativeTexture{backend:self.backend,descriptor,vulkan:self.vulkan.shaped_subresource_proxy(&image.vulkan,mip,layer,descriptor)?},index))}
        #[cfg(not(any(target_os="macos",target_os="ios",target_os="android",target_os="linux",target_os="windows")))]
        {let _=(index,descriptor);Err(GpuError::NotImplemented(self.backend))}
    }
    fn reject_shaped_feedback(image:&NativeImage,mip:u32,layer:u32,request:DrawRequest<'_>,additional:&[DrawSpan<'_>])->Result<(),GpuError>{
        if request.bindings.iter().chain(additional.iter().filter_map(|span|span.bindings).flatten()).any(|binding|matches!(binding.resource,GraphBindingResource::ShapedTexture(view) if Rc::ptr_eq(&view.image.initialized,&image.initialized)&&view.descriptor.contains_subresource(mip,layer))){return Err(GpuError::InvalidDescriptor("shaped render cannot sample its attached subresource"));}Ok(())
    }
    /// Direct geometry rendering to one color array/cube layer, with no
    /// intermediate copy. Optional ordinary 2D depth attachment, no MRT/MSAA.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_graph_image_layer(&self,pipeline:&NativeRenderPipeline,image:&NativeImage,mip:u32,layer:u32,request:DrawRequest<'_>,additional:&[DrawSpan<'_>],clear:[f32;4])->Result<(),GpuError>{
        if request.second_color.is_some()||!request.additional_colors.is_empty()||request.resolve.is_some()||pipeline.plan.samples()!=1||pipeline.plan.is_depth_only(){return Err(GpuError::InvalidDescriptor("direct shaped color draw requires single color single-sample pipeline"));}
        Self::reject_shaped_feedback(image,mip,layer,request,additional)?;let (target,index)=self.shaped_attachment_proxy(image,mip,layer,false)?;
        let result=self.draw_graph_batch(pipeline,&target,0,request,additional,clear);image.initialized[index].set(result.is_ok());result
    }
    /// Direct depth-only geometry to an array layer or cube face.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_depth_graph_image_layer(&self,pipeline:&NativeRenderPipeline,image:&NativeImage,mip:u32,layer:u32,request:DrawRequest<'_>,additional:&[DrawSpan<'_>],clear:f32)->Result<(),GpuError>{
        Self::reject_shaped_feedback(image,mip,layer,request,additional)?;let (target,index)=self.shaped_attachment_proxy(image,mip,layer,true)?;
        let result=self.draw_depth_graph(pipeline,DepthTarget{texture:&target,mip:0,clear,stencil_clear:0},request,additional);image.initialized[index].set(result.is_ok());result
    }

    /// Direct selected attachment-only depth/stencil layer, including explicit
    /// stencil clear. Combined formats are never exposed as sampled/transfer views.
    pub fn draw_depth_stencil_image_layer(&self,pipeline:&NativeRenderPipeline,target:ShapedDepthStencilTarget<'_>,request:DrawRequest<'_>,additional:&[DrawSpan<'_>])->Result<(),GpuError>{
        Self::reject_shaped_feedback(target.image,target.mip,target.layer,request,additional)?;
        let (texture,index)=self.shaped_attachment_proxy(target.image,target.mip,target.layer,true)?;
        let result=self.draw_depth_graph(pipeline,DepthTarget{texture:&texture,mip:0,clear:target.clear,stencil_clear:target.stencil_clear},request,additional);target.image.initialized[index].set(result.is_ok());result
    }

    /// Shared native depth/stencil attachment-only pass with explicit stencil
    /// clear and up to 64 compatible pipelines, no intermediate target.
    pub fn draw_depth_stencil_image_layer_sequence(&self,target:ShapedDepthStencilTarget<'_>,draws:&[PipelineDraw<'_>])->Result<(),GpuError>{
        if draws.is_empty()||draws.len()>64{return Err(GpuError::InvalidDescriptor("depth/stencil layer sequence requires 1..64 draws"));}
        for draw in draws{Self::reject_shaped_feedback(target.image,target.mip,target.layer,draw.request,&[])?;}
        let (texture,index)=self.shaped_attachment_proxy(target.image,target.mip,target.layer,true)?;
        let result=self.draw_depth_graph_sequence(DepthTarget{texture:&texture,mip:0,clear:target.clear,stencil_clear:target.stencil_clear},draws);target.image.initialized[index].set(result.is_ok());result
    }
    /// Shared selected native depth/stencil attachment for sealed indirect material groups.
    pub fn draw_depth_stencil_image_layer_indirect_sequence(&self,target:ShapedDepthStencilTarget<'_>,draws:&[PipelineIndirectDraw<'_>])->Result<(),GpuError>{
        if draws.is_empty()||draws.len()>64{return Err(GpuError::InvalidDescriptor("depth/stencil indirect sequence requires 1..64 groups"));}
        for draw in draws{Self::reject_shaped_feedback(target.image,target.mip,target.layer,draw.request,&[])?;}
        let (texture,index)=self.shaped_attachment_proxy(target.image,target.mip,target.layer,true)?;
        let result=self.draw_depth_graph_indirect_sequence(DepthTarget{texture:&texture,mip:0,clear:target.clear,stencil_clear:target.stencil_clear},draws);target.image.initialized[index].set(result.is_ok());result
    }

    /// Direct selected owned native depth/stencil clear batch; update actual
    /// native array layer initialization only after successful completion.
    pub fn clear_depth_stencil_image_layers(&self,targets:&[ShapedDepthStencilTarget<'_>])->Result<(),GpuError>{
        if targets.is_empty()||targets.len()>64{return Err(GpuError::InvalidDescriptor("depth/stencil layer clear requires 1..64 targets"));}
        let mut accepted:Vec<(&NativeImage,usize)>=Vec::with_capacity(targets.len());let mut proxies=Vec::with_capacity(targets.len());
        for target in targets{
            let (proxy,index)=self.shaped_attachment_proxy(target.image,target.mip,target.layer,true)?;
            if accepted.iter().any(|(prior,slot)|Rc::ptr_eq(&prior.initialized,&target.image.initialized)&&*slot==index){return Err(GpuError::InvalidDescriptor("repeated depth/stencil layer clear"));}
            accepted.push((target.image,index));proxies.push(proxy);
        }
        let clears:Vec<_>=targets.iter().zip(&proxies).map(|(target,texture)|DepthTarget{texture,mip:0,clear:target.clear,stencil_clear:target.stencil_clear}).collect();
        let result=self.clear_depth_textures(&clears);
        for (image,index) in accepted{image.initialized[index].set(result.is_ok());}result
    }

    /// Direct native 1..4 shaped color attachments and optional shaped depth layer.
    /// Each is one selected owned mip/layer/face, no resolves or intermediate copy.
    /// The request may supply ordinary depth only when no shaped depth is selected.
    pub fn draw_graph_shaped_targets(&self,pipeline:&NativeRenderPipeline,colors:&[ShapedColorTarget<'_>],depth:Option<ShapedDepthTarget<'_>>,request:DrawRequest<'_>,additional:&[DrawSpan<'_>])->Result<(),GpuError>{
        if colors.is_empty()||colors.len()>4{return Err(GpuError::InvalidDescriptor("shaped draw requires 1..4 explicit colors"));}
        let mixed:Vec<_>=colors.iter().copied().map(MixedColorTarget::Shaped).collect();
        self.draw_graph_mixed_targets(pipeline,&mixed,depth.map(MixedDepthTarget::Shaped),request,additional)
    }

    /// Direct single-sample MRT with arbitrary combinations of regular 2D mips
    /// and shaped array/cube layers. Every attachment is a real native view.
    /// A regular or shaped depth layer is optional; no implicit copies or resolves.
    pub fn draw_graph_mixed_targets(&self,pipeline:&NativeRenderPipeline,colors:&[MixedColorTarget<'_>],depth:Option<MixedDepthTarget<'_>>,request:DrawRequest<'_>,additional:&[DrawSpan<'_>])->Result<(),GpuError>{
        self.draw_graph_mixed_targets_impl(colors,depth,&[PipelineDraw{pipeline,request}],additional,None)
    }
    /// Up to 64 compatible graphics pipelines sharing mixed regular/shaped
    /// single-sample native MRT attachments in one render pass.
    pub fn draw_graph_mixed_target_sequence(&self,colors:&[MixedColorTarget<'_>],depth:Option<MixedDepthTarget<'_>>,draws:&[PipelineDraw<'_>])->Result<(),GpuError>{
        self.draw_graph_mixed_targets_impl(colors,depth,draws,&[],None)
    }
    /// Native sealed indirect material groups drawing to mixed 2D/shaped targets
    /// in one single-sample pass. Argument packet and geometry validation unchanged.
    pub fn draw_graph_mixed_target_indirect_sequence(&self,colors:&[MixedColorTarget<'_>],depth:Option<MixedDepthTarget<'_>>,draws:&[PipelineIndirectDraw<'_>])->Result<(),GpuError>{
        if draws.is_empty()||draws.len()>64{return Err(GpuError::InvalidDescriptor("mixed indirect draw requires 1..64 groups"));}
        let direct:Vec<_>=draws.iter().map(|draw|PipelineDraw{pipeline:draw.pipeline,request:draw.request}).collect();
        let arguments:Vec<_>=draws.iter().map(|draw|draw.arguments).collect();
        self.draw_graph_mixed_targets_impl(colors,depth,&direct,&[],Some(&arguments))
    }
    fn draw_graph_mixed_targets_impl(&self,colors:&[MixedColorTarget<'_>],depth:Option<MixedDepthTarget<'_>>,draws:&[PipelineDraw<'_>],additional:&[DrawSpan<'_>],indirect:Option<&[&NativeIndirectDraws]>)->Result<(),GpuError>{
        if colors.is_empty()||colors.len()>4||draws.is_empty()||draws.len()>64||draws.iter().any(|draw|draw.pipeline.plan.samples()!=1||draw.pipeline.plan.is_depth_only()||draw.request.resolve.is_some()||draw.request.second_color.is_some()||!draw.request.additional_colors.is_empty()||depth.is_some()&&draw.request.depth.is_some())||draws.len()>1&&!additional.is_empty(){return Err(GpuError::InvalidDescriptor("mixed draw requires 1..4 explicit single-sample color targets and 1..64 compatible draws"));}
        let mut accepted:Vec<(&NativeImage,usize)>=Vec::with_capacity(colors.len()+usize::from(depth.is_some()));
        let mut proxies=Vec::with_capacity(colors.len());
        for color in colors{
            match color {
                MixedColorTarget::Texture(color)=>{
                    if color.resolve.is_some(){return Err(GpuError::InvalidDescriptor("mixed draw does not support resolves"));}
                    proxies.push(None);
                }
                MixedColorTarget::Shaped(color)=>{
                    for draw in draws{Self::reject_shaped_feedback(color.image,color.mip,color.layer,draw.request,additional)?;}
                    let (proxy,index)=self.shaped_attachment_proxy(color.image,color.mip,color.layer,false)?;
                    if accepted.iter().any(|(image,prior)|Rc::ptr_eq(&image.initialized,&color.image.initialized)&&index==*prior){return Err(GpuError::InvalidDescriptor("shaped attachments repeat a subresource"));}
                    accepted.push((color.image,index));proxies.push(Some(proxy));
                }
            }
        }
        let selected_depth=match depth{Some(MixedDepthTarget::Shaped(depth))=>Some((depth.image,depth.mip,depth.layer)),Some(MixedDepthTarget::ShapedStencil(depth))=>Some((depth.image,depth.mip,depth.layer)),_=>None};
        let depth_proxy=if let Some((image,mip,layer))=selected_depth{
            for draw in draws{Self::reject_shaped_feedback(image,mip,layer,draw.request,additional)?;}
            let (proxy,index)=self.shaped_attachment_proxy(image,mip,layer,true)?;
            if accepted.iter().any(|(prior,slot)|Rc::ptr_eq(&prior.initialized,&image.initialized)&&index==*slot){return Err(GpuError::InvalidDescriptor("shaped attachments repeat a subresource"));}
            accepted.push((image,index));Some(proxy)
        }else{None};
        let targets:Result<Vec<_>,GpuError>=colors.iter().zip(&proxies).map(|(color,proxy)|{
            match color{
                MixedColorTarget::Texture(color)=>Ok(*color),
                MixedColorTarget::Shaped(color)=>Ok(ColorTarget{texture:proxy.as_ref().ok_or(GpuError::InvalidDescriptor("missing shaped color proxy"))?,mip:0,clear:color.clear,resolve:None}),
            }
        }).collect();
        let targets=targets?;let first=targets[0];
        let depth_target=match depth {
            Some(MixedDepthTarget::Texture(depth))=>Some(depth),
            Some(MixedDepthTarget::Shaped(depth))=>Some(DepthTarget{texture:depth_proxy.as_ref().ok_or(GpuError::InvalidDescriptor("missing shaped depth proxy"))?,mip:0,clear:depth.clear,stencil_clear:0}),
            Some(MixedDepthTarget::ShapedStencil(depth))=>Some(DepthTarget{texture:depth_proxy.as_ref().ok_or(GpuError::InvalidDescriptor("missing shaped depth/stencil proxy"))?,mip:0,clear:depth.clear,stencil_clear:depth.stencil_clear}),
            None=>None,
        };
        let prepared:Vec<_>=draws.iter().map(|draw|PipelineDraw{pipeline:draw.pipeline,request:DrawRequest{depth:depth_target.or(draw.request.depth),second_color:targets.get(1).copied(),additional_colors:targets.get(2..).unwrap_or(&[]),..draw.request}}).collect();
        let result=if let Some(arguments)=indirect{
            if arguments.len()!=prepared.len()||!additional.is_empty(){return Err(GpuError::InvalidDescriptor("mixed indirect group count mismatch"));}
            let groups:Vec<_>=prepared.iter().zip(arguments).map(|(draw,&arguments)|PipelineIndirectDraw{pipeline:draw.pipeline,request:draw.request,arguments}).collect();
            self.draw_graph_indirect_sequence(first.texture,first.mip,&groups,first.clear)
        }else if prepared.len()==1{self.draw_graph_batch(prepared[0].pipeline,first.texture,first.mip,prepared[0].request,additional,first.clear)}else{self.draw_graph_sequence(first.texture,first.mip,&prepared,first.clear)};
        for (image,index) in accepted{image.initialized[index].set(result.is_ok());}result
    }

    /// Render 1–4 ordinary multisample color attachments and resolve directly
    /// into regular single-sample textures or selected native array/cube faces.
    /// No shaped multisample storage or implicit transfer/copy is used.
    pub fn draw_graph_multisample_targets(&self,pipeline:&NativeRenderPipeline,colors:&[MsaaColorTarget<'_>],request:DrawRequest<'_>,additional:&[DrawSpan<'_>])->Result<(),GpuError>{
        self.draw_graph_multisample_targets_inner(colors,&[PipelineDraw{pipeline,request}],additional,None)
    }

    /// Shared ordinary multimat MSAA pass with native selected shaped resolves.
    pub fn draw_graph_multisample_target_sequence(&self,colors:&[MsaaColorTarget<'_>],draws:&[PipelineDraw<'_>])->Result<(),GpuError>{
        self.draw_graph_multisample_targets_inner(colors,draws,&[],None)
    }
    /// Sealed ordinary native indirect material groups with shared MSAA targets.
    pub fn draw_graph_multisample_target_indirect_sequence(&self,colors:&[MsaaColorTarget<'_>],draws:&[PipelineIndirectDraw<'_>])->Result<(),GpuError>{
        if draws.is_empty()||draws.len()>64{return Err(GpuError::InvalidDescriptor("multisample indirect draw count limit"));}
        let direct:Vec<_>=draws.iter().map(|draw|PipelineDraw{pipeline:draw.pipeline,request:draw.request}).collect();
        let args:Vec<_>=draws.iter().map(|draw|draw.arguments).collect();
        self.draw_graph_multisample_targets_inner(colors,&direct,&[],Some(&args))
    }
    fn draw_graph_multisample_targets_inner(&self,colors:&[MsaaColorTarget<'_>],draws:&[PipelineDraw<'_>],additional:&[DrawSpan<'_>],indirect:Option<&[&NativeIndirectDraws]>)->Result<(),GpuError>{
        if colors.is_empty()||colors.len()>4||draws.is_empty()||draws.len()>64||draws.iter().any(|draw|draw.pipeline.plan.samples()<=1||draw.pipeline.plan.is_depth_only()||draw.request.resolve.is_some()||draw.request.second_color.is_some()||!draw.request.additional_colors.is_empty())||draws.len()>1&&!additional.is_empty(){return Err(GpuError::InvalidDescriptor("multisample draw requires 1..4 explicit color/resolve pairs and 1..64 compatible pipelines"));}
        let mut accepted:Vec<(&NativeImage,usize)>=Vec::with_capacity(colors.len());let mut proxies=Vec::with_capacity(colors.len());
        for color in colors{
            let proxy=match color.resolve{
                ColorResolveTarget::Texture(_,_)=>None,
                ColorResolveTarget::Shaped(image,mip,layer)=>{
                    for draw in draws{Self::reject_shaped_feedback(image,mip,layer,draw.request,additional)?;}
                    let (texture,index)=self.shaped_attachment_proxy(image,mip,layer,false)?;
                    if accepted.iter().any(|(prior,slot)|Rc::ptr_eq(&prior.initialized,&image.initialized)&&*slot==index){return Err(GpuError::InvalidDescriptor("shaped resolve targets repeat a subresource"));}
                    accepted.push((image,index));Some(texture)
                }
            };
            proxies.push(proxy);
        }
        let targets:Result<Vec<_>,GpuError>=colors.iter().zip(&proxies).map(|(color,proxy)|{
            let resolve=match color.resolve{ColorResolveTarget::Texture(texture,mip)=>(texture,mip),ColorResolveTarget::Shaped(..)=>(proxy.as_ref().ok_or(GpuError::InvalidDescriptor("missing shaped resolve proxy"))?,0)};
            Ok(ColorTarget{texture:color.texture,mip:color.mip,clear:color.clear,resolve:Some(resolve)})
        }).collect();
        let targets=targets?;let first=targets[0];
        let prepared:Vec<_>=draws.iter().map(|draw|PipelineDraw{pipeline:draw.pipeline,request:DrawRequest{resolve:first.resolve,second_color:targets.get(1).copied(),additional_colors:targets.get(2..).unwrap_or(&[]),..draw.request}}).collect();
        let result=if let Some(arguments)=indirect{
            if arguments.len()!=prepared.len()||!additional.is_empty(){return Err(GpuError::InvalidDescriptor("MSAA indirect group count mismatch"));}
            let groups:Vec<_>=prepared.iter().zip(arguments).map(|(draw,&arguments)|PipelineIndirectDraw{pipeline:draw.pipeline,request:draw.request,arguments}).collect();
            self.draw_graph_indirect_sequence(first.texture,first.mip,&groups,first.clear)
        }else if prepared.len()==1{self.draw_graph_batch(prepared[0].pipeline,first.texture,first.mip,prepared[0].request,additional,first.clear)}else{self.draw_graph_sequence(first.texture,first.mip,&prepared,first.clear)};
        for (image,index) in accepted{image.initialized[index].set(result.is_ok());}result
    }

    fn prepare_layered_attachment<'a>(&self,accepted:&mut Vec<(&'a NativeImage,usize)>,target:(&'a NativeImage,u32,u32,bool),draws:&[PipelineDraw<'_>],additional:&[DrawSpan<'_>])->Result<NativeTexture,GpuError>{
        let (image,mip,layer,depth)=target;
        for draw in draws{Self::reject_shaped_feedback(image,mip,layer,draw.request,additional)?;}
        let (proxy,index)=self.shaped_attachment_proxy(image,mip,layer,depth)?;
        if accepted.iter().any(|(prior,slot)|Rc::ptr_eq(&prior.initialized,&image.initialized)&&*slot==index){return Err(GpuError::InvalidDescriptor("layered MSAA repeats a shaped subresource"));}
        accepted.push((image,index));Ok(proxy)
    }

    /// Native Vulkan direct drawing into selected one-mip multisample array
    /// layers with ordinary or selected single-sample resolves. The optional
    /// selected attachment-only MSAA depth layer is also native, not a copy.
    /// Metal shaped multisample allocation remains explicitly unsupported.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_graph_layered_multisample_targets(&self,pipeline:&NativeRenderPipeline,colors:&[LayeredMsaaColorTarget<'_>],depth:Option<ShapedDepthTarget<'_>>,request:DrawRequest<'_>,additional:&[DrawSpan<'_>])->Result<(),GpuError>{
        self.draw_graph_layered_multisample_inner(colors,depth,&[PipelineDraw{pipeline,request}],additional,None)
    }
    /// Native selected-layer Vulkan MSAA MRT/resolve pairs shared by up to 64 pipelines.
    pub fn draw_graph_layered_multisample_sequence(&self,colors:&[LayeredMsaaColorTarget<'_>],depth:Option<ShapedDepthTarget<'_>>,draws:&[PipelineDraw<'_>])->Result<(),GpuError>{
        self.draw_graph_layered_multisample_inner(colors,depth,draws,&[],None)
    }
    /// Sealed ordinary indirect material groups share selected layered MSAA attachments.
    pub fn draw_graph_layered_multisample_indirect_sequence(&self,colors:&[LayeredMsaaColorTarget<'_>],depth:Option<ShapedDepthTarget<'_>>,draws:&[PipelineIndirectDraw<'_>])->Result<(),GpuError>{
        if draws.is_empty()||draws.len()>64{return Err(GpuError::InvalidDescriptor("layered indirect group count limit"));}
        let direct:Vec<_>=draws.iter().map(|draw|PipelineDraw{pipeline:draw.pipeline,request:draw.request}).collect();
        let args:Vec<_>=draws.iter().map(|draw|draw.arguments).collect();
        self.draw_graph_layered_multisample_inner(colors,depth,&direct,&[],Some(&args))
    }
    fn draw_graph_layered_multisample_inner(&self,colors:&[LayeredMsaaColorTarget<'_>],depth:Option<ShapedDepthTarget<'_>>,draws:&[PipelineDraw<'_>],additional:&[DrawSpan<'_>],indirect:Option<&[&NativeIndirectDraws]>)->Result<(),GpuError>{
        if colors.is_empty()||colors.len()>4||draws.is_empty()||draws.len()>64||draws.iter().any(|draw|draw.pipeline.plan.samples()<=1||draw.pipeline.plan.is_depth_only()||draw.request.resolve.is_some()||draw.request.second_color.is_some()||!draw.request.additional_colors.is_empty()||depth.is_some()&&draw.request.depth.is_some())||draws.len()>1&&!additional.is_empty(){return Err(GpuError::InvalidDescriptor("layered MSAA requires 1..4 explicit color/resolve pairs and 1..64 compatible draws"));}
        let mut accepted:Vec<(&NativeImage,usize)>=Vec::with_capacity(colors.len()*2+usize::from(depth.is_some()));
        let mut sources=Vec::with_capacity(colors.len());let mut resolves=Vec::with_capacity(colors.len());
        for color in colors{
            sources.push(match color.source{LayeredMsaaSource::Texture(..)=>None,LayeredMsaaSource::Shaped(image,layer)=>Some(self.prepare_layered_attachment(&mut accepted,(image,0,layer,false),draws,additional)?)});
            resolves.push(match color.resolve{ColorResolveTarget::Texture(..)=>None,ColorResolveTarget::Shaped(image,mip,layer)=>Some(self.prepare_layered_attachment(&mut accepted,(image,mip,layer,false),draws,additional)?)});
        }
        let depth_proxy=depth.map(|depth|self.prepare_layered_attachment(&mut accepted,(depth.image,depth.mip,depth.layer,true),draws,additional)).transpose()?;
        let targets:Result<Vec<_>,GpuError>=colors.iter().zip(&sources).zip(&resolves).map(|((color,source),resolve)|{
            let (texture,mip)=match color.source{LayeredMsaaSource::Texture(texture,mip)=>(texture,mip),LayeredMsaaSource::Shaped(..)=>(source.as_ref().ok_or(GpuError::InvalidDescriptor("missing shaped MSAA source"))?,0)};
            let resolve=match color.resolve{ColorResolveTarget::Texture(texture,mip)=>(texture,mip),ColorResolveTarget::Shaped(..)=>(resolve.as_ref().ok_or(GpuError::InvalidDescriptor("missing shaped MSAA resolve"))?,0)};
            Ok(ColorTarget{texture,mip,clear:color.clear,resolve:Some(resolve)})
        }).collect();
        let targets=targets?;let first=targets[0];
        let depth_target=depth.zip(depth_proxy.as_ref()).map(|(depth,texture)|DepthTarget{texture,mip:0,clear:depth.clear,stencil_clear:0});
        let prepared:Vec<_>=draws.iter().map(|draw|PipelineDraw{pipeline:draw.pipeline,request:DrawRequest{depth:depth_target.or(draw.request.depth),resolve:first.resolve,second_color:targets.get(1).copied(),additional_colors:targets.get(2..).unwrap_or(&[]),..draw.request}}).collect();
        let result=if let Some(arguments)=indirect{
            if arguments.len()!=prepared.len()||!additional.is_empty(){return Err(GpuError::InvalidDescriptor("layered MSAA indirect group count mismatch"));}
            let groups:Vec<_>=prepared.iter().zip(arguments).map(|(draw,&arguments)|PipelineIndirectDraw{pipeline:draw.pipeline,request:draw.request,arguments}).collect();
            self.draw_graph_indirect_sequence(first.texture,first.mip,&groups,first.clear)
        }else if prepared.len()==1{self.draw_graph_batch(prepared[0].pipeline,first.texture,first.mip,prepared[0].request,additional,first.clear)}else{self.draw_graph_sequence(first.texture,first.mip,&prepared,first.clear)};
        for (image,index) in accepted{image.initialized[index].set(result.is_ok());}result
    }

    /// Compatible ordinary color pipelines sharing a selected shaped attachment.
    pub fn draw_graph_image_layer_sequence(&self,image:&NativeImage,mip:u32,layer:u32,draws:&[PipelineDraw<'_>],clear:[f32;4])->Result<(),GpuError>{
        if draws.is_empty()||draws.len()>64||draws.iter().any(|draw|draw.pipeline.plan.samples()!=1||draw.pipeline.plan.is_depth_only()||draw.request.second_color.is_some()||!draw.request.additional_colors.is_empty()||draw.request.resolve.is_some()){return Err(GpuError::InvalidDescriptor("shaped sequence requires compatible single-color single-sample draws"));}
        for draw in draws{Self::reject_shaped_feedback(image,mip,layer,draw.request,&[])?;}
        let (target,index)=self.shaped_attachment_proxy(image,mip,layer,false)?;let result=self.draw_graph_sequence(&target,0,draws,clear);image.initialized[index].set(result.is_ok());result
    }
    pub fn draw_depth_image_layer_sequence(&self,image:&NativeImage,mip:u32,layer:u32,draws:&[PipelineDraw<'_>],clear:f32)->Result<(),GpuError>{
        if draws.is_empty()||draws.len()>64{return Err(GpuError::InvalidDescriptor("shaped depth sequence requires 1..64 draws"));}
        for draw in draws{Self::reject_shaped_feedback(image,mip,layer,draw.request,&[])?;}
        let (target,index)=self.shaped_attachment_proxy(image,mip,layer,true)?;let result=self.draw_depth_graph_sequence(DepthTarget{texture:&target,mip:0,clear,stencil_clear:0},draws);image.initialized[index].set(result.is_ok());result
    }
    /// Sealed indirect material groups share one selected array/cube attachment.
    pub fn draw_graph_image_layer_indirect_sequence(&self,image:&NativeImage,mip:u32,layer:u32,draws:&[PipelineIndirectDraw<'_>],clear:[f32;4])->Result<(),GpuError>{
        if draws.is_empty()||draws.len()>64||draws.iter().any(|draw|draw.pipeline.plan.samples()!=1||draw.pipeline.plan.is_depth_only()||draw.request.second_color.is_some()||!draw.request.additional_colors.is_empty()||draw.request.resolve.is_some()){return Err(GpuError::InvalidDescriptor("shaped indirect sequence requires compatible single-color single-sample draws"));}
        for draw in draws{Self::reject_shaped_feedback(image,mip,layer,draw.request,&[])?;}
        let (target,index)=self.shaped_attachment_proxy(image,mip,layer,false)?;let result=self.draw_graph_indirect_sequence(&target,0,draws,clear);image.initialized[index].set(result.is_ok());result
    }
    pub fn draw_depth_image_layer_indirect_sequence(&self,image:&NativeImage,mip:u32,layer:u32,draws:&[PipelineIndirectDraw<'_>],clear:f32)->Result<(),GpuError>{
        if draws.is_empty()||draws.len()>64{return Err(GpuError::InvalidDescriptor("shaped depth indirect sequence requires 1..64 draws"));}
        for draw in draws{Self::reject_shaped_feedback(image,mip,layer,draw.request,&[])?;}
        let (target,index)=self.shaped_attachment_proxy(image,mip,layer,true)?;let result=self.draw_depth_graph_indirect_sequence(DepthTarget{texture:&target,mip:0,clear,stencil_clear:0},draws);image.initialized[index].set(result.is_ok());result
    }

    pub fn draw_graph(&self, pipeline: &NativeRenderPipeline, target: &NativeTexture, mip: u32,
        request: DrawRequest<'_>, clear: [f32; 4]) -> Result<(), GpuError> {
        self.draw_graph_batch(pipeline, target, mip, request, &[], clear)
    }

    /// Whether this implementation admits nonzero indirect firstInstance.
    /// Vulkan requires the actual enabled feature; the Metal baseline keeps
    /// this optional capability conservative until separately verified.
    pub fn supports_indirect_first_instance(&self) -> bool {
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { self.vulkan.supports_indirect_first_instance() }
        #[cfg(not(any(target_os = "android", target_os = "linux", target_os = "windows")))]
        { false }
    }

    pub fn supports_logic_operation(&self)->bool{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.supports_logic_operation()}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows")))]
        {false}
    }

    /// Selected backend's admitted ordinary dual-source blend capability.
    pub fn supports_dual_source_blend(&self)->bool{
        #[cfg(any(target_os="android",target_os="linux",target_os="windows"))]
        {self.vulkan.supports_dual_source_blend()}
        #[cfg(any(target_os="macos",target_os="ios"))]
        {self.metal.supports_dual_source_blend()}
        #[cfg(not(any(target_os="android",target_os="linux",target_os="windows",target_os="macos",target_os="ios")))]
        {false}
    }

    /// Create immutable native-endian ordinary draw arguments. Nonzero
    /// firstInstance requires the backend-reported capability.
    /// The argument buffer is private and no writable alias is returned.
    pub fn create_indirect_draws(&self, commands: &[IndirectDrawArguments], indexed: bool) -> Result<NativeIndirectDraws, GpuError> {
        if commands.is_empty() || commands.len() > 4096 {
            return Err(GpuError::InvalidDescriptor("indirect draw command count must be 1..4096"));
        }
        let stride = if indexed { 20u32 } else { 16 };
        let first_instance_supported = self.supports_indirect_first_instance();
        let mut bytes = Vec::with_capacity(commands.len() * stride as usize);
        let mut maximum_range_last = 0;
        let mut maximum_instance_last = 0;
        for command in commands {
            command.range.validate()?;
            command.instances.validate()?;
            if command.instances.first != 0 && !first_instance_supported || !indexed && command.base_vertex != 0 {
                return Err(GpuError::InvalidDescriptor("invalid indirect range, base vertex or nonzero first instance"));
            }
            maximum_range_last = maximum_range_last.max(command.range.first + command.range.count - 1);
            maximum_instance_last = maximum_instance_last.max(command.instances.first + command.instances.count - 1);
            bytes.extend_from_slice(&command.range.count.to_ne_bytes());
            bytes.extend_from_slice(&command.instances.count.to_ne_bytes());
            bytes.extend_from_slice(&command.range.first.to_ne_bytes());
            if indexed { bytes.extend_from_slice(&command.base_vertex.to_ne_bytes()); }
            bytes.extend_from_slice(&command.instances.first.to_ne_bytes());
        }
        let mut buffer = self.create_buffer_with_placement(BufferDescriptor::new(bytes.len() as u64, BufferUsage::INDIRECT | BufferUsage::COPY_DESTINATION)?, BufferPlacement::DeviceLocal)?;
        self.write_buffer(&buffer, 0, &bytes)?;
        buffer.descriptor = BufferDescriptor::new(bytes.len() as u64, BufferUsage::INDIRECT)?;
        Ok(NativeIndirectDraws { buffer, commands: Rc::from(commands), indexed, stride, maximum_range_last, maximum_instance_last })
    }

    fn indirect_request<'a>(&self, request: DrawRequest<'a>, indirect: &NativeIndirectDraws) -> Result<(DrawRequest<'a>, Vec<DrawSpan<'a>>), GpuError> {
        self.require_backend(indirect.buffer.backend)?;
        if indirect.indexed != request.index.is_some() { return Err(GpuError::InvalidDescriptor("indirect draw requires matching indexed geometry")); }
        let first = indirect.commands.first().ok_or(GpuError::InvalidDescriptor("empty indirect draw arguments"))?;
        let request = DrawRequest { range: first.range, instances: first.instances, base_vertex: first.base_vertex, ..request };
        let additional = indirect.commands[1..].iter().map(|command| DrawSpan { geometry: None, bindings: None,
            range: command.range, instances: command.instances, base_vertex: command.base_vertex, stencil_reference: request.stencil_reference,
            blend_constant: None, viewport: None, scissor: None }).collect();
        Ok((request, additional))
    }

    /// Execute native indirect arguments with one fixed geometry/material
    /// configuration. Every command is first validated against the actual
    /// vertex/index buffers by the same ordinary direct-draw rules.
    pub fn draw_graph_indirect(&self, pipeline: &NativeRenderPipeline, target: &NativeTexture, mip: u32,
        request: DrawRequest<'_>, indirect: &NativeIndirectDraws, clear: [f32;4]) -> Result<(), GpuError> {
        if pipeline.plan.is_depth_only() { return Err(GpuError::InvalidDescriptor("use indirect depth entry for depth-only pipeline")); }
        let (request, additional) = self.indirect_request(request, indirect)?;
        self.draw_graph_inner(pipeline, target, mip, request, &additional, clear, Some(indirect))
    }

    /// Render an ordinary owned depth-only graph pass through sealed indirect arguments.
    pub fn draw_depth_graph_indirect(&self, pipeline: &NativeRenderPipeline, depth: DepthTarget<'_>,
        request: DrawRequest<'_>, indirect: &NativeIndirectDraws) -> Result<(), GpuError> {
        if !pipeline.plan.is_depth_only() || request.depth.is_some() || request.second_color.is_some() || !request.additional_colors.is_empty() || request.resolve.is_some() {
            return Err(GpuError::InvalidDescriptor("indirect depth draw requires depth pipeline and no extra attachments"));
        }
        let (request, additional) = self.indirect_request(DrawRequest { depth: Some(depth), ..request }, indirect)?;
        self.draw_graph_inner(pipeline, depth.texture, depth.mip, request, &additional, [depth.clear, 0.0, 0.0, 0.0], Some(indirect))
    }

    /// Encode one render pass and one native submission containing the first
    /// request plus additional spans. They share attachments, pipeline, bound
    /// material resources, with optional per-span geometry and dynamic state.
    pub fn draw_graph_batch(&self, pipeline: &NativeRenderPipeline, target: &NativeTexture, mip: u32,
        request: DrawRequest<'_>, additional: &[DrawSpan<'_>], clear: [f32; 4]) -> Result<(), GpuError> {
        if pipeline.plan.is_depth_only() { return Err(GpuError::InvalidDescriptor("use draw_depth_graph for depth-only pipeline")); }
        self.draw_graph_inner(pipeline, target, mip, request, additional, clear, None)
    }

    /// Draw 1..64 distinct compatible ordinary color pipelines in one native
    /// render pass/command submission, without intermediate target copies.
    /// One to four color attachments with optional common MSAA resolves and depth/stencil.
    /// All pipelines agree on load-versus-clear; preserved attachments must
    /// be initialized; every attachment and mip must match. Each material and geometry
    /// may differ; all are validated before beginning the native pass.
    pub fn draw_graph_sequence(&self, target: &NativeTexture, mip: u32, draws: &[PipelineDraw<'_>], clear: [f32;4]) -> Result<(), GpuError> {
        self.draw_graph_sequence_inner(target,mip,draws,clear,false,None)
    }

    /// Render 1..64 compatible depth-only pipelines in one native pass.
    /// The shared depth/stencil target is loaded or cleared once.
    pub fn draw_depth_graph_sequence(&self, depth: DepthTarget<'_>, draws: &[PipelineDraw<'_>]) -> Result<(),GpuError> {
        if draws.is_empty() || draws.len() > 64 || draws.iter().any(|draw| !draw.pipeline.plan.is_depth_only() || draw.request.depth.is_some() || draw.request.resolve.is_some() || draw.request.second_color.is_some() || !draw.request.additional_colors.is_empty()) {
            return Err(GpuError::InvalidDescriptor("depth sequence requires compatible depth-only pipelines without extra attachment requests"));
        }
        let prepared: Vec<_> = draws.iter().map(|draw| PipelineDraw { pipeline:draw.pipeline,request:DrawRequest { depth:Some(depth),..draw.request } }).collect();
        self.draw_graph_sequence_inner(depth.texture,depth.mip,&prepared,[depth.clear,0.0,0.0,0.0],true,None)
    }

    /// Native indirect material groups in one ordinary offscreen color pass.
    /// At most 64 groups and 4096 total immutable typed packets.
    pub fn draw_graph_indirect_sequence(&self,target:&NativeTexture,mip:u32,draws:&[PipelineIndirectDraw<'_>],clear:[f32;4]) -> Result<(),GpuError> {
        self.draw_graph_indirect_sequence_inner(target,mip,draws,clear,None)
    }

    /// Sealed indirect material groups in one shared depth-only pass.
    pub fn draw_depth_graph_indirect_sequence(&self,depth:DepthTarget<'_>,draws:&[PipelineIndirectDraw<'_>]) -> Result<(),GpuError> {
        self.draw_graph_indirect_sequence_inner(depth.texture,depth.mip,draws,[depth.clear,0.0,0.0,0.0],Some(depth))
    }

    fn draw_graph_indirect_sequence_inner(&self,target:&NativeTexture,mip:u32,draws:&[PipelineIndirectDraw<'_>],clear:[f32;4],depth:Option<DepthTarget<'_>>) -> Result<(),GpuError> {
        if draws.is_empty() || draws.len()>64 || draws.iter().map(|draw| draw.arguments.commands.len()).sum::<usize>()>4096 { return Err(GpuError::InvalidDescriptor("indirect sequence group or packet limit")); }
        let mut direct = Vec::with_capacity(draws.len());
        let mut arguments = Vec::with_capacity(draws.len());
        for draw in draws {
            if let Some(depth) = depth {
                if !draw.pipeline.plan.is_depth_only() || draw.request.depth.is_some() || draw.request.resolve.is_some() || draw.request.second_color.is_some() || !draw.request.additional_colors.is_empty() {
                    return Err(GpuError::InvalidDescriptor("indirect depth sequence requires depth-only pipelines without extra attachment requests"));
                }
                let (request,spans)=self.indirect_request(DrawRequest { depth:Some(depth),..draw.request },draw.arguments)?;
                direct.push(PipelineDraw { pipeline:draw.pipeline,request });
                arguments.push((draw.arguments,spans));
            } else {
                let (request,spans)=self.indirect_request(draw.request,draw.arguments)?;
                direct.push(PipelineDraw { pipeline:draw.pipeline,request });
                arguments.push((draw.arguments,spans));
            }
        }
        self.draw_graph_sequence_inner(target,mip,&direct,clear,depth.is_some(),Some(&arguments))
    }

    fn draw_graph_sequence_inner<'a>(&self,target:&NativeTexture,mip:u32,draws:&[PipelineDraw<'a>],clear:[f32;4],depth_only:bool,indirects:Option<&[(&NativeIndirectDraws,Vec<DrawSpan<'a>>)]>) -> Result<(),GpuError> {
        if draws.is_empty() || draws.len() > 64 { return Err(GpuError::InvalidDescriptor("graph sequence requires 1..64 draws")); }
        let first_request = draws[0].request;
        let first_resolve = draws[0].request.resolve;
        let samples = draws[0].pipeline.plan.samples();
        let preserve_color = draws[0].pipeline.plan.preserve_color();
        let preserve_depth = draws[0].pipeline.plan.preserve_depth();
        let retain_msaa=draws[0].pipeline.plan.retain_multisample_color();
        let first_depth = draws[0].request.depth;
        let uses_stencil = draws[0].pipeline.plan.stencil().is_some();
        let mut areas = Vec::with_capacity(draws.len());
        for (number,draw) in draws.iter().enumerate() {
            let plan = &draw.pipeline.plan;
            let request = draw.request;
            if plan.is_depth_only() != depth_only || plan.preserve_color() != preserve_color || plan.preserve_depth() != preserve_depth || plan.retain_multisample_color() != retain_msaa || plan.samples() != samples || plan.stencil().is_some() != uses_stencil
                || request.stencil_reference.is_some() && !uses_stencil || request.blend_constant.is_some_and(|constant| depth_only || constant.iter().any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))) {
                return Err(GpuError::InvalidDescriptor("graph sequence requires compatible color pipelines with matching attachment load actions"));
            }
            let first_colors = first_request.second_color.iter().chain(first_request.additional_colors);
            let next_colors = request.second_color.iter().chain(request.additional_colors);
            let same_extra = first_colors.clone().count() == next_colors.clone().count() && first_colors.zip(next_colors).all(|(a,b)| {
                same_native_texture(a.texture,b.texture) && a.mip == b.mip && a.clear.map(f32::to_bits) == b.clear.map(f32::to_bits)
                    && match (a.resolve,b.resolve) { (None,None) => true, (Some((a,am)),Some((b,bm))) => same_native_texture(a,b) && am == bm, _ => false }
            });
            if !same_extra { return Err(GpuError::InvalidDescriptor("graph sequence requires identical extra color attachments")); }
            let shared_resolve = match (first_resolve, request.resolve) {
                (None, None) => depth_only || samples == 1,
                (Some((first, first_mip)), Some((resolve, resolve_mip))) => samples > 1 && same_native_texture(first, resolve) && first_mip == resolve_mip,
                _ => false,
            };
            if !shared_resolve { return Err(GpuError::InvalidDescriptor("graph sequence requires a matching shared resolve attachment")); }
            let shared_depth = match (first_depth, request.depth) {
                (None, None) => !uses_stencil,
                (Some(first), Some(depth)) => same_native_texture(first.texture, depth.texture) && first.mip == depth.mip
                    && first.clear.to_bits() == depth.clear.to_bits() && first.stencil_clear == depth.stencil_clear && (uses_stencil || depth.stencil_clear == 0) && depth.texture.descriptor.format().has_stencil() == uses_stencil,
                _ => false,
            };
            if !shared_depth { return Err(GpuError::InvalidDescriptor("graph sequence requires a matching shared depth/stencil attachment")); }
            let additional = indirects.map_or(&[][..],|groups| groups[number].1.as_slice());
            let (extent, first_maximum) = self.validate_draw(draw.pipeline, target, mip, request, additional, clear)?;
            if let Some(groups) = indirects { self.validate_indirect_geometry(draw.pipeline,request,additional,groups[number].0,first_maximum)?; }
            let (viewport, scissor) = crate::render_plan::validate_draw_area(extent, request.viewport, request.scissor)?;
            areas.push((extent, viewport, scissor));
        }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        {
            let mut prepared = Vec::with_capacity(draws.len());
            for (number,(draw, (extent, viewport, scissor))) in draws.iter().zip(areas).enumerate() {
                use crate::render_plan::{PreparedBinding, PreparedResource, PreparedDraw};
                let pipeline = draw.pipeline;
                let request = draw.request;
                let mut bindings = Vec::with_capacity(request.bindings.len());
                for binding in request.bindings {
                    let plan = pipeline.plan.binding(binding.binding).ok_or(GpuError::InvalidDescriptor("unknown graph sequence binding"))?;
                    let resource = match binding.resource {
                        GraphBindingResource::Uniform(buffer) => PreparedResource::Uniform { buffer: &buffer.vulkan, offset: 0 },
                        GraphBindingResource::UniformAt { buffer, offset } => PreparedResource::Uniform { buffer: &buffer.vulkan, offset },
                        GraphBindingResource::Texture(view) => PreparedResource::Texture { texture: &view.texture.vulkan, view: &view.vulkan, descriptor: view.descriptor,format:view.format },
                        GraphBindingResource::Sampler(sampler) => PreparedResource::Sampler { sampler: &sampler.vulkan, descriptor: sampler.descriptor },
                        GraphBindingResource::ShapedTexture(view) => PreparedResource::ShapedTexture { image: &view.image.vulkan, view: &view._vulkan, descriptor: view.descriptor, format: view.format },
                    };
                    bindings.push(PreparedBinding { plan, resource });
                }
                let depth = request.depth.map(|depth| crate::render_plan::PreparedDepth { texture: &depth.texture.vulkan, mip: depth.mip, clear: depth.clear, stencil_clear: depth.stencil_clear });
                let second_color = request.second_color.map(|color| crate::render_plan::PreparedColor { texture: &color.texture.vulkan, mip: color.mip, clear: color.clear, resolve: color.resolve.map(|(texture,mip)| (&texture.vulkan,mip)) });
                let additional_colors = request.additional_colors.iter().map(|color| crate::render_plan::PreparedColor { texture: &color.texture.vulkan, mip: color.mip, clear: color.clear, resolve: color.resolve.map(|(texture,mip)| (&texture.vulkan,mip)) }).collect();
                let draw = PreparedDraw { target: &target.vulkan, mip, extent, clear, depth, second_color, additional_colors, resolve: request.resolve.map(|(resolve, level)| (&resolve.vulkan, level)), viewport, scissor,
                    vertices: request.vertex_buffers.iter().map(|binding| (&binding.buffer.vulkan, binding.offset)).collect(),
                    index: request.index.map(|binding| (&binding.buffer.vulkan, binding.offset, binding.format)), range: request.range, instances: request.instances,
                    base_vertex: request.base_vertex, stencil_reference: request.stencil_reference, blend_constant: request.blend_constant, bindings, additional: indirects.map_or(&[][..],|groups| groups[number].1.as_slice()),
                    span_geometry: Vec::new(), span_bindings: Vec::new(), indirect: indirects.map(|groups| (&groups[number].0.buffer.vulkan,groups[number].0.stride)) };
                prepared.push((&pipeline.vulkan, pipeline.plan.as_ref(), draw));
            }
            self.vulkan.draw_graph_sequence(&prepared)
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            let mut prepared = Vec::with_capacity(draws.len());
            for (number,(draw, (extent, viewport, scissor))) in draws.iter().zip(areas).enumerate() {
                use crate::render_plan::{PreparedBinding, PreparedResource, PreparedDraw};
                let pipeline = draw.pipeline;
                let request = draw.request;
                let mut bindings = Vec::with_capacity(request.bindings.len());
                for binding in request.bindings {
                    let plan = pipeline.plan.binding(binding.binding).ok_or(GpuError::InvalidDescriptor("unknown graph sequence binding"))?;
                    let resource = match binding.resource {
                        GraphBindingResource::Uniform(buffer) => PreparedResource::Uniform { buffer: &buffer.metal, offset: 0 },
                        GraphBindingResource::UniformAt { buffer, offset } => PreparedResource::Uniform { buffer: &buffer.metal, offset },
                        GraphBindingResource::Texture(view) => PreparedResource::Texture { texture: &view.texture.metal, view: &view.metal, descriptor: view.descriptor,format:view.format },
                        GraphBindingResource::Sampler(sampler) => PreparedResource::Sampler { sampler: &sampler.metal, descriptor: sampler.descriptor },
                        GraphBindingResource::ShapedTexture(view) => PreparedResource::ShapedTexture { image: &view.image.metal, view: &view._metal, descriptor: view.descriptor, format: view.format },
                    };
                    bindings.push(PreparedBinding { plan, resource });
                }
                let depth = request.depth.map(|depth| crate::render_plan::PreparedDepth { texture: &depth.texture.metal, mip: depth.mip, clear: depth.clear, stencil_clear: depth.stencil_clear });
                let second_color = request.second_color.map(|color| crate::render_plan::PreparedColor { texture: &color.texture.metal, mip: color.mip, clear: color.clear, resolve: color.resolve.map(|(texture,mip)| (&texture.metal,mip)) });
                let additional_colors = request.additional_colors.iter().map(|color| crate::render_plan::PreparedColor { texture: &color.texture.metal, mip: color.mip, clear: color.clear, resolve: color.resolve.map(|(texture,mip)| (&texture.metal,mip)) }).collect();
                let draw = PreparedDraw { target: &target.metal, mip, extent, clear, depth, second_color, additional_colors, resolve: request.resolve.map(|(resolve, level)| (&resolve.metal, level)), viewport, scissor,
                    vertices: request.vertex_buffers.iter().map(|binding| (&binding.buffer.metal, binding.offset)).collect(),
                    index: request.index.map(|binding| (&binding.buffer.metal, binding.offset, binding.format)), range: request.range, instances: request.instances,
                    base_vertex: request.base_vertex, stencil_reference: request.stencil_reference, blend_constant: request.blend_constant, bindings, additional: indirects.map_or(&[][..],|groups| groups[number].1.as_slice()),
                    span_geometry: Vec::new(), span_bindings: Vec::new(), indirect: indirects.map(|groups| (&groups[number].0.buffer.metal,groups[number].0.stride)) };
                prepared.push((&pipeline.metal, pipeline.plan.as_ref(), draw));
            }
            self.metal.draw_graph_sequence(&prepared)
        }
        #[cfg(not(any(target_os = "android", target_os = "linux", target_os = "windows", target_os = "macos", target_os = "ios")))]
        { let _ = areas; Err(GpuError::NotImplemented(self.backend)) }
    }

    /// Draw without any color attachment; depth image is reusable for sampling.
    pub fn draw_depth_graph(&self, pipeline: &NativeRenderPipeline, depth: DepthTarget<'_>, request: DrawRequest<'_>, additional: &[DrawSpan<'_>]) -> Result<(), GpuError> {
        if !pipeline.plan.is_depth_only() || request.depth.is_some() || request.second_color.is_some() || !request.additional_colors.is_empty() || request.resolve.is_some() {
            return Err(GpuError::InvalidDescriptor("draw_depth_graph requires depth pipeline and no extra attachments"));
        }
        let request = DrawRequest { depth: Some(depth), ..request };
        self.draw_graph_inner(pipeline, depth.texture, depth.mip, request, additional, [depth.clear, 0.0, 0.0, 0.0], None)
    }

    fn validate_indirect_geometry(&self,pipeline:&NativeRenderPipeline,request:DrawRequest<'_>,additional:&[DrawSpan<'_>],arguments:&NativeIndirectDraws,first_maximum:u32) -> Result<(),GpuError> {
        // Sealed packets are immutable, and every range/instance count was
        // proved at creation. Geometry/material/area are shared by all.
        // Per-vertex/instance bounds are monotone: one aggregate check
        // suffices after exact index maxima have been established.
        let mut maximum = first_maximum;
        if arguments.indexed {
            let mutable = request.index.is_some_and(|index| index.buffer.immutable_indices.is_none());
            let mut proven = std::collections::BTreeMap::new();
            if mutable { proven.insert((request.range.first, request.range.count, request.base_vertex), first_maximum); }
            for span in additional {
                let key = (span.range.first, span.range.count, span.base_vertex);
                let bound = match proven.get(&key) {
                    Some(&bound) => bound,
                    None => {
                        let bound = self.geometry_maximum_vertex(pipeline, DrawRequest { range: span.range, instances: span.instances, base_vertex: span.base_vertex, ..request })?;
                        if mutable { proven.insert(key, bound); }
                        bound
                    }
                };
                maximum = maximum.max(bound);
            }
        } else {
            maximum = maximum.max(arguments.maximum_range_last);
        }
        self.validate_vertex_buffers(pipeline, DrawRequest { instances: DrawRange { first: arguments.maximum_instance_last, count: 1 }, ..request }, maximum)?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_graph_inner(&self, pipeline: &NativeRenderPipeline, target: &NativeTexture, mip: u32,
        request: DrawRequest<'_>, additional: &[DrawSpan<'_>], clear: [f32; 4], indirect: Option<&NativeIndirectDraws>) -> Result<(), GpuError> {
        if additional.len() > 4095 || additional.iter().filter(|span| span.bindings.is_some()).count() > 64 { return Err(GpuError::InvalidDescriptor("graph batch draw/material override count limit")); }
        if pipeline.plan.stencil().is_none() && (request.stencil_reference.is_some() || additional.iter().any(|span| span.stencil_reference.is_some())) {
            return Err(GpuError::InvalidDescriptor("stencil reference requires stencil pipeline"));
        }
        let constants = request.blend_constant.into_iter().chain(additional.iter().filter_map(|span| span.blend_constant));
        for constant in constants {
            if pipeline.plan.is_depth_only() || constant.iter().any(|value| !value.is_finite() || !(0.0..=1.0).contains(value)) {
                return Err(GpuError::InvalidDescriptor("blend constant override requires color pipeline and values in 0..1"));
            }
        }
        let (extent, first_maximum) = self.validate_draw(pipeline, target, mip, request, additional, clear)?;
        let (viewport, scissor) = crate::render_plan::validate_draw_area(extent, request.viewport, request.scissor)?;
        if let Some(arguments) = indirect {
            self.validate_indirect_geometry(pipeline,request,additional,arguments,first_maximum)?;
        } else {
            for span in additional {
                let geometry = span.geometry.unwrap_or(DrawGeometry { vertex_buffers: request.vertex_buffers, index: request.index });
                self.validate_geometry(pipeline, DrawRequest { vertex_buffers: geometry.vertex_buffers, index: geometry.index, range: span.range, instances: span.instances, base_vertex: span.base_vertex, ..request })?;
                crate::render_plan::validate_draw_area(extent, span.viewport.or(Some(viewport)), span.scissor.or(Some(scissor)))?;
            }
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            let vertices = request.vertex_buffers.iter().map(|binding| (&binding.buffer.metal, binding.offset)).collect();
            let index = request.index.map(|binding| (&binding.buffer.metal, binding.offset, binding.format));
            let span_geometry = additional.iter().map(|span| span.geometry.map(|geometry| crate::render_plan::PreparedGeometry {
                vertices: geometry.vertex_buffers.iter().map(|binding| (&binding.buffer.metal, binding.offset)).collect(),
                index: geometry.index.map(|binding| (&binding.buffer.metal, binding.offset, binding.format)),
            })).collect();
            let mut all_bindings = Vec::with_capacity(additional.len() + 1);
            for entries in std::iter::once(Some(request.bindings)).chain(additional.iter().map(|span| span.bindings)) {
                let Some(entries) = entries else { all_bindings.push(None); continue; };
                let mut bindings = Vec::with_capacity(entries.len());
                for binding in entries {
                    use crate::render_plan::{PreparedBinding, PreparedResource};
                    let plan = pipeline.plan.binding(binding.binding).ok_or(GpuError::InvalidDescriptor("unknown graph binding"))?;
                    let resource = match binding.resource {
                        GraphBindingResource::Uniform(buffer) => PreparedResource::Uniform { buffer: &buffer.metal, offset: 0 },
                        GraphBindingResource::UniformAt { buffer, offset } => PreparedResource::Uniform { buffer: &buffer.metal, offset },
                        GraphBindingResource::Texture(view) => PreparedResource::Texture { texture: &view.texture.metal, view: &view.metal, descriptor: view.descriptor,format:view.format },
                        GraphBindingResource::Sampler(sampler) => PreparedResource::Sampler { sampler: &sampler.metal, descriptor: sampler.descriptor },
                        GraphBindingResource::ShapedTexture(view) => PreparedResource::ShapedTexture { image: &view.image.metal, view: &view._metal, descriptor: view.descriptor, format: view.format },
                    };
                    bindings.push(PreparedBinding { plan, resource });
                }
                all_bindings.push(Some(bindings));
            }
            let mut all_bindings = all_bindings.into_iter();
            let bindings = all_bindings.next().flatten().ok_or(GpuError::InvalidDescriptor("missing initial bindings"))?;
            let span_bindings = all_bindings.collect();
            let depth = request.depth.map(|depth| crate::render_plan::PreparedDepth { texture: &depth.texture.metal, mip: depth.mip, clear: depth.clear, stencil_clear: depth.stencil_clear });
            let second_color = request.second_color.map(|color| crate::render_plan::PreparedColor { texture: &color.texture.metal, mip: color.mip, clear: color.clear, resolve: color.resolve.map(|(texture, mip)| (&texture.metal, mip)) });
            let additional_colors = request.additional_colors.iter().map(|color| crate::render_plan::PreparedColor { texture: &color.texture.metal, mip: color.mip, clear: color.clear, resolve: color.resolve.map(|(texture, mip)| (&texture.metal, mip)) }).collect();
            let resolve = request.resolve.map(|(texture, mip)| (&texture.metal, mip));
            let draw = crate::render_plan::PreparedDraw { target: &target.metal, mip, extent, clear, depth, second_color, additional_colors, resolve, viewport, scissor,
                vertices, index, range: request.range, instances: request.instances, base_vertex: request.base_vertex, stencil_reference: request.stencil_reference, blend_constant: request.blend_constant, bindings, additional, span_geometry, span_bindings,
                indirect: indirect.map(|arguments| (&arguments.buffer.metal, arguments.stride)) };
            self.metal.draw_graph(&pipeline.metal, &pipeline.plan, draw)
        }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        {
            let vertices = request.vertex_buffers.iter().map(|binding| (&binding.buffer.vulkan, binding.offset)).collect();
            let index = request.index.map(|binding| (&binding.buffer.vulkan, binding.offset, binding.format));
            let span_geometry = additional.iter().map(|span| span.geometry.map(|geometry| crate::render_plan::PreparedGeometry {
                vertices: geometry.vertex_buffers.iter().map(|binding| (&binding.buffer.vulkan, binding.offset)).collect(),
                index: geometry.index.map(|binding| (&binding.buffer.vulkan, binding.offset, binding.format)),
            })).collect();
            let mut all_bindings = Vec::with_capacity(additional.len() + 1);
            for entries in std::iter::once(Some(request.bindings)).chain(additional.iter().map(|span| span.bindings)) {
                let Some(entries) = entries else { all_bindings.push(None); continue; };
                let mut bindings = Vec::with_capacity(entries.len());
                for binding in entries {
                    use crate::render_plan::{PreparedBinding, PreparedResource};
                    let plan = pipeline.plan.binding(binding.binding).ok_or(GpuError::InvalidDescriptor("unknown graph binding"))?;
                    let resource = match binding.resource {
                        GraphBindingResource::Uniform(buffer) => PreparedResource::Uniform { buffer: &buffer.vulkan, offset: 0 },
                        GraphBindingResource::UniformAt { buffer, offset } => PreparedResource::Uniform { buffer: &buffer.vulkan, offset },
                        GraphBindingResource::Texture(view) => PreparedResource::Texture { texture: &view.texture.vulkan, view: &view.vulkan, descriptor: view.descriptor,format:view.format },
                        GraphBindingResource::Sampler(sampler) => PreparedResource::Sampler { sampler: &sampler.vulkan, descriptor: sampler.descriptor },
                        GraphBindingResource::ShapedTexture(view) => PreparedResource::ShapedTexture { image: &view.image.vulkan, view: &view._vulkan, descriptor: view.descriptor, format: view.format },
                    };
                    bindings.push(PreparedBinding { plan, resource });
                }
                all_bindings.push(Some(bindings));
            }
            let mut all_bindings = all_bindings.into_iter();
            let bindings = all_bindings.next().flatten().ok_or(GpuError::InvalidDescriptor("missing initial bindings"))?;
            let span_bindings = all_bindings.collect();
            let depth = request.depth.map(|depth| crate::render_plan::PreparedDepth { texture: &depth.texture.vulkan, mip: depth.mip, clear: depth.clear, stencil_clear: depth.stencil_clear });
            let second_color = request.second_color.map(|color| crate::render_plan::PreparedColor { texture: &color.texture.vulkan, mip: color.mip, clear: color.clear, resolve: color.resolve.map(|(texture, mip)| (&texture.vulkan, mip)) });
            let additional_colors = request.additional_colors.iter().map(|color| crate::render_plan::PreparedColor { texture: &color.texture.vulkan, mip: color.mip, clear: color.clear, resolve: color.resolve.map(|(texture, mip)| (&texture.vulkan, mip)) }).collect();
            let resolve = request.resolve.map(|(texture, mip)| (&texture.vulkan, mip));
            let draw = crate::render_plan::PreparedDraw { target: &target.vulkan, mip, extent, clear, depth, second_color, additional_colors, resolve, viewport, scissor,
                vertices, index, range: request.range, instances: request.instances, base_vertex: request.base_vertex, stencil_reference: request.stencil_reference, blend_constant: request.blend_constant, bindings, additional, span_geometry, span_bindings,
                indirect: indirect.map(|arguments| (&arguments.buffer.vulkan, arguments.stride)) };
            self.vulkan.draw_graph(&pipeline.vulkan, &pipeline.plan, draw)
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { let _ = (extent, viewport, scissor, indirect); Err(GpuError::NotImplemented(self.backend)) }
    }

    pub fn create_sampler(&self, descriptor: SamplerDescriptor) -> Result<NativeSampler, GpuError> {
        descriptor.validate()?;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        { Ok(NativeSampler { backend: self.backend, descriptor, metal: self.metal.create_sampler(descriptor)? }) }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        { Ok(NativeSampler { backend: self.backend, descriptor, vulkan: self.vulkan.create_sampler(descriptor)? }) }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }

    pub fn create_shader(&self, source: ShaderSource<'_>) -> Result<NativeShader, GpuError> {
        self.require_backend(source.backend())?;
        source.validate_structure()?;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            if let ShaderSource::Metal(source) = source {
                return Ok(NativeShader { backend: self.backend, _metal: self.metal.create_shader(source)? });
            }
            Err(GpuError::InvalidDescriptor("Metal device requires MSL source"))
        }
        #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
        {
            if let ShaderSource::SpirV(words) = source {
                return Ok(NativeShader { backend: self.backend, _vulkan: self.vulkan.create_shader(words)? });
            }
            Err(GpuError::InvalidDescriptor("Vulkan device requires SPIR-V source"))
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows")))]
        { Err(GpuError::NotImplemented(self.backend)) }
    }
}

#[cfg(target_os = "windows")]
pub struct NativeWin32Surface { inner: crate::loader::PersistentWindowSurface }

/// A single acquired application-owned swapchain image. Write exactly once before presenting.
#[cfg(target_os = "windows")]
pub struct NativeWin32Frame { inner: crate::loader::PersistentWindowFrame }

#[cfg(target_os = "windows")]
impl NativeWin32Frame {
    pub fn configuration(&self) -> crate::api::SurfaceConfiguration { self.inner.configuration() }
    pub fn supports_direct_render(&self) -> bool { self.inner.supports_direct_render() }
    pub fn clear(&self, color: [f32;4]) -> Result<(), crate::api::SurfaceError> { self.inner.clear(color) }
    /// Transfer a same-device offscreen render target's complete mip to the acquired image.
    pub fn copy_from(&self, source: &NativeTexture, mip: u32) -> Result<(), crate::api::SurfaceError> { self.inner.copy_from(&source.vulkan, mip) }
}

#[cfg(target_os = "windows")]
impl crate::api::Surface for NativeWin32Surface {
    type Frame = NativeWin32Frame;
    type View = NativeWin32Frame;
    fn support(&self) -> Result<crate::api::SurfaceSupport, crate::api::SurfaceError> { self.inner.support() }
    fn suspend(&mut self) { self.inner.suspend(); }
    fn configure(&mut self, configuration: crate::api::SurfaceConfiguration) -> Result<(), crate::api::SurfaceError> { self.inner.configure(configuration) }
    fn acquire(&mut self) -> Result<Self::Frame, crate::api::SurfaceError> { Ok(NativeWin32Frame { inner: self.inner.acquire()? }) }
    fn view<'a>(&self, frame: &'a Self::Frame) -> &'a Self::View { frame }
    fn present(&mut self, frame: Self::Frame) -> Result<(), crate::api::SurfaceError> { self.inner.present(frame.inner) }
    fn discard(&mut self, frame: Self::Frame) { self.inner.discard(frame.inner); }
}
#[cfg(target_os = "android")]
pub struct NativeAndroidSurface { inner: crate::loader::PersistentWindowSurface }

/// A single acquired application-owned swapchain image. Write exactly once before presenting.
#[cfg(target_os = "android")]
pub struct NativeAndroidFrame { inner: crate::loader::PersistentWindowFrame }

#[cfg(target_os = "android")]
impl NativeAndroidFrame {
    pub fn configuration(&self) -> crate::api::SurfaceConfiguration { self.inner.configuration() }
    pub fn supports_direct_render(&self) -> bool { self.inner.supports_direct_render() }
    pub fn clear(&self, color: [f32;4]) -> Result<(), crate::api::SurfaceError> { self.inner.clear(color) }
    /// Transfer a same-device offscreen render target's complete mip to the acquired image.
    pub fn copy_from(&self, source: &NativeTexture, mip: u32) -> Result<(), crate::api::SurfaceError> { self.inner.copy_from(&source.vulkan, mip) }
}

#[cfg(target_os = "android")]
impl crate::api::Surface for NativeAndroidSurface {
    type Frame = NativeAndroidFrame;
    type View = NativeAndroidFrame;
    fn support(&self) -> Result<crate::api::SurfaceSupport, crate::api::SurfaceError> { self.inner.support() }
    fn suspend(&mut self) { self.inner.suspend(); }
    fn configure(&mut self, configuration: crate::api::SurfaceConfiguration) -> Result<(), crate::api::SurfaceError> { self.inner.configure(configuration) }
    fn acquire(&mut self) -> Result<Self::Frame, crate::api::SurfaceError> { Ok(NativeAndroidFrame { inner: self.inner.acquire()? }) }
    fn view<'a>(&self, frame: &'a Self::Frame) -> &'a Self::View { frame }
    fn present(&mut self, frame: Self::Frame) -> Result<(), crate::api::SurfaceError> { self.inner.present(frame.inner) }
    fn discard(&mut self, frame: Self::Frame) { self.inner.discard(frame.inner); }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub struct NativeMetalSurface { inner: crate::metal::PersistentMetalSurface }

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub struct NativeMetalFrame { inner: crate::metal::PersistentMetalFrame }

#[cfg(any(target_os = "macos", target_os = "ios"))]
impl NativeMetalFrame {
    pub fn configuration(&self) -> crate::api::SurfaceConfiguration { self.inner.configuration() }
    pub fn supports_direct_render(&self) -> bool { true }
    pub fn clear(&self, color: [f32;4]) -> Result<(), crate::api::SurfaceError> { self.inner.clear(color) }
    pub fn copy_from(&self, source: &NativeTexture, mip: u32) -> Result<(), crate::api::SurfaceError> { self.inner.copy_from(&source.metal, source.descriptor, mip) }
}
#[cfg(any(target_os = "macos", target_os = "ios"))]
impl crate::api::Surface for NativeMetalSurface {
    type Frame = NativeMetalFrame;
    type View = NativeMetalFrame;
    fn support(&self) -> Result<crate::api::SurfaceSupport, crate::api::SurfaceError> { self.inner.support() }
    fn suspend(&mut self) { self.inner.suspend(); }
    fn configure(&mut self, configuration: crate::api::SurfaceConfiguration) -> Result<(), crate::api::SurfaceError> { self.inner.configure(configuration) }
    fn acquire(&mut self) -> Result<Self::Frame, crate::api::SurfaceError> { Ok(NativeMetalFrame { inner: self.inner.acquire()? }) }
    fn view<'a>(&self, frame: &'a Self::Frame) -> &'a Self::View { frame }
    fn present(&mut self, frame: Self::Frame) -> Result<(), crate::api::SurfaceError> { self.inner.present(frame.inner) }
    fn discard(&mut self, frame: Self::Frame) { self.inner.discard(frame.inner); }
}

/// Same public presentation type names on each implemented platform.
#[cfg(target_os = "windows")]
pub type NativeWindow = crate::win32_window::Win32Window;
#[cfg(target_os = "android")]
pub type NativeWindow = crate::android_window::AndroidWindow;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub type NativeWindow = crate::MetalLayerWindow;

#[cfg(target_os = "windows")]
pub type NativeWindowSurface = NativeWin32Surface;
#[cfg(target_os = "windows")]
pub type NativeWindowFrame = NativeWin32Frame;
#[cfg(target_os = "android")]
pub type NativeWindowSurface = NativeAndroidSurface;
#[cfg(target_os = "android")]
pub type NativeWindowFrame = NativeAndroidFrame;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub type NativeWindowSurface = NativeMetalSurface;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub type NativeWindowFrame = NativeMetalFrame;

#[cfg(any(target_os = "windows", target_os = "android", target_os = "macos", target_os = "ios"))]
impl NativeDevice {
    /// Draw a full single-sample, single-color graph pass directly into the
    /// acquired owned window image. No offscreen texture or texture copy.
    pub fn draw_window_graph(&self, pipeline: &NativeRenderPipeline, frame: &NativeWindowFrame,
        request: DrawRequest<'_>, clear: [f32;4]) -> Result<(), crate::api::SurfaceError> {
        self.draw_window_graph_inner(pipeline, frame, request, &[], clear, None)
    }

    /// Multiple validated geometry/material spans in one direct window pass.
    pub fn draw_window_graph_batch(&self, pipeline: &NativeRenderPipeline, frame: &NativeWindowFrame,
        request: DrawRequest<'_>, additional: &[DrawSpan<'_>], clear: [f32;4]) -> Result<(), crate::api::SurfaceError> {
        self.draw_window_graph_inner(pipeline, frame, request, additional, clear, None)
    }

    /// Execute sealed native indirect draw arguments directly on an acquired
    /// window image where its rendering capability was admitted.
    pub fn draw_window_graph_indirect(&self, pipeline: &NativeRenderPipeline, frame: &NativeWindowFrame,
        request: DrawRequest<'_>, indirect: &NativeIndirectDraws, clear: [f32;4]) -> Result<(), crate::api::SurfaceError> {
        let (request, spans) = self.indirect_request(request, indirect).map_err(crate::api::SurfaceError::Device)?;
        self.draw_window_graph_inner(pipeline, frame, request, &spans, clear, Some(indirect))
    }

    fn draw_window_graph_inner(&self, pipeline: &NativeRenderPipeline, frame: &NativeWindowFrame,
        request: DrawRequest<'_>, additional: &[DrawSpan<'_>], clear: [f32;4], indirect: Option<&NativeIndirectDraws>) -> Result<(), crate::api::SurfaceError> {
        use crate::api::SurfaceError;
        if pipeline.plan.is_depth_only() || pipeline.plan.preserve_color() || request.resolve.is_some()
            || request.second_color.is_some() || !request.additional_colors.is_empty() {
            return Err(SurfaceError::Device(GpuError::InvalidDescriptor("direct window graph needs full single-color pass without MSAA resolve or color preservation")));
        }
        let config = frame.configuration();
        let descriptor = TextureDescriptor::new(config.extent, config.format, 1, 1, TextureUsage::RENDER_ATTACHMENT).map_err(SurfaceError::Device)?;
        #[cfg(any(target_os = "windows", target_os = "android"))]
        let target = NativeTexture { backend: Backend::Vulkan, descriptor, vulkan: frame.inner.render_target()? };
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let target = NativeTexture { backend: Backend::Metal, descriptor, metal: frame.inner.render_target()? };
        let result = self.draw_graph_inner(pipeline, &target, 0, request, additional, clear, indirect).map_err(SurfaceError::Device);
        frame.inner.complete_render(result.is_ok());
        result
    }

    /// Render compatible ordinary single-color pipelines directly into the
    /// acquired native window image in one pass, with no offscreen copy.
    pub fn draw_window_graph_sequence(&self, frame: &NativeWindowFrame, draws: &[PipelineDraw<'_>], clear: [f32;4]) -> Result<(), crate::api::SurfaceError> {
        use crate::api::SurfaceError;
        if draws.iter().any(|draw| draw.pipeline.plan.preserve_color() || draw.request.second_color.is_some() || !draw.request.additional_colors.is_empty()) {
            return Err(SurfaceError::Device(GpuError::InvalidDescriptor("direct window graph sequence requires single color clear")));
        }
        let config = frame.configuration();
        let descriptor = TextureDescriptor::new(config.extent, config.format, 1, 1, TextureUsage::RENDER_ATTACHMENT).map_err(SurfaceError::Device)?;
        #[cfg(any(target_os = "windows", target_os = "android"))]
        let target = NativeTexture { backend: Backend::Vulkan, descriptor, vulkan: frame.inner.render_target()? };
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let target = NativeTexture { backend: Backend::Metal, descriptor, metal: frame.inner.render_target()? };
        let result = self.draw_graph_sequence(&target, 0, draws, clear).map_err(SurfaceError::Device);
        frame.inner.complete_render(result.is_ok());
        result
    }

    /// Render material groups with sealed ordinary indirect packets directly
    /// into the acquired app window, if native direct drawing is supported.
    #[cfg(any(target_os = "windows", target_os = "android", target_os = "macos", target_os = "ios"))]
    pub fn draw_window_graph_indirect_sequence(&self,frame:&NativeWindowFrame,draws:&[PipelineIndirectDraw<'_>],clear:[f32;4]) -> Result<(),crate::api::SurfaceError> {
        use crate::api::SurfaceError;
        if draws.iter().any(|draw| draw.pipeline.plan.preserve_color() || draw.request.resolve.is_some() || draw.request.second_color.is_some() || !draw.request.additional_colors.is_empty()) {
            return Err(SurfaceError::Device(GpuError::InvalidDescriptor("direct window indirect sequence requires single color clear")));
        }
        let config=frame.configuration();
        let descriptor=TextureDescriptor::new(config.extent,config.format,1,1,TextureUsage::RENDER_ATTACHMENT).map_err(SurfaceError::Device)?;
        #[cfg(any(target_os="windows",target_os="android"))]
        let target=NativeTexture { backend:Backend::Vulkan,descriptor,vulkan:frame.inner.render_target()? };
        #[cfg(any(target_os="macos",target_os="ios"))]
        let target=NativeTexture { backend:Backend::Metal,descriptor,metal:frame.inner.render_target()? };
        let result=self.draw_graph_indirect_sequence(&target,0,draws,clear).map_err(SurfaceError::Device);
        frame.inner.complete_render(result.is_ok());
        result
    }

    /// Open the native device and exclusive presentation session for the
    /// platform-owned window. On Vulkan, the present-capable queue is selected
    /// before device creation. Apple configures the caller's retained layer.
    pub fn open_window(window: &NativeWindow, choice: AdapterChoice)
        -> Result<(Self, crate::surface_session::SurfaceSession<NativeWindowSurface>), crate::api::SurfaceError> {
        #[cfg(target_os = "windows")]
        let device = Self::open_win32(window, choice).map_err(crate::api::SurfaceError::Device)?;
        #[cfg(target_os = "android")]
        let device = Self::open_android(window, choice).map_err(crate::api::SurfaceError::Device)?;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let device = Self::open_adapter(Backend::Metal, choice).map_err(crate::api::SurfaceError::Device)?;
        #[cfg(target_os = "windows")]
        let surface = device.create_win32_surface()?;
        #[cfg(target_os = "android")]
        let surface = device.create_android_surface()?;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let surface = device.create_metal_surface(window)?;
        Ok((device, crate::surface_session::SurfaceSession::new(surface)))
    }
}
