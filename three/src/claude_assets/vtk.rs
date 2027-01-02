//! VTK legacy (ASCII / binary) and VTK XML PolyData (`.vtp`) geometry loader.
//!
//! Reference: Three.js r188 `examples/jsm/loaders/VTKLoader.js` (commit
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391), plus the `unzlibSync` entry of
//! `examples/jsm/libs/fflate.module.js` it calls. Source-level port of
//! `VTKLoader.parse()` and its inner functions `parseASCII`, `parseBinary`,
//! `parseXML` (with `xmlToJson`, `Base64toByteArray`, `parseDataArray`,
//! `Float32Concat`, `Int32Concat`). The result mirrors the r188
//! `BufferGeometry` the JS returns, as [`crate::BufferGeometryData`]
//! (`index`, `position`, optional `normal`, optional `color`).
//!
//! Ported:
//! - Format dispatch on the first 250 bytes (`xml` in line 1 -> XML,
//!   `ASCII` in line 3 -> ASCII, otherwise binary).
//! - `parseASCII`: `DATASET` check (POLYDATA only), `POINTS`, `POLYGONS`
//!   (fan triangulation), `TRIANGLE_STRIPS` (alternating winding),
//!   `POINT_DATA` / `CELL_DATA` section flags, `COLOR_SCALARS <name> 3`
//!   (sRGB -> linear via `Color.setRGB(..., SRGBColorSpace)`), `NORMALS`.
//!   The same section-flag state machine as the JS, including its quirks
//!   (flags are not reset by `VERTICES`, `LINES`, `SCALARS`, `LOOKUP_TABLE`,
//!   `TEXTURE_COORDINATES`, `FIELD`, ...; data lines are consumed by whichever
//!   section flag is still active). Final attribute logic: normals when
//!   `normals.length === positions.length`; per-point colors when
//!   `colors.length === positions.length`; per-cell colors when
//!   `colors.length === indices.length`, which runs `toNonIndexed()` and
//!   duplicates each cell color to its three corners, re-applying the
//!   sRGB -> linear conversion a second time exactly as the JS does.
//! - `parseBinary`: big-endian `POINTS` (float32), `TRIANGLE_STRIPS`,
//!   `POLYGONS` (int32 cell arrays, later section replaces the index),
//!   `POINT_DATA` (always read as 3 float32 normals per point after the next
//!   header line, whatever that line says), same pointer arithmetic
//!   (`+ count + 1` / `+ count`) and writes past the preallocated
//!   `Uint32Array` silently dropped.
//! - `parseXML`: `xmlToJson` lookup semantics (single child -> object,
//!   repeated children -> array, first non-empty trimmed text node as
//!   `#text`, trimmed attribute values), `AppendedData` (base64 text sliced by
//!   each DataArray `offset` across PointData, CellData, Points, Verts, Lines,
//!   Strips, Polys, format forced to `binary`), `header_type` UInt32/UInt64
//!   (any other value -> 0 header bytes, as in the JS), `compressor`
//!   attribute -> zlib block decoding with the JS header arithmetic
//!   (including its `i < numBytes - 1` loop bound and JS 32-bit shift
//!   wrap-around), uncompressed base64 binary (`slice(numBytes)`), ASCII
//!   arrays, `Float32`/`Int32`/`Int64` types (Int64 keeps even 32-bit words
//!   for binary data), and processing of PointData (normals selected by the
//!   PointData `Normals` attribute), Points, Strips and Polys with the same
//!   (buggy) loop bounds as the JS strip/poly loops.
//!
//! Not ported (matching the JS, which does not handle them either):
//! - DATASET types other than POLYDATA (error), `VERTICES`, `LINES`,
//!   `SCALARS`/`LOOKUP_TABLE` values, `TEXTURE_COORDINATES`, `FIELD`
//!   arrays, ASCII cell-data normals handling beyond the JS (cell normals are
//!   simply appended to `normals`, as in the JS); XML CellData, Verts, Lines
//!   (only used for AppendedData offsets), multiple Pieces, non-PolyData XML
//!   datasets, raw (non-base64) appended data.
//! - `load()`, `FileLoader`, `LoadingManager`, the deprecation
//!   `console.warn`: replaced by [`VTKLoader::parse`] on bytes only. No
//!   file, URL or network access.
//!
//! Known deviations from the JS:
//! - Inputs shorter than 250 bytes are accepted (the JS `new Uint8Array(data,
//!   0, 250)` throws a RangeError for them); a non-XML header with fewer than
//!   three lines returns `Malformed` instead of a TypeError.
//! - The final geometry is checked with `BufferGeometryData::validate`, so
//!   NaN/Infinity values, out-of-range indices and XML point arrays whose
//!   length is not a multiple of 3 are rejected (the JS returns them as-is);
//!   the ASCII per-cell color path uses the crate's `to_non_indexed`, which
//!   validates first for the same reason.
//! - Every JS exception (TypeError on a missing attribute/element,
//!   RangeError on a typed-array length, fflate errors) becomes a
//!   [`VtkError`]; header values that make the JS binary loop never
//!   terminate (NaN or negative `size`, NaN point counts) return `Malformed`.
//! - Size limits: at most 16 777 216 elements per array; legacy binary
//!   `TRIANGLE_STRIPS`/`POLYGONS` whose header `size` exceeds the remaining
//!   bytes return `Truncated` (the JS would allocate a zero-filled index);
//!   XML Points/normals arrays whose declared length exceeds the decoded data
//!   by more than the input length return `Limit`; compressed block counts
//!   larger than the decoded header bytes return `Malformed` (the JS fails
//!   later in fflate in that case); inflated data is capped at
//!   [`archive::MAX_INFLATED`].
//! - The XML DOM is [`crate::claude_assets::xml`], not `DOMParser`: a parse
//!   error is returned as [`VtkError::Xml`] (the JS would fail with
//!   "Unsupported DATASET type" on the `parsererror` document), and CDATA
//!   sections count as text nodes (the JS `#text` lookup ignores them).
//! - Typed arrays built from decoded bytes use little-endian order (the JS
//!   uses platform order, which is little-endian on all supported targets).
//! - JS whitespace/number parsing (`trim`, `/\s+/`, `parseFloat`,
//!   `parseInt`, `Number()`) is re-implemented; integer values beyond 2^53
//!   may round differently.
use std::collections::BTreeMap;
use std::fmt;

use crate::claude_assets::archive::{self, ArchiveError};
use crate::claude_assets::xml::{self, XmlElement, XmlError, XmlNode};
use crate::{AttributeError, BufferAttribute, BufferGeometryData};

