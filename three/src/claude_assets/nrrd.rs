//! NRRD volume loader: source-level port of Three.js r188
//! `examples/jsm/loaders/NRRDLoader.js` (pinned commit
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391), producing a plain record that
//! mirrors the fields the loader sets on r188 `examples/jsm/misc/Volume.js`.
//!
//! Ported:
//! - `parse()`: header/body split at the first `\n\n`, latin-1 header decode
//!   (`_parseChars`), `parseHeader()` with the `/NRRD\d+/` magic test, `#`
//!   comments, `key: value` split (greedy, i.e. at the last `:` before any
//!   lone `\r`), JS `trim()`, and every `_fieldFunctions` entry: `type` (all
//!   accepted spellings, others rejected), `endian`, `encoding`, `dimension`
//!   (`dim`), `sizes`, `space`, `space origin` (kept as strings, as in JS),
//!   `space directions` (`vectors`, `/\(.*?\)/g` groups, `parseFloat`),
//!   `spacings`. Other keys (e.g. `kinds`, `content`, `space units`) are kept
//!   as raw strings in [`NrrdHeader::fields`], like `headerObject[field] = data`.
//! - The bz2/bzip2 rejection, default identity `vectors` scaled by non-NaN
//!   `spacings`.
//! - Body decoding: `gz*` via [`crate::claude_assets::archive::gunzip`]
//!   (`gunzipSync`), `ascii`/`text`/`txt`/`hex` via `parseDataAsText` (JS
//!   `parseInt(s, 10|16)` / `parseFloat` semantics and typed-array store
//!   conversions, length = product of all `sizes`, overflowing values dropped),
//!   `raw` copy, and the JS fallthrough for any other encoding (the typed array
//!   is built over the whole input buffer, header included, because JS takes
//!   `.buffer` of a subarray). Final `new __array(buffer)` for all 8 scalar
//!   types, with the JS RangeError when the byte length is not a multiple of
//!   the element size.
//! - `Volume.computeMinMax()` (NaN skipped, `Math.min`/`Math.max` signed-zero
//!   rules), `windowLow/windowHigh`, `dimensions`, `xLength/yLength/zLength`,
//!   `axisOrder` from the first non-zero component per axis (with JS sparse /
//!   negative-index behaviour), `spacing` (`Vector3.length()` of each vector),
//!   IJK-to-RAS `matrix` (`transitionMatrix` for left-posterior-superior and
//!   left-anterior-superior, times the space-directions matrix), `inverseMatrix`
//!   (three.js `Matrix4.invert`, zero matrix when det == 0),
//!   `IJKDimensions`/`RASDimensions`, `lowerThreshold`/`upperThreshold`,
//!   `segmentation` (`setSegmentation`).
//!
//! Not ported: `load()`/FileLoader/LoadingManager (use `parse` on bytes);
//! Volume methods (`getData`, `access`, `extractSlice`, `sliceList`, ...).
//!
//! Known deviations / notes for review:
//! - Matrices are `[f64; 16]` in three.js column-major `elements` order.
//! - JS `undefined` numbers (missing `sizes[k]`, short vectors, axes not found
//!   by `indexOf`) are represented as `f64::NAN`, which behaves the same in all
//!   the arithmetic the loader does.
//! - Endianness: like r188 (`_littleEndian = true` and a little-endian host),
//!   samples are always read little-endian; the `endian` header value is parsed
//!   and kept but, as in r188, never applied. `flipEndianness` is therefore a
//!   no-op in JS and has no Rust counterpart beyond the `LITTLE_ENDIAN` switch.
//! - Header keys that collide with JS internal properties (`isNrrd`, `vectors`,
//!   `__array`, `dim`, `space_origin`) or with `Object.prototype` members are
//!   stored in `fields` instead of overwriting the internal slot / calling the
//!   prototype function.
//! - JS errors (TypeError/RangeError on malformed input) become [`NrrdError`].
//! - Input bounds added: gzip output and the ASCII result array are limited to
//!   `archive::MAX_INFLATED` bytes.
use crate::claude_assets::archive::{gunzip, ArchiveError, MAX_INFLATED};
use std::collections::BTreeMap;
use std::fmt;

