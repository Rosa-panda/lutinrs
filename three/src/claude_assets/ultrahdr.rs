//! Ultra HDR (JPEG + gain map) image loader.
//!
//! Reference: Three.js r188 `examples/jsm/loaders/UltraHDRLoader.js`
//! (commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
//!
//! Ported (source-level):
//! - The module-level `SRGB_TO_LINEAR` 1024-entry lookup table and
//!   `_srgbToLinear` (same constants, same `value | 0` truncating index).
//! - `setDataType` (`HalfFloatType` default, `FloatType`) as
//!   [`UltraHDRLoader::set_data_type`].
//! - `parse`: the JPEG segment-aware scanner (SOI pushes a 2-byte section;
//!   APP0/APP1/APP2 push `[marker .. marker + 2 + length)` with
//!   `sectionOffset = offset + 2`; other length-carrying markers
//!   `0xC0..=0xFE` except EOI/RST are skipped by their length; EOI/RST and
//!   any other byte after `0xFF` advance by 2; non-`0xFF` bytes advance by
//!   1). The scan runs over the whole file, including entropy-coded data and
//!   the embedded gain-map JPEG, exactly like the JS.
//! - Section dispatch: APP0 ignored; APP1 decoded as UTF-8 text and handed to
//!   `_parseXMPMetadata`; APP2 checked for the ISO 21496-1 namespace, then for
//!   the `MPF\0` header, with the MPF endianness probe at `sectionData + 6`,
//!   primary size/offset at `+60/+64`, gain-map size/offset at `+76/+80`, and
//!   gain-map offset `+ sectionOffset + 6`. Later MPF sections overwrite
//!   earlier ones, as in the JS.
//! - Validation: `!metadata.version` -> "Not a valid UltraHDR image"; missing
//!   primary or gain-map image -> "Could not parse UltraHDR images".
//! - `_parseXMPMetadata`: substring from first `<` to last `>`; a document
//!   containing a `Container:Directory` element is ignored; otherwise the
//!   first `rdf:Description` supplies `hdrgm:Version`,
//!   `hdrgm:BaseRenditionIsHDR === 'True'`, `GainMapMin` (`|| 0`),
//!   `GainMapMax` (`|| 1`), `Gamma` (`|| 1`), `OffsetSDR` / `OffsetHDR`
//!   (`attr / (1/64)`, i.e. JS `Number()` coercion times 64, with a missing
//!   attribute giving 0), `HDRCapacityMin` (`|| 0`), `HDRCapacityMax`
//!   (`|| 1`). JS `parseFloat` (longest numeric prefix) and `Number()`
//!   string coercion are reproduced. Like the JS, only attribute forms are
//!   read: per-channel values written as `rdf:Seq` child elements are not
//!   consulted and the scalar defaults apply (that is what the JS does, since
//!   `getAttribute` returns `null` for them).
//! - `_parseISOMetadata`: flags byte (`0x4` backward direction, `0x8` common
//!   denominator), both the common-denominator and the per-fraction layouts
//!   for the first channel, `log2` headrooms, offsets scaled by 255, version
//!   forced to `'1.0'`. Reads past the end are `Truncated` (JS `RangeError`).
//! - `_applyGainmapToSDR`: aspect-ratio equality test, gain map scaled to the
//!   SDR resolution, `maxDisplayBoost = 1.8 ** (hdrCapacityMax * 0.5)`,
//!   clamped weight factor (JS `Math.min/Math.max` NaN propagation kept),
//!   per-channel recovery `(sdr + offsetSDR) * 2^(logBoost * weight) -
//!   offsetHDR` with the `logBoost * weight === 0` shortcut and the
//!   `gamma === 1` shortcut, `_srgbToLinear`, clamp to `[0, 65504]`, alpha
//!   prefilled with 1.0 (`15360` as half float). Arithmetic is done in `f64`
//!   like the JS and narrowed only when stored.
//! - The returned [`UltraHdrTextureData`] mirrors the JS `texData` object
//!   passed to `onLoad` (`width`, `height`, `data`, `format: RGBAFormat`,
//!   `type`), plus the `DataTexture` parameters that `load()` sets on the
//!   texture it creates (UV mapping, clamp-to-edge wrapping, linear /
//!   linear-mipmap-linear filters, anisotropy 1, `LinearSRGBColorSpace`,
//!   `generateMipmaps = true`, `flipY = true`) and the parsed gain-map
//!   metadata (the JS keeps it local).
//!
//! Not ported:
//! - `load()`, `FileLoader`, manager, request headers and the `DataTexture`
//!   construction / `needsUpdate` (only the parameters are recorded).
//! - Browser image decoding: `createImageBitmap(new Blob([data], {type:
//!   'image/jpeg'}))` is replaced by the crate's bounded
//!   [`crate::decode_jpeg_texture`] (baseline sequential and complete
//!   progressive Huffman JPEG, 8-bit grayscale or YCbCr, opaque RGBA8 output,
//!   at most 4,194,304 pixels). JPEG variants it rejects (arithmetic coding,
//!   lossless, CMYK, ...) are reported as [`UltraHdrError::Unsupported`] /
//!   [`UltraHdrError::Limit`] / [`UltraHdrError::Jpeg`].
//! - Canvas 2D: `drawImage` scaling of the gain map and `getImageData` are
//!   replaced by a bilinear, pixel-centre, clamp-to-edge resample rounded to
//!   8-bit (the browser's interpolation is implementation-defined; when both
//!   images have the same size the samples are copied unchanged).
//! - Promise/async callbacks (`onSuccess`/`onError`): errors are returned.
//!
//! Known deviations from JS:
//! - No ICC / colour-space conversion is applied while decoding (browsers may
//!   colour-manage `createImageBitmap` output); EXIF orientation is ignored.
//! - Half floats use the crate's `DataUtils::to_half_float` (round to nearest,
//!   ties to even); three.js `DataUtils.toHalfFloat` truncates the mantissa,
//!   so individual half values can differ by one ULP.
//! - An APP1 section whose text is not well-formed XML (e.g. an EXIF block)
//!   or has no `rdf:Description` is skipped. In the JS the `DOMParser` error
//!   document has no `rdf:Description`, so `gainmapNode` is `undefined` and
//!   `getAttribute` throws a `TypeError`, aborting the parse.
//! - JS-faithful quirk (not a deviation, recorded for review): the ISO 21496-1
//!   namespace is compared against `section[2..]`, which is the APP2 length
//!   field rather than the payload (`section[4..]`), so with real files the
//!   ISO branch never matches in r188 and is equally unreachable here; ISO
//!   metadata in practice is then tested for `MPF\0` and ignored.
//! - Reads outside the input where the JS throws `RangeError` (DataView /
//!   typed-array constructors) are [`UltraHdrError::Truncated`]. Where the JS
//!   reads `undefined` bytes in the scanner (length bytes past the end, which
//!   coerce to 0 under `<<`/`|`), the Rust uses 0 as well.
//! - Image slices are copied out of the input only when decoded; no views.
use std::fmt;