/// Upper bound on the number of elements of any array built by the loader.
const MAX_ELEMENTS: usize = 16_777_216;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VtkError {
    Truncated,
    Malformed(&'static str),
    Unsupported(&'static str),
    Limit,
    Archive(ArchiveError),
    Xml(XmlError),
    Attribute(AttributeError),
}
impl fmt::Display for VtkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VTK error: {self:?}")
    }
}
impl std::error::Error for VtkError {}
impl From<ArchiveError> for VtkError {
    fn from(e: ArchiveError) -> Self {
        Self::Archive(e)
    }
}
impl From<XmlError> for VtkError {
    fn from(e: XmlError) -> Self {
        Self::Xml(e)
    }
}
impl From<AttributeError> for VtkError {
    fn from(e: AttributeError) -> Self {
        Self::Attribute(e)
    }
}

/// r188 `VTKLoader` (deprecated upstream since r184). Only `parse` is
/// provided; the JS class has no parse options.
#[derive(Clone, Copy, Debug, Default)]
pub struct VTKLoader;

impl VTKLoader {
    pub fn new() -> Self {
        Self
    }

    /// `VTKLoader.parse( data )`.
    pub fn parse(&self, data: &[u8]) -> Result<BufferGeometryData, VtkError> {
        let head = &data[..data.len().min(250)];
        let meta_text = archive::decode_text(head);
        let meta: Vec<&str> = meta_text.split('\n').collect();
        if meta.first().is_some_and(|l| l.contains("xml")) {
            return parse_xml(&archive::decode_text(data), data.len());
        }
        match meta.get(2) {
            Some(l) if l.contains("ASCII") => parse_ascii(&archive::decode_text(data)),
            Some(_) => parse_binary(data),
            None => Err(VtkError::Malformed("header shorter than three lines")),
        }
    }
}

// ---------------------------------------------------------------------------
// JS value helpers
// ---------------------------------------------------------------------------

fn is_js_ws(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_ws)
}

/// `str.split( /\s+/ )` (keeps empty leading/trailing pieces).
fn split_ws(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_ws = false;
    for (i, c) in s.char_indices() {
        if is_js_ws(c) {
            if !in_ws {
                out.push(&s[start..i]);
                in_ws = true;
            }
        } else if in_ws {
            in_ws = false;
            start = i;
        }
    }
    if in_ws {
        out.push("");
    } else {
        out.push(&s[start..]);
    }
    out
}

/// `parseFloat( s )`.
fn js_parse_float(s: &str) -> f64 {
    let s = s.trim_start_matches(is_js_ws);
    let b = s.as_bytes();
    let mut i = 0;
    let negative = b.first() == Some(&b'-');
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    if s[i..].starts_with("Infinity") {
        return if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - int_start;
    if i < b.len() && b[i] == b'.' {
        let mut k = i + 1;
        while k < b.len() && b[k].is_ascii_digit() {
            k += 1;
        }
        digits += k - (i + 1);
        if digits > 0 {
            i = k;
        }
    }
    if digits == 0 {
        return f64::NAN;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut k = i + 1;
        if k < b.len() && (b[k] == b'+' || b[k] == b'-') {
            k += 1;
        }
        let exp_start = k;
        while k < b.len() && b[k].is_ascii_digit() {
            k += 1;
        }
        if k > exp_start {
            i = k;
        }
    }
    s[..i].parse::<f64>().unwrap_or(f64::NAN)
}

/// `parseInt( s )` (`hex` true: no radix given, `0x` prefix allowed) or
/// `parseInt( s, 10 )` (`hex` false).
fn js_parse_int(s: &str, hex: bool) -> f64 {
    let s = s.trim_start_matches(is_js_ws);
    let b = s.as_bytes();
    let mut i = 0;
    let mut sign = 1.0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        if b[i] == b'-' {
            sign = -1.0;
        }
        i += 1;
    }
    let mut radix = 10u32;
    if hex && b.len() >= i + 2 && b[i] == b'0' && (b[i + 1] == b'x' || b[i + 1] == b'X') {
        radix = 16;
        i += 2;
    }
    let mut value = 0.0f64;
    let mut any = false;
    while i < b.len() {
        let Some(d) = (b[i] as char).to_digit(radix) else {
            break;
        };
        value = value * f64::from(radix) + f64::from(d);
        any = true;
        i += 1;
    }
    if any {
        sign * value
    } else {
        f64::NAN
    }
}

/// `parseInt( undefined-or-string )`.
fn js_parse_int_opt(s: Option<&str>, hex: bool) -> f64 {
    s.map_or(f64::NAN, |s| js_parse_int(s, hex))
}

