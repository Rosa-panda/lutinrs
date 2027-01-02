//! Fixed Vulkan 1.0 graphics-pipeline acceptance. All resources are private and
//! retained by the enclosing offscreen submission until queue completion.
use super::{buffer, result, Allocator, Handle, Library, DeviceRef, VkVoidFunction};
use super::{FORMAT_RGBA8_UNORM, WIDTH, HEIGHT, COLOR_RANGE, ImageSubresourceRange};
use buffer::{BufferAllocation, DestroyResource, OwnedResource, Resource, NULL_RESOURCE};
use crate::GpuError;
use std::ffi::{c_char, c_void};
use std::ptr;

pub(super) const COLOR_LAYOUT: i32 = 2;
pub(super) const COLOR_USAGE: u32 = 0x10;
pub(super) const COLOR_STAGE: u32 = 0x400;
pub(super) const COLOR_WRITE: u32 = 0x100;

// Vertex coordinates map to pixel-space (1,1), (7,1), (4,7). No pixel
// center lies on an edge, so the expected raster is exact across backends.
const POSITIONS: [f32; 6] = [-0.75, -0.75, 0.75, -0.75, 0.0, 0.75];
#[cfg(test)]
const GREEN: [u8; 4] = [0, 255, 0, 255];
#[cfg(test)]
const BLACK: [u8; 4] = [0, 0, 0, 255];

pub(super) use crate::shader_fixture::matches_triangle_pixels as matches_pixels;

#[repr(C)]
struct ImageViewInfo {
    s_type: i32, next: *const c_void, flags: u32, image: Resource,
    view_type: i32, format: i32, components: [i32; 4], range: ImageSubresourceRange,
}
#[repr(C)]
struct AttachmentDescription {
    flags: u32, format: i32, samples: u32, load_op: i32, store_op: i32,
    stencil_load_op: i32, stencil_store_op: i32, initial_layout: i32, final_layout: i32,
}
#[repr(C)]
struct AttachmentReference { attachment: u32, layout: i32 }
#[repr(C)]
struct SubpassDescription {
    flags: u32, bind_point: i32, input_count: u32, inputs: *const AttachmentReference,
    color_count: u32, colors: *const AttachmentReference, resolves: *const AttachmentReference,
    depth: *const AttachmentReference, preserve_count: u32, preserves: *const u32,
}
#[repr(C)]
struct RenderPassInfo {
    s_type: i32, next: *const c_void, flags: u32, attachment_count: u32,
    attachments: *const AttachmentDescription, subpass_count: u32,
    subpasses: *const SubpassDescription, dependency_count: u32, dependencies: *const c_void,
}
#[repr(C)]
struct FramebufferInfo {
    s_type: i32, next: *const c_void, flags: u32, render_pass: Resource,
    attachment_count: u32, attachments: *const Resource, width: u32, height: u32, layers: u32,
}
#[repr(C)]
struct ShaderInfo {
    s_type: i32, next: *const c_void, flags: u32, code_size: usize, code: *const u32,
}
#[repr(C)]
struct LayoutInfo {
    s_type: i32, next: *const c_void, flags: u32, set_count: u32,
    set_layouts: *const Resource, push_count: u32, push_ranges: *const c_void,
}
#[repr(C)]
struct ShaderStage {
    s_type: i32, next: *const c_void, flags: u32, stage: u32, module: Resource,
    name: *const c_char, specialization: *const c_void,
}
#[repr(C)]
struct VertexBinding { binding: u32, stride: u32, input_rate: i32 }
#[repr(C)]
struct VertexAttribute { location: u32, binding: u32, format: i32, offset: u32 }
#[repr(C)]
struct VertexState {
    s_type: i32, next: *const c_void, flags: u32, binding_count: u32,
    bindings: *const VertexBinding, attribute_count: u32, attributes: *const VertexAttribute,
}
#[repr(C)]
struct AssemblyState {
    s_type: i32, next: *const c_void, flags: u32, topology: i32, primitive_restart: u32,
}
#[repr(C)]
struct Viewport {
    x: f32, y: f32, width: f32, height: f32, min_depth: f32, max_depth: f32,
}
#[repr(C)]
struct Rect2d { x: i32, y: i32, width: u32, height: u32 }
#[repr(C)]
struct ViewportState {
    s_type: i32, next: *const c_void, flags: u32, viewport_count: u32,
    viewports: *const Viewport, scissor_count: u32, scissors: *const Rect2d,
}
#[repr(C)]
struct RasterState {
    s_type: i32, next: *const c_void, flags: u32, depth_clamp: u32,
    discard: u32, polygon_mode: i32, cull_mode: u32, front_face: i32,
    depth_bias: u32, bias_constant: f32, bias_clamp: f32, bias_slope: f32, line_width: f32,
}
#[repr(C)]
struct MultisampleState {
    s_type: i32, next: *const c_void, flags: u32, samples: u32, sample_shading: u32,
    min_sample_shading: f32, sample_mask: *const u32, alpha_to_coverage: u32, alpha_to_one: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct BlendAttachment {
    blend: u32, source_color: i32, dest_color: i32, color_op: i32,
    source_alpha: i32, dest_alpha: i32, alpha_op: i32, write_mask: u32,
}
#[repr(C)]
struct BlendState {
    s_type: i32, next: *const c_void, flags: u32, logic_enable: u32, logic_op: i32,
    attachment_count: u32, attachments: *const BlendAttachment, constants: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy)]
struct StencilOpState {
    fail: i32, pass: i32, depth_fail: i32, compare: i32,
    compare_mask: u32, write_mask: u32, reference: u32,
}
#[repr(C)]
struct DepthStencilState {
    s_type: i32, next: *const c_void, flags: u32, depth_test: u32,
    depth_write: u32, depth_compare: i32, depth_bounds_test: u32, stencil_test: u32,
    front: StencilOpState, back: StencilOpState, min_depth_bounds: f32, max_depth_bounds: f32,
}
#[repr(C)]
struct PipelineInfo {
    s_type: i32, next: *const c_void, flags: u32, stage_count: u32, stages: *const ShaderStage,
    vertex: *const VertexState, assembly: *const AssemblyState, tessellation: *const c_void,
    viewport: *const ViewportState, raster: *const RasterState, multisample: *const MultisampleState,
    depth: *const c_void, blend: *const BlendState, dynamic: *const c_void,
    layout: Resource, render_pass: Resource, subpass: u32, base: Resource, base_index: i32,
}
#[repr(C)]
struct RenderBegin {
    s_type: i32, next: *const c_void, render_pass: Resource, framebuffer: Resource,
    area: Rect2d, clear_count: u32, clear_values: *const [f32; 4],
}
type CreatePipelines = unsafe extern "system" fn(Handle, Resource, u32, *const PipelineInfo, Allocator, *mut Resource) -> i32;
type BeginRender = unsafe extern "system" fn(Handle, *const RenderBegin, i32);
type BindPipeline = unsafe extern "system" fn(Handle, i32, Resource);
type BindVertices = unsafe extern "system" fn(Handle, u32, u32, *const Resource, *const u64);
type Draw = unsafe extern "system" fn(Handle, u32, u32, u32, u32);
type EndRender = unsafe extern "system" fn(Handle);

