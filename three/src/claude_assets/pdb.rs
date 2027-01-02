//! PDB (Protein Data Bank) molecule loader.
//!
//! Reference: Three.js r188 `examples/jsm/loaders/PDBLoader.js`
//! (commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
//!
//! Ported (source-level): `PDBLoader.parse` with its inner helpers `trim`,
//! `capitalize`, `hash`, `parseBond` and `buildGeometry`; the complete `CPK`
//! colour table (the JS has no radii table and no KNOWN-atom list, so none is
//! ported); `ATOM`/`HETATM` records (columns 31-38/39-46/47-54 coordinates via
//! `parseFloat`, serial 7-11 via `parseInt` minus one, element from columns
//! 77-78, falling back to 13-14); `CONECT` records (four bond fields at
//! 12-16/17-21/22-26/27-31, zero/NaN ends skipped, duplicate bonds dropped via
//! the `s<min>e<max>` hash, including the JS behaviour that a NaN start atom
//! collapses every bond onto the single `sNaNeNaN` key); `_atomMap` keyed by
//! serial-1 with later records overwriting earlier ones; geometry output in
//! JS order: `geometryAtoms` (`position`, `color` = CPK/255 set with
//! `SRGBColorSpace`, i.e. converted to linear working space) and
//! `geometryBonds` (`position`, start/end pairs), plus `json.atoms`.
//!
//! Not ported: `load()`/FileLoader/manager; input is bytes (UTF-8, BOM
//! stripped, lossy) instead of a JS string.
//!
//! Deviations from JS:
//! - Where the JS throws a `TypeError` while building (an atom whose element
//!   has no CPK entry, or a bond that names an atom absent from `_atomMap`),
//!   `parse` returns `PdbError::Malformed`.
//! - Column slicing uses UTF-16 code units like JS `String.slice`; a slice
//!   that splits a surrogate pair is decoded lossily.
//! - `json.atoms` entries are structs rather than `[x, y, z, color, element]`
//!   arrays; `color` holds the raw CPK 0..255 triplet (the same array object
//!   the JS stores). Coordinates stay `f64` in `json`, `f32` in geometry.
//! - NaN coordinates are kept (as in JS); the geometries are therefore not
//!   passed through `BufferGeometryData::validate` (which rejects non-finite).
//! - `parseInt` values beyond `i64` saturate (unreachable with 5-column
//!   fields).
use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::claude_assets::archive::decode_text;
use crate::{BufferAttribute, BufferGeometryData, Color, ColorManagement, ColorSpace};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdbError {
    Truncated,
    Malformed(&'static str),
    Unsupported(&'static str),
    Limit,
}
impl fmt::Display for PdbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "PDB data is truncated"),
            Self::Malformed(m) => write!(f, "malformed PDB data: {m}"),
            Self::Unsupported(m) => write!(f, "unsupported PDB data: {m}"),
            Self::Limit => write!(f, "PDB data exceeds a size limit"),
        }
    }
}
impl std::error::Error for PdbError {}

const MAX_BYTES: usize = 256 * 1024 * 1024;

/// One entry of the JS `json.atoms` array (`[x, y, z, CPK[e], capitalize(e)]`).
#[derive(Clone, Debug, PartialEq)]
pub struct PdbAtom {
    pub position: [f64; 3],
    /// Raw CPK colour, 0..255 per channel.
    pub color: [u8; 3],
    pub element: String,
}

/// Mirrors the JS `json` object `{ atoms }`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PdbJson {
    pub atoms: Vec<PdbAtom>,
}

/// Mirrors the JS result `{ geometryAtoms, geometryBonds, json }`.
#[derive(Clone, Debug, PartialEq)]
pub struct PdbResult {
    pub geometry_atoms: BufferGeometryData,
    pub geometry_bonds: BufferGeometryData,
    pub json: PdbJson,
}