/// `Number( s )` for a string.
fn js_to_number(s: &str) -> f64 {
    let t = js_trim(s);
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let b = t.as_bytes();
    if b.len() > 2 && b[0] == b'0' {
        let radix = match b[1] {
            b'x' | b'X' => Some(16),
            b'o' | b'O' => Some(8),
            b'b' | b'B' => Some(2),
            _ => None,
        };
        if let Some(radix) = radix {
            let mut v = 0.0f64;
            for &c in &b[2..] {
                let Some(d) = (c as char).to_digit(radix) else {
                    return f64::NAN;
                };
                v = v * f64::from(radix) + f64::from(d);
            }
            return v;
        }
    }
    if !b
        .iter()
        .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
    {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `Number( undefined-or-string )`.
fn js_to_number_opt(s: Option<&str>) -> f64 {
    s.map_or(f64::NAN, js_to_number)
}

const TWO_32: f64 = 4_294_967_296.0;

fn to_uint32(v: f64) -> u32 {
    if !v.is_finite() {
        return 0;
    }
    v.trunc().rem_euclid(TWO_32) as u32
}

fn to_int32(v: f64) -> i32 {
    to_uint32(v) as i32
}

/// `ToIndex` of a typed-array length, bounded by [`MAX_ELEMENTS`].
fn to_index(v: f64) -> Result<usize, VtkError> {
    if v.is_nan() {
        return Ok(0);
    }
    let t = v.trunc();
    if t < 0.0 {
        return Err(VtkError::Malformed("negative typed array length"));
    }
    if t > MAX_ELEMENTS as f64 {
        return Err(VtkError::Limit);
    }
    Ok(t as usize)
}

/// `SRGBToLinear` as used by `Color.setRGB( r, g, b, SRGBColorSpace )`.
fn srgb_to_linear(c: f64) -> f64 {
    if c < 0.04045 {
        c * 0.077_399_380_8
    } else {
        (c * 0.947_867_298_6 + 0.052_132_701_4).powf(2.4)
    }
}

fn f32_attribute(values: &[f64]) -> Result<BufferAttribute<f32>, VtkError> {
    Ok(BufferAttribute::new(
        values.iter().map(|&v| v as f32).collect(),
        3,
        false,
    )?)
}

fn check_len(len: usize) -> Result<(), VtkError> {
    if len > MAX_ELEMENTS {
        Err(VtkError::Limit)
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// parseASCII
// ---------------------------------------------------------------------------

/// `/^[^\d.\s-]+/.exec( line ) !== null` (line already trimmed).
fn pat_word(line: &str) -> bool {
    line.chars()
        .next()
        .is_some_and(|c| !(c.is_ascii_digit() || c == '.' || c == '-' || is_js_ws(c)))
}

fn parse_floats(line: &str) -> Vec<f64> {
    split_ws(line)
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(js_parse_float)
        .collect()
}

/// `/^(\d+)\s+([\s\d]*)/` -> (group 1, group 2).
fn pat_connectivity(line: &str) -> Option<(&str, &str)> {
    let d_end = line
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(line.len());
    if d_end == 0 {
        return None;
    }
    let rest = &line[d_end..];
    let ws_end = rest.find(|c: char| !is_js_ws(c)).unwrap_or(rest.len());
    if ws_end == 0 {
        return None;
    }
    let g2 = &rest[ws_end..];
    let g2_end = g2
        .find(|c: char| !(is_js_ws(c) || c.is_ascii_digit()))
        .unwrap_or(g2.len());
    Some((&line[..d_end], &g2[..g2_end]))
}

fn strip_spaces(s: &str) -> Option<&str> {
    let t = s.trim_start_matches(' ');
    (t.len() < s.len()).then_some(t)
}

fn strip_word(s: &str) -> Option<&str> {
    let t = s.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    (t.len() < s.len()).then_some(t)
}

/// `/^KW[ ]+(\d+)/`.
fn pat_kw_count(line: &str, kw: &str) -> bool {
    line.strip_prefix(kw)
        .and_then(strip_spaces)
        .is_some_and(|r| r.chars().next().is_some_and(|c| c.is_ascii_digit()))
}

/// `/^COLOR_SCALARS[ ]+(\w+)[ ]+3/`.
fn pat_color_scalars(line: &str) -> bool {
    line.strip_prefix("COLOR_SCALARS")
        .and_then(strip_spaces)
        .and_then(strip_word)
        .and_then(strip_spaces)
        .is_some_and(|r| r.starts_with('3'))
}

/// `/^NORMALS[ ]+(\w+)[ ]+(\w+)/`.
fn pat_normals(line: &str) -> bool {
    line.strip_prefix("NORMALS")
        .and_then(strip_spaces)
        .and_then(strip_word)
        .and_then(strip_spaces)
        .and_then(strip_word)
        .is_some()
}

fn ascii_index(inds: &[&str], k: usize) -> u32 {
    to_uint32(inds.get(k).map_or(f64::NAN, |s| js_parse_int(s, false)))
}

fn reserve_triangles(indices: &[u32], triangles: f64) -> Result<usize, VtkError> {
    let total = indices.len() as f64 + triangles * 3.0;
    if total > MAX_ELEMENTS as f64 {
        return Err(VtkError::Limit);
    }
    Ok(triangles as usize)
}

fn parse_ascii(data: &str) -> Result<BufferGeometryData, VtkError> {
    let mut indices: Vec<u32> = Vec::new();
    let mut positions: Vec<f64> = Vec::new();
    let mut colors: Vec<f64> = Vec::new();
    let mut normals: Vec<f64> = Vec::new();

    let mut in_points = false;
    let mut in_polygons = false;
    let mut in_strips = false;
    let mut in_point_data = false;
    let mut in_cell_data = false;
    let mut in_color = false;
    let mut in_normals = false;

    for raw in data.split('\n') {
        let line = js_trim(raw);

        if line.starts_with("DATASET") {
            if line.split(' ').nth(1) != Some("POLYDATA") {
                return Err(VtkError::Unsupported("DATASET type"));
            }
        } else if in_points {
            if !pat_word(line) {
                let values = parse_floats(line);
                let mut k = 0;
                while k + 2 < values.len() {
                    positions.extend_from_slice(&values[k..k + 3]);
                    k += 3;
                }
            }
        } else if in_polygons {
            if let Some((count, rest)) = pat_connectivity(line) {
                let num_vertices = js_parse_int(count, false);
                let inds = split_ws(rest);
                if num_vertices >= 3.0 {
                    let i0 = ascii_index(&inds, 0);
                    let triangles = reserve_triangles(&indices, num_vertices - 2.0)?;
                    for k in 1..=triangles {
                        let i1 = ascii_index(&inds, k);
                        let i2 = ascii_index(&inds, k + 1);
                        indices.extend_from_slice(&[i0, i1, i2]);
                    }
                }
            }
        } else if in_strips {
            if let Some((count, rest)) = pat_connectivity(line) {
                let num_vertices = js_parse_int(count, false);
                let inds = split_ws(rest);
                if num_vertices >= 3.0 {
                    let triangles = reserve_triangles(&indices, num_vertices - 2.0)?;
                    for j in 0..triangles {
                        if j % 2 == 1 {
                            indices.extend_from_slice(&[
                                ascii_index(&inds, j),
                                ascii_index(&inds, j + 2),
                                ascii_index(&inds, j + 1),
                            ]);
                        } else {
                            indices.extend_from_slice(&[
                                ascii_index(&inds, j),
                                ascii_index(&inds, j + 1),
                                ascii_index(&inds, j + 2),
                            ]);
                        }
                    }
                }
            }
        } else if in_point_data || in_cell_data {
            if in_color {
                if !pat_word(line) {
                    let values = parse_floats(line);
                    let mut k = 0;
                    while k + 2 < values.len() {
                        colors.push(srgb_to_linear(values[k]));
                        colors.push(srgb_to_linear(values[k + 1]));
                        colors.push(srgb_to_linear(values[k + 2]));
                        k += 3;
                    }
                }
            } else if in_normals && !pat_word(line) {
                let values = parse_floats(line);
                let mut k = 0;
                while k + 2 < values.len() {
                    normals.extend_from_slice(&values[k..k + 3]);
                    k += 3;
                }
            }
        }

        if line.starts_with("POLYGONS ") {
            in_polygons = true;
            in_points = false;
            in_strips = false;
        } else if line.starts_with("POINTS ") {
            in_polygons = false;
            in_points = true;
            in_strips = false;
        } else if line.starts_with("TRIANGLE_STRIPS ") {
            in_polygons = false;
            in_points = false;
            in_strips = true;
        } else if pat_kw_count(line, "POINT_DATA") {
            in_point_data = true;
            in_points = false;
            in_polygons = false;
            in_strips = false;
        } else if pat_kw_count(line, "CELL_DATA") {
            in_cell_data = true;
            in_points = false;
            in_polygons = false;
            in_strips = false;
        } else if pat_color_scalars(line) {
            in_color = true;
            in_normals = false;
            in_points = false;
            in_polygons = false;
            in_strips = false;
        } else if pat_normals(line) {
            in_normals = true;
            in_color = false;
            in_points = false;
            in_polygons = false;
            in_strips = false;
        }

        check_len(positions.len())?;
        check_len(colors.len())?;
        check_len(normals.len())?;
    }

    let mut geometry = BufferGeometryData::new();
    geometry.set_index(Some(indices.clone()))?;
    geometry.set_attribute("position", f32_attribute(&positions)?)?;

    if normals.len() == positions.len() {
        geometry.set_attribute("normal", f32_attribute(&normals)?)?;
    }

    if colors.len() != indices.len() {
        // stagger
        if colors.len() == positions.len() {
            geometry.set_attribute("color", f32_attribute(&colors)?)?;
        }
    } else {
        // cell
        geometry = geometry.to_non_indexed()?;
        let num_triangles = geometry.vertex_count()? / 3;
        if colors.len() == num_triangles * 3 {
            let mut new_colors = Vec::with_capacity(num_triangles * 9);
            for i in 0..num_triangles {
                let r = srgb_to_linear(colors[3 * i]);
                let g = srgb_to_linear(colors[3 * i + 1]);
                let b = srgb_to_linear(colors[3 * i + 2]);
                for _ in 0..3 {
                    new_colors.extend_from_slice(&[r, g, b]);
                }
            }
            geometry.set_attribute("color", f32_attribute(&new_colors)?)?;
        }
    }

    geometry.validate()?;
    Ok(geometry)
}

// ---------------------------------------------------------------------------
// parseBinary
// ---------------------------------------------------------------------------

/// `findString( buffer, start )` -> (parsed line bytes, next).
fn find_string(buffer: &[u8], start: usize) -> (&[u8], usize) {
    let mut index = start;
    while index < buffer.len() && buffer[index] != 10 {
        index += 1;
    }
    (buffer.get(start..index).unwrap_or(&[]), index + 1)
}

/// `parseInt( line.split( ' ' )[ n ], 10 )` on a latin-1 line.
fn binary_arg(line: &[u8], n: usize) -> f64 {
    line.split(|&b| b == b' ').nth(n).map_or(f64::NAN, |tok| {
        js_parse_int(&tok.iter().map(|&b| b as char).collect::<String>(), false)
    })
}

fn read_be<const N: usize>(buffer: &[u8], at: usize) -> Result<[u8; N], VtkError> {
    let end = at.checked_add(N).ok_or(VtkError::Truncated)?;
    let slice = buffer.get(at..end).ok_or(VtkError::Truncated)?;
    let mut out = [0u8; N];
    out.copy_from_slice(slice);
    Ok(out)
}

fn read_f32_be(buffer: &[u8], at: usize) -> Result<f32, VtkError> {
    Ok(f32::from_be_bytes(read_be::<4>(buffer, at)?))
}

fn read_i32_be(buffer: &[u8], at: usize) -> Result<i32, VtkError> {
    Ok(i32::from_be_bytes(read_be::<4>(buffer, at)?))
}

/// Reads `n` big-endian float32 triples (`n * 3` floats) at `at`.
fn read_vec3_block(buffer: &[u8], at: usize, n: f64) -> Result<(Vec<f32>, usize), VtkError> {
    if n.is_nan() {
        return Err(VtkError::Malformed("point count is not a number"));
    }
    if n < 0.0 {
        return Err(VtkError::Malformed("negative point count"));
    }
    let bytes = n * 12.0;
    if at as f64 + bytes > buffer.len() as f64 {
        return Err(VtkError::Truncated);
    }
    let count = n as usize;
    check_len(count.saturating_mul(3))?;
    let mut out = Vec::with_capacity(count * 3);
    let mut p = at;
    for _ in 0..count * 3 {
        out.push(read_f32_be(buffer, p)?);
        p += 4;
    }
    Ok((out, count * 12))
}

/// Shared allocation of the `TRIANGLE_STRIPS` / `POLYGONS` cell sections:
/// returns (cells, total byte count, preallocated index length).
fn binary_cells_header(
    line: &[u8],
    next: usize,
    len: usize,
) -> Result<(f64, usize, usize), VtkError> {
    let cells = binary_arg(line, 1);
    let size = binary_arg(line, 2);
    if size.is_nan() {
        return Err(VtkError::Malformed("cell size is not a number"));
    }
    if size < 0.0 {
        return Err(VtkError::Malformed("negative cell size"));
    }
    let count = size * 4.0;
    if next as f64 + count > len as f64 {
        return Err(VtkError::Truncated);
    }
    let alloc = to_index(3.0 * size - 9.0 * cells)?;
    Ok((cells, count as usize, alloc))
}

fn put(indices: &mut [u32], at: &mut usize, value: i32) {
    if let Some(slot) = indices.get_mut(*at) {
        *slot = value as u32;
    }
    *at += 1;
}

fn read_cell(buffer: &[u8], at: &mut usize) -> Result<Vec<i32>, VtkError> {
    let index_count = read_i32_be(buffer, *at)?;
    *at += 4;
    let n = usize::try_from(index_count).unwrap_or(0);
    if (*at as u64) + (n as u64) * 4 > buffer.len() as u64 {
        return Err(VtkError::Truncated);
    }
    let mut cell = Vec::with_capacity(n);
    for _ in 0..n {
        cell.push(read_i32_be(buffer, *at)?);
        *at += 4;
    }
    Ok(cell)
}

fn parse_binary(buffer: &[u8]) -> Result<BufferGeometryData, VtkError> {
    let mut points: Vec<f32> = Vec::new();
    let mut normals: Vec<f32> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut index = 0usize;

    loop {
        let (line, mut next) = find_string(buffer, index);

        if line.starts_with(b"DATASET") {
            if line.split(|&b| b == b' ').nth(1) != Some(b"POLYDATA".as_slice()) {
                return Err(VtkError::Unsupported("DATASET type"));
            }
        } else if line.starts_with(b"POINTS") {
            let (values, count) = read_vec3_block(buffer, next, binary_arg(line, 1))?;
            points = values;
            next = next + count + 1;
        } else if line.starts_with(b"TRIANGLE_STRIPS") {
            let (strips, count, alloc) = binary_cells_header(line, next, buffer.len())?;
            indices = vec![0u32; alloc];
            let mut at = 0usize;
            let mut p = next;
            let mut i = 0.0f64;
            while i < strips {
                let strip = read_cell(buffer, &mut p)?;
                for j in 0..strip.len().saturating_sub(2) {
                    if j % 2 == 1 {
                        put(&mut indices, &mut at, strip[j]);
                        put(&mut indices, &mut at, strip[j + 2]);
                        put(&mut indices, &mut at, strip[j + 1]);
                    } else {
                        put(&mut indices, &mut at, strip[j]);
                        put(&mut indices, &mut at, strip[j + 1]);
                        put(&mut indices, &mut at, strip[j + 2]);
                    }
                }
                i += 1.0;
            }
            next = next + count + 1;
        } else if line.starts_with(b"POLYGONS") {
            let (polys, count, alloc) = binary_cells_header(line, next, buffer.len())?;
            indices = vec![0u32; alloc];
            let mut at = 0usize;
            let mut p = next;
            let mut i = 0.0f64;
            while i < polys {
                let poly = read_cell(buffer, &mut p)?;
                for j in 1..poly.len().saturating_sub(1) {
                    put(&mut indices, &mut at, poly[0]);
                    put(&mut indices, &mut at, poly[j]);
                    put(&mut indices, &mut at, poly[j + 1]);
                }
                i += 1.0;
            }
            next = next + count + 1;
        } else if line.starts_with(b"POINT_DATA") {
            let n = binary_arg(line, 1);
            // Grab the next line, then the binary data.
            let (_, data_start) = find_string(buffer, next);
            let (values, count) = read_vec3_block(buffer, data_start, n)?;
            normals = values;
            next = data_start + count;
        }

        index = next;
        if index >= buffer.len() {
            break;
        }
    }

    let mut geometry = BufferGeometryData::new();
    geometry.set_index(Some(indices))?;
    let normal_matches = normals.len() == points.len();
    geometry.set_attribute("position", BufferAttribute::new(points, 3, false)?)?;
    if normal_matches {
        geometry.set_attribute("normal", BufferAttribute::new(normals, 3, false)?)?;
    }
    geometry.validate()?;
    Ok(geometry)
}

// ---------------------------------------------------------------------------
// parseXML
// ---------------------------------------------------------------------------

/// Result of looking up `obj[ nodeName ]` in the `xmlToJson` output.
enum Look<'a> {
    None,
    One(&'a XmlElement),
    Many(Vec<&'a XmlElement>),
}

fn look<'a>(el: &'a XmlElement, name: &str) -> Look<'a> {
    let found: Vec<&XmlElement> = el.elements().filter(|e| e.name == name).collect();
    match found.len() {
        0 => Look::None,
        1 => Look::One(found[0]),
        _ => Look::Many(found),
    }
}

type JAttrs = BTreeMap<String, String>;

/// `obj.attributes` (absent when the element has no attributes).
fn jattrs(el: &XmlElement) -> Option<JAttrs> {
    if el.attributes.is_empty() {
        return None;
    }
    Some(
        el.attributes
            .iter()
            .map(|(k, v)| (k.clone(), js_trim(v).to_owned()))
            .collect(),
    )
}

/// `obj[ '#text' ]` after the parent collapses arrays: first non-empty
/// trimmed text child.
fn jtext(el: &XmlElement) -> Option<String> {
    el.children.iter().find_map(|c| match c {
        XmlNode::Text(t) => {
            let t = js_trim(t);
            (!t.is_empty()).then(|| t.to_owned())
        }
        XmlNode::Element(_) => None,
    })
}

fn attr<'a>(attrs: &'a Option<JAttrs>, name: &str) -> Result<Option<&'a str>, VtkError> {
    Ok(attrs
        .as_ref()
        .ok_or(VtkError::Malformed("element has no attributes"))?
        .get(name)
        .map(String::as_str))
}

/// A DataArray `xmlToJson` object plus the `.text` the loader attaches.
struct DataArray {
    attrs: Option<JAttrs>,
    text: Option<String>,
    parsed: Option<Typed>,
}

impl DataArray {
    fn new(el: &XmlElement) -> Self {
        Self {
            attrs: jattrs(el),
            text: jtext(el),
            parsed: None,
        }
    }
}

enum DataArrays {
    One(DataArray),
    Many(Vec<DataArray>),
}

impl DataArrays {
    fn as_slice(&self) -> &[DataArray] {
        match self {
            Self::One(d) => std::slice::from_ref(d),
            Self::Many(v) => v,
        }
    }
    fn as_mut_slice(&mut self) -> &mut [DataArray] {
        match self {
            Self::One(d) => std::slice::from_mut(d),
            Self::Many(v) => v,
        }
    }
}

struct Section {
    attrs: Option<JAttrs>,
    arrays: DataArrays,
}

struct Piece {
    attrs: Option<JAttrs>,
    sections: BTreeMap<&'static str, Section>,
}

enum PieceLook {
    /// `piece` is undefined (any property access throws).
    Missing,
    /// `piece` is an array (every section lookup is undefined).
    Many,
    One(Piece),
}

const APPENDED_SECTIONS: [&str; 7] = [
    "PointData",
    "CellData",
    "Points",
    "Verts",
    "Lines",
    "Strips",
    "Polys",
];
const POLY_SECTIONS: [&str; 4] = ["PointData", "Points", "Strips", "Polys"];

fn build_piece(el: &XmlElement) -> Piece {
    let mut sections = BTreeMap::new();
    for name in APPENDED_SECTIONS {
        // `piece[ s ]` must be a single object with a DataArray.
        if let Look::One(sect) = look(el, name) {
            let arrays = match look(sect, "DataArray") {
                Look::None => continue,
                Look::One(d) => DataArrays::One(DataArray::new(d)),
                Look::Many(v) => DataArrays::Many(v.into_iter().map(DataArray::new).collect()),
            };
            sections.insert(
                name,
                Section {
                    attrs: jattrs(sect),
                    arrays,
                },
            );
        }
    }
    Piece {
        attrs: jattrs(el),
        sections,
    }
}

/// Decoded DataArray contents (`Float32Array` or `Int32Array`).
enum Typed {
    F32(Vec<f32>),
    I32(Vec<i32>),
}

impl Typed {
    fn len(&self) -> usize {
        match self {
            Self::F32(v) => v.len(),
            Self::I32(v) => v.len(),
        }
    }
    /// `Float32Array.prototype.set` conversion.
    fn to_f32(&self) -> Vec<f32> {
        match self {
            Self::F32(v) => v.clone(),
            Self::I32(v) => v.iter().map(|&x| x as f32).collect(),
        }
    }
    /// `Int32Array.prototype.set` conversion.
    fn to_i32(&self) -> Vec<i32> {
        match self {
            Self::F32(v) => v.iter().map(|&x| to_int32(f64::from(x))).collect(),
            Self::I32(v) => v.clone(),
        }
    }
}

/// `Base64toByteArray( b64 )`.
fn base64_to_bytes(b64: &[u16]) -> Result<Vec<u8>, VtkError> {
    fn rev(c: Option<&u16>) -> u32 {
        let Some(&c) = c else { return 0 };
        match c {
            0x41..=0x5a => u32::from(c - 0x41),
            0x61..=0x7a => u32::from(c - 0x61) + 26,
            0x30..=0x39 => u32::from(c - 0x30) + 52,
            0x2b | 0x2d => 62,
            0x2f | 0x5f => 63,
            _ => 0,
        }
    }
    let len = b64.len();
    if !len.is_multiple_of(4) {
        return Err(VtkError::Malformed("base64 length must be a multiple of 4"));
    }
    let eq = u16::from(b'=');
    let place_holders = if len >= 2 && b64[len - 2] == eq {
        2
    } else if len >= 1 && b64[len - 1] == eq {
        1
    } else {
        0
    };
    let mut arr = Vec::with_capacity((len * 3 / 4).saturating_sub(place_holders));
    let l = if place_holders > 0 { len - 4 } else { len };
    let mut i = 0;
    while i < l {
        let tmp = (rev(b64.get(i)) << 18)
            | (rev(b64.get(i + 1)) << 12)
            | (rev(b64.get(i + 2)) << 6)
            | rev(b64.get(i + 3));
        arr.push(((tmp & 0xff0000) >> 16) as u8);
        arr.push(((tmp & 0xff00) >> 8) as u8);
        arr.push((tmp & 0xff) as u8);
        i += 4;
    }
    if place_holders == 2 {
        let tmp = (rev(b64.get(i)) << 2) | (rev(b64.get(i + 1)) >> 4);
        arr.push((tmp & 0xff) as u8);
    } else if place_holders == 1 {
        let tmp = (rev(b64.get(i)) << 10) | (rev(b64.get(i + 1)) << 4) | (rev(b64.get(i + 2)) >> 2);
        arr.push(((tmp >> 8) & 0xff) as u8);
        arr.push((tmp & 0xff) as u8);
    }
    Ok(arr)
}

/// One header token of a compressed DataArray, with the JS loop
/// `for ( i = 1; i < numBytes - 1; i ++ ) v = v | ( byte << ( i * 8 ) )`.
fn header_value(bytes: &[u8], at: usize, num_bytes: usize) -> f64 {
    let first = bytes.get(at).map_or(f64::NAN, |&b| f64::from(b));
    if num_bytes < 3 {
        return first;
    }
    let mut v = to_int32(first);
    for i in 1..num_bytes - 1 {
        let b = at
            .checked_add(i)
            .and_then(|k| bytes.get(k))
            .map_or(0i32, |&b| i32::from(b));
        v |= b.wrapping_shl((i * 8) as u32);
    }
    f64::from(v)
}

/// `TypedArray.prototype.slice( start, end )` index resolution.
fn relative_index(v: f64, len: usize) -> usize {
    let v = if v.is_nan() { 0.0 } else { v.trunc() };
    if v < 0.0 {
        (len as f64 + v).max(0.0) as usize
    } else {
        v.min(len as f64) as usize
    }
}

fn js_slice<T>(s: &[T], start: f64, end: f64) -> &[T] {
    let from = relative_index(start, s.len());
    let to = relative_index(end, s.len());
    if from >= to {
        &[]
    } else {
        &s[from..to]
    }
}

/// `fflate.unzlibSync( data )`: header check, then raw inflate of
/// `data.subarray( 2, -4 )` without Adler-32 verification.
fn fflate_unzlib(d: &[u8], limit: usize) -> Result<Vec<u8>, VtkError> {
    let b0 = d.first().copied().map_or(0u32, u32::from);
    let b1 = d.get(1).copied().map_or(0u32, u32::from);
    if (b0 & 15) != 8 || (b0 >> 4) > 7 || ((b0 << 8) | b1) % 31 != 0 {
        return Err(VtkError::Malformed("invalid zlib data"));
    }
    if (b1 >> 5) & 1 == 1 {
        return Err(VtkError::Unsupported("zlib preset dictionary"));
    }
    let end = d.len().saturating_sub(4);
    if end <= 2 {
        return Ok(Vec::new());
    }
    Ok(archive::inflate_raw(&d[2..end], limit)?.0)
}

fn le_f32(bytes: &[u8]) -> Result<Vec<f32>, VtkError> {
    if !bytes.len().is_multiple_of(4) {
        return Err(VtkError::Malformed(
            "Float32Array byte length must be a multiple of 4",
        ));
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect())
}

fn le_i32(bytes: &[u8]) -> Result<Vec<i32>, VtkError> {
    if !bytes.len().is_multiple_of(4) {
        return Err(VtkError::Malformed(
            "Int32Array byte length must be a multiple of 4",
        ));
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| i32::from_le_bytes(*c))
        .collect())
}

