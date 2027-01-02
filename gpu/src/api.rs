//! Backend-neutral resource, pipeline, command and presentation contracts.
//!
//! These contracts intentionally do not fabricate a persistent graphics device.
//! The fixed native probes in this crate are actual execution paths; general
//! implementations will implement these traits as backend resource ownership
//! and asynchronous retirement are completed.
use crate::{Backend, BufferDescriptor, BufferUsage, Extent2d, GpuError, TextureDescriptor, TextureFormat, TextureUsage};
use std::collections::BTreeSet;

fn invalid(reason: &'static str) -> GpuError { GpuError::InvalidDescriptor(reason) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterMode { Nearest, Linear }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressMode { ClampToEdge, Repeat, MirrorRepeat, ClampToBorder }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorderColor { #[default] TransparentBlack, OpaqueBlack, OpaqueWhite }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareFunction { Never, Less, Equal, LessEqual, Greater, NotEqual, GreaterEqual, Always }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplerDescriptor {
    pub address_u: AddressMode,
    pub address_v: AddressMode,
    pub address_w: AddressMode,
    pub border_color: BorderColor,
    pub min_filter: FilterMode,
    pub mag_filter: FilterMode,
    pub mip_filter: FilterMode,
    pub min_lod: f32,
    pub max_lod: f32,
    pub anisotropy: u16,
    pub compare: Option<CompareFunction>,
}

impl Default for SamplerDescriptor {
    fn default() -> Self {
        Self { address_u: AddressMode::ClampToEdge, address_v: AddressMode::ClampToEdge, address_w: AddressMode::ClampToEdge, border_color: BorderColor::TransparentBlack,
            min_filter: FilterMode::Linear, mag_filter: FilterMode::Linear, mip_filter: FilterMode::Linear,
            min_lod: 0.0, max_lod: 32.0, anisotropy: 1, compare: None }
    }
}

impl SamplerDescriptor {
    pub fn uses_border(&self) -> bool { [self.address_u, self.address_v, self.address_w].contains(&AddressMode::ClampToBorder) }

