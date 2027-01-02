//! Port of r188 `examples/jsm/loaders/usd/USDCParser.js`: crate bootstrap,
//! table of contents, TOKENS / STRINGS / FIELDS / FIELDSETS / PATHS / SPECS
//! sections (pre-0.4 uncompressed and 0.4+ compressed layouts), the
//! TfFastCompression LZ4 block decoder, the USD integer coding decoder,
//! `ValueRep` decoding (inlined, scalar, array, compressed array, time
//! samples) and `_getFieldsForSpec`.
use std::collections::HashMap;

use super::value::{LayerData, OrderedMap, Spec, UsdValue};
use super::UsdError;
use crate::claude_assets::archive::MAX_INFLATED;

const MAX_INTS: u64 = 1 << 26;
const MAX_VALUE_DEPTH: usize = 64;
const MAX_PATH_WORK: u64 = 64_000_000;

mod ty {
    pub const INVALID: u32 = 0;
    pub const BOOL: u32 = 1;
    pub const UCHAR: u32 = 2;
    pub const INT: u32 = 3;
    pub const UINT: u32 = 4;
    pub const INT64: u32 = 5;
    pub const UINT64: u32 = 6;
    pub const HALF: u32 = 7;
    pub const FLOAT: u32 = 8;
    pub const DOUBLE: u32 = 9;
    pub const STRING: u32 = 10;
    pub const TOKEN: u32 = 11;
    pub const ASSET_PATH: u32 = 12;
    pub const MATRIX2D: u32 = 13;
    pub const MATRIX3D: u32 = 14;
    pub const MATRIX4D: u32 = 15;
    pub const QUATD: u32 = 16;
    pub const QUATF: u32 = 17;
    pub const QUATH: u32 = 18;
    pub const VEC2D: u32 = 19;
    pub const VEC2F: u32 = 20;
    pub const VEC2H: u32 = 21;
    pub const VEC2I: u32 = 22;
    pub const VEC3D: u32 = 23;
    pub const VEC3F: u32 = 24;
    pub const VEC3H: u32 = 25;
    pub const VEC3I: u32 = 26;
    pub const VEC4D: u32 = 27;
    pub const VEC4F: u32 = 28;
    pub const VEC4H: u32 = 29;
    pub const VEC4I: u32 = 30;
    pub const DICTIONARY: u32 = 31;
    pub const TOKEN_LIST_OP: u32 = 32;
    pub const STRING_LIST_OP: u32 = 33;
    pub const PATH_LIST_OP: u32 = 34;
    pub const INT_LIST_OP: u32 = 36;
    pub const INT64_LIST_OP: u32 = 37;
    pub const UINT_LIST_OP: u32 = 38;
    pub const UINT64_LIST_OP: u32 = 39;
    pub const PATH_VECTOR: u32 = 40;
    pub const TOKEN_VECTOR: u32 = 41;
    pub const SPECIFIER: u32 = 42;
    pub const PERMISSION: u32 = 43;
    pub const VARIABILITY: u32 = 44;
    pub const VARIANT_SELECTION_MAP: u32 = 45;
    pub const TIME_SAMPLES: u32 = 46;
    pub const DOUBLE_VECTOR: u32 = 48;
}

const FIELD_SET_TERMINATOR: i64 = 0xFFFF_FFFF;
const FLOAT_COMPRESSION_INT: i8 = 0x69;
const FLOAT_COMPRESSION_LUT: i8 = 0x74;

// ============================================================================
// LZ4 (TfFastCompression) and integer decoding
// ============================================================================

/// `lz4DecompressBlock`. Out-of-range input bytes behave like the JS
/// `undefined` reads (0 in bit operations, NaN in length sums).
fn lz4_decompress_block(
    input: &[u8],
    mut in_off: i64,
    in_end: i64,
    output: &mut [u8],
    mut out_off: i64,
    out_end: i64,
) -> i64 {
    let get =
        |i: i64| -> Option<u8> { usize::try_from(i).ok().and_then(|i| input.get(i).copied()) };
    let out_len = output.len() as i64;
    while in_off < in_end {
        let token = i64::from(get(in_off).unwrap_or(0));
        in_off += 1;
        if in_off > in_end {
            break;
        }
        // None stands for NaN.
        let mut literal: Option<i64> = Some(token >> 4);
        if literal == Some(15) {
            loop {
                if in_off >= in_end {
                    break;
                }
                let b = get(in_off);
                in_off += 1;
                literal = match (literal, b) {
                    (Some(l), Some(b)) => Some(l + i64::from(b)),
                    _ => None,
                };
                if !(b == Some(255) && in_off < in_end) {
                    break;
                }
            }
        }
        if let Some(mut lit) = literal.filter(|&l| l > 0) {
            if in_off + lit > in_end {
                lit = in_end - in_off;
            }
            for _ in 0..lit.max(0) {
                if out_off >= out_end {
                    break;
                }
                let v = get(in_off).unwrap_or(0);
                if (0..out_len).contains(&out_off) {
                    output[out_off as usize] = v;
                }
                out_off += 1;
                in_off += 1;
            }
        }
        if in_off >= in_end {
            break;
        }
        if in_off + 2 > in_end {
            break;
        }
        let match_offset =
            i64::from(get(in_off).unwrap_or(0)) | (i64::from(get(in_off + 1).unwrap_or(0)) << 8);
        in_off += 2;
        if match_offset == 0 {
            break;
        }
        let mut match_len: Option<i64> = Some((token & 0x0f) + 4);
        if match_len == Some(19) {
            loop {
                if in_off >= in_end {
                    break;
                }
                let b = get(in_off);
                in_off += 1;
                match_len = match (match_len, b) {
                    (Some(l), Some(b)) => Some(l + i64::from(b)),
                    _ => None,
                };
                if !(b == Some(255) && in_off < in_end) {
                    break;
                }
            }
        }
        let match_pos = out_off - match_offset;
        if match_pos < 0 {
            break;
        }
        if let Some(ml) = match_len {
            for i in 0..ml.max(0) {
                if out_off >= out_end {
                    break;
                }
                let src = match_pos + i;
                let v = if (0..out_len).contains(&src) {
                    output[src as usize]
                } else {
                    0
                };
                if (0..out_len).contains(&out_off) {
                    output[out_off as usize] = v;
                }
                out_off += 1;
            }
        }
    }
    out_off
}

