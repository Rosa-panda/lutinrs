//! A tiny independent native mip-chain consumer using constant synthetic texels.
use lutinrs_gpu::{Backend, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::native_device::NativeDevice;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os="macos", target_os="ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let texture = device.create_texture(TextureDescriptor::new(Extent2d::new(8, 8)?, TextureFormat::Rgba8Unorm,
        4, 1, TextureUsage::COPY_SOURCE | TextureUsage::COPY_DESTINATION | TextureUsage::SAMPLED)?)?;
    device.upload_texture(&texture, 0, &[32, 64, 128, 255].repeat(64))?;
    device.generate_mips(&texture)?;
    let mut pixel = [0; 4];
    device.read_texture(&texture, 3, &mut pixel)?;
    assert_eq!(pixel, [32, 64, 128, 255]);
    println!("{backend:?}: native 8x8 to 1x1 mip chain");
    Ok(())
}
