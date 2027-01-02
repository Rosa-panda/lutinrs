//! Heterogeneous owned graphics data dependencies in one native submission.
use lutinrs_gpu::{Backend, BufferDescriptor, BufferUsage, Extent2d, TextureDescriptor, TextureFormat, TextureUsage,
    native_device::{NativeDevice, TransferCommand, BufferCommand, BufferFillRegion, BufferCopyRegion, BufferTextureLayout, ColorCommand, ColorCopy, ColorRegion}};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let extent = Extent2d::new(2,2)?;
    let region = ColorRegion { mip: 0, x: 0, y: 0, extent };
    let layout = BufferTextureLayout { offset: 16, row_pitch: 256 };
    let descriptor = TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm, 1, 1, TextureUsage::COPY_SOURCE | TextureUsage::COPY_DESTINATION)?;
    let a = device.create_texture(descriptor)?;
    let b = device.create_texture(descriptor)?;
    let descriptor = BufferDescriptor::new(544, BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?;
    let source = device.create_buffer(descriptor)?;
    let destination = device.create_buffer(descriptor)?;
    let final_buffer = device.create_buffer(descriptor)?;
    device.execute_transfer_commands(&[
        TransferCommand::Buffer(BufferCommand::Fill { buffer: &source, region: BufferFillRegion { offset: 0, size: 544, value: 0x22 } }),
        TransferCommand::BufferToTexture { buffer: &source, layout, texture: &a, region },
        TransferCommand::Color(ColorCommand::Copy(ColorCopy { source: &a, source_region: region, destination: &b, destination_region: region })),
        TransferCommand::Buffer(BufferCommand::Fill { buffer: &destination, region: BufferFillRegion { offset: 0, size: 544, value: 0x77 } }),
        TransferCommand::TextureToBuffer { texture: &b, region, buffer: &destination, layout },
        TransferCommand::Buffer(BufferCommand::Copy { source: &destination, destination: &final_buffer, region: BufferCopyRegion { source_offset: 0, destination_offset: 0, size: 544 } }),
    ])?;
    let mut output = [0u8;544];
    device.read_buffer(&final_buffer, 0, &mut output)?;
    let mut expected = [0x77u8;544];
    expected[16..24].fill(0x22);
    expected[272..280].fill(0x22);
    assert_eq!(output, expected);
    println!("Six dependent native transfers, exact pixels and untouched padding");
    Ok(())
}