/// The JS `CPK` table, in source order.
pub const CPK: &[(&str, [u8; 3])] = &[
    ("h", [255, 255, 255]),
    ("d", [255, 255, 192]),
    ("he", [217, 255, 255]),
    ("li", [204, 128, 255]),
    ("be", [194, 255, 0]),
    ("b", [255, 181, 181]),
    ("c", [144, 144, 144]),
    ("n", [48, 80, 248]),
    ("o", [255, 13, 13]),
    ("f", [144, 224, 80]),
    ("ne", [179, 227, 245]),
    ("na", [171, 92, 242]),
    ("mg", [138, 255, 0]),
    ("al", [191, 166, 166]),
    ("si", [240, 200, 160]),
    ("p", [255, 128, 0]),
    ("s", [255, 255, 48]),
    ("cl", [31, 240, 31]),
    ("ar", [128, 209, 227]),
    ("k", [143, 64, 212]),
    ("ca", [61, 255, 0]),
    ("sc", [230, 230, 230]),
    ("ti", [191, 194, 199]),
    ("v", [166, 166, 171]),
    ("cr", [138, 153, 199]),
    ("mn", [156, 122, 199]),
    ("fe", [224, 102, 51]),
    ("co", [240, 144, 160]),
    ("ni", [80, 208, 80]),
    ("cu", [200, 128, 51]),
    ("zn", [125, 128, 176]),
    ("ga", [194, 143, 143]),
    ("ge", [102, 143, 143]),
    ("as", [189, 128, 227]),
    ("se", [255, 161, 0]),
    ("br", [166, 41, 41]),
    ("kr", [92, 184, 209]),
    ("rb", [112, 46, 176]),
    ("sr", [0, 255, 0]),
    ("y", [148, 255, 255]),
    ("zr", [148, 224, 224]),
    ("nb", [115, 194, 201]),
    ("mo", [84, 181, 181]),
    ("tc", [59, 158, 158]),
    ("ru", [36, 143, 143]),
    ("rh", [10, 125, 140]),
    ("pd", [0, 105, 133]),
    ("ag", [192, 192, 192]),
    ("cd", [255, 217, 143]),
    ("in", [166, 117, 115]),
    ("sn", [102, 128, 128]),
    ("sb", [158, 99, 181]),
    ("te", [212, 122, 0]),
    ("i", [148, 0, 148]),
    ("xe", [66, 158, 176]),
    ("cs", [87, 23, 143]),
    ("ba", [0, 201, 0]),
    ("la", [112, 212, 255]),
    ("ce", [255, 255, 199]),
    ("pr", [217, 255, 199]),
    ("nd", [199, 255, 199]),
    ("pm", [163, 255, 199]),
    ("sm", [143, 255, 199]),
    ("eu", [97, 255, 199]),
    ("gd", [69, 255, 199]),
    ("tb", [48, 255, 199]),
    ("dy", [31, 255, 199]),
    ("ho", [0, 255, 156]),
    ("er", [0, 230, 117]),
    ("tm", [0, 212, 82]),
    ("yb", [0, 191, 56]),
    ("lu", [0, 171, 36]),
    ("hf", [77, 194, 255]),
    ("ta", [77, 166, 255]),
    ("w", [33, 148, 214]),
    ("re", [38, 125, 171]),
    ("os", [38, 102, 150]),
    ("ir", [23, 84, 135]),
    ("pt", [208, 208, 224]),
    ("au", [255, 209, 35]),
    ("hg", [184, 184, 208]),
    ("tl", [166, 84, 77]),
    ("pb", [87, 89, 97]),
    ("bi", [158, 79, 181]),
    ("po", [171, 92, 0]),
    ("at", [117, 79, 69]),
    ("rn", [66, 130, 150]),
    ("fr", [66, 0, 102]),
    ("ra", [0, 125, 0]),
    ("ac", [112, 171, 250]),
    ("th", [0, 186, 255]),
    ("pa", [0, 161, 255]),
    ("u", [0, 143, 255]),
    ("np", [0, 128, 255]),
    ("pu", [0, 107, 255]),
    ("am", [84, 92, 242]),
    ("cm", [120, 92, 227]),
    ("bk", [138, 79, 227]),
    ("cf", [161, 54, 212]),
    ("es", [179, 31, 212]),
    ("fm", [179, 31, 186]),
    ("md", [179, 13, 166]),
    ("no", [189, 13, 135]),
    ("lr", [199, 0, 102]),
    ("rf", [204, 0, 89]),
    ("db", [209, 0, 79]),
    ("sg", [217, 0, 69]),
    ("bh", [224, 0, 56]),
    ("hs", [230, 0, 46]),
    ("mt", [235, 0, 38]),
    ("ds", [235, 0, 38]),
    ("rg", [235, 0, 38]),
    ("cn", [235, 0, 38]),
    ("uut", [235, 0, 38]),
    ("uuq", [235, 0, 38]),
    ("uup", [235, 0, 38]),
    ("uuh", [235, 0, 38]),
    ("uus", [235, 0, 38]),
    ("uuo", [235, 0, 38]),
    ("x", [255, 20, 147]),
];

