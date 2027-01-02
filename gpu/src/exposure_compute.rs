//! Bounded HDR luminance statistics and exposure compute.
//!
//! Two fixed kernels per [`ExposureConfig`], each lowered to SPIR-V 1.0
//! (Vulkan GLCompute) and Metal Shading Language:
//!
//! 1. `gpu_exposure_tiles`: one invocation per `8×8` or `16×16` tile of an
//!    application-owned linear-colour pixel buffer of explicit format and
//!    bounded size (at most 4096×4096). Each invocation builds an independent
//!    log2-luminance histogram with 16 or 32 bins plus under-range, over-range
//!    and invalid slots, and writes it to that tile's fixed slot range.
//! 2. `gpu_exposure_reduce`: one workgroup of `slots` invocations sums every
//!    tile's slots, then invocation 0 computes the geometric-mean luminance of
//!    the pixels between two percentiles of the valid histogram and a target
//!    exposure `key / mean`, clamped, for `renderer.toneMappingExposure`.
//!
//! Luminance follows three.js r188 `ColorManagement` (Rec. 709 coefficients
//! for linear sRGB by default; the caller passes the working space's
//! coefficients). Exposure is the scalar that r188 tone mapping multiplies the
//! linear colour by. Callers supply no source, expression, address, image or
//! screen capture; the kernels do no automatic command recording.
//!
//! Source-level only; module declaration and native dispatch belong to the GPU
//! integration line. See `EXPOSURE_COMPUTE.md`.

use crate::{BufferDescriptor, BufferUsage, GpuError};
use std::fmt::Write as _;

/// Largest image width or height.
pub const MAX_IMAGE_EXTENT: u32 = 4096;
/// Size, in bytes, of the parameter uniform block.
pub const PARAMS_SIZE: u64 = 80;
/// Words after the per-slot totals in the stats buffer.
pub const STATS_TAIL_WORDS: u32 = 8;
/// Three.js r188 Rec. 709 luminance coefficients (linear sRGB).
pub const REC709_LUMINANCE: [f32; 3] = [0.2126, 0.7152, 0.0722];
/// Stats flag: no valid pixel fell in the percentile window; `exposure` is the
/// fallback and the means are zero.
pub const STATS_FALLBACK: u32 = 1;
/// Lowest accepted `min_log2` and highest accepted `max_log2`.
pub const LOG2_RANGE_LIMIT: f32 = 64.0;

/// Pixel storage of the input buffer; both are linear colour, alpha ignored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    /// Four little-endian `f32` per pixel (16 bytes).
    Rgba32Float,
    /// Four little-endian IEEE half floats per pixel (8 bytes), `r | g << 16`
    /// in the first word and `b | a << 16` in the second.
    Rgba16Float,
}

impl PixelFormat {
    pub const fn bytes_per_pixel(self) -> u64 {
        match self {
            Self::Rgba32Float => 16,
            Self::Rgba16Float => 8,
        }
    }
}

/// Square tile edge in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileSize {
    Eight,
    Sixteen,
}

impl TileSize {
    pub const fn pixels(self) -> u32 {
        match self {
            Self::Eight => 8,
            Self::Sixteen => 16,
        }
    }
}

/// Histogram bin count between `min_log2` and `max_log2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistogramBins {
    Sixteen,
    ThirtyTwo,
}

impl HistogramBins {
    pub const fn count(self) -> u32 {
        match self {
            Self::Sixteen => 16,
            Self::ThirtyTwo => 32,
        }
    }
}

/// Invocations per workgroup of the tile kernel.
pub const TILE_WORKGROUP_SIZE: u32 = 64;

/// Fixed kernel configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExposureConfig {
    format: PixelFormat,
    tile: TileSize,
    bins: HistogramBins,
}

impl ExposureConfig {
    pub const fn new(format: PixelFormat, tile: TileSize, bins: HistogramBins) -> Self {
        Self { format, tile, bins }
    }
    pub const fn format(self) -> PixelFormat {
        self.format
    }
    pub const fn tile(self) -> TileSize {
        self.tile
    }
    pub const fn bins(self) -> HistogramBins {
        self.bins
    }

    /// Slots per tile histogram: under-range, `bins`, over-range, invalid.
    pub const fn slots(self) -> u32 {
        self.bins.count() + 3
    }
    /// Slot of pixels below `min_log2` (including zero luminance).
    pub const fn under_slot(self) -> u32 {
        0
    }
    /// Slot of bin `i`.
    pub const fn bin_slot(self, bin: u32) -> u32 {
        1 + bin
    }
    /// Slot of pixels at or above `max_log2`.
    pub const fn over_slot(self) -> u32 {
        self.bins.count() + 1
    }
    /// Slot of pixels with a nonfinite colour channel.
    pub const fn invalid_slot(self) -> u32 {
        self.bins.count() + 2
    }
    /// Largest tile count along one axis.
    pub const fn max_tiles_per_axis(self) -> u32 {
        MAX_IMAGE_EXTENT.div_ceil(self.tile.pixels())
    }
    /// Tile grid for an image extent.
    pub const fn tile_grid(self, width: u32, height: u32) -> [u32; 2] {
        [
            width.div_ceil(self.tile.pixels()),
            height.div_ceil(self.tile.pixels()),
        ]
    }
}

/// A fixed buffer role shared by both kernels; binding numbers never change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExposureRole {
    /// Uniform block, see [`pack_params`]; read by both kernels.
    Params,
    /// Storage pixels `width * height` in row-major order; read by the tile kernel.
    Pixels,
    /// Storage `u32[tiles * slots]`; written by the tile kernel, read by the
    /// reduce kernel.
    TileCounts,
    /// Storage `u32[slots + STATS_TAIL_WORDS]`; written by the reduce kernel.
    Stats,
}

impl ExposureRole {
    pub const ALL: [Self; 4] = [Self::Params, Self::Pixels, Self::TileCounts, Self::Stats];

    pub const fn binding(self) -> u8 {
        match self {
            Self::Params => 0,
            Self::Pixels => 1,
            Self::TileCounts => 2,
            Self::Stats => 3,
        }
    }

    pub const fn is_uniform(self) -> bool {
        matches!(self, Self::Params)
    }
    pub const fn used_by_tiles(self) -> bool {
        !matches!(self, Self::Stats)
    }
    pub const fn used_by_reduce(self) -> bool {
        !matches!(self, Self::Pixels)
    }
}

/// Per-dispatch uniform values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExposureParams {
    pub width: u32,
    pub height: u32,
    /// Lower histogram edge, log2 of luminance.
    pub min_log2: f32,
    /// Upper histogram edge, log2 of luminance.
    pub max_log2: f32,
    /// RGB luminance coefficients of the working colour space.
    pub luminance: [f32; 3],
    /// Lower percentile of the valid pixels kept for the mean, `0..1`.
    pub low_percentile: f32,
    /// Upper percentile, greater than `low_percentile`, at most 1.
    pub high_percentile: f32,
    /// Target mean luminance after exposure (middle grey key, e.g. 0.18).
    pub key: f32,
    /// Exposure written when the percentile window holds no pixel.
    pub fallback_exposure: f32,
    pub min_exposure: f32,
    pub max_exposure: f32,
}

impl ExposureParams {
    pub fn validate(&self) -> Result<(), GpuError> {
        let bad = |reason| Err(GpuError::InvalidDescriptor(reason));
        if !(1..=MAX_IMAGE_EXTENT).contains(&self.width)
            || !(1..=MAX_IMAGE_EXTENT).contains(&self.height)
        {
            return bad("exposure image extent outside 1..4096");
        }
        let finite = [
            self.min_log2,
            self.max_log2,
            self.low_percentile,
            self.high_percentile,
            self.key,
            self.fallback_exposure,
            self.min_exposure,
            self.max_exposure,
        ];
        if finite.iter().chain(&self.luminance).any(|v| !v.is_finite()) {
            return bad("nonfinite exposure parameter");
        }
        if self.min_log2 < -LOG2_RANGE_LIMIT
            || self.max_log2 > LOG2_RANGE_LIMIT
            || self.min_log2 >= self.max_log2
        {
            return bad("log2 luminance range must satisfy -64 <= min < max <= 64");
        }
        let sum: f32 = self.luminance.iter().sum();
        if self.luminance.iter().any(|c| *c < 0.0) || sum <= 0.0 || sum > 1.0 + 1e-4 {
            return bad("luminance coefficients must be non-negative with a sum in (0, 1]");
        }
        if !(0.0..1.0).contains(&self.low_percentile)
            || self.high_percentile <= self.low_percentile
            || self.high_percentile > 1.0
        {
            return bad("percentiles must satisfy 0 <= low < high <= 1");
        }
        if self.key <= 0.0 || self.min_exposure <= 0.0 || self.max_exposure < self.min_exposure {
            return bad("key and exposure bounds must be positive with min <= max");
        }
        if self.fallback_exposure < self.min_exposure || self.fallback_exposure > self.max_exposure
        {
            return bad("fallback exposure outside the exposure bounds");
        }
        Ok(())
    }