macro_rules! create {
    ($library:expr, $device:expr, $info:expr, $ty:ty, $create:literal, $create_label:literal, $destroy:literal, $destroy_label:literal) => {{
        type Create = unsafe extern "system" fn(Handle, *const $ty, Allocator, *mut Resource) -> i32;
        let create = direct_command!($library, $create, $create_label, Create);
        let destroy = direct_command!($library, $destroy, $destroy_label, DestroyResource);
        let mut resource = NULL_RESOURCE;
        // SAFETY: fixed Vulkan function and structure types, valid device and
        // live borrowed descriptor members, default allocator.
        result(unsafe { create($device.as_ptr(), &$info, ptr::null(), &mut resource) })?;
        OwnedResource::new(resource, destroy, $device, $create_label)?
    }};
}

/// Declaration order is destruction order: pipeline/framebuffer first,
/// then layout and shaders/render pass/view, then the vertex allocation.
pub(super) struct Triangle<'a> {
    pipeline: OwnedResource<'a>,
    framebuffer: OwnedResource<'a>,
    _layout: OwnedResource<'a>,
    _vertex_shader: OwnedResource<'a>,
    _fragment_shader: OwnedResource<'a>,
    render_pass: OwnedResource<'a>,
    _view: OwnedResource<'a>,
    vertices: BufferAllocation<'a>,
}

impl<'a> Triangle<'a> {
    pub(super) fn new(library: &Library, physical: Handle, device: DeviceRef<'a>, image: Resource) -> Result<Self, GpuError> {
        let vertices = buffer::allocate_buffer_with_usage(library, physical, device, 24, 0x80)?;
        let mapping = buffer::map_buffer(library, &vertices, 24)?;
        let bytes: Vec<u8> = POSITIONS.into_iter().flat_map(f32::to_ne_bytes).collect();
        // SAFETY: 24 byte host-visible coherent mapping, disjoint input.
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), mapping.ptr.as_ptr(), 24) };
        drop(mapping);

        let view_info = ImageViewInfo {
            s_type: 15, next: ptr::null(), flags: 0, image, view_type: 1,
            format: FORMAT_RGBA8_UNORM, components: [0; 4], range: COLOR_RANGE,
        };
        let view = create!(library, device, view_info, ImageViewInfo, c"vkCreateImageView", "vkCreateImageView", c"vkDestroyImageView", "vkDestroyImageView");
        let attachment = AttachmentDescription {
            flags: 0, format: FORMAT_RGBA8_UNORM, samples: 1, load_op: 1, store_op: 0,
            stencil_load_op: 2, stencil_store_op: 1, initial_layout: COLOR_LAYOUT, final_layout: COLOR_LAYOUT,
        };
        let color = AttachmentReference { attachment: 0, layout: COLOR_LAYOUT };
        let subpass = SubpassDescription {
            flags: 0, bind_point: 0, input_count: 0, inputs: ptr::null(),
            color_count: 1, colors: &color, resolves: ptr::null(), depth: ptr::null(),
            preserve_count: 0, preserves: ptr::null(),
        };
        let pass = RenderPassInfo {
            s_type: 38, next: ptr::null(), flags: 0, attachment_count: 1,
            attachments: &attachment, subpass_count: 1, subpasses: &subpass,
            dependency_count: 0, dependencies: ptr::null(),
        };
        let render_pass = create!(library, device, pass, RenderPassInfo, c"vkCreateRenderPass", "vkCreateRenderPass", c"vkDestroyRenderPass", "vkDestroyRenderPass");
        let fb = FramebufferInfo {
            s_type: 37, next: ptr::null(), flags: 0, render_pass: render_pass.handle,
            attachment_count: 1, attachments: &view.handle, width: WIDTH, height: HEIGHT, layers: 1,
        };
        let framebuffer = create!(library, device, fb, FramebufferInfo, c"vkCreateFramebuffer", "vkCreateFramebuffer", c"vkDestroyFramebuffer", "vkDestroyFramebuffer");
        let (vertex_words, fragment_words) = crate::triangle_shader_words();
        let shader = |words: &[u32]| ShaderInfo {
            s_type: 16, next: ptr::null(), flags: 0, code_size: std::mem::size_of_val(words), code: words.as_ptr(),
        };
        let vertex_shader = create!(library, device, shader(&vertex_words), ShaderInfo, c"vkCreateShaderModule", "vkCreateShaderModule", c"vkDestroyShaderModule", "vkDestroyShaderModule");
        let fragment_shader = create!(library, device, shader(&fragment_words), ShaderInfo, c"vkCreateShaderModule", "vkCreateShaderModule", c"vkDestroyShaderModule", "vkDestroyShaderModule");
        let layout_info = LayoutInfo {
            s_type: 30, next: ptr::null(), flags: 0, set_count: 0, set_layouts: ptr::null(),
            push_count: 0, push_ranges: ptr::null(),
        };
        let layout = create!(library, device, layout_info, LayoutInfo, c"vkCreatePipelineLayout", "vkCreatePipelineLayout", c"vkDestroyPipelineLayout", "vkDestroyPipelineLayout");
        let stage = |stage, module| ShaderStage {
            s_type: 18, next: ptr::null(), flags: 0, stage, module,
            name: c"main".as_ptr(), specialization: ptr::null(),
        };
        let stages = [stage(1, vertex_shader.handle), stage(0x10, fragment_shader.handle)];
        let binding = VertexBinding { binding: 0, stride: 8, input_rate: 0 };
        let attribute = VertexAttribute { location: 0, binding: 0, format: 103, offset: 0 };
        let vertex = VertexState {
            s_type: 19, next: ptr::null(), flags: 0, binding_count: 1, bindings: &binding,
            attribute_count: 1, attributes: &attribute,
        };
        let assembly = AssemblyState { s_type: 20, next: ptr::null(), flags: 0, topology: 3, primitive_restart: 0 };
        let viewport = Viewport { x: 0.0, y: 0.0, width: WIDTH as f32, height: HEIGHT as f32, min_depth: 0.0, max_depth: 1.0 };
        let rect = Rect2d { x: 0, y: 0, width: WIDTH, height: HEIGHT };
        let viewport_state = ViewportState { s_type: 22, next: ptr::null(), flags: 0, viewport_count: 1, viewports: &viewport, scissor_count: 1, scissors: &rect };
        let raster = RasterState {
            s_type: 23, next: ptr::null(), flags: 0, depth_clamp: 0, discard: 0,
            polygon_mode: 0, cull_mode: 0, front_face: 0, depth_bias: 0,
            bias_constant: 0.0, bias_clamp: 0.0, bias_slope: 0.0, line_width: 1.0,
        };
        let multisample = MultisampleState {
            s_type: 24, next: ptr::null(), flags: 0, samples: 1, sample_shading: 0,
            min_sample_shading: 0.0, sample_mask: ptr::null(), alpha_to_coverage: 0, alpha_to_one: 0,
        };
        let blend_attachment = BlendAttachment {
            blend: 0, source_color: 1, dest_color: 0, color_op: 0,
            source_alpha: 1, dest_alpha: 0, alpha_op: 0, write_mask: 0xf,
        };
        let blend = BlendState {
            s_type: 26, next: ptr::null(), flags: 0, logic_enable: 0, logic_op: 0,
            attachment_count: 1, attachments: &blend_attachment, constants: [0.0; 4],
        };
        let pipeline_info = PipelineInfo {
            s_type: 28, next: ptr::null(), flags: 0, stage_count: 2, stages: stages.as_ptr(),
            vertex: &vertex, assembly: &assembly, tessellation: ptr::null(), viewport: &viewport_state,
            raster: &raster, multisample: &multisample, depth: ptr::null(), blend: &blend,
            dynamic: ptr::null(), layout: layout.handle, render_pass: render_pass.handle,
            subpass: 0, base: NULL_RESOURCE, base_index: -1,
        };
        let create_pipeline = direct_command!(library, c"vkCreateGraphicsPipelines", "vkCreateGraphicsPipelines", CreatePipelines);
        let destroy_pipeline = direct_command!(library, c"vkDestroyPipeline", "vkDestroyPipeline", DestroyResource);
        let mut pipeline = NULL_RESOURCE;
        // SAFETY: all fixed pipeline structures, modules, layout and pass live.
        let code = unsafe { create_pipeline(device.as_ptr(), NULL_RESOURCE, 1, &pipeline_info, ptr::null(), &mut pipeline) };
        if code != 0 {
            if pipeline != NULL_RESOURCE {
                // SAFETY: Vulkan may return successfully-created pipelines on partial failure.
                unsafe { destroy_pipeline(device.as_ptr(), pipeline, ptr::null()) };
            }
            return Err(GpuError::NativeError(code));
        }
        let pipeline = OwnedResource::new(pipeline, destroy_pipeline, device, "vkCreateGraphicsPipelines")?;
        Ok(Self { pipeline, framebuffer, _layout: layout, _vertex_shader: vertex_shader, _fragment_shader: fragment_shader, render_pass, _view: view, vertices })
    }

    pub(super) fn record(&self, library: &Library, command: Handle) -> Result<(), GpuError> {
        let begin = direct_command!(library, c"vkCmdBeginRenderPass", "vkCmdBeginRenderPass", BeginRender);
        let bind_pipeline = direct_command!(library, c"vkCmdBindPipeline", "vkCmdBindPipeline", BindPipeline);
        let bind_vertices = direct_command!(library, c"vkCmdBindVertexBuffers", "vkCmdBindVertexBuffers", BindVertices);
        let draw = direct_command!(library, c"vkCmdDraw", "vkCmdDraw", Draw);
        let end = direct_command!(library, c"vkCmdEndRenderPass", "vkCmdEndRenderPass", EndRender);
        let black = [0.0f32, 0.0, 0.0, 1.0];
        let pass = RenderBegin {
            s_type: 43, next: ptr::null(), render_pass: self.render_pass.handle,
            framebuffer: self.framebuffer.handle, area: Rect2d { x: 0, y: 0, width: WIDTH, height: HEIGHT },
            clear_count: 1, clear_values: &black,
        };
        let offset = 0u64;
        // SAFETY: command is recording; enclosing offscreen owner previously
        // transitioned the image, and keeps all resources alive until idle.
        // Coherent vertex bytes were written before queue submit.
        unsafe {
            begin(command, &pass, 0);
            bind_pipeline(command, 0, self.pipeline.handle);
            bind_vertices(command, 0, 1, &self.vertices.buffer.handle, &offset);
            draw(command, 3, 1, 0, 0);
            end(command);
        }
        Ok(())
    }
}