/// r188 `_littleEndian`; JS hosts are little-endian, so no flip ever happens.
const LITTLE_ENDIAN: bool = true;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NrrdError {
    /// No `\n\n` header terminator (JS: `null.split` TypeError).
    Truncated,
    /// `THREE.NRRDLoader: Not an NRRD file`.
    NotNrrd,
    /// `THREE.NRRDLoader: Unsupported NRRD data type: <type>`.
    UnsupportedType(String),
    Unsupported(&'static str),
    Malformed(&'static str),
    Limit,
    Archive(ArchiveError),
}
impl fmt::Display for NrrdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "NRRD error: header terminator not found"),
            Self::NotNrrd => write!(f, "THREE.NRRDLoader: Not an NRRD file"),
            Self::UnsupportedType(t) => {
                write!(f, "THREE.NRRDLoader: Unsupported NRRD data type: {t}")
            }
            Self::Unsupported(m) => write!(f, "THREE.NRRDLoader: {m} is not supported"),
            Self::Malformed(m) => write!(f, "NRRD error: malformed {m}"),
            Self::Limit => write!(f, "NRRD error: size limit exceeded"),
            Self::Archive(e) => write!(f, "NRRD error: {e}"),
        }
    }
}
impl std::error::Error for NrrdError {}
impl From<ArchiveError> for NrrdError {
    fn from(e: ArchiveError) -> Self {
        Self::Archive(e)
    }
}

/// The typed-array constructor chosen by the `type` field (`headerObject.__array`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrrdScalar {
    Uint8,
    Int8,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Float32,
    Float64,
}
impl NrrdScalar {
    /// `BYTES_PER_ELEMENT`.
    pub fn size(self) -> usize {
        match self {
            Self::Uint8 | Self::Int8 => 1,
            Self::Int16 | Self::Uint16 => 2,
            Self::Int32 | Self::Uint32 | Self::Float32 => 4,
            Self::Float64 => 8,
        }
    }
    fn is_float(self) -> bool {
        matches!(self, Self::Float32 | Self::Float64)
    }
}

