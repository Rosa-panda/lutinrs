//! Exact portable uniform ABI for typed graph bindings.
//! Matrices are column-major and each scalar/vector/matrix column uses a 16-byte slot.
use crate::{GpuError, shader::{BindingKind, ValueKind}};

/// Caller-owned values. Packing preserves IEEE f32 bit patterns and zeroes
/// ABI padding; no hidden matrix transpose or normalization.
#[derive(Clone, Copy, Debug)]
pub enum UniformData<'a> {
    ScalarVector(&'a [f32]),
    Mat3(&'a [[f32; 3]; 3]),
    Mat4(&'a [[f32; 4]; 4]),
    Mat3Palette(&'a [[[f32; 3]; 3]]),
    Mat4Palette(&'a [[[f32; 4]; 4]]),
    Vec4Palette(&'a [[f32; 4]]),
}

fn invalid() -> GpuError { GpuError::InvalidDescriptor("uniform data does not match typed graph binding") }

/// Validate exact data type/count and return the size of the portable ABI block.
pub fn uniform_bytes(kind: BindingKind, data: UniformData<'_>) -> Result<usize, GpuError> {
    let bytes = match (kind, data) {
        (BindingKind::Uniform(kind), UniformData::ScalarVector(values)) => {
            let lanes = match kind { ValueKind::Scalar => 1, ValueKind::Vec2 => 2, ValueKind::Vec3 => 3, ValueKind::Vec4 => 4 };
            if values.len() != lanes { return Err(invalid()); }
            16
        }
        (BindingKind::UniformMat3, UniformData::Mat3(_)) => 48,
        (BindingKind::UniformMat4, UniformData::Mat4(_)) => 64,
        (BindingKind::UniformMat3Array(count), UniformData::Mat3Palette(values)) if (1..=256).contains(&count) && values.len() == usize::from(count) => usize::from(count) * 48,
        (BindingKind::UniformMat4Array(count), UniformData::Mat4Palette(values)) if (1..=256).contains(&count) && values.len() == usize::from(count) => usize::from(count) * 64,
        (BindingKind::UniformVec4Array(count), UniformData::Vec4Palette(values)) if (1..=1024).contains(&count) && values.len() == usize::from(count) => usize::from(count) * 16,
        _ => return Err(invalid()),
    };
    Ok(bytes)
}

/// Pack into an exact caller-provided byte slice with zeroed padding.
/// Validation completes before any caller output is modified.
pub fn pack_uniform_into(kind: BindingKind, data: UniformData<'_>, output: &mut [u8]) -> Result<(), GpuError> {
    if output.len() != uniform_bytes(kind, data)? { return Err(GpuError::InvalidDescriptor("uniform output byte length mismatch")); }
    output.fill(0);
    fn put(output: &mut [u8], slot: usize, values: &[f32]) {
        for (channel, value) in values.iter().enumerate() {
            let start = slot * 16 + channel * 4;
            output[start..start + 4].copy_from_slice(&value.to_ne_bytes());
        }
    }
    match data {
        UniformData::ScalarVector(values) => put(output, 0, values),
        UniformData::Mat3(matrix) => for (column, values) in matrix.iter().enumerate() { put(output, column, values); },
        UniformData::Mat4(matrix) => for (column, values) in matrix.iter().enumerate() { put(output, column, values); },
        UniformData::Mat3Palette(matrices) => for (index, matrix) in matrices.iter().enumerate() {
            for (column, values) in matrix.iter().enumerate() { put(output, index * 3 + column, values); }
        },
        UniformData::Mat4Palette(matrices) => for (index, matrix) in matrices.iter().enumerate() {
            for (column, values) in matrix.iter().enumerate() { put(output, index * 4 + column, values); }
        },
        UniformData::Vec4Palette(values) => for (index, value) in values.iter().enumerate() { put(output, index, value); },
    }
    Ok(())
}

/// Allocate and pack one bounded uniform binding (at most 16 KiB).
pub fn pack_uniform(kind: BindingKind, data: UniformData<'_>) -> Result<Vec<u8>, GpuError> {
    let mut bytes = vec![0; uniform_bytes(kind, data)?];
    pack_uniform_into(kind, data, &mut bytes)?;
    Ok(bytes)
}

/// Metadata of a packed binding in a CPU staging arena; the offset is always
/// compatible with the native graph's conservative uniform alignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UniformRange { pub kind: BindingKind, pub offset: u64, pub size: u64 }

/// Contiguous portable staging bytes for multiple uniform bindings.
/// Intended for immutable batches uploaded to one ordinary owned GPU buffer.
#[derive(Debug)]
pub struct UniformArena { bytes: Vec<u8>, maximum: usize, entries: usize }

impl UniformArena {
    pub fn new(maximum: usize) -> Result<Self, GpuError> {
        if maximum == 0 || maximum > 16 * 1024 * 1024 {
            return Err(GpuError::InvalidDescriptor("uniform arena capacity must be 1 byte..16 MiB"));
        }
        Ok(Self { bytes: Vec::new(), maximum, entries: 0 })
    }

    /// Append one exact typed binding. Every inter-binding alignment gap and
    /// matrix/vector padding byte is initialized to zero.
    pub fn push(&mut self, kind: BindingKind, data: UniformData<'_>) -> Result<UniformRange, GpuError> {
        if self.entries >= 4096 { return Err(GpuError::InvalidDescriptor("uniform arena binding count limit")); }
        let size = uniform_bytes(kind, data)?;
        let alignment = crate::native_device::GRAPH_UNIFORM_OFFSET_ALIGNMENT as usize;
        let offset = self.bytes.len().checked_add(alignment - 1).ok_or(GpuError::SizeOverflow)? / alignment * alignment;
        let end = offset.checked_add(size).ok_or(GpuError::SizeOverflow)?;
        if end > self.maximum { return Err(GpuError::InvalidDescriptor("uniform arena capacity exceeded")); }
        self.bytes.try_reserve(end - self.bytes.len()).map_err(|_| GpuError::SizeOverflow)?;
        self.bytes.resize(end, 0);
        pack_uniform_into(kind, data, &mut self.bytes[offset..end])?;
        self.entries += 1;
        Ok(UniformRange { kind, offset: offset as u64, size: size as u64 })
    }

    pub fn bytes(&self) -> &[u8] { &self.bytes }
    pub fn len(&self) -> usize { self.entries }
    pub fn is_empty(&self) -> bool { self.entries == 0 }

    /// Upload the complete packed block once; no raw native handles exposed.
    pub fn upload(&self, device: &crate::native_device::NativeDevice, placement: crate::native_device::BufferPlacement) -> Result<crate::native_device::NativeBuffer, GpuError> {
        if self.is_empty() { return Err(GpuError::InvalidDescriptor("cannot upload an empty uniform arena")); }
        let buffer = device.create_buffer_with_placement(crate::BufferDescriptor::new(self.bytes.len() as u64,
            crate::BufferUsage::UNIFORM | crate::BufferUsage::COPY_DESTINATION)?, placement)?;
        device.write_buffer(&buffer, 0, &self.bytes)?;
        Ok(buffer)
    }
}
