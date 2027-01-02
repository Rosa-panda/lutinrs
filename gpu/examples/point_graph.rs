//! Draw four ordinary single-pixel points on either native backend.
use lutinrs_gpu::{Backend, BufferDescriptor, BufferUsage, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::api::{ColorTargetState, CullMode, DrawRange, FrontFace, PrimitiveTopology, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};
use lutinrs_gpu::native_device::{DrawRequest, NativeDevice, VertexBufferBinding};
use lutinrs_gpu::render_plan::GraphRenderDescriptor;
use lutinrs_gpu::shader::{Float, Float4, Graph};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os="macos", target_os="ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let mut vertex = Graph::new()?;
    let position = vertex.input::<Float4>(0)?;
    let dynamic=std::env::args().any(|arg|arg=="--dynamic");
    let large = dynamic || std::env::args().any(|arg| arg == "--large");
    let ids = std::env::args().any(|arg| arg == "--ids");
    let varyings = if ids {
        let index = vertex.vertex_index_as_float()?; let instance = vertex.instance_index_as_float()?;
        let four = vertex.constant::<Float>(&[4.0])?; let index = vertex.div(index, four)?;
        let color = vertex.vec4(index, instance, index, instance)?;
        vec![vertex.varying(0, color)?]
    } else { Vec::new() };
    let vertex = if dynamic {
        let index=vertex.vertex_index_as_float()?;let one=vertex.constant::<Float>(&[1.0])?;let size=vertex.add(index,one)?;
        vertex.vertex_points_dynamic(position,&varyings,size,3)?
    } else if large { vertex.vertex_points_size(position, &varyings, 3)? } else { vertex.vertex_points(position, &varyings)? };
    let mut fragment = Graph::new()?;
    let sprite = std::env::args().any(|arg| arg == "--sprite");
    let screen = std::env::args().any(|arg| arg == "--screen");
    let color = if ids { fragment.input::<Float4>(0)? } else if screen {
        let position = fragment.fragment_position()?;
        let x = fragment.extract(position, 0)?; let y = fragment.extract(position, 1)?;
        let scale = fragment.constant::<Float>(&[8.0])?;
        let x = fragment.div(x, scale)?; let y = fragment.div(y, scale)?;
        let front = fragment.front_facing()?; let one = fragment.constant::<Float>(&[1.0])?;
        fragment.vec4(x, y, front, one)?
    } else if sprite {
        let coordinate = fragment.point_coord()?;
        let x = fragment.extract(coordinate, 0)?; let y = fragment.extract(coordinate, 1)?;
        let zero = fragment.constant::<Float>(&[0.0])?; let one = fragment.constant::<Float>(&[1.0])?;
        fragment.vec4(x, y, zero, one)?
    } else { fragment.constant::<Float4>(&[0.0,1.0,0.0,1.0])? };
    let fragment = fragment.fragment(color)?;
    let attrs = [VertexAttribute { location: 0, offset: 0, format: VertexFormat::Float32x4 }];
    let layouts = [VertexBufferLayout { stride: 16, step: VertexStepMode::Vertex, attributes: &attrs }];
    let pipeline = device.create_graph_pipeline(GraphRenderDescriptor { vertex: &vertex, fragment: &fragment, vertex_buffers: &layouts,
        color: ColorTargetState { format: TextureFormat::Rgba8Unorm, blend: None, write_mask: 0xf },
        second_color: None, additional_colors: &[], blend_constant: [0.0;4], alpha_to_coverage: false, depth: None, depth_bias: None, stencil: None,
        samples: 1, preserve_color: false, preserve_depth: false, topology: PrimitiveTopology::PointList,
        front_face: FrontFace::CounterClockwise, cull: CullMode::None })?;
    let data = [-0.625f32,-0.625,0.0,1.0, 0.625,-0.625,0.0,1.0, -0.625,0.625,0.0,1.0, 0.625,0.625,0.0,1.0];
    let bytes: Vec<_> = data.into_iter().flat_map(f32::to_ne_bytes).collect();
    let buffer = device.create_buffer(BufferDescriptor::new(bytes.len() as u64, BufferUsage::VERTEX | BufferUsage::COPY_DESTINATION)?)?;
    device.write_buffer(&buffer, 0, &bytes)?;
    let texture = device.create_texture(TextureDescriptor::new(Extent2d::new(8,8)?, TextureFormat::Rgba8Unorm, 1, 1,
        TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE)?)?;
    let buffers = [VertexBufferBinding { buffer: &buffer, offset: 0 }];
    device.draw_graph(&pipeline, &texture, 0, DrawRequest { vertex_buffers: &buffers, index: None,
        range: DrawRange { first: 0, count: 4 }, instances: DrawRange { first: u32::from(ids), count: 1 }, base_vertex: 0, stencil_reference: None, blend_constant: None,
        bindings: &[], depth: None, second_color: None, additional_colors: &[], resolve: None, viewport: None, scissor: None }, [0.0,0.0,0.0,1.0])?;
    let mut pixels = [0;256];
    device.read_texture(&texture, 0, &mut pixels)?;
    let colored = pixels.as_chunks::<4>().0.iter().filter(|pixel| **pixel == [0,255,0,255]).count();
    if ids {
        let visible = pixels.as_chunks::<4>().0.iter().filter(|pixel| pixel[1] == 255 && pixel[3] == 255).count();
        assert!((4..=64).contains(&visible));
        assert!(pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[0] > 100 && pixel[1] == 255));
    } else if sprite || screen {
        let visible = pixels.as_chunks::<4>().0.iter().filter(|pixel| pixel[0] != 0 || pixel[1] != 0).count();
        assert!((1..=64).contains(&visible));
    } else if large { assert!((5..=64).contains(&colored)); } else { assert_eq!(colored, 4); }
    println!("{backend:?}: four one-pixel points");
    Ok(())
}
