//! Write an ordinary stencil mask, then use it to restrict a color draw.
use lutinrs_gpu::{Backend, BufferDescriptor, BufferUsage, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::api::{ColorTargetState, CompareFunction, CullMode, DepthState, DrawRange, FrontFace, PrimitiveTopology, StencilFace, StencilMasks, StencilOperation, StencilState, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};
use lutinrs_gpu::native_device::{DepthTarget, DrawRequest, NativeDevice, VertexBufferBinding};
use lutinrs_gpu::render_plan::{GraphDepthDescriptor, GraphRenderDescriptor};
use lutinrs_gpu::shader::{Float4, Graph};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let mut vertex = Graph::new()?;
    let position = vertex.input::<Float4>(0)?;
    let vertex = vertex.vertex(position, &[])?;
    let attrs = [VertexAttribute { location: 0, offset: 0, format: VertexFormat::Float32x4 }];
    let layouts = [VertexBufferLayout { stride: 16, step: VertexStepMode::Vertex, attributes: &attrs }];
    let depth_state = DepthState { format: TextureFormat::Depth32FloatStencil8, write: false, compare: CompareFunction::Always };
    let write = StencilFace { compare: CompareFunction::Always, fail: StencilOperation::Keep, depth_fail: StencilOperation::Keep, pass: StencilOperation::Replace };
    let read = StencilFace { compare: CompareFunction::Equal, fail: StencilOperation::Keep, depth_fail: StencilOperation::Keep, pass: StencilOperation::Keep };
    let separate = std::env::args().any(|arg| arg == "--face-masks");
    let mask = device.create_depth_graph_pipeline(GraphDepthDescriptor { vertex: &vertex, vertex_buffers: &layouts,
        depth: depth_state, depth_bias: None, stencil: Some(StencilState { front: write, back: write, read_mask: 255, write_mask: 255, reference: 1, back_masks: separate.then_some(StencilMasks { read_mask: 3, write_mask: 3, reference: 2 }) }),
        preserve_depth: false, topology: PrimitiveTopology::TriangleList, front_face: FrontFace::CounterClockwise, cull: CullMode::None })?;
    let extent = Extent2d::new(8, 8)?;
    let depth = device.create_texture(TextureDescriptor::new(extent, TextureFormat::Depth32FloatStencil8, 1, 1, TextureUsage::RENDER_ATTACHMENT)?)?;
    let data = [-0.75f32,-0.75,0.2,1.0, 0.75,-0.75,0.2,1.0, 0.0,0.75,0.2,1.0,
        -1.0,-1.0,0.0,1.0, 3.0,-1.0,0.0,1.0, -1.0,3.0,0.0,1.0];
    let bytes: Vec<_> = data.into_iter().flat_map(f32::to_ne_bytes).collect();
    let buffer = device.create_buffer(BufferDescriptor::new(bytes.len() as u64, BufferUsage::VERTEX | BufferUsage::COPY_DESTINATION)?)?;
    device.write_buffer(&buffer, 0, &bytes)?;
    let buffers = [VertexBufferBinding { buffer: &buffer, offset: 0 }];
    let request = DrawRequest { vertex_buffers: &buffers, index: None, range: DrawRange { first: 0, count: 3 },
        instances: DrawRange { first: 0, count: 1 }, base_vertex: 0, stencil_reference: if separate { None } else { Some(7) }, blend_constant: None, bindings: &[], depth: None, second_color: None, additional_colors: &[], resolve: None, viewport: None, scissor: None };
    let depth_target = DepthTarget { texture: &depth, mip: 0, clear: 1.0, stencil_clear: 0 };
    device.draw_depth_graph(&mask, depth_target, request, &[])?;

    let mut fragment = Graph::new()?;
    let color = fragment.constant::<Float4>(&[0.0,1.0,0.0,1.0])?;
    let fragment = fragment.fragment(color)?;
    let pipeline = device.create_graph_pipeline(GraphRenderDescriptor { vertex: &vertex, fragment: &fragment, vertex_buffers: &layouts,
        color: ColorTargetState { format: TextureFormat::Rgba8Unorm, blend: None, write_mask: 0xf }, second_color: None, additional_colors: &[], blend_constant: [0.0; 4], alpha_to_coverage: false,
        depth: Some(depth_state), depth_bias: None, stencil: Some(StencilState { front: read, back: read, read_mask: 255, write_mask: 0, reference: 1, back_masks: separate.then_some(StencilMasks { read_mask: 3, write_mask: 0, reference: 2 }) }),
        samples: 1, preserve_color: false, preserve_depth: true, topology: PrimitiveTopology::TriangleList,
        front_face: FrontFace::CounterClockwise, cull: CullMode::None })?;
    let target = device.create_texture(TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm, 1, 1, TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE)?)?;
    device.draw_graph(&pipeline, &target, 0, DrawRequest { range: DrawRange { first: 3, count: 3 }, depth: Some(depth_target), ..request }, [0.0,0.0,0.0,1.0])?;
    let mut pixels = [0; 256];
    device.read_texture(&target, 0, &mut pixels)?;
    assert_eq!(pixels.as_chunks::<4>().0.iter().filter(|pixel| **pixel == [0,255,0,255]).count(), 18);
    println!("{backend:?}: native stencil mask and preserved stencil test");
    Ok(())
}