/// JS `CPK[e]` lookup.
pub fn cpk_color(element: &str) -> Option<[u8; 3]> {
    CPK.iter().find(|(k, _)| *k == element).map(|(_, c)| *c)
}

// ---- small JS-semantics helpers shared with the G-code port ----

/// JS `\s` / `String.prototype.trim` whitespace (WhiteSpace + LineTerminator).
pub(crate) fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{9}' | '\u{a}' | '\u{b}' | '\u{c}' | '\u{d}' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_whitespace)
}

/// JS global `parseFloat`: longest StrDecimalLiteral prefix after leading
/// whitespace, `NaN` if there is none.
pub(crate) fn js_parse_float(s: &str) -> f64 {
    let s = s.trim_start_matches(is_js_whitespace);
    let b = s.as_bytes();
    let mut i = 0;
    let mut negative = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        negative = b[i] == b'-';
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
        let frac_start = i + 1;
        let mut j = frac_start;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if digits > 0 || j > frac_start {
            digits += j - frac_start;
            i = j;
        }
    }
    if digits == 0 {
        return f64::NAN;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            i = j;
        }
    }
    s[..i].parse::<f64>().unwrap_or(f64::NAN)
}

/// JS global `parseInt(s)` without radix: `None` stands for `NaN`.
/// A `0x`/`0X` prefix selects radix 16 as in JS. Saturates beyond `i64`.
pub(crate) fn js_parse_int(s: &str) -> Option<i64> {
    let s = s.trim_start_matches(is_js_whitespace);
    let (negative, rest) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let (radix, rest) = if rest.starts_with("0x") || rest.starts_with("0X") {
        (16u32, &rest[2..])
    } else {
        (10u32, rest)
    };
    let mut value: i64 = 0;
    let mut any = false;
    for c in rest.chars() {
        let Some(d) = c.to_digit(radix) else { break };
        any = true;
        value = value
            .saturating_mul(i64::from(radix))
            .saturating_add(i64::from(d));
    }
    if !any {
        return None;
    }
    Some(if negative { -value } else { value })
}

/// JS `String.prototype.slice(start, end)` on UTF-16 code units.
fn slice16(units: &[u16], start: usize, end: usize) -> String {
    let end = end.min(units.len());
    let start = start.min(end);
    String::from_utf16_lossy(&units[start..end])
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first
            .to_uppercase()
            .chain(chars.as_str().to_lowercase().chars())
            .collect(),
        None => String::new(),
    }
}

/// Key of the JS `hash(s, e)` string: `NaN` in either operand makes both
/// `Math.min` and `Math.max` `NaN`.
fn hash(s: Option<i64>, e: Option<i64>) -> (Option<i64>, Option<i64>) {
    match (s, e) {
        (Some(s), Some(e)) => (Some(s.min(e)), Some(s.max(e))),
        _ => (None, None),
    }
}

/// `PDBLoader`: bytes-only parser (no URL/FileLoader/manager).
#[derive(Clone, Copy, Debug, Default)]
pub struct PDBLoader;
impl PDBLoader {
    pub fn new() -> Self {
        Self
    }

    pub fn parse(&self, data: &[u8]) -> Result<PdbResult, PdbError> {
        if data.len() > MAX_BYTES {
            return Err(PdbError::Limit);
        }
        self.parse_text(&decode_text(data))
    }