fn even_words(v: Vec<i32>) -> Vec<i32> {
    v.into_iter().step_by(2).collect()
}

/// Content passed to a typed-array constructor in the uncompressed branch.
enum Content<'a> {
    Buffer(Vec<u8>),
    Strings(Vec<&'a str>),
}

/// `parseDataArray( ele, compressed )`. `None` is the JS `undefined` result
/// for types other than Float32, Int32 and Int64.
fn parse_data_array(
    da: &DataArray,
    compressed: bool,
    num_bytes: usize,
) -> Result<Option<Typed>, VtkError> {
    let format = attr(&da.attrs, "format")?;
    let ty = attr(&da.attrs, "type")?;
    let text = da.text.as_deref().unwrap_or("");

    if format == Some("binary") && compressed {
        let mut txt = match ty {
            Some("Float32") => Some(Typed::F32(Vec::new())),
            Some("Int32" | "Int64") => Some(Typed::I32(Vec::new())),
            _ => None,
        };
        let b64: Vec<u16> = text.encode_utf16().collect();
        let byte_data = base64_to_bytes(&b64)?;

        let blocks = header_value(&byte_data, 0, num_bytes);
        let mut header_size = (blocks + 3.0) * num_bytes as f64;
        let padding = if header_size % 3.0 > 0.0 {
            3.0 - header_size % 3.0
        } else {
            0.0
        };
        header_size += padding;

        let mut data_offsets = vec![header_size];
        let mut current = header_size;
        let c_size_start = 3 * num_bytes;
        if blocks > byte_data.len() as f64 {
            return Err(VtkError::Malformed("compressed block count exceeds header"));
        }
        let mut i = 0usize;
        while (i as f64) < blocks {
            current += header_value(&byte_data, i * num_bytes + c_size_start, num_bytes);
            data_offsets.push(current);
            i += 1;
        }

        let mut total = 0usize;
        for w in data_offsets.windows(2) {
            let block = js_slice(&byte_data, w[0], w[1]);
            let data = fflate_unzlib(block, archive::MAX_INFLATED - total)?;
            total += data.len();
            match &mut txt {
                Some(Typed::F32(v)) => v.extend(le_f32(&data)?),
                Some(Typed::I32(v)) => v.extend(le_i32(&data)?),
                None => {}
            }
        }

        if ty == Some("Int64") {
            if let Some(Typed::I32(v)) = txt {
                txt = Some(Typed::I32(even_words(v)));
            }
        }
        if txt.as_ref().is_some_and(|t| t.len() > MAX_ELEMENTS) {
            return Err(VtkError::Limit);
        }
        return Ok(txt);
    }

    let content = if format == Some("binary") && !compressed {
        let b64: Vec<u16> = text.encode_utf16().collect();
        let bytes = base64_to_bytes(&b64)?;
        Content::Buffer(bytes.get(num_bytes..).map_or_else(Vec::new, <[u8]>::to_vec))
    } else if !text.is_empty() {
        Content::Strings(
            split_ws(text)
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect(),
        )
    } else {
        Content::Buffer(Vec::new())
    };

    let to_f32 = |c: &Content<'_>| -> Result<Vec<f32>, VtkError> {
        match c {
            Content::Buffer(b) => le_f32(b),
            Content::Strings(s) => Ok(s.iter().map(|x| js_to_number(x) as f32).collect()),
        }
    };
    let to_i32 = |c: &Content<'_>| -> Result<Vec<i32>, VtkError> {
        match c {
            Content::Buffer(b) => le_i32(b),
            Content::Strings(s) => Ok(s.iter().map(|x| to_int32(js_to_number(x))).collect()),
        }
    };

    let txt = match ty {
        Some("Float32") => Some(Typed::F32(to_f32(&content)?)),
        Some("Int32") => Some(Typed::I32(to_i32(&content)?)),
        Some("Int64") => {
            let v = to_i32(&content)?;
            Some(Typed::I32(if format == Some("binary") {
                even_words(v)
            } else {
                v
            }))
        }
        _ => None,
    };
    if txt.as_ref().is_some_and(|t| t.len() > MAX_ELEMENTS) {
        return Err(VtkError::Limit);
    }
    Ok(txt)
}