/// Volume samples (`volume.data`), one variant per typed array.
#[derive(Clone, Debug, PartialEq)]
pub enum NrrdData {
    Uint8(Vec<u8>),
    Int8(Vec<i8>),
    Int16(Vec<i16>),
    Uint16(Vec<u16>),
    Int32(Vec<i32>),
    Uint32(Vec<u32>),
    Float32(Vec<f32>),
    Float64(Vec<f64>),
}
impl NrrdData {
    pub fn len(&self) -> usize {
        match self {
            Self::Uint8(v) => v.len(),
            Self::Int8(v) => v.len(),
            Self::Int16(v) => v.len(),
            Self::Uint16(v) => v.len(),
            Self::Int32(v) => v.len(),
            Self::Uint32(v) => v.len(),
            Self::Float32(v) => v.len(),
            Self::Float64(v) => v.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// `data[i]` as a JS number.
    pub fn get(&self, i: usize) -> Option<f64> {
        Some(match self {
            Self::Uint8(v) => f64::from(*v.get(i)?),
            Self::Int8(v) => f64::from(*v.get(i)?),
            Self::Int16(v) => f64::from(*v.get(i)?),
            Self::Uint16(v) => f64::from(*v.get(i)?),
            Self::Int32(v) => f64::from(*v.get(i)?),
            Self::Uint32(v) => f64::from(*v.get(i)?),
            Self::Float32(v) => f64::from(*v.get(i)?),
            Self::Float64(v) => *v.get(i)?,
        })
    }
    pub fn scalar(&self) -> NrrdScalar {
        match self {
            Self::Uint8(_) => NrrdScalar::Uint8,
            Self::Int8(_) => NrrdScalar::Int8,
            Self::Int16(_) => NrrdScalar::Int16,
            Self::Uint16(_) => NrrdScalar::Uint16,
            Self::Int32(_) => NrrdScalar::Int32,
            Self::Uint32(_) => NrrdScalar::Uint32,
            Self::Float32(_) => NrrdScalar::Float32,
            Self::Float64(_) => NrrdScalar::Float64,
        }
    }
}

/// Mirrors r188 `headerObject` after `parseHeader()`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct NrrdHeader {
    /// `isNrrd`: a line matched `/NRRD\d+/`.
    pub is_nrrd: bool,
    /// `type` as written.
    pub type_name: Option<String>,
    /// `__array`.
    pub array: Option<NrrdScalar>,
    pub endian: Option<String>,
    pub encoding: Option<String>,
    /// `dim` (`parseInt(dimension, 10)`).
    pub dim: Option<f64>,
    /// `sizes` (`parseInt` of each whitespace token; NaN kept).
    pub sizes: Option<Vec<f64>>,
    pub space: Option<String>,
    /// `space_origin`: the comma-separated strings inside the first `( )`, unparsed as in JS.
    pub space_origin: Option<Vec<String>>,
    /// `vectors` (space directions, or the default identity scaled by `spacings`).
    pub vectors: Vec<Vec<f64>>,
    /// `spacings` (`parseFloat` of each token; NaN kept).
    pub spacings: Option<Vec<f64>>,
    /// Every other `key: value` line (e.g. `kinds`, `content`), raw trimmed value.
    pub fields: BTreeMap<String, String>,
}
impl NrrdHeader {
    /// Raw value of a non-special header field, e.g. `field("kinds")`.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrrdAxis {
    X,
    Y,
    Z,
}

/// Mirrors the r188 `Volume` fields NRRDLoader sets (plus constructor defaults
/// it leaves untouched: `offset`).
#[derive(Clone, Debug, PartialEq)]
pub struct NrrdVolume {
    pub header: NrrdHeader,
    pub segmentation: bool,
    pub data: NrrdData,
    /// `computeMinMax()` results (`this.min`, `this.max`).
    pub min: f64,
    pub max: f64,
    pub window_low: f64,
    pub window_high: f64,
    /// `[sizes[0], sizes[1], sizes[2]]`; NaN for JS `undefined`.
    pub dimensions: [f64; 3],
    pub x_length: f64,
    pub y_length: f64,
    pub z_length: f64,
    /// `axisOrder` as a JS array; `None` is a hole. Negative JS indices (axis
    /// not found) are non-index properties in JS and are dropped here.
    pub axis_order: Vec<Option<NrrdAxis>>,
    pub spacing: [f64; 3],
    /// Volume constructor default, not set by the loader.
    pub offset: [f64; 3],
    /// IJK-to-RAS `Matrix4.elements` (column-major).
    pub matrix: [f64; 16],
    /// RAS-to-IJK `Matrix4.elements` (column-major).
    pub inverse_matrix: [f64; 16],
    /// `RASDimensions`; NaN for JS `undefined`.
    pub ras_dimensions: [f64; 3],
    pub lower_threshold: f64,
    pub upper_threshold: f64,
}

/// r188 `NRRDLoader`. Only `parse` from bytes; no URL loading.
#[derive(Clone, Debug, Default)]
pub struct NRRDLoader {
    segmentation: bool,
}

impl NRRDLoader {
    pub fn new() -> Self {
        Self::default()
    }

    /// `setSegmentation`.
    pub fn set_segmentation(&mut self, segmentation: bool) -> &mut Self {
        self.segmentation = segmentation;
        self
    }

