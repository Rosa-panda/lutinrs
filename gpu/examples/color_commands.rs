//! Ordered native color transfer example: dependent writes in one submission.
use lutinrs_gpu::{Backend, Extent2d, TextureDescriptor, TextureFormat, TextureUsage,
    native_device::{NativeDevice, ColorClear, ColorCopy, ColorCommand, ColorRegion}};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let extent = Extent2d::new(4,4)?;
    let descriptor = TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm, 1, 1,
        TextureUsage::COPY_SOURCE | TextureUsage::COPY_DESTINATION | TextureUsage::RENDER_ATTACHMENT)?;
    let a = device.create_texture(descriptor)?;
    let b = device.create_texture(descriptor)?;
    let c = device.create_texture(descriptor)?;
    let whole = ColorRegion { mip: 0, x: 0, y: 0, extent };
    let quadrant = ColorRegion { extent: Extent2d::new(2,2)?, ..whole };
    device.execute_color_commands(&[
        ColorCommand::Clear(ColorClear { texture: &a, mip: 0, color: [0.0,1.0,0.0,1.0] }),
        ColorCommand::Copy(ColorCopy { source: &a, source_region: whole, destination: &b, destination_region: whole }),
        ColorCommand::Clear(ColorClear { texture: &a, mip: 0, color: [1.0,0.0,1.0,1.0] }),
        ColorCommand::Copy(ColorCopy { source: &a, source_region: quadrant, destination: &b, destination_region: quadrant }),
        ColorCommand::Copy(ColorCopy { source: &b, source_region: whole, destination: &c, destination_region: whole }),
    ])?;
    let mut output = [0u8;64];
    device.read_texture(&c, 0, &mut output)?;
    for (index, pixel) in output.as_chunks::<4>().0.iter().enumerate() {
        let expected = if index % 4 < 2 && index / 4 < 2 { [255,0,255,255] } else { [0,255,0,255] };
        assert_eq!(*pixel, expected);
    }
    println!("Five dependent color commands in one native submission, exact 16 pixels");
    Ok(())
}