#[repr(C)]
struct DynamicState {
    s_type: i32, next: *const c_void, flags: u32, count: u32, states: *const i32,
}

pub(in crate::loader::native::device) struct GraphPipelineResources<'a> {
    pub(in crate::loader::native::device) pipeline: OwnedResource<'a>,
    pub(in crate::loader::native::device) layout: OwnedResource<'a>,
    pub(in crate::loader::native::device) render_pass: OwnedResource<'a>,
}

pub(in crate::loader::native::device) fn create_graph_pipeline<'a>(
    library: &Library, device: DeviceRef<'a>, descriptor: crate::render_plan::GraphRenderDescriptor<'_>,
    plan: &crate::render_plan::RenderPlan, set_layout: Option<Resource>, cache:Resource,
) -> Result<GraphPipelineResources<'a>, GpuError> {
    use crate::api::{BlendFactor, BlendOperation, CullMode, FrontFace, PrimitiveTopology, VertexFormat, VertexStepMode};
    let format = super::native_format(plan.color.format);
    let attachment = AttachmentDescription {
        flags: 0, format, samples: plan.samples(), load_op: i32::from(!plan.preserve_color()), store_op: i32::from(plan.samples() != 1), stencil_load_op: 2, stencil_store_op: 1,
        initial_layout: COLOR_LAYOUT, final_layout: COLOR_LAYOUT,
    };
    let mut attachments = if plan.is_depth_only() { Vec::new() } else { vec![attachment] };
    for second in plan.colors().skip(1) {
        attachments.push(AttachmentDescription { flags: 0, format: super::native_format(second.format), samples: plan.samples(),
            load_op: i32::from(!plan.preserve_color()), store_op: i32::from(plan.samples() != 1), stencil_load_op: 2, stencil_store_op: 1,
            initial_layout: COLOR_LAYOUT, final_layout: COLOR_LAYOUT });
    }
    let depth = plan.depth().map(|d| {
        let index = attachments.len() as u32;
        attachments.push(AttachmentDescription { flags: 0, format: super::native_format(d.format),
            samples: plan.samples(), load_op: i32::from(!plan.preserve_depth()), store_op: 0,
            stencil_load_op: if plan.stencil().is_some() { i32::from(!plan.preserve_depth()) } else { 2 },
            stencil_store_op: i32::from(plan.stencil().is_none()),
            initial_layout: 3, final_layout: 3 });
        AttachmentReference { attachment: index, layout: 3 }
    });
    let mut resolves = Vec::new();
    if plan.samples() != 1 {
        for color in plan.colors() {
            let index = attachments.len() as u32;
            attachments.push(AttachmentDescription { flags: 0, format: super::native_format(color.format), samples: 1, load_op: 2, store_op: 0,
                stencil_load_op: 2, stencil_store_op: 1, initial_layout: COLOR_LAYOUT, final_layout: COLOR_LAYOUT });
            resolves.push(AttachmentReference { attachment: index, layout: COLOR_LAYOUT });
        }
    }
    let color_count = plan.colors().count() as u32;
    let colors: Vec<_> = (0..color_count).map(|attachment| AttachmentReference { attachment, layout: COLOR_LAYOUT }).collect();
    let subpass = SubpassDescription { flags: 0, bind_point: 0, input_count: 0, inputs: ptr::null(),
        color_count, colors: if color_count == 0 { ptr::null() } else { colors.as_ptr() }, resolves: if resolves.is_empty() { ptr::null() } else { resolves.as_ptr() }, depth: depth.as_ref().map_or(ptr::null(), |v| v as *const AttachmentReference), preserve_count: 0, preserves: ptr::null() };
    let pass = RenderPassInfo {
        s_type: 38, next: ptr::null(), flags: 0, attachment_count: attachments.len() as u32, attachments: attachments.as_ptr(),
        subpass_count: 1, subpasses: &subpass, dependency_count: 0, dependencies: ptr::null(),
    };
    let render_pass = create!(library, device, pass, RenderPassInfo, c"vkCreateRenderPass", "vkCreateRenderPass", c"vkDestroyRenderPass", "vkDestroyRenderPass");
    let shader = |words: &[u32]| ShaderInfo { s_type: 16, next: ptr::null(), flags: 0,
        code_size: std::mem::size_of_val(words), code: words.as_ptr() };
    let vertex_shader = create!(library, device, shader(descriptor.vertex.spirv()), ShaderInfo, c"vkCreateShaderModule", "vkCreateShaderModule", c"vkDestroyShaderModule", "vkDestroyShaderModule");
    let fragment_shader = if plan.is_depth_only() && descriptor.fragment.color_outputs() != 0 { None } else {
        Some(create!(library, device, shader(descriptor.fragment.spirv()), ShaderInfo, c"vkCreateShaderModule", "vkCreateShaderModule", c"vkDestroyShaderModule", "vkDestroyShaderModule"))
    };
    let layout_info = LayoutInfo { s_type: 30, next: ptr::null(), flags: 0, set_count: u32::from(set_layout.is_some()),
        set_layouts: set_layout.as_ref().map_or(ptr::null(), |handle| handle as *const Resource),
        push_count: 0, push_ranges: ptr::null() };
    let layout = create!(library, device, layout_info, LayoutInfo, c"vkCreatePipelineLayout", "vkCreatePipelineLayout", c"vkDestroyPipelineLayout", "vkDestroyPipelineLayout");
    let stage = |stage, module, name| ShaderStage {
        s_type: 18, next: ptr::null(), flags: 0, stage, module, name, specialization: ptr::null(),
    };
    let mut stages = vec![stage(1, vertex_shader.handle, c"gpu_vertex".as_ptr())];
    if let Some(fragment) = &fragment_shader { stages.push(stage(0x10, fragment.handle, c"gpu_fragment".as_ptr())); }
    let mut bindings = Vec::with_capacity(plan.vertex_buffers.len());
    let mut attributes = Vec::new();
    for (slot, buffer) in plan.vertex_buffers.iter().enumerate() {
        bindings.push(VertexBinding { binding: slot as u32, stride: buffer.stride,
            input_rate: if buffer.step == VertexStepMode::Vertex { 0 } else { 1 } });
        for attribute in &buffer.attributes {
            let format = match attribute.format {
                VertexFormat::Float32 => 100, VertexFormat::Float32x2 => 103, VertexFormat::Float32x3 => 106,
                VertexFormat::Float32x4 => 109, VertexFormat::Unorm8x4 => 37, VertexFormat::Snorm8x4 => 38,
                VertexFormat::Uint32 => 98, VertexFormat::Uint32x2 => 101, VertexFormat::Uint32x3=>104, VertexFormat::Uint32x4 => 107,
                VertexFormat::Uint8x4 => 41, VertexFormat::Uint16x4 => 95,
                    VertexFormat::Sint32=>99,VertexFormat::Sint32x2=>102,VertexFormat::Sint32x3=>105,VertexFormat::Sint32x4=>108,VertexFormat::Sint8x4=>42,VertexFormat::Sint16x4=>96,
                    VertexFormat::Uint8x2=>20,VertexFormat::Sint8x2=>21,VertexFormat::Unorm8x2=>16,VertexFormat::Snorm8x2=>17,VertexFormat::Uint16x2=>81,VertexFormat::Sint16x2=>82,VertexFormat::Unorm16x2=>77,VertexFormat::Snorm16x2=>78,
                    VertexFormat::Uint8x3=>27,VertexFormat::Sint8x3=>28,VertexFormat::Unorm8x3=>23,VertexFormat::Snorm8x3=>24,VertexFormat::Uint16x3=>88,VertexFormat::Sint16x3=>89,VertexFormat::Unorm16x3=>84,VertexFormat::Snorm16x3=>85,VertexFormat::Float16x3=>90,
                VertexFormat::Unorm16x4 => 91, VertexFormat::Snorm16x4 => 92,
                VertexFormat::Float16x2 => 83, VertexFormat::Float16x4 => 97,
            };
            attributes.push(VertexAttribute { location: attribute.location, binding: slot as u32, format, offset: attribute.offset });
        }
    }
    let vertex = VertexState { s_type: 19, next: ptr::null(), flags: 0,
        binding_count: bindings.len() as u32, bindings: bindings.as_ptr(),
        attribute_count: attributes.len() as u32, attributes: attributes.as_ptr() };
    let topology = match plan.topology() {
        PrimitiveTopology::PointList => 0, PrimitiveTopology::LineList => 1, PrimitiveTopology::LineStrip => 2,
        PrimitiveTopology::TriangleList => 3, PrimitiveTopology::TriangleStrip => 4,
    };
    let assembly = AssemblyState { s_type: 20, next: ptr::null(), flags: 0, topology, primitive_restart: u32::from(plan.primitive_restart()) };
    let viewport = ViewportState { s_type: 22, next: ptr::null(), flags: 0, viewport_count: 1,
        viewports: ptr::null(), scissor_count: 1, scissors: ptr::null() };
    let mut dynamic_states = vec![0, 1]; // viewport, scissor
    if !plan.is_depth_only() { dynamic_states.push(4); } // blend constants
    if plan.stencil().is_some() { dynamic_states.push(8); } // stencil reference
    let dynamic = DynamicState { s_type: 27, next: ptr::null(), flags: 0, count: dynamic_states.len() as u32, states: dynamic_states.as_ptr() };
    let raster = RasterState {
        s_type: 23, next: ptr::null(), flags: 0, depth_clamp: u32::from(plan.depth_raster_options().clamp_depth), discard: 0, polygon_mode: if plan.polygon_mode() == crate::api::PolygonMode::Line { 1 } else { 0 },
        cull_mode: match plan.cull_mode() { CullMode::None => 0, CullMode::Front => 1, CullMode::Back => 2 },
        front_face: if plan.front_face() == FrontFace::Clockwise { 1 } else { 0 },
        depth_bias: u32::from(plan.depth_bias().is_some()), bias_constant: plan.depth_bias().map_or(0.0, |b| b.constant),
        bias_clamp: plan.depth_raster_options().bias_clamp, bias_slope: plan.depth_bias().map_or(0.0, |b| b.slope), line_width: 1.0,
    };
    let sample_mask=plan.sample_mask();let msaa_raster=plan.multisample_raster();
    let multisample = MultisampleState { s_type: 24, next: ptr::null(), flags: 0, samples: plan.samples(), sample_shading: u32::from(msaa_raster.minimum_sample_shading.is_some()||plan.requires_sample_shading()),
        min_sample_shading:if plan.requires_sample_shading(){1.0}else{msaa_raster.minimum_sample_shading.unwrap_or(0.0)}, sample_mask:sample_mask.as_ref().map_or(ptr::null(),std::ptr::from_ref), alpha_to_coverage: u32::from(plan.alpha_to_coverage()), alpha_to_one:u32::from(msaa_raster.alpha_to_one) };
    let factor = |f| match f {
        BlendFactor::Zero => 0, BlendFactor::One => 1, BlendFactor::SrcColor => 2, BlendFactor::OneMinusSrcColor => 3,
        BlendFactor::DstColor => 4, BlendFactor::OneMinusDstColor => 5, BlendFactor::SrcAlpha => 6,
        BlendFactor::OneMinusSrcAlpha => 7, BlendFactor::DstAlpha => 8, BlendFactor::OneMinusDstAlpha => 9,
        BlendFactor::ConstantColor => 10, BlendFactor::OneMinusConstantColor => 11,
        BlendFactor::ConstantAlpha => 12, BlendFactor::OneMinusConstantAlpha => 13,
        BlendFactor::SrcAlphaSaturated=>14,BlendFactor::Src1Color=>15,BlendFactor::OneMinusSrc1Color=>16,BlendFactor::Src1Alpha=>17,BlendFactor::OneMinusSrc1Alpha=>18,
    };
    let operation = |op| match op {
        BlendOperation::Add => 0, BlendOperation::Subtract => 1, BlendOperation::ReverseSubtract => 2,
        BlendOperation::Min => 3, BlendOperation::Max => 4,
    };
    let blend_attachment = |target: crate::api::ColorTargetState| if let Some(blend) = target.blend {
        BlendAttachment { blend: 1, source_color: factor(blend.color.source), dest_color: factor(blend.color.destination),
            color_op: operation(blend.color.operation), source_alpha: factor(blend.alpha.source),
            dest_alpha: factor(blend.alpha.destination), alpha_op: operation(blend.alpha.operation), write_mask: u32::from(target.write_mask) }
    } else { BlendAttachment { blend: 0, source_color: 1, dest_color: 0, color_op: 0,
        source_alpha: 1, dest_alpha: 0, alpha_op: 0, write_mask: u32::from(target.write_mask) } };
    let blend_attachments: Vec<_> = plan.colors().map(blend_attachment).collect();
    let blend = BlendState { s_type: 26, next: ptr::null(), flags: 0, logic_enable: u32::from(plan.logic_operation().is_some()), logic_op: plan.logic_operation().map_or(0,|operation|operation as i32),
        attachment_count: color_count, attachments: if color_count == 0 { ptr::null() } else { blend_attachments.as_ptr() }, constants: plan.blend_constant() };
    let depth_state = plan.depth().map(|d| {
        use crate::api::CompareFunction::*;
        let compare = |function| match function { Never => 0, Less => 1, Equal => 2, LessEqual => 3,
            Greater => 4, NotEqual => 5, GreaterEqual => 6, Always => 7 };
        let stencil = StencilOpState { fail: 0, pass: 0, depth_fail: 0, compare: 7,
            compare_mask: 0, write_mask: 0, reference: 0 };
        let (front, back) = if let Some(state) = plan.stencil() {
            use crate::api::StencilOperation::*;
            let op = |value| match value { Keep => 0, Zero => 1, Replace => 2, IncrementClamp => 3, DecrementClamp => 4, Invert => 5, IncrementWrap => 6, DecrementWrap => 7 };
            let face = |face: crate::api::StencilFace, masks: crate::api::StencilMasks| StencilOpState { fail: op(face.fail), pass: op(face.pass), depth_fail: op(face.depth_fail),
                compare: compare(face.compare), compare_mask: u32::from(masks.read_mask), write_mask: u32::from(masks.write_mask), reference: u32::from(masks.reference) };
            (face(state.front, state.front_masks()), face(state.back, state.effective_back_masks()))
        } else { (stencil, stencil) };
        DepthStencilState { s_type: 25, next: ptr::null(), flags: 0, depth_test: 1,
            depth_write: u32::from(d.write), depth_compare: compare(d.compare), depth_bounds_test: u32::from(plan.depth_raster_options().bounds.is_some()),
            stencil_test: u32::from(plan.stencil().is_some()), front, back, min_depth_bounds: plan.depth_raster_options().bounds.map_or(0.,|bounds|bounds[0]), max_depth_bounds: plan.depth_raster_options().bounds.map_or(1.,|bounds|bounds[1]) }
    });
    let info = PipelineInfo {
        s_type: 28, next: ptr::null(), flags: 0, stage_count: stages.len() as u32, stages: stages.as_ptr(),
        vertex: &vertex, assembly: &assembly, tessellation: ptr::null(), viewport: &viewport,
        raster: &raster, multisample: &multisample, depth: depth_state.as_ref().map_or(ptr::null(), |v| (v as *const DepthStencilState).cast()), blend: &blend,
        dynamic: (&dynamic as *const DynamicState).cast(), layout: layout.handle, render_pass: render_pass.handle,
        subpass: 0, base: NULL_RESOURCE, base_index: -1,
    };
    let create_pipeline = direct_command!(library, c"vkCreateGraphicsPipelines", "vkCreateGraphicsPipelines", CreatePipelines);
    let destroy_pipeline = direct_command!(library, c"vkDestroyPipeline", "vkDestroyPipeline", DestroyResource);
    let mut pipeline = NULL_RESOURCE;
    // SAFETY: exact native pipeline ABI and all validated descriptor/graph
    // modules and borrowed pipeline members remain live for creation.
    let code = unsafe { create_pipeline(device.as_ptr(), cache, 1, &info, ptr::null(), &mut pipeline) };
    if code != 0 {
        if pipeline != NULL_RESOURCE { unsafe { destroy_pipeline(device.as_ptr(), pipeline, ptr::null()) }; }
        return Err(GpuError::NativeError(code));
    }
    let pipeline = OwnedResource::new(pipeline, destroy_pipeline, device, "vkCreateGraphicsPipelines")?;
    // Shader modules can be destroyed after a successful pipeline creation.
    Ok(GraphPipelineResources { pipeline, layout, render_pass })
}

