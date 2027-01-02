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
