//! Independent public API usage; synchronous native buffer copy, no draw pipeline.
use lutinrs_gpu::api::{SamplerDescriptor, ShaderSource, TextureAspect, TextureViewDescriptor};
use lutinrs_gpu::native_device::{BufferCopyRegion, BufferFillRegion, BufferPlacement, BufferRead, BufferWrite, ColorRegion, NativeDevice};
use lutinrs_gpu::{Backend, BufferDescriptor, BufferUsage, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let buffer = device.create_buffer(BufferDescriptor::new(256, BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?)?;
    let bytes = [0x3a, 0x29, 0x91, 0x44];
    device.write_buffer(&buffer, 16, &bytes)?;
    let mut read = [0u8; 4];
    device.read_buffer(&buffer, 16, &mut read)?;
    assert_eq!(read, bytes);
    let destination = device.create_buffer(BufferDescriptor::new(256, BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?)?;
    device.copy_buffer(&buffer, 16, &destination, 0, 4)?;
    read.fill(0);
    device.read_buffer(&destination, 0, &mut read)?;
    assert_eq!(read, bytes);
    device.copy_buffer_batch(&buffer, &destination, &[
        BufferCopyRegion { source_offset: 16, destination_offset: 4, size: 4 },
        BufferCopyRegion { source_offset: 16, destination_offset: 20, size: 4 },
    ])?;
    device.read_buffer(&destination, 20, &mut read)?;
    assert_eq!(read, bytes);

    if std::env::args().any(|arg| arg == "--fill") {
        let local = device.create_buffer_with_placement(BufferDescriptor::new(32, BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?, BufferPlacement::DeviceLocal)?;
        device.fill_buffer_regions(&local, &[BufferFillRegion { offset: 4, size: 8, value: 0xa5 }, BufferFillRegion { offset: 20, size: 4, value: 0x3c }])?;
        device.fill_buffer(&local, 12, 4, 0xff)?;
        let mut output = [0u8; 32];
        device.read_buffer(&local, 0, &mut output)?;
        assert_eq!(&output[0..4], &[0;4]);
        assert_eq!(&output[4..12], &[0xa5;8]);
        assert_eq!(&output[12..16], &[0xff;4]);
        assert_eq!(&output[16..20], &[0;4]);
        assert_eq!(&output[20..24], &[0x3c;4]);
        assert_eq!(&output[24..32], &[0;8]);
    }

    if std::env::args().any(|arg| arg == "--buffer-batch") {
        let local = device.create_buffer_with_placement(BufferDescriptor::new(32, BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?, BufferPlacement::DeviceLocal)?;
        device.write_buffer_regions(&local, &[BufferWrite { offset: 4, bytes: &[1,2,3,4] }, BufferWrite { offset: 16, bytes: &[5,6,7,8,9,10,11,12] }])?;
        let mut first = [0u8;5]; let mut second = [0u8;7];
        device.read_buffer_regions(&local, &mut [BufferRead { offset: 3, output: &mut first }, BufferRead { offset: 17, output: &mut second }])?;
        assert_eq!(first, [0,1,2,3,4]);
        assert_eq!(second, [6,7,8,9,10,11,12]);
    }

    let texture = device.create_texture(TextureDescriptor::new(
        Extent2d::new(16, 16)?, TextureFormat::Rgba8Unorm, 2, 1,
        TextureUsage::SAMPLED | TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE | TextureUsage::COPY_DESTINATION,
    )?)?;
    let pixels: Vec<u8> = (0..16 * 16 * 4).map(|index| (index * 31) as u8).collect();
    device.upload_texture(&texture, 0, &pixels)?;
    let mut rgba = vec![0; pixels.len()];
    device.read_texture(&texture, 0, &mut rgba)?;
    assert_eq!(rgba, pixels);
    let region = ColorRegion { mip: 0, x: 3, y: 4, extent: Extent2d::new(1,1)? };
    device.upload_texture_region(&texture, region, &[1,2,3,4])?;
    device.read_texture_region(&texture, region, &mut read)?;
    assert_eq!(read, [1,2,3,4]);
    device.clear_textures(&[
        lutinrs_gpu::native_device::ColorClear { texture: &texture, mip: 0, color: [1.0,0.0,1.0,1.0] },
        lutinrs_gpu::native_device::ColorClear { texture: &texture, mip: 1, color: [0.0,1.0,0.0,1.0] },
    ])?;
    device.read_texture(&texture, 0, &mut rgba)?;
    assert!(rgba.as_chunks::<4>().0.iter().all(|pixel| *pixel == [255, 0, 255, 255]));
    let mut second_mip = [0; 8 * 8 * 4];
    device.read_texture(&texture, 1, &mut second_mip)?;
    assert!(second_mip.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0,255,0,255]));
    let _view = device.create_texture_view(&texture, TextureViewDescriptor {
        base_mip: 1, mip_count: 1, aspect: TextureAspect::Color,
    })?;
    let _sampler = device.create_sampler(SamplerDescriptor::default())?;
    let (vertex, _fragment) = lutinrs_gpu::triangle_shader_words();
    let shader = if backend == Backend::Vulkan { ShaderSource::SpirV(&vertex) }
        else { ShaderSource::Metal(lutinrs_gpu::TRIANGLE_METAL_SOURCE) };
    let _shader = device.create_shader(shader)?;
    // A non-divisible dispatch: three vec4s, one partial workgroup.
    use lutinrs_gpu::shader::{Float, Float4, Graph};
    let mut graph = Graph::new()?;
    let value = graph.input::<Float4>(0)?;
    let factor = graph.constant::<Float>(&[0.5])?;
    let output = graph.scale(value, factor)?;
    let compute = graph.compute_map(output, 64)?;
    let input = device.create_buffer(BufferDescriptor::new(48, BufferUsage::STORAGE | BufferUsage::COPY_DESTINATION)?)?;
    let computed = device.create_buffer(BufferDescriptor::new(48, BufferUsage::STORAGE | BufferUsage::COPY_SOURCE)?)?;
    let values = [2.0f32; 12];
    let bytes: Vec<u8> = values.into_iter().flat_map(f32::to_ne_bytes).collect();
    device.write_buffer(&input, 0, &bytes)?;
    let compute_pipeline = device.create_compute_pipeline(&compute)?;
    device.dispatch_compute_pipeline_map(&compute_pipeline, &input, &computed, 3)?;
    let mut readback = [0u8; 48];
    device.read_buffer(&computed, 0, &mut readback)?;
    assert!(readback.as_chunks::<4>().0.iter().all(|word| f32::from_ne_bytes(*word) == 1.0));
    if std::env::args().any(|arg|arg=="--stream-slice") {
        use lutinrs_gpu::native_device::NativeBufferComputeSlicePass;
        use lutinrs_gpu::shader::Float2;
        let arena=device.create_buffer(BufferDescriptor::new(768,BufferUsage::STORAGE|BufferUsage::COPY_SOURCE|BufferUsage::COPY_DESTINATION)?)?;
        let heights:Vec<_>=[2.0f32,3.0,4.0].into_iter().flat_map(f32::to_ne_bytes).collect();let uv:Vec<_>=[0.25f32,0.5,0.5,0.75,0.75,1.0].into_iter().flat_map(f32::to_ne_bytes).collect();
        device.write_buffer(&arena,0,&heights)?;device.write_buffer(&arena,256,&uv)?;
        let mut graph=Graph::new()?;let height=graph.input::<Float>(0)?;let uv=graph.input::<Float2>(1)?;let x=graph.extract(uv,0)?;let y=graph.extract(uv,1)?;let alpha=graph.constant::<Float>(&[1.0])?;let output=graph.vec4(x,y,height,alpha)?;
        let pipeline=device.create_compute_pipeline(&graph.compute_stream_zip(output,64)?)?;
        device.execute_buffer_compute_slice_passes(&[NativeBufferComputeSlicePass{pipeline:&pipeline,source:(&arena,0),second:Some((&arena,256)),destination:(&arena,512),elements:3}])?;
        let mut result=[0;48];device.read_buffer(&arena,512,&mut result)?;
        let values:Vec<_>=result.as_chunks::<4>().0.iter().map(|word|f32::from_ne_bytes(*word)).collect();assert_eq!(values,[0.25,0.5,2.0,1.0,0.5,0.75,3.0,1.0,0.75,1.0,4.0,1.0]);
    }
    if std::env::args().any(|arg| arg == "--compute-sequence") {
        use lutinrs_gpu::native_device::NativeBufferComputePass;
        let intermediate=device.create_buffer(BufferDescriptor::new(48,BufferUsage::STORAGE)?)?;
        let destination=device.create_buffer(BufferDescriptor::new(48,BufferUsage::STORAGE|BufferUsage::COPY_DESTINATION|BufferUsage::COPY_SOURCE)?)?;
        let baseline:Vec<u8>=[7.0f32;12].into_iter().flat_map(f32::to_ne_bytes).collect();
        device.write_buffer(&destination,0,&baseline)?;
        device.execute_buffer_compute_passes(&[
            NativeBufferComputePass { pipeline:&compute_pipeline,source:&input,second:None,destination:&intermediate,elements:3 },
            NativeBufferComputePass { pipeline:&compute_pipeline,source:&intermediate,second:None,destination:&destination,elements:2 },
        ])?;
        device.read_buffer(&destination,0,&mut readback)?;
        let values:Vec<_>=readback.as_chunks::<4>().0.iter().map(|word|f32::from_ne_bytes(*word)).collect();
        assert!(values[..8].iter().all(|value|*value==0.5)&&values[8..].iter().all(|value|*value==7.0));
    }
    if std::env::args().any(|arg| arg == "--zip") {
        let mut zip_graph = Graph::new()?;
        let a = zip_graph.input::<Float4>(0)?;
        let b = zip_graph.input::<Float4>(1)?;
        let sum = zip_graph.add(a, b)?;
        let zip_shader = zip_graph.compute_zip_map(sum, 64)?;
        let zipped = device.create_buffer(BufferDescriptor::new(48, BufferUsage::STORAGE | BufferUsage::COPY_SOURCE)?)?;
        let zip_pipeline = device.create_compute_pipeline(&zip_shader)?;
        device.dispatch_compute_pipeline_zip(&zip_pipeline, [&input, &computed], &zipped, 3)?;
        device.dispatch_compute_pipeline_zip(&zip_pipeline, [&input, &computed], &zipped, 3)?;
        device.read_buffer(&zipped, 0, &mut readback)?;
        assert!(readback.as_chunks::<4>().0.iter().all(|word| f32::from_ne_bytes(*word) == 3.0));
    }
    if std::env::args().any(|arg|arg=="--trim") {
        device.trim_caches()?;
        device.trim_texture_caches(&texture)?;
        device.trim_compute_pipeline_caches(&compute_pipeline)?;
        device.dispatch_compute_pipeline_map(&compute_pipeline,&input,&computed,3)?;
        device.read_buffer(&computed,0,&mut readback)?;
        assert!(readback.as_chunks::<4>().0.iter().all(|word|f32::from_ne_bytes(*word)==1.0));
    }
    println!("Persistent {:?} buffer, view, sampler and shader owners created, native buffer/texture transfers and bounded compute matched", device.backend());
    Ok(())
}