    fn scale(&self, config: ExposureConfig) -> f32 {
        config.bins.count() as f32 / (self.max_log2 - self.min_log2)
    }
    fn step(&self, config: ExposureConfig) -> f32 {
        (self.max_log2 - self.min_log2) / config.bins.count() as f32
    }
}

/// Native descriptors per role.
#[derive(Clone, Copy, Debug, Default)]
pub struct ExposureBuffers {
    pub params: Option<BufferDescriptor>,
    pub pixels: Option<BufferDescriptor>,
    pub tile_counts: Option<BufferDescriptor>,
    pub stats: Option<BufferDescriptor>,
}

impl ExposureBuffers {
    pub const fn get(&self, role: ExposureRole) -> Option<BufferDescriptor> {
        match role {
            ExposureRole::Params => self.params,
            ExposureRole::Pixels => self.pixels,
            ExposureRole::TileCounts => self.tile_counts,
            ExposureRole::Stats => self.stats,
        }
    }
}

/// The two lowered kernels of one configuration.
#[derive(Clone, Debug)]
pub struct ExposureShaders {
    config: ExposureConfig,
    tile_spirv: Vec<u32>,
    tile_metal: String,
    reduce_spirv: Vec<u32>,
    reduce_metal: String,
}

impl ExposureShaders {
    pub fn new(config: ExposureConfig) -> Self {
        Self {
            config,
            tile_spirv: emit_tile_spirv(config),
            tile_metal: emit_tile_metal(config),
            reduce_spirv: emit_reduce_spirv(config),
            reduce_metal: emit_reduce_metal(config),
        }
    }

    pub const fn config(&self) -> ExposureConfig {
        self.config
    }
    pub fn tile_spirv(&self) -> &[u32] {
        &self.tile_spirv
    }
    pub fn tile_metal(&self) -> &str {
        &self.tile_metal
    }
    pub fn reduce_spirv(&self) -> &[u32] {
        &self.reduce_spirv
    }
    pub fn reduce_metal(&self) -> &str {
        &self.reduce_metal
    }
    pub const fn tile_entry_point(&self) -> &'static str {
        "gpu_exposure_tiles"
    }
    pub const fn reduce_entry_point(&self) -> &'static str {
        "gpu_exposure_reduce"
    }
    /// Workgroup (threadgroup) size of the reduce kernel; dispatch exactly one.
    pub const fn reduce_workgroup_size(&self) -> u32 {
        self.config.slots()
    }

    /// Groups of [`TILE_WORKGROUP_SIZE`] for the tile kernel.
    pub fn tile_dispatch_groups(&self, params: &ExposureParams) -> Result<[u32; 3], GpuError> {
        params.validate()?;
        let [x, y] = self.config.tile_grid(params.width, params.height);
        Ok([(x * y).div_ceil(TILE_WORKGROUP_SIZE), 1, 1])
    }

    /// The reduce kernel always runs one workgroup.
    pub const fn reduce_dispatch_groups(&self) -> [u32; 3] {
        [1, 1, 1]
    }

    /// Exact byte length of a role for `params`.
    pub fn required_bytes(
        &self,
        role: ExposureRole,
        params: &ExposureParams,
    ) -> Result<u64, GpuError> {
        params.validate()?;
        let [x, y] = self.config.tile_grid(params.width, params.height);
        let slots = u64::from(self.config.slots());
        let bytes = match role {
            ExposureRole::Params => PARAMS_SIZE,
            ExposureRole::Pixels => {
                u64::from(params.width)
                    * u64::from(params.height)
                    * self.config.format.bytes_per_pixel()
            }
            ExposureRole::TileCounts => u64::from(x) * u64::from(y) * slots * 4,
            ExposureRole::Stats => (slots + u64::from(STATS_TAIL_WORDS)) * 4,
        };
        Ok(bytes)
    }

    /// Check values, usages and ranges before a native adapter binds the
    /// buffers for both dispatches. The adapter must still check device
    /// identity, insert the storage barrier between the two dispatches, and
    /// keep `TileCounts` from aliasing `Pixels` or `Stats`.
    pub fn validate_buffers(
        &self,
        params: &ExposureParams,
        buffers: &ExposureBuffers,
    ) -> Result<(), GpuError> {
        params.validate()?;
        for role in ExposureRole::ALL {
            let buffer = buffers
                .get(role)
                .ok_or(GpuError::InvalidDescriptor("missing exposure buffer"))?;
            let usage = if role.is_uniform() {
                BufferUsage::UNIFORM
            } else {
                BufferUsage::STORAGE
            };
            if !buffer.usage().contains(usage) {
                return Err(GpuError::InvalidDescriptor(
                    "exposure buffer usage mismatch",
                ));
            }
            buffer.validate_range(0, self.required_bytes(role, params)?)?;
        }
        Ok(())
    }
}

// ---- CPU reference ----

/// Statistics written by the reduce kernel.
#[derive(Clone, Debug, PartialEq)]
pub struct ExposureStats {
    /// Per-slot totals over all tiles.
    pub totals: Vec<u32>,
    /// Mean log2 luminance inside the percentile window (0 on fallback).
    pub mean_log2: f32,
    /// `2^mean_log2` (0 on fallback).
    pub mean_luminance: f32,
    /// `clamp(key / 2^mean_log2, min_exposure, max_exposure)`, or the fallback.
    pub exposure: f32,
    /// Pixel weight inside the percentile window.
    pub window_weight: f32,
    pub valid_pixels: u32,
    pub invalid_pixels: u32,
    pub flags: u32,
}

/// Slot of one pixel, with the kernel's operation order.
pub fn pixel_slot(config: ExposureConfig, params: &ExposureParams, rgb: [f32; 3]) -> u32 {
    if rgb.iter().any(|v| !v.is_finite()) {
        return config.invalid_slot();
    }
    let [r, g, b] = rgb.map(|v| v.max(0.0));
    let [cr, cg, cb] = params.luminance;
    let luminance = r * cr + g * cg + b * cb;
    let t = (luminance.log2() - params.min_log2) * params.scale(config);
    let bins = config.bins.count();
    if t < 0.0 {
        config.under_slot()
    } else if t >= bins as f32 {
        config.over_slot()
    } else {
        config.bin_slot((t.floor() as u32).min(bins - 1))
    }
}

/// CPU reference of the tile kernel; `pixels` are decoded RGBA, row-major.
/// For [`PixelFormat::Rgba16Float`] pass values already rounded to half.
pub fn tile_counts_reference(
    config: ExposureConfig,
    params: &ExposureParams,
    pixels: &[[f32; 4]],
) -> Result<Vec<u32>, GpuError> {
    params.validate()?;
    let (width, height) = (params.width as usize, params.height as usize);
    if pixels.len() != width * height {
        return Err(GpuError::InvalidDescriptor(
            "exposure pixel count does not match the extent",
        ));
    }
    let [tiles_x, tiles_y] = config.tile_grid(params.width, params.height);
    let (tile, slots) = (config.tile.pixels() as usize, config.slots() as usize);
    let mut counts = vec![0u32; tiles_x as usize * tiles_y as usize * slots];
    for (index, pixel) in pixels.iter().enumerate() {
        let (x, y) = (index % width, index / width);
        let tile_index = (y / tile) * tiles_x as usize + x / tile;
        let slot = pixel_slot(config, params, [pixel[0], pixel[1], pixel[2]]) as usize;
        counts[tile_index * slots + slot] += 1;
    }
    Ok(counts)
}

/// CPU reference of the reduce kernel.
pub fn reduce_reference(
    config: ExposureConfig,
    params: &ExposureParams,
    tile_counts: &[u32],
) -> Result<ExposureStats, GpuError> {
    params.validate()?;
    let [tiles_x, tiles_y] = config.tile_grid(params.width, params.height);
    let slots = config.slots() as usize;
    if tile_counts.len() != tiles_x as usize * tiles_y as usize * slots {
        return Err(GpuError::InvalidDescriptor(
            "exposure tile count length does not match the extent",
        ));
    }
    let mut totals = vec![0u32; slots];
    for tile in tile_counts.chunks_exact(slots) {
        for (total, count) in totals.iter_mut().zip(tile) {
            *total = total.wrapping_add(*count);
        }
    }
    Ok(stats_from_totals(config, params, totals))
}

