//! Controlled producer-to-Vulkan round trip for one app-owned Android image.
use super::*;
use crate::native::{
    DecodedHardwareRgba, HardwareAllocationSupport, HardwareBufferError, HardwareBufferUsage,
    ImageDecodeError, NativeF16ImageDecoder, PixelRect,
};

#[derive(Debug)]
#[non_exhaustive]
pub enum VulkanF16TransferError {
    Vulkan(VulkanError),
    Hardware(HardwareBufferError),
    Decode(ImageDecodeError),
    WrongPhase,
    InvalidRegion,
}

impl core::fmt::Display for VulkanF16TransferError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Vulkan(error) => core::fmt::Display::fmt(error, f),
            Self::Hardware(error) => core::fmt::Display::fmt(error, f),
            Self::Decode(error) => core::fmt::Display::fmt(error, f),
            Self::WrongPhase => f.write_str("Call the transfer steps in order: upload, then submit, then read back"),
            Self::InvalidRegion => f.write_str("Pass a region inside the image with positive width and height"),
        }
    }
}
impl std::error::Error for VulkanF16TransferError {}
impl From<VulkanError> for VulkanF16TransferError {
    fn from(value: VulkanError) -> Self {
        Self::Vulkan(value)
    }
}
impl From<HardwareBufferError> for VulkanF16TransferError {
    fn from(value: HardwareBufferError) -> Self {
        Self::Hardware(value)
    }
}
impl From<ImageDecodeError> for VulkanF16TransferError {
    fn from(value: ImageDecodeError) -> Self {
        Self::Decode(value)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    InitialRelease,
    Android,
    Decoded,
    CopyPending,
    Readback,
    Poisoned,
}

/// Owns a private F16 Android buffer, its dedicated Vulkan image and a
/// coherent readback allocation on the same logical device. The original
/// buffer has no separately accessible handle.
pub struct NativeVulkanF16Transfer {
    bridge: Option<NativeVulkanImageDevice>,
    commands: Option<DeviceCommands>,
    buffer: Option<HardwareBuffer>,
    output: Option<readback::Readback>,
    extent: Extent,
    phase: Phase,
    copy_region: Option<PixelRect>,
}
impl NativeVulkanInstance {
    /// Prepare a small app-owned F16 buffer with a Vulkan image and release
    /// the uninitialized contents to Android. A finite wait is required
    /// before decoding into the buffer.
    pub fn prepare_f16_transfer(
        &self,
        width: u32,
        height: u32,
    ) -> Result<NativeVulkanF16Transfer, VulkanF16TransferError> {
        const MAX_PIXELS: u32 = 32_768;
        let pixels = width
            .checked_mul(height)
            .filter(|&count| count != 0 && count <= MAX_PIXELS)
            .ok_or(VulkanError::ResourceLimit)?;
        let format = PixelFormat::RgbaF16;
        let usage = HardwareBufferUsage::CpuReadWriteGpuSampled;
        if HardwareBuffer::allocation_support(width as i32, height as i32, format, usage)?
            != HardwareAllocationSupport::Supported
        {
            return Err(VulkanError::DeviceUnsupported { requires: "RGBA_F16 HardwareBuffers with CPU read/write and GPU sampling" }.into());
        }
        let buffer = HardwareBuffer::allocate(width as i32, height as i32, format, usage)?;
        let mut bridge = self.hardware_image_device()?;
        bridge.install_packed_color(&buffer, format, RGBA_FLOAT_16, SAMPLED | TRANSFER_SOURCE)?;
        let commands = DeviceCommands::new(bridge.device, bridge.family)?;
        let output = readback::Readback::new(
            bridge.device.as_ptr(),
            bridge.physical,
            (pixels as usize) * 2,
        )?;
        let image = bridge.active_image;
        let family = bridge.family;
        let mut transfer = NativeVulkanF16Transfer {
            bridge: Some(bridge),
            commands: Some(commands),
            buffer: Some(buffer),
            output: Some(output),
            extent: Extent {
                width,
                height,
                depth: 1,
            },
            phase: Phase::InitialRelease,
            copy_region: None,
        };
        transfer
            .commands
            .as_mut()
            .expect("private queue")
            .submit(|command| {
                readback::release_uninitialized_image(command, image, family);
                Ok(())
            })?;
        Ok(transfer)
    }
}

impl NativeVulkanF16Transfer {
    /// Advance only after a confirmed completion for the current transfer.
    /// Timeout leaves ownership unchanged.
    pub fn wait(&mut self, timeout: Duration) -> Result<VulkanFenceWait, VulkanF16TransferError> {
        let next = match self.phase {
            Phase::InitialRelease => Phase::Android,
            Phase::CopyPending => Phase::Readback,
            Phase::Poisoned => return Err(VulkanError::Poisoned.into()),
            _ => return Ok(VulkanFenceWait::Idle),
        };
        let status = self.commands.as_mut().expect("private queue").wait(timeout);
        match status {
            Ok(VulkanFenceWait::Signaled) => {
                self.phase = next;
                Ok(VulkanFenceWait::Signaled)
            }
            Ok(VulkanFenceWait::TimedOut) => Ok(VulkanFenceWait::TimedOut),
            Err(VulkanError::InvalidTimeout) => Err(VulkanError::InvalidTimeout.into()),
            Ok(VulkanFenceWait::Idle) => {
                self.phase = Phase::Poisoned;
                Err(VulkanF16TransferError::WrongPhase)
            }
            Err(error) => {
                self.phase = Phase::Poisoned;
                Err(error.into())
            }
        }
    }

