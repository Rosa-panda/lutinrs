//! Two depth-tested draws in one retained native pass and submission.
use lutinrs_gpu::{Backend, BufferDescriptor, BufferUsage, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::api::{ColorTargetState, CullMode, DrawRange, FrontFace, CompareFunction, DepthState, IndexFormat, PrimitiveTopology, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};
use lutinrs_gpu::native_device::{BufferPlacement, DepthTarget, DrawGeometry, DrawRequest, DrawSpan, IndexBufferBinding, NativeDevice, VertexBufferBinding};
use lutinrs_gpu::render_plan::GraphRenderDescriptor;
use lutinrs_gpu::shader::{Float, Float3, Float4, Graph};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let mut vertex = Graph::new()?;
    let position = vertex.input::<Float4>(0)?;
    let color = vertex.input::<Float3>(1)?;
    let varying = vertex.varying(0, color)?;
    let vertex = vertex.vertex(position, &[varying])?;
    let mut fragment = Graph::new()?;
    let color = fragment.input::<Float3>(0)?;
    let alpha = fragment.constant::<Float>(&[1.0])?;
    let output = fragment.rgba(color, alpha)?;
    let fragment = fragment.fragment(output)?;

    let attributes = [
        VertexAttribute { location: 0, offset: 0, format: VertexFormat::Float32x4 },
        VertexAttribute { location: 1, offset: 16, format: VertexFormat::Float32x3 },
    ];
    let layouts = [VertexBufferLayout { stride: 28, step: VertexStepMode::Vertex, attributes: &attributes }];
    let descriptor = GraphRenderDescriptor {
        vertex: &vertex, fragment: &fragment, vertex_buffers: &layouts,
        color: ColorTargetState { format: TextureFormat::Rgba8Unorm, blend: None, write_mask: 0xf }, second_color: None, additional_colors: &[], blend_constant: [0.0; 4], alpha_to_coverage: false,
        depth: Some(DepthState { format: TextureFormat::Depth32Float, write: true, compare: CompareFunction::Less }), depth_bias: None, stencil: None, samples: 1, preserve_color: false, preserve_depth: false, topology: PrimitiveTopology::TriangleList, front_face: FrontFace::CounterClockwise, cull: CullMode::None,
    };
    let pipeline = device.create_graph_pipeline(descriptor)?;
    let values = [
        -0.75f32, -0.75, 0.2, 1.0, 0.0, 1.0, 0.0,
        0.75, -0.75, 0.2, 1.0, 0.0, 1.0, 0.0,
        0.0, 0.75, 0.2, 1.0, 0.0, 1.0, 0.0,
        -0.75, -0.75, 0.8, 1.0, 1.0, 0.0, 0.0,
        0.75, -0.75, 0.8, 1.0, 1.0, 0.0, 0.0,
        0.0, 0.75, 0.8, 1.0, 1.0, 0.0, 0.0,
    ];
    let bytes: Vec<u8> = values.into_iter().flat_map(f32::to_ne_bytes).collect();
    let vertices = device.create_buffer_with_placement(BufferDescriptor::new(bytes.len() as u64, BufferUsage::VERTEX | BufferUsage::COPY_DESTINATION)?, BufferPlacement::DeviceLocal)?;
    device.write_buffer(&vertices, 0, &bytes)?;
    let target = device.create_texture(TextureDescriptor::new(
        Extent2d::new(8, 8)?, TextureFormat::Rgba8Unorm, 1, 1,
        TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE,
    )?)?;
    let depth = device.create_texture(TextureDescriptor::new(Extent2d::new(8, 8)?, TextureFormat::Depth32Float, 1, 1, TextureUsage::RENDER_ATTACHMENT)?)?;
    let buffers = [VertexBufferBinding { buffer: &vertices, offset: 0 }];
    let draw = DrawRequest { vertex_buffers: &buffers, index: None,
        range: DrawRange { first: 0, count: 3 }, instances: DrawRange { first: 0, count: 1 }, base_vertex: 0, stencil_reference: None, blend_constant: None, bindings: &[], depth: Some(DepthTarget { texture: &depth, mip: 0, clear: 1.0, stencil_clear: 0 }), second_color: None, additional_colors: &[], resolve: None, viewport: None, scissor: None };
    let indices = device.create_buffer(BufferDescriptor::new(8, BufferUsage::INDEX | BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?)?;
    device.write_buffer(&indices, 0, &[0, 0, 1, 0, 2, 0, 0, 0])?;
    let far_buffers = [VertexBufferBinding { buffer: &vertices, offset: 84 }];
    let additional = [
        DrawSpan { bindings: None, geometry: Some(DrawGeometry { vertex_buffers: &far_buffers, index: Some(IndexBufferBinding { buffer: &indices, offset: 0, format: IndexFormat::Uint16 }) }),
            range: DrawRange { first: 0, count: 3 }, instances: DrawRange { first: 0, count: 1 }, base_vertex: 0, stencil_reference: None, blend_constant: None, viewport: None, scissor: None },
        DrawSpan { bindings: None, geometry: None, range: DrawRange { first: 0, count: 3 }, instances: DrawRange { first: 0, count: 1 }, base_vertex: 0, stencil_reference: None, blend_constant: None, viewport: None, scissor: None },
    ];
    device.draw_graph_batch(&pipeline, &target, 0, draw, &additional, [0.0, 0.0, 0.0, 1.0])?;
    let mut pixels = vec![0; 8 * 8 * 4];
    device.read_texture(&target, 0, &mut pixels)?;
    let green = pixels.as_chunks::<4>().0.iter().filter(|pixel| **pixel == [0, 255, 0, 255]).count();
    assert_eq!(green, 18);
    assert!(pixels.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0, 255, 0, 255] || *pixel == [0, 0, 0, 255]));
    println!("Persistent {backend:?} graph depth-tested batch draw: 18 green pixels");
    Ok(())
}