pub(in crate::loader::native::device) fn color_clear_pass<'a>(library:&Library,device:DeviceRef<'a>,descriptor:crate::TextureDescriptor)->Result<OwnedResource<'a>,GpuError>{
    let attachment=AttachmentDescription{flags:0,format:super::native_format(descriptor.format()),samples:descriptor.samples(),load_op:1,store_op:0,stencil_load_op:2,stencil_store_op:1,initial_layout:2,final_layout:2};
    let color=AttachmentReference{attachment:0,layout:2};let subpass=SubpassDescription{flags:0,bind_point:0,input_count:0,inputs:ptr::null(),color_count:1,colors:&color,resolves:ptr::null(),depth:ptr::null(),preserve_count:0,preserves:ptr::null()};
    let pass=RenderPassInfo{s_type:38,next:ptr::null(),flags:0,attachment_count:1,attachments:&attachment,subpass_count:1,subpasses:&subpass,dependency_count:0,dependencies:ptr::null()};
    Ok(create!(library,device,pass,RenderPassInfo,c"vkCreateRenderPass","vkCreateRenderPass",c"vkDestroyRenderPass","vkDestroyRenderPass"))
}

pub(in crate::loader::native::device) fn color_resolve_pass<'a>(library:&Library,device:DeviceRef<'a>,source:crate::TextureDescriptor)->Result<OwnedResource<'a>,GpuError>{
    let format=super::native_format(source.format());
    let attachments=[
        AttachmentDescription{flags:0,format,samples:source.samples(),load_op:0,store_op:0,stencil_load_op:2,stencil_store_op:1,initial_layout:2,final_layout:2},
        AttachmentDescription{flags:0,format,samples:1,load_op:2,store_op:0,stencil_load_op:2,stencil_store_op:1,initial_layout:2,final_layout:2},
    ];
    let color=AttachmentReference{attachment:0,layout:2};let resolve=AttachmentReference{attachment:1,layout:2};
    let subpass=SubpassDescription{flags:0,bind_point:0,input_count:0,inputs:ptr::null(),color_count:1,colors:&color,resolves:&resolve,depth:ptr::null(),preserve_count:0,preserves:ptr::null()};
    let pass=RenderPassInfo{s_type:38,next:ptr::null(),flags:0,attachment_count:2,attachments:attachments.as_ptr(),subpass_count:1,subpasses:&subpass,dependency_count:0,dependencies:ptr::null()};
    Ok(create!(library,device,pass,RenderPassInfo,c"vkCreateRenderPass","vkCreateRenderPass",c"vkDestroyRenderPass","vkDestroyRenderPass"))
}
pub(in crate::loader::native::device) fn record_color_resolve(library:&Library,command:Handle,render_pass:Resource,framebuffer:Resource,extent:crate::Extent2d)->Result<(),GpuError>{
    let begin=direct_command!(library,c"vkCmdBeginRenderPass","vkCmdBeginRenderPass",BeginRender);let end=direct_command!(library,c"vkCmdEndRenderPass","vkCmdEndRenderPass",EndRender);
    let pass=RenderBegin{s_type:43,next:ptr::null(),render_pass,framebuffer,area:Rect2d{x:0,y:0,width:extent.width(),height:extent.height()},clear_count:0,clear_values:ptr::null()};
    // SAFETY: native validated source/resolve attachments; final subpass resolve covers render area.
    unsafe{begin(command,&pass,0);end(command);}Ok(())
}

