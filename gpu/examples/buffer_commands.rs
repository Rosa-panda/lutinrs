//! Ordered owned-buffer operations in one native submission.
use lutinrs_gpu::{Backend, BufferDescriptor, BufferUsage, native_device::{NativeDevice, BufferCommand, BufferFillRegion, BufferCopyRegion}};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let descriptor = BufferDescriptor::new(32, BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?;
    let a = device.create_buffer(descriptor)?;
    let b = device.create_buffer(descriptor)?;
    let c = device.create_buffer(descriptor)?;
    let whole = BufferCopyRegion { source_offset: 0, destination_offset: 0, size: 32 };
    let half = BufferCopyRegion { source_offset: 0, destination_offset: 16, size: 16 };
    device.execute_buffer_commands(&[
        BufferCommand::Fill { buffer: &a, region: BufferFillRegion { offset: 0, size: 32, value: 0x11 } },
        BufferCommand::Copy { source: &a, destination: &b, region: whole },
        BufferCommand::Fill { buffer: &a, region: BufferFillRegion { offset: 0, size: 16, value: 0x77 } },
        BufferCommand::Copy { source: &a, destination: &b, region: half },
        BufferCommand::Copy { source: &b, destination: &c, region: whole },
    ])?;
    let mut output = [0u8;32];
    device.read_buffer(&c, 0, &mut output)?;
    assert_eq!(output[..16], [0x11;16]);
    assert_eq!(output[16..], [0x77;16]);
    println!("Five dependent buffer commands in one native submission, exact 32 bytes");
    Ok(())
}