/// `decompressLZ4(input, uncompressedSize)` (TfFastCompression chunks).
pub fn decompress_lz4(input: &[u8], uncompressed_size: u64) -> Result<Vec<u8>, UsdError> {
    if uncompressed_size > MAX_INFLATED as u64 {
        return Err(UsdError::Limit);
    }
    let size = uncompressed_size as usize;
    let mut output = vec![0u8; size];
    match input.first() {
        // `undefined === 0` is false and the chunk loop does not run.
        None => {}
        Some(0) => {
            lz4_decompress_block(input, 1, input.len() as i64, &mut output, 0, size as i64);
        }
        Some(&num_chunks) => {
            let get = |i: usize| u32::from(input.get(i).copied().unwrap_or(0));
            let mut header = 1usize;
            let mut sizes = Vec::with_capacity(usize::from(num_chunks));
            for _ in 0..num_chunks {
                sizes.push(
                    get(header)
                        | (get(header + 1) << 8)
                        | (get(header + 2) << 16)
                        | (get(header + 3) << 24),
                );
                header += 4;
            }
            let mut in_off = header as i64;
            let mut out_off = 0i64;
            for chunk in sizes {
                let chunk = i64::from(chunk);
                let out_size = 65_536i64.min(size as i64 - out_off);
                lz4_decompress_block(
                    input,
                    in_off,
                    in_off + chunk,
                    &mut output,
                    out_off,
                    out_off + out_size,
                );
                in_off += chunk;
                out_off += out_size;
            }
        }
    }
    Ok(output)
}

/// `decompressIntegers32(compressedData, numInts)`.
pub fn decompress_integers32(compressed: &[u8], num_ints: u64) -> Result<Vec<i32>, UsdError> {
    if num_ints > MAX_INTS {
        return Err(UsdError::Limit);
    }
    let n = num_ints as usize;
    let encoded_size = n * 4 + ((n * 2 + 7) >> 3) + 4;
    let encoded = decompress_lz4(compressed, encoded_size as u64)?;
    decode_integers32(&encoded, n)
}

fn decode_integers32(data: &[u8], n: usize) -> Result<Vec<i32>, UsdError> {
    let rd = |at: usize, len: usize| -> Result<&[u8], UsdError> {
        data.get(at..at + len).ok_or(UsdError::Truncated)
    };
    let c = rd(0, 4)?;
    let common = i64::from(i32::from_le_bytes([c[0], c[1], c[2], c[3]]));
    let num_codes_bytes = (n * 2 + 7) >> 3;
    let mut codes = 4usize;
    let mut vints = 4 + num_codes_bytes;
    let mut result = Vec::with_capacity(n);
    let mut prev: i64 = 0;
    let mut i = 0usize;
    while i < n {
        let code_byte = *data.get(codes).ok_or(UsdError::Truncated)?;
        codes += 1;
        let mut j = 0;
        while j < 4 && i < n {
            let code = (code_byte >> (j * 2)) & 3;
            let delta = match code {
                0 => common,
                1 => {
                    let b = rd(vints, 1)?;
                    vints += 1;
                    i64::from(b[0] as i8)
                }
                2 => {
                    let b = rd(vints, 2)?;
                    vints += 2;
                    i64::from(i16::from_le_bytes([b[0], b[1]]))
                }
                _ => {
                    let b = rd(vints, 4)?;
                    vints += 4;
                    i64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                }
            };
            prev += delta;
            // Int32Array store: ToInt32.
            result.push(prev as i32);
            j += 1;
            i += 1;
        }
    }
    Ok(result)
}