fn stats_from_totals(
    config: ExposureConfig,
    params: &ExposureParams,
    totals: Vec<u32>,
) -> ExposureStats {
    let valid_slots = config.invalid_slot() as usize;
    let valid = totals[..valid_slots]
        .iter()
        .fold(0u32, |sum, count| sum.wrapping_add(*count));
    let invalid = totals[valid_slots];
    let valid_f = valid as f32;
    let (low, high) = (
        params.low_percentile * valid_f,
        params.high_percentile * valid_f,
    );
    let step = params.step(config);
    let (mut cumulative, mut sum, mut weight) = (0.0f32, 0.0f32, 0.0f32);
    for (slot, count) in totals[..valid_slots].iter().enumerate() {
        let value = slot_log2(config, params, slot as u32, step);
        let count = *count as f32;
        let next = cumulative + count;
        let inside = next.clamp(low, high) - cumulative.clamp(low, high);
        sum += inside * value;
        weight += inside;
        cumulative = next;
    }
    let has = weight > 0.0;
    let mean_log2 = if has { sum / weight } else { 0.0 };
    let exposure = if has {
        (params.key / mean_log2.exp2()).clamp(params.min_exposure, params.max_exposure)
    } else {
        params.fallback_exposure
    };
    ExposureStats {
        totals,
        mean_log2,
        mean_luminance: if has { mean_log2.exp2() } else { 0.0 },
        exposure,
        window_weight: weight,
        valid_pixels: valid,
        invalid_pixels: invalid,
        flags: if has { 0 } else { STATS_FALLBACK },
    }
}

fn slot_log2(config: ExposureConfig, params: &ExposureParams, slot: u32, step: f32) -> f32 {
    if slot == config.under_slot() {
        params.min_log2
    } else if slot == config.over_slot() {
        params.max_log2
    } else {
        params.min_log2 + ((slot - 1) as f32 + 0.5) * step
    }
}

// ---- Byte packing ----

/// Params uniform block (80 bytes, std140):
/// `uvec4 size` @0 (width, height, tiles x, tiles y);
/// `vec4 range` @16 (min log2, max log2, bins / (max − min), 0);
/// `vec4 luminance` @32 (r, g, b, 0);
/// `vec4 exposure` @48 (low percentile, high percentile, key, fallback);
/// `vec4 bounds` @64 (min exposure, max exposure, (max − min) / bins, 0).
pub fn pack_params(config: ExposureConfig, params: &ExposureParams) -> [u8; 80] {
    let [tiles_x, tiles_y] = config.tile_grid(params.width, params.height);
    let mut out = [0u8; 80];
    for (index, value) in [params.width, params.height, tiles_x, tiles_y]
        .into_iter()
        .enumerate()
    {
        out[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
    let floats = [
        params.min_log2,
        params.max_log2,
        params.scale(config),
        0.0,
        params.luminance[0],
        params.luminance[1],
        params.luminance[2],
        0.0,
        params.low_percentile,
        params.high_percentile,
        params.key,
        params.fallback_exposure,
        params.min_exposure,
        params.max_exposure,
        params.step(config),
        0.0,
    ];
    for (index, value) in floats.into_iter().enumerate() {
        let at = 16 + index * 4;
        out[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    out
}

/// IEEE 754 binary32 to binary16, round to nearest even.
pub fn f32_to_f16(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32;
    let mantissa = bits & 0x7f_ffff;
    if exponent == 0xff {
        return sign
            | 0x7c00
            | if mantissa != 0 {
                0x200 | (mantissa >> 13) as u16
            } else {
                0
            };
    }
    let half_exponent = exponent - 127 + 15;
    if half_exponent >= 0x1f {
        return sign | 0x7c00;
    }
    let round = |value: u32, remainder: u32, midpoint: u32| {
        if remainder > midpoint || (remainder == midpoint && value & 1 == 1) {
            value + 1
        } else {
            value
        }
    };
    if half_exponent <= 0 {
        if half_exponent < -10 {
            return sign;
        }
        let full = mantissa | 0x80_0000;
        let shift = (14 - half_exponent) as u32;
        let value = full >> shift;
        return sign | round(value, full & ((1 << shift) - 1), 1 << (shift - 1)) as u16;
    }
    let value = ((half_exponent as u32) << 10) | (mantissa >> 13);
    sign | round(value, mantissa & 0x1fff, 0x1000) as u16
}

/// IEEE 754 binary16 to binary32 (exact).
pub fn f16_to_f32(half: u16) -> f32 {
    let sign = (u32::from(half) & 0x8000) << 16;
    let exponent = u32::from((half >> 10) & 0x1f);
    let mantissa = u32::from(half & 0x3ff);
    match exponent {
        0 => {
            let magnitude = mantissa as f32 * (1.0 / 16_777_216.0);
            if sign != 0 {
                -magnitude
            } else {
                magnitude
            }
        }
        0x1f => f32::from_bits(sign | 0x7f80_0000 | (mantissa << 13)),
        _ => f32::from_bits(sign | ((exponent + 112) << 23) | (mantissa << 13)),
    }
}

/// Pixels for the `Pixels` binding in the configured format.
pub fn pack_pixels(format: PixelFormat, pixels: &[[f32; 4]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * format.bytes_per_pixel() as usize);
    for pixel in pixels {
        for channel in pixel {
            match format {
                PixelFormat::Rgba32Float => out.extend_from_slice(&channel.to_le_bytes()),
                PixelFormat::Rgba16Float => {
                    out.extend_from_slice(&f32_to_f16(*channel).to_le_bytes())
                }
            }
        }
    }
    out
}

/// Decode `Pixels` bytes back to RGBA `f32` (exact for half input).
pub fn unpack_pixels(format: PixelFormat, bytes: &[u8]) -> Vec<[f32; 4]> {
    match format {
        PixelFormat::Rgba32Float => bytes
            .as_chunks::<16>()
            .0
            .iter()
            .map(|p| {
                std::array::from_fn(|c| {
                    f32::from_le_bytes([p[c * 4], p[c * 4 + 1], p[c * 4 + 2], p[c * 4 + 3]])
                })
            })
            .collect(),
        PixelFormat::Rgba16Float => bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|p| {
                std::array::from_fn(|c| f16_to_f32(u16::from_le_bytes([p[c * 2], p[c * 2 + 1]])))
            })
            .collect(),
    }
}

/// Decode the `Stats` buffer.
pub fn unpack_stats(config: ExposureConfig, bytes: &[u8]) -> Result<ExposureStats, GpuError> {
    let words: Vec<u32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|w| u32::from_le_bytes(*w))
        .collect();
    let slots = config.slots() as usize;
    if words.len() != slots + STATS_TAIL_WORDS as usize {
        return Err(GpuError::InvalidDescriptor(
            "exposure stats length mismatch",
        ));
    }
    let tail = &words[slots..];
    Ok(ExposureStats {
        totals: words[..slots].to_vec(),
        mean_log2: f32::from_bits(tail[0]),
        mean_luminance: f32::from_bits(tail[1]),
        exposure: f32::from_bits(tail[2]),
        window_weight: f32::from_bits(tail[3]),
        valid_pixels: tail[4],
        invalid_pixels: tail[5],
        flags: tail[6],
    })
}

// ---- MSL lowering ----

const MSL_PARAMS: &str = "#include <metal_stdlib>\nusing namespace metal;\n\nstruct ExposureParams {\n    uint4 size;\n    float4 range;\n    float4 luminance;\n    float4 exposure;\n    float4 bounds;\n};\n\n";

fn emit_tile_metal(config: ExposureConfig) -> String {
    let (tile, bins, slots) = (config.tile.pixels(), config.bins.count(), config.slots());
    let max_tiles = config.max_tiles_per_axis();
    let (element, load) = match config.format {
        PixelFormat::Rgba32Float => ("float4", "const float4 rgb = float4(pixels[index].xyz, 0.0);"),
        PixelFormat::Rgba16Float => (
            "uint2",
            "const uint2 packed = pixels[index];\n            const float4 rgb = float4(float2(as_type<half2>(packed.x)), float(as_type<half2>(packed.y).x), 0.0);",
        ),
    };
    let mut s = String::from(MSL_PARAMS);
    let _ = write!(
        s,
        "kernel void gpu_exposure_tiles(constant ExposureParams& params [[buffer(0)]],
    device const {element}* pixels [[buffer(1)]],
    device uint* tile_counts [[buffer(2)]],
    uint gid [[thread_position_in_grid]]) {{
    const uint width = params.size.x, height = params.size.y, tiles_x = params.size.z, tiles_y = params.size.w;
    if (width > {MAX_IMAGE_EXTENT}u || height > {MAX_IMAGE_EXTENT}u || tiles_x > {max_tiles}u || tiles_y > {max_tiles}u) return;
    if (gid >= tiles_x * tiles_y) return;
    uint histogram[{slots}];
    for (uint k = 0; k < {slots}u; ++k) histogram[k] = 0u;
    const uint origin_x = (gid % tiles_x) * {tile}u, origin_y = (gid / tiles_x) * {tile}u;
    for (uint y = 0; y < {tile}u; ++y) {{
        for (uint x = 0; x < {tile}u; ++x) {{
            const uint px = origin_x + x, py = origin_y + y;
            if (px >= width || py >= height) continue;
            const uint index = py * width + px;
            {load}
            const bool bad = any(isnan(rgb)) || any(isinf(rgb));
            const float luminance = dot(max(rgb, float4(0.0)), params.luminance);
            const float t = (log2(luminance) - params.range.x) * params.range.z;
            const bool under = t < 0.0;
            const bool over = t >= {bins}.0;
            const float safe = (bad || under || over) ? 0.0 : t;
            uint slot = 1u + min(uint(floor(safe)), {last}u);
            slot = under ? 0u : slot;
            slot = over ? {over}u : slot;
            slot = bad ? {invalid}u : slot;
            histogram[slot] += 1u;
        }}
    }}
    for (uint k = 0; k < {slots}u; ++k) tile_counts[gid * {slots}u + k] = histogram[k];
}}
",
        last = bins - 1,
        over = config.over_slot(),
        invalid = config.invalid_slot(),
    );
    s
}

fn emit_reduce_metal(config: ExposureConfig) -> String {
    let (slots, valid_slots, bins) = (config.slots(), config.invalid_slot(), config.bins.count());
    let max_tiles = config.max_tiles_per_axis();
    let mut s = String::from(MSL_PARAMS);
    let _ = write!(
        s,
        "kernel void gpu_exposure_reduce(constant ExposureParams& params [[buffer(0)]],
    device const uint* tile_counts [[buffer(2)]],
    device uint* stats [[buffer(3)]],
    uint lid [[thread_position_in_threadgroup]]) {{
    threadgroup uint totals[{slots}];
    const uint tiles_x = params.size.z, tiles_y = params.size.w;
    const bool ok = tiles_x <= {max_tiles}u && tiles_y <= {max_tiles}u;
    if (ok && lid < {slots}u) {{
        const uint tiles = tiles_x * tiles_y;
        uint sum = 0u;
        for (uint t = 0; t < tiles; ++t) sum += tile_counts[t * {slots}u + lid];
        totals[lid] = sum;
        stats[lid] = sum;
    }}
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (!ok || lid != 0u) return;
    uint valid = 0u;
    for (uint k = 0; k < {valid_slots}u; ++k) valid += totals[k];
    const float valid_f = float(valid);
    const float low = params.exposure.x * valid_f, high = params.exposure.y * valid_f;
    const float step = params.bounds.z;
    float cumulative = 0.0, sum = 0.0, weight = 0.0;
    for (uint k = 0; k < {valid_slots}u; ++k) {{
        const float value = k == 0u ? params.range.x : (k == {over}u ? params.range.y : params.range.x + (float(k - 1u) + 0.5) * step);
        const float next = cumulative + float(totals[k]);
        const float inside = clamp(next, low, high) - clamp(cumulative, low, high);
        sum = sum + inside * value;
        weight = weight + inside;
        cumulative = next;
    }}
    const bool has = weight > 0.0;
    const float mean = has ? sum / weight : 0.0;
    const float exposure = has ? clamp(params.exposure.z / exp2(mean), params.bounds.x, params.bounds.y) : params.exposure.w;
    stats[{slots}u + 0u] = as_type<uint>(mean);
    stats[{slots}u + 1u] = as_type<uint>(has ? exp2(mean) : 0.0);
    stats[{slots}u + 2u] = as_type<uint>(exposure);
    stats[{slots}u + 3u] = as_type<uint>(weight);
    stats[{slots}u + 4u] = valid;
    stats[{slots}u + 5u] = totals[{valid_slots}];
    stats[{slots}u + 6u] = has ? 0u : {STATS_FALLBACK}u;
    stats[{slots}u + 7u] = 0u;
}}
",
        over = bins + 1,
    );
    s
}