/// `new Float32Array( n * components ).set( text, 0 )`.
fn float_array_set(
    n: f64,
    components: Option<&str>,
    text: Option<&Typed>,
    input_len: usize,
) -> Result<Vec<f32>, VtkError> {
    let len = to_index(n * js_to_number_opt(components))?;
    let text = text.ok_or(VtkError::Malformed("DataArray has no decoded text"))?;
    if text.len() > len {
        return Err(VtkError::Malformed(
            "DataArray longer than its declared size",
        ));
    }
    if len - text.len() > input_len {
        return Err(VtkError::Limit);
    }
    let mut out = text.to_f32();
    out.resize(len, 0.0);
    Ok(out)
}

/// Iteration count of the JS strip loops
/// `for ( k = 0, len1 = offset[ i ], len0 = 0; k < len1 - len0 - minus; k ++ ) { ...; if ( i > 0 ) len0 = offset[ i - 1 ]; }`.
fn strip_loop_count(len1: f64, prev: f64, later: bool, minus: f64) -> u64 {
    let first = len1 - minus;
    if first.is_nan() || first <= 0.0 {
        return 0;
    }
    if !later {
        return first.ceil() as u64;
    }
    let rest = len1 - prev - minus;
    if rest.is_nan() {
        1
    } else {
        rest.ceil().max(1.0) as u64
    }
}

