//! Port of r188 `examples/jsm/loaders/lwo/IFFParser.js` (class `IFFParser`,
//! `DataViewReader`, `stringOffset`). The JS parser writes into a tree of
//! plain JS objects through the moving `currentForm` / `parentForm` /
//! `currentNode` / `currentSurface` / `currentLayer` pointers; this port keeps
//! that shape as an arena of insertion-ordered objects ([`IffTree`]) so the
//! same pointer moves (including the quirky ones) produce the same tree.
//! The `Debugger` class only logs and is not ported.
use std::collections::HashMap;
use std::sync::Arc;

use super::LwoError;

/// Index of an object inside [`IffTree::objects`].
pub type ObjId = usize;
/// The tree root (`this.tree` in JS) is always object 0.
pub const ROOT: ObjId = 0;

/// A JS value as stored by the IFF parser.
#[derive(Clone, Debug, PartialEq)]
pub enum IffValue {
    /// JS `undefined` stored explicitly (e.g. `getString(0)` results,
    /// `points: this.currentPoints` before any PNTS chunk).
    Undefined,
    Bool(bool),
    Number(f64),
    String(String),
    /// Arrays built from F4 reads (points, uvs, pivot, getFloat32Array).
    F32Array(Arc<[f32]>),
    /// Arrays built from F8 reads (`getFloat64Array`).
    F64Array(Vec<f64>),
    /// Arrays of integer reads (VX indices, polygon dimensions, PTAG pairs).
    IndexArray(Vec<u32>),
    StringArray(Vec<String>),
    Object(ObjId),
    ObjectArray(Vec<ObjId>),
}

/// Insertion-ordered string-keyed map with JS own-property enumeration
/// order (array-index keys ascending first, then insertion order).
#[derive(Clone, Debug, PartialEq)]
pub struct JsMap<V> {
    entries: Vec<(String, V)>,
    index: HashMap<String, usize>,
}
impl<V> Default for JsMap<V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
        }
    }
}
impl<V> JsMap<V> {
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
    pub fn contains_key(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }
    /// JS `obj[key] = value`: an existing key keeps its position.
    pub fn insert(&mut self, key: String, value: V) {
        if let Some(&i) = self.index.get(&key) {
            self.entries[i].1 = value;
        } else {
            self.index.insert(key.clone(), self.entries.len());
            self.entries.push((key, value));
        }
    }
    /// Entries in insertion order.
    pub fn iter_insertion(&self) -> impl Iterator<Item = (&str, &V)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }
    /// Entries in JS `for ... in` / `Object.keys` order.
    pub fn iter_js(&self) -> impl Iterator<Item = (&str, &V)> {
        let mut numeric: Vec<(u32, usize)> = Vec::new();
        let mut other: Vec<usize> = Vec::new();
        for (i, (k, _)) in self.entries.iter().enumerate() {
            match array_index(k) {
                Some(n) => numeric.push((n, i)),
                None => other.push(i),
            }
        }
        numeric.sort_unstable();
        let order: Vec<usize> = numeric.into_iter().map(|(_, i)| i).chain(other).collect();
        order
            .into_iter()
            .map(move |i| (self.entries[i].0.as_str(), &self.entries[i].1))
    }
}

/// Canonical JS array index (`"0"`, `"17"`, < 2^32 - 1).
fn array_index(key: &str) -> Option<u32> {
    let b = key.as_bytes();
    if b.is_empty()
        || b.len() > 10
        || !b.iter().all(u8::is_ascii_digit)
        || (b.len() > 1 && b[0] == b'0')
    {
        return None;
    }
    let n: u64 = key.parse().ok()?;
    if n < u64::from(u32::MAX) {
        u32::try_from(n).ok()
    } else {
        None
    }
}

/// A JS object of the IFF tree.
pub type IffObject = JsMap<IffValue>;

/// The `lwoTree` produced by `IFFParser.parse`: an arena of objects, the
/// root (`ROOT`) holding `materials`, `layers`, `tags`, `textures`,
/// `format` and whatever else the chunk stream wrote at top level.
#[derive(Clone, Debug, PartialEq)]
pub struct IffTree {
    pub objects: Vec<IffObject>,
}
impl IffTree {
    fn new() -> Self {
        let mut tree = Self {
            objects: vec![IffObject::new()],
        };
        let materials = tree.alloc();
        tree.objects[ROOT].insert("materials".into(), IffValue::Object(materials));
        tree.objects[ROOT].insert("layers".into(), IffValue::ObjectArray(Vec::new()));
        tree.objects[ROOT].insert("tags".into(), IffValue::StringArray(Vec::new()));
        tree.objects[ROOT].insert("textures".into(), IffValue::ObjectArray(Vec::new()));
        tree
    }
    fn alloc(&mut self) -> ObjId {
        self.objects.push(IffObject::new());
        self.objects.len() - 1
    }
    pub fn root(&self) -> &IffObject {
        &self.objects[ROOT]
    }
    pub fn object(&self, id: ObjId) -> Option<&IffObject> {
        self.objects.get(id)
    }
    /// `tree.format` (`"LWO2"` or `"LWO3"`).
    pub fn format(&self) -> Option<&str> {
        match self.root().get("format") {
            Some(IffValue::String(s)) => Some(s),
            _ => None,
        }
    }
    /// JS `base[key]` read. Reading from `undefined` is a TypeError in JS and
    /// an error here; reading a property of a primitive or array yields
    /// `undefined` (array/string builtins such as `length` are not modelled).
    pub fn get_prop(
        &self,
        base: Option<&IffValue>,
        key: &str,
    ) -> Result<Option<&IffValue>, LwoError> {
        match base {
            None | Some(IffValue::Undefined) => {
                Err(LwoError::Malformed("property read of undefined"))
            }
            Some(IffValue::Object(id)) => Ok(self.objects.get(*id).and_then(|o| o.get(key))),
            Some(_) => Ok(None),
        }
    }
    /// JS `base[i]` read with an integer index; returns an owned element.
    pub fn index_value(
        &self,
        base: Option<&IffValue>,
        i: usize,
    ) -> Result<Option<IffValue>, LwoError> {
        Ok(match base {
            None | Some(IffValue::Undefined) => {
                return Err(LwoError::Malformed("index read of undefined"))
            }
            Some(IffValue::F32Array(a)) => a.get(i).map(|&x| IffValue::Number(f64::from(x))),
            Some(IffValue::F64Array(a)) => a.get(i).map(|&x| IffValue::Number(x)),
            Some(IffValue::IndexArray(a)) => a.get(i).map(|&x| IffValue::Number(f64::from(x))),
            Some(IffValue::StringArray(a)) => a.get(i).cloned().map(IffValue::String),
            Some(IffValue::ObjectArray(a)) => a.get(i).map(|&x| IffValue::Object(x)),
            Some(IffValue::String(s)) => s
                .encode_utf16()
                .nth(i)
                .map(|u| IffValue::String(String::from_utf16_lossy(&[u]))),
            Some(IffValue::Object(id)) => self
                .objects
                .get(*id)
                .and_then(|o| o.get(&i.to_string()))
                .cloned(),
            Some(IffValue::Number(_) | IffValue::Bool(_)) => None,
        })
    }
}

