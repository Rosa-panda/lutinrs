use lutinrs_gpu::{
    probe_buffer_roundtrip, probe_graphics_device, probe_loader, probe_offscreen_clear, probe_offscreen_triangle, Backend, BufferDescriptor, BufferUsage, Extent2d,
    TextureCopyLayout, TextureDescriptor, TextureFormat, TextureUsage,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let extent = Extent2d::new(640, 360)?;
    let image = TextureDescriptor::new(
        extent, TextureFormat::Rgba8Unorm, 1, 1,
        TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE,
    )?;
    let readback = BufferDescriptor::new(image.logical_texel_bytes()?, BufferUsage::COPY_DESTINATION)?;
    let copy = TextureCopyLayout::new(image, 0, 0, u64::from(extent.width()) * 4)?;
    copy.validate_buffer(readback, BufferUsage::COPY_DESTINATION)?;
    println!("Validated offscreen plan: {}x{}, {} bytes", extent.width(), extent.height(), copy.end_offset());
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    match probe_loader(backend) {
        Ok(loader) => println!("Loader: {:?}, version {:?}, Vulkan baseline: {}", loader.backend, loader.api_version, loader.meets_vulkan_baseline()),
        Err(error) if std::env::var_os("LUTINRS_GPU_REQUIRE_VULKAN").is_some() => return Err(error.into()),
        Err(error) => println!("Native backend not available: {error}"),
    }
    match probe_graphics_device(backend) {
        Ok(device) => println!("Created and destroyed {:?} graphics device, queue family {:?}", device.backend, device.graphics_queue_family),
        Err(error) if std::env::var_os("LUTINRS_GPU_REQUIRE_DEVICE").is_some() => return Err(error.into()),
        Err(error) => println!("Graphics device not validated: {error}"),
    }
    let sample: Vec<u8> = (0..4096u32).map(|index| (index.wrapping_mul(31) ^ (index >> 3)) as u8).collect();
    match probe_buffer_roundtrip(backend, &sample) {
        Ok(_) => println!("Native coherent buffer mapping: {} bytes matched", sample.len()),
        Err(error) if std::env::var_os("LUTINRS_GPU_REQUIRE_DEVICE").is_some() => return Err(error.into()),
        Err(error) => println!("Native buffer mapping not validated: {error}"),
    }
    match probe_offscreen_clear(backend) {
        Ok(image) => println!("Native offscreen clear and transfer readback: {}x{}, {} bytes matched", image.extent.width(), image.extent.height(), image.rgba.len()),
        Err(error) if std::env::var_os("LUTINRS_GPU_REQUIRE_DEVICE").is_some() => return Err(error.into()),
        Err(error) => println!("Offscreen clear not validated: {error}"),
    }
    match probe_offscreen_triangle(backend) {
        Ok(image) => println!("Native triangle raster/readback: {}x{}, {} bytes matched", image.extent.width(), image.extent.height(), image.rgba.len()),
        Err(error) if std::env::var_os("LUTINRS_GPU_REQUIRE_DEVICE").is_some() => return Err(error.into()),
        Err(error) => println!("Triangle not validated: {error}"),
    }
    println!("No persistent resources or window surface created yet.");
    Ok(())
}