fn offset_at(offsets: &[i32], i: i64) -> f64 {
    usize::try_from(i)
        .ok()
        .and_then(|k| offsets.get(k))
        .map_or(f64::NAN, |&v| f64::from(v))
}

/// `connectivity[ k ]` converted into a `Uint32Array` slot (undefined -> 0).
fn conn_value(conn: &[i32], k: u64, available: u64) -> u32 {
    if k >= available {
        return 0;
    }
    usize::try_from(k)
        .ok()
        .and_then(|k| conn.get(k))
        .map_or(0, |&v| v as u32)
}

fn write3(indices: &mut [u32], at: &mut usize, values: [u32; 3]) {
    for v in values {
        if let Some(slot) = indices.get_mut(*at) {
            *slot = v;
        }
        *at += 1;
    }
}

fn two_arrays(sect: &Section) -> Result<(Vec<i32>, Vec<i32>), VtkError> {
    let DataArrays::Many(arrays) = &sect.arrays else {
        return Err(VtkError::Malformed(
            "cell section needs connectivity and offsets DataArrays",
        ));
    };
    let get = |k: usize| -> Result<Vec<i32>, VtkError> {
        arrays
            .get(k)
            .and_then(|d| d.parsed.as_ref())
            .map(Typed::to_i32)
            .ok_or(VtkError::Malformed("cell DataArray has no decoded text"))
    };
    Ok((get(0)?, get(1)?))
}