fn half_to_float(h: u16) -> f64 {
    let sign = (h & 0x8000) >> 15;
    let exp = i32::from((h & 0x7c00) >> 10);
    let frac = f64::from(h & 0x03ff);
    let s = if sign != 0 { -1.0 } else { 1.0 };
    if exp == 0 {
        if frac == 0.0 {
            return if sign != 0 { -0.0 } else { 0.0 };
        }
        return s * 2f64.powi(-14) * (frac / 1024.0);
    } else if exp == 31 {
        return if frac != 0.0 {
            f64::NAN
        } else if sign != 0 {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    s * 2f64.powi(exp - 15) * (1.0 + frac / 1024.0)
}

// ============================================================================
// Binary reader
// ============================================================================

struct Reader<'a> {
    b: &'a [u8],
    off: i64,
}

impl<'a> Reader<'a> {
    fn seek(&mut self, off: i64) {
        self.off = off;
    }
    fn seek_u(&mut self, off: u64) {
        self.off = i64::try_from(off).unwrap_or(i64::MAX);
    }
    fn tell(&self) -> i64 {
        self.off
    }
    fn remaining(&self) -> u64 {
        if self.off < 0 {
            return 0;
        }
        (self.b.len() as u64).saturating_sub(self.off as u64)
    }
    fn take(&mut self, n: u64) -> Result<&'a [u8], UsdError> {
        if self.off < 0 || n > self.remaining() {
            return Err(UsdError::Truncated);
        }
        let s = self.off as usize;
        let e = s + n as usize;
        self.off += n as i64;
        Ok(&self.b[s..e])
    }
    fn arr<const N: usize>(&mut self) -> Result<[u8; N], UsdError> {
        let s = self.take(N as u64)?;
        let mut a = [0u8; N];
        a.copy_from_slice(s);
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, UsdError> {
        Ok(self.arr::<1>()?[0])
    }
    fn i8(&mut self) -> Result<i8, UsdError> {
        Ok(self.arr::<1>()?[0] as i8)
    }
    fn u16(&mut self) -> Result<u16, UsdError> {
        Ok(u16::from_le_bytes(self.arr()?))
    }
    fn u32(&mut self) -> Result<u32, UsdError> {
        Ok(u32::from_le_bytes(self.arr()?))
    }
    fn i32(&mut self) -> Result<i32, UsdError> {
        Ok(i32::from_le_bytes(self.arr()?))
    }
    fn u64(&mut self) -> Result<u64, UsdError> {
        Ok(u64::from_le_bytes(self.arr()?))
    }
    fn i64(&mut self) -> Result<i64, UsdError> {
        Ok(i64::from_le_bytes(self.arr()?))
    }
    fn f32(&mut self) -> Result<f32, UsdError> {
        Ok(f32::from_le_bytes(self.arr()?))
    }
    fn f64(&mut self) -> Result<f64, UsdError> {
        Ok(f64::from_le_bytes(self.arr()?))
    }
    fn half(&mut self) -> Result<f64, UsdError> {
        Ok(half_to_float(self.u16()?))
    }
    fn string(&mut self, n: u64) -> Result<String, UsdError> {
        let b = self.take(n)?;
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        Ok(String::from_utf8_lossy(&b[..end]).into_owned())
    }
    /// Reject `count * size` reads that cannot fit before allocating.
    fn check(&self, count: u64, size: u64) -> Result<(), UsdError> {
        match count.checked_mul(size) {
            Some(n) if n <= self.remaining() => Ok(()),
            _ => Err(UsdError::Truncated),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ValueRep {
    lo: u32,
    hi: u32,
}

impl ValueRep {
    fn is_array(self) -> bool {
        self.hi & 0x8000_0000 != 0
    }
    fn is_inlined(self) -> bool {
        self.hi & 0x4000_0000 != 0
    }
    fn is_compressed(self) -> bool {
        self.hi & 0x2000_0000 != 0
    }
    fn type_enum(self) -> u32 {
        (self.hi >> 16) & 0xff
    }
    fn payload(self) -> u64 {
        u64::from(self.lo) + u64::from(self.hi & 0xffff) * 0x1_0000_0000
    }
}

struct Paths {
    len: u64,
    map: HashMap<i64, String>,
}

impl Paths {
    /// `this.paths[i]`: '' for filled slots, None for undefined.
    fn get(&self, i: i64) -> Option<String> {
        if let Some(s) = self.map.get(&i) {
            return Some(s.clone());
        }
        if i >= 0 && (i as u64) < self.len {
            Some(String::new())
        } else {
            None
        }
    }
}

// ============================================================================
// Parser
// ============================================================================

/// `USDCParser` (r188).
#[derive(Clone, Copy, Debug, Default)]
pub struct USDCParser;

impl USDCParser {
    pub fn new() -> Self {
        Self
    }
    /// `parseData(buffer)`: crate bytes to specsByPath.
    pub fn parse_data(&self, buffer: &[u8]) -> Result<LayerData, UsdError> {
        let mut c = CrateFile {
            r: Reader { b: buffer, off: 0 },
            major: 0,
            minor: 0,
            patch: 0,
            toc_offset: 0,
            sections: HashMap::new(),
            tokens: None,
            strings: Vec::new(),
            fields: None,
            field_sets: None,
            paths: None,
            specs: None,
        };
        c.read_bootstrap()?;
        c.read_toc()?;
        c.read_tokens()?;
        c.read_strings()?;
        c.read_fields()?;
        c.read_field_sets()?;
        c.read_paths()?;
        c.read_specs()?;

        let specs = c
            .specs
            .take()
            .ok_or(UsdError::Malformed("USDC: missing SPECS section"))?;
        let mut out: OrderedMap<Spec> = OrderedMap::new();
        for (path_index, field_set_index, spec_type) in specs {
            let path = c
                .paths
                .as_ref()
                .ok_or(UsdError::Malformed("USDC: missing PATHS section"))?
                .get(path_index);
            let Some(path) = path.filter(|p| !p.is_empty()) else {
                continue;
            };
            let fields = c.fields_for_spec(field_set_index)?;
            out.insert(path, Spec { spec_type, fields });
        }
        Ok(LayerData { specs_by_path: out })
    }
}

struct CrateFile<'a> {
    r: Reader<'a>,
    major: u8,
    minor: u8,
    patch: u8,
    toc_offset: u64,
    sections: HashMap<String, (u64, u64)>,
    tokens: Option<Vec<String>>,
    strings: Vec<u32>,
    fields: Option<Vec<(i64, ValueRep)>>,
    field_sets: Option<Vec<i64>>,
    paths: Option<Paths>,
    specs: Option<Vec<(i64, i64, i64)>>,
}

fn split_tokens(data: &[u8], num: u64) -> Result<Vec<String>, UsdError> {
    if num > data.len() as u64 + 1 {
        return Err(UsdError::Limit);
    }
    let mut out = Vec::with_capacity(num as usize);
    let mut start = 0usize;
    for _ in 0..num {
        let s = start.min(data.len());
        let end = data[s..]
            .iter()
            .position(|&b| b == 0)
            .map_or(data.len(), |p| s + p);
        out.push(String::from_utf8_lossy(&data[s..end]).into_owned());
        start = end + 1;
    }
    Ok(out)
}

impl<'a> CrateFile<'a> {
    fn old(&self) -> bool {
        self.major == 0 && self.minor < 4
    }

    fn tokens(&self) -> Result<&Vec<String>, UsdError> {
        self.tokens
            .as_ref()
            .ok_or(UsdError::Malformed("USDC: missing TOKENS section"))
    }
    /// `this.tokens[i] || ''`
    fn token_or_empty(&self, i: i64) -> Result<String, UsdError> {
        let t = self.tokens()?;
        Ok(usize::try_from(i)
            .ok()
            .and_then(|i| t.get(i))
            .cloned()
            .unwrap_or_default())
    }
    /// `this.tokens[i]` (None is undefined).
    fn token(&self, i: Option<i64>) -> Result<Option<String>, UsdError> {
        let t = self.tokens()?;
        Ok(i.and_then(|i| usize::try_from(i).ok())
            .and_then(|i| t.get(i))
            .cloned())
    }
    fn string_index(&self, i: u32) -> Option<i64> {
        self.strings.get(i as usize).map(|&v| i64::from(v))
    }
    fn paths(&self) -> Result<&Paths, UsdError> {
        self.paths
            .as_ref()
            .ok_or(UsdError::Malformed("USDC: missing PATHS section"))
    }

    fn read_bootstrap(&mut self) -> Result<(), UsdError> {
        self.r.seek(0);
        let magic = self.r.string(8)?;
        if magic != "PXR-USDC" {
            return Err(UsdError::Malformed("USDC: not a valid USDC file"));
        }
        self.major = self.r.u8()?;
        self.minor = self.r.u8()?;
        self.patch = self.r.u8()?;
        self.r.take(5)?;
        self.toc_offset = self.r.u64()?;
        Ok(())
    }

    fn read_toc(&mut self) -> Result<(), UsdError> {
        self.r.seek_u(self.toc_offset);
        let n = self.r.u64()?;
        self.r.check(n, 32)?;
        for _ in 0..n {
            let name = self.r.string(16)?;
            let start = self.r.u64()?;
            let size = self.r.u64()?;
            self.sections.insert(name, (start, size));
        }
        Ok(())
    }

    fn section(&self, name: &str) -> Option<(u64, u64)> {
        self.sections.get(name).copied()
    }

    fn compressed_ints(&mut self, count: u64) -> Result<Vec<i32>, UsdError> {
        let size = self.r.u64()?;
        let bytes = self.r.take(size)?;
        decompress_integers32(bytes, count)
    }

    fn read_tokens(&mut self) -> Result<(), UsdError> {
        let Some((start, _)) = self.section("TOKENS") else {
            return Ok(());
        };
        self.r.seek_u(start);
        let num = self.r.u64()?;
        if self.old() {
            let nbytes = self.r.u64()?;
            let data = self.r.take(nbytes)?;
            self.tokens = Some(split_tokens(data, num)?);
        } else {
            let uncompressed = self.r.u64()?;
            let compressed = self.r.u64()?;
            let data = self.r.take(compressed)?;
            let decoded = decompress_lz4(data, uncompressed)?;
            self.tokens = Some(split_tokens(&decoded, num)?);
        }
        Ok(())
    }

    fn read_strings(&mut self) -> Result<(), UsdError> {
        let Some((start, _)) = self.section("STRINGS") else {
            self.strings = Vec::new();
            return Ok(());
        };
        self.r.seek_u(start);
        let n = self.r.u64()?;
        self.r.check(n, 4)?;
        let mut v = Vec::with_capacity(n as usize);
        for _ in 0..n {
            v.push(self.r.u32()?);
        }
        self.strings = v;
        Ok(())
    }

    fn read_fields(&mut self) -> Result<(), UsdError> {
        let Some((start, size)) = self.section("FIELDS") else {
            return Ok(());
        };
        self.r.seek_u(start);
        let mut fields = Vec::new();
        if self.old() {
            let n = size / 12;
            self.r.check(n, 12)?;
            for _ in 0..n {
                let token_index = i64::from(self.r.u32()?);
                let lo = self.r.u32()?;
                let hi = self.r.u32()?;
                fields.push((token_index, ValueRep { lo, hi }));
            }
        } else {
            let n = self.r.u64()?;
            let token_indices = self.compressed_ints(n)?;
            let reps_size = self.r.u64()?;
            let reps_bytes = self.r.take(reps_size)?;
            let reps = decompress_lz4(reps_bytes, n.checked_mul(8).ok_or(UsdError::Limit)?)?;
            #[allow(clippy::needless_range_loop)]
            for i in 0..n as usize {
                let at = i * 8;
                let lo = u32::from_le_bytes([reps[at], reps[at + 1], reps[at + 2], reps[at + 3]]);
                let hi =
                    u32::from_le_bytes([reps[at + 4], reps[at + 5], reps[at + 6], reps[at + 7]]);
                fields.push((i64::from(token_indices[i]), ValueRep { lo, hi }));
            }
        }
        self.fields = Some(fields);
        Ok(())
    }

    fn read_field_sets(&mut self) -> Result<(), UsdError> {
        let Some((start, size)) = self.section("FIELDSETS") else {
            return Ok(());
        };
        self.r.seek_u(start);
        let mut sets = Vec::new();
        if self.old() {
            let n = size / 4;
            self.r.check(n, 4)?;
            for _ in 0..n {
                sets.push(i64::from(self.r.u32()?));
            }
        } else {
            let n = self.r.u64()?;
            sets = self
                .compressed_ints(n)?
                .into_iter()
                .map(i64::from)
                .collect();
        }
        self.field_sets = Some(sets);
        Ok(())
    }

    fn read_paths(&mut self) -> Result<(), UsdError> {
        let Some((start, _)) = self.section("PATHS") else {
            return Ok(());
        };
        self.r.seek_u(start);
        let num = self.r.u64()?;
        if num > MAX_INTS {
            return Err(UsdError::Limit);
        }
        self.paths = Some(Paths {
            len: num,
            map: HashMap::new(),
        });
        if self.old() {
            self.read_paths_recursive("", 0)?;
        } else {
            self.r.u64()?;
            let path_indices = self.compressed_ints(num)?;
            let element_tokens = self.compressed_ints(num)?;
            let jumps = self.compressed_ints(num)?;
            self.build_paths_from_compressed(&path_indices, &element_tokens, &jumps)?;
        }
        Ok(())
    }

    fn set_path(&mut self, index: i64, path: String) {
        if let Some(p) = self.paths.as_mut() {
            p.map.insert(index, path);
        }
    }

    fn read_paths_recursive(&mut self, parent_path: &str, depth: usize) -> Result<(), UsdError> {
        if depth > 1000 {
            return Ok(());
        }
        let index = i64::from(self.r.u32()?);
        let element_token_index = self.r.u32()?;
        let bits = self.r.u8()?;
        let has_child = bits & 1 != 0;
        let has_sibling = bits & 2 != 0;
        let is_prim_property = bits & 4 != 0;
        let path = if parent_path.is_empty() {
            "/".to_owned()
        } else {
            let elem = self.token_or_empty(i64::from(element_token_index))?;
            if is_prim_property {
                format!("{parent_path}.{elem}")
            } else if parent_path == "/" {
                format!("/{elem}")
            } else {
                format!("{parent_path}/{elem}")
            }
        };
        self.set_path(index, path.clone());
        if has_child && has_sibling {
            let sibling = self.r.u64()?;
            self.read_paths_recursive(&path, depth + 1)?;
            self.r.seek_u(sibling);
            self.read_paths_recursive(parent_path, depth + 1)?;
        } else if has_child {
            self.read_paths_recursive(&path, depth + 1)?;
        } else if has_sibling {
            self.read_paths_recursive(parent_path, depth + 1)?;
        }
        Ok(())
    }

    /// `_buildPathsFromCompressed`; the recursion is run on an explicit
    /// stack in the same visiting order.
    fn build_paths_from_compressed(
        &mut self,
        path_indices: &[i32],
        element_tokens: &[i32],
        jumps: &[i32],
    ) -> Result<(), UsdError> {
        struct Frame {
            cur: usize,
            parent: String,
        }
        let mut stack = vec![Frame {
            cur: 0,
            parent: String::new(),
        }];
        let mut work = 0u64;
        while let Some(mut frame) = stack.pop() {
            loop {
                if frame.cur >= path_indices.len() {
                    break;
                }
                work += 1;
                if work > MAX_PATH_WORK {
                    return Err(UsdError::Limit);
                }
                let this = frame.cur;
                frame.cur += 1;
                let path_index = i64::from(path_indices[this]);
                let elem_index = i64::from(element_tokens.get(this).copied().unwrap_or(0));
                let jump = jumps.get(this).copied().unwrap_or(0);
                let path = if frame.parent.is_empty() {
                    frame.parent = "/".to_owned();
                    "/".to_owned()
                } else {
                    let elem = self.token_or_empty(elem_index.abs())?;
                    if elem_index < 0 {
                        format!("{}.{elem}", frame.parent)
                    } else if frame.parent == "/" {
                        format!("/{elem}")
                    } else {
                        format!("{}/{elem}", frame.parent)
                    }
                };
                self.set_path(path_index, path.clone());
                let has_child = jump > 0 || jump == -1;
                let has_sibling = jump >= 0;
                if has_child {
                    if has_sibling {
                        let sibling = this as i64 + i64::from(jump);
                        let sibling_parent = frame.parent.clone();
                        frame.parent = path;
                        stack.push(frame);
                        frame = Frame {
                            cur: usize::try_from(sibling).unwrap_or(usize::MAX),
                            parent: sibling_parent,
                        };
                        continue;
                    }
                    frame.parent = path;
                } else if has_sibling {
                    // Next entry is a sibling with the same parent.
                } else {
                    break;
                }
            }
        }
        Ok(())
    }

    fn read_specs(&mut self) -> Result<(), UsdError> {
        let Some((start, size)) = self.section("SPECS") else {
            return Ok(());
        };
        self.r.seek_u(start);
        let mut specs = Vec::new();
        if self.old() {
            let spec_size = if self.minor == 0 && self.patch == 1 {
                16
            } else {
                12
            };
            let n = size / spec_size;
            self.r.check(n, spec_size)?;
            for _ in 0..n {
                let p = i64::from(self.r.u32()?);
                let f = i64::from(self.r.u32()?);
                let t = i64::from(self.r.u32()?);
                if spec_size == 16 {
                    self.r.u32()?;
                }
                specs.push((p, f, t));
            }
        } else {
            let n = self.r.u64()?;
            let p = self.compressed_ints(n)?;
            let f = self.compressed_ints(n)?;
            let t = self.compressed_ints(n)?;
            for i in 0..n as usize {
                specs.push((i64::from(p[i]), i64::from(f[i]), i64::from(t[i])));
            }
        }
        self.specs = Some(specs);
        Ok(())
    }

    fn fields_for_spec(&mut self, field_set_index: i64) -> Result<OrderedMap<UsdValue>, UsdError> {
        let mut out = OrderedMap::new();
        let sets_len = self
            .field_sets
            .as_ref()
            .ok_or(UsdError::Malformed("USDC: missing FIELDSETS section"))?
            .len() as i64;
        let mut fsi = field_set_index;
        let mut iterations = 0;
        while fsi < sets_len && iterations < 10_000 {
            let field_index = if fsi >= 0 {
                self.field_sets.as_ref().map(|s| s[fsi as usize])
            } else {
                None
            };
            if field_index == Some(FIELD_SET_TERMINATOR) || field_index == Some(-1) {
                break;
            }
            let field = match (field_index, self.fields.as_ref()) {
                (Some(i), Some(f)) if i >= 0 => f.get(i as usize).copied(),
                (Some(_), None) => return Err(UsdError::Malformed("USDC: missing FIELDS section")),
                _ => None,
            };
            if let Some((token_index, rep)) = field {
                let name = self
                    .token(Some(token_index))?
                    .unwrap_or_else(|| "undefined".to_owned());
                let value = self.read_value(rep, 0)?;
                out.insert(name, value);
            }
            fsi += 1;
            iterations += 1;
        }
        Ok(out)
    }

    // ------------------------------------------------------------------
    // Values
    // ------------------------------------------------------------------

    fn read_value(&mut self, rep: ValueRep, depth: usize) -> Result<UsdValue, UsdError> {
        if depth > MAX_VALUE_DEPTH {
            return Err(UsdError::Limit);
        }
        let t = rep.type_enum();
        if t == ty::TIME_SAMPLES {
            return self.read_time_samples(rep, depth);
        }
        if rep.is_inlined() {
            return self.read_inlined_value(rep);
        }
        let offset = rep.payload();
        if offset == 0 && rep.is_array() {
            return Ok(UsdValue::Array(Vec::new()));
        }
        if offset >= self.r.b.len() as u64 {
            return Err(UsdError::Malformed("USDC: invalid payload offset"));
        }
        let saved = self.r.tell();
        self.r.seek_u(offset);
        let value = if rep.is_array() {
            self.read_array_value(rep)?
        } else {
            self.read_scalar_value(t)?
        };
        self.r.seek(saved);
        Ok(value)
    }

    fn read_inlined_value(&self, rep: ValueRep) -> Result<UsdValue, UsdError> {
        let p = rep.lo;
        let bytes = p.to_le_bytes();
        let i8s = |n: usize| -> Vec<UsdValue> {
            (0..n)
                .map(|i| UsdValue::Number(f64::from(bytes[i] as i8)))
                .collect()
        };
        let n = |v: f64| UsdValue::Number(v);
        Ok(match rep.type_enum() {
            ty::BOOL => UsdValue::Bool(p != 0),
            ty::UCHAR => n(f64::from(p & 0xff)),
            ty::INT | ty::UINT => n(f64::from(p)),
            ty::FLOAT | ty::DOUBLE => n(f64::from(f32::from_bits(p))),
            ty::TOKEN | ty::ASSET_PATH => UsdValue::String(self.token_or_empty(i64::from(p))?),
            ty::STRING => {
                let idx = self.string_index(p);
                UsdValue::String(self.token(idx)?.unwrap_or_default())
            }
            ty::SPECIFIER | ty::PERMISSION | ty::VARIABILITY => n(f64::from(p)),
            ty::VEC2H => UsdValue::Array(vec![
                n(half_to_float((p & 0xffff) as u16)),
                n(half_to_float((p >> 16) as u16)),
            ]),
            ty::VEC2F | ty::VEC2D | ty::VEC2I => UsdValue::Array(i8s(2)),
            ty::VEC3F | ty::VEC3D | ty::VEC3H | ty::VEC3I => UsdValue::Array(i8s(3)),
            ty::VEC4F | ty::VEC4D | ty::VEC4H | ty::VEC4I => UsdValue::Array(i8s(4)),
            ty::MATRIX2D => {
                let d = i8s(2);
                UsdValue::Array(vec![d[0].clone(), n(0.0), n(0.0), d[1].clone()])
            }
            ty::MATRIX3D => {
                let d = i8s(3);
                let z = || n(0.0);
                UsdValue::Array(vec![
                    d[0].clone(),
                    z(),
                    z(),
                    z(),
                    d[1].clone(),
                    z(),
                    z(),
                    z(),
                    d[2].clone(),
                ])
            }
            ty::MATRIX4D => {
                let d = i8s(4);
                let mut m = vec![n(0.0); 16];
                m[0] = d[0].clone();
                m[5] = d[1].clone();
                m[10] = d[2].clone();
                m[15] = d[3].clone();
                UsdValue::Array(m)
            }
            _ => n(f64::from(p)),
        })
    }

    fn read_time_samples(&mut self, rep: ValueRep, depth: usize) -> Result<UsdValue, UsdError> {
        let saved = self.r.tell();
        self.r.seek_u(rep.payload());
        let times_start = self.r.tell();
        let times_rel = self.r.i64()?;
        let times_at = times_start.saturating_add(times_rel);
        self.r.seek(times_at);
        let lo = self.r.u32()?;
        let hi = self.r.u32()?;
        let times = self.read_value(ValueRep { lo, hi }, depth + 1)?;
        self.r.seek(times_at.saturating_add(8));
        let values_start = self.r.tell();
        let values_rel = self.r.i64()?;
        self.r.seek(values_start.saturating_add(values_rel));
        let num_values = self.r.u64()?;
        self.r.check(num_values, 8)?;
        let mut reps = Vec::with_capacity(num_values as usize);
        for _ in 0..num_values {
            let lo = self.r.u32()?;
            let hi = self.r.u32()?;
            reps.push(ValueRep { lo, hi });
        }
        let mut values = Vec::with_capacity(reps.len());
        for r in reps {
            values.push(self.read_value(r, depth + 1)?);
        }
        self.r.seek(saved);
        let times = match times {
            UsdValue::Float64(a) => a.into_iter().map(UsdValue::Number).collect(),
            UsdValue::Array(a) => a,
            other => vec![other],
        };
        Ok(UsdValue::TimeSamples { times, values })
    }

    fn numbers<F: FnMut(&mut Reader<'a>) -> Result<f64, UsdError>>(
        &mut self,
        count: u64,
        size: u64,
        mut f: F,
    ) -> Result<Vec<UsdValue>, UsdError> {
        self.r.check(count, size)?;
        let mut v = Vec::with_capacity(count as usize);
        for _ in 0..count {
            v.push(UsdValue::Number(f(&mut self.r)?));
        }
        Ok(v)
    }

    fn read_scalar_value(&mut self, t: u32) -> Result<UsdValue, UsdError> {
        let n = UsdValue::Number;
        Ok(match t {
            ty::INVALID => UsdValue::Null,
            ty::BOOL => UsdValue::Bool(self.r.u8()? != 0),
            ty::UCHAR => n(f64::from(self.r.u8()?)),
            ty::INT => n(f64::from(self.r.i32()?)),
            ty::UINT => n(f64::from(self.r.u32()?)),
            ty::INT64 => n(self.r.i64()? as f64),
            ty::UINT64 => n(self.r.u64()? as f64),
            ty::HALF => n(self.r.half()?),
            ty::FLOAT => n(f64::from(self.r.f32()?)),
            ty::DOUBLE => n(self.r.f64()?),
            ty::STRING | ty::TOKEN | ty::ASSET_PATH => {
                let i = self.r.u32()?;
                UsdValue::String(self.token_or_empty(i64::from(i))?)
            }
            ty::VEC2F => UsdValue::Array(self.numbers(2, 4, |r| r.f32().map(f64::from))?),
            ty::VEC2D => UsdValue::Array(self.numbers(2, 8, |r| r.f64())?),
            ty::VEC2I => UsdValue::Array(self.numbers(2, 4, |r| r.i32().map(f64::from))?),
            ty::VEC3F => UsdValue::Array(self.numbers(3, 4, |r| r.f32().map(f64::from))?),
            ty::VEC3D => UsdValue::Array(self.numbers(3, 8, |r| r.f64())?),
            ty::VEC3I => UsdValue::Array(self.numbers(3, 4, |r| r.i32().map(f64::from))?),
            ty::VEC4F | ty::QUATF => {
                UsdValue::Array(self.numbers(4, 4, |r| r.f32().map(f64::from))?)
            }
            ty::VEC4D | ty::QUATD => UsdValue::Array(self.numbers(4, 8, |r| r.f64())?),
            ty::MATRIX4D => UsdValue::Array(self.numbers(16, 8, |r| r.f64())?),
            ty::TOKEN_VECTOR => {
                let count = self.r.u64()?;
                self.r.check(count, 4)?;
                let mut v = Vec::with_capacity(count as usize);
                for _ in 0..count {
                    let i = self.r.u32()?;
                    v.push(UsdValue::String(self.token_or_empty(i64::from(i))?));
                }
                UsdValue::Array(v)
            }
            ty::PATH_VECTOR => {
                let count = self.r.u64()?;
                self.r.check(count, 4)?;
                let mut v = Vec::with_capacity(count as usize);
                for _ in 0..count {
                    let i = self.r.u32()?;
                    v.push(UsdValue::String(
                        self.paths()?.get(i64::from(i)).unwrap_or_default(),
                    ));
                }
                UsdValue::Array(v)
            }
            ty::DOUBLE_VECTOR => {
                let count = self.r.u64()?;
                self.r.check(count, 8)?;
                let mut v = Vec::with_capacity(count as usize);
                for _ in 0..count {
                    v.push(self.r.f64()?);
                }
                UsdValue::Float64(v)
            }
            ty::DICTIONARY => {
                // r188 reads the element through `reader.position`, which
                // BinaryReader does not define; every element then decodes
                // as an Invalid (null) value and is dropped. Per element
                // 4 + 8 + 8 bytes are consumed. Reproduced as-is.
                let count = self.r.u64()?;
                self.r.check(count, 20)?;
                for _ in 0..count {
                    let key = self.r.u32()?;
                    self.token(Some(i64::from(key)))?;
                    self.r.i64()?;
                    self.r.u64()?;
                }
                UsdValue::Dict(OrderedMap::new())
            }
            ty::TOKEN_LIST_OP
            | ty::STRING_LIST_OP
            | ty::INT_LIST_OP
            | ty::INT64_LIST_OP
            | ty::UINT_LIST_OP
            | ty::UINT64_LIST_OP => UsdValue::Null,
            ty::PATH_LIST_OP => {
                let flags = self.r.u8()?;
                let read_list = |s: &mut Self| -> Result<Vec<UsdValue>, UsdError> {
                    let count = s.r.u64()?;
                    s.r.check(count, 4)?;
                    let mut v = Vec::with_capacity(count as usize);
                    for _ in 0..count {
                        let i = s.r.u32()?;
                        v.push(
                            s.paths()?
                                .get(i64::from(i))
                                .map_or(UsdValue::Undefined, UsdValue::String),
                        );
                    }
                    Ok(v)
                };
                let explicit = if flags & 0x02 != 0 {
                    Some(read_list(self)?)
                } else {
                    None
                };
                let add = if flags & 0x04 != 0 {
                    Some(read_list(self)?)
                } else {
                    None
                };
                let prepend = if flags & 0x20 != 0 {
                    Some(read_list(self)?)
                } else {
                    None
                };
                let append = if flags & 0x40 != 0 {
                    Some(read_list(self)?)
                } else {
                    None
                };
                if flags & 0x08 != 0 {
                    read_list(self)?;
                }
                if flags & 0x10 != 0 {
                    read_list(self)?;
                }
                for list in [prepend, explicit, append, add].into_iter().flatten() {
                    if !list.is_empty() {
                        return Ok(UsdValue::Array(list));
                    }
                }
                UsdValue::Null
            }
            ty::VARIANT_SELECTION_MAP => {
                let count = self.r.u64()?;
                self.r.check(count, 8)?;
                let mut map = OrderedMap::new();
                for _ in 0..count {
                    let k = self.r.u32()?;
                    let v = self.r.u32()?;
                    let key = self.token(self.string_index(k))?;
                    let value = self.token(self.string_index(v))?;
                    if let (Some(key), Some(value)) = (key, value) {
                        if !key.is_empty() && !value.is_empty() {
                            map.insert(key, UsdValue::String(value));
                        }
                    }
                }
                UsdValue::Dict(map)
            }
            // console.warn('Unsupported scalar type') and null.
            _ => UsdValue::Null,
        })
    }

    fn read_array_value(&mut self, rep: ValueRep) -> Result<UsdValue, UsdError> {
        let t = rep.type_enum();
        let size = if self.major == 0 && self.minor < 7 {
            u64::from(self.r.u32()?)
        } else {
            self.r.u64()?
        };
        if size > 0x7fff_ffff {
            return Err(UsdError::Malformed(
                "USDC: array size exceeds implementation limits",
            ));
        }
        if size == 0 {
            return Ok(UsdValue::Array(Vec::new()));
        }
        if rep.is_compressed() {
            return self.read_compressed_array(t, size);
        }
        let r = &mut self.r;
        macro_rules! typed {
            ($variant:ident, $mul:expr, $bytes:expr, $read:expr) => {{
                let count = size * $mul;
                r.check(count, $bytes)?;
                let mut v = Vec::with_capacity(count as usize);
                for _ in 0..count {
                    v.push($read(&mut *r)?);
                }
                UsdValue::$variant(v)
            }};
        }
        Ok(match t {
            ty::INT => typed!(Int32, 1, 4, |r: &mut Reader| r.i32()),
            ty::UINT => typed!(Uint32, 1, 4, |r: &mut Reader| r.u32()),
            ty::FLOAT => typed!(Float32, 1, 4, |r: &mut Reader| r.f32()),
            ty::DOUBLE => typed!(Float64, 1, 8, |r: &mut Reader| r.f64()),
            ty::VEC2F => typed!(Float32, 2, 4, |r: &mut Reader| r.f32()),
            ty::VEC3F => typed!(Float32, 3, 4, |r: &mut Reader| r.f32()),
            ty::VEC4F | ty::QUATF => typed!(Float32, 4, 4, |r: &mut Reader| r.f32()),
            ty::VEC3H => typed!(Float32, 3, 2, |r: &mut Reader| r.half().map(|h| h as f32)),
            ty::QUATH => typed!(Float32, 4, 2, |r: &mut Reader| r.half().map(|h| h as f32)),
            ty::HALF => typed!(Float32, 1, 2, |r: &mut Reader| r.half().map(|h| h as f32)),
            ty::MATRIX4D => typed!(Float64, 16, 8, |r: &mut Reader| r.f64()),
            ty::TOKEN => {
                self.r.check(size, 4)?;
                let mut v = Vec::with_capacity(size as usize);
                for _ in 0..size {
                    let i = self.r.u32()?;
                    v.push(UsdValue::String(self.token_or_empty(i64::from(i))?));
                }
                UsdValue::Array(v)
            }
            // console.warn('Unsupported array type') and [].
            _ => UsdValue::Array(Vec::new()),
        })
    }

    fn read_compressed_array(&mut self, t: u32, size: u64) -> Result<UsdValue, UsdError> {
        Ok(match t {
            ty::INT | ty::UINT => UsdValue::Int32(self.compressed_ints(size)?),
            ty::FLOAT => {
                let code = self.r.i8()?;
                if code == FLOAT_COMPRESSION_INT {
                    let ints = self.compressed_ints(size)?;
                    UsdValue::Float32(ints.into_iter().map(|i| i as f32).collect())
                } else if code == FLOAT_COMPRESSION_LUT {
                    let lut_size = u64::from(self.r.u32()?);
                    self.r.check(lut_size, 4)?;
                    let mut lut = Vec::with_capacity(lut_size as usize);
                    for _ in 0..lut_size {
                        lut.push(self.r.f32()?);
                    }
                    let indices = self.compressed_ints(size)?;
                    UsdValue::Float32(
                        indices
                            .into_iter()
                            .map(|i| {
                                usize::try_from(i)
                                    .ok()
                                    .and_then(|i| lut.get(i).copied())
                                    .unwrap_or(f32::NAN)
                            })
                            .collect(),
                    )
                } else {
                    // console.warn('Unknown float compression code') and zeros.
                    if size > MAX_INTS {
                        return Err(UsdError::Limit);
                    }
                    UsdValue::Float32(vec![0.0; size as usize])
                }
            }
            // console.warn('Unsupported compressed array type') and [].
            _ => UsdValue::Array(Vec::new()),
        })
    }
}