pub(in crate::loader::native::device) fn record_color_clear(library:&Library,command:Handle,render_pass:Resource,framebuffer:Resource,extent:crate::Extent2d,clear:[f32;4])->Result<(),GpuError>{
    let begin=direct_command!(library,c"vkCmdBeginRenderPass","vkCmdBeginRenderPass",BeginRender);let end=direct_command!(library,c"vkCmdEndRenderPass","vkCmdEndRenderPass",EndRender);
    let pass=RenderBegin{s_type:43,next:ptr::null(),render_pass,framebuffer,area:Rect2d{x:0,y:0,width:extent.width(),height:extent.height()},clear_count:1,clear_values:&clear};
    // SAFETY: validated native color attachment layout and owners held through completion.
    unsafe{begin(command,&pass,0);end(command);}Ok(())
}

pub(in crate::loader::native::device) fn depth_clear_pass<'a>(library: &Library, device: DeviceRef<'a>, descriptor: crate::TextureDescriptor) -> Result<OwnedResource<'a>, GpuError> {
    let stencil = descriptor.format().has_stencil();
    let attachment = AttachmentDescription { flags: 0, format: super::native_format(descriptor.format()), samples: descriptor.samples(),
        load_op: 1, store_op: 0, stencil_load_op: if stencil { 1 } else { 2 }, stencil_store_op: if stencil { 0 } else { 1 },
        initial_layout: 3, final_layout: 3 };
    let depth = AttachmentReference { attachment: 0, layout: 3 };
    let subpass = SubpassDescription { flags: 0, bind_point: 0, input_count: 0, inputs: ptr::null(), color_count: 0,
        colors: ptr::null(), resolves: ptr::null(), depth: &depth, preserve_count: 0, preserves: ptr::null() };
    let pass = RenderPassInfo { s_type: 38, next: ptr::null(), flags: 0, attachment_count: 1, attachments: &attachment,
        subpass_count: 1, subpasses: &subpass, dependency_count: 0, dependencies: ptr::null() };
    Ok(create!(library, device, pass, RenderPassInfo, c"vkCreateRenderPass", "vkCreateRenderPass", c"vkDestroyRenderPass", "vkDestroyRenderPass"))
}

