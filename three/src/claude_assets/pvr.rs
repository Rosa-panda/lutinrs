//! PVR (PowerVR texture container) loader.
//!
//! Reference: Three.js r188 `examples/jsm/loaders/PVRLoader.js`
//! (commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
//!
//! Ported (source-level): `PVRLoader.parse` header dispatch (v3 magic
//! `0x03525650` in word 0, v2 magic `0x21525650` in word 11), `_parseV3`
//! (pixel formats 0..3 to the four PVRTC V1 formats, `dataPtr = 52 + metaLen`,
//! `numFaces == 6` cubemap test), `_parseV2` (`flags & 0xff` 24/25 to PVRTC
//! 2bpp/4bpp, alpha from `bitmaskAlpha > 0`, `numMipmaps + 1`, `numSurfs == 6`
//! cubemap guess) and `_extract` (block sizes 8x4 / 4x4, two-block minimum per
//! axis, `max(width >> level, 1)` with JS int32 shift semantics, float block
//! counts truncated like the JS typed-array constructor, surface-major layout
//! `mipmaps[surf * numMipmaps + level]`). The result mirrors the JS
//! `CompressedTextureLoader~TexData` object returned by `_extract`.
//!
//! Not ported: `load()`/FileLoader/manager (the parent
//! `CompressedTextureLoader` path) and the construction of the
//! `CompressedTexture`/cube texture from the returned data; `loadMipmaps`
//! (ignored by the JS as well). The JS recognises no ETC1 or other formats,
//! so none are mapped here.
//!
//! Deviations from JS:
//! - An unknown container or pixel format is an error. The JS logs
//!   `console.error` and returns `undefined` (unknown container) or an object
//!   with `format: undefined` and empty/unusable mip views (unknown pixel
//!   format).
//! - Header words are read little-endian (the JS `Uint32Array` uses host
//!   order, little-endian on every shipping platform).
//! - Mip data is copied out of the input instead of being a view.
//! - A buffer shorter than the 52-byte header or a mip range outside the
//!   buffer is `Truncated` (the JS throws `RangeError`).
//! - With zero surfaces the JS still runs its mip loop `numMipmaps` times
//!   without reading anything; the Rust skips the loop (same output).
use std::fmt;

/// Three.js r188 PVRTC V1 texture formats used by the loader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PvrFormat {
    /// `RGB_PVRTC_4BPPV1_Format`
    RgbPvrtc4bppV1,
    /// `RGB_PVRTC_2BPPV1_Format`
    RgbPvrtc2bppV1,
    /// `RGBA_PVRTC_4BPPV1_Format`
    RgbaPvrtc4bppV1,
    /// `RGBA_PVRTC_2BPPV1_Format`
    RgbaPvrtc2bppV1,
}
impl PvrFormat {
    /// The numeric Three.js constant of the format.
    pub fn three_constant(self) -> u32 {
        match self {
            Self::RgbPvrtc4bppV1 => 35840,
            Self::RgbPvrtc2bppV1 => 35841,
            Self::RgbaPvrtc4bppV1 => 35842,
            Self::RgbaPvrtc2bppV1 => 35843,
        }
    }
}

/// One entry of the JS `pvr.mipmaps` array: `{ data, width, height }`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PvrMip {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Mirrors the object returned by the JS `_extract`:
/// `{ mipmaps, width, height, format, mipmapCount, isCubemap }`.
/// `mipmaps` holds `mipmap_count * surfaces` entries ordered
/// `mipmaps[surface * mipmap_count + level]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PvrTextureData {
    pub mipmaps: Vec<PvrMip>,
    pub width: u32,
    pub height: u32,
    pub format: PvrFormat,
    pub mipmap_count: u64,
    pub is_cubemap: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PvrError {
    Truncated,
    Malformed(&'static str),
    Unsupported(&'static str),
    Limit,
}
impl fmt::Display for PvrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "PVR data is truncated"),
            Self::Malformed(m) => write!(f, "malformed PVR data: {m}"),
            Self::Unsupported(m) => write!(f, "unsupported PVR data: {m}"),
            Self::Limit => write!(f, "PVR data exceeds a size limit"),
        }
    }
}
impl std::error::Error for PvrError {}

const HEADER_BYTES: usize = 52;
const MAX_BYTES: usize = 512 * 1024 * 1024;

struct PvrDatas {
    data_ptr: u64,
    bpp: u32,
    format: PvrFormat,
    width: u32,
    height: u32,
    num_surfaces: u32,
    num_mipmaps: u64,
    is_cubemap: bool,
}

/// `PVRLoader`: bytes-only parser (no URL/FileLoader/manager).
#[derive(Clone, Copy, Debug, Default)]
pub struct PVRLoader;
impl PVRLoader {
    pub fn new() -> Self {
        Self
    }

    /// JS `parse(buffer, loadMipmaps)`; `loadMipmaps` is not used by the JS
    /// either and is therefore omitted.
    pub fn parse(&self, buffer: &[u8]) -> Result<PvrTextureData, PvrError> {
        if buffer.len() > MAX_BYTES {
            return Err(PvrError::Limit);
        }
        if buffer.len() < HEADER_BYTES {
            return Err(PvrError::Truncated);
        }
        let mut header = [0u32; 13];
        for (i, word) in header.iter_mut().enumerate() {
            let o = i * 4;
            *word = u32::from_le_bytes([buffer[o], buffer[o + 1], buffer[o + 2], buffer[o + 3]]);
        }
        let datas = if header[0] == 0x0352_5650 {
            parse_v3(&header)?
        } else if header[11] == 0x2152_5650 {
            parse_v2(&header)?
        } else {
            return Err(PvrError::Unsupported("unknown PVR format"));
        };
        extract(buffer, &datas)
    }
}

