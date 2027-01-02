//! Independent public API usage; synchronous native buffer copy, no draw pipeline.
use lutinrs_gpu::api::{SamplerDescriptor, ShaderSource, TextureAspect, TextureViewDescriptor};
use lutinrs_gpu::native_device::NativeDevice;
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

    let texture = device.create_texture(TextureDescriptor::new(
        Extent2d::new(16, 16)?, TextureFormat::Rgba8Unorm, 2, 1,
        TextureUsage::SAMPLED | TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE | TextureUsage::COPY_DESTINATION,
    )?)?;
    let pixels: Vec<u8> = (0..16 * 16 * 4).map(|index| (index * 31) as u8).collect();
    device.upload_texture(&texture, 0, &pixels)?;
    let mut rgba = vec![0; pixels.len()];
    device.read_texture(&texture, 0, &mut rgba)?;
    assert_eq!(rgba, pixels);
    device.clear_texture(&texture, 0, [1.0, 0.0, 1.0, 1.0])?;
    device.read_texture(&texture, 0, &mut rgba)?;
    assert!(rgba.as_chunks::<4>().0.iter().all(|pixel| *pixel == [255, 0, 255, 255]));
    let _view = device.create_texture_view(&texture, TextureViewDescriptor {
        base_mip: 1, mip_count: 1, aspect: TextureAspect::Color,
    })?;
    let _sampler = device.create_sampler(SamplerDescriptor::default())?;
    let (vertex, _fragment) = lutinrs_gpu::triangle_shader_words();
    let shader = if backend == Backend::Vulkan { ShaderSource::SpirV(&vertex) }
        else { ShaderSource::Metal(lutinrs_gpu::TRIANGLE_METAL_SOURCE) };
    let _shader = device.create_shader(shader)?;
    println!("Persistent {:?} buffer, view, sampler and shader owners created, native buffer and texture transfers matched", device.backend());
    Ok(())
}
