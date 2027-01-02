//! Direct GPU-owned pitched buffer/texture roundtrip without staging allocations.
use lutinrs_gpu::{Backend, BufferDescriptor, BufferUsage, Extent2d, TextureDescriptor, TextureFormat, TextureUsage,
    native_device::{NativeDevice, BufferTextureLayout, ColorRegion}};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let layout = BufferTextureLayout { offset: 16, row_pitch: 256 };
    let extent = Extent2d::new(2,2)?;
    let region = ColorRegion { mip: 0, x: 0, y: 0, extent };
    let texture = device.create_texture(TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm, 1, 1, TextureUsage::COPY_SOURCE | TextureUsage::COPY_DESTINATION)?)?;
    let descriptor = BufferDescriptor::new(544, BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?;
    let source = device.create_buffer(descriptor)?;
    let destination = device.create_buffer(descriptor)?;
    let mut input = [0x22u8;544];
    input[16..24].copy_from_slice(&[255,0,0,255,0,255,0,255]);
    input[272..280].copy_from_slice(&[0,0,255,255,255,255,0,255]);
    device.write_buffer(&source, 0, &input)?;
    device.fill_buffer(&destination, 0, 544, 0x77)?;
    device.copy_buffer_to_texture(&source, layout, &texture, region)?;
    device.copy_texture_to_buffer(&texture, region, &destination, layout)?;
    let mut output = [0u8;544];
    device.read_buffer(&destination, 0, &mut output)?;
    let mut expected = [0x77u8;544];
    expected[16..24].copy_from_slice(&input[16..24]);
    expected[272..280].copy_from_slice(&input[272..280]);
    assert_eq!(output, expected);
    println!("Direct two-row native transfer, pixels and untouched padding");
    Ok(())
}
