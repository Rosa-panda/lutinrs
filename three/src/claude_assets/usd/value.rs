//! Dynamic value model shared by the USDA/USDC parsers and the composer.
//! It mirrors the JavaScript values the r188 parsers put into
//! `specsByPath[path].fields` (plain arrays, typed arrays, strings, numbers,
//! plain objects and the `{ times, values }` time-sample record), plus the
//! JS coercions (`ToNumber`, truthiness, `.length`, `a[i]`) the r188
//! composer relies on.
use std::collections::HashMap;

use crate::claude_assets::amf::js_to_number;

/// Insertion-ordered string map with JS own-property order: canonical
/// array-index keys ("0", "17") come first in ascending numeric order,
/// all other keys in insertion order. Re-assigning an existing key keeps
/// its position and replaces the value, as a JS property assignment does.
#[derive(Clone, Debug, PartialEq)]
pub struct OrderedMap<V> {
    entries: Vec<(String, V)>,
    index: HashMap<String, usize>,
}

impl<V> Default for OrderedMap<V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
        }
    }
}

fn array_index(key: &str) -> Option<u32> {
    if key.is_empty() || key.len() > 10 || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if key.len() > 1 && key.starts_with('0') {
        return None;
    }
    let v: u64 = key.parse().ok()?;
    if v >= u64::from(u32::MAX) {
        return None;
    }
    u32::try_from(v).ok()
}

impl<V> OrderedMap<V> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn get(&self, key: &str) -> Option<&V> {
        self.index.get(key).map(|&i| &self.entries[i].1)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        match self.index.get(key) {
            Some(&i) => Some(&mut self.entries[i].1),
            None => None,
        }
    }
    pub fn contains_key(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }
    pub fn insert(&mut self, key: impl Into<String>, value: V) {
        let key = key.into();
        if let Some(&i) = self.index.get(&key) {
            self.entries[i].1 = value;
            return;
        }
        match array_index(&key) {
            None => {
                self.index.insert(key.clone(), self.entries.len());
                self.entries.push((key, value));
            }
            Some(n) => {
                let pos = self
                    .entries
                    .iter()
                    .position(|(k, _)| array_index(k).is_none_or(|m| m > n))
                    .unwrap_or(self.entries.len());
                self.entries.insert(pos, (key, value));
                for (i, (k, _)) in self.entries.iter().enumerate().skip(pos) {
                    self.index.insert(k.clone(), i);
                }
            }
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &V)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(k, _)| k.as_str())
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.iter().map(|(_, v)| v)
    }
}

/// A JS value as stored by the r188 USD parsers.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum UsdValue {
    /// JS `undefined` (array holes, missing tokens/paths, unparsed values).
    #[default]
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    /// Plain JS `Array`.
    Array(Vec<UsdValue>),
    /// `Float32Array`.
    Float32(Vec<f32>),
    /// `Float64Array`.
    Float64(Vec<f64>),
    /// `Int32Array`.
    Int32(Vec<i32>),
    /// `Uint32Array`.
    Uint32(Vec<u32>),
    /// Plain JS object (dictionary, variant selection map, JSON object).
    Dict(OrderedMap<UsdValue>),
    /// The `{ times, values }` record of a time-sampled attribute.
    TimeSamples {
        times: Vec<UsdValue>,
        values: Vec<UsdValue>,
    },
}

/// One entry of `specsByPath`.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub spec_type: i64,
    pub fields: OrderedMap<UsdValue>,
}

/// `{ specsByPath }` as returned by `USDAParser.parseData` and
/// `USDCParser.parseData`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct LayerData {
    pub specs_by_path: OrderedMap<Spec>,
}

pub const SPEC_ATTRIBUTE: i64 = 1;
pub const SPEC_PRIM: i64 = 6;
pub const SPEC_RELATIONSHIP: i64 = 8;

