//! Two typed fragment colors written to two distinct native attachments.
use lutinrs_gpu::{Backend, BufferDescriptor, BufferUsage, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::api::{ColorTargetState, CompareFunction, DepthState, CullMode, DrawRange, FrontFace, IndexFormat, PrimitiveTopology, Scissor, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};
use lutinrs_gpu::native_device::{ColorTarget, DepthTarget, DrawRequest, IndexBufferBinding, NativeDevice, PipelineDraw, VertexBufferBinding};
use lutinrs_gpu::render_plan::GraphRenderDescriptor;
use lutinrs_gpu::shader::{Float, Float3, Float4, Graph};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let samples = if std::env::args().any(|arg| arg == "--msaa") { 4 } else { 1 };
    let sequence = std::env::args().any(|arg| arg == "--sequence");
    let attachments=std::env::args().any(|arg|arg=="--attachments");
    let cutout=attachments&&std::env::args().any(|arg|arg=="--cutout");
    let reject=attachments&&std::env::args().any(|arg|arg=="--depth-reject");
    if attachments&&samples!=1 { return Err("custom attachment depth requires single sample".into()); }
    let four = std::env::args().any(|arg| arg == "--four");
    let mut vertex = Graph::new()?;
    let position = vertex.input::<Float4>(0)?;
    let color = vertex.input::<Float3>(1)?;
    let varying = vertex.varying(0, color)?;
    let vertex = vertex.vertex(position, &[varying])?;
    let mut fragment = Graph::new()?;
    let color = fragment.input::<Float3>(0)?;
    let alpha = fragment.constant::<Float>(&[1.0])?;
    let output = fragment.rgba(color, alpha)?;
    let red = fragment.constant::<Float4>(&[1.0,0.0,0.0,1.0])?;
    let mut colors=vec![output,red];
    if four { colors.push(fragment.constant::<Float4>(&[0.0,0.0,1.0,1.0])?);colors.push(fragment.constant::<Float4>(&[1.0,1.0,1.0,1.0])?); }
    let fragment=if attachments {
        let depth=fragment.constant::<Float>(&[0.25])?;
        let alpha=fragment.constant::<Float>(&[if cutout {0.0}else{1.0}])?;
        let threshold=fragment.constant::<Float>(&[0.5])?;
        fragment.fragment_attachments(&colors,Some(depth),Some((alpha,threshold)))?
    } else { fragment.fragment_colors(&colors)? };

    let attributes = [
        VertexAttribute { location: 0, offset: 0, format: VertexFormat::Float32x4 },
        VertexAttribute { location: 1, offset: 16, format: VertexFormat::Float32x3 },
    ];
    let layouts = [VertexBufferLayout { stride: 28, step: VertexStepMode::Vertex, attributes: &attributes }];
    let extra_states = [ColorTargetState { format: TextureFormat::Rgba8Unorm, blend: None, write_mask: 0xf }; 2];
    let descriptor = GraphRenderDescriptor {
        vertex: &vertex, fragment: &fragment, vertex_buffers: &layouts,
        color: ColorTargetState { format: TextureFormat::Rgba8Unorm, blend: None, write_mask: 0xf }, second_color: Some(ColorTargetState { format: TextureFormat::Rgba8Unorm, blend: None, write_mask: 0xf }), additional_colors: if four { &extra_states } else { &[] }, blend_constant: [0.0; 4], alpha_to_coverage: false,
        depth: attachments.then_some(DepthState {format:TextureFormat::Depth32Float,write:true,compare:CompareFunction::LessEqual}), depth_bias: None, stencil: None, samples, preserve_color: false, preserve_depth: false, topology: PrimitiveTopology::TriangleList, front_face: FrontFace::CounterClockwise, cull: CullMode::None,
    };
    let pipeline = device.create_graph_pipeline(descriptor)?;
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
    let second = device.create_texture(TextureDescriptor::new(Extent2d::new(8, 8)?, TextureFormat::Rgba8Unorm, 1, 1, TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE)?)?;
    let target_msaa = if samples > 1 { Some(device.create_texture(TextureDescriptor::new(Extent2d::new(8, 8)?, TextureFormat::Rgba8Unorm, 1, samples, TextureUsage::RENDER_ATTACHMENT)?)?) } else { None };
    let second_msaa = if samples > 1 { Some(device.create_texture(TextureDescriptor::new(Extent2d::new(8, 8)?, TextureFormat::Rgba8Unorm, 1, samples, TextureUsage::RENDER_ATTACHMENT)?)?) } else { None };
    let mut extra_single = Vec::new();
    let mut extra_msaa = Vec::new();
    if four {
        for _ in 0..2 {
            extra_single.push(device.create_texture(TextureDescriptor::new(Extent2d::new(8, 8)?, TextureFormat::Rgba8Unorm, 1, 1, TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE)?)?);
            if samples > 1 { extra_msaa.push(device.create_texture(TextureDescriptor::new(Extent2d::new(8, 8)?, TextureFormat::Rgba8Unorm, 1, samples, TextureUsage::RENDER_ATTACHMENT)?)?); }
        }
    }
    let extra_targets: Vec<_> = extra_single.iter().enumerate().map(|(slot, single)| ColorTarget {
        texture: extra_msaa.get(slot).unwrap_or(single), mip: 0, clear: [0.0,0.0,0.0,1.0],
        resolve: extra_msaa.get(slot).map(|_| (single, 0)),
    }).collect();
    let first_color = target_msaa.as_ref().unwrap_or(&target);
    let second_color = second_msaa.as_ref().unwrap_or(&second);
    let buffers = [VertexBufferBinding { buffer: &vertices, offset: 0 }];
    let depth=if attachments {Some(device.create_texture(TextureDescriptor::new(Extent2d::new(8,8)?,TextureFormat::Depth32Float,1,1,TextureUsage::RENDER_ATTACHMENT)?)?)}else{None};
    let draw = DrawRequest { vertex_buffers: &buffers, index: Some(IndexBufferBinding { buffer: &indices, offset: 0, format: IndexFormat::Uint16 }),
        range: DrawRange { first: 0, count: 3 }, instances: DrawRange { first: 0, count: 2 }, base_vertex: 0, stencil_reference: None, blend_constant: None, bindings: &[], depth: depth.as_ref().map(|texture|DepthTarget {texture,mip:0,clear:if reject{0.1}else{0.5},stencil_clear:0}), second_color: Some(ColorTarget { texture: second_color, mip: 0, clear: [0.0,0.0,0.0,1.0], resolve: second_msaa.as_ref().map(|_| (&second, 0)) }), additional_colors: &extra_targets, resolve: target_msaa.as_ref().map(|_| (&target, 0)), viewport: None, scissor: Some(Scissor { x: 0, y: 0, extent: Extent2d::new(4, 8)? }) };
    if sequence {
        let other = device.create_graph_pipeline(descriptor)?;
        device.draw_graph_sequence(first_color,0,&[
            PipelineDraw { pipeline:&pipeline,request:draw },
            PipelineDraw { pipeline:&other,request:DrawRequest { scissor:Some(Scissor { x:4,y:0,extent:Extent2d::new(4,8)? }),..draw } },
        ],[0.0,0.0,0.0,1.0])?;
    } else { device.draw_graph(&pipeline, first_color, 0, draw, [0.0, 0.0, 0.0, 1.0])?; }
    let mut pixels = vec![0; 8 * 8 * 4];
    device.read_texture(&target, 0, &mut pixels)?;
    let green = pixels.as_chunks::<4>().0.iter().filter(|pixel| **pixel == [0, 255, 0, 255]).count();
    if cutout||reject {assert_eq!(green,0);} else if samples == 1 && sequence { assert!(green > 9); } else if samples == 1 { assert_eq!(green, 9); } else { assert!(green > 0); }
    let green_pixels = pixels.clone();
    device.read_texture(&second, 0, &mut pixels)?;
    for (first, second) in green_pixels.as_chunks::<4>().0.iter().zip(pixels.as_chunks::<4>().0) {
        assert_eq!(*first, [0, first[1], 0, 255]);
        assert_eq!(*second, [first[1], 0, 0, 255]);
    }
    for (slot, texture) in extra_single.iter().enumerate() {
        device.read_texture(texture, 0, &mut pixels)?;
        for (first, pixel) in green_pixels.as_chunks::<4>().0.iter().zip(pixels.as_chunks::<4>().0) {
            let intensity = first[1];
            assert_eq!(*pixel, if slot == 0 { [0,0,intensity,255] } else { [intensity,intensity,intensity,255] });
        }
    }
    println!("{backend:?}: {} native color attachments, {samples} samples", if four { 4 } else { 2 });
    Ok(())
}
