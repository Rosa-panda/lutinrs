//! Local consumer: typed matrix uniform, sampled 2D texture and sampler.
use lutinrs_gpu::{Backend, BufferDescriptor, BufferUsage, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::api::{AddressMode, BorderColor, ColorTargetState, PolygonMode, CullMode, DrawRange, FilterMode, FrontFace, PrimitiveTopology, SamplerDescriptor, Scissor, TextureAspect, TextureViewDescriptor, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};
use lutinrs_gpu::native_device::{DrawRequest, DrawSpan, GraphBinding, GraphBindingResource, NativeDevice, VertexBufferBinding};
use lutinrs_gpu::render_plan::GraphRenderDescriptor;
use lutinrs_gpu::shader::{BindingKind, ValueKind, Float, Float2, Float4, Graph, Interpolation};
use lutinrs_gpu::uniform::{UniformData, UniformArena};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let palette = std::env::args().any(|arg| arg == "--palette");
    let mut vertex = Graph::new()?;
    let position = vertex.input::<Float4>(0)?;
    let uv = vertex.input::<Float2>(1)?;
    let position = if palette {
        let matrices = vertex.uniform_mat4_array(2, 2)?;
        let index = vertex.vertex_uint_input_as_float::<Float>(2)?;
        vertex.transform_palette_dynamic(matrices, index, position)?
    } else {
        let matrix = vertex.uniform_mat4(2)?;
        vertex.transform(matrix, position)?
    };
    let interpolation = if std::env::args().any(|arg| arg == "--flat") { Interpolation::Flat }
        else if std::env::args().any(|arg| arg == "--no-perspective") { Interpolation::NoPerspective }
        else { Interpolation::Perspective };
    let varying = vertex.varying_interpolated(0, uv, interpolation)?;
    let vertex = vertex.vertex(position, &[varying])?;
    let signed_16 = std::env::args().any(|arg| arg == "--r16-snorm");
    let signed_bc = std::env::args().any(|arg| arg == "--bc4-snorm");
    let signed_texture = signed_16 || signed_bc;
    let mut fragment = Graph::new()?;
    let uv = fragment.input_interpolated::<Float2>(0, interpolation)?;
    let border = std::env::args().any(|arg| arg == "--border");
    let uv = if border { fragment.constant::<Float2>(&[2.0, 2.0])? } else { uv };
    let texture_input = fragment.texture2d(0)?;
    let sampler_input = fragment.sampler(1)?;
    let tint = fragment.uniform::<Float4>(3)?;
    let tint = fragment.load_uniform(tint)?;
    let offset_sample = std::env::args().any(|arg| arg == "--sample-offset");
    let texel = if std::env::args().any(|arg|arg=="--gather") {
        let average=fragment.gather_color_average(texture_input,sampler_input,uv,1)?;
        let zero=fragment.constant::<Float>(&[0.0])?;let one=fragment.constant::<Float>(&[1.0])?;
        fragment.vec4(zero,average,zero,one)?
    } else if offset_sample {
        let origin = fragment.constant::<Float2>(&[0.25,0.25])?;
        let lod = fragment.constant::<Float>(&[0.0])?;
        fragment.sample_offset_lod(texture_input, sampler_input, origin, lod, [1,0])?
    } else if std::env::args().any(|arg| arg == "--gradient") {
        let dx = fragment.derivative_x(uv)?; let dy = fragment.derivative_y(uv)?;
        fragment.sample_grad(texture_input, sampler_input, uv, dx, dy)?
    } else if std::env::args().any(|arg| arg == "--bias") {
        let bias = fragment.constant::<Float>(&[0.5])?;
        fragment.sample_bias(texture_input, sampler_input, uv, bias)?
    } else { fragment.sample(texture_input, sampler_input, uv)? };
    let texel = if std::env::args().any(|arg| arg == "--extent") {
        let size = fragment.texture_extent2d(texture_input)?;
        let width = fragment.extract(size, 0)?;
        let expected = if std::env::args().any(|arg| arg == "--bc1" || arg == "--bc1-srgb" || arg == "--bc4-snorm" || arg == "--r16-snorm") { 4.0 } else { 2.0 };
        let expected = fragment.constant::<Float>(&[expected])?;
        let factor = fragment.div(width, expected)?;
        let levels = fragment.texture_levels2d(texture_input)?;
        let factor = fragment.mul(factor, levels)?; // all example source views are single-level
        fragment.scale(texel, factor)?
    } else { texel };
    let texel = if signed_texture {
        let red = fragment.extract(texel, 0)?;
        let one = fragment.constant::<Float>(&[1.0])?;
        let two = fragment.constant::<Float>(&[2.0])?;
        let zero = fragment.constant::<Float>(&[0.0])?;
        let red = fragment.add(red, one)?;
        let red = fragment.div(red, two)?;
        fragment.vec4(red, zero, zero, one)?
    } else { texel };
    let extent_mip = std::env::args().any(|arg| arg == "--extent-mip");
    let texel = if extent_mip {
        let extent = fragment.texture_extent2d_at(texture_input, 1)?;
        let width = fragment.extract(extent, 0)?;
        fragment.scale(texel, width)?
    } else { texel };
    let output = fragment.mul(texel, tint)?;
    let fragment = fragment.fragment(output)?;
    let mut attributes = vec![
        VertexAttribute { location: 0, offset: 0, format: VertexFormat::Float32x4 },
        VertexAttribute { location: 1, offset: 16, format: VertexFormat::Float32x2 },
    ];
    if palette { attributes.push(VertexAttribute { location: 2, offset: 24, format: VertexFormat::Uint32 }); }
    let layouts = [VertexBufferLayout { stride: if palette { 28 } else { 24 }, step: VertexStepMode::Vertex, attributes: &attributes }];
    let wireframe = std::env::args().any(|arg| arg == "--wireframe");
    let pipeline = device.create_graph_pipeline_mode(GraphRenderDescriptor {
        vertex: &vertex, fragment: &fragment, vertex_buffers: &layouts,
        color: ColorTargetState { format: TextureFormat::Rgba8Unorm, blend: None, write_mask: 0xf }, second_color: None, additional_colors: &[], blend_constant: [0.0; 4], alpha_to_coverage: false,
        depth: None, depth_bias: None, stencil: None, samples: 1, preserve_color: false, preserve_depth: false, topology: PrimitiveTopology::TriangleList, front_face: FrontFace::CounterClockwise, cull: CullMode::None,
    }, if wireframe { PolygonMode::Line } else { PolygonMode::Fill })?;
    let values = [-0.75f32, -0.75, 0.0, 1.0, 0.0, 0.0,
        0.75, -0.75, 0.0, 1.0, 1.0, 0.0, 0.0, 0.75, 0.0, 1.0, 0.5, 1.0];
    let mut bytes = Vec::new();
    for value in values.as_chunks::<6>().0 {
        bytes.extend(value.iter().copied().flat_map(f32::to_ne_bytes));
        if palette { bytes.extend_from_slice(&1u32.to_ne_bytes()); }
    }
    let vertices = device.create_buffer(BufferDescriptor::new(bytes.len() as u64, BufferUsage::VERTEX | BufferUsage::COPY_DESTINATION)?)?;
    device.write_buffer(&vertices, 0, &bytes)?;
    let texture = device.create_texture(TextureDescriptor::new(
        Extent2d::new(2, 2)?, TextureFormat::Rgba8Unorm, if extent_mip { 2 } else { 1 }, 1,
        TextureUsage::SAMPLED | TextureUsage::COPY_DESTINATION,
    )?)?;
    let green = [0,255,0,255].repeat(4);
    let offset_pixels = [255,0,0,255, 0,255,0,255, 0,0,255,255, 0,0,255,255];
    device.upload_texture(&texture, 0, if offset_sample { &offset_pixels } else { &green })?;
    if extent_mip { device.upload_texture(&texture, 1, &[0,255,0,255])?; }
    let view = device.create_texture_view(&texture, TextureViewDescriptor {
        base_mip: 0, mip_count: if extent_mip { 2 } else { 1 }, aspect: TextureAspect::Color,
    })?;
    let bc1_srgb = std::env::args().any(|arg| arg == "--bc1-srgb");
    let bc1 = bc1_srgb || std::env::args().any(|arg| arg == "--bc1");
    let srgb_view = !signed_texture && !bc1 && std::env::args().any(|arg| arg == "--srgb-view");
    let swizzled = !signed_texture && !bc1 && !srgb_view && std::env::args().any(|arg| arg == "--swizzle") && !border;
    let shaped_view = if signed_texture {
        use lutinrs_gpu::image::{ImageDescriptor, ImageFormat, ImageShape, ImageUsage, ImageViewDescriptor, ImageAspect, ViewDimension};
        let image = device.create_image(ImageDescriptor::new(ImageShape::D2 { width: 4, height: 4, layers: 1 }, if signed_16 { ImageFormat::R16Snorm } else { ImageFormat::Bc4Snorm }, 1, 1,
            ImageUsage::SAMPLED | ImageUsage::COPY_DESTINATION)?)?;
        // Original constant signed normalized R value near -0.5, in the exact native format.
        let bytes = if signed_16 { (-16384i16).to_ne_bytes().repeat(16) } else { vec![192,192,0,0,0,0,0,0] };
        device.upload_image(&image, 0, 0, &bytes)?;
        Some(device.create_image_view(&image, ImageViewDescriptor { dimension: ViewDimension::D2, aspect: ImageAspect::Color,
            base_mip: 0, mip_count: 1, base_layer: 0, layer_count: 1 })?)
    } else if bc1 {
        use lutinrs_gpu::image::{ImageDescriptor, ImageFormat, ImageShape, ImageUsage, ImageViewDescriptor, ImageAspect, ViewDimension};
        let descriptor = ImageDescriptor::new(ImageShape::D2 { width: 4, height: 4, layers: 1 }, ImageFormat::Bc1Unorm, 1, 1,
            ImageUsage::SAMPLED | ImageUsage::COPY_DESTINATION)?;
        let image = device.create_image(if bc1_srgb { descriptor.with_srgb_views()? } else { descriptor })?;
        // Original constant mid-gray or green RGB565 block with all selectors zero.
        let block = if bc1_srgb { [0x10, 0x84, 0x10, 0x84, 0, 0, 0, 0] } else { [0xe0, 0x07, 0xe0, 0x07, 0, 0, 0, 0] };
        device.upload_image(&image, 0, 0, &block)?;
        Some(device.create_image_view_with_format(&image, ImageViewDescriptor { dimension: ViewDimension::D2, aspect: ImageAspect::Color,
            base_mip: 0, mip_count: 1, base_layer: 0, layer_count: 1 }, if bc1_srgb { ImageFormat::Bc1Srgb } else { ImageFormat::Bc1Unorm })?)
    } else if srgb_view {
        use lutinrs_gpu::image::{ImageDescriptor, ImageFormat, ImageShape, ImageUsage, ImageViewDescriptor, ImageAspect, ViewDimension};
        let image = device.create_image(ImageDescriptor::new(ImageShape::D2 { width: 2, height: 2, layers: 1 }, ImageFormat::Rgba8Unorm, 1, 1,
            ImageUsage::SAMPLED | ImageUsage::COPY_DESTINATION)?.with_srgb_views()?)?;
        device.upload_image(&image, 0, 0, &[128, 128, 128, 255].repeat(4))?;
        Some(device.create_image_view_with_format(&image, ImageViewDescriptor { dimension: ViewDimension::D2, aspect: ImageAspect::Color,
            base_mip: 0, mip_count: 1, base_layer: 0, layer_count: 1 }, ImageFormat::Rgba8Srgb)?)
    } else if swizzled {
        use lutinrs_gpu::image::{ImageDescriptor, ImageFormat, ImageShape, ImageUsage, ImageViewDescriptor, ImageAspect, ViewDimension, ViewSwizzle, ViewChannel::*};
        let image = device.create_image(ImageDescriptor::new(ImageShape::D2 { width: 2, height: 2, layers: 1 }, ImageFormat::Rgba8Unorm, 1, 1,
            ImageUsage::SAMPLED | ImageUsage::COPY_DESTINATION)?)?;
        device.upload_image(&image, 0, 0, &[9, 200, 50, 80].repeat(4))?;
        Some(device.create_image_view_with_swizzle(&image, ImageViewDescriptor { dimension: ViewDimension::D2, aspect: ImageAspect::Color,
            base_mip: 0, mip_count: 1, base_layer: 0, layer_count: 1 }, ImageFormat::Rgba8Unorm, ViewSwizzle([Green, Zero, Red, One]))?)
    } else { None };
    let sampler = device.create_sampler(SamplerDescriptor {
        address_u: if border { AddressMode::ClampToBorder } else { AddressMode::ClampToEdge },
        address_v: if border { AddressMode::ClampToBorder } else { AddressMode::ClampToEdge },
        border_color: if border { BorderColor::OpaqueWhite } else { BorderColor::TransparentBlack },
        min_filter: FilterMode::Nearest, mag_filter: FilterMode::Nearest, mip_filter: FilterMode::Nearest,
        ..SamplerDescriptor::default()
    })?;
    let mut uniforms = UniformArena::new(4096)?;
    let identity = [[1.0,0.0,0.0,0.0], [0.0,1.0,0.0,0.0], [0.0,0.0,1.0,0.0], [0.0,0.0,0.0,1.0]];
    let matrix_range = if palette { uniforms.push(BindingKind::UniformMat4Array(2), UniformData::Mat4Palette(&[[[0.0;4];4], identity]))? }
        else { uniforms.push(BindingKind::UniformMat4, UniformData::Mat4(&identity))? };
    let tint_range = uniforms.push(BindingKind::Uniform(ValueKind::Vec4), UniformData::ScalarVector(&[1.0;4]))?;
    let uniform_buffer = uniforms.upload(&device, lutinrs_gpu::native_device::BufferPlacement::DeviceLocal)?;
    let target = device.create_texture(TextureDescriptor::new(
        Extent2d::new(8, 8)?, TextureFormat::Rgba8Unorm, 1, 1,
        TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE,
    )?)?;
    let buffers = [VertexBufferBinding { buffer: &vertices, offset: 0 }];
    let bindings = [
        GraphBinding { binding: 0, resource: shaped_view.as_ref().map_or(GraphBindingResource::Texture(&view), GraphBindingResource::ShapedTexture) },
        GraphBinding { binding: 1, resource: GraphBindingResource::Sampler(&sampler) },
        GraphBinding { binding: 2, resource: GraphBindingResource::UniformAt { buffer: &uniform_buffer, offset: matrix_range.offset } },
        GraphBinding { binding: 3, resource: GraphBindingResource::UniformAt { buffer: &uniform_buffer, offset: tint_range.offset } },
    ];
    let draw = DrawRequest {
        vertex_buffers: &buffers, bindings: &bindings, index: None,
        range: DrawRange { first: 0, count: 3 }, instances: DrawRange { first: 0, count: 1 }, base_vertex: 0, stencil_reference: None, blend_constant: None, depth: None, second_color: None, additional_colors: &[], resolve: None, viewport: None, scissor: None,
    };
    let span_material = std::env::args().any(|arg| arg == "--span-material") && !srgb_view && !bc1_srgb && !swizzled && !signed_texture && !border;
    if span_material {
        let dark = device.create_buffer(BufferDescriptor::new(16, BufferUsage::UNIFORM | BufferUsage::COPY_DESTINATION)?)?;
        let dark_bytes: Vec<_> = [0.0f32, 0.0, 0.0, 1.0].into_iter().flat_map(f32::to_ne_bytes).collect();
        device.write_buffer(&dark, 0, &dark_bytes)?;
        let mut override_material = bindings;
        override_material[3].resource = GraphBindingResource::Uniform(&dark);
        let span = DrawSpan { geometry: None, bindings: Some(&override_material), range: draw.range, instances: draw.instances,
            base_vertex: 0, stencil_reference: None, blend_constant: None, viewport: None, scissor: Some(Scissor { x: 0, y: 0, extent: Extent2d::new(4, 8)? }) };
        let restore = DrawSpan { bindings: None, scissor: Some(Scissor { x: 4, y: 0, extent: Extent2d::new(4, 8)? }), ..span };
        device.draw_graph_batch(&pipeline, &target, 0, draw, &[span, restore], [0.0, 0.0, 0.0, 1.0])?;
    } else { device.draw_graph(&pipeline, &target, 0, draw, [0.0, 0.0, 0.0, 1.0])?; }
    let mut pixels = vec![0; 256];
    device.read_texture(&target, 0, &mut pixels)?;
    if wireframe {
        let drawn = pixels.as_chunks::<4>().0.iter().filter(|pixel| pixel[..3] != [0; 3]).count();
        assert!((1..64).contains(&drawn));
    } else if border {
        assert_eq!(pixels.as_chunks::<4>().0.iter().filter(|pixel| **pixel == [255; 4]).count(), 18);
    } else if signed_texture {
        assert_eq!(pixels.as_chunks::<4>().0.iter().filter(|pixel| (62..=65).contains(&pixel[0]) && pixel[1..] == [0,0,255]).count(), 18);
    } else if swizzled {
        assert_eq!(pixels.as_chunks::<4>().0.iter().filter(|pixel| **pixel == [200, 0, 9, 255]).count(), 18);
    } else if bc1_srgb {
        assert_eq!(pixels.as_chunks::<4>().0.iter().filter(|pixel| pixel[3] == 255 && pixel[..3].iter().all(|value| (56..=61).contains(value))).count(), 18);
    } else if srgb_view {
        let decoded = pixels.as_chunks::<4>().0.iter().filter(|pixel| pixel[3] == 255 && (54..=56).contains(&pixel[0]) && pixel[0] == pixel[1] && pixel[1] == pixel[2]).count();
        assert_eq!(decoded, 18);
    } else if span_material {
        let green = pixels.as_chunks::<4>().0.iter().filter(|pixel| **pixel == [0, 255, 0, 255]).count();
        assert!((1..18).contains(&green));
    } else { assert_eq!(pixels.as_chunks::<4>().0.iter().filter(|pixel| **pixel == [0, 255, 0, 255]).count(), 18); }
    if std::env::args().any(|arg| arg == "--uniform-update") {
        uniforms.replace(tint_range, UniformData::ScalarVector(&[0.0,0.0,0.0,1.0]))?;
        uniforms.upload_ranges(&device, &uniform_buffer, &[tint_range])?;
        device.draw_graph(&pipeline, &target, 0, draw, [0.0,0.0,0.0,1.0])?;
        device.read_texture(&target, 0, &mut pixels)?;
        assert!(pixels.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0,0,0,255]));
    }
    println!("Persistent {backend:?} textured/uniform graph draw");
    Ok(())
}