/// JS truthiness of a possibly-missing value.
pub fn truthy(v: Option<&IffValue>) -> bool {
    match v {
        None | Some(IffValue::Undefined) => false,
        Some(IffValue::Bool(b)) => *b,
        Some(IffValue::Number(n)) => *n != 0.0 && !n.is_nan(),
        Some(IffValue::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}
/// `v === undefined`.
pub fn is_undefined(v: Option<&IffValue>) -> bool {
    matches!(v, None | Some(IffValue::Undefined))
}
/// JS `ToNumber` (arrays go through their string form, so only
/// single-element numeric arrays convert to a number).
pub fn to_number(v: Option<&IffValue>) -> f64 {
    match v {
        None | Some(IffValue::Undefined) => f64::NAN,
        Some(IffValue::Bool(b)) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Some(IffValue::Number(n)) => *n,
        Some(IffValue::String(s)) => string_to_number(s),
        Some(IffValue::F32Array(a)) => match a.len() {
            0 => 0.0,
            1 => f64::from(a[0]),
            _ => f64::NAN,
        },
        Some(IffValue::F64Array(a)) => match a.len() {
            0 => 0.0,
            1 => a[0],
            _ => f64::NAN,
        },
        Some(IffValue::IndexArray(a)) => match a.len() {
            0 => 0.0,
            1 => f64::from(a[0]),
            _ => f64::NAN,
        },
        Some(IffValue::StringArray(a)) => match a.len() {
            0 => 0.0,
            1 => string_to_number(&a[0]),
            _ => f64::NAN,
        },
        Some(IffValue::ObjectArray(a)) => {
            if a.is_empty() {
                0.0
            } else {
                f64::NAN
            }
        }
        Some(IffValue::Object(_)) => f64::NAN,
    }
}
fn string_to_number(s: &str) -> f64 {
    let t = s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let lower = t.to_ascii_lowercase();
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            return u128::from_str_radix(rest, radix).map_or(f64::NAN, |n| n as f64);
        }
    }
    if t.bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'))
    {
        t.parse::<f64>().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}
/// JS `a === b` for the value kinds the loader compares.
pub fn strict_eq(a: Option<&IffValue>, b: Option<&IffValue>) -> bool {
    match (a, b) {
        (None | Some(IffValue::Undefined), None | Some(IffValue::Undefined)) => true,
        (Some(IffValue::Number(x)), Some(IffValue::Number(y))) => x == y,
        (Some(IffValue::String(x)), Some(IffValue::String(y))) => x == y,
        (Some(IffValue::Bool(x)), Some(IffValue::Bool(y))) => x == y,
        (Some(IffValue::Object(x)), Some(IffValue::Object(y))) => x == y,
        _ => false,
    }
}

/// `stringOffset`: JS string length (UTF-16 units) + null + pad.
pub fn string_offset(s: &str) -> i64 {
    let n = s.encode_utf16().count() as i64;
    n + 1 + ((n + 1) % 2)
}

/// `DataViewReader` (big-endian). The offset is signed because the JS
/// reader can be moved backwards (`skip( length - 4 )` with tiny lengths);
/// any read outside the buffer is a JS RangeError, reported as `Truncated`.
pub struct Reader<'a> {
    data: &'a [u8],
    pub offset: i64,
}
impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, offset: 0 }
    }
    pub fn size(&self) -> i64 {
        self.data.len() as i64
    }
    pub fn set_offset(&mut self, offset: i64) {
        // JS: only 0 < offset < byteLength is accepted, otherwise console.error.
        if offset > 0 && offset < self.size() {
            self.offset = offset;
        }
    }
    pub fn end_of_file(&self) -> bool {
        self.offset >= self.size()
    }
    pub fn skip(&mut self, length: i64) {
        self.offset = self.offset.saturating_add(length);
    }
    /// Bytes available from the current offset (0 when outside the buffer).
    pub fn remaining(&self) -> i64 {
        if self.offset < 0 || self.offset > self.size() {
            0
        } else {
            self.size() - self.offset
        }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], LwoError> {
        if self.offset < 0 {
            return Err(LwoError::Truncated);
        }
        let start = usize::try_from(self.offset).map_err(|_| LwoError::Truncated)?;
        let end = start.checked_add(n).ok_or(LwoError::Truncated)?;
        let bytes = self.data.get(start..end).ok_or(LwoError::Truncated)?;
        self.offset += n as i64;
        Ok(bytes)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], LwoError> {
        let b = self.take(N)?;
        let mut out = [0u8; N];
        out.copy_from_slice(b);
        Ok(out)
    }
    pub fn get_uint8(&mut self) -> Result<u8, LwoError> {
        Ok(self.array::<1>()?[0])
    }
    pub fn get_uint16(&mut self) -> Result<u16, LwoError> {
        Ok(u16::from_be_bytes(self.array()?))
    }
    pub fn get_int32(&mut self) -> Result<i32, LwoError> {
        Ok(i32::from_be_bytes(self.array()?))
    }
    pub fn get_uint32(&mut self) -> Result<u32, LwoError> {
        Ok(u32::from_be_bytes(self.array()?))
    }
    /// `getUint64`: low word first, then high word, combined as a double.
    pub fn get_uint64(&mut self) -> Result<f64, LwoError> {
        let low = f64::from(self.get_uint32()?);
        let high = f64::from(self.get_uint32()?);
        Ok(high * 4_294_967_296.0 + low)
    }
    pub fn get_float32(&mut self) -> Result<f32, LwoError> {
        Ok(f32::from_be_bytes(self.array()?))
    }
    pub fn get_float32_array(&mut self, size: usize) -> Result<Vec<f32>, LwoError> {
        (0..size).map(|_| self.get_float32()).collect()
    }
    pub fn get_float64(&mut self) -> Result<f64, LwoError> {
        Ok(f64::from_be_bytes(self.array()?))
    }
    pub fn get_float64_array(&mut self, size: usize) -> Result<Vec<f64>, LwoError> {
        (0..size).map(|_| self.get_float64()).collect()
    }
    /// `getVariableLengthIndex` (VX).
    pub fn get_variable_length_index(&mut self) -> Result<u32, LwoError> {
        let first = self.get_uint8()?;
        if first == 255 {
            let a = u32::from(self.get_uint8()?);
            let b = u32::from(self.get_uint8()?);
            let c = u32::from(self.get_uint8()?);
            return Ok(a * 65536 + b * 256 + c);
        }
        Ok(u32::from(first) * 256 + u32::from(self.get_uint8()?))
    }
    pub fn get_id_tag(&mut self) -> Result<String, LwoError> {
        let b = self.take(4)?;
        Ok(decode(b))
    }
    /// `getString( size )` with an explicit size: `size === 0` returns
    /// `undefined` (`None`) and does not move the offset.
    pub fn get_string_sized(&mut self, size: i64) -> Result<Option<String>, LwoError> {
        if size == 0 {
            return Ok(None);
        }
        let n = usize::try_from(size).map_err(|_| LwoError::Truncated)?;
        Ok(Some(decode(self.take(n)?)))
    }
    /// `getString()`: null-terminated, padded to an even length.
    pub fn get_string(&mut self) -> Result<String, LwoError> {
        if self.offset < 0 || self.offset >= self.size() {
            return Err(LwoError::Truncated);
        }
        let start = usize::try_from(self.offset).map_err(|_| LwoError::Truncated)?;
        let rest = &self.data[start..];
        let end = rest
            .iter()
            .position(|&b| b == 0)
            .ok_or(LwoError::Truncated)?;
        let result = decode(&rest[..end]);
        let mut length = end as i64 + 1;
        length += length % 2;
        self.skip(length);
        Ok(result)
    }
    /// `getStringArray( size )`; a zero size is a JS TypeError
    /// (`undefined.split`).
    pub fn get_string_array(&mut self, size: i64) -> Result<Vec<String>, LwoError> {
        let s = self
            .get_string_sized(size)?
            .ok_or(LwoError::Malformed("TAGS: empty string array"))?;
        Ok(s.split('\0')
            .filter(|x| !x.is_empty())
            .map(str::to_owned)
            .collect())
    }
}