// ---- SPIR-V lowering ----

mod op {
    pub const EXT_INST_IMPORT: u16 = 11;
    pub const EXT_INST: u16 = 12;
    pub const MEMORY_MODEL: u16 = 14;
    pub const ENTRY_POINT: u16 = 15;
    pub const EXECUTION_MODE: u16 = 16;
    pub const CAPABILITY: u16 = 17;
    pub const TYPE_VOID: u16 = 19;
    pub const TYPE_BOOL: u16 = 20;
    pub const TYPE_INT: u16 = 21;
    pub const TYPE_FLOAT: u16 = 22;
    pub const TYPE_VECTOR: u16 = 23;
    pub const TYPE_ARRAY: u16 = 28;
    pub const TYPE_RUNTIME_ARRAY: u16 = 29;
    pub const TYPE_STRUCT: u16 = 30;
    pub const TYPE_POINTER: u16 = 32;
    pub const TYPE_FUNCTION: u16 = 33;
    pub const CONSTANT: u16 = 43;
    pub const CONSTANT_COMPOSITE: u16 = 44;
    pub const CONSTANT_NULL: u16 = 46;
    pub const FUNCTION: u16 = 54;
    pub const FUNCTION_END: u16 = 56;
    pub const VARIABLE: u16 = 59;
    pub const LOAD: u16 = 61;
    pub const STORE: u16 = 62;
    pub const ACCESS_CHAIN: u16 = 65;
    pub const ARRAY_LENGTH: u16 = 68;
    pub const DECORATE: u16 = 71;
    pub const MEMBER_DECORATE: u16 = 72;
    pub const VECTOR_SHUFFLE: u16 = 79;
    pub const COMPOSITE_CONSTRUCT: u16 = 80;
    pub const COMPOSITE_EXTRACT: u16 = 81;
    pub const CONVERT_F_TO_U: u16 = 109;
    pub const CONVERT_U_TO_F: u16 = 112;
    pub const BITCAST: u16 = 124;
    pub const IADD: u16 = 128;
    pub const FADD: u16 = 129;
    pub const FSUB: u16 = 131;
    pub const IMUL: u16 = 132;
    pub const FMUL: u16 = 133;
    pub const UDIV: u16 = 134;
    pub const FDIV: u16 = 136;
    pub const UMOD: u16 = 137;
    pub const DOT: u16 = 148;
    pub const ANY: u16 = 154;
    pub const IS_NAN: u16 = 156;
    pub const IS_INF: u16 = 157;
    pub const LOGICAL_OR: u16 = 166;
    pub const LOGICAL_AND: u16 = 167;
    pub const SELECT: u16 = 169;
    pub const IEQUAL: u16 = 170;
    pub const ULESS_THAN: u16 = 176;
    pub const ULESS_THAN_EQUAL: u16 = 178;
    pub const FORD_LESS_THAN: u16 = 184;
    pub const FORD_GREATER_THAN: u16 = 186;
    pub const FORD_GREATER_THAN_EQUAL: u16 = 190;
    pub const CONTROL_BARRIER: u16 = 224;
    pub const LOOP_MERGE: u16 = 246;
    pub const SELECTION_MERGE: u16 = 247;
    pub const LABEL: u16 = 248;
    pub const BRANCH: u16 = 249;
    pub const BRANCH_CONDITIONAL: u16 = 250;
    pub const RETURN: u16 = 253;
}

const DEC_BLOCK: u32 = 2;
const DEC_BUFFER_BLOCK: u32 = 3;
const DEC_ARRAY_STRIDE: u32 = 6;
const DEC_BUILT_IN: u32 = 11;
const DEC_NON_WRITABLE: u32 = 24;
const DEC_BINDING: u32 = 33;
const DEC_DESCRIPTOR_SET: u32 = 34;
const DEC_OFFSET: u32 = 35;
const BUILT_IN_LOCAL_INVOCATION_ID: u32 = 27;
const BUILT_IN_GLOBAL_INVOCATION_ID: u32 = 28;
const STORAGE_INPUT: u32 = 1;
const STORAGE_UNIFORM: u32 = 2;
const STORAGE_WORKGROUP: u32 = 4;
const STORAGE_FUNCTION: u32 = 7;
const SCOPE_WORKGROUP: u32 = 2;
const SEMANTICS_ACQUIRE_RELEASE_WORKGROUP: u32 = 0x8 | 0x100;
const GLSL_FLOOR: u32 = 8;
const GLSL_EXP2: u32 = 29;
const GLSL_LOG2: u32 = 30;
const GLSL_UMIN: u32 = 38;
const GLSL_FMAX: u32 = 40;
const GLSL_FCLAMP: u32 = 43;
const GLSL_UNPACK_HALF_2X16: u32 = 62;