    /// `parse(data)`.
    pub fn parse(&self, data: &[u8]) -> Result<NrrdVolume, NrrdError> {
        // find the two line breaks in a row
        let mut header_end = None;
        for i in 1..data.len() {
            if data[i - 1] == 10 && data[i] == 10 {
                header_end = Some(i);
                break;
            }
        }
        let i = header_end.ok_or(NrrdError::Truncated)?;
        let header_text = parse_chars(data, 0, i - 1);
        let data_start = i + 1;
        let header = parse_header(&header_text)?;

        let body = data.get(data_start..).unwrap_or(&[]);
        let encoding = header
            .encoding
            .clone()
            .ok_or(NrrdError::Malformed("missing encoding"))?;
        let samples = if encoding.chars().take(2).eq("gz".chars()) {
            let bytes = gunzip(body, MAX_INFLATED)?;
            typed_from_bytes(header.array, &bytes)?
        } else if matches!(encoding.as_str(), "ascii" | "text" | "txt" | "hex") {
            parse_data_as_text(&header, body)?
        } else if encoding == "raw" {
            typed_from_bytes(header.array, body)?
        } else {
            // JS: `_data` stays a subarray and `.buffer` is the whole input.
            typed_from_bytes(header.array, data)?
        };

        // computeMinMax
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        for k in 0..samples.len() {
            let value = samples.get(k).unwrap_or(f64::NAN);
            if !value.is_nan() {
                min = js_min(min, value);
                max = js_max(max, value);
            }
        }

        let size = |k: usize| {
            header
                .sizes
                .as_ref()
                .and_then(|s| s.get(k).copied())
                .unwrap_or(f64::NAN)
        };
        let dimensions = [size(0), size(1), size(2)];
        let (x_length, y_length, z_length) = (dimensions[0], dimensions[1], dimensions[2]);

        // axis order from the space-directions matrix (vectors is always set by parseHeader)
        let vectors = &header.vectors;
        let find = |c: usize| {
            vectors
                .iter()
                .position(|v| v.get(c).is_none_or(|&x| x != 0.0))
        };
        let (xi, yi, zi) = (find(0), find(1), find(2));
        let axis_order: Vec<Option<NrrdAxis>> = if xi != yi && xi != zi && yi != zi {
            let mut order = Vec::new();
            for (idx, axis) in [(xi, NrrdAxis::X), (yi, NrrdAxis::Y), (zi, NrrdAxis::Z)] {
                if let Some(idx) = idx {
                    if order.len() <= idx {
                        order.resize(idx + 1, None);
                    }
                    order[idx] = Some(axis);
                }
            }
            order
        } else {
            vec![Some(NrrdAxis::X), Some(NrrdAxis::Y), Some(NrrdAxis::Z)]
        };

        // spacing (JS: Vector3.fromArray(undefined) throws for missing vectors)
        let vec3 = |k: usize| -> Result<[f64; 3], NrrdError> {
            let v = vectors.get(k).ok_or(NrrdError::Malformed(
                "space directions: fewer than 3 vectors",
            ))?;
            Ok([0, 1, 2].map(|j| v.get(j).copied().unwrap_or(f64::NAN)))
        };
        let (v0, v1, v2) = (vec3(0)?, vec3(1)?, vec3(2)?);
        let len = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        let spacing = [len(v0), len(v1), len(v2)];

        // IJK-to-RAS
        let transition = match header.space.as_deref() {
            Some("left-posterior-superior") => set_rows([
                -1., 0., 0., 0., 0., -1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
            ]),
            Some("left-anterior-superior") => set_rows([
                -1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
            ]),
            _ => IDENTITY,
        };
        let ijk_to_transition = set_rows([
            v0[0], v1[0], v2[0], 0., v0[1], v1[1], v2[1], 0., v0[2], v1[2], v2[2], 0., 0., 0., 0.,
            1.,
        ]);
        let matrix = multiply(&transition, &ijk_to_transition);
        let inverse_matrix = invert(&matrix);

        let ijk = [
            (x_length * spacing[0]).floor(),
            (y_length * spacing[1]).floor(),
            (z_length * spacing[2]).floor(),
        ];
        let ras_dimensions = [NrrdAxis::X, NrrdAxis::Y, NrrdAxis::Z].map(|axis| {
            axis_order
                .iter()
                .position(|a| *a == Some(axis))
                .and_then(|p| ijk.get(p).copied())
                .unwrap_or(f64::NAN)
        });

        Ok(NrrdVolume {
            header,
            segmentation: self.segmentation,
            data: samples,
            min,
            max,
            window_low: min,
            window_high: max,
            dimensions,
            x_length,
            y_length,
            z_length,
            axis_order,
            spacing,
            offset: [0.0; 3],
            matrix,
            inverse_matrix,
            ras_dimensions,
            // Volume defaults are -Infinity / Infinity, so both are replaced.
            lower_threshold: min,
            upper_threshold: max,
        })
    }
}

/// `_parseChars`: one `String.fromCharCode` per byte (latin-1).
fn parse_chars(array: &[u8], start: usize, end: usize) -> String {
    array
        .get(start..end.min(array.len()))
        .unwrap_or(&[])
        .iter()
        .map(|&b| char::from(b))
        .collect()
}

fn parse_header(text: &str) -> Result<NrrdHeader, NrrdError> {
    let mut h = NrrdHeader::default();
    let mut vectors: Option<Vec<Vec<f64>>> = None;
    for raw in text.split('\n') {
        let l = raw.strip_suffix('\r').unwrap_or(raw);
        if has_nrrd_magic(l) {
            h.is_nrrd = true;
        } else if !l.starts_with('#') {
            // /^(.*):(.*)/ — `.` stops at '\r'; greedy first group takes the last ':'
            let seg = l.split('\r').next().unwrap_or("");
            let Some(colon) = seg.rfind(':') else {
                continue;
            };
            let field = js_trim(&seg[..colon]);
            let data = js_trim(&seg[colon + 1..]);
            match field {
                "type" => {
                    h.array = Some(match data {
                        "uchar" | "unsigned char" | "uint8" | "uint8_t" => NrrdScalar::Uint8,
                        "signed char" | "int8" | "int8_t" => NrrdScalar::Int8,
                        "short" | "short int" | "signed short" | "signed short int" | "int16"
                        | "int16_t" => NrrdScalar::Int16,
                        "ushort" | "unsigned short" | "unsigned short int" | "uint16"
                        | "uint16_t" => NrrdScalar::Uint16,
                        "int" | "signed int" | "int32" | "int32_t" => NrrdScalar::Int32,
                        "uint" | "unsigned int" | "uint32" | "uint32_t" => NrrdScalar::Uint32,
                        "float" => NrrdScalar::Float32,
                        "double" => NrrdScalar::Float64,
                        _ => {
                            return Err(NrrdError::UnsupportedType(data.chars().take(64).collect()))
                        }
                    });
                    h.type_name = Some(data.to_string());
                }
                "endian" => h.endian = Some(data.to_string()),
                "encoding" => h.encoding = Some(data.to_string()),
                "dimension" => h.dim = Some(js_parse_int(data, 10)),
                "sizes" => {
                    h.sizes = Some(
                        js_split_ws(data)
                            .into_iter()
                            .map(|s| js_parse_int(s, 10))
                            .collect(),
                    )
                }
                "space" => h.space = Some(data.to_string()),
                "space origin" => {
                    let inner = data
                        .split('(')
                        .nth(1)
                        .ok_or(NrrdError::Malformed("space origin"))?;
                    let inner = inner.split(')').next().unwrap_or("");
                    h.space_origin = Some(inner.split(',').map(str::to_string).collect());
                }
                "space directions" => {
                    let parts = paren_groups(data);
                    if parts.is_empty() {
                        // JS: `null.length` TypeError
                        return Err(NrrdError::Malformed("space directions"));
                    }
                    vectors = Some(
                        parts
                            .into_iter()
                            .map(|v| v.split(',').map(js_parse_float).collect())
                            .collect(),
                    );
                }
                "spacings" => {
                    h.spacings = Some(js_split_ws(data).into_iter().map(js_parse_float).collect())
                }
                _ => {
                    h.fields.insert(field.to_string(), data.to_string());
                }
            }
        }
    }
    if !h.is_nrrd {
        return Err(NrrdError::NotNrrd);
    }
    if matches!(h.encoding.as_deref(), Some("bz2" | "bzip2")) {
        return Err(NrrdError::Unsupported("Bzip"));
    }
    h.vectors = match vectors {
        Some(v) => v,
        None => {
            // no space direction: identity, scaled by spacings if defined
            let mut v = vec![
                vec![1.0, 0.0, 0.0],
                vec![0.0, 1.0, 0.0],
                vec![0.0, 0.0, 1.0],
            ];
            if let Some(sp) = &h.spacings {
                for (i, row) in v.iter_mut().enumerate() {
                    if let Some(&s) = sp.get(i) {
                        if !s.is_nan() {
                            for x in row.iter_mut() {
                                *x *= s;
                            }
                        }
                    }
                }
            }
            v
        }
    };
    Ok(h)
}

/// `/NRRD\d+/` anywhere in the line.
fn has_nrrd_magic(l: &str) -> bool {
    l.match_indices("NRRD")
        .any(|(i, _)| l.as_bytes().get(i + 4).is_some_and(u8::is_ascii_digit))
}

/// `data.match(/\(.*?\)/g)` with the surrounding parentheses removed (`v.slice(1, -1)`).
fn paren_groups(data: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = data;
    let mut base = 0usize;
    while let Some(open) = rest.find('(') {
        let after = &rest[open + 1..];
        match after.find(')') {
            Some(close) => {
                out.push(&data[base + open + 1..base + open + 1 + close]);
                let consumed = open + 1 + close + 1;
                base += consumed;
                rest = &rest[consumed..];
            }
            None => break,
        }
    }
    out
}

/// `parseDataAsText`.
fn parse_data_as_text(h: &NrrdHeader, data: &[u8]) -> Result<NrrdData, NrrdError> {
    let sizes = h
        .sizes
        .as_ref()
        .ok_or(NrrdError::Malformed("missing sizes"))?;
    let product = sizes.iter().fold(1.0f64, |p, &c| p * c);
    let array = h.array.ok_or(NrrdError::Malformed("missing type"))?;
    // new TypedArray(length): ToIndex
    let length = if product.is_nan() || product == 0.0 {
        0usize
    } else if product < 0.0 {
        return Err(NrrdError::Malformed("sizes (negative length)"));
    } else if !product.is_finite() || product * array.size() as f64 > MAX_INFLATED as f64 {
        return Err(NrrdError::Limit);
    } else {
        product as usize
    };
    let base = if h.encoding.as_deref() == Some("hex") {
        16
    } else {
        10
    };
    let float = array.is_float();
    let mut values: Vec<f64> = Vec::with_capacity(length.min(data.len() / 2 + 1));
    let mut push = |token: &str| {
        // typed arrays ignore out-of-range writes
        if values.len() < length {
            values.push(if float {
                js_parse_float(token)
            } else {
                js_parse_int(token, base)
            });
        }
    };
    let mut number = String::new();
    for &value in data {
        if !(9..=13).contains(&value) && value != 32 {
            number.push(char::from(value));
        } else {
            if !number.is_empty() {
                push(&number);
            }
            number.clear();
        }
    }
    if !number.is_empty() {
        push(&number);
    }
    values.resize(length, 0.0);
    Ok(match array {
        NrrdScalar::Uint8 => NrrdData::Uint8(
            values
                .iter()
                .map(|&v| js_to_int(v, 8, false) as u8)
                .collect(),
        ),
        NrrdScalar::Int8 => NrrdData::Int8(
            values
                .iter()
                .map(|&v| js_to_int(v, 8, true) as i8)
                .collect(),
        ),
        NrrdScalar::Int16 => NrrdData::Int16(
            values
                .iter()
                .map(|&v| js_to_int(v, 16, true) as i16)
                .collect(),
        ),
        NrrdScalar::Uint16 => NrrdData::Uint16(
            values
                .iter()
                .map(|&v| js_to_int(v, 16, false) as u16)
                .collect(),
        ),
        NrrdScalar::Int32 => NrrdData::Int32(
            values
                .iter()
                .map(|&v| js_to_int(v, 32, true) as i32)
                .collect(),
        ),
        NrrdScalar::Uint32 => NrrdData::Uint32(
            values
                .iter()
                .map(|&v| js_to_int(v, 32, false) as u32)
                .collect(),
        ),
        NrrdScalar::Float32 => NrrdData::Float32(values.iter().map(|&v| v as f32).collect()),
        NrrdScalar::Float64 => NrrdData::Float64(values),
    })
}

/// `new headerObject.__array( buffer )`.
fn typed_from_bytes(array: Option<NrrdScalar>, bytes: &[u8]) -> Result<NrrdData, NrrdError> {
    let array = array.ok_or(NrrdError::Malformed("missing type"))?;
    if !bytes.len().is_multiple_of(array.size()) {
        // JS RangeError: byte length should be a multiple of BYTES_PER_ELEMENT
        return Err(NrrdError::Malformed(
            "data length not a multiple of the element size",
        ));
    }
    macro_rules! typed {
        ($ty:ty, $n:expr) => {
            bytes
                .chunks_exact($n)
                .map(|c| {
                    let mut b = [0u8; $n];
                    b.copy_from_slice(c);
                    if LITTLE_ENDIAN {
                        <$ty>::from_le_bytes(b)
                    } else {
                        <$ty>::from_be_bytes(b)
                    }
                })
                .collect()
        };
    }
    Ok(match array {
        NrrdScalar::Uint8 => NrrdData::Uint8(bytes.to_vec()),
        NrrdScalar::Int8 => NrrdData::Int8(bytes.iter().map(|&b| b as i8).collect()),
        NrrdScalar::Int16 => NrrdData::Int16(typed!(i16, 2)),
        NrrdScalar::Uint16 => NrrdData::Uint16(typed!(u16, 2)),
        NrrdScalar::Int32 => NrrdData::Int32(typed!(i32, 4)),
        NrrdScalar::Uint32 => NrrdData::Uint32(typed!(u32, 4)),
        NrrdScalar::Float32 => NrrdData::Float32(typed!(f32, 4)),
        NrrdScalar::Float64 => NrrdData::Float64(typed!(f64, 8)),
    })
}

// ---- JS number helpers -------------------------------------------------------

/// JS WhiteSpace + LineTerminator (used by `trim`, `\s`, `parseInt`/`parseFloat`).
fn js_ws(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | '\u{b}'
            | '\u{c}'
            | '\r'
            | ' '
            | '\u{a0}'
            | '\u{feff}'
            | '\u{1680}'
            | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(js_ws)
}

/// `s.split(/\s+/)`.
fn js_split_ws(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut in_ws = false;
    for (i, c) in s.char_indices() {
        if js_ws(c) {
            if !in_ws {
                out.push(&s[start..i]);
                in_ws = true;
            }
            start = i + c.len_utf8();
        } else {
            in_ws = false;
        }
    }
    out.push(&s[start..]);
    out
}

/// `parseInt(s, radix)` for radix 10 or 16.
fn js_parse_int(s: &str, radix: u32) -> f64 {
    let mut s = s.trim_start_matches(js_ws);
    let mut negative = false;
    if let Some(r) = s.strip_prefix('-') {
        negative = true;
        s = r;
    } else if let Some(r) = s.strip_prefix('+') {
        s = r;
    }
    if radix == 16 {
        if let Some(r) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            s = r;
        }
    }
    let end = s.find(|c: char| !c.is_digit(radix)).unwrap_or(s.len());
    let digits = &s[..end];
    if digits.is_empty() {
        return f64::NAN;
    }
    let value = if radix == 10 {
        digits.parse::<f64>().unwrap_or(f64::NAN)
    } else {
        digits.chars().fold(0.0f64, |v, c| {
            v * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
        })
    };
    if negative {
        -value
    } else {
        value
    }
}