/// `TextDecoder().decode` (UTF-8, replacement characters, leading BOM
/// stripped).
fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8_lossy(bytes).into_owned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Lwo2,
    Lwo3,
}

/// State of `IFFParser`. Pointer fields are `None` where JS holds
/// `undefined`.
pub struct IffParser<'a> {
    pub reader: Reader<'a>,
    pub tree: IffTree,
    pub format: Format,
    pub current_layer: ObjId,
    pub current_form: Option<ObjId>,
    pub parent_form: Option<ObjId>,
    pub current_form_end: Option<i64>,
    pub current_surface: Option<ObjId>,
    pub current_node: Option<ObjId>,
    pub current_points: Option<Arc<[f32]>>,
}

const SKIPPED_FORMS: &[&str] = &[
    "ISEQ", "ANIM", "STCC", "VPVL", "VPRM", "NROT", "WRPW", "WRPH", "FUNC", "FALL", "OPAC", "GRAD",
    "ENVS", "VMOP", "VMBG", "OMAX", "STEX", "CKBG", "CKEY", "VMLA", "VMLB",
];
const TRANSPARENT_FORMS: &[&str] = &[
    "META", "NNDS", "NODS", "NDTA", "ADAT", "AOVS", "BLOK", "IBGC", "IOPC", "IIMG", "TXTR",
];

impl<'a> IffParser<'a> {
    /// `IFFParser.parse( buffer )`. JS returns `undefined` when the top FORM
    /// is missing or not LWO2/LWO3, which makes `LWOLoader.parse` throw; both
    /// cases are errors here.
    pub fn parse(data: &'a [u8]) -> Result<IffTree, LwoError> {
        let reader = Reader::new(data);
        let mut p = IffParser {
            reader,
            tree: IffTree::new(),
            format: Format::Lwo2,
            current_layer: ROOT,
            current_form: Some(ROOT),
            parent_form: None,
            current_form_end: None,
            current_surface: None,
            current_node: None,
            current_points: None,
        };
        p.parse_top_form()?;
        while !p.reader.end_of_file() {
            let before = p.reader.offset;
            match p.format {
                Format::Lwo2 => super::lwo2::parse_block(&mut p)?,
                Format::Lwo3 => super::lwo3::parse_block(&mut p)?,
            }
            // Defensive: every JS block path consumes bytes; never loop.
            if p.reader.offset <= before {
                return Err(LwoError::Malformed("block parser made no progress"));
            }
        }
        Ok(p.tree)
    }

    fn parse_top_form(&mut self) -> Result<(), LwoError> {
        let top = self.reader.get_id_tag()?;
        if top != "FORM" {
            return Err(LwoError::Malformed("Top-level FORM missing"));
        }
        let _length = self.reader.get_uint32()?;
        let ty = self.reader.get_id_tag()?;
        self.format = match ty.as_str() {
            "LWO2" => Format::Lwo2,
            "LWO3" => Format::Lwo3,
            _ => {
                return Err(LwoError::Unsupported(
                    "top-level FORM type is not LWO2 or LWO3",
                ))
            }
        };
        self.tree.objects[ROOT].insert("format".into(), IffValue::String(ty));
        Ok(())
    }

    // ---- tree helpers -------------------------------------------------