fn inst(words: &mut Vec<u32>, opcode: u16, operands: &[u32]) {
    words.push(((operands.len() as u32 + 1) << 16) | u32::from(opcode));
    words.extend_from_slice(operands);
}

fn string_words(text: &str) -> Vec<u32> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    bytes.resize(bytes.len().div_ceil(4) * 4, 0);
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect()
}

/// Shared types and helpers of one module.
struct Builder {
    bound: u32,
    ext: u32,
    annotations: Vec<u32>,
    globals: Vec<u32>,
    locals: Vec<u32>,
    body: Vec<u32>,
    uints: Vec<(u32, u32)>,
    floats: Vec<(u32, u32)>,
    void: u32,
    function_type: u32,
    boolean: u32,
    float: u32,
    uint: u32,
    vec2: u32,
    vec4: u32,
    uvec2: u32,
    uvec3: u32,
    uvec4: u32,
    bvec4: u32,
    zero4: u32,
    params: u32,
    ptr_uvec4: u32,
    ptr_vec4: u32,
    ptr_uint: u32,
    ptr_function_uint: u32,
}

impl Builder {
    fn new() -> Self {
        let mut b = Self {
            bound: 1,
            ext: 0,
            annotations: Vec::new(),
            globals: Vec::new(),
            locals: Vec::new(),
            body: Vec::new(),
            uints: Vec::new(),
            floats: Vec::new(),
            void: 0,
            function_type: 0,
            boolean: 0,
            float: 0,
            uint: 0,
            vec2: 0,
            vec4: 0,
            uvec2: 0,
            uvec3: 0,
            uvec4: 0,
            bvec4: 0,
            zero4: 0,
            params: 0,
            ptr_uvec4: 0,
            ptr_vec4: 0,
            ptr_uint: 0,
            ptr_function_uint: 0,
        };
        b.ext = b.id();
        b.void = b.global(op::TYPE_VOID, &[]);
        let void = b.void;
        b.function_type = b.global(op::TYPE_FUNCTION, &[void]);
        b.boolean = b.global(op::TYPE_BOOL, &[]);
        b.float = b.global(op::TYPE_FLOAT, &[32]);
        b.uint = b.global(op::TYPE_INT, &[32, 0]);
        let (float, uint, boolean) = (b.float, b.uint, b.boolean);
        b.vec2 = b.global(op::TYPE_VECTOR, &[float, 2]);
        b.vec4 = b.global(op::TYPE_VECTOR, &[float, 4]);
        b.uvec2 = b.global(op::TYPE_VECTOR, &[uint, 2]);
        b.uvec3 = b.global(op::TYPE_VECTOR, &[uint, 3]);
        b.uvec4 = b.global(op::TYPE_VECTOR, &[uint, 4]);
        b.bvec4 = b.global(op::TYPE_VECTOR, &[boolean, 4]);
        let f0 = b.float_const(0.0);
        let vec4 = b.vec4;
        b.zero4 = b.id();
        let zero4 = b.zero4;
        inst(
            &mut b.globals,
            op::CONSTANT_COMPOSITE,
            &[vec4, zero4, f0, f0, f0, f0],
        );

        // Params: uvec4 size, vec4 range, vec4 luminance, vec4 exposure, vec4 bounds.
        let uvec4 = b.uvec4;
        let params_struct = b.global(op::TYPE_STRUCT, &[uvec4, vec4, vec4, vec4, vec4]);
        inst(
            &mut b.annotations,
            op::DECORATE,
            &[params_struct, DEC_BLOCK],
        );
        for member in 0..5u32 {
            inst(
                &mut b.annotations,
                op::MEMBER_DECORATE,
                &[params_struct, member, DEC_OFFSET, member * 16],
            );
        }
        let params_pointer = b.global(op::TYPE_POINTER, &[STORAGE_UNIFORM, params_struct]);
        b.params = b.variable(params_pointer, STORAGE_UNIFORM, ExposureRole::Params);
        b.ptr_uvec4 = b.global(op::TYPE_POINTER, &[STORAGE_UNIFORM, uvec4]);
        b.ptr_vec4 = b.global(op::TYPE_POINTER, &[STORAGE_UNIFORM, vec4]);
        b.ptr_uint = b.global(op::TYPE_POINTER, &[STORAGE_UNIFORM, uint]);
        b
    }

    fn id(&mut self) -> u32 {
        let id = self.bound;
        self.bound += 1;
        id
    }

    /// Type or other result-first global instruction.
    fn global(&mut self, opcode: u16, operands: &[u32]) -> u32 {
        let id = self.id();
        let mut all = vec![id];
        all.extend_from_slice(operands);
        inst(&mut self.globals, opcode, &all);
        id
    }

    fn variable(&mut self, pointer: u32, storage: u32, role: ExposureRole) -> u32 {
        let variable = self.id();
        inst(
            &mut self.globals,
            op::VARIABLE,
            &[pointer, variable, storage],
        );
        inst(
            &mut self.annotations,
            op::DECORATE,
            &[variable, DEC_DESCRIPTOR_SET, 0],
        );
        inst(
            &mut self.annotations,
            op::DECORATE,
            &[variable, DEC_BINDING, u32::from(role.binding())],
        );
        variable
    }

    /// Runtime-array storage block bound to `role`.
    fn storage(&mut self, element: u32, stride: u32, written: bool, role: ExposureRole) -> u32 {
        let array = self.global(op::TYPE_RUNTIME_ARRAY, &[element]);
        let block = self.global(op::TYPE_STRUCT, &[array]);
        let pointer = self.global(op::TYPE_POINTER, &[STORAGE_UNIFORM, block]);
        inst(
            &mut self.annotations,
            op::DECORATE,
            &[array, DEC_ARRAY_STRIDE, stride],
        );
        inst(
            &mut self.annotations,
            op::DECORATE,
            &[block, DEC_BUFFER_BLOCK],
        );
        inst(
            &mut self.annotations,
            op::MEMBER_DECORATE,
            &[block, 0, DEC_OFFSET, 0],
        );
        if !written {
            inst(
                &mut self.annotations,
                op::MEMBER_DECORATE,
                &[block, 0, DEC_NON_WRITABLE],
            );
        }
        self.variable(pointer, STORAGE_UNIFORM, role)
    }

    fn builtin(&mut self, built_in: u32) -> u32 {
        let uvec3 = self.uvec3;
        let pointer = self.global(op::TYPE_POINTER, &[STORAGE_INPUT, uvec3]);
        let variable = self.id();
        inst(
            &mut self.globals,
            op::VARIABLE,
            &[pointer, variable, STORAGE_INPUT],
        );
        inst(
            &mut self.annotations,
            op::DECORATE,
            &[variable, DEC_BUILT_IN, built_in],
        );
        variable
    }

    fn uint_const(&mut self, value: u32) -> u32 {
        if let Some(&(_, id)) = self.uints.iter().find(|(v, _)| *v == value) {
            return id;
        }
        let id = self.id();
        inst(&mut self.globals, op::CONSTANT, &[self.uint, id, value]);
        self.uints.push((value, id));
        id
    }

    fn float_const(&mut self, value: f32) -> u32 {
        let bits = value.to_bits();
        if let Some(&(_, id)) = self.floats.iter().find(|(v, _)| *v == bits) {
            return id;
        }
        let id = self.id();
        inst(&mut self.globals, op::CONSTANT, &[self.float, id, bits]);
        self.floats.push((bits, id));
        id
    }

    fn value(&mut self, opcode: u16, result_type: u32, operands: &[u32]) -> u32 {
        let id = self.id();
        let mut all = vec![result_type, id];
        all.extend_from_slice(operands);
        inst(&mut self.body, opcode, &all);
        id
    }

    fn glsl(&mut self, result_type: u32, instruction: u32, operands: &[u32]) -> u32 {
        let mut all = vec![self.ext, instruction];
        all.extend_from_slice(operands);
        self.value(op::EXT_INST, result_type, &all)
    }

    fn bool_op(&mut self, opcode: u16, a: u32, c: u32) -> u32 {
        let boolean = self.boolean;
        self.value(opcode, boolean, &[a, c])
    }