pub(in crate::loader::native::device) fn record_depth_clear(library: &Library, command: Handle, render_pass: Resource,
    framebuffer: Resource, extent: crate::Extent2d, depth: f32, stencil: u8) -> Result<(), GpuError> {
    let begin = direct_command!(library, c"vkCmdBeginRenderPass", "vkCmdBeginRenderPass", BeginRender);
    let end = direct_command!(library, c"vkCmdEndRenderPass", "vkCmdEndRenderPass", EndRender);
    let clear = [depth, f32::from_bits(u32::from(stencil)), 0.0, 0.0];
    let pass = RenderBegin { s_type: 43, next: ptr::null(), render_pass, framebuffer,
        area: Rect2d { x: 0, y: 0, width: extent.width(), height: extent.height() }, clear_count: 1, clear_values: &clear };
    // SAFETY: native attachment is in the correct layout; the clear-only pass and view remain owned through completion.
    unsafe { begin(command, &pass, 0); end(command); }
    Ok(())
}

pub(in crate::loader::native::device) fn graph_framebuffer<'a>(library: &Library, device: DeviceRef<'a>,
    pass: Resource, attachments: &[Resource], extent: crate::Extent2d) -> Result<OwnedResource<'a>, GpuError> {
    let info = FramebufferInfo { s_type: 37, next: ptr::null(), flags: 0,
        render_pass: pass, attachment_count: attachments.len() as u32, attachments: attachments.as_ptr(), width: extent.width(), height: extent.height(), layers: 1 };
    Ok(create!(library, device, info, FramebufferInfo, c"vkCreateFramebuffer", "vkCreateFramebuffer", c"vkDestroyFramebuffer", "vkDestroyFramebuffer"))
}