    pub fn new_object(&mut self, entries: Vec<(&str, IffValue)>) -> ObjId {
        let id = self.tree.alloc();
        for (k, v) in entries {
            self.tree.objects[id].insert(k.to_owned(), v);
        }
        id
    }
    /// JS `target[key] = value`; writing into `undefined` is a TypeError.
    pub fn set(
        &mut self,
        target: Option<ObjId>,
        key: &str,
        value: IffValue,
    ) -> Result<(), LwoError> {
        let id = target.ok_or(LwoError::Malformed("property write on undefined"))?;
        self.tree.objects[id].insert(key.to_owned(), value);
        Ok(())
    }
    fn prop(&self, target: Option<ObjId>, key: &str) -> Result<Option<&IffValue>, LwoError> {
        let id = target.ok_or(LwoError::Malformed("property read of undefined"))?;
        Ok(self.tree.objects[id].get(key))
    }
    /// `target[key]` used as the next form pointer. `undefined` stays
    /// `None`; a primitive would make later strict-mode writes throw and is
    /// rejected immediately.
    pub fn child(&self, target: Option<ObjId>, key: &str) -> Result<Option<ObjId>, LwoError> {
        match self.prop(target, key)? {
            None | Some(IffValue::Undefined) => Ok(None),
            Some(IffValue::Object(id)) => Ok(Some(*id)),
            Some(_) => Err(LwoError::Malformed("form property is not an object")),
        }
    }
    fn require_child(&self, target: Option<ObjId>, key: &str) -> Result<ObjId, LwoError> {
        self.child(target, key)?
            .ok_or(LwoError::Malformed("property read of undefined"))
    }
    fn push_object(&mut self, target: ObjId, key: &str, value: ObjId) -> Result<(), LwoError> {
        match self.tree.objects[target].entries_mut(key) {
            Some(IffValue::ObjectArray(list)) => {
                list.push(value);
                Ok(())
            }
            _ => Err(LwoError::Malformed("push on a non-array value")),
        }
    }
    /// `if ( ! form[key] ) form[key] = []; form[key].push( string )`.
    pub fn push_string(&mut self, key: &str) -> Result<(), LwoError> {
        let target = self.current_form;
        if !truthy(self.prop(target, key)?) {
            self.set(target, key, IffValue::StringArray(Vec::new()))?;
        }
        let s = self.reader.get_string()?;
        let id = target.ok_or(LwoError::Malformed("property write on undefined"))?;
        match self.tree.objects[id].entries_mut(key) {
            Some(IffValue::StringArray(list)) => {
                list.push(s);
                Ok(())
            }
            _ => Err(LwoError::Malformed("push on a non-array value")),
        }
    }
    /// `this.currentSurface.attributes[key] = value`.
    pub fn set_surface_attribute(&mut self, key: &str, value: IffValue) -> Result<(), LwoError> {
        let surface = self
            .current_surface
            .ok_or(LwoError::Malformed("surface chunk outside SURF"))?;
        let attributes = self.require_child(Some(surface), "attributes")?;
        self.set(Some(attributes), key, value)
    }
    /// `this.currentSurface[key] = value`.
    pub fn set_surface(&mut self, key: &str, value: IffValue) -> Result<(), LwoError> {
        let surface = self
            .current_surface
            .ok_or(LwoError::Malformed("surface chunk outside SURF"))?;
        self.set(Some(surface), key, value)
    }
    /// `currentSurface.attributes[key] = { value: x }`.
    pub fn set_surface_value_attribute(
        &mut self,
        key: &str,
        value: IffValue,
    ) -> Result<(), LwoError> {
        let obj = self.new_object(vec![("value", value)]);
        self.set_surface_attribute(key, IffValue::Object(obj))
    }
    fn materials_object(&self) -> Result<ObjId, LwoError> {
        self.require_child(Some(ROOT), "materials")
    }

    // ---- FORM parsing -------------------------------------------------

    /// `parseForm( length )`. The LWO2 `CLIP` case re-enters `parseForm`
    /// as a tail call; that recursion is a loop here.
    pub fn parse_form(&mut self, length: i64) -> Result<(), LwoError> {
        let mut ty = self.reader.get_id_tag()?;
        while ty == "CLIP" && self.format == Format::Lwo2 {
            ty = self.reader.get_id_tag()?;
        }
        let t = ty.as_str();
        if SKIPPED_FORMS.contains(&t) {
            self.skip_form(length);
            return Ok(());
        }
        if TRANSPARENT_FORMS.contains(&t) {
            return Ok(());
        }
        match t {
            "IFAL" | "ISCL" | "IPOS" | "IROT" | "IBMP" | "IUTD" | "IVTD" => {
                self.parse_texture_node_attribute(t)?
            }
            "ENVL" => self.parse_envelope(length),
            "CLIP" => self.parse_clip(length)?,
            "STIL" => self.parse_image()?,
            "XREF" => {
                self.reader.skip(8);
                let index = self.reader.get_uint32()?;
                let ref_name = self.reader.get_string()?;
                let obj = self.new_object(vec![
                    ("index", IffValue::Number(f64::from(index))),
                    ("refName", IffValue::String(ref_name)),
                ]);
                self.set(self.current_form, "referenceTexture", IffValue::Object(obj))?;
            }
            "IMST" => self.parse_image_state_form()?,
            "SURF" => self.parse_surface_form(length)?,
            "VALU" => self.parse_value_form()?,
            "NTAG" => self.parse_sub_node(length)?,
            "ATTR" | "SATR" => self.setup_form("attributes", length)?,
            "NCON" => self.parse_connections(length)?,
            "SSHA" => {
                self.parent_form = self.current_form;
                self.current_form = self.current_surface;
                self.setup_form("surfaceShader", length)?;
            }
            "SSHD" => self.setup_form("surfaceShaderData", length)?,
            "ENTR" => self.parse_entry_form(length)?,
            "IMAP" => self.parse_image_map(length)?,
            "TAMP" => self.parse_xval("amplitude", length)?,
            "TMAP" => self.setup_form("textureMap", length)?,
            "CNTR" => self.parse_xval3("center", length)?,
            "SIZE" => self.parse_xval3("scale", length)?,
            "ROTA" => self.parse_xval3("rotation", length)?,
            _ => self.parse_unknown_form(length),
        }
        Ok(())
    }

    fn setup_form(&mut self, ty: &str, length: i64) -> Result<(), LwoError> {
        if self.current_form.is_none() {
            self.current_form = self.current_node;
        }
        self.current_form_end = Some(self.reader.offset + length);
        self.parent_form = self.current_form;
        if !truthy(self.prop(self.current_form, ty)?) {
            let obj = self.new_object(Vec::new());
            self.set(self.current_form, ty, IffValue::Object(obj))?;
            self.current_form = Some(obj);
        } else {
            // JS: console.warn( 'form already exists on parent' ) and reuse it.
            self.current_form = self.child(self.current_form, ty)?;
        }
        Ok(())
    }

