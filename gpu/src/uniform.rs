//! Exact portable uniform ABI for typed graph bindings.
//! Matrices are column-major and each scalar/vector/matrix column uses a 16-byte slot.
use crate::{GpuError, shader::{BindingKind, ValueKind}};

/// Caller-owned values. Packing preserves IEEE f32 bit patterns and zeroes
/// ABI padding; no hidden matrix transpose or normalization.
#[derive(Clone, Copy, Debug)]
pub enum UniformData<'a> {
    ScalarVector(&'a [f32]),
    Mat2(&'a [[f32;2];2]),
    Mat3(&'a [[f32; 3]; 3]),
    Mat4(&'a [[f32; 4]; 4]),
    Mat2Palette(&'a [[[f32;2];2]]),
    Mat3Palette(&'a [[[f32; 3]; 3]]),
    Mat4Palette(&'a [[[f32; 4]; 4]]),
    Vec4Palette(&'a [[f32; 4]]),
    /// Tightly provided caller scalars/vectors, packed into padded 16-byte array slots.
    PaddedVectorPalette{kind:ValueKind,values:&'a [f32]},
}

fn lanes(kind:ValueKind)->usize{match kind{ValueKind::Scalar=>1,ValueKind::Vec2=>2,ValueKind::Vec3=>3,ValueKind::Vec4=>4}}

fn invalid() -> GpuError { GpuError::InvalidDescriptor("uniform data does not match typed graph binding") }

/// Validate exact data type/count and return the size of the portable ABI block.
pub fn uniform_bytes(kind: BindingKind, data: UniformData<'_>) -> Result<usize, GpuError> {
    let bytes = match (kind, data) {
        (BindingKind::Uniform(kind), UniformData::ScalarVector(values)) => {
            let lanes = lanes(kind);
            if values.len() != lanes { return Err(invalid()); }
            16
        }
        (BindingKind::UniformVec4Array(2),UniformData::Mat2(_))=>32,
        (BindingKind::UniformVec4Array(count),UniformData::Mat2Palette(values)) if (2..=1024).contains(&count)&&count.is_multiple_of(2)&&values.len()==usize::from(count)/2=>usize::from(count)*16,
        (BindingKind::UniformMat3, UniformData::Mat3(_)) => 48,
        (BindingKind::UniformMat4, UniformData::Mat4(_)) => 64,
        (BindingKind::UniformMat3Array(count), UniformData::Mat3Palette(values)) if (1..=256).contains(&count) && values.len() == usize::from(count) => usize::from(count) * 48,
        (BindingKind::UniformMat4Array(count), UniformData::Mat4Palette(values)) if (1..=256).contains(&count) && values.len() == usize::from(count) => usize::from(count) * 64,
        (BindingKind::UniformVec4Array(count), UniformData::Vec4Palette(values)) if (1..=1024).contains(&count) && values.len() == usize::from(count) => usize::from(count) * 16,
        (BindingKind::UniformVec4Array(count),UniformData::PaddedVectorPalette{kind,values}) if (1..=1024).contains(&count)&&values.len()==usize::from(count)*lanes(kind)=>usize::from(count)*16,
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
        UniformData::Mat2(matrix)=>for (column,values) in matrix.iter().enumerate(){put(output,column,values);},
        UniformData::Mat2Palette(matrices)=>for (index,matrix) in matrices.iter().enumerate(){for (column,values) in matrix.iter().enumerate(){put(output,index*2+column,values);}},
        UniformData::Mat3(matrix) => for (column, values) in matrix.iter().enumerate() { put(output, column, values); },
        UniformData::Mat4(matrix) => for (column, values) in matrix.iter().enumerate() { put(output, column, values); },
        UniformData::Mat3Palette(matrices) => for (index, matrix) in matrices.iter().enumerate() {
            for (column, values) in matrix.iter().enumerate() { put(output, index * 3 + column, values); }
        },
        UniformData::Mat4Palette(matrices) => for (index, matrix) in matrices.iter().enumerate() {
            for (column, values) in matrix.iter().enumerate() { put(output, index * 4 + column, values); }
        },
        UniformData::Vec4Palette(values) => for (index, value) in values.iter().enumerate() { put(output, index, value); },
        UniformData::PaddedVectorPalette{kind,values}=>for (index,value) in values.chunks_exact(lanes(kind)).enumerate(){put(output,index,value);},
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
pub struct UniformRange { pub kind: BindingKind, pub offset: u64, pub size: u64, owner: u64 }

/// Contiguous portable staging bytes for multiple uniform bindings.
/// Supports exact typed in-place updates to previously allocated binding ranges.
#[derive(Debug)]
pub struct UniformArena { owner: u64, bytes: Vec<u8>, maximum: usize, ranges: Vec<UniformRange> }

static NEXT_ARENA: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl UniformArena {
    pub fn new(maximum: usize) -> Result<Self, GpuError> {
        if maximum == 0 || maximum > 16 * 1024 * 1024 {
            return Err(GpuError::InvalidDescriptor("uniform arena capacity must be 1 byte..16 MiB"));
        }
        Ok(Self { owner: crate::resource::allocate_id(&NEXT_ARENA)?, bytes: Vec::new(), maximum, ranges: Vec::new() })
    }

    /// Append one exact typed binding. Every inter-binding alignment gap and
    /// matrix/vector padding byte is initialized to zero.
    pub fn push(&mut self, kind: BindingKind, data: UniformData<'_>) -> Result<UniformRange, GpuError> {
        if self.ranges.len() >= 4096 { return Err(GpuError::InvalidDescriptor("uniform arena binding count limit")); }
        let size = uniform_bytes(kind, data)?;
        let alignment = crate::native_device::GRAPH_UNIFORM_OFFSET_ALIGNMENT as usize;
        let offset = self.bytes.len().checked_add(alignment - 1).ok_or(GpuError::SizeOverflow)? / alignment * alignment;
        let end = offset.checked_add(size).ok_or(GpuError::SizeOverflow)?;
        if end > self.maximum { return Err(GpuError::InvalidDescriptor("uniform arena capacity exceeded")); }
        self.ranges.try_reserve(1).map_err(|_| GpuError::SizeOverflow)?;
        self.bytes.try_reserve(end - self.bytes.len()).map_err(|_| GpuError::SizeOverflow)?;
        self.bytes.resize(end, 0);
        pack_uniform_into(kind, data, &mut self.bytes[offset..end])?;
        let range = UniformRange { kind, offset: offset as u64, size: size as u64, owner: self.owner };
        self.ranges.push(range);
        Ok(range)
    }

    pub fn bytes(&self) -> &[u8] { &self.bytes }
    pub fn len(&self) -> usize { self.ranges.len() }
    pub fn is_empty(&self) -> bool { self.ranges.is_empty() }

    fn bounds(&self, range: UniformRange) -> Result<std::ops::Range<usize>, GpuError> {
        let valid = range.owner == self.owner && self.ranges.binary_search_by_key(&range.offset, |record| record.offset)
            .ok().is_some_and(|index| self.ranges[index] == range);
        if !valid { return Err(GpuError::InvalidDescriptor("foreign or altered uniform arena range")); }
        let start = usize::try_from(range.offset).map_err(|_| GpuError::SizeOverflow)?;
        let end = start.checked_add(usize::try_from(range.size).map_err(|_| GpuError::SizeOverflow)?).ok_or(GpuError::SizeOverflow)?;
        if end > self.bytes.len() { return Err(GpuError::InvalidDescriptor("uniform arena range outside bytes")); }
        Ok(start..end)
    }

    /// Replace one existing binding's exact typed values without changing its offset.
    /// The immutable returned range must originate from this arena.
    pub fn replace(&mut self, range: UniformRange, data: UniformData<'_>) -> Result<(), GpuError> {
        let bounds = self.bounds(range)?;
        pack_uniform_into(range.kind, data, &mut self.bytes[bounds])
    }

    /// Upload selected updated binding ranges in one native buffer write batch.
    /// Caller supplies the ordinary buffer previously allocated for these bytes.
    pub fn upload_ranges(&self, device: &crate::native_device::NativeDevice, buffer: &crate::native_device::NativeBuffer, ranges: &[UniformRange]) -> Result<(), GpuError> {
        if ranges.is_empty() || ranges.len() > 4096 || !buffer.descriptor().usage().contains(crate::BufferUsage::UNIFORM) {
            return Err(GpuError::InvalidDescriptor("uniform update requires 1..4096 selected ranges and uniform usage"));
        }
        let mut writes = Vec::with_capacity(ranges.len());
        for &range in ranges {
            let bounds = self.bounds(range)?;
            writes.push(crate::native_device::BufferWrite { offset: range.offset, bytes: &self.bytes[bounds] });
        }
        device.write_buffer_regions(buffer, &writes)
    }

    /// Upload the complete packed block once; no raw native handles exposed.
    pub fn upload(&self, device: &crate::native_device::NativeDevice, placement: crate::native_device::BufferPlacement) -> Result<crate::native_device::NativeBuffer, GpuError> {
        if self.is_empty() { return Err(GpuError::InvalidDescriptor("cannot upload an empty uniform arena")); }
        let buffer = device.create_buffer_with_placement(crate::BufferDescriptor::new(self.bytes.len() as u64,
            crate::BufferUsage::UNIFORM | crate::BufferUsage::COPY_DESTINATION)?, placement)?;
        device.write_buffer(&buffer, 0, &self.bytes)?;
        Ok(buffer)
    }
}