pub(in crate::loader::native::device) struct SpanGeometry {
    pub buffers: Vec<Resource>, pub offsets: Vec<u64>,
    pub index: Option<(Resource, u64, crate::api::IndexFormat)>,
}

pub(in crate::loader::native::device) struct GraphDrawCommands<'a> {
    pub pipeline: Resource,
    pub render_pass: Resource,
    pub framebuffer: Resource,
    pub layout: Resource,
    pub descriptor_set: Option<Resource>,
    pub extent: crate::Extent2d,
    pub clear: [f32; 4],
    pub depth_clear: Option<f32>,
    pub extra_clears: &'a [[f32; 4]],
    pub stencil_clear: u8,
    pub depth_only: bool,
    pub viewport: crate::api::Viewport,
    pub scissor: crate::api::Scissor,
    pub buffers: &'a [(Resource, u64)],
    pub index: Option<(Resource, u64, crate::api::IndexFormat)>,
    pub range: crate::api::DrawRange,
    pub instances: crate::api::DrawRange,
    pub base_vertex: i32,
    pub stencil_reference: Option<u8>,
    pub default_stencil_reference: Option<(u8, u8)>,
    pub blend_constant: Option<[f32; 4]>,
    pub additional: &'a [crate::native_device::DrawSpan<'a>],
    pub span_geometry: &'a [Option<SpanGeometry>],
    pub span_sets: &'a [Option<Resource>],
    pub indirect: Option<(Resource, u32, bool)>,
    pub begin_pass: bool,
    pub end_pass: bool,
}

type SetViewport = unsafe extern "system" fn(Handle, u32, u32, *const Viewport);
type SetScissor = unsafe extern "system" fn(Handle, u32, u32, *const Rect2d);
type SetBlendConstants = unsafe extern "system" fn(Handle, *const f32);
type SetStencilReference = unsafe extern "system" fn(Handle, u32, u32);
type BindIndex = unsafe extern "system" fn(Handle, Resource, u64, i32);
type BindGraphDescriptors = unsafe extern "system" fn(Handle, i32, Resource, u32, u32, *const Resource, u32, *const u32);
type DrawIndexed = unsafe extern "system" fn(Handle, u32, u32, u32, i32, u32);
type DrawIndirect = unsafe extern "system" fn(Handle, Resource, u64, u32, u32);