fn xml_strips(conn: &[i32], offsets: &[i32], number_of_strips: f64) -> Result<Vec<u32>, VtkError> {
    let size = number_of_strips + conn.len() as f64;
    let mut indices = vec![0u32; to_index(3.0 * size - 9.0 * number_of_strips)?];
    let mut at = 0usize;
    let mut i = 0i64;
    while (i as f64) < number_of_strips {
        let len1 = offset_at(offsets, i);
        let prev = if i > 0 {
            offset_at(offsets, i - 1)
        } else {
            0.0
        };
        // `strip` holds connectivity[ 0 .. count ) (the JS never offsets it).
        let strip_len = strip_loop_count(len1, prev, i > 0, 0.0);
        let triangles = strip_loop_count(len1, prev, i > 0, 2.0);
        let mut j = 0u64;
        while j < triangles && at < indices.len() {
            let s = |k: u64| conn_value(conn, k, strip_len);
            if j % 2 == 1 {
                write3(&mut indices, &mut at, [s(j), s(j + 2), s(j + 1)]);
            } else {
                write3(&mut indices, &mut at, [s(j), s(j + 1), s(j + 2)]);
            }
            j += 1;
        }
        i += 1;
    }
    Ok(indices)
}

fn xml_polys(conn: &[i32], offsets: &[i32], number_of_polys: f64) -> Result<Vec<u32>, VtkError> {
    let size = number_of_polys + conn.len() as f64;
    let mut indices = vec![0u32; to_index(3.0 * size - 9.0 * number_of_polys)?];
    let mut at = 0usize;
    let mut connectivity_index = 0u64;
    let mut len0 = 0.0f64;
    let mut i = 0i64;
    while (i as f64) < number_of_polys {
        let len1 = offset_at(offsets, i);
        let diff = len1 - len0;
        let count = if diff > 0.0 { diff.ceil() as u64 } else { 0 };
        let base = connectivity_index;
        connectivity_index = connectivity_index.saturating_add(count);
        let poly = |k: u64| -> u32 {
            if k >= count {
                return 0;
            }
            base.checked_add(k)
                .and_then(|x| usize::try_from(x).ok())
                .and_then(|x| conn.get(x))
                .map_or(0, |&v| v as u32)
        };
        let mut j = 1u64;
        while (j as f64) < diff - 1.0 && at < indices.len() {
            write3(&mut indices, &mut at, [poly(0), poly(j), poly(j + 1)]);
            j += 1;
        }
        i += 1;
        len0 = offset_at(offsets, i - 1);
    }
    Ok(indices)
}