    fn uint_op(&mut self, opcode: u16, a: u32, c: u32) -> u32 {
        let uint = self.uint;
        self.value(opcode, uint, &[a, c])
    }

    fn float_op(&mut self, opcode: u16, a: u32, c: u32) -> u32 {
        let float = self.float;
        self.value(opcode, float, &[a, c])
    }

    fn select(&mut self, result_type: u32, condition: u32, yes: u32, no: u32) -> u32 {
        self.value(op::SELECT, result_type, &[condition, yes, no])
    }

    /// A component of a params vector member.
    fn param(&mut self, member: u32, lane: u32) -> u32 {
        let member_id = self.uint_const(member);
        let (pointer_type, vector_type, scalar) = if member == 0 {
            (self.ptr_uvec4, self.uvec4, self.uint)
        } else {
            (self.ptr_vec4, self.vec4, self.float)
        };
        let params = self.params;
        let pointer = self.value(op::ACCESS_CHAIN, pointer_type, &[params, member_id]);
        let vector = self.value(op::LOAD, vector_type, &[pointer]);
        self.value(op::COMPOSITE_EXTRACT, scalar, &[vector, lane])
    }

    /// `OpArrayLength` of a storage block variable.
    fn length(&mut self, variable: u32) -> u32 {
        let uint = self.uint;
        self.value(op::ARRAY_LENGTH, uint, &[variable, 0])
    }

    fn label(&mut self, label: u32) {
        inst(&mut self.body, op::LABEL, &[label]);
    }
    fn branch(&mut self, label: u32) {
        inst(&mut self.body, op::BRANCH, &[label]);
    }

    /// Structured `if (condition) { then }`.
    fn if_then(&mut self, condition: u32, then: impl FnOnce(&mut Self)) {
        let (then_label, merge) = (self.id(), self.id());
        inst(&mut self.body, op::SELECTION_MERGE, &[merge, 0]);
        inst(
            &mut self.body,
            op::BRANCH_CONDITIONAL,
            &[condition, then_label, merge],
        );
        self.label(then_label);
        then(self);
        self.branch(merge);
        self.label(merge);
    }

    /// Function-storage `uint` counter.
    fn function_uint_pointer(&mut self) -> u32 {
        if self.ptr_function_uint == 0 {
            let uint = self.uint;
            self.ptr_function_uint = self.global(op::TYPE_POINTER, &[STORAGE_FUNCTION, uint]);
        }
        self.ptr_function_uint
    }

    fn local_uint(&mut self) -> u32 {
        let pointer = self.function_uint_pointer();
        let variable = self.id();
        inst(
            &mut self.locals,
            op::VARIABLE,
            &[pointer, variable, STORAGE_FUNCTION],
        );
        variable
    }

    /// Structured `for (counter = 0; counter < bound; ++counter) { body }`.
    fn counted_loop(&mut self, bound: u32, body: impl FnOnce(&mut Self, u32)) {
        let counter = self.local_uint();
        let zero = self.uint_const(0);
        let one = self.uint_const(1);
        inst(&mut self.body, op::STORE, &[counter, zero]);
        let (header, body_label, continue_label, merge) =
            (self.id(), self.id(), self.id(), self.id());
        self.branch(header);
        self.label(header);
        let uint = self.uint;
        let index = self.value(op::LOAD, uint, &[counter]);
        let running = self.bool_op(op::ULESS_THAN, index, bound);
        inst(&mut self.body, op::LOOP_MERGE, &[merge, continue_label, 0]);
        inst(
            &mut self.body,
            op::BRANCH_CONDITIONAL,
            &[running, body_label, merge],
        );
        self.label(body_label);
        body(self, index);
        self.branch(continue_label);
        self.label(continue_label);
        let current = self.value(op::LOAD, uint, &[counter]);
        let next = self.uint_op(op::IADD, current, one);
        inst(&mut self.body, op::STORE, &[counter, next]);
        self.branch(header);
        self.label(merge);
    }

    fn finish(mut self, name: &str, interface: u32, local_size: u32) -> Vec<u32> {
        let main = self.id();
        let entry = self.id();
        inst(&mut self.body, op::RETURN, &[]);
        inst(&mut self.body, op::FUNCTION_END, &[]);
        let mut words = vec![0x0723_0203, 0x0001_0000, 0, self.bound, 0];
        inst(&mut words, op::CAPABILITY, &[1]);
        let mut import = vec![self.ext];
        import.extend(string_words("GLSL.std.450"));
        inst(&mut words, op::EXT_INST_IMPORT, &import);
        inst(&mut words, op::MEMORY_MODEL, &[0, 1]);
        let mut entry_point = vec![5, main];
        entry_point.extend(string_words(name));
        entry_point.push(interface);
        inst(&mut words, op::ENTRY_POINT, &entry_point);
        inst(
            &mut words,
            op::EXECUTION_MODE,
            &[main, 17, local_size, 1, 1],
        );
        words.extend(self.annotations);
        words.extend(self.globals);
        inst(
            &mut words,
            op::FUNCTION,
            &[self.void, main, 0, self.function_type],
        );
        inst(&mut words, op::LABEL, &[entry]);
        words.extend(self.locals);
        words.extend(self.body);
        words
    }
}

