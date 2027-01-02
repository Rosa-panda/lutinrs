//! Validated ordinary color graph rendering plan shared by native backends.
//! Initial paths use one single-sample color attachment with typed uniform,
//! sampled image and sampler bindings. Depth targets are a separate extension.
use crate::{BufferDescriptor, BufferUsage, Extent2d, GpuError, TextureDescriptor, TextureUsage};
use crate::api::{ColorTargetState, CullMode, DrawRange, FrontFace, IndexFormat, PrimitiveTopology, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode, ShaderStages, TextureViewDescriptor, DepthState, DepthBias, StencilState};
use crate::shader::{FragmentShader, ShaderBinding, ValueKind, VertexShader, validate_link};
use std::collections::BTreeMap;
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows"))]
use std::rc::Rc;

#[derive(Clone, Copy)]
pub struct GraphRenderDescriptor<'a> {
    pub vertex: &'a VertexShader,
    pub fragment: &'a FragmentShader,
    pub vertex_buffers: &'a [VertexBufferLayout<'a>],
    pub color: ColorTargetState,
    pub second_color: Option<ColorTargetState>,
    /// Additional contiguous color locations 2 and 3 (zero to two).
    pub additional_colors: &'a [ColorTargetState],
    pub blend_constant: [f32; 4],
    pub alpha_to_coverage: bool,
    pub depth: Option<DepthState>,
    pub depth_bias: Option<DepthBias>,
    pub stencil: Option<StencilState>,
    pub samples: u32,
    /// Load the previous initialized color mip rather than clearing it.
    pub preserve_color: bool,
    /// Load the previous initialized depth mip rather than clearing it.
    pub preserve_depth: bool,
    pub topology: PrimitiveTopology,
    pub front_face: FrontFace,
    pub cull: CullMode,
}