    fn skip_form(&mut self, length: i64) {
        self.reader.skip(length - 4);
    }

    fn parse_unknown_form(&mut self, length: i64) {
        self.reader.skip(length - 4);
    }

    fn parse_surface_form(&mut self, length: i64) -> Result<(), LwoError> {
        self.reader.skip(8);
        let name = self.reader.get_string()?;
        let source = self.reader.get_string()?;
        let attributes = self.new_object(Vec::new());
        let connections = self.new_object(Vec::new());
        let nodes = self.new_object(Vec::new());
        let surface = self.new_object(vec![
            ("attributes", IffValue::Object(attributes)),
            ("connections", IffValue::Object(connections)),
            ("name", IffValue::String(name.clone())),
            ("inputName", IffValue::String(name.clone())),
            ("nodes", IffValue::Object(nodes)),
            ("source", IffValue::String(source)),
        ]);
        let materials = self.materials_object()?;
        self.set(Some(materials), &name, IffValue::Object(surface))?;
        self.current_surface = Some(surface);
        self.parent_form = Some(materials);
        self.current_form = Some(surface);
        self.current_form_end = Some(self.reader.offset + length);
        Ok(())
    }

    /// `parseSurfaceLwo2` (the LWO2 `SURF` chunk).
    pub fn parse_surface_lwo2(&mut self, length: i64) -> Result<(), LwoError> {
        let name = self.reader.get_string()?;
        let source = self.reader.get_string()?;
        let attributes = self.new_object(Vec::new());
        let connections = self.new_object(Vec::new());
        let nodes = self.new_object(Vec::new());
        let surface = self.new_object(vec![
            ("attributes", IffValue::Object(attributes)),
            ("connections", IffValue::Object(connections)),
            ("name", IffValue::String(name.clone())),
            ("nodes", IffValue::Object(nodes)),
            ("source", IffValue::String(source)),
        ]);
        let materials = self.materials_object()?;
        self.set(Some(materials), &name, IffValue::Object(surface))?;
        self.current_surface = Some(surface);
        self.parent_form = Some(materials);
        self.current_form = Some(surface);
        self.current_form_end = Some(self.reader.offset + length);
        Ok(())
    }

    fn parse_sub_node(&mut self, length: i64) -> Result<(), LwoError> {
        self.reader.skip(8);
        let name = self.reader.get_string()?;
        let node = self.new_object(vec![("name", IffValue::String(name))]);
        self.current_form = Some(node);
        self.current_node = Some(node);
        self.current_form_end = Some(self.reader.offset + length);
        Ok(())
    }

    fn parse_connections(&mut self, length: i64) -> Result<(), LwoError> {
        self.current_form_end = Some(self.reader.offset + length);
        self.parent_form = self.current_form;
        let surface = self
            .current_surface
            .ok_or(LwoError::Malformed("NCON outside SURF"))?;
        self.current_form = self.child(Some(surface), "connections")?;
        Ok(())
    }

    fn parse_entry_form(&mut self, length: i64) -> Result<(), LwoError> {
        self.reader.skip(8);
        let name = self.reader.get_string()?;
        let node = self
            .current_node
            .ok_or(LwoError::Malformed("ENTR outside a node"))?;
        self.current_form = self.child(Some(node), "attributes")?;
        self.setup_form(&name, length)
    }

    fn parse_value_form(&mut self) -> Result<(), LwoError> {
        self.reader.skip(8);
        let value_type = self.reader.get_string()?;
        let value = match value_type.as_str() {
            "double" => IffValue::Number(self.reader.get_uint64()?),
            "int" => IffValue::Number(f64::from(self.reader.get_uint32()?)),
            "vparam" => {
                self.reader.skip(24);
                IffValue::Number(self.reader.get_float64()?)
            }
            "vparam3" => {
                self.reader.skip(24);
                IffValue::F64Array(self.reader.get_float64_array(3)?)
            }
            _ => return Ok(()),
        };
        self.set(self.current_form, "value", value)
    }

    fn parse_image_state_form(&mut self) -> Result<(), LwoError> {
        self.reader.skip(8);
        let v = self.reader.get_float32()?;
        self.set(
            self.current_form,
            "mipMapLevel",
            IffValue::Number(f64::from(v)),
        )
    }

    fn parse_image_map(&mut self, length: i64) -> Result<(), LwoError> {
        self.current_form_end = Some(self.reader.offset + length);
        self.parent_form = self.current_form;
        if !truthy(self.prop(self.current_form, "maps")?) {
            self.set(self.current_form, "maps", IffValue::ObjectArray(Vec::new()))?;
        }
        let map = self.new_object(Vec::new());
        let form = self
            .current_form
            .ok_or(LwoError::Malformed("property write on undefined"))?;
        self.push_object(form, "maps", map)?;
        self.current_form = Some(map);
        self.reader.skip(10);
        Ok(())
    }

    fn parse_texture_node_attribute(&mut self, ty: &str) -> Result<(), LwoError> {
        self.reader.skip(28);
        self.reader.skip(20);
        let node = self.current_node;
        let (key, value) = match ty {
            "ISCL" => (
                "scale",
                IffValue::F32Array(self.reader.get_float32_array(3)?.into()),
            ),
            "IPOS" => (
                "position",
                IffValue::F32Array(self.reader.get_float32_array(3)?.into()),
            ),
            "IROT" => (
                "rotation",
                IffValue::F32Array(self.reader.get_float32_array(3)?.into()),
            ),
            "IFAL" => (
                "falloff",
                IffValue::F32Array(self.reader.get_float32_array(3)?.into()),
            ),
            "IBMP" => (
                "amplitude",
                IffValue::Number(f64::from(self.reader.get_float32()?)),
            ),
            "IUTD" => (
                "uTiles",
                IffValue::Number(f64::from(self.reader.get_float32()?)),
            ),
            _ => (
                "vTiles",
                IffValue::Number(f64::from(self.reader.get_float32()?)),
            ),
        };
        self.set(node, key, value)?;
        self.reader.skip(2);
        Ok(())
    }

    fn parse_envelope(&mut self, length: i64) {
        self.reader.skip(length - 4);
    }

    // ---- CHUNK parsing ------------------------------------------------