/// `parseFloat(s)`: longest StrDecimalLiteral prefix.
fn js_parse_float(s: &str) -> f64 {
    let s = s.trim_start_matches(js_ws);
    let b = s.as_bytes();
    let mut i = 0usize;
    if matches!(b.first(), Some(b'+' | b'-')) {
        i = 1;
    }
    if s[i..].starts_with("Infinity") {
        return if b.first() == Some(&b'-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let digits = |mut k: usize| {
        while b.get(k).is_some_and(u8::is_ascii_digit) {
            k += 1;
        }
        k
    };
    let int_end = digits(i);
    let mut end = int_end;
    let mut any = int_end > i;
    if b.get(end) == Some(&b'.') {
        let frac_end = digits(end + 1);
        if frac_end > end + 1 {
            any = true;
        }
        if any {
            end = frac_end;
        }
    }
    if !any {
        return f64::NAN;
    }
    if matches!(b.get(end), Some(b'e' | b'E')) {
        let mut k = end + 1;
        if matches!(b.get(k), Some(b'+' | b'-')) {
            k += 1;
        }
        let exp_end = digits(k);
        if exp_end > k {
            end = exp_end;
        }
    }
    s[..end].parse::<f64>().unwrap_or(f64::NAN)
}

/// ECMAScript ToInt8/ToUint8/.../ToUint32 as used by typed-array stores.
fn js_to_int(v: f64, bits: i32, signed: bool) -> i64 {
    if !v.is_finite() {
        return 0;
    }
    let modulus = 2f64.powi(bits);
    let mut m = v.trunc().rem_euclid(modulus);
    if signed && m >= modulus / 2.0 {
        m -= modulus;
    }
    m as i64
}

/// `Math.min` for non-NaN operands (−0 < +0).
fn js_min(a: f64, b: f64) -> f64 {
    if a == b {
        if a.is_sign_negative() {
            a
        } else {
            b
        }
    } else if a < b {
        a
    } else {
        b
    }
}

/// `Math.max` for non-NaN operands (+0 > −0).
fn js_max(a: f64, b: f64) -> f64 {
    if a == b {
        if a.is_sign_positive() {
            a
        } else {
            b
        }
    } else if a > b {
        a
    } else {
        b
    }
}

// ---- Matrix4 (three.js column-major elements, f64) ----------------------------

const IDENTITY: [f64; 16] = [
    1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
];

/// `Matrix4.set(n11, n12, ..., n44)`: row-major arguments to column-major elements.
fn set_rows(n: [f64; 16]) -> [f64; 16] {
    let mut te = [0.0; 16];
    for r in 0..4 {
        for c in 0..4 {
            te[c * 4 + r] = n[r * 4 + c];
        }
    }
    te
}

/// `Matrix4.multiplyMatrices(a, b)`.
fn multiply(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let mut te = [0.0; 16];
    for r in 0..4 {
        for c in 0..4 {
            te[c * 4 + r] = a[r] * b[c * 4]
                + a[4 + r] * b[c * 4 + 1]
                + a[8 + r] * b[c * 4 + 2]
                + a[12 + r] * b[c * 4 + 3];
        }
    }
    te
}

/// `Matrix4.invert()` (three.js cofactor formula; zero matrix when det === 0).
fn invert(te: &[f64; 16]) -> [f64; 16] {
    let (n11, n21, n31, n41) = (te[0], te[1], te[2], te[3]);
    let (n12, n22, n32, n42) = (te[4], te[5], te[6], te[7]);
    let (n13, n23, n33, n43) = (te[8], te[9], te[10], te[11]);
    let (n14, n24, n34, n44) = (te[12], te[13], te[14], te[15]);

    let t11 =
        n23 * n34 * n42 - n24 * n33 * n42 + n24 * n32 * n43 - n22 * n34 * n43 - n23 * n32 * n44
            + n22 * n33 * n44;
    let t12 =
        n14 * n33 * n42 - n13 * n34 * n42 - n14 * n32 * n43 + n12 * n34 * n43 + n13 * n32 * n44
            - n12 * n33 * n44;
    let t13 =
        n13 * n24 * n42 - n14 * n23 * n42 + n14 * n22 * n43 - n12 * n24 * n43 - n13 * n22 * n44
            + n12 * n23 * n44;
    let t14 =
        n14 * n23 * n32 - n13 * n24 * n32 - n14 * n22 * n33 + n12 * n24 * n33 + n13 * n22 * n34
            - n12 * n23 * n34;

    let det = n11 * t11 + n21 * t12 + n31 * t13 + n41 * t14;
    if det == 0.0 {
        return [0.0; 16];
    }
    let d = 1.0 / det;
    [
        t11 * d,
        (n24 * n33 * n41 - n23 * n34 * n41 - n24 * n31 * n43 + n21 * n34 * n43 + n23 * n31 * n44
            - n21 * n33 * n44)
            * d,
        (n22 * n34 * n41 - n24 * n32 * n41 + n24 * n31 * n42 - n21 * n34 * n42 - n22 * n31 * n44
            + n21 * n32 * n44)
            * d,
        (n23 * n32 * n41 - n22 * n33 * n41 - n23 * n31 * n42 + n21 * n33 * n42 + n22 * n31 * n43
            - n21 * n32 * n43)
            * d,
        t12 * d,
        (n13 * n34 * n41 - n14 * n33 * n41 + n14 * n31 * n43 - n11 * n34 * n43 - n13 * n31 * n44
            + n11 * n33 * n44)
            * d,
        (n14 * n32 * n41 - n12 * n34 * n41 - n14 * n31 * n42 + n11 * n34 * n42 + n12 * n31 * n44
            - n11 * n32 * n44)
            * d,
        (n12 * n33 * n41 - n13 * n32 * n41 + n13 * n31 * n42 - n11 * n33 * n42 - n12 * n31 * n43
            + n11 * n32 * n43)
            * d,
        t13 * d,
        (n14 * n23 * n41 - n13 * n24 * n41 - n14 * n21 * n43 + n11 * n24 * n43 + n13 * n21 * n44
            - n11 * n23 * n44)
            * d,
        (n12 * n24 * n41 - n14 * n22 * n41 + n14 * n21 * n42 - n11 * n24 * n42 - n12 * n21 * n44
            + n11 * n22 * n44)
            * d,
        (n13 * n22 * n41 - n12 * n23 * n41 - n13 * n21 * n42 + n11 * n23 * n42 + n12 * n21 * n43
            - n11 * n22 * n43)
            * d,
        t14 * d,
        (n13 * n24 * n31 - n14 * n23 * n31 + n14 * n21 * n33 - n11 * n24 * n33 - n13 * n21 * n34
            + n11 * n23 * n34)
            * d,
        (n14 * n22 * n31 - n12 * n24 * n31 - n14 * n21 * n32 + n11 * n24 * n32 + n12 * n21 * n34
            - n11 * n22 * n34)
            * d,
        (n12 * n23 * n31 - n13 * n22 * n31 + n13 * n21 * n32 - n11 * n23 * n32 - n12 * n21 * n33
            + n11 * n22 * n33)
            * d,
    ]
}