    /// JS `parse(text)`.
    pub fn parse_text(&self, text: &str) -> Result<PdbResult, PdbError> {
        if text.len() > MAX_BYTES {
            return Err(PdbError::Limit);
        }
        // atoms: [x, y, z, CPK[e] (None = undefined), capitalize(e)]
        let mut atoms: Vec<([f64; 3], Option<[u8; 3]>, String)> = Vec::new();
        let mut bonds: Vec<(Option<i64>, Option<i64>)> = Vec::new();
        let mut bhash: HashSet<(Option<i64>, Option<i64>)> = HashSet::new();
        let mut atom_map: HashMap<Option<i64>, usize> = HashMap::new();

        for line in text.split('\n') {
            if line.starts_with("ATOM") || line.starts_with("HETATM") {
                let units: Vec<u16> = line.encode_utf16().collect();
                let x = js_parse_float(&slice16(&units, 30, 38));
                let y = js_parse_float(&slice16(&units, 38, 46));
                let z = js_parse_float(&slice16(&units, 46, 54));
                let index = js_parse_int(&slice16(&units, 6, 11)).map(|v| v.saturating_sub(1));
                let mut e = js_trim(&slice16(&units, 76, 78)).to_lowercase();
                if e.is_empty() {
                    e = js_trim(&slice16(&units, 12, 14)).to_lowercase();
                }
                let color = cpk_color(&e);
                atoms.push(([x, y, z], color, capitalize(&e)));
                atom_map.insert(index, atoms.len() - 1);
            } else if line.starts_with("CONECT") {
                let units: Vec<u16> = line.encode_utf16().collect();
                let satom = js_parse_int(&slice16(&units, 6, 11));
                for start in [11usize, 16, 21, 26] {
                    // parseBond(start, 5, satom, i)
                    let eatom = js_parse_int(&slice16(&units, start, start + 5));
                    if let Some(eatom) = eatom.filter(|&v| v != 0) {
                        let h = hash(satom, Some(eatom));
                        if bhash.insert(h) {
                            bonds.push((
                                satom.map(|s| s.saturating_sub(1)),
                                Some(eatom.saturating_sub(1)),
                            ));
                        }
                        // else: duplicate (the JS leaves bond order untouched)
                    }
                }
            }
        }

        // buildGeometry()
        let mut vertices_atoms: Vec<f32> = Vec::new();
        let mut colors_atoms: Vec<f32> = Vec::new();
        let mut vertices_bonds: Vec<f32> = Vec::new();
        for (position, color, _) in &atoms {
            vertices_atoms.extend(position.map(|v| v as f32));
            let c = color.ok_or(PdbError::Malformed("atom element has no CPK colour"))?;
            let srgb = Color::linear(
                (f64::from(c[0]) / 255.0) as f32,
                (f64::from(c[1]) / 255.0) as f32,
                (f64::from(c[2]) / 255.0) as f32,
            );
            let linear = ColorManagement::convert(srgb, ColorSpace::Srgb, ColorSpace::LinearSrgb);
            colors_atoms.extend(linear.to_array());
        }
        for (start, end) in &bonds {
            let start_atom = atom_map
                .get(start)
                .ok_or(PdbError::Malformed("bond start atom not found"))?;
            let end_atom = atom_map
                .get(end)
                .ok_or(PdbError::Malformed("bond end atom not found"))?;
            vertices_bonds.extend(atoms[*start_atom].0.map(|v| v as f32));
            vertices_bonds.extend(atoms[*end_atom].0.map(|v| v as f32));
        }

        let attr =
            |values: Vec<f32>| BufferAttribute::new(values, 3, false).map_err(|_| PdbError::Limit);
        let mut geometry_atoms = BufferGeometryData::new();
        geometry_atoms
            .set_attribute("position", attr(vertices_atoms)?)
            .map_err(|_| PdbError::Limit)?;
        geometry_atoms
            .set_attribute("color", attr(colors_atoms)?)
            .map_err(|_| PdbError::Limit)?;
        let mut geometry_bonds = BufferGeometryData::new();
        geometry_bonds
            .set_attribute("position", attr(vertices_bonds)?)
            .map_err(|_| PdbError::Limit)?;

        let json = PdbJson {
            atoms: atoms
                .into_iter()
                .map(|(position, color, element)| PdbAtom {
                    position,
                    color: color.unwrap_or_default(),
                    element,
                })
                .collect(),
        };
        Ok(PdbResult {
            geometry_atoms,
            geometry_bonds,
            json,
        })
    }
}