fn emit_tile_spirv(config: ExposureConfig) -> Vec<u32> {
    let mut b = Builder::new();
    let (uint, float, boolean, vec4, bvec4) = (b.uint, b.float, b.boolean, b.vec4, b.bvec4);
    let slots = config.slots();
    let pixels = match config.format {
        PixelFormat::Rgba32Float => b.storage(vec4, 16, false, ExposureRole::Pixels),
        PixelFormat::Rgba16Float => {
            let uvec2 = b.uvec2;
            b.storage(uvec2, 8, false, ExposureRole::Pixels)
        }
    };
    let tile_counts = b.storage(uint, 4, true, ExposureRole::TileCounts);
    let gid = b.builtin(BUILT_IN_GLOBAL_INVOCATION_ID);
    let slots_id = b.uint_const(slots);
    let histogram_type = b.global(op::TYPE_ARRAY, &[uint, slots_id]);
    let histogram_pointer = b.global(op::TYPE_POINTER, &[STORAGE_FUNCTION, histogram_type]);
    let element_pointer = b.function_uint_pointer();
    let histogram_zero = b.id();
    inst(
        &mut b.globals,
        op::CONSTANT_NULL,
        &[histogram_type, histogram_zero],
    );
    let histogram = b.id();
    inst(
        &mut b.locals,
        op::VARIABLE,
        &[histogram_pointer, histogram, STORAGE_FUNCTION],
    );

    let uvec3 = b.uvec3;
    let gid_value = b.value(op::LOAD, uvec3, &[gid]);
    let tile = b.value(op::COMPOSITE_EXTRACT, uint, &[gid_value, 0]);
    let width = b.param(0, 0);
    let height = b.param(0, 1);
    let tiles_x = b.param(0, 2);
    let tiles_y = b.param(0, 3);
    let extent = b.uint_const(MAX_IMAGE_EXTENT);
    let max_tiles = b.uint_const(config.max_tiles_per_axis());
    let mut guard = b.bool_op(op::ULESS_THAN_EQUAL, width, extent);
    for (value, limit) in [(height, extent), (tiles_x, max_tiles), (tiles_y, max_tiles)] {
        let inside = b.bool_op(op::ULESS_THAN_EQUAL, value, limit);
        guard = b.bool_op(op::LOGICAL_AND, guard, inside);
    }
    // Safe after the bounds above: every product stays below 2^25.
    let tiles = b.uint_op(op::IMUL, tiles_x, tiles_y);
    let in_grid = b.bool_op(op::ULESS_THAN, tile, tiles);
    guard = b.bool_op(op::LOGICAL_AND, guard, in_grid);
    let pixel_count = b.uint_op(op::IMUL, width, height);
    let pixel_length = b.length(pixels);
    let pixels_fit = b.bool_op(op::ULESS_THAN_EQUAL, pixel_count, pixel_length);
    guard = b.bool_op(op::LOGICAL_AND, guard, pixels_fit);
    let count_words = b.uint_op(op::IMUL, tiles, slots_id);
    let count_length = b.length(tile_counts);
    let counts_fit = b.bool_op(op::ULESS_THAN_EQUAL, count_words, count_length);
    guard = b.bool_op(op::LOGICAL_AND, guard, counts_fit);

    b.if_then(guard, |b| {
        inst(&mut b.body, op::STORE, &[histogram, histogram_zero]);
        let tile_size = b.uint_const(config.tile.pixels());
        let column = b.uint_op(op::UMOD, tile, tiles_x);
        let row = b.uint_op(op::UDIV, tile, tiles_x);
        let origin_x = b.uint_op(op::IMUL, column, tile_size);
        let origin_y = b.uint_op(op::IMUL, row, tile_size);
        let min_log2 = b.param(1, 0);
        let scale = b.param(1, 2);
        let luminance_pointer = {
            let member = b.uint_const(2);
            let params = b.params;
            let ptr_vec4 = b.ptr_vec4;
            b.value(op::ACCESS_CHAIN, ptr_vec4, &[params, member])
        };
        let coefficients = b.value(op::LOAD, vec4, &[luminance_pointer]);
        let (u0, u1) = (b.uint_const(0), b.uint_const(1));
        let bins = config.bins.count();
        let bins_f = b.float_const(bins as f32);
        let last_bin = b.uint_const(bins - 1);
        let under_slot = b.uint_const(config.under_slot());
        let over_slot = b.uint_const(config.over_slot());
        let invalid_slot = b.uint_const(config.invalid_slot());
        let f0 = b.float_const(0.0);
        b.counted_loop(tile_size, |b, y| {
            b.counted_loop(tile_size, |b, x| {
                let px = b.uint_op(op::IADD, origin_x, x);
                let py = b.uint_op(op::IADD, origin_y, y);
                let inside_x = b.bool_op(op::ULESS_THAN, px, width);
                let inside_y = b.bool_op(op::ULESS_THAN, py, height);
                let inside = b.bool_op(op::LOGICAL_AND, inside_x, inside_y);
                b.if_then(inside, |b| {
                    let row_start = b.uint_op(op::IMUL, py, width);
                    let index = b.uint_op(op::IADD, row_start, px);
                    let rgb = match config.format {
                        PixelFormat::Rgba32Float => {
                            let ptr_vec4 = b.ptr_vec4;
                            let pointer = b.value(op::ACCESS_CHAIN, ptr_vec4, &[pixels, u0, index]);
                            let pixel = b.value(op::LOAD, vec4, &[pointer]);
                            let zero4 = b.zero4;
                            b.value(op::VECTOR_SHUFFLE, vec4, &[pixel, zero4, 0, 1, 2, 4])
                        }
                        PixelFormat::Rgba16Float => {
                            let (uvec2, vec2) = (b.uvec2, b.vec2);
                            let ptr_uvec2 = b.global(op::TYPE_POINTER, &[STORAGE_UNIFORM, uvec2]);
                            let pointer =
                                b.value(op::ACCESS_CHAIN, ptr_uvec2, &[pixels, u0, index]);
                            let packed = b.value(op::LOAD, uvec2, &[pointer]);
                            let first = b.value(op::COMPOSITE_EXTRACT, uint, &[packed, 0]);
                            let second = b.value(op::COMPOSITE_EXTRACT, uint, &[packed, 1]);
                            let rg = b.glsl(vec2, GLSL_UNPACK_HALF_2X16, &[first]);
                            let ba = b.glsl(vec2, GLSL_UNPACK_HALF_2X16, &[second]);
                            let blue = b.value(op::COMPOSITE_EXTRACT, float, &[ba, 0]);
                            let red = b.value(op::COMPOSITE_EXTRACT, float, &[rg, 0]);
                            let green = b.value(op::COMPOSITE_EXTRACT, float, &[rg, 1]);
                            b.value(op::COMPOSITE_CONSTRUCT, vec4, &[red, green, blue, f0])
                        }
                    };
                    let nan = b.value(op::IS_NAN, bvec4, &[rgb]);
                    let inf = b.value(op::IS_INF, bvec4, &[rgb]);
                    let any_nan = b.value(op::ANY, boolean, &[nan]);
                    let any_inf = b.value(op::ANY, boolean, &[inf]);
                    let bad = b.bool_op(op::LOGICAL_OR, any_nan, any_inf);
                    let zero4 = b.zero4;
                    let clamped = b.glsl(vec4, GLSL_FMAX, &[rgb, zero4]);
                    let luminance = b.value(op::DOT, float, &[clamped, coefficients]);
                    let log2 = b.glsl(float, GLSL_LOG2, &[luminance]);
                    let shifted = b.float_op(op::FSUB, log2, min_log2);
                    let t = b.float_op(op::FMUL, shifted, scale);
                    let under = b.bool_op(op::FORD_LESS_THAN, t, f0);
                    let over = b.bool_op(op::FORD_GREATER_THAN_EQUAL, t, bins_f);
                    let out_of_range = b.bool_op(op::LOGICAL_OR, under, over);
                    let unsafe_t = b.bool_op(op::LOGICAL_OR, out_of_range, bad);
                    let safe = b.select(float, unsafe_t, f0, t);
                    let floor = b.glsl(float, GLSL_FLOOR, &[safe]);
                    let bin = b.value(op::CONVERT_F_TO_U, uint, &[floor]);
                    let bin = b.glsl(uint, GLSL_UMIN, &[bin, last_bin]);
                    let mut slot = b.uint_op(op::IADD, u1, bin);
                    slot = b.select(uint, under, under_slot, slot);
                    slot = b.select(uint, over, over_slot, slot);
                    slot = b.select(uint, bad, invalid_slot, slot);
                    let element = b.value(op::ACCESS_CHAIN, element_pointer, &[histogram, slot]);
                    let count = b.value(op::LOAD, uint, &[element]);
                    let next = b.uint_op(op::IADD, count, u1);
                    inst(&mut b.body, op::STORE, &[element, next]);
                });
            });
        });
        let base = b.uint_op(op::IMUL, tile, slots_id);
        for slot in 0..slots {
            let slot_id = b.uint_const(slot);
            let element = b.value(op::ACCESS_CHAIN, element_pointer, &[histogram, slot_id]);
            let count = b.value(op::LOAD, uint, &[element]);
            let index = b.uint_op(op::IADD, base, slot_id);
            let ptr_uint = b.ptr_uint;
            let out = b.value(op::ACCESS_CHAIN, ptr_uint, &[tile_counts, u0, index]);
            inst(&mut b.body, op::STORE, &[out, count]);
        }
    });
    b.finish("gpu_exposure_tiles", gid, TILE_WORKGROUP_SIZE)
}