    /// Structural checks; actual anisotropy/border support is device-specific.
    pub fn validate(&self) -> Result<(), GpuError> {
        if !self.min_lod.is_finite() || !self.max_lod.is_finite()
            || self.min_lod < 0.0 || self.min_lod > self.max_lod {
            return Err(invalid("invalid sampler LOD range"));
        }
        if !self.uses_border() && self.border_color != BorderColor::TransparentBlack { return Err(invalid("border color needs border address mode")); }
        if self.uses_border() && self.compare.is_some() { return Err(invalid("initial border sampler supports ordinary color sampling only")); }
        if !(1..=16).contains(&self.anisotropy) {
            return Err(invalid("invalid sampler anisotropy"));
        }
        if self.anisotropy > 1 && [self.min_filter, self.mag_filter, self.mip_filter]
            .contains(&FilterMode::Nearest) {
            return Err(invalid("anisotropic sampler requires linear filters"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureAspect { Color, Depth, DepthStencil }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureViewDescriptor {
    pub base_mip: u32,
    pub mip_count: u32,
    pub aspect: TextureAspect,
}

impl TextureViewDescriptor {
    pub const fn contains_mip(self,mip:u32)->bool{mip>=self.base_mip&&mip-self.base_mip<self.mip_count}
    pub fn validate(self, texture: TextureDescriptor) -> Result<(), GpuError> {
        let end = self.base_mip.checked_add(self.mip_count).ok_or(GpuError::SizeOverflow)?;
        if self.mip_count == 0 || end > texture.mip_levels()
            || match self.aspect {
                TextureAspect::Color => texture.format().is_depth(),
                TextureAspect::Depth => !texture.format().is_depth() || texture.format().has_stencil(),
                TextureAspect::DepthStencil => !texture.format().has_stencil(),
            } {
            return Err(invalid("invalid texture view mip range or aspect"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VertexFormat {
    Float32, Float32x2, Float32x3, Float32x4,
    Uint32, Uint32x2, Uint32x3, Uint32x4, Uint8x2,Uint8x3,Uint8x4,Uint16x2,Uint16x3,Uint16x4,
    Sint32,Sint32x2,Sint32x3,Sint32x4,Sint8x2,Sint8x3,Sint8x4,Sint16x2,Sint16x3,Sint16x4,
    Unorm8x2,Unorm8x3,Unorm8x4,Snorm8x2,Snorm8x3,Snorm8x4,Unorm16x2,Unorm16x3,Unorm16x4,Snorm16x2,Snorm16x3,Snorm16x4,Float16x2,Float16x3,Float16x4,
}

impl VertexFormat {
    pub const fn bytes(self) -> u32 {
        match self {
            Self::Uint8x2|Self::Sint8x2|Self::Unorm8x2|Self::Snorm8x2=>2,
            Self::Uint8x3|Self::Sint8x3|Self::Unorm8x3|Self::Snorm8x3=>3,
            Self::Uint16x3|Self::Sint16x3|Self::Unorm16x3|Self::Snorm16x3|Self::Float16x3=>6,
            Self::Uint16x2|Self::Sint16x2|Self::Unorm16x2|Self::Snorm16x2=>4,
            Self::Float32 | Self::Uint32 | Self::Uint8x4 | Self::Sint32 | Self::Sint8x4 | Self::Unorm8x4 | Self::Snorm8x4 | Self::Float16x2 => 4,
            Self::Float32x2 | Self::Uint32x2 | Self::Uint16x4 | Self::Sint32x2 | Self::Sint16x4 | Self::Unorm16x4 | Self::Snorm16x4 | Self::Float16x4 => 8,
            Self::Float32x3 | Self::Sint32x3 | Self::Uint32x3 => 12,
            Self::Float32x4 | Self::Uint32x4 | Self::Sint32x4 => 16,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VertexStepMode { Vertex, Instance }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VertexAttribute { pub location: u32, pub offset: u32, pub format: VertexFormat }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VertexBufferLayout<'a> {
    pub stride: u32,
    pub step: VertexStepMode,
    pub attributes: &'a [VertexAttribute],
}

impl VertexBufferLayout<'_> {
    pub fn validate(&self) -> Result<(), GpuError> {
        if self.stride == 0 || !self.stride.is_multiple_of(4) || self.attributes.is_empty() {
            return Err(invalid("invalid vertex stride or empty attributes"));
        }
        let mut locations = BTreeSet::new();
        for attribute in self.attributes {
            if !locations.insert(attribute.location) {
                return Err(invalid("duplicate vertex attribute location"));
            }
            let end = attribute.offset.checked_add(attribute.format.bytes()).ok_or(GpuError::SizeOverflow)?;
            if !attribute.offset.is_multiple_of(4) || end > self.stride {
                return Err(invalid("vertex attribute outside stride or unaligned"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderStage { Vertex, Fragment, Compute }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShaderStages(u8);

impl ShaderStages {
    pub const VERTEX: Self = Self(1);
    pub const FRAGMENT: Self = Self(2);
    pub const COMPUTE: Self = Self(4);
    pub const fn contains(self, stage: Self) -> bool { self.0 & stage.0 == stage.0 }
}

impl std::ops::BitOr for ShaderStages {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self { Self(self.0 | rhs.0) }
}

/// Native shader input. The runtime must validate the full module against the
/// target backend and actual enabled features before creating a shader.
#[derive(Clone, Copy, Debug)]
pub enum ShaderSource<'a> { SpirV(&'a [u32]), Metal(&'a str) }

impl ShaderSource<'_> {
    pub fn validate_structure(self) -> Result<(), GpuError> {
        match self {
            Self::SpirV(words) => {
                if words.len() < 5 || words.len() > 1024 * 1024 || words[0] != 0x0723_0203
                    || !(0x0001_0000..=0x0001_0600).contains(&words[1])
                    || words[1] & 0xff != 0 || words[3] == 0 || words[4] != 0 {
                    return Err(invalid("invalid SPIR-V header or module length"));
                }
                let mut offset = 5usize;
                while offset < words.len() {
                    let count = (words[offset] >> 16) as usize;
                    if count == 0 || count > words.len() - offset {
                        return Err(invalid("invalid SPIR-V instruction length"));
                    }
                    offset += count;
                }
                Ok(())
            }
            Self::Metal(source) => {
                if source.trim().is_empty() || source.len() > 4 * 1024 * 1024
                    || source.as_bytes().contains(&0) {
                    return Err(invalid("invalid MSL source length"));
                }
                Ok(())
            }
        }
    }

    pub const fn backend(self) -> Backend {
        match self { Self::SpirV(_) => Backend::Vulkan, Self::Metal(_) => Backend::Metal }
    }
}

fn validate_entry(entry: &str) -> Result<(), GpuError> {
    let mut bytes = entry.bytes();
    let Some(first) = bytes.next() else { return Err(invalid("empty shader entry")); };
    if entry.len() > 128 || !(first.is_ascii_alphabetic() || first == b'_')
        || !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(invalid("invalid shader entry name"));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingType {
    UniformBuffer, StorageBuffer { read_only: bool }, SampledTexture { depth: bool },
    Sampler { comparison: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BindingLayout { pub binding: u32, pub visibility: ShaderStages, pub ty: BindingType }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BindGroupLayoutDescriptor<'a> { pub entries: &'a [BindingLayout] }

impl BindGroupLayoutDescriptor<'_> {
    pub fn validate(self) -> Result<(), GpuError> {
        let mut bindings = BTreeSet::new();
        for entry in self.entries {
            if !bindings.insert(entry.binding) {
                return Err(invalid("duplicate bind-group layout binding"));
            }
        }
        Ok(())
    }
}

/// Structural binding metadata, kept separate from the native owner handle.
#[derive(Clone, Copy, Debug)]
pub enum BindingMetadata {
    Buffer { descriptor: BufferDescriptor, offset: u64, size: u64 },
    Texture { descriptor: TextureDescriptor, view: TextureViewDescriptor },
    Sampler(SamplerDescriptor),
}

#[derive(Clone, Copy, Debug)]
pub struct BindingMetadataEntry { pub binding: u32, pub resource: BindingMetadata }

/// Validate an entire bind group before passing native resource owners to a backend.
/// Actual device identity and format features remain backend checks.
pub fn validate_binding_metadata(layout: BindGroupLayoutDescriptor<'_>, entries: &[BindingMetadataEntry],
    uniform_alignment: u64, storage_alignment: u64) -> Result<(), GpuError> {
    layout.validate()?;
    if entries.len() != layout.entries.len() || uniform_alignment == 0 || storage_alignment == 0 {
        return Err(invalid("binding count or buffer alignment mismatch"));
    }
    let mut seen = BTreeSet::new();
    for entry in entries {
        if !seen.insert(entry.binding) { return Err(invalid("duplicate bind-group resource binding")); }
        let expected = layout.entries.iter().find(|item| item.binding == entry.binding)
            .ok_or(invalid("binding not declared in layout"))?;
        match (expected.ty, entry.resource) {
            (BindingType::UniformBuffer, BindingMetadata::Buffer { descriptor, offset, size }) => {
                if !descriptor.usage().contains(BufferUsage::UNIFORM) || !offset.is_multiple_of(uniform_alignment) {
                    return Err(invalid("uniform buffer usage or alignment mismatch"));
                }
                descriptor.validate_range(offset, size)?;
            }
            (BindingType::StorageBuffer { .. }, BindingMetadata::Buffer { descriptor, offset, size }) => {
                if !descriptor.usage().contains(BufferUsage::STORAGE) || !offset.is_multiple_of(storage_alignment) {
                    return Err(invalid("storage buffer usage or alignment mismatch"));
                }
                descriptor.validate_range(offset, size)?;
            }
            (BindingType::SampledTexture { depth }, BindingMetadata::Texture { descriptor, view }) => {
                if !descriptor.usage().contains(TextureUsage::SAMPLED) || descriptor.samples() != 1
                    || depth != descriptor.format().is_depth() {
                    return Err(invalid("sampled texture usage, sample count or depth mismatch"));
                }
                view.validate(descriptor)?;
            }
            (BindingType::Sampler { comparison }, BindingMetadata::Sampler(descriptor)) => {
                descriptor.validate()?;
                if comparison != descriptor.compare.is_some() { return Err(invalid("sampler comparison mismatch")); }
            }
            _ => return Err(invalid("binding resource type mismatch")),
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub enum BindingResource<'a, B, T, S> {
    Buffer { buffer: &'a B, offset: u64, size: u64 },
    Texture(&'a T),
    Sampler(&'a S),
}

#[derive(Clone, Copy, Debug)]
pub struct BindGroupEntry<'a, B, T, S> { pub binding: u32, pub resource: BindingResource<'a, B, T, S> }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimitiveTopology { PointList, LineList, LineStrip, TriangleList, TriangleStrip }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PolygonMode { #[default] Fill, Line }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontFace { Clockwise, CounterClockwise }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CullMode { None, Front, Back }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexFormat { Uint16, Uint32 }

impl IndexFormat {
    pub const fn bytes(self) -> u64 { match self { Self::Uint16 => 2, Self::Uint32 => 4 } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendFactor { Zero, One, SrcColor, OneMinusSrcColor, DstColor, OneMinusDstColor, SrcAlpha, OneMinusSrcAlpha, DstAlpha, OneMinusDstAlpha, ConstantColor, OneMinusConstantColor, ConstantAlpha, OneMinusConstantAlpha, SrcAlphaSaturated, Src1Color, OneMinusSrc1Color, Src1Alpha, OneMinusSrc1Alpha }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendOperation { Add, Subtract, ReverseSubtract, Min, Max }
/// Native framebuffer logical operations on admitted fixed-point color targets.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
#[repr(i32)]
pub enum LogicOperation{Clear=0,And=1,AndReverse=2,Copy=3,AndInverted=4,NoOp=5,Xor=6,Or=7,Nor=8,Equivalent=9,Invert=10,OrReverse=11,CopyInverted=12,OrInverted=13,Nand=14,Set=15}
impl BlendFactor{pub const fn uses_secondary(self)->bool{matches!(self,Self::Src1Color|Self::OneMinusSrc1Color|Self::Src1Alpha|Self::OneMinusSrc1Alpha)}}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlendComponent { pub source: BlendFactor, pub destination: BlendFactor, pub operation: BlendOperation }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlendState { pub color: BlendComponent, pub alpha: BlendComponent }
impl BlendState{pub const fn uses_dual_source(self)->bool{self.color.source.uses_secondary()||self.color.destination.uses_secondary()||self.alpha.source.uses_secondary()||self.alpha.destination.uses_secondary()}}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorTargetState {
    pub format: TextureFormat,
    pub blend: Option<BlendState>,
    /// RGBA bits in the low four positions.
    pub write_mask: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DepthState { pub format: TextureFormat, pub write: bool, pub compare: CompareFunction }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StencilOperation { Keep, Zero, Replace, IncrementClamp, DecrementClamp, Invert, IncrementWrap, DecrementWrap }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StencilFace { pub compare: CompareFunction, pub fail: StencilOperation, pub depth_fail: StencilOperation, pub pass: StencilOperation }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StencilMasks { pub read_mask: u8, pub write_mask: u8, pub reference: u8 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StencilState {
    pub front: StencilFace, pub back: StencilFace,
    pub read_mask: u8, pub write_mask: u8, pub reference: u8,
    /// Optional independent back-face values; None retains shared masks/reference.
    pub back_masks: Option<StencilMasks>,
}
impl StencilState {
    pub const fn front_masks(self) -> StencilMasks { StencilMasks { read_mask: self.read_mask, write_mask: self.write_mask, reference: self.reference } }
    pub const fn effective_back_masks(self) -> StencilMasks { match self.back_masks { Some(masks) => masks, None => self.front_masks() } }
    pub const fn references(self) -> (u8, u8) { (self.reference, self.effective_back_masks().reference) }
}

/// Portable raster depth bias with no optional nonzero clamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthBias { pub constant: f32, pub slope: f32 }
/// Optional native raster depth controls. Unsupported backend features fail explicitly.
#[derive(Clone,Copy,Debug,Default,PartialEq)]
pub struct DepthRasterOptions{pub clamp_depth:bool,pub bounds:Option<[f32;2]>,pub bias_clamp:f32}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct DepthRasterSupport{pub clamp_depth:bool,pub bounds:bool,pub bias_clamp:bool}
/// Native optional MSAA raster controls. Minimum sample shading is a Vulkan
/// fraction, not a guaranteed count or a Metal emulated approximation.
#[derive(Clone,Copy,Debug,Default,PartialEq)]
pub struct MultisampleRasterOptions{pub alpha_to_one:bool,pub minimum_sample_shading:Option<f32>}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct MultisampleRasterSupport{pub alpha_to_one:bool,pub sample_shading:bool}
/// Optional ordinary native graph pipeline controls; all combinations are validated.
#[derive(Clone,Copy,Debug,Default,PartialEq)]
pub struct GraphPipelineOptions{pub polygon_mode:PolygonMode,pub primitive_restart:bool,pub depth_raster:DepthRasterOptions,pub logic_operation:Option<LogicOperation>,pub retain_multisample_color:bool,pub sample_mask:Option<u32>,pub multisample_raster:MultisampleRasterOptions}


impl DepthBias {
    pub fn validate(self) -> Result<(), GpuError> {
        if !self.constant.is_finite() || !self.slope.is_finite() { return Err(invalid("non-finite raster depth bias")); }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ShaderEntry<'a, S> { pub module: &'a S, pub entry: &'a str }

#[derive(Clone, Copy, Debug)]
pub struct RenderPipelineDescriptor<'a, S, L> {
    pub vertex: ShaderEntry<'a, S>,
    pub fragment: Option<ShaderEntry<'a, S>>,
    pub bind_group_layouts: &'a [&'a L],
    pub vertex_buffers: &'a [VertexBufferLayout<'a>],
    pub topology: PrimitiveTopology,
    pub front_face: FrontFace,
    pub cull: CullMode,
    pub depth: Option<DepthState>,
    pub colors: &'a [ColorTargetState],
    pub samples: u32,
}

impl<S, L> RenderPipelineDescriptor<'_, S, L> {
    pub fn validate(&self) -> Result<(), GpuError> {
        validate_entry(self.vertex.entry)?;
        if let Some(fragment) = &self.fragment { validate_entry(fragment.entry)?; }
        if !self.colors.is_empty() && self.fragment.is_none() {
            return Err(invalid("color pipeline requires fragment stage"));
        }
        if self.colors.is_empty() && self.depth.is_none() {
            return Err(invalid("pipeline has no color or depth attachment"));
        }
        if !matches!(self.samples, 1 | 2 | 4 | 8) {
            return Err(invalid("unsupported pipeline sample count"));
        }
        if self.colors.iter().any(|target| target.format.is_depth() || target.write_mask & !0xf != 0)
            || self.depth.is_some_and(|depth| !depth.format.is_depth()) {
            return Err(invalid("pipeline color/depth format mismatch"));
        }
        let mut locations = BTreeSet::new();
        for layout in self.vertex_buffers {
            layout.validate()?;
            for attribute in layout.attributes {
                if !locations.insert(attribute.location) {
                    return Err(invalid("duplicate attribute location across vertex buffers"));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ComputePipelineDescriptor<'a, S, L> {
    pub shader: ShaderEntry<'a, S>,
    pub bind_group_layouts: &'a [&'a L],
}

impl<S, L> ComputePipelineDescriptor<'_, S, L> {
    pub fn validate(&self) -> Result<(), GpuError> { validate_entry(self.shader.entry) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LoadOp<T> { Load, Clear(T), DontCare }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreOp { Store, DontCare }

#[derive(Clone, Copy, Debug)]
pub struct ColorAttachment<'a, T> {
    pub view: &'a T,
    pub resolve: Option<&'a T>,
    pub load: LoadOp<[f32; 4]>,
    pub store: StoreOp,
}

#[derive(Clone, Copy, Debug)]
pub struct DepthAttachment<'a, T> {
    pub view: &'a T,
    pub load: LoadOp<f32>,
    pub store: StoreOp,
}

#[derive(Clone, Copy, Debug)]
pub struct RenderPassDescriptor<'a, T> {
    pub extent: Extent2d,
    pub colors: &'a [ColorAttachment<'a, T>],
    pub depth: Option<DepthAttachment<'a, T>>,
}

impl<T> RenderPassDescriptor<'_, T> {
    pub fn validate(&self) -> Result<(), GpuError> {
        if self.colors.is_empty() && self.depth.is_none() {
            return Err(invalid("render pass has no attachments"));
        }
        for attachment in self.colors {
            if matches!(attachment.load, LoadOp::Clear(color) if color.iter().any(|v| !v.is_finite())) {
                return Err(invalid("render clear color must be finite"));
            }
        }
        if self.depth.as_ref().is_some_and(|depth| matches!(depth.load, LoadOp::Clear(value)
            if !value.is_finite() || !(0.0..=1.0).contains(&value))) {
            return Err(invalid("depth clear outside normalized range"));
        }
        Ok(())
    }
}

/// Metadata for a single color/depth attachment view. The native owner is
/// passed separately to the actual render pass.
#[derive(Clone, Copy, Debug)]
pub struct AttachmentMetadata { pub texture: TextureDescriptor, pub view: TextureViewDescriptor }

impl AttachmentMetadata {
    pub fn validate(self, extent: Extent2d, format: TextureFormat, samples: u32) -> Result<(), GpuError> {
        self.view.validate(self.texture)?;
        if self.texture.format() != format || self.texture.samples() != samples
            || self.view.mip_count != 1 || !self.texture.usage().contains(TextureUsage::RENDER_ATTACHMENT)
            || self.texture.extent().mip(self.view.base_mip)? != extent {
            return Err(invalid("attachment extent, format, usage or sample mismatch"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ColorAttachmentMetadata {
    pub target: AttachmentMetadata,
    pub resolve: Option<AttachmentMetadata>,
}

/// Validate compatibility of a color/depth pass with its pipeline targets.
/// Does not imply native resolve or format-feature availability.
pub fn validate_attachment_metadata(
    extent: Extent2d, samples: u32, targets: &[ColorTargetState], depth_state: Option<DepthState>,
    colors: &[ColorAttachmentMetadata], depth: Option<AttachmentMetadata>,
) -> Result<(), GpuError> {
    if colors.len() != targets.len() || depth.is_some() != depth_state.is_some()
        || !matches!(samples, 1 | 2 | 4 | 8) {
        return Err(invalid("pipeline and pass attachment count/sample mismatch"));
    }
    for (color, target) in colors.iter().zip(targets) {
        if target.format.is_depth() { return Err(invalid("color target uses depth format")); }
        color.target.validate(extent, target.format, samples)?;
        if let Some(resolve) = color.resolve {
            if samples == 1 { return Err(invalid("single-sample attachment cannot resolve")); }
            resolve.validate(extent, target.format, 1)?;
        }
    }
    if let (Some(depth), Some(state)) = (depth, depth_state) {
        if !state.format.is_depth() { return Err(invalid("depth target uses color format")); }
        depth.validate(extent, state.format, samples)?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport { pub x: f32, pub y: f32, pub width: f32, pub height: f32, pub min_depth: f32, pub max_depth: f32 }

impl Viewport {
    pub fn validate(self) -> Result<(), GpuError> {
        if [self.x, self.y, self.width, self.height, self.min_depth, self.max_depth].into_iter().any(|v| !v.is_finite())
            || self.width <= 0.0 || self.height <= 0.0 || self.min_depth < 0.0
            || self.max_depth > 1.0 || self.min_depth > self.max_depth {
            return Err(invalid("invalid viewport"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scissor { pub x: u32, pub y: u32, pub extent: Extent2d }

impl Scissor {
    pub fn validate(self, target: Extent2d) -> Result<(), GpuError> {
        let right = self.x.checked_add(self.extent.width()).ok_or(GpuError::SizeOverflow)?;
        let bottom = self.y.checked_add(self.extent.height()).ok_or(GpuError::SizeOverflow)?;
        if right > target.width() || bottom > target.height() { return Err(invalid("scissor exceeds target")); }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawRange { pub first: u32, pub count: u32 }

impl DrawRange {
    pub fn validate(self) -> Result<(), GpuError> {
        if self.count == 0 { return Err(invalid("empty draw range")); }
        self.first.checked_add(self.count).ok_or(GpuError::SizeOverflow)?;
        Ok(())
    }
}

/// A generic encoder owns recorded native command state, retaining resources
/// used by any pending submission. Implementations must reject mismatched
/// device identities, invalid states, hazards and out-of-range resource use.
pub trait CommandEncoder {
    type Buffer;
    type View;
    type Pipeline;
    type ComputePipeline;
    type BindGroup;
    type CommandBuffer;

    fn begin_render_pass(&mut self, descriptor: &RenderPassDescriptor<'_, Self::View>) -> Result<(), GpuError>;
    fn set_render_pipeline(&mut self, pipeline: &Self::Pipeline) -> Result<(), GpuError>;
    fn set_bind_group(&mut self, index: u32, group: &Self::BindGroup) -> Result<(), GpuError>;
    fn set_vertex_buffer(&mut self, slot: u32, buffer: &Self::Buffer, offset: u64) -> Result<(), GpuError>;
    fn set_index_buffer(&mut self, buffer: &Self::Buffer, offset: u64, format: IndexFormat) -> Result<(), GpuError>;
    fn set_viewport(&mut self, viewport: Viewport) -> Result<(), GpuError>;
    fn set_scissor(&mut self, scissor: Scissor) -> Result<(), GpuError>;
    fn draw(&mut self, vertices: DrawRange, instances: DrawRange) -> Result<(), GpuError>;
    fn draw_indexed(&mut self, indices: DrawRange, base_vertex: i32, instances: DrawRange) -> Result<(), GpuError>;
    fn end_render_pass(&mut self) -> Result<(), GpuError>;
    fn begin_compute_pass(&mut self) -> Result<(), GpuError>;
    fn set_compute_pipeline(&mut self, pipeline: &Self::ComputePipeline) -> Result<(), GpuError>;
    fn dispatch(&mut self, groups: [u32; 3]) -> Result<(), GpuError>;
    fn end_compute_pass(&mut self) -> Result<(), GpuError>;
    fn copy_buffer(&mut self, source: &Self::Buffer, source_offset: u64, destination: &Self::Buffer, destination_offset: u64, size: u64) -> Result<(), GpuError>;
    fn copy_buffer_to_texture(&mut self, buffer: &Self::Buffer, texture: &Self::View, layout: crate::TextureCopyLayout) -> Result<(), GpuError>;
    fn copy_texture_to_buffer(&mut self, texture: &Self::View, buffer: &Self::Buffer, layout: crate::TextureCopyLayout) -> Result<(), GpuError>;
    fn finish(self) -> Result<Self::CommandBuffer, GpuError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceLimits {
    pub max_texture_2d_extent: u32,
    pub max_buffer_bytes: u64,
    pub max_vertex_bindings: u32,
    pub max_vertex_attributes: u32,
    pub max_color_attachments: u32,
    pub max_bind_groups: u32,
    pub max_compute_groups: [u32; 3],
    pub uniform_offset_alignment: u64,
    pub storage_offset_alignment: u64,
}

impl DeviceLimits {
    pub fn validate_buffer(self, descriptor: BufferDescriptor) -> Result<(), GpuError> {
        if descriptor.size() > self.max_buffer_bytes { return Err(invalid("buffer exceeds device limit")); }
        Ok(())
    }
    pub fn validate_texture(self, descriptor: TextureDescriptor) -> Result<(), GpuError> {
        if descriptor.extent().width() > self.max_texture_2d_extent || descriptor.extent().height() > self.max_texture_2d_extent {
            return Err(invalid("texture exceeds device 2D extent limit"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceFeatures {
    pub sampler_anisotropy: bool,
    pub multisample_counts: u8,
    pub compute: bool,
    pub depth_sampling: bool,
    pub presentation: bool,
}

/// Generic native device contract. Resources are opaque safe values, not
/// Vulkan/Metal handles. Backend implementations are responsible for resource
/// retention until completed submissions retire. Fixed probes are currently
/// implemented; this general contract has no pretend native adapter.
pub trait Device {
    type Buffer;
    type Texture;
    type View;
    type Sampler;
    type Shader;
    type BindGroupLayout;
    type BindGroup;
    type Pipeline;
    type ComputePipeline;
    type CommandBuffer;
    type Submission;
    type Encoder: CommandEncoder<Buffer=Self::Buffer, View=Self::View, Pipeline=Self::Pipeline,
        ComputePipeline=Self::ComputePipeline, BindGroup=Self::BindGroup, CommandBuffer=Self::CommandBuffer>;

    fn backend(&self) -> Backend;
    fn limits(&self) -> DeviceLimits;
    fn features(&self) -> DeviceFeatures;
    fn create_buffer(&self, descriptor: BufferDescriptor) -> Result<Self::Buffer, GpuError>;
    fn write_buffer(&self, buffer: &Self::Buffer, offset: u64, bytes: &[u8]) -> Result<(), GpuError>;
    fn read_buffer(&self, buffer: &Self::Buffer, offset: u64, output: &mut [u8]) -> Result<(), GpuError>;
    fn create_texture(&self, descriptor: TextureDescriptor) -> Result<Self::Texture, GpuError>;
    fn create_texture_view(&self, texture: &Self::Texture, descriptor: TextureViewDescriptor) -> Result<Self::View, GpuError>;
    fn create_sampler(&self, descriptor: SamplerDescriptor) -> Result<Self::Sampler, GpuError>;
    fn create_shader(&self, source: ShaderSource<'_>) -> Result<Self::Shader, GpuError>;
    fn create_bind_group_layout(&self, descriptor: BindGroupLayoutDescriptor<'_>) -> Result<Self::BindGroupLayout, GpuError>;
    fn create_bind_group(&self, layout: &Self::BindGroupLayout, entries: &[BindGroupEntry<'_, Self::Buffer, Self::View, Self::Sampler>]) -> Result<Self::BindGroup, GpuError>;
    fn create_render_pipeline(&self, descriptor: &RenderPipelineDescriptor<'_, Self::Shader, Self::BindGroupLayout>) -> Result<Self::Pipeline, GpuError>;
    fn create_compute_pipeline(&self, descriptor: &ComputePipelineDescriptor<'_, Self::Shader, Self::BindGroupLayout>) -> Result<Self::ComputePipeline, GpuError>;
    fn create_encoder(&self) -> Result<Self::Encoder, GpuError>;
    fn submit(&self, commands: Vec<Self::CommandBuffer>) -> Result<Self::Submission, GpuError>;
    fn wait(&self, submission: &Self::Submission) -> Result<(), GpuError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentMode { Fifo, Mailbox, Immediate }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaMode { Opaque, Premultiplied }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceConfiguration {
    pub extent: Extent2d,
    pub format: TextureFormat,
    pub present_mode: PresentMode,
    pub alpha: AlphaMode,
}

impl SurfaceConfiguration {
    pub fn validate(self) -> Result<(), GpuError> {
        if self.format.is_depth() { return Err(invalid("surface requires color format")); }
        Ok(())
    }
}

/// A bounded snapshot of the supported presentation subset. Vulkan reports
/// the current image extent; Metal leaves the app-owned layer size to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurfaceSupport {
    pub extent: Option<Extent2d>,
    pub formats: Vec<TextureFormat>,
    pub present_modes: Vec<PresentMode>,
    pub alpha_modes: Vec<AlphaMode>,
}
impl SurfaceSupport {
    /// Choose a supported ordinary SDR configuration, preferring linear BGRA8,
    /// FIFO and opaque. No unsupported format or mode is silently substituted.
    pub fn preferred(&self, app_extent: Extent2d) -> Result<SurfaceConfiguration, SurfaceError> {
        let format = [TextureFormat::Bgra8Unorm, TextureFormat::Rgba8Unorm, TextureFormat::Bgra8Srgb, TextureFormat::Rgba8Srgb]
            .into_iter().find(|format| self.formats.contains(format)).ok_or(SurfaceError::Unavailable)?;
        let present_mode = [PresentMode::Fifo, PresentMode::Mailbox, PresentMode::Immediate]
            .into_iter().find(|mode| self.present_modes.contains(mode)).ok_or(SurfaceError::Unavailable)?;
        let alpha = [AlphaMode::Opaque, AlphaMode::Premultiplied]
            .into_iter().find(|mode| self.alpha_modes.contains(mode)).ok_or(SurfaceError::Unavailable)?;
        Ok(SurfaceConfiguration { extent: self.extent.unwrap_or(app_extent), format, present_mode, alpha })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceError { Lost, Outdated, Timeout, Unavailable, Device(GpuError) }

/// Presentation contract. Platform bindings must establish a live, owned
/// platform surface before providing this safe interface. No arbitrary raw
/// window pointer can be supplied to the generic contract.
pub trait Surface {
    type Frame;
    type View;
    fn support(&self) -> Result<SurfaceSupport, SurfaceError> { Err(SurfaceError::Unavailable) }
    fn configure(&mut self, configuration: SurfaceConfiguration) -> Result<(), SurfaceError>;
    /// Retire current presentation resources without destroying the window lease.
    fn suspend(&mut self) {}
    fn acquire(&mut self) -> Result<Self::Frame, SurfaceError>;
    fn view<'a>(&self, frame: &'a Self::Frame) -> &'a Self::View;
    fn present(&mut self, frame: Self::Frame) -> Result<(), SurfaceError>;
    fn discard(&mut self, frame: Self::Frame);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerPreference { Default, LowPower, HighPerformance }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceRequest { pub preference: PowerPreference, pub require_presentation: bool }

pub trait BackendProvider {
    type Device: Device;
    fn backend(&self) -> Backend;
    fn request_device(&self, request: DeviceRequest) -> Result<Self::Device, GpuError>;
}

/// A platform-specific implementation provides its own valid window lease
/// type (for example a Win32, Android or CAMetalLayer owner). The generic API
/// never takes an arbitrary integer or pointer as a native window handle.
pub trait SurfaceProvider: BackendProvider {
    type WindowLease;
    type Surface: Surface<View=<Self::Device as Device>::View>;
    fn create_surface(&self, device: &Self::Device, window: &Self::WindowLease) -> Result<Self::Surface, SurfaceError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_bounds() {
        let mut sampler = SamplerDescriptor::default();
        assert!(sampler.validate().is_ok());
        sampler.max_lod = f32::NAN;
        assert!(sampler.validate().is_err());
        let extent = Extent2d::new(8, 8).unwrap();
        let texture = TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm, 4, 1, crate::TextureUsage::SAMPLED).unwrap();
        assert!(TextureViewDescriptor { base_mip: 1, mip_count: 3, aspect: TextureAspect::Color }.validate(texture).is_ok());
        assert!(TextureViewDescriptor { base_mip: 4, mip_count: 1, aspect: TextureAspect::Color }.validate(texture).is_err());
        assert!(DrawRange { first: u32::MAX, count: 1 }.validate().is_err());
        let scissor = Scissor { x: 1, y: 0, extent };
        assert!(scissor.validate(extent).is_err());
    }

    #[test]
    fn shader_structural_validation() {
        let (vertex, fragment) = crate::triangle_shader_words();
        assert!(ShaderSource::SpirV(&vertex).validate_structure().is_ok());
        assert!(ShaderSource::SpirV(&fragment).validate_structure().is_ok());
        let truncated = &vertex[..vertex.len() - 2];
        assert!(ShaderSource::SpirV(truncated).validate_structure().is_ok()); // structure, not semantics
        assert!(ShaderSource::Metal(crate::TRIANGLE_METAL_SOURCE).validate_structure().is_ok());
        assert!(ShaderSource::Metal("void\0").validate_structure().is_err());
    }
}