    /// Decode into the same allocation only after Vulkan has returned it to
    /// Android. Android performs a synchronous CPU unlock before the image
    /// becomes eligible for a subsequent Vulkan copy.
    pub fn decode(
        &mut self,
        decoder: &mut NativeF16ImageDecoder<'_>,
    ) -> Result<DecodedHardwareRgba, VulkanF16TransferError> {
        if !matches!(self.phase, Phase::Android | Phase::Readback) {
            return Err(VulkanF16TransferError::WrongPhase);
        }
        let layout = decoder.layout();
        if (layout.width(), layout.height()) != self.dimensions() {
            // Invalid geometry hasn't touched the buffer or changed owners.
            return Err(ImageDecodeError::IncompatibleHardwareDestination.into());
        }
        self.phase = Phase::Poisoned;
        let buffer = self.buffer.as_mut().expect("private Android image");
        // SAFETY: release fence signaled, image is Android-owned, and no
        // descriptor or buffer handle is visible outside this session.
        let mut write = unsafe { buffer.lock_write() }?;
        let decoded = decoder.decode_hardware(&mut write)?;
        write.unlock_sync()?;
        self.phase = Phase::Decoded;
        Ok(decoded)
    }

    /// Copy the decoded pixels without a Rust-side upload. The source image
    /// is returned to Android in the same GENERAL layout before the fence.
    pub fn submit_copy(&mut self) -> Result<(), VulkanF16TransferError> {
        let rect = PixelRect::new(0, 0, self.extent.width as i32, self.extent.height as i32)
            .ok_or(VulkanF16TransferError::InvalidRegion)?;
        self.submit_copy_region(rect)
    }

    /// Copy only a checked source rectangle to the start of coherent
    /// staging. The source image is still wholly acquired/released. No
    /// bytes beyond the copied prefix become visible as pixels.
    pub fn submit_copy_region(&mut self, rect: PixelRect) -> Result<(), VulkanF16TransferError> {
        if self.phase != Phase::Decoded {
            return Err(VulkanF16TransferError::WrongPhase);
        }
        let (width, height) = self.dimensions();
        if !rect.fits_in(width, height) {
            return Err(VulkanF16TransferError::InvalidRegion);
        }
        let x = rect.x();
        let y = rect.y();
        let bridge = self.bridge.as_ref().expect("private Vulkan image");
        let output = self.output.as_ref().expect("private readback");
        let extent = Extent {
            width: x.len() as u32,
            height: y.len() as u32,
            depth: 1,
        };
        let offset = [x.start as i32, y.start as i32, 0];
        self.phase = Phase::Poisoned;
        self.commands
            .as_mut()
            .expect("private queue")
            .submit(|command| {
                readback::copy_foreign_f16_image(
                    command,
                    bridge.active_image,
                    bridge.family,
                    offset,
                    extent,
                    output,
                );
                Ok(())
            })?;
        self.copy_region = Some(rect);
        self.phase = Phase::CopyPending;
        Ok(())
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.extent.width as usize, self.extent.height as usize)
    }

    /// Region represented by the latest successful, fence-completed copy.
    pub fn copied_region(&self) -> Option<PixelRect> {
        if self.phase == Phase::Readback {
            self.copy_region
        } else {
            None
        }
    }

    /// Borrow one tightly packed row relative to the completed copy region.
    pub fn pixel_row(&self, y: usize) -> Option<&[[u8; 8]]> {
        let rect = self.copied_region()?;
        let width = rect.x().len();
        if y >= rect.y().len() {
            return None;
        }
        let first = y * width;
        self.pixels()?.get(first..first + width)
    }

    /// Borrow tightly packed native-endian F16 channel bytes after the copy
    /// and release fence completes. No view is exposed on errors or timeout.
    pub fn pixels(&self) -> Option<&[[u8; 8]]> {
        let rect = self.copied_region()?;
        let count = rect.x().len() * rect.y().len();
        // SAFETY: exact checked rectangle uses two u32 words/pixel;
        // only this prefix was initialized by the fence-completed copy.
        unsafe { self.output.as_ref()?.f16_prefix(count) }
    }
}
impl Drop for NativeVulkanF16Transfer {
    fn drop(&mut self) {
        if let Some(mut commands) = self.commands.take() {
            if !commands.settle_for_drop() {
                // Completion is uncertain. All native resources, including
                // ownership of the original Android allocation, stay retained.
                core::mem::forget(self.output.take());
                core::mem::forget(self.bridge.take());
                core::mem::forget(self.buffer.take());
                core::mem::forget(commands);
                return;
            }
        }
        drop(self.output.take());
        drop(self.bridge.take());
        drop(self.buffer.take());
    }
}