fn parse_xml(string_file: &str, input_len: usize) -> Result<BufferGeometryData, VtkError> {
    let doc = xml::parse(string_file)?;
    let root_attrs = jattrs(&doc);

    let poly_data = look(&doc, "PolyData");
    let piece_look = |pd: &Look<'_>| -> PieceLook {
        match pd {
            Look::One(p) => match look(p, "Piece") {
                Look::One(pc) => PieceLook::One(build_piece(pc)),
                Look::Many(_) => PieceLook::Many,
                Look::None => PieceLook::Missing,
            },
            _ => PieceLook::Missing,
        }
    };
    let mut piece = piece_look(&poly_data);

    let appended = look(&doc, "AppendedData");
    if !matches!(appended, Look::None) {
        let text = match &appended {
            Look::One(el) => jtext(el),
            _ => None,
        }
        .ok_or(VtkError::Malformed("AppendedData has no text"))?;
        let appended_data: Vec<u16> = text.encode_utf16().skip(1).collect();
        match &mut piece {
            PieceLook::Missing => return Err(VtkError::Malformed("PolyData has no Piece")),
            PieceLook::Many => {}
            PieceLook::One(p) => {
                let mut offsets: Vec<Option<String>> = Vec::new();
                for s in APPENDED_SECTIONS {
                    if let Some(sect) = p.sections.get(s) {
                        for da in sect.arrays.as_slice() {
                            offsets.push(attr(&da.attrs, "offset")?.map(str::to_owned));
                        }
                    }
                }
                let mut k = 0usize;
                for s in APPENDED_SECTIONS {
                    if let Some(sect) = p.sections.get_mut(s) {
                        for da in sect.arrays.as_mut_slice() {
                            let start = offsets
                                .get(k)
                                .and_then(|o| o.as_deref())
                                .map_or(0.0, js_to_number);
                            let end = offsets
                                .get(k + 1)
                                .and_then(|o| o.as_deref())
                                .map_or(f64::INFINITY, js_to_number);
                            da.text = Some(String::from_utf16_lossy(js_slice(
                                &appended_data,
                                start,
                                end,
                            )));
                            if let Some(a) = da.attrs.as_mut() {
                                a.insert("format".to_owned(), "binary".to_owned());
                            }
                            k += 1;
                        }
                    }
                }
            }
        }
    }

    if matches!(poly_data, Look::None) {
        return Err(VtkError::Unsupported("DATASET type"));
    }

    let root_attrs = root_attrs.ok_or(VtkError::Malformed("VTKFile has no attributes"))?;
    let compressed = root_attrs.contains_key("compressor");
    let num_bytes = match root_attrs.get("header_type").map(String::as_str) {
        Some("UInt64") => 8,
        Some("UInt32") => 4,
        _ => 0,
    };

    let mut points: Vec<f32> = Vec::new();
    let mut normals: Vec<f32> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    match &mut piece {
        PieceLook::Missing => return Err(VtkError::Malformed("PolyData has no Piece")),
        PieceLook::Many => {}
        PieceLook::One(p) => {
            for name in POLY_SECTIONS {
                let Some(sect) = p.sections.get_mut(name) else {
                    continue;
                };
                for da in sect.arrays.as_mut_slice() {
                    if da.text.as_deref().is_some_and(|t| !t.is_empty()) {
                        da.parsed = parse_data_array(da, compressed, num_bytes)?;
                    }
                }
                let sect = &*sect;
                match name {
                    "PointData" => {
                        let number_of_points =
                            js_parse_int_opt(attr(&p.attrs, "NumberOfPoints")?, true);
                        let normals_name = attr(&sect.attrs, "Normals")?;
                        if number_of_points > 0.0 {
                            for da in sect.arrays.as_slice() {
                                if normals_name == attr(&da.attrs, "Name")? {
                                    let components = attr(&da.attrs, "NumberOfComponents")?;
                                    normals = float_array_set(
                                        number_of_points,
                                        components,
                                        da.parsed.as_ref(),
                                        input_len,
                                    )?;
                                }
                            }
                        }
                    }
                    "Points" => {
                        let number_of_points =
                            js_parse_int_opt(attr(&p.attrs, "NumberOfPoints")?, true);
                        if number_of_points > 0.0 {
                            let DataArrays::One(da) = &sect.arrays else {
                                return Err(VtkError::Malformed(
                                    "Points needs exactly one DataArray",
                                ));
                            };
                            let components = attr(&da.attrs, "NumberOfComponents")?;
                            points = float_array_set(
                                number_of_points,
                                components,
                                da.parsed.as_ref(),
                                input_len,
                            )?;
                        }
                    }
                    "Strips" => {
                        let number_of_strips =
                            js_parse_int_opt(attr(&p.attrs, "NumberOfStrips")?, true);
                        if number_of_strips > 0.0 {
                            let (conn, offsets) = two_arrays(sect)?;
                            indices = xml_strips(&conn, &offsets, number_of_strips)?;
                        }
                    }
                    "Polys" => {
                        let number_of_polys =
                            js_parse_int_opt(attr(&p.attrs, "NumberOfPolys")?, true);
                        if number_of_polys > 0.0 {
                            let (conn, offsets) = two_arrays(sect)?;
                            indices = xml_polys(&conn, &offsets, number_of_polys)?;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let mut geometry = BufferGeometryData::new();
    geometry.set_index(Some(indices))?;
    let normal_matches = normals.len() == points.len();
    geometry.set_attribute("position", BufferAttribute::new(points, 3, false)?)?;
    if normal_matches {
        geometry.set_attribute("normal", BufferAttribute::new(normals, 3, false)?)?;
    }
    geometry.validate()?;
    Ok(geometry)
}