use crate::claude_assets::xml::{self, XmlElement};
use crate::{
    decode_jpeg_texture, ColorSpace, DataUtils, PixelFormat, TexelData, TextureError,
    TextureFilter, TextureMapping, Wrapping,
};

/// Errors produced by [`UltraHDRLoader::parse`].
#[derive(Clone, Debug, PartialEq)]
pub enum UltraHdrError {
    /// A read past the end of the input (JS `RangeError`).
    Truncated,
    /// Structurally invalid data; the message mirrors the JS error text.
    Malformed(&'static str),
    /// A feature the JS or the Rust decoder does not handle.
    Unsupported(&'static str),
    /// A size or count bound was exceeded.
    Limit,
    /// `THREE.UltraHDRLoader: Not a valid UltraHDR image` (no version found).
    NotUltraHdr,
    /// The embedded JPEG could not be decoded by `decode_jpeg_texture`.
    Jpeg(TextureError),
}
impl fmt::Display for UltraHdrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "UltraHDR: truncated data"),
            Self::Malformed(m) => write!(f, "UltraHDR: malformed data: {m}"),
            Self::Unsupported(m) => write!(f, "UltraHDR: unsupported: {m}"),
            Self::Limit => write!(f, "UltraHDR: size limit exceeded"),
            Self::NotUltraHdr => write!(f, "THREE.UltraHDRLoader: Not a valid UltraHDR image"),
            Self::Jpeg(e) => write!(f, "UltraHDR: JPEG decode failed: {e}"),
        }
    }
}
impl std::error::Error for UltraHdrError {}

fn map_jpeg_error(e: TextureError) -> UltraHdrError {
    match e {
        TextureError::UnsupportedFeature(m) => UltraHdrError::Unsupported(m),
        TextureError::TooLarge => UltraHdrError::Limit,
        other => UltraHdrError::Jpeg(other),
    }
}

