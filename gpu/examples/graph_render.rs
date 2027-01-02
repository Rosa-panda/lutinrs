//! Public, backend-independent persistent color graph usage.
use lutinrs_gpu::{Backend, BufferDescriptor, BufferUsage, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::api::{ColorTargetState, CullMode, DrawRange, FrontFace, IndexFormat, PrimitiveTopology, Scissor, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};
use lutinrs_gpu::native_device::{DrawRequest, IndexBufferBinding, NativeDevice, VertexBufferBinding};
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
    let restart = std::env::args().any(|arg| arg == "--restart");
    let descriptor = GraphRenderDescriptor {
        vertex: &vertex, fragment: &fragment, vertex_buffers: &layouts,
        color: ColorTargetState { format: TextureFormat::Rgba8Unorm, blend: None, write_mask: 0xf }, second_color: None, additional_colors: &[], blend_constant: [0.0; 4], alpha_to_coverage: false,
        depth: None, depth_bias: None, stencil: None, samples: 1, preserve_color: false, preserve_depth: false, topology: if restart { PrimitiveTopology::TriangleStrip } else { PrimitiveTopology::TriangleList }, front_face: FrontFace::CounterClockwise, cull: CullMode::None,
    };
    let pipeline = if restart { device.create_graph_strip_restart_pipeline(descriptor)? } else { device.create_graph_pipeline(descriptor)? };
    let ordinary = [
        -0.75f32, -0.75, 0.0, 1.0, 0.0, 1.0, 0.0,
        0.75, -0.75, 0.0, 1.0, 0.0, 1.0, 0.0,
        0.0, 0.75, 0.0, 1.0, 0.0, 1.0, 0.0,
    ];
    let separated = [
        -0.9f32,-0.7,0.0,1.0,0.0,1.0,0.0, -0.2,-0.7,0.0,1.0,0.0,1.0,0.0, -0.55,0.7,0.0,1.0,0.0,1.0,0.0,
        0.2,-0.7,0.0,1.0,0.0,1.0,0.0, 0.9,-0.7,0.0,1.0,0.0,1.0,0.0, 0.55,0.7,0.0,1.0,0.0,1.0,0.0,
    ];
    let values: &[f32] = if restart { &separated } else { &ordinary };
    let bytes: Vec<u8> = values.iter().copied().flat_map(f32::to_ne_bytes).collect();
    let vertices = device.create_buffer(BufferDescriptor::new(bytes.len() as u64, BufferUsage::VERTEX | BufferUsage::COPY_DESTINATION)?)?;
    device.write_buffer(&vertices, 0, &bytes)?;
    let indices_data: &[u16] = if restart { &[0,1,2,u16::MAX,3,4,5] } else { &[0,1,2] };
    let index_bytes: Vec<u8> = indices_data.iter().copied().flat_map(u16::to_ne_bytes).collect();
    let indices = if std::env::args().any(|arg| arg == "--immutable-indices") {
        device.create_immutable_index_buffer(index_bytes, IndexFormat::Uint16, lutinrs_gpu::native_device::BufferPlacement::DeviceLocal)?
    } else {
        let indices = device.create_buffer(BufferDescriptor::new(index_bytes.len() as u64, BufferUsage::INDEX | BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?)?;
        device.write_buffer(&indices, 0, &index_bytes)?;
        indices
    };
    let target = device.create_texture(TextureDescriptor::new(
        Extent2d::new(8, 8)?, TextureFormat::Rgba8Unorm, 1, 1,
        TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE,
    )?)?;
    let buffers = [VertexBufferBinding { buffer: &vertices, offset: 0 }];
    let draw = DrawRequest { vertex_buffers: &buffers, index: Some(IndexBufferBinding { buffer: &indices, offset: 0, format: IndexFormat::Uint16 }),
        range: DrawRange { first: 0, count: indices_data.len() as u32 }, instances: DrawRange { first: 0, count: 2 }, base_vertex: 0, stencil_reference: None, blend_constant: None, bindings: &[], depth: None, second_color: None, additional_colors: &[], resolve: None, viewport: None, scissor: if restart { None } else { Some(Scissor { x: 0, y: 0, extent: Extent2d::new(4, 8)? }) } };
    if std::env::args().any(|arg| arg == "--indirect") {
        let packet = lutinrs_gpu::native_device::IndirectDrawArguments { range: draw.range, instances: draw.instances, base_vertex: draw.base_vertex };
        let arguments = device.create_indirect_draws(&[packet, packet], true)?;
        device.draw_graph_indirect(&pipeline, &target, 0, draw, &arguments, [0.0, 0.0, 0.0, 1.0])?;
    } else {
        device.draw_graph(&pipeline, &target, 0, draw, [0.0, 0.0, 0.0, 1.0])?;
    }
    let mut pixels = vec![0; 8 * 8 * 4];
    device.read_texture(&target, 0, &mut pixels)?;
    let green = pixels.as_chunks::<4>().0.iter().filter(|pixel| **pixel == [0, 255, 0, 255]).count();
    if restart {
        let rows = pixels.as_chunks::<32>().0;
        assert!(rows.iter().any(|row| row[..8].as_chunks::<4>().0.contains(&[0,255,0,255])));
        assert!(rows.iter().any(|row| row[24..].as_chunks::<4>().0.contains(&[0,255,0,255])));
        assert!(rows.iter().all(|row| row[12..20].as_chunks::<4>().0.iter().all(|pixel| *pixel == [0,0,0,255])));
    } else { assert_eq!(green, 9); }
    assert!(pixels.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0, 255, 0, 255] || *pixel == [0, 0, 0, 255]));
    println!("Persistent {backend:?} graph indexed/instanced draw: 9 scissored green pixels");
    Ok(())
}