/// Single-sample depth-only shadow/depth pass with a typed vertex graph.
#[derive(Clone, Copy)]
pub struct GraphDepthDescriptor<'a> {
    pub vertex: &'a VertexShader,
    pub vertex_buffers: &'a [VertexBufferLayout<'a>],
    pub depth: DepthState,
    pub depth_bias: Option<DepthBias>,
    pub stencil: Option<StencilState>,
    pub preserve_depth: bool,
    pub topology: PrimitiveTopology,
    pub front_face: FrontFace,
    pub cull: CullMode,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OwnedVertexLayout {
    pub stride: u32,
    pub step: VertexStepMode,
    pub attributes: Vec<VertexAttribute>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderBindingPlan { pub shader: ShaderBinding, pub visibility: ShaderStages }

#[derive(Clone, Debug, PartialEq)]
pub struct RenderPlan {
    pub(crate) vertex_buffers: Vec<OwnedVertexLayout>,
    pub(crate) color: ColorTargetState,
    pub(crate) second_color: Option<ColorTargetState>,
    additional_colors: Vec<ColorTargetState>,
    blend_constant: [f32; 4],
    logic_operation:Option<crate::api::LogicOperation>,
    retain_multisample_color:bool,
    sample_mask:Option<u32>,
    multisample_raster:crate::api::MultisampleRasterOptions,
    sample_index:bool,
    sample_shading_required:bool,
    alpha_to_coverage: bool,
    pub(crate) depth: Option<DepthState>,
    depth_bias: Option<DepthBias>,
    depth_raster_options:crate::api::DepthRasterOptions,
    stencil: Option<StencilState>,
    samples: u32,
    preserve_color: bool,
    preserve_depth: bool,
    depth_only: bool,
    pub(crate) topology: PrimitiveTopology,
    polygon_mode: crate::api::PolygonMode,
    primitive_restart: bool,
    point_size: Option<u8>,
    pub(crate) front_face: FrontFace,
    pub(crate) cull: CullMode,
    pub(crate) bindings: Vec<RenderBindingPlan>,
}

fn invalid(reason: &'static str) -> GpuError { GpuError::InvalidDescriptor(reason) }

fn attribute_kind(format: VertexFormat) -> (ValueKind, bool,bool) {
    match format {
        VertexFormat::Float32 => (ValueKind::Scalar, false,false),
        VertexFormat::Float32x2 | VertexFormat::Float16x2 | VertexFormat::Unorm8x2 | VertexFormat::Snorm8x2 | VertexFormat::Unorm16x2 | VertexFormat::Snorm16x2 => (ValueKind::Vec2, false,false),
        VertexFormat::Float32x3|VertexFormat::Float16x3|VertexFormat::Unorm8x3|VertexFormat::Snorm8x3|VertexFormat::Unorm16x3|VertexFormat::Snorm16x3 => (ValueKind::Vec3, false,false),
        VertexFormat::Float32x4 | VertexFormat::Float16x4 | VertexFormat::Unorm8x4 | VertexFormat::Snorm8x4 | VertexFormat::Unorm16x4 | VertexFormat::Snorm16x4 => (ValueKind::Vec4, false,false),
        VertexFormat::Uint32 => (ValueKind::Scalar, true,false),
        VertexFormat::Uint32x2 | VertexFormat::Uint8x2 | VertexFormat::Uint16x2 => (ValueKind::Vec2, true,false),
        VertexFormat::Uint32x3|VertexFormat::Uint8x3|VertexFormat::Uint16x3=>(ValueKind::Vec3,true,false),
        VertexFormat::Uint32x4 | VertexFormat::Uint8x4 | VertexFormat::Uint16x4 => (ValueKind::Vec4, true,false),
        VertexFormat::Sint32=>(ValueKind::Scalar,false,true),VertexFormat::Sint32x2|VertexFormat::Sint8x2|VertexFormat::Sint16x2=>(ValueKind::Vec2,false,true),VertexFormat::Sint32x3|VertexFormat::Sint8x3|VertexFormat::Sint16x3=>(ValueKind::Vec3,false,true),VertexFormat::Sint32x4|VertexFormat::Sint8x4|VertexFormat::Sint16x4=>(ValueKind::Vec4,false,true),
    }
}

impl GraphRenderDescriptor<'_> {
    pub fn validate(self) -> Result<RenderPlan, GpuError> { self.validate_for_depth(false) }

    pub(crate) fn validate_for_depth(self, depth_only: bool) -> Result<RenderPlan, GpuError> {
        validate_link(self.vertex, self.fragment)?;
        if self.fragment.writes_depth() && (self.depth.is_none_or(|depth| !depth.write) || self.samples != 1 || self.depth_bias.is_some()) {
            return Err(invalid("custom fragment depth requires a writable single-sample depth attachment and no depth bias"));
        }
        if self.fragment.coverage_samples().is_some_and(|samples|u32::from(samples)!=self.samples||self.alpha_to_coverage){return Err(invalid("fragment coverage mask sample count mismatch or simultaneous alpha-to-coverage"));}
        if self.fragment.requires_sample_shading()&&!matches!(self.samples,2|4|8){return Err(invalid("fragment sample shading requires multisample rasterization"));}
        if self.fragment.uses_point_coordinates() && self.topology != PrimitiveTopology::PointList {
            return Err(invalid("point-coordinate fragment shader requires point-list topology"));
        }
        if self.blend_constant.iter().any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
            || self.alpha_to_coverage && self.samples == 1 {
            return Err(invalid("invalid blend constant or alpha-to-coverage sample count"));
        }
        let required_colors = if depth_only && self.fragment.color_outputs() == 0 {
            if self.depth.is_none_or(|depth| !depth.write) || self.second_color.is_some() || !self.additional_colors.is_empty() || self.stencil.is_some()
                || self.samples!=1&&self.depth.is_none_or(|depth|!matches!(depth.format,crate::TextureFormat::Depth16Unorm|crate::TextureFormat::Depth32Float)) {
                return Err(invalid("depth cutoff requires one writable pure-depth attachment without stencil"));
            }
            0
        } else { 1 + usize::from(self.second_color.is_some()) + self.additional_colors.len() };
        if self.additional_colors.len() > 2 || !self.additional_colors.is_empty() && self.second_color.is_none()
            || usize::from(self.fragment.color_outputs()) != required_colors {
            return Err(invalid("fragment outputs and contiguous color attachment count mismatch"));
        }
        let dual_source=self.color.blend.is_some_and(crate::api::BlendState::uses_dual_source)||self.second_color.iter().chain(self.additional_colors).any(|state|state.blend.is_some_and(crate::api::BlendState::uses_dual_source));
        if dual_source!=self.fragment.dual_source()||dual_source&&(depth_only||required_colors!=1||self.samples!=1){return Err(invalid("dual-source fragment and secondary blend factors require one matching single-sample color attachment"));}
        if self.second_color.iter().chain(self.additional_colors).any(|state| state.format.is_depth() || state.write_mask & !0xf != 0) {
            return Err(invalid("multiple color attachments require valid formats and write masks"));
        }
        if std::iter::once(&self.color).chain(self.second_color.iter()).chain(self.additional_colors).filter_map(|state|state.blend).any(|blend|blend.color.destination==crate::api::BlendFactor::SrcAlphaSaturated||blend.alpha.source==crate::api::BlendFactor::SrcAlphaSaturated||blend.alpha.destination==crate::api::BlendFactor::SrcAlphaSaturated){return Err(invalid("source alpha saturation is admitted as RGB source factor only"));}
        let mut bindings = BTreeMap::<u8, RenderBindingPlan>::new();
        for (visibility, source) in [(ShaderStages::VERTEX, self.vertex.bindings()), (ShaderStages::FRAGMENT, self.fragment.bindings())] {
            for shader in source {
                if shader.metal_index().is_none() { return Err(invalid("shader binding outside portable index limits")); }
                if let Some(previous) = bindings.get_mut(&shader.binding) {
                    if previous.shader.kind != shader.kind { return Err(invalid("shader binding type conflict")); }
                    previous.visibility = previous.visibility | visibility;
                    previous.shader.minimum_layers = previous.shader.minimum_layers.max(shader.minimum_layers);
                    previous.shader.minimum_query_mips = previous.shader.minimum_query_mips.max(shader.minimum_query_mips);
                    for (current, required) in previous.shader.fetch_minimum.iter_mut().zip(shader.fetch_minimum) { *current = (*current).max(required); }
                } else {
                    bindings.insert(shader.binding, RenderBindingPlan { shader: *shader, visibility });
                }
            }
        }
        if self.vertex.varyings().iter().any(|v| v.location >= 16)
            || self.fragment.inputs().iter().any(|v| v.location >= 16) {
            return Err(invalid("graph varying locations exceed portable 16-slot baseline"));
        }
        if self.topology == PrimitiveTopology::PointList && self.vertex.point_size().is_none() || self.topology != PrimitiveTopology::PointList && self.vertex.point_size().is_some_and(|size| size > 1) {
            return Err(invalid("point topology requires vertex_points one-pixel point size"));
        }
        if self.preserve_color && self.samples != 1 || self.preserve_depth && self.depth.is_none() {
            return Err(invalid("unsupported graph attachment load policy"));
        }
        if !matches!(self.samples, 1 | 2 | 4 | 8) { return Err(invalid("unsupported graph sample count")); }
        if self.depth.is_some_and(|depth| depth.format.has_stencil()) != self.stencil.is_some() || self.stencil.is_some() && self.samples != 1 {
            return Err(invalid("stencil state requires single-sample depth-stencil format"));
        }
        if let Some(bias) = self.depth_bias {
            bias.validate()?;
            if self.depth.is_none() { return Err(invalid("depth bias requires a depth attachment")); }
        }
        if self.color.format.is_depth() || self.color.write_mask & !0xf != 0
            || self.depth.is_some_and(|depth| !depth.format.is_depth()) {
            return Err(invalid("invalid graph color target"));
        }
        // Metal graph uniforms reserve buffer slots >=8; preserve that portable
        // convention even before uniform descriptor execution is connected.
        if self.vertex_buffers.len() > 8 { return Err(invalid("graph vertex buffer slot limit")); }
        let mut attributes = BTreeMap::new();
        let mut layouts = Vec::with_capacity(self.vertex_buffers.len());
        for layout in self.vertex_buffers {
            layout.validate()?;
            if layout.stride > 2048 { return Err(invalid("vertex stride exceeds portable limit")); }
            for attribute in layout.attributes {
                let kind = attribute_kind(attribute.format);
                if attribute.location >= 16 || attributes.insert(attribute.location, kind).is_some() {
                    return Err(invalid("duplicate or out-of-range graph vertex attribute"));
                }
            }
            layouts.push(OwnedVertexLayout { stride: layout.stride, step: layout.step, attributes: layout.attributes.to_vec() });
        }
        for input in self.vertex.inputs() {
            if attributes.get(&u32::from(input.location)) != Some(&(input.kind, input.unsigned_input,input.signed_input)) {
                return Err(invalid("vertex layout does not provide required typed graph input"));
            }
        }
        Ok(RenderPlan { vertex_buffers: layouts, color: self.color, second_color: self.second_color, additional_colors: self.additional_colors.to_vec(), blend_constant: self.blend_constant,logic_operation:None,retain_multisample_color:false,sample_mask:None,multisample_raster:crate::api::MultisampleRasterOptions::default(),sample_index:self.fragment.uses_sample_index(),sample_shading_required:self.fragment.requires_sample_shading(), alpha_to_coverage: self.alpha_to_coverage, depth: self.depth, depth_bias: self.depth_bias,depth_raster_options:crate::api::DepthRasterOptions::default(), stencil: self.stencil, samples: self.samples, preserve_color: self.preserve_color, preserve_depth: self.preserve_depth, depth_only: false, topology: self.topology, polygon_mode: crate::api::PolygonMode::Fill, primitive_restart: false, point_size: self.vertex.point_size(),
            front_face: self.front_face, cull: self.cull, bindings: bindings.into_values().collect() })
    }
}

impl RenderPlan {
    pub fn vertex_buffer_count(&self) -> usize { self.vertex_buffers.len() }
    pub const fn depth_raster_options(&self)->crate::api::DepthRasterOptions{self.depth_raster_options}
    pub(crate) fn set_depth_raster_options(&mut self,options:crate::api::DepthRasterOptions)->Result<(),GpuError>{
        if !options.bias_clamp.is_finite()||options.bounds.is_some_and(|[min,max]|!min.is_finite()||!max.is_finite()||min<0.||max>1.||min>max)||options.bias_clamp!=0.&&(self.depth_bias.is_none()||!matches!(self.topology,PrimitiveTopology::TriangleList|PrimitiveTopology::TriangleStrip))||(options.clamp_depth||options.bounds.is_some()||options.bias_clamp!=0.)&&self.depth.is_none(){return Err(invalid("invalid native depth raster options or missing depth attachment/bias"));}
        self.depth_raster_options=options;Ok(())
    }
    /// Static native raster mask; bit i controls actual sample i.
    pub(crate) fn set_sample_mask(&mut self,mask:Option<u32>)->Result<(),GpuError>{
        if mask.is_some_and(|mask|!matches!(self.samples,2|4|8)||mask&!((1u32<<self.samples)-1)!=0){return Err(invalid("sample mask exceeds multisample count"));}
        self.sample_mask=mask;Ok(())
    }
    pub const fn sample_mask(&self)->Option<u32>{self.sample_mask}
    pub(crate) fn set_multisample_raster(&mut self,options:crate::api::MultisampleRasterOptions)->Result<(),GpuError>{
        if (options.alpha_to_one||options.minimum_sample_shading.is_some())&&(!matches!(self.samples,2|4|8)||self.uses_dual_source_blend()||options.alpha_to_one&&self.depth_only){return Err(invalid("additional MSAA options require ordinary multisample rasterization; alpha-to-one needs color"));}
        if options.minimum_sample_shading.is_some_and(|value|!value.is_finite()||!(0.0..=1.0).contains(&value)){return Err(invalid("minimum sample shading outside finite 0..1"));}
        self.multisample_raster=options;Ok(())
    }
    pub const fn multisample_raster(&self)->crate::api::MultisampleRasterOptions{self.multisample_raster}
    pub const fn uses_sample_index(&self)->bool{self.sample_index}
    pub const fn requires_sample_shading(&self)->bool{self.sample_shading_required}

    pub const fn retain_multisample_color(&self)->bool{self.retain_multisample_color}
    pub(crate) fn set_retain_multisample_color(&mut self,retain:bool)->Result<(),GpuError>{
        if retain&&(self.depth_only||self.samples<=1){return Err(invalid("retaining multisample color requires a multisample color pipeline"));}
        self.retain_multisample_color=retain;Ok(())
    }
    pub const fn logic_operation(&self)->Option<crate::api::LogicOperation>{self.logic_operation}
    pub(crate) fn set_logic_operation(&mut self,operation:crate::api::LogicOperation)->Result<(),GpuError>{
        use crate::TextureFormat;
        if self.depth_only||self.samples!=1||self.uses_dual_source_blend()||self.colors().any(|color|color.blend.is_some()||!matches!(color.format,TextureFormat::R8Unorm|TextureFormat::Rg8Unorm|TextureFormat::Rgba8Unorm|TextureFormat::Bgra8Unorm|TextureFormat::R16Unorm|TextureFormat::Rg16Unorm|TextureFormat::Rgba16Unorm)) {return Err(invalid("native logic operation requires single-sample linear UNORM color without blending"));}
        self.logic_operation=Some(operation);Ok(())
    }
    pub fn uses_dual_source_blend(&self)->bool{!self.depth_only&&self.color.blend.is_some_and(crate::api::BlendState::uses_dual_source)}
    pub const fn color(&self) -> Option<ColorTargetState> { if self.depth_only { None } else { Some(self.color) } }
    pub const fn second_color(&self) -> Option<ColorTargetState> { self.second_color }
    pub fn additional_colors(&self) -> &[ColorTargetState] { &self.additional_colors }
    pub fn colors(&self) -> impl Iterator<Item = ColorTargetState> + '_ { self.color().into_iter().chain(self.second_color).chain(self.additional_colors.iter().copied()) }
    pub const fn blend_constant(&self) -> [f32; 4] { self.blend_constant }
    pub const fn alpha_to_coverage(&self) -> bool { self.alpha_to_coverage }
    pub const fn depth(&self) -> Option<DepthState> { self.depth }
    pub const fn depth_bias(&self) -> Option<DepthBias> { self.depth_bias }
    pub const fn stencil(&self) -> Option<StencilState> { self.stencil }
    pub const fn samples(&self) -> u32 { self.samples }
    pub const fn preserve_color(&self) -> bool { self.preserve_color }
    pub const fn preserve_depth(&self) -> bool { self.preserve_depth }
    pub const fn is_depth_only(&self) -> bool { self.depth_only }
    pub(crate) fn mark_depth_only(&mut self) { self.depth_only = true; }
    pub const fn topology(&self) -> PrimitiveTopology { self.topology }
    pub const fn polygon_mode(&self) -> crate::api::PolygonMode { self.polygon_mode }
    pub const fn primitive_restart(&self) -> bool { self.primitive_restart }
    pub(crate) fn set_primitive_restart(&mut self, enabled: bool) -> Result<(), GpuError> {
        if enabled && !matches!(self.topology, PrimitiveTopology::LineStrip | PrimitiveTopology::TriangleStrip) { return Err(invalid("primitive restart requires strip topology")); }
        self.primitive_restart = enabled;
        Ok(())
    }
    pub const fn point_size(&self) -> Option<u8> { self.point_size }
    pub(crate) fn set_polygon_mode(&mut self, mode: crate::api::PolygonMode) -> Result<(), GpuError> {
        if mode == crate::api::PolygonMode::Line && !matches!(self.topology, PrimitiveTopology::TriangleList | PrimitiveTopology::TriangleStrip) {
            return Err(invalid("wireframe polygon mode requires triangle topology"));
        }
        self.polygon_mode = mode;
        Ok(())
    }
    pub const fn front_face(&self) -> FrontFace { self.front_face }
    pub const fn cull_mode(&self) -> CullMode { self.cull }
    pub fn bindings(&self) -> &[RenderBindingPlan] { &self.bindings }
    pub fn binding(&self, index: u8) -> Option<RenderBindingPlan> { self.bindings.iter().find(|binding| binding.shader.binding == index).copied() }

    pub fn validate_target(&self, target: TextureDescriptor, mip: u32, clear: [f32; 4]) -> Result<Extent2d, GpuError> {
        if self.depth_only || target.format() != self.color.format || target.samples() != self.samples || mip >= target.mip_levels()
            || !target.usage().contains(TextureUsage::RENDER_ATTACHMENT)
            || clear.iter().any(|value| !value.is_finite()) {
            return Err(invalid("render target format/sample/mip/usage/clear mismatch"));
        }
        let extent = target.extent().mip(mip)?;
        if extent.width() > 4096 || extent.height() > 4096 {
            return Err(invalid("native graph target exceeds portable viewport baseline"));
        }
        Ok(extent)
    }

    pub fn validate_second_color(&self, texture: TextureDescriptor, mip: u32, clear: [f32; 4], extent: Extent2d) -> Result<(), GpuError> {
        self.validate_color_at(1, texture, mip, clear, extent)
    }

    pub fn validate_color_at(&self, slot: usize, texture: TextureDescriptor, mip: u32, clear: [f32; 4], extent: Extent2d) -> Result<(), GpuError> {
        let state = self.colors().nth(slot).ok_or(invalid("pipeline has no color at requested location"))?;
        if texture.format() != state.format || texture.samples() != self.samples || mip >= texture.mip_levels()
            || !texture.usage().contains(TextureUsage::RENDER_ATTACHMENT) || texture.extent().mip(mip)? != extent || clear.iter().any(|v| !v.is_finite()) {
            return Err(invalid("second color target format/sample/extent/usage/clear mismatch"));
        }
        Ok(())
    }

    pub fn validate_resolve(&self, target: TextureDescriptor, mip: u32, extent: Extent2d) -> Result<(), GpuError> {
        if self.samples == 1 || target.samples() != 1 || target.format() != self.color.format || mip >= target.mip_levels()
            || target.extent().mip(mip)? != extent || !target.usage().contains(TextureUsage::RENDER_ATTACHMENT) {
            return Err(invalid("resolve target extent/format/sample/usage mismatch"));
        }
        Ok(())
    }

    pub fn validate_second_resolve(&self, target: TextureDescriptor, mip: u32, extent: Extent2d) -> Result<(), GpuError> {
        self.validate_resolve_at(1, target, mip, extent)
    }

    pub fn validate_resolve_at(&self, slot: usize, target: TextureDescriptor, mip: u32, extent: Extent2d) -> Result<(), GpuError> {
        let state = self.colors().nth(slot).ok_or(invalid("pipeline has no color at requested location"))?;
        if self.samples == 1 || target.samples() != 1 || target.format() != state.format || mip >= target.mip_levels()
            || target.extent().mip(mip)? != extent || !target.usage().contains(TextureUsage::RENDER_ATTACHMENT) {
            return Err(invalid("second resolve target extent/format/sample/usage mismatch"));
        }
        Ok(())
    }

    pub fn validate_depth(&self, target: TextureDescriptor, mip: u32, clear: f32, extent: Extent2d) -> Result<(), GpuError> {
        let depth = self.depth.ok_or(invalid("pipeline has no depth attachment"))?;
        if target.format() != depth.format || target.samples() != self.samples || mip >= target.mip_levels()
            || !target.usage().contains(TextureUsage::RENDER_ATTACHMENT)
            || target.extent().mip(mip)? != extent || !clear.is_finite() || !(0.0..=1.0).contains(&clear) {
            return Err(invalid("depth target extent, format, sample, usage or clear mismatch"));
        }
        Ok(())
    }

    pub(crate) fn validate_vertex_range(&self, slot: usize, buffer: BufferDescriptor, offset: u64,
        maximum_vertex: u32, instances: DrawRange) -> Result<(), GpuError> {
        let layout = self.vertex_buffers.get(slot).ok_or(invalid("vertex buffer slot outside pipeline"))?;
        if !buffer.usage().contains(BufferUsage::VERTEX) || !offset.is_multiple_of(4) {
            return Err(invalid("vertex buffer usage or offset mismatch"));
        }
        instances.validate()?;
        let last = match layout.step {
            VertexStepMode::Vertex => maximum_vertex,
            VertexStepMode::Instance => instances.first.checked_add(instances.count - 1).ok_or(GpuError::SizeOverflow)?,
        };
        let last_attribute = layout.attributes.iter().map(|a| u64::from(a.offset) + u64::from(a.format.bytes()))
            .max().ok_or(invalid("empty vertex attributes"))?;
        let length = u64::from(last).checked_mul(u64::from(layout.stride))
            .and_then(|base| base.checked_add(last_attribute)).ok_or(GpuError::SizeOverflow)?;
        buffer.validate_range(offset, length)
    }
}

/// Portable clipped draw area; negative or overhanging viewport offsets are
/// deliberately outside this initial safe baseline. Scissor can further clip.
pub fn validate_draw_area(extent: Extent2d, viewport: Option<crate::api::Viewport>,
    scissor: Option<crate::api::Scissor>) -> Result<(crate::api::Viewport, crate::api::Scissor), GpuError> {
    use crate::api::{Viewport, Scissor};
    let viewport = viewport.unwrap_or(Viewport { x: 0.0, y: 0.0, width: extent.width() as f32,
        height: extent.height() as f32, min_depth: 0.0, max_depth: 1.0 });
    viewport.validate()?;
    if viewport.x < 0.0 || viewport.y < 0.0 || f64::from(viewport.x) + f64::from(viewport.width) > f64::from(extent.width())
        || f64::from(viewport.y) + f64::from(viewport.height) > f64::from(extent.height()) {
        return Err(invalid("viewport must fit graph target"));
    }
    let scissor = scissor.unwrap_or(Scissor { x: 0, y: 0, extent });
    scissor.validate(extent)?;
    Ok((viewport, scissor))
}

/// Validate the exact index byte range; native adapters must additionally
/// inspect index values or use a robust bounds-enforced drawing implementation.
pub fn index_byte_range(buffer: BufferDescriptor, offset: u64, format: IndexFormat, indices: DrawRange) -> Result<(u64, u64), GpuError> {
    indices.validate()?;
    let index_bytes = format.bytes();
    if !buffer.usage().contains(BufferUsage::INDEX) || !offset.is_multiple_of(index_bytes) {
        return Err(invalid("index buffer usage or alignment mismatch"));
    }
    let start = u64::from(indices.first).checked_mul(index_bytes)
        .and_then(|value| offset.checked_add(value)).ok_or(GpuError::SizeOverflow)?;
    let length = u64::from(indices.count).checked_mul(index_bytes).ok_or(GpuError::SizeOverflow)?;
    buffer.validate_range(start, length)?;
    Ok((start, length))
}

/// Checked maximum referenced vertex over a chunk of native-endian index bytes.
pub fn scan_index_chunk(bytes: &[u8], format: IndexFormat, base_vertex: i32) -> Result<u32, GpuError> {
    scan_index_chunk_mode(bytes, format, base_vertex, false, false)
}

/// Native validation distinguishes the fixed restart sentinel from a vertex.
/// Skip only if restart is actually enabled; Metal has a fixed sentinel so
/// its ordinary disabled-restart path explicitly rejects it instead of silently diverging.
pub(crate) fn scan_index_chunk_mode(bytes: &[u8], format: IndexFormat, base_vertex: i32, restart: bool, reject_sentinel: bool) -> Result<u32, GpuError> {
    fn apply(index: u32, base: i32) -> Result<u32, GpuError> {
        u32::try_from(i64::from(index) + i64::from(base)).map_err(|_| invalid("index plus base vertex outside nonnegative range"))
    }
    if bytes.is_empty() { return Err(invalid("empty index chunk")); }
    let mut max = 0;
    match format {
        IndexFormat::Uint16 => {
            let (indices, remainder) = bytes.as_chunks::<2>();
            if !remainder.is_empty() { return Err(invalid("partial u16 index")); }
            for word in indices {
                let index = u16::from_ne_bytes(*word);
                if index == u16::MAX {
                    if restart { continue; }
                    if reject_sentinel { return Err(invalid("fixed restart sentinel requires strip restart pipeline")); }
                }
                max = max.max(apply(u32::from(index), base_vertex)?);
            }
        }
        IndexFormat::Uint32 => {
            let (indices, remainder) = bytes.as_chunks::<4>();
            if !remainder.is_empty() { return Err(invalid("partial u32 index")); }
            for word in indices {
                let index = u32::from_ne_bytes(*word);
                if index == u32::MAX {
                    if restart { continue; }
                    if reject_sentinel { return Err(invalid("fixed restart sentinel requires strip restart pipeline")); }
                }
                max = max.max(apply(index, base_vertex)?);
            }
        }
    }
    Ok(max)
}

/// Fully checked draw inputs, keeping concrete native owners borrowed through
/// synchronous submission. Backend adapters still check device identity.
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows"))]
pub(crate) enum PreparedResource<'a, T, B, V, S, I, IV> {
    Uniform { buffer: &'a Rc<B>, offset: u64 },
    Texture { texture: &'a Rc<T>, view: &'a Rc<V>, descriptor: TextureViewDescriptor,format:crate::TextureFormat },
    Sampler { sampler: &'a Rc<S>, descriptor: crate::api::SamplerDescriptor },
    ShapedTexture { image: &'a Rc<I>, view: &'a Rc<IV>, descriptor: crate::image::ImageViewDescriptor, format: crate::image::ImageFormat },
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows"))]
pub(crate) struct PreparedBinding<'a, T, B, V, S, I, IV> {
    pub plan: RenderBindingPlan,
    pub resource: PreparedResource<'a, T, B, V, S, I, IV>,
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows"))]
pub(crate) type PreparedBindingSet<'a, T, B, V, S, I, IV> = Vec<PreparedBinding<'a, T, B, V, S, I, IV>>;
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows"))]
pub(crate) type PreparedSpanBindings<'a, T, B, V, S, I, IV> = Vec<Option<PreparedBindingSet<'a, T, B, V, S, I, IV>>>;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows"))]
pub(crate) struct PreparedColor<'a, T> { pub texture: &'a Rc<T>, pub mip: u32, pub clear: [f32; 4], pub resolve: Option<(&'a Rc<T>, u32)> }

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows"))]
pub(crate) struct PreparedDepth<'a, T> { pub texture: &'a Rc<T>, pub mip: u32, pub clear: f32, pub stencil_clear: u8 }

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows"))]
pub(crate) struct PreparedGeometry<'a, B> {
    pub vertices: Vec<(&'a Rc<B>, u64)>,
    pub index: Option<(&'a Rc<B>, u64, IndexFormat)>,
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows"))]
pub(crate) struct PreparedDraw<'a, T, B, V, S, I, IV> {
    pub target: &'a Rc<T>,
    pub mip: u32,
    pub extent: Extent2d,
    pub clear: [f32; 4],
    pub depth: Option<PreparedDepth<'a, T>>,
    pub second_color: Option<PreparedColor<'a, T>>,
    pub additional_colors: Vec<PreparedColor<'a, T>>,
    pub resolve: Option<(&'a Rc<T>, u32)>,
    pub viewport: crate::api::Viewport,
    pub scissor: crate::api::Scissor,
    pub vertices: Vec<(&'a Rc<B>, u64)>,
    pub index: Option<(&'a Rc<B>, u64, IndexFormat)>,
    pub range: DrawRange,
    pub instances: DrawRange,
    pub base_vertex: i32,
    pub stencil_reference: Option<u8>,
    pub blend_constant: Option<[f32; 4]>,
    pub additional: &'a [crate::native_device::DrawSpan<'a>],
    pub span_geometry: Vec<Option<PreparedGeometry<'a, B>>>,
    pub bindings: Vec<PreparedBinding<'a, T, B, V, S, I, IV>>,
    pub span_bindings: PreparedSpanBindings<'a, T, B, V, S, I, IV>,
    pub indirect: Option<(&'a Rc<B>, u32)>,
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows"))]
pub(crate) type PreparedColorCopy<'a, T> = (&'a Rc<T>, crate::native_device::ColorRegion, &'a Rc<T>, crate::native_device::ColorRegion, bool);
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android", target_os = "linux", target_os = "windows"))]
pub(crate) type PreparedDepthClear<'a, T> = (&'a Rc<T>, TextureDescriptor, u32, f32, u8);

/// Ordered color commands validated for shape/format by the public device.
pub(crate) enum PreparedColorCommand<'a, T> {
    Clear(&'a Rc<T>, u32, [f32;4]),
    Copy(PreparedColorCopy<'a, T>),
}

pub(crate) enum PreparedBufferCommand<'a, B> {
    Fill(&'a Rc<B>, crate::native_device::BufferFillRegion),
    Copy(&'a Rc<B>, &'a Rc<B>, crate::native_device::BufferCopyRegion),
}

/// Ordinary heterogeneous graphics transfer commands, after portable validation.
pub(crate) enum PreparedTransferCommand<'a, B, T> {
    Buffer(PreparedBufferCommand<'a, B>),
    Color(PreparedColorCommand<'a, T>),
    BufferTexture(&'a Rc<B>, crate::native_device::BufferTextureLayout, &'a Rc<T>, TextureDescriptor, crate::native_device::ColorRegion, u64, bool),
}

// Metadata built only from owned bytes uploaded to an immutable index buffer.
// Retained bytes handle the two partial blocks; an exact segment tree
// combines complete blocks in logarithmic time without GPU index readback.
const INDEX_BLOCK_BYTES: usize = 4096;
#[derive(Clone, Copy)]
struct IndexBounds { minimum: u32, maximum: u32, vertices: bool, sentinel: bool }
impl IndexBounds {
    fn empty() -> Self { Self { minimum: u32::MAX, maximum: 0, vertices: false, sentinel: false } }
    fn add(&mut self, value: u32, sentinel: u32) {
        if value == sentinel { self.sentinel = true; } else {
            self.minimum = self.minimum.min(value);
            self.maximum = self.maximum.max(value);
            self.vertices = true;
        }
    }
    fn merge(&mut self, other: Self) {
        if other.vertices {
            self.minimum = self.minimum.min(other.minimum);
            self.maximum = self.maximum.max(other.maximum);
            self.vertices = true;
        }
        self.sentinel |= other.sentinel;
    }
    fn parse(bytes: &[u8], format: IndexFormat) -> Self {
        let mut result = Self::empty();
        match format {
            IndexFormat::Uint16 => for word in bytes.as_chunks::<2>().0 { result.add(u16::from_ne_bytes(*word).into(), u16::MAX.into()); },
            IndexFormat::Uint32 => for word in bytes.as_chunks::<4>().0 { result.add(u32::from_ne_bytes(*word), u32::MAX); },
        }
        result
    }
}

pub(crate) struct ImmutableIndexData { bytes: Vec<u8>, format: IndexFormat, tree_base: usize, tree: Vec<IndexBounds> }
impl ImmutableIndexData {
    pub(crate) fn new(bytes: Vec<u8>, format: IndexFormat) -> Result<Self, GpuError> {
        if bytes.is_empty() || bytes.len() > 256 * 1024 * 1024 || !bytes.len().is_multiple_of(format.bytes() as usize) {
            return Err(invalid("invalid immutable index bytes"));
        }
        let tree_base = bytes.len().div_ceil(INDEX_BLOCK_BYTES).next_power_of_two();
        let mut tree = vec![IndexBounds::empty(); tree_base * 2];
        for (index, chunk) in bytes.chunks(INDEX_BLOCK_BYTES).enumerate() {
            tree[tree_base + index] = IndexBounds::parse(chunk, format);
        }
        for index in (1..tree_base).rev() {
            let mut combined = tree[index * 2];
            combined.merge(tree[index * 2 + 1]);
            tree[index] = combined;
        }
        Ok(Self { bytes, format, tree_base, tree })
    }
    pub(crate) fn count(&self) -> u32 { (self.bytes.len() / self.format.bytes() as usize) as u32 }
    fn block_range(&self, first: usize, end: usize) -> IndexBounds {
        let mut left = self.tree_base + first;
        let mut right = self.tree_base + end;
        let mut result = IndexBounds::empty();
        while left < right {
            if !left.is_multiple_of(2) { result.merge(self.tree[left]); left += 1; }
            if !right.is_multiple_of(2) { right -= 1; result.merge(self.tree[right]); }
            left /= 2;
            right /= 2;
        }
        result
    }
    pub(crate) fn maximum_vertex(&self, offset: u64, length: u64, format: IndexFormat, base: i32,
        restart: bool, reject_sentinel: bool) -> Result<u32, GpuError> {
        let offset = usize::try_from(offset).map_err(|_| GpuError::SizeOverflow)?;
        let length = usize::try_from(length).map_err(|_| GpuError::SizeOverflow)?;
        let end = offset.checked_add(length).ok_or(GpuError::SizeOverflow)?;
        let alignment = format.bytes() as usize;
        if format != self.format || length == 0 || !offset.is_multiple_of(alignment) || !length.is_multiple_of(alignment) || end > self.bytes.len() {
            return Err(invalid("immutable index draw outside uploaded indices or incompatible format"));
        }
        let mut result = IndexBounds::empty();
        let prefix_end = (offset.div_ceil(INDEX_BLOCK_BYTES) * INDEX_BLOCK_BYTES).min(end);
        result.merge(IndexBounds::parse(&self.bytes[offset..prefix_end], format));
        let mut cursor = prefix_end;
        if prefix_end < end && prefix_end.is_multiple_of(INDEX_BLOCK_BYTES) {
            let first = prefix_end / INDEX_BLOCK_BYTES;
            let block_end = if end == self.bytes.len() { end.div_ceil(INDEX_BLOCK_BYTES) } else { end / INDEX_BLOCK_BYTES };
            if block_end > first {
                result.merge(self.block_range(first, block_end));
                cursor = (block_end * INDEX_BLOCK_BYTES).min(end);
            }
        }
        result.merge(IndexBounds::parse(&self.bytes[cursor..end], format));
        if result.sentinel && !restart {
            if reject_sentinel { return Err(invalid("fixed restart sentinel requires strip restart pipeline")); }
            let sentinel = if format == IndexFormat::Uint16 { u16::MAX.into() } else { u32::MAX };
            result.minimum = result.minimum.min(sentinel);
            result.maximum = result.maximum.max(sentinel);
            result.vertices = true;
        }
        if !result.vertices { return Ok(0); } // same conservative bound as an all-sentinel native scan
        let checked = |index| u32::try_from(i64::from(index) + i64::from(base))
            .map_err(|_| invalid("index plus base vertex outside nonnegative range"));
        checked(result.minimum)?;
        checked(result.maximum)
    }
}


#[cfg(test)]
mod immutable_bounds_tests {
    use super::*;
    #[test]
    fn tree_matches_exact_range_scan() {
        for format in [IndexFormat::Uint16, IndexFormat::Uint32] {
            let bytes: Vec<u8> = (0..18023u32).flat_map(|index| {
                let value = if index % 89 == 0 { if format == IndexFormat::Uint16 { u16::MAX.into() } else { u32::MAX } } else { (index * 97) % 4242 };
                match format { IndexFormat::Uint16 => (value as u16).to_ne_bytes().to_vec(), IndexFormat::Uint32 => value.to_ne_bytes().to_vec() }
            }).collect();
            let data = ImmutableIndexData::new(bytes.clone(), format).unwrap();
            let word = format.bytes() as usize;
            for (first, count) in [(0, 18023), (1, 1), (2, 777), (1023, 3), (1024, 1024), (2047, 5000), (4096, 12345), (18022, 1), (17000, 1023)] {
                let start = first * word;
                let length = count * word;
                for base in [-13, 0, 17] {
                    for (restart, reject) in [(false,false), (true,false), (false,true), (true,true)] {
                        let scan = scan_index_chunk_mode(&bytes[start..start + length], format, base, restart, reject);
                        let tree = data.maximum_vertex(start as u64, length as u64, format, base, restart, reject);
                        // Both implementations reject invalid spans; diagnostics can
                        // differ when a span contains multiple independent errors.
                        assert_eq!(scan.ok(), tree.ok());
                    }
                }
            }
        }
    }
}