/// Output texture type, mirroring three.js `HalfFloatType` / `FloatType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UltraHdrDataType {
    /// `HalfFloatType` (JS default): data is `Uint16Array` of binary16 bits.
    #[default]
    HalfFloat,
    /// `FloatType`: data is `Float32Array`.
    Float,
}

/// The texture payload: `Uint16Array` (half float bits) or `Float32Array`.
#[derive(Clone, Debug, PartialEq)]
pub enum UltraHdrData {
    HalfFloat(Vec<u16>),
    Float(Vec<f32>),
}

/// Mirrors the JS `metadata` object built in `parse` (all fields start as
/// `null`, i.e. `None`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UltraHdrMetadata {
    pub version: Option<String>,
    pub base_rendition_is_hdr: Option<bool>,
    pub gain_map_min: Option<f64>,
    pub gain_map_max: Option<f64>,
    pub gamma: Option<f64>,
    pub offset_sdr: Option<f64>,
    pub offset_hdr: Option<f64>,
    pub hdr_capacity_min: Option<f64>,
    pub hdr_capacity_max: Option<f64>,
}

/// Mirrors the r188 `texData` object handed to `onLoad`
/// (`{ width, height, data, format: RGBAFormat, type }`) plus the
/// `DataTexture` parameters `load()` applies to the texture it returns.
#[derive(Clone, Debug, PartialEq)]
pub struct UltraHdrTextureData {
    pub width: u32,
    pub height: u32,
    /// RGBA, row-major, top row first (canvas `getImageData` order).
    pub data: UltraHdrData,
    /// `RGBAFormat`.
    pub format: PixelFormat,
    /// `type` (`HalfFloatType` or `FloatType`).
    pub data_type: UltraHdrDataType,
    /// `UVMapping` (from `load()`).
    pub mapping: TextureMapping,
    /// `ClampToEdgeWrapping` (from `load()`).
    pub wrap_s: Wrapping,
    /// `ClampToEdgeWrapping` (from `load()`).
    pub wrap_t: Wrapping,
    /// `LinearFilter` (from `load()`).
    pub mag_filter: TextureFilter,
    /// `LinearMipMapLinearFilter` (from `load()`).
    pub min_filter: TextureFilter,
    /// `1` (from `load()`).
    pub anisotropy: u32,
    /// `LinearSRGBColorSpace` (from `load()`).
    pub color_space: ColorSpace,
    /// `texture.generateMipmaps = true` (from `load()`).
    pub generate_mipmaps: bool,
    /// `texture.flipY = true` (from `load()`).
    pub flip_y: bool,
    /// Gain-map metadata used for the recovery (local in the JS).
    pub metadata: UltraHdrMetadata,
}

/// Port of r188 `UltraHDRLoader` (parse path only; see module docs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UltraHDRLoader {
    /// `this.type`, default `HalfFloatType`.
    pub data_type: UltraHdrDataType,
}

const ISO_NAMESPACE: &[u8] = b"urn:iso:std:iso:ts:21496:-1\0";

struct Section {
    section_type: u8,
    start: usize,
    end: usize,
    section_offset: usize,
}

fn be_u32(data: &[u8], at: usize) -> Result<u32, UltraHdrError> {
    let b = data
        .get(at..at.checked_add(4).ok_or(UltraHdrError::Truncated)?)
        .ok_or(UltraHdrError::Truncated)?;
    Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}
fn u32_endian(data: &[u8], at: usize, little: bool) -> Result<u32, UltraHdrError> {
    let v = be_u32(data, at)?;
    Ok(if little { v.swap_bytes() } else { v })
}
fn be_i32(data: &[u8], at: usize) -> Result<i32, UltraHdrError> {
    Ok(be_u32(data, at)? as i32)
}

/// JS `Math.max(a, b)` (NaN propagates).
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
/// JS `Math.min(a, b)` (NaN propagates).
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// Length of the longest `StrDecimalLiteral` prefix (without sign handling
/// of `Infinity`); returns 0 when there is none.
fn decimal_prefix_len(s: &[u8]) -> usize {
    let mut i = 0;
    let mut digits = 0;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < s.len() && s[i] == b'.' {
        let mut j = i + 1;
        let mut frac = 0;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
            frac += 1;
        }
        if digits + frac > 0 {
            i = j;
            digits += frac;
        }
    }
    if digits == 0 {
        return 0;
    }
    if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
        let mut j = i + 1;
        if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            i = j;
        }
    }
    i
}