pub(in crate::loader::native::device) fn record_graph(library: &Library, command: Handle, draw: GraphDrawCommands<'_>) -> Result<(), GpuError> {
    let begin = direct_command!(library, c"vkCmdBeginRenderPass", "vkCmdBeginRenderPass", BeginRender);
    let bind_pipeline = direct_command!(library, c"vkCmdBindPipeline", "vkCmdBindPipeline", BindPipeline);
    let bind_vertices = direct_command!(library, c"vkCmdBindVertexBuffers", "vkCmdBindVertexBuffers", BindVertices);
    let bind_index = direct_command!(library, c"vkCmdBindIndexBuffer", "vkCmdBindIndexBuffer", BindIndex);
    let bind_descriptors = direct_command!(library, c"vkCmdBindDescriptorSets", "vkCmdBindDescriptorSets", BindGraphDescriptors);
    let set_viewport = direct_command!(library, c"vkCmdSetViewport", "vkCmdSetViewport", SetViewport);
    let set_scissor = direct_command!(library, c"vkCmdSetScissor", "vkCmdSetScissor", SetScissor);
    let set_blend_constants = if draw.blend_constant.is_some() { Some(direct_command!(library, c"vkCmdSetBlendConstants", "vkCmdSetBlendConstants", SetBlendConstants)) } else { None };
    let set_stencil_reference = if draw.default_stencil_reference.is_some() {
        Some(direct_command!(library, c"vkCmdSetStencilReference", "vkCmdSetStencilReference", SetStencilReference))
    } else { None };
    let draw_vertices = direct_command!(library, c"vkCmdDraw", "vkCmdDraw", Draw);
    let draw_indexed = direct_command!(library, c"vkCmdDrawIndexed", "vkCmdDrawIndexed", DrawIndexed);
    let indirect_commands = if draw.indirect.is_some() {
        Some((direct_command!(library, c"vkCmdDrawIndirect", "vkCmdDrawIndirect", DrawIndirect),
            direct_command!(library, c"vkCmdDrawIndexedIndirect", "vkCmdDrawIndexedIndirect", DrawIndirect)))
    } else { None };
    let end = direct_command!(library, c"vkCmdEndRenderPass", "vkCmdEndRenderPass", EndRender);
    let width = draw.extent.width();
    let height = draw.extent.height();
    // VkClearDepthStencilValue is f32 depth followed by u32 stencil; preserve the integer bits.
    let depth_clear = [draw.depth_clear.unwrap_or(1.0), f32::from_bits(u32::from(draw.stencil_clear)), 0.0, 0.0];
    let mut clear = Vec::with_capacity(5);
    if !draw.depth_only { clear.push(draw.clear); clear.extend_from_slice(draw.extra_clears); }
    if draw.depth_clear.is_some() { clear.push(depth_clear); }
    let pass = RenderBegin { s_type: 43, next: ptr::null(), render_pass: draw.render_pass, framebuffer: draw.framebuffer,
        area: Rect2d { x: 0, y: 0, width, height }, clear_count: clear.len() as u32, clear_values: clear.as_ptr() };
    let viewport = Viewport { x: draw.viewport.x, y: draw.viewport.y, width: draw.viewport.width,
        height: draw.viewport.height, min_depth: draw.viewport.min_depth, max_depth: draw.viewport.max_depth };
    let scissor = Rect2d { x: draw.scissor.x as i32, y: draw.scissor.y as i32,
        width: draw.scissor.extent.width(), height: draw.scissor.extent.height() };
    let (buffers, offsets): (Vec<_>, Vec<_>) = draw.buffers.iter().copied().unzip();
    // SAFETY: resource owners and command pool remain alive until completion;
    // target layout and vertex/index/instance ranges were checked by caller.
    unsafe {
        if draw.begin_pass { begin(command, &pass, 0); }
        bind_pipeline(command, 0, draw.pipeline);
        if let Some(set) = draw.descriptor_set { bind_descriptors(command, 0, draw.layout, 0, 1, &set, 0, ptr::null()); }
        set_viewport(command, 0, 1, &viewport);
        set_scissor(command, 0, 1, &scissor);
        if !buffers.is_empty() { bind_vertices(command, 0, buffers.len() as u32, buffers.as_ptr(), offsets.as_ptr()); }
        if let Some((buffer, offset, format)) = draw.index {
            bind_index(command, buffer, offset, if format == crate::api::IndexFormat::Uint16 { 0 } else { 1 });
        }
        let first = crate::native_device::DrawSpan { geometry: None, bindings: None, range: draw.range, instances: draw.instances, base_vertex: draw.base_vertex, stencil_reference: draw.stencil_reference, blend_constant: None, viewport: None, scissor: None };
        let mut active_blend = draw.blend_constant;
        if let (Some(set), Some(constant)) = (set_blend_constants, active_blend) { set(command, constant.as_ptr()); }
        let mut active_viewport = draw.viewport;
        let mut active_scissor = draw.scissor;
        let mut previous_override = false;
        let mut active_set = draw.descriptor_set;
        for (number, span) in std::iter::once(first).chain(draw.additional.iter().copied()).enumerate() {
            let geometry = number.checked_sub(1).and_then(|slot| draw.span_geometry[slot].as_ref());
            let set = number.checked_sub(1).and_then(|slot| draw.span_sets[slot]).or(draw.descriptor_set);
            if set != active_set {
                if let Some(set) = set { bind_descriptors(command, 0, draw.layout, 0, 1, &set, 0, ptr::null()); }
                active_set = set;
            }
            let span_index = geometry.map_or(draw.index, |g| g.index);
            if geometry.is_some() || previous_override {
                let (buffers, offsets) = geometry.map_or((&buffers, &offsets), |g| (&g.buffers, &g.offsets));
                if !buffers.is_empty() { bind_vertices(command, 0, buffers.len() as u32, buffers.as_ptr(), offsets.as_ptr()); }
                if let Some((buffer, offset, format)) = span_index {
                    bind_index(command, buffer, offset, if format == crate::api::IndexFormat::Uint16 { 0 } else { 1 });
                }
            }
            previous_override = geometry.is_some();
            let next_viewport = span.viewport.unwrap_or(draw.viewport);
            let next_scissor = span.scissor.unwrap_or(draw.scissor);
            if next_viewport != active_viewport {
                let native = Viewport { x: next_viewport.x, y: next_viewport.y, width: next_viewport.width, height: next_viewport.height, min_depth: next_viewport.min_depth, max_depth: next_viewport.max_depth };
                set_viewport(command, 0, 1, &native);
                active_viewport = next_viewport;
            }
            if next_scissor != active_scissor {
                let native = Rect2d { x: next_scissor.x as i32, y: next_scissor.y as i32, width: next_scissor.extent.width(), height: next_scissor.extent.height() };
                set_scissor(command, 0, 1, &native);
                active_scissor = next_scissor;
            }
            let next_blend = span.blend_constant.or(draw.blend_constant);
            if next_blend != active_blend {
                if let (Some(set), Some(constant)) = (set_blend_constants, next_blend) { set(command, constant.as_ptr()); }
                active_blend = next_blend;
            }
            if let (Some(set), Some((front, back))) = (set_stencil_reference, span.stencil_reference.map(|reference| (reference, reference)).or(draw.default_stencil_reference)) {
                if front == back { set(command, 3, u32::from(front)); }
                else { set(command, 1, u32::from(front)); set(command, 2, u32::from(back)); }
            }
            if let Some((buffer, stride, multi)) = draw.indirect {
                let (nonindexed, indexed) = indirect_commands.ok_or(GpuError::InvalidNativeHandle("indirect draw commands"))?;
                // Native multi-draw is optional. The admitted fixed material,
                // geometry and dynamic state are identical for every packet.
                let count = if multi { draw.additional.len() as u32 + 1 } else { 1 };
                let offset = number as u64 * u64::from(stride);
                if span_index.is_some() { indexed(command, buffer, offset, count, stride); }
                else { nonindexed(command, buffer, offset, count, stride); }
                if multi { break; }
            } else if span_index.is_some() {
                draw_indexed(command, span.range.count, span.instances.count, span.range.first, span.base_vertex, span.instances.first);
            } else {
                draw_vertices(command, span.range.count, span.instances.count, span.range.first, span.instances.first);
            }
        }
        if draw.end_pass { end(command); }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn analytic_triangle_contains_eighteen_pixels() {
        let rows = [0u8, 0b0111_1110, 0b0011_1100, 0b0011_1100, 0b0001_1000, 0b0001_1000, 0, 0];
        let mut pixels = Vec::new();
        for row in rows {
            for x in 0..8 {
                pixels.extend_from_slice(if row & (1 << x) != 0 { &GREEN } else { &BLACK });
            }
        }
        assert!(matches_pixels(&pixels));
        pixels[0] = 255;
        assert!(!matches_pixels(&pixels));
    }
}