    /// `parseClip` (LWO3 `CLIP` form).
    fn parse_clip(&mut self, length: i64) -> Result<(), LwoError> {
        let tag = self.reader.get_id_tag()?;
        if tag == "FORM" {
            self.reader.skip(16);
            let node = self.current_node;
            let name = self.reader.get_string()?;
            return self.set(node, "fileName", IffValue::String(name));
        }
        self.reader.set_offset(self.reader.offset - 4);
        self.current_form_end = Some(self.reader.offset + length);
        self.parent_form = self.current_form;
        self.reader.skip(8);
        let index = self.reader.get_uint32()?;
        let texture = self.new_object(vec![("index", IffValue::Number(f64::from(index)))]);
        self.push_object(ROOT, "textures", texture)?;
        self.current_form = Some(texture);
        Ok(())
    }

    /// `parseClipLwo2` (LWO2 `CLIP` chunk).
    pub fn parse_clip_lwo2(&mut self, length: i64) -> Result<(), LwoError> {
        let index = self.reader.get_uint32()?;
        let mut file_name = String::new();
        loop {
            let tag = self.reader.get_id_tag()?;
            let n_length = self.reader.get_uint16()?;
            if tag == "STIL" {
                file_name = self.reader.get_string()?;
                break;
            }
            if i64::from(n_length) >= length {
                break;
            }
        }
        let texture = self.new_object(vec![
            ("index", IffValue::Number(f64::from(index))),
            ("fileName", IffValue::String(file_name)),
        ]);
        self.push_object(ROOT, "textures", texture)?;
        self.current_form = Some(texture);
        Ok(())
    }

    fn parse_image(&mut self) -> Result<(), LwoError> {
        self.reader.skip(8);
        let name = self.reader.get_string()?;
        self.set(self.current_form, "fileName", IffValue::String(name))
    }

    fn parse_xval(&mut self, ty: &str, length: i64) -> Result<(), LwoError> {
        let end_offset = self.reader.offset + length - 4;
        self.reader.skip(8);
        let v = self.reader.get_float32()?;
        self.set(self.current_form, ty, IffValue::Number(f64::from(v)))?;
        self.reader.set_offset(end_offset);
        Ok(())
    }

    fn parse_xval3(&mut self, ty: &str, length: i64) -> Result<(), LwoError> {
        let end_offset = self.reader.offset + length - 4;
        self.reader.skip(8);
        let x = self.reader.get_float32()?;
        let y = self.reader.get_float32()?;
        let z = self.reader.get_float32()?;
        let obj = self.new_object(vec![
            ("x", IffValue::Number(f64::from(x))),
            ("y", IffValue::Number(f64::from(y))),
            ("z", IffValue::Number(f64::from(z))),
        ]);
        self.set(self.current_form, ty, IffValue::Object(obj))?;
        self.reader.set_offset(end_offset);
        Ok(())
    }

    /// `parseObjectTag` (OTAG).
    pub fn parse_object_tag(&mut self) -> Result<(), LwoError> {
        if !truthy(self.tree.root().get("objectTags")) {
            let obj = self.new_object(Vec::new());
            self.set(Some(ROOT), "objectTags", IffValue::Object(obj))?;
        }
        let tags = self.require_child(Some(ROOT), "objectTags")?;
        let key = self.reader.get_id_tag()?;
        let tag_string = self.reader.get_string()?;
        let obj = self.new_object(vec![("tagString", IffValue::String(tag_string))]);
        self.set(Some(tags), &key, IffValue::Object(obj))
    }

    /// `parseLayer` (LAYR).
    pub fn parse_layer(&mut self, length: i64) -> Result<(), LwoError> {
        let number = self.reader.get_uint16()?;
        let flags = self.reader.get_uint16()?;
        let pivot = self.reader.get_float32_array(3)?;
        let name = self.reader.get_string()?;
        let parsed_length = 16 + string_offset(&name);
        let layer = self.new_object(vec![
            ("number", IffValue::Number(f64::from(number))),
            ("flags", IffValue::Number(f64::from(flags))),
            (
                "pivot",
                IffValue::F32Array(vec![-pivot[0], pivot[1], pivot[2]].into()),
            ),
            ("name", IffValue::String(name)),
        ]);
        self.push_object(ROOT, "layers", layer)?;
        self.current_layer = layer;
        let parent = if parsed_length < length {
            f64::from(self.reader.get_uint16()?)
        } else {
            -1.0
        };
        self.set(Some(layer), "parent", IffValue::Number(parent))
    }

    /// `parsePoints` (PNTS): x -> -x.
    pub fn parse_points(&mut self, length: i64) -> Result<(), LwoError> {
        // JS loops `for ( i = 0; i < length / 4; i += 3 )`: ceil(length / 12)
        // triples, possibly reading past the chunk.
        let triples = if length <= 0 { 0 } else { (length + 11) / 12 };
        if triples.saturating_mul(12) > self.reader.remaining() {
            return Err(LwoError::Truncated);
        }
        let count = usize::try_from(triples).map_err(|_| LwoError::Limit)?;
        let mut points = Vec::with_capacity(count * 3);
        for _ in 0..count {
            let x = self.reader.get_float32()?;
            let y = self.reader.get_float32()?;
            let z = self.reader.get_float32()?;
            points.extend([-x, y, z]);
        }
        self.current_points = Some(points.into());
        Ok(())
    }

    /// `parseVertexMapping` (VMAP / VMAD).
    pub fn parse_vertex_mapping(
        &mut self,
        length: i64,
        discontinuous: bool,
    ) -> Result<(), LwoError> {
        let final_offset = self.reader.offset + length;
        let channel_name = self.reader.get_string()?;
        if self.reader.offset == final_offset {
            return self.set(
                self.current_form,
                "UVChannel",
                IffValue::String(channel_name),
            );
        }
        self.reader
            .set_offset(self.reader.offset - string_offset(&channel_name));
        let ty = self.reader.get_id_tag()?;
        self.reader.get_uint16()?;
        let name = self.reader.get_string()?;
        let remaining_length = length - 6 - string_offset(&name);
        match ty.as_str() {
            "TXUV" => self.parse_uv_mapping(name, final_offset, discontinuous)?,
            "MORF" | "SPOT" => self.parse_morph_targets(name, final_offset, &ty)?,
            // APSL NORM WGHT MNVW PICK 'RGB ' RGBA and unknown types are skipped.
            _ => self.reader.skip(remaining_length),
        }
        Ok(())
    }