/// Parse an optionally signed decimal literal or `Infinity` at the start of
/// `s`; returns the value and the consumed length.
fn signed_decimal_prefix(s: &str) -> Option<(f64, usize)> {
    let b = s.as_bytes();
    let (neg, start) = match b.first() {
        Some(b'+') => (false, 1),
        Some(b'-') => (true, 1),
        _ => (false, 0),
    };
    let rest = &s[start..];
    if rest.starts_with("Infinity") {
        let v = if neg {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
        return Some((v, start + 8));
    }
    let n = decimal_prefix_len(rest.as_bytes());
    if n == 0 {
        return None;
    }
    let lit = &rest[..n];
    // Rust's parser accepts ".5", "5." and exponents like JS.
    let v: f64 = lit.parse().ok()?;
    Some((if neg { -v } else { v }, start + n))
}

/// JS global `parseFloat(string)`.
fn js_parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(is_js_space);
    signed_decimal_prefix(t).map_or(f64::NAN, |(v, _)| v)
}

/// JS `Number(string)` (`ToNumber` on a string).
fn js_to_number(s: &str) -> f64 {
    let t = s.trim_matches(is_js_space);
    if t.is_empty() {
        return 0.0;
    }
    let lower = t.get(..2).map(|p| p.to_ascii_lowercase());
    let radix = match lower.as_deref() {
        Some("0x") => Some(16),
        Some("0o") => Some(8),
        Some("0b") => Some(2),
        _ => None,
    };
    if let Some(radix) = radix {
        let digits = &t[2..];
        if digits.is_empty() {
            return f64::NAN;
        }
        let mut v = 0f64;
        for c in digits.chars() {
            match c.to_digit(radix) {
                Some(d) => v = v * f64::from(radix) + f64::from(d),
                None => return f64::NAN,
            }
        }
        return v;
    }
    match signed_decimal_prefix(t) {
        Some((v, n)) if n == t.len() => v,
        _ => f64::NAN,
    }
}

/// `element.getElementsByTagName(name)[0]` on the document (root included).
fn first_element_named<'a>(root: &'a XmlElement, name: &str) -> Option<&'a XmlElement> {
    if root.name == name {
        return Some(root);
    }
    let mut out = Vec::new();
    root.descendants_named(name, &mut out);
    out.into_iter().find(|e| e.name == name)
}

fn build_srgb_table() -> Vec<f64> {
    (0..1024)
        .map(|i| (f64::from(i) * 0.003717127 + 0.0521327014).powf(2.4))
        .collect()
}

/// `_srgbToLinear`.
fn srgb_to_linear(value: f64, table: &[f64]) -> f64 {
    // 0.04045 * 255 = 10.31475
    if value < 10.31475 {
        // (1/255) * 0.0773993808
        return value * 0.000303527;
    }
    if value < 1024.0 {
        // `value | 0` for 10.31475 <= value < 1024.
        return table.get(value as usize).copied().unwrap_or(f64::NAN);
    }
    // (1/255) * 0.9478672986 = 0.003717127
    (value * 0.003717127 + 0.0521327014).powf(2.4)
}

/// Decode an embedded JPEG to RGBA8 (replaces `createImageBitmap`).
fn decode_rgba8(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), UltraHdrError> {
    let image = decode_jpeg_texture(bytes).map_err(map_jpeg_error)?;
    if image.format != PixelFormat::Rgba || image.depth != 1 {
        return Err(UltraHdrError::Unsupported("decoded JPEG is not 2D RGBA"));
    }
    match image.data {
        TexelData::U8(v) => {
            let expected = (image.width as usize)
                .checked_mul(image.height as usize)
                .and_then(|n| n.checked_mul(4))
                .ok_or(UltraHdrError::Limit)?;
            if v.len() != expected {
                return Err(UltraHdrError::Malformed("decoded JPEG size mismatch"));
            }
            Ok((image.width, image.height, v))
        }
        _ => Err(UltraHdrError::Unsupported("decoded JPEG is not 8-bit")),
    }
}