fn parse_v3(header: &[u32; 13]) -> Result<PvrDatas, PvrError> {
    let meta_len = header[12];
    let pixel_format = header[2];
    let height = header[6];
    let width = header[7];
    let num_faces = header[10];
    let num_mipmaps = header[11];
    let (bpp, format) = match pixel_format {
        0 => (2, PvrFormat::RgbPvrtc2bppV1),
        1 => (2, PvrFormat::RgbaPvrtc2bppV1),
        2 => (4, PvrFormat::RgbPvrtc4bppV1),
        3 => (4, PvrFormat::RgbaPvrtc4bppV1),
        _ => return Err(PvrError::Unsupported("unsupported PVR v3 pixel format")),
    };
    Ok(PvrDatas {
        data_ptr: 52 + u64::from(meta_len),
        bpp,
        format,
        width,
        height,
        num_surfaces: num_faces,
        num_mipmaps: u64::from(num_mipmaps),
        is_cubemap: num_faces == 6,
    })
}

fn parse_v2(header: &[u32; 13]) -> Result<PvrDatas, PvrError> {
    let header_length = header[0];
    let height = header[1];
    let width = header[2];
    let num_mipmaps = header[3];
    let flags = header[4];
    let bitmask_alpha = header[10];
    let num_surfs = header[12];
    const TYPE_MASK: u32 = 0xff;
    const PVRTC_2: u32 = 24;
    const PVRTC_4: u32 = 25;
    let format_flags = flags & TYPE_MASK;
    let has_alpha = bitmask_alpha > 0;
    let (bpp, format) = if format_flags == PVRTC_4 {
        (
            4,
            if has_alpha {
                PvrFormat::RgbaPvrtc4bppV1
            } else {
                PvrFormat::RgbPvrtc4bppV1
            },
        )
    } else if format_flags == PVRTC_2 {
        (
            2,
            if has_alpha {
                PvrFormat::RgbaPvrtc2bppV1
            } else {
                PvrFormat::RgbPvrtc2bppV1
            },
        )
    } else {
        return Err(PvrError::Unsupported("unknown PVR v2 format"));
    };
    Ok(PvrDatas {
        data_ptr: u64::from(header_length),
        bpp,
        format,
        width,
        height,
        num_surfaces: num_surfs,
        num_mipmaps: u64::from(num_mipmaps) + 1,
        // guess cubemap type seems tricky in v2: 6 surfaces
        is_cubemap: num_surfs == 6,
    })
}

/// JS `x >> level` on a uint32 value, then `Math.max(.., 1)`.
fn js_mip_extent(extent: u32, level: u64) -> u32 {
    let shifted = (extent as i32) >> ((level & 31) as u32);
    shifted.max(1) as u32
}

fn extract(buffer: &[u8], datas: &PvrDatas) -> Result<PvrTextureData, PvrError> {
    let (block_width, block_height) = if datas.bpp == 2 {
        (8.0f64, 4.0f64)
    } else {
        (4.0, 4.0)
    };
    let block_size = (block_width * block_height) * f64::from(datas.bpp) / 8.0;
    let num_surfs = u64::from(datas.num_surfaces);
    let count = datas
        .num_mipmaps
        .checked_mul(num_surfs)
        .ok_or(PvrError::Limit)?;
    // Every mip is at least 2x2 blocks of `block_size` bytes, all read
    // sequentially, so the entry count is bounded by the remaining bytes.
    let min_size = (4.0 * block_size) as u64;
    let remaining = (buffer.len() as u64).saturating_sub(datas.data_ptr);
    if count.checked_mul(min_size).is_none_or(|n| n > remaining) {
        return Err(PvrError::Truncated);
    }
    let count = usize::try_from(count).map_err(|_| PvrError::Limit)?;
    let mut mipmaps = vec![PvrMip::default(); count];
    let mut data_offset = datas.data_ptr as f64;
    if num_surfs > 0 {
        for mip_level in 0..datas.num_mipmaps {
            let s_width = js_mip_extent(datas.width, mip_level);
            let s_height = js_mip_extent(datas.height, mip_level);
            let mut width_blocks = f64::from(s_width) / block_width;
            let mut height_blocks = f64::from(s_height) / block_height;
            // Clamp to minimum number of blocks
            if width_blocks < 2.0 {
                width_blocks = 2.0;
            }
            if height_blocks < 2.0 {
                height_blocks = 2.0;
            }
            let data_size = width_blocks * height_blocks * block_size;
            for surf_index in 0..num_surfs {
                // new Uint8Array(buffer, dataOffset, dataSize): ToIndex truncation.
                let start = data_offset.trunc();
                let len = data_size.trunc();
                let end = start + len;
                if !end.is_finite() || end > buffer.len() as f64 {
                    return Err(PvrError::Truncated);
                }
                let (start, end) = (start as usize, end as usize);
                let slot = usize::try_from(surf_index * datas.num_mipmaps + mip_level)
                    .map_err(|_| PvrError::Limit)?;
                let entry = mipmaps
                    .get_mut(slot)
                    .ok_or(PvrError::Malformed("mip index"))?;
                *entry = PvrMip {
                    data: buffer[start..end].to_vec(),
                    width: s_width,
                    height: s_height,
                };
                data_offset += data_size;
            }
        }
    }
    Ok(PvrTextureData {
        mipmaps,
        width: datas.width,
        height: datas.height,
        format: datas.format,
        mipmap_count: datas.num_mipmaps,
        is_cubemap: datas.is_cubemap,
    })
}