    fn layer_map(&mut self, key: &str) -> Result<ObjId, LwoError> {
        let layer = Some(self.current_layer);
        if !truthy(self.prop(layer, key)?) {
            let obj = self.new_object(Vec::new());
            self.set(layer, key, IffValue::Object(obj))?;
        }
        self.require_child(layer, key)
    }

    fn parse_uv_mapping(
        &mut self,
        name: String,
        final_offset: i64,
        discontinuous: bool,
    ) -> Result<(), LwoError> {
        let mut uv_indices = Vec::new();
        let mut poly_indices = Vec::new();
        let mut uvs = Vec::new();
        while self.reader.offset < final_offset {
            uv_indices.push(self.reader.get_variable_length_index()?);
            if discontinuous {
                poly_indices.push(self.reader.get_variable_length_index()?);
            }
            uvs.push(self.reader.get_float32()?);
            uvs.push(self.reader.get_float32()?);
        }
        let entry = if discontinuous {
            self.new_object(vec![
                ("uvIndices", IffValue::IndexArray(uv_indices)),
                ("polyIndices", IffValue::IndexArray(poly_indices)),
                ("uvs", IffValue::F32Array(uvs.into())),
            ])
        } else {
            self.new_object(vec![
                ("uvIndices", IffValue::IndexArray(uv_indices)),
                ("uvs", IffValue::F32Array(uvs.into())),
            ])
        };
        let map = self.layer_map(if discontinuous {
            "discontinuousUVs"
        } else {
            "uvs"
        })?;
        self.set(Some(map), &name, IffValue::Object(entry))
    }

    /// `parseMorphTargets`: z -> -z (as in JS, unlike PNTS which flips x).
    fn parse_morph_targets(
        &mut self,
        name: String,
        final_offset: i64,
        ty: &str,
    ) -> Result<(), LwoError> {
        let kind = if ty == "MORF" { "relative" } else { "absolute" };
        let mut indices = Vec::new();
        let mut points = Vec::new();
        while self.reader.offset < final_offset {
            indices.push(self.reader.get_variable_length_index()?);
            let x = self.reader.get_float32()?;
            let y = self.reader.get_float32()?;
            let z = self.reader.get_float32()?;
            points.extend([x, y, -z]);
        }
        let entry = self.new_object(vec![
            ("indices", IffValue::IndexArray(indices)),
            ("points", IffValue::F32Array(points.into())),
            ("type", IffValue::String(kind.into())),
        ]);
        let map = self.layer_map("morphTargets")?;
        self.set(Some(map), &name, IffValue::Object(entry))
    }

    /// `parsePolygonList` (POLS).
    pub fn parse_polygon_list(&mut self, length: i64) -> Result<(), LwoError> {
        let final_offset = self.reader.offset + length;
        let ty = self.reader.get_id_tag()?;
        let mut indices = Vec::new();
        let mut polygon_dimensions = Vec::new();
        while self.reader.offset < final_offset {
            let numverts = self.reader.get_uint16()? & 1023;
            polygon_dimensions.push(u32::from(numverts));
            for _ in 0..numverts {
                indices.push(self.reader.get_variable_length_index()?);
            }
        }
        let ty = match polygon_dimensions.first() {
            Some(1) => "points".to_owned(),
            Some(2) => "lines".to_owned(),
            _ => ty,
        };
        let points = self
            .current_points
            .clone()
            .map_or(IffValue::Undefined, IffValue::F32Array);
        let geometry = self.new_object(vec![
            ("type", IffValue::String(ty)),
            ("vertexIndices", IffValue::IndexArray(indices)),
            (
                "polygonDimensions",
                IffValue::IndexArray(polygon_dimensions),
            ),
            ("points", points),
        ]);
        self.set(
            Some(self.current_layer),
            "geometry",
            IffValue::Object(geometry),
        )
    }

    /// `parseTagStrings` (TAGS).
    pub fn parse_tag_strings(&mut self, length: i64) -> Result<(), LwoError> {
        let tags = self.reader.get_string_array(length)?;
        self.set(Some(ROOT), "tags", IffValue::StringArray(tags))
    }

    /// `parsePolygonTagMapping` (PTAG); only SURF tags are kept.
    pub fn parse_polygon_tag_mapping(&mut self, length: i64) -> Result<(), LwoError> {
        let final_offset = self.reader.offset + length;
        let ty = self.reader.get_id_tag()?;
        if ty == "SURF" {
            self.parse_material_indices(final_offset)
        } else {
            self.reader.skip(length - 4);
            Ok(())
        }
    }

    fn parse_material_indices(&mut self, final_offset: i64) -> Result<(), LwoError> {
        let geometry = self.require_child(Some(self.current_layer), "geometry")?;
        let mut material_indices = Vec::new();
        while self.reader.offset < final_offset {
            let polygon_index = self.reader.get_variable_length_index()?;
            let material_index = self.reader.get_uint16()?;
            material_indices.push(polygon_index);
            material_indices.push(u32::from(material_index));
        }
        self.set(
            Some(geometry),
            "materialIndices",
            IffValue::IndexArray(material_indices),
        )
    }

    /// `parseUnknownCHUNK`: stores the chunk as a decoded string on the
    /// current form (`undefined` for a zero-length chunk).
    pub fn parse_unknown_chunk(&mut self, block_id: &str, length: i64) -> Result<(), LwoError> {
        let data = self
            .reader
            .get_string_sized(length)?
            .map_or(IffValue::Undefined, IffValue::String);
        self.set(self.current_form, block_id, data)
    }