/// Stand-in for `ctx.drawImage(gainmap, 0, 0, gw, gh, 0, 0, w, h)` followed
/// by `getImageData`: bilinear, pixel-centre, clamp-to-edge, 8-bit rounding.
fn resample_rgba8(
    src: &[u8],
    sw: u32,
    sh: u32,
    dw: u32,
    dh: u32,
) -> Result<Vec<u8>, UltraHdrError> {
    if sw == dw && sh == dh {
        return Ok(src.to_vec());
    }
    let len = (dw as usize)
        .checked_mul(dh as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or(UltraHdrError::Limit)?;
    let mut out = Vec::with_capacity(len);
    let (sw_us, sh_us) = (sw as usize, sh as usize);
    if sw_us == 0 || sh_us == 0 {
        return Err(UltraHdrError::Malformed("empty gain map"));
    }
    let sx = f64::from(sw) / f64::from(dw);
    let sy = f64::from(sh) / f64::from(dh);
    let max_x = (sw - 1) as f64;
    let max_y = (sh - 1) as f64;
    let px = |x: usize, y: usize, c: usize| -> f64 {
        src.get((y * sw_us + x) * 4 + c)
            .map_or(0.0, |&v| f64::from(v))
    };
    for y in 0..dh {
        let fy = ((f64::from(y) + 0.5) * sy - 0.5).clamp(0.0, max_y);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(sh_us - 1);
        let ty = fy - y0 as f64;
        for x in 0..dw {
            let fx = ((f64::from(x) + 0.5) * sx - 0.5).clamp(0.0, max_x);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(sw_us - 1);
            let tx = fx - x0 as f64;
            for c in 0..4 {
                let a = px(x0, y0, c);
                let b = px(x1, y0, c);
                let cc = px(x0, y1, c);
                let d = px(x1, y1, c);
                let v = (a + (b - a) * tx) * (1.0 - ty) + (cc + (d - cc) * tx) * ty;
                out.push(v.round().clamp(0.0, 255.0) as u8);
            }
        }
    }
    Ok(out)
}

impl UltraHDRLoader {
    /// `new UltraHDRLoader()`: `type = HalfFloatType`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `setDataType(value)`.
    pub fn set_data_type(&mut self, value: UltraHdrDataType) -> &mut Self {
        self.data_type = value;
        self
    }

    /// `parse(buffer, onLoad)`: returns the `texData` object instead of
    /// calling `onLoad`.
    pub fn parse(&self, bytes: &[u8]) -> Result<UltraHdrTextureData, UltraHdrError> {
        let mut metadata = UltraHdrMetadata::default();
        let mut sections: Vec<Section> = Vec::new();

        // JPEG segment-aware scanner using length headers.
        let byte = |i: usize| -> usize { bytes.get(i).map_or(0, |&b| b as usize) };
        let mut offset = 0usize;
        while offset + 1 < bytes.len() {
            // Find marker prefix.
            if bytes[offset] != 0xff {
                offset += 1;
                continue;
            }
            let marker_type = bytes[offset + 1];

            // SOI - no length field.
            if marker_type == 0xd8 {
                sections.push(Section {
                    section_type: marker_type,
                    start: offset,
                    end: offset + 2,
                    section_offset: offset + 2,
                });
                offset += 2;
                continue;
            }

            // APP0-APP2 segments have length headers.
            if marker_type == 0xe0 || marker_type == 0xe1 || marker_type == 0xe2 {
                let segment_length = (byte(offset + 2) << 8) | byte(offset + 3);
                let segment_end = offset + 2 + segment_length;
                sections.push(Section {
                    section_type: marker_type,
                    start: offset,
                    end: segment_end.min(bytes.len()),
                    section_offset: offset + 2,
                });
                offset = segment_end;
                continue;
            }

            // Skip other markers with length fields (except RST and EOI).
            if (0xc0..=0xfe).contains(&marker_type)
                && marker_type != 0xd9
                && !(0xd0..=0xd7).contains(&marker_type)
            {
                let segment_length = (byte(offset + 2) << 8) | byte(offset + 3);
                offset += 2 + segment_length;
                continue;
            }

            // EOI or RST markers (and anything else) - no length field.
            offset += 2;
        }

        let mut primary_image: Option<(usize, usize)> = None;
        let mut gainmap_image: Option<(usize, usize)> = None;

        for s in &sections {
            let section = &bytes[s.start..s.end];
            match s.section_type {
                0xe0 => { /* JPEG Header - no useful information */ }
                0xe1 => {
                    // APP1: XMP metadata.
                    let text = String::from_utf8_lossy(section);
                    parse_xmp_metadata(&text, &mut metadata);
                }
                0xe2 => {
                    // APP2: MPF / ICC profile / ISO 21496-1 metadata.
                    let section_data = section.get(2..).ok_or(UltraHdrError::Truncated)?;

                    // r188 compares the namespace at section[2..] (see module docs).
                    if section.len() >= ISO_NAMESPACE.len() + 2
                        && section.get(2..2 + ISO_NAMESPACE.len()) == Some(ISO_NAMESPACE)
                    {
                        let iso_data = &section[2 + ISO_NAMESPACE.len()..];
                        parse_iso_metadata(iso_data, &mut metadata)?;
                        continue;
                    }

                    // Check for MPF.
                    let section_header = be_u32(section_data, 2)?;
                    if section_header == 0x4d50_4600 {
                        let mpf_little_endian = be_u32(section_data, 6)? == 0x4949_2a00;
                        let mpf_bytes_offset = 60;

                        let primary_size =
                            u32_endian(section_data, mpf_bytes_offset, mpf_little_endian)? as usize;
                        let primary_offset =
                            u32_endian(section_data, mpf_bytes_offset + 4, mpf_little_endian)?
                                as usize;
                        let gainmap_size =
                            u32_endian(section_data, mpf_bytes_offset + 16, mpf_little_endian)?
                                as usize;
                        let gainmap_offset =
                            (u32_endian(section_data, mpf_bytes_offset + 20, mpf_little_endian)?
                                as usize)
                                .checked_add(s.section_offset)
                                .and_then(|v| v.checked_add(6))
                                .ok_or(UltraHdrError::Truncated)?;

                        // `new Uint8Array(buffer, offset, size)` throws RangeError out of range.
                        let check =
                            |off: usize, size: usize| -> Result<(usize, usize), UltraHdrError> {
                                let end = off.checked_add(size).ok_or(UltraHdrError::Truncated)?;
                                if end > bytes.len() {
                                    return Err(UltraHdrError::Truncated);
                                }
                                Ok((off, end))
                            };
                        primary_image = Some(check(primary_offset, primary_size)?);
                        gainmap_image = Some(check(gainmap_offset, gainmap_size)?);
                    }
                }
                _ => {}
            }
        }

        // Minimal sufficient validation.
        if metadata.version.as_deref().is_none_or(str::is_empty) {
            return Err(UltraHdrError::NotUltraHdr);
        }

        match (primary_image, gainmap_image) {
            (Some((ps, pe)), Some((gs, ge))) => {
                self.apply_gainmap_to_sdr(metadata, &bytes[ps..pe], &bytes[gs..ge])
            }
            _ => Err(UltraHdrError::Malformed(
                "THREE.UltraHDRLoader: Could not parse UltraHDR images",
            )),
        }
    }

    /// `_applyGainmapToSDR`.
    fn apply_gainmap_to_sdr(
        &self,
        metadata: UltraHdrMetadata,
        sdr_buffer: &[u8],
        gainmap_buffer: &[u8],
    ) -> Result<UltraHdrTextureData, UltraHdrError> {
        let (sdr_width, sdr_height, sdr_data) = decode_rgba8(sdr_buffer)?;
        let (gm_width, gm_height, gm_raw) = decode_rgba8(gainmap_buffer)?;

        let sdr_aspect = f64::from(sdr_width) / f64::from(sdr_height);
        let gm_aspect = f64::from(gm_width) / f64::from(gm_height);
        if sdr_aspect != gm_aspect {
            return Err(UltraHdrError::Malformed(
                "THREE.UltraHDRLoader Error: Aspect ratio mismatch between SDR and Gainmap images",
            ));
        }

        let gainmap_data = resample_rgba8(&gm_raw, gm_width, gm_height, sdr_width, sdr_height)?;

        // JS `null` coerces to 0 in arithmetic.
        let num = |v: Option<f64>| v.unwrap_or(0.0);
        let hdr_capacity_min = num(metadata.hdr_capacity_min);
        let hdr_capacity_max = num(metadata.hdr_capacity_max);

        // 1.8 instead of 2 rectifies the SRGB_TO_LINEAR approximation (JS comment).
        let max_display_boost = 1.8f64.powf(hdr_capacity_max * 0.5);
        let unclamped_weight_factor =
            (max_display_boost.log2() - hdr_capacity_min) / (hdr_capacity_max - hdr_capacity_min);
        let weight_factor = js_min(js_max(unclamped_weight_factor, 0.0), 1.0);

        let data_length = sdr_data.len();
        let gain_map_min = num(metadata.gain_map_min);
        let gain_map_max = num(metadata.gain_map_max);
        let offset_sdr = num(metadata.offset_sdr);
        let offset_hdr = num(metadata.offset_hdr);
        let gamma = num(metadata.gamma);
        let inv_gamma = 1.0 / gamma;
        let use_gamma_one = gamma == 1.0;
        let is_half_float = self.data_type == UltraHdrDataType::HalfFloat;
        let table = build_srgb_table();

        let mut half: Vec<u16> = Vec::new();
        let mut full: Vec<f32> = Vec::new();
        if is_half_float {
            half = vec![15360; data_length];
        } else {
            full = vec![1.0; data_length];
        }

        let mut i = 0;
        while i + 3 < data_length {
            for c in 0..3 {
                let idx = i + c;
                let sdr_value = f64::from(sdr_data[idx]);
                let gainmap_value =
                    f64::from(gainmap_data.get(idx).copied().unwrap_or(0)) * 0.00392156862745098; // 1/255

                let log_recovery = if use_gamma_one {
                    gainmap_value
                } else {
                    gainmap_value.powf(inv_gamma)
                };
                let log_boost = gain_map_min + (gain_map_max - gain_map_min) * log_recovery;
                let boost = if log_boost * weight_factor == 0.0 {
                    1.0
                } else {
                    2f64.powf(log_boost * weight_factor)
                };
                let hdr_value = (sdr_value + offset_sdr) * boost - offset_hdr;

                let linear_hdr_value =
                    js_min(js_max(srgb_to_linear(hdr_value, &table), 0.0), 65504.0);

                if is_half_float {
                    half[idx] = DataUtils::to_half_float(linear_hdr_value as f32);
                } else {
                    full[idx] = linear_hdr_value as f32;
                }
            }
            i += 4;
        }

        Ok(UltraHdrTextureData {
            width: sdr_width,
            height: sdr_height,
            data: if is_half_float {
                UltraHdrData::HalfFloat(half)
            } else {
                UltraHdrData::Float(full)
            },
            format: PixelFormat::Rgba,
            data_type: self.data_type,
            mapping: TextureMapping::Uv,
            wrap_s: Wrapping::ClampToEdge,
            wrap_t: Wrapping::ClampToEdge,
            mag_filter: TextureFilter::Linear,
            min_filter: TextureFilter::LinearMipmapLinear,
            anisotropy: 1,
            color_space: ColorSpace::LinearSrgb,
            generate_mipmaps: true,
            flip_y: true,
            metadata,
        })
    }
}

/// `_parseXMPMetadata`.
fn parse_xmp_metadata(xmp_data_string: &str, metadata: &mut UltraHdrMetadata) {
    // substring(indexOf('<'), lastIndexOf('>') + 1) with JS clamping/swap.
    let start = xmp_data_string.find('<').unwrap_or(0);
    let end = xmp_data_string.rfind('>').map_or(0, |i| i + 1);
    let (a, b) = if start > end {
        (end, start)
    } else {
        (start, end)
    };
    let Some(slice) = xmp_data_string.get(a..b) else {
        return;
    };

    // Deviation: DOMParser error documents make the JS throw; skip instead.
    let Ok(root) = xml::parse(slice) else { return };

    // Primary GContainer descriptor vs gain-map descriptor.
    if first_element_named(&root, "Container:Directory").is_some() {
        // Not much useful information besides memory validation.
        return;
    }

    let Some(gainmap_node) = first_element_named(&root, "rdf:Description") else {
        return;
    };
    let attr = |n: &str| gainmap_node.attr(n);
    // `parseFloat(attr || default)`.
    let or_default = |n: &str, d: f64| match attr(n) {
        Some(s) if !s.is_empty() => js_parse_float(s),
        _ => d,
    };
    // `parseFloat(attr / (1 / 64))`: Number(null) = 0.
    let times_64 = |n: &str| attr(n).map_or(0.0, js_to_number) / (1.0 / 64.0);

    metadata.version = attr("hdrgm:Version").map(str::to_owned);
    metadata.base_rendition_is_hdr = Some(attr("hdrgm:BaseRenditionIsHDR") == Some("True"));
    metadata.gain_map_min = Some(or_default("hdrgm:GainMapMin", 0.0));
    metadata.gain_map_max = Some(or_default("hdrgm:GainMapMax", 1.0));
    metadata.gamma = Some(or_default("hdrgm:Gamma", 1.0));
    metadata.offset_sdr = Some(times_64("hdrgm:OffsetSDR"));
    metadata.offset_hdr = Some(times_64("hdrgm:OffsetHDR"));
    metadata.hdr_capacity_min = Some(or_default("hdrgm:HDRCapacityMin", 0.0));
    metadata.hdr_capacity_max = Some(or_default("hdrgm:HDRCapacityMax", 1.0));
}

/// `_parseISOMetadata`.
fn parse_iso_metadata(data: &[u8], metadata: &mut UltraHdrMetadata) -> Result<(), UltraHdrError> {
    // Skip minimum version (2 bytes) and writer version (2 bytes).
    let mut offset = 4usize;
    let flags = *data.get(offset).ok_or(UltraHdrError::Truncated)?;
    offset += 1;

    let backward_direction = flags & 0x4 != 0;
    let use_common_denominator = flags & 0x8 != 0;

    let u = |o: &mut usize| -> Result<f64, UltraHdrError> {
        let v = be_u32(data, *o)?;
        *o += 4;
        Ok(f64::from(v))
    };
    let (
        gain_map_min,
        gain_map_max,
        gamma,
        offset_sdr,
        offset_hdr,
        hdr_capacity_min,
        hdr_capacity_max,
    );

    if use_common_denominator {
        let common_denominator = u(&mut offset)?;
        let base_hdr_headroom_n = u(&mut offset)?;
        hdr_capacity_min = (base_hdr_headroom_n / common_denominator).log2();
        let alternate_hdr_headroom_n = u(&mut offset)?;
        hdr_capacity_max = (alternate_hdr_headroom_n / common_denominator).log2();

        let gain_map_min_n = f64::from(be_i32(data, offset)?);
        offset += 4;
        gain_map_min = gain_map_min_n / common_denominator;
        let gain_map_max_n = f64::from(be_i32(data, offset)?);
        offset += 4;
        gain_map_max = gain_map_max_n / common_denominator;
        let gamma_n = u(&mut offset)?;
        gamma = gamma_n / common_denominator;
        let offset_sdr_n = f64::from(be_i32(data, offset)?);
        offset += 4;
        offset_sdr = (offset_sdr_n / common_denominator) * 255.0;
        let offset_hdr_n = f64::from(be_i32(data, offset)?);
        offset_hdr = (offset_hdr_n / common_denominator) * 255.0;
    } else {
        let base_hdr_headroom_n = u(&mut offset)?;
        let base_hdr_headroom_d = u(&mut offset)?;
        hdr_capacity_min = (base_hdr_headroom_n / base_hdr_headroom_d).log2();
        let alternate_hdr_headroom_n = u(&mut offset)?;
        let alternate_hdr_headroom_d = u(&mut offset)?;
        hdr_capacity_max = (alternate_hdr_headroom_n / alternate_hdr_headroom_d).log2();

        let gain_map_min_n = f64::from(be_i32(data, offset)?);
        offset += 4;
        let gain_map_min_d = u(&mut offset)?;
        gain_map_min = gain_map_min_n / gain_map_min_d;
        let gain_map_max_n = f64::from(be_i32(data, offset)?);
        offset += 4;
        let gain_map_max_d = u(&mut offset)?;
        gain_map_max = gain_map_max_n / gain_map_max_d;
        let gamma_n = u(&mut offset)?;
        let gamma_d = u(&mut offset)?;
        gamma = gamma_n / gamma_d;
        let offset_sdr_n = f64::from(be_i32(data, offset)?);
        offset += 4;
        let offset_sdr_d = u(&mut offset)?;
        offset_sdr = (offset_sdr_n / offset_sdr_d) * 255.0;
        let offset_hdr_n = f64::from(be_i32(data, offset)?);
        offset += 4;
        let offset_hdr_d = be_u32(data, offset)?;
        offset_hdr = (offset_hdr_n / f64::from(offset_hdr_d)) * 255.0;
    }

    // ISO standard doesn't encode a version string; JS uses '1.0'.
    metadata.version = Some("1.0".to_owned());
    metadata.base_rendition_is_hdr = Some(backward_direction);
    metadata.gain_map_min = Some(gain_map_min);
    metadata.gain_map_max = Some(gain_map_max);
    metadata.gamma = Some(gamma);
    metadata.offset_sdr = Some(offset_sdr);
    metadata.offset_hdr = Some(offset_hdr);
    metadata.hdr_capacity_min = Some(hdr_capacity_min);
    metadata.hdr_capacity_max = Some(hdr_capacity_max);
    Ok(())
}