/// JS `Number::toString` for finite and special values.
pub fn js_number_to_string(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n.is_infinite() {
        return if n > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    if n == 0.0 {
        return "0".into();
    }
    let a = n.abs();
    if (1e-7..1e21).contains(&a) {
        // Rust Display prints the shortest round-trip digits without exponent.
        let s = format!("{n}");
        // JS switches to exponent form below 1e-6.
        if a < 1e-6 {
            return js_exp(n);
        }
        s
    } else {
        js_exp(n)
    }
}

fn js_exp(n: f64) -> String {
    let s = format!("{n:e}");
    match s.split_once('e') {
        Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
        _ => s,
    }
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

impl UsdValue {
    pub fn is_undefined(&self) -> bool {
        matches!(self, UsdValue::Undefined)
    }
    /// JS truthiness.
    pub fn truthy(&self) -> bool {
        match self {
            UsdValue::Undefined | UsdValue::Null => false,
            UsdValue::Bool(b) => *b,
            UsdValue::Number(n) => *n != 0.0 && !n.is_nan(),
            UsdValue::String(s) => !s.is_empty(),
            _ => true,
        }
    }
    /// `Array.isArray(v)` (typed arrays are not arrays).
    pub fn is_js_array(&self) -> bool {
        matches!(self, UsdValue::Array(_))
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            UsdValue::String(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_number(&self) -> Option<f64> {
        match self {
            UsdValue::Number(n) => Some(*n),
            _ => None,
        }
    }
    /// `v.length` for arrays, typed arrays and strings; `None` is `undefined`.
    pub fn length(&self) -> Option<usize> {
        match self {
            UsdValue::Array(a) => Some(a.len()),
            UsdValue::Float32(a) => Some(a.len()),
            UsdValue::Float64(a) => Some(a.len()),
            UsdValue::Int32(a) => Some(a.len()),
            UsdValue::Uint32(a) => Some(a.len()),
            UsdValue::String(s) => Some(utf16_len(s)),
            _ => None,
        }
    }
    /// `v.length > 0` with `undefined > 0 === false`.
    pub fn has_length(&self) -> bool {
        self.length().is_some_and(|n| n > 0)
    }
    /// `v[i]` for an integer index.
    pub fn index(&self, i: usize) -> UsdValue {
        match self {
            UsdValue::Array(a) => a.get(i).cloned().unwrap_or_default(),
            UsdValue::Float32(a) => a
                .get(i)
                .map_or(UsdValue::Undefined, |&x| UsdValue::Number(f64::from(x))),
            UsdValue::Float64(a) => a
                .get(i)
                .map_or(UsdValue::Undefined, |&x| UsdValue::Number(x)),
            UsdValue::Int32(a) => a
                .get(i)
                .map_or(UsdValue::Undefined, |&x| UsdValue::Number(f64::from(x))),
            UsdValue::Uint32(a) => a
                .get(i)
                .map_or(UsdValue::Undefined, |&x| UsdValue::Number(f64::from(x))),
            UsdValue::String(s) => {
                let units: Vec<u16> = s.encode_utf16().skip(i).take(1).collect();
                if units.is_empty() {
                    UsdValue::Undefined
                } else {
                    UsdValue::String(String::from_utf16_lossy(&units))
                }
            }
            _ => UsdValue::Undefined,
        }
    }
    /// `Number(v[i])`.
    pub fn num_at(&self, i: usize) -> f64 {
        match self {
            UsdValue::Float32(a) => a.get(i).map_or(f64::NAN, |&x| f64::from(x)),
            UsdValue::Float64(a) => a.get(i).copied().unwrap_or(f64::NAN),
            UsdValue::Int32(a) => a.get(i).map_or(f64::NAN, |&x| f64::from(x)),
            UsdValue::Uint32(a) => a.get(i).map_or(f64::NAN, |&x| f64::from(x)),
            UsdValue::Array(a) => a.get(i).map_or(f64::NAN, UsdValue::to_number),
            _ => self.index(i).to_number(),
        }
    }
    /// Property lookup on a plain object (`v.name`).
    pub fn prop(&self, name: &str) -> Option<&UsdValue> {
        match self {
            UsdValue::Dict(m) => m.get(name).filter(|v| !v.is_undefined()),
            _ => None,
        }
    }
    /// `String(v)` (arrays join with ",", objects give "[object Object]").
    pub fn js_to_string(&self) -> String {
        match self {
            UsdValue::Undefined => "undefined".into(),
            UsdValue::Null => "null".into(),
            UsdValue::Bool(b) => b.to_string(),
            UsdValue::Number(n) => js_number_to_string(*n),
            UsdValue::String(s) => s.clone(),
            UsdValue::Dict(_) | UsdValue::TimeSamples { .. } => "[object Object]".into(),
            _ => self.js_join(","),
        }
    }
    /// `Array.prototype.join` (undefined/null elements become "").
    pub fn js_join(&self, sep: &str) -> String {
        let n = self.length().unwrap_or(0);
        let mut out = String::new();
        for i in 0..n {
            if i > 0 {
                out.push_str(sep);
            }
            match self.index(i) {
                UsdValue::Undefined | UsdValue::Null => {}
                v => out.push_str(&v.js_to_string()),
            }
        }
        out
    }
    /// JS `ToNumber`.
    pub fn to_number(&self) -> f64 {
        match self {
            UsdValue::Undefined => f64::NAN,
            UsdValue::Null => 0.0,
            UsdValue::Bool(b) => f64::from(u8::from(*b)),
            UsdValue::Number(n) => *n,
            UsdValue::String(s) => js_to_number(s),
            UsdValue::Dict(_) | UsdValue::TimeSamples { .. } => f64::NAN,
            _ => js_to_number(&self.js_join(",")),
        }
    }
    /// Array-like contents coerced to numbers (`Number(v[i])` for every i).
    pub fn to_num_vec(&self) -> Option<Vec<f64>> {
        Some(match self {
            UsdValue::Float32(a) => a.iter().map(|&x| f64::from(x)).collect(),
            UsdValue::Float64(a) => a.clone(),
            UsdValue::Int32(a) => a.iter().map(|&x| f64::from(x)).collect(),
            UsdValue::Uint32(a) => a.iter().map(|&x| f64::from(x)).collect(),
            UsdValue::Array(a) => a.iter().map(UsdValue::to_number).collect(),
            UsdValue::String(_) => {
                let n = self.length()?;
                (0..n).map(|i| self.num_at(i)).collect()
            }
            _ => return None,
        })
    }
    /// JS strict equality against a number (`v === n`).
    pub fn strict_eq_num(&self, n: f64) -> bool {
        matches!(self, UsdValue::Number(x) if *x == n)
    }
}

/// `a[i]` on a numeric vector with a JS number index (`undefined`, i.e.
/// NaN, for non-integer, negative or out-of-range indices).
pub fn at(v: &[f64], i: f64) -> f64 {
    if i >= 0.0 && i.fract() == 0.0 && i < v.len() as f64 {
        v[i as usize]
    } else {
        f64::NAN
    }
}

/// Like [`at`] but distinguishes `undefined` (None).
pub fn at_opt(v: &[f64], i: f64) -> Option<f64> {
    if i >= 0.0 && i.fract() == 0.0 && i < v.len() as f64 {
        Some(v[i as usize])
    } else {
        None
    }
}

/// `String.prototype.trim` (JS white space includes U+FEFF).
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

pub fn js_trim_end(s: &str) -> &str {
    s.trim_end_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

pub fn js_is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// `\w`.
pub fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

// ---------------------------------------------------------------------------
// JSON.parse (used by USDAParser._parseAttributeValue for array values)
// ---------------------------------------------------------------------------

const MAX_JSON_DEPTH: usize = 128;

pub fn json_parse(s: &str) -> Result<UsdValue, ()> {
    let b = s.as_bytes();
    let mut p = JsonParser { s, b, i: 0 };
    p.ws();
    let v = p.value(0)?;
    p.ws();
    if p.i != b.len() {
        return Err(());
    }
    Ok(v)
}

struct JsonParser<'a> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
}

impl JsonParser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn lit(&mut self, s: &[u8]) -> bool {
        if self.b[self.i..].starts_with(s) {
            self.i += s.len();
            true
        } else {
            false
        }
    }
    fn value(&mut self, depth: usize) -> Result<UsdValue, ()> {
        if depth > MAX_JSON_DEPTH {
            return Err(());
        }
        let c = *self.b.get(self.i).ok_or(())?;
        match c {
            b'[' => {
                self.i += 1;
                let mut out = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(UsdValue::Array(out));
                }
                loop {
                    self.ws();
                    out.push(self.value(depth + 1)?);
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(UsdValue::Array(out));
                        }
                        _ => return Err(()),
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut out = OrderedMap::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(UsdValue::Dict(out));
                }
                loop {
                    self.ws();
                    if self.b.get(self.i) != Some(&b'"') {
                        return Err(());
                    }
                    let k = self.string()?;
                    self.ws();
                    if self.b.get(self.i) != Some(&b':') {
                        return Err(());
                    }
                    self.i += 1;
                    self.ws();
                    let v = self.value(depth + 1)?;
                    out.insert(k, v);
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(UsdValue::Dict(out));
                        }
                        _ => return Err(()),
                    }
                }
            }
            b'"' => Ok(UsdValue::String(self.string()?)),
            b't' if self.lit(b"true") => Ok(UsdValue::Bool(true)),
            b'f' if self.lit(b"false") => Ok(UsdValue::Bool(false)),
            b'n' if self.lit(b"null") => Ok(UsdValue::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(()),
        }
    }
    fn number(&mut self) -> Result<UsdValue, ()> {
        let start = self.i;
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        match self.b.get(self.i) {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                while self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
                    self.i += 1;
                }
            }
            _ => return Err(()),
        }
        if self.b.get(self.i) == Some(&b'.') {
            self.i += 1;
            if !self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
                return Err(());
            }
            while self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
                self.i += 1;
            }
        }
        if matches!(self.b.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.b.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
                return Err(());
            }
            while self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
                self.i += 1;
            }
        }
        let s = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| ())?;
        s.parse::<f64>().map(UsdValue::Number).map_err(|_| ())
    }
    fn hex4(&mut self) -> Result<u32, ()> {
        let s = self.b.get(self.i..self.i + 4).ok_or(())?;
        let s = std::str::from_utf8(s).map_err(|_| ())?;
        if !s.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(());
        }
        self.i += 4;
        u32::from_str_radix(s, 16).map_err(|_| ())
    }
    fn string(&mut self) -> Result<String, ()> {
        // Opening quote.
        self.i += 1;
        let mut out: Vec<u16> = Vec::new();
        loop {
            let c = *self.b.get(self.i).ok_or(())?;
            match c {
                b'"' => {
                    self.i += 1;
                    return Ok(String::from_utf16_lossy(&out));
                }
                b'\\' => {
                    self.i += 1;
                    let e = *self.b.get(self.i).ok_or(())?;
                    self.i += 1;
                    match e {
                        b'"' => out.push(0x22),
                        b'\\' => out.push(0x5c),
                        b'/' => out.push(0x2f),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0c),
                        b'n' => out.push(0x0a),
                        b'r' => out.push(0x0d),
                        b't' => out.push(0x09),
                        b'u' => {
                            let u = self.hex4()?;
                            out.push(u as u16);
                        }
                        _ => return Err(()),
                    }
                }
                0..=0x1f => return Err(()),
                _ => {
                    // Copy one UTF-8 scalar.
                    let ch = self
                        .s
                        .get(self.i..)
                        .and_then(|r| r.chars().next())
                        .ok_or(())?;
                    let mut buf = [0u16; 2];
                    out.extend_from_slice(ch.encode_utf16(&mut buf));
                    self.i += ch.len_utf8();
                }
            }
        }
    }
}