    /// Chunks whose handling is identical in LWO2Parser and LWO3Parser.
    /// Returns `false` when `block_id` is not one of them.
    pub fn parse_common_chunk(&mut self, block_id: &str, length: i64) -> Result<bool, LwoError> {
        match block_id {
            "IPIX" | "IMIP" | "IMOD" | "AMOD" | "IINV" | "INCR" | "IAXS" | "IFOT" | "ITIM"
            | "IWRL" | "IUTI" | "IINX" | "IINY" | "IINZ" | "IREF" => {
                if length == 4 {
                    let node = self.current_node;
                    let v = self.reader.get_int32()?;
                    self.set(node, block_id, IffValue::Number(f64::from(v)))?;
                } else {
                    self.reader.skip(length);
                }
            }
            "OTAG" => self.parse_object_tag()?,
            "LAYR" => self.parse_layer(length)?,
            "PNTS" => self.parse_points(length)?,
            "VMAP" => self.parse_vertex_mapping(length, false)?,
            "POLS" => self.parse_polygon_list(length)?,
            "TAGS" => self.parse_tag_strings(length)?,
            "PTAG" => self.parse_polygon_tag_mapping(length)?,
            "VMAD" => self.parse_vertex_mapping(length, true)?,
            "DESC" => {
                let s = self.reader.get_string()?;
                self.set(self.current_form, "description", IffValue::String(s))?;
            }
            "TEXT" | "CMNT" | "NCOM" => {
                let s = self.reader.get_string()?;
                self.set(self.current_form, "comment", IffValue::String(s))?;
            }
            "NAME" => {
                let s = self.reader.get_string()?;
                self.set(self.current_form, "channelName", IffValue::String(s))?;
            }
            "WRAP" => {
                let w = self.reader.get_uint16()?;
                let h = self.reader.get_uint16()?;
                let obj = self.new_object(vec![
                    ("w", IffValue::Number(f64::from(w))),
                    ("h", IffValue::Number(f64::from(h))),
                ]);
                self.set(self.current_form, "wrap", IffValue::Object(obj))?;
            }
            "IMAG" => {
                let i = self.reader.get_variable_length_index()?;
                self.set(
                    self.current_form,
                    "imageIndex",
                    IffValue::Number(f64::from(i)),
                )?;
            }
            "OREF" => {
                let s = self.reader.get_string()?;
                self.set(self.current_form, "referenceObject", IffValue::String(s))?;
            }
            "ROID" => {
                let v = self.reader.get_uint32()?;
                self.set(
                    self.current_form,
                    "referenceObjectID",
                    IffValue::Number(f64::from(v)),
                )?;
            }
            "SSHN" => {
                let s = self.reader.get_string()?;
                self.set_surface("surfaceShaderName", IffValue::String(s))?;
            }
            "AOVN" => {
                let s = self.reader.get_string()?;
                self.set_surface("surfaceCustomAOVName", IffValue::String(s))?;
            }
            "NSTA" => {
                let v = self.reader.get_uint16()?;
                self.set(
                    self.current_form,
                    "disabled",
                    IffValue::Number(f64::from(v)),
                )?;
            }
            "NRNM" => {
                let s = self.reader.get_string()?;
                self.set(self.current_form, "realName", IffValue::String(s))?;
            }
            "NNME" => {
                let s = self.reader.get_string()?;
                let form = self.current_form;
                self.set(form, "refName", IffValue::String(s.clone()))?;
                let surface = self
                    .current_surface
                    .ok_or(LwoError::Malformed("NNME outside SURF"))?;
                let nodes = self.require_child(Some(surface), "nodes")?;
                let form = form.ok_or(LwoError::Malformed("property read of undefined"))?;
                self.set(Some(nodes), &s, IffValue::Object(form))?;
            }
            "INME" => self.push_string("nodeName")?,
            "IINN" => self.push_string("inputNodeName")?,
            "IINM" => self.push_string("inputName")?,
            "IONM" => self.push_string("inputOutputName")?,
            "FNAM" => {
                let s = self.reader.get_string()?;
                self.set(self.current_form, "fileName", IffValue::String(s))?;
            }
            "CHAN" => {
                if length == 4 {
                    let s = self.reader.get_id_tag()?;
                    self.set(self.current_form, "textureChannel", IffValue::String(s))?;
                } else {
                    self.reader.skip(length);
                }
            }
            "SMAN" => {
                let max_smoothing_angle = self.reader.get_float32()?;
                self.set_surface_attribute(
                    "smooth",
                    IffValue::Bool(max_smoothing_angle >= 0.0 || max_smoothing_angle.is_nan()),
                )?;
            }
            "COLR" => {
                let v = self.reader.get_float32_array(3)?;
                self.set_surface_value_attribute("Color", IffValue::F32Array(v.into()))?;
                self.reader.skip(2);
            }
            "LUMI" | "SPEC" | "DIFF" | "REFL" | "GLOS" => {
                let key = match block_id {
                    "LUMI" => "Luminosity",
                    "SPEC" => "Specular",
                    "DIFF" => "Diffuse",
                    "REFL" => "Reflection",
                    _ => "Glossiness",
                };
                let v = self.reader.get_float32()?;
                self.set_surface_value_attribute(key, IffValue::Number(f64::from(v)))?;
                self.reader.skip(2);
            }
            "TRAN" | "BUMP" | "RIND" => {
                let key = match block_id {
                    "TRAN" => "opacity",
                    "BUMP" => "bumpStrength",
                    _ => "refractiveIndex",
                };
                let v = self.reader.get_float32()?;
                self.set_surface_attribute(key, IffValue::Number(f64::from(v)))?;
                self.reader.skip(2);
            }
            "SIDE" => {
                let v = self.reader.get_uint16()?;
                self.set_surface_attribute("side", IffValue::Number(f64::from(v)))?;
            }
            "RIMG" => {
                let v = self.reader.get_variable_length_index()?;
                self.set_surface_attribute("reflectionMap", IffValue::Number(f64::from(v)))?;
            }
            "TIMG" => {
                let v = self.reader.get_variable_length_index()?;
                self.set_surface_attribute("refractionMap", IffValue::Number(f64::from(v)))?;
            }
            "IUVI" => {
                let node = self.current_node;
                let s = self
                    .reader
                    .get_string_sized(length)?
                    .map_or(IffValue::Undefined, IffValue::String);
                self.set(node, "UVChannel", s)?;
            }
            "IUTL" => {
                let node = self.current_node;
                let v = self.reader.get_uint32()?;
                self.set(node, "widthWrappingMode", IffValue::Number(f64::from(v)))?;
            }
            "IVTL" => {
                let node = self.current_node;
                let v = self.reader.get_uint32()?;
                self.set(node, "heightWrappingMode", IffValue::Number(f64::from(v)))?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// End-of-block check shared by both block parsers.
    pub fn close_form_if_done(&mut self) {
        if let Some(end) = self.current_form_end {
            if self.reader.offset >= end {
                self.current_form = self.parent_form;
            }
        }
    }
}

impl<V> JsMap<V> {
    fn entries_mut(&mut self, key: &str) -> Option<&mut V> {
        let i = *self.index.get(key)?;
        Some(&mut self.entries[i].1)
    }
}