fn emit_reduce_spirv(config: ExposureConfig) -> Vec<u32> {
    let mut b = Builder::new();
    let (uint, float) = (b.uint, b.float);
    let slots = config.slots();
    let tile_counts = b.storage(uint, 4, false, ExposureRole::TileCounts);
    let stats = b.storage(uint, 4, true, ExposureRole::Stats);
    let lid = b.builtin(BUILT_IN_LOCAL_INVOCATION_ID);
    let slots_id = b.uint_const(slots);
    let shared_type = b.global(op::TYPE_ARRAY, &[uint, slots_id]);
    let shared_pointer = b.global(op::TYPE_POINTER, &[STORAGE_WORKGROUP, shared_type]);
    let shared_element = b.global(op::TYPE_POINTER, &[STORAGE_WORKGROUP, uint]);
    let shared = b.id();
    inst(
        &mut b.globals,
        op::VARIABLE,
        &[shared_pointer, shared, STORAGE_WORKGROUP],
    );

    let uvec3 = b.uvec3;
    let lid_value = b.value(op::LOAD, uvec3, &[lid]);
    let lane = b.value(op::COMPOSITE_EXTRACT, uint, &[lid_value, 0]);
    let tiles_x = b.param(0, 2);
    let tiles_y = b.param(0, 3);
    let max_tiles = b.uint_const(config.max_tiles_per_axis());
    let x_ok = b.bool_op(op::ULESS_THAN_EQUAL, tiles_x, max_tiles);
    let y_ok = b.bool_op(op::ULESS_THAN_EQUAL, tiles_y, max_tiles);
    let mut ok = b.bool_op(op::LOGICAL_AND, x_ok, y_ok);
    let tiles = b.uint_op(op::IMUL, tiles_x, tiles_y);
    let count_words = b.uint_op(op::IMUL, tiles, slots_id);
    let count_length = b.length(tile_counts);
    let counts_fit = b.bool_op(op::ULESS_THAN_EQUAL, count_words, count_length);
    ok = b.bool_op(op::LOGICAL_AND, ok, counts_fit);
    let stats_words = b.uint_const(slots + STATS_TAIL_WORDS);
    let stats_length = b.length(stats);
    let stats_fit = b.bool_op(op::ULESS_THAN_EQUAL, stats_words, stats_length);
    ok = b.bool_op(op::LOGICAL_AND, ok, stats_fit);
    let u0 = b.uint_const(0);
    let ptr_uint = b.ptr_uint;

    let lane_ok = b.bool_op(op::ULESS_THAN, lane, slots_id);
    let sum_here = b.bool_op(op::LOGICAL_AND, ok, lane_ok);
    b.if_then(sum_here, |b| {
        let sum = b.local_uint();
        inst(&mut b.body, op::STORE, &[sum, u0]);
        b.counted_loop(tiles, |b, tile| {
            let base = b.uint_op(op::IMUL, tile, slots_id);
            let index = b.uint_op(op::IADD, base, lane);
            let pointer = b.value(op::ACCESS_CHAIN, ptr_uint, &[tile_counts, u0, index]);
            let count = b.value(op::LOAD, uint, &[pointer]);
            let current = b.value(op::LOAD, uint, &[sum]);
            let next = b.uint_op(op::IADD, current, count);
            inst(&mut b.body, op::STORE, &[sum, next]);
        });
        let total = b.value(op::LOAD, uint, &[sum]);
        let element = b.value(op::ACCESS_CHAIN, shared_element, &[shared, lane]);
        inst(&mut b.body, op::STORE, &[element, total]);
        let out = b.value(op::ACCESS_CHAIN, ptr_uint, &[stats, u0, lane]);
        inst(&mut b.body, op::STORE, &[out, total]);
    });
    // Reached by every invocation: `ok` is uniform over the workgroup.
    let scope = b.uint_const(SCOPE_WORKGROUP);
    let semantics = b.uint_const(SEMANTICS_ACQUIRE_RELEASE_WORKGROUP);
    inst(&mut b.body, op::CONTROL_BARRIER, &[scope, scope, semantics]);

    let first = b.bool_op(op::IEQUAL, lane, u0);
    let finish_here = b.bool_op(op::LOGICAL_AND, ok, first);
    b.if_then(finish_here, |b| {
        let boolean = b.boolean;
        let totals: Vec<u32> = (0..slots)
            .map(|slot| {
                let slot_id = b.uint_const(slot);
                let element = b.value(op::ACCESS_CHAIN, shared_element, &[shared, slot_id]);
                b.value(op::LOAD, uint, &[element])
            })
            .collect();
        let valid_slots = config.invalid_slot() as usize;
        let mut valid = u0;
        for &count in &totals[..valid_slots] {
            valid = b.uint_op(op::IADD, valid, count);
        }
        let valid_f = b.value(op::CONVERT_U_TO_F, float, &[valid]);
        let low_pct = b.param(3, 0);
        let high_pct = b.param(3, 1);
        let key = b.param(3, 2);
        let fallback = b.param(3, 3);
        let min_exposure = b.param(4, 0);
        let max_exposure = b.param(4, 1);
        let step = b.param(4, 2);
        let min_log2 = b.param(1, 0);
        let max_log2 = b.param(1, 1);
        let low = b.float_op(op::FMUL, low_pct, valid_f);
        let high = b.float_op(op::FMUL, high_pct, valid_f);
        let f0 = b.float_const(0.0);
        let (mut cumulative, mut sum, mut weight) = (f0, f0, f0);
        for (slot, &count) in totals[..valid_slots].iter().enumerate() {
            let slot = slot as u32;
            let value = if slot == config.under_slot() {
                min_log2
            } else if slot == config.over_slot() {
                max_log2
            } else {
                let center = b.float_const((slot - 1) as f32 + 0.5);
                let offset = b.float_op(op::FMUL, center, step);
                b.float_op(op::FADD, min_log2, offset)
            };
            let count_f = b.value(op::CONVERT_U_TO_F, float, &[count]);
            let next = b.float_op(op::FADD, cumulative, count_f);
            let upper = b.glsl(float, GLSL_FCLAMP, &[next, low, high]);
            let lower = b.glsl(float, GLSL_FCLAMP, &[cumulative, low, high]);
            let inside = b.float_op(op::FSUB, upper, lower);
            let contribution = b.float_op(op::FMUL, inside, value);
            sum = b.float_op(op::FADD, sum, contribution);
            weight = b.float_op(op::FADD, weight, inside);
            cumulative = next;
        }
        let has = b.value(op::FORD_GREATER_THAN, boolean, &[weight, f0]);
        let quotient = b.float_op(op::FDIV, sum, weight);
        let mean = b.select(float, has, quotient, f0);
        let power = b.glsl(float, GLSL_EXP2, &[mean]);
        let mean_luminance = b.select(float, has, power, f0);
        let raw = b.float_op(op::FDIV, key, power);
        let clamped = b.glsl(float, GLSL_FCLAMP, &[raw, min_exposure, max_exposure]);
        let exposure = b.select(float, has, clamped, fallback);
        let fallback_flag = b.uint_const(STATS_FALLBACK);
        let flags = b.select(uint, has, u0, fallback_flag);
        let mut words = Vec::new();
        for value in [mean, mean_luminance, exposure, weight] {
            words.push(b.value(op::BITCAST, uint, &[value]));
        }
        words.extend([valid, totals[valid_slots], flags, u0]);
        for (offset, word) in words.into_iter().enumerate() {
            let index = b.uint_const(slots + offset as u32);
            let out = b.value(op::ACCESS_CHAIN, ptr_uint, &[stats, u0, index]);
            inst(&mut b.body, op::STORE, &[out, word]);
        }
    });
    b.finish("gpu_exposure_reduce", lid, slots)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(words: &[u32]) -> usize {
        assert_eq!(words[0], 0x0723_0203);
        let mut at = 5;
        let mut count = 0;
        while at < words.len() {
            let length = (words[at] >> 16) as usize;
            assert!(length > 0 && at + length <= words.len());
            at += length;
            count += 1;
        }
        count
    }

    fn params() -> ExposureParams {
        ExposureParams {
            width: 20,
            height: 9,
            min_log2: -8.0,
            max_log2: 8.0,
            luminance: REC709_LUMINANCE,
            low_percentile: 0.1,
            high_percentile: 0.9,
            key: 0.18,
            fallback_exposure: 1.0,
            min_exposure: 0.01,
            max_exposure: 100.0,
        }
    }

    #[test]
    fn every_configuration_lowers_to_well_formed_words() {
        for format in [PixelFormat::Rgba32Float, PixelFormat::Rgba16Float] {
            for tile in [TileSize::Eight, TileSize::Sixteen] {
                for bins in [HistogramBins::Sixteen, HistogramBins::ThirtyTwo] {
                    let shaders = ExposureShaders::new(ExposureConfig::new(format, tile, bins));
                    assert!(walk(shaders.tile_spirv()) > 0);
                    assert!(walk(shaders.reduce_spirv()) > 0);
                    assert!(shaders
                        .tile_metal()
                        .contains("kernel void gpu_exposure_tiles"));
                    assert!(shaders
                        .reduce_metal()
                        .contains("kernel void gpu_exposure_reduce"));
                }
            }
        }
    }

    #[test]
    fn half_conversion_round_trips_halves() {
        for half in [
            0u16, 0x0001, 0x03ff, 0x0400, 0x3c00, 0x7bff, 0x7c00, 0xfc00, 0xbc00,
        ] {
            assert_eq!(f32_to_f16(f16_to_f32(half)), half);
        }
        assert!(f16_to_f32(f32_to_f16(f32::NAN)).is_nan());
        assert_eq!(f32_to_f16(1.0e6), 0x7c00);
    }

    #[test]
    fn reference_slots_and_fallback() {
        let config = ExposureConfig::new(
            PixelFormat::Rgba32Float,
            TileSize::Eight,
            HistogramBins::Sixteen,
        );
        let params = params();
        let mut pixels = vec![[0.18f32, 0.18, 0.18, 1.0]; 180];
        pixels[0] = [f32::NAN, 0.0, 0.0, 1.0];
        pixels[1] = [0.0; 4];
        pixels[2] = [1.0e6, 1.0e6, 1.0e6, 1.0];
        let counts = tile_counts_reference(config, &params, &pixels).unwrap();
        assert_eq!(counts.len(), 3 * 2 * config.slots() as usize);
        let stats = reduce_reference(config, &params, &counts).unwrap();
        assert_eq!(stats.invalid_pixels, 1);
        assert_eq!(stats.valid_pixels, 179);
        assert_eq!(stats.totals[config.under_slot() as usize], 1);
        assert_eq!(stats.totals[config.over_slot() as usize], 1);
        assert_eq!(stats.flags, 0);
        assert!(stats.exposure > 0.5 && stats.exposure < 2.0);
        let empty = reduce_reference(config, &params, &vec![0; counts.len()]).unwrap();
        assert_eq!((empty.flags, empty.exposure), (STATS_FALLBACK, 1.0));
    }
}
