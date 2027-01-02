//! Native graph samples an initialized volume, cube direction and fixed array layer.
use lutinrs_gpu::{Backend, BufferDescriptor, BufferUsage, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::api::{ColorTargetState, CullMode, DrawRange, FrontFace, IndexFormat, PrimitiveTopology, Scissor, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};
use lutinrs_gpu::native_device::{DrawRequest, GraphBinding, GraphBindingResource, IndexBufferBinding, NativeDevice, VertexBufferBinding};
use lutinrs_gpu::render_plan::GraphRenderDescriptor;
use lutinrs_gpu::shader::{Float, Float2, Float3, Float4, Graph};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let mut vertex = Graph::new()?;
    let position = vertex.input::<Float4>(0)?;
    let color = vertex.input::<Float3>(1)?;
    let varying = vertex.varying(0, color)?;
    let vertex = vertex.vertex(position, &[varying])?;
    let mut fragment = Graph::new()?;
    let volume = fragment.texture3d(0)?;
    let cube = fragment.texture_cube(1)?;
    let sampler = fragment.sampler(2)?;
    let array = fragment.texture2d_array(3)?;
    let line = fragment.texture1d(4)?;
    let center = fragment.constant::<Float3>(&[0.5, 0.5, 0.5])?;
    let direction = fragment.constant::<Float3>(&[1.0, 0.0, 0.0])?;
    let lod = fragment.constant::<Float>(&[0.0])?;
    let (a,b)=if std::env::args().any(|arg|arg=="--gradient") {
        let dx=fragment.constant::<Float3>(&[0.0,0.125,0.0])?;
        let dy=fragment.constant::<Float3>(&[0.0,0.0,0.125])?;
        (fragment.sample_spatial_grad(volume,sampler,center,dx,dy)?,fragment.sample_spatial_grad(cube,sampler,direction,dx,dy)?)
    } else { (fragment.sample_spatial_lod(volume,sampler,center,lod)?,fragment.sample_spatial_lod(cube,sampler,direction,lod)?) };
    let uv = fragment.constant::<Float2>(&[0.5, 0.5])?;
    let c=if std::env::args().any(|arg|arg=="--gradient") {
        let dx=fragment.constant::<Float2>(&[0.125,0.0])?;let dy=fragment.constant::<Float2>(&[0.0,0.125])?;
        let layer=fragment.constant::<Float>(&[9.0])?;
        fragment.sample_array_dynamic_grad(array,sampler,uv,layer,2,dx,dy)?
    } else { fragment.sample_array_lod(array,sampler,uv,1,lod)? };
    let output = fragment.mul(a, b)?;
    let output = fragment.mul(output, c)?;
    let u = fragment.constant::<Float>(&[0.5])?;
    let d = fragment.sample_line(line, sampler, u)?;
    let output = fragment.mul(output, d)?;
    let output = if std::env::args().any(|arg| arg == "--line-levels") {
        let levels = fragment.texture_levels1d(line)?;
        let minus = fragment.constant::<Float>(&[-1.5])?;
        let one = fragment.constant::<Float>(&[1.0])?;
        let positive = fragment.mod_floor(minus, one)?;
        let negative = fragment.rem_trunc(minus, one)?;
        let parity = fragment.sub(positive, negative)?;
        let scale = fragment.mul(levels, parity)?;
        fragment.scale(output, scale)?
    } else { output };
    let fragment = fragment.fragment(output)?;

    let attributes = [
        VertexAttribute { location: 0, offset: 0, format: VertexFormat::Float32x4 },
        VertexAttribute { location: 1, offset: 16, format: VertexFormat::Float32x3 },
    ];
    let layouts = [VertexBufferLayout { stride: 28, step: VertexStepMode::Vertex, attributes: &attributes }];
    let pipeline = device.create_graph_pipeline(GraphRenderDescriptor {
        vertex: &vertex, fragment: &fragment, vertex_buffers: &layouts,
        color: ColorTargetState { format: TextureFormat::Rgba8Unorm, blend: None, write_mask: 0xf }, second_color: None, additional_colors: &[], blend_constant: [0.0; 4], alpha_to_coverage: false,
        depth: None, depth_bias: None, stencil: None, samples: 1, preserve_color: false, preserve_depth: false, topology: PrimitiveTopology::TriangleList, front_face: FrontFace::CounterClockwise, cull: CullMode::None,
    })?;
    let values = [
        -0.75f32, -0.75, 0.0, 1.0, 0.0, 1.0, 0.0,
        0.75, -0.75, 0.0, 1.0, 0.0, 1.0, 0.0,
        0.0, 0.75, 0.0, 1.0, 0.0, 1.0, 0.0,
    ];
    let bytes: Vec<u8> = values.into_iter().flat_map(f32::to_ne_bytes).collect();
    let vertices = device.create_buffer(BufferDescriptor::new(bytes.len() as u64, BufferUsage::VERTEX | BufferUsage::COPY_DESTINATION)?)?;
    device.write_buffer(&vertices, 0, &bytes)?;
    let indices = device.create_buffer(BufferDescriptor::new(6, BufferUsage::INDEX | BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?)?;
    let index_bytes: Vec<u8> = [0u16, 1, 2].into_iter().flat_map(u16::to_ne_bytes).collect();
    device.write_buffer(&indices, 0, &index_bytes)?;
    let target = device.create_texture(TextureDescriptor::new(
        Extent2d::new(8, 8)?, TextureFormat::Rgba8Unorm, 1, 1,
        TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE,
    )?)?;
    use lutinrs_gpu::image::{Extent3d, ImageDescriptor, ImageShape, ImageFormat, ImageUsage, ImageViewDescriptor, ImageAspect, ViewDimension};
    let usage = ImageUsage::SAMPLED | ImageUsage::COPY_DESTINATION;
    let volume = device.create_image(ImageDescriptor::new(ImageShape::D3(Extent3d::new(2, 2, 2)?), ImageFormat::Rgba8Unorm, 1, 1, usage)?)?;
    device.upload_image(&volume, 0, 0, &[0, 255, 0, 255].repeat(8))?;
    let cube = device.create_image(ImageDescriptor::new(ImageShape::Cube { size: 2, cubes: 1 }, ImageFormat::Rgba8Unorm, 1, 1, usage)?)?;
    for face in 0..6 { device.upload_image(&cube, 0, face, &[0, 255, 0, 255].repeat(4))?; }
    let volume_view = device.create_image_view(&volume, ImageViewDescriptor { dimension: ViewDimension::D3, aspect: ImageAspect::Color, base_mip: 0, mip_count: 1, base_layer: 0, layer_count: 1 })?;
    let cube_view = device.create_image_view(&cube, ImageViewDescriptor { dimension: ViewDimension::Cube, aspect: ImageAspect::Color, base_mip: 0, mip_count: 1, base_layer: 0, layer_count: 6 })?;
    let array = device.create_image(ImageDescriptor::new(ImageShape::D2 { width: 2, height: 2, layers: 2 }, ImageFormat::Rgba8Unorm, 1, 1, usage)?)?;
    device.upload_image(&array, 0, 0, &[255, 0, 0, 255].repeat(4))?;
    device.upload_image(&array, 0, 1, &[0, 255, 0, 255].repeat(4))?;
    let array_view = device.create_image_view(&array, ImageViewDescriptor { dimension: ViewDimension::D2Array, aspect: ImageAspect::Color, base_mip: 0, mip_count: 1, base_layer: 0, layer_count: 2 })?;
    let line = device.create_image(ImageDescriptor::new(ImageShape::D1 { width: 2, layers: 1 }, ImageFormat::Rgba8Unorm, 1, 1, usage)?)?;
    device.upload_image(&line, 0, 0, &[0,255,0,255].repeat(2))?;
    let line_view = device.create_image_view(&line, ImageViewDescriptor { dimension: ViewDimension::D1, aspect: ImageAspect::Color, base_mip: 0, mip_count: 1, base_layer: 0, layer_count: 1 })?;
    let sampler = device.create_sampler(lutinrs_gpu::api::SamplerDescriptor::default())?;
    let bindings = [GraphBinding { binding: 0, resource: GraphBindingResource::ShapedTexture(&volume_view) }, GraphBinding { binding: 1, resource: GraphBindingResource::ShapedTexture(&cube_view) }, GraphBinding { binding: 2, resource: GraphBindingResource::Sampler(&sampler) }, GraphBinding { binding: 3, resource: GraphBindingResource::ShapedTexture(&array_view) }, GraphBinding { binding: 4, resource: GraphBindingResource::ShapedTexture(&line_view) }];
    let buffers = [VertexBufferBinding { buffer: &vertices, offset: 0 }];
    let draw = DrawRequest { vertex_buffers: &buffers, index: Some(IndexBufferBinding { buffer: &indices, offset: 0, format: IndexFormat::Uint16 }),
        range: DrawRange { first: 0, count: 3 }, instances: DrawRange { first: 0, count: 2 }, base_vertex: 0, stencil_reference: None, blend_constant: None, bindings: &bindings, depth: None, second_color: None, additional_colors: &[], resolve: None, viewport: None, scissor: Some(Scissor { x: 0, y: 0, extent: Extent2d::new(4, 8)? }) };
    device.draw_graph(&pipeline, &target, 0, draw, [0.0, 0.0, 0.0, 1.0])?;
    let mut pixels = vec![0; 8 * 8 * 4];
    device.read_texture(&target, 0, &mut pixels)?;
    let green = pixels.as_chunks::<4>().0.iter().filter(|pixel| **pixel == [0, 255, 0, 255]).count();
    assert_eq!(green, 9);
    assert!(pixels.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0, 255, 0, 255] || *pixel == [0, 0, 0, 255]));
    println!("Persistent {backend:?} graph indexed/instanced draw: 9 scissored spatial-texture green pixels");
    Ok(())
}
