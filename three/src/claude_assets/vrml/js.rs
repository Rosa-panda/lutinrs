//! Minimal JavaScript value semantics needed to reproduce how r188
//! `VRMLLoader.js` treats raw field values (`fieldValues[ 0 ]` may be
//! `undefined`, a boolean, a number, a string, `null` or a node object).

use super::VrmlValue;

/// A raw JS value taken from `fieldValues[ i ]` (or a JS default).
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Jv {
    Undef,
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    /// A node / USE object.
    Obj,
}

impl Jv {
    pub fn from(v: Option<&VrmlValue>) -> Self {
        match v {
            None => Jv::Undef,
            Some(VrmlValue::Null) => Jv::Null,
            Some(VrmlValue::Bool(b)) => Jv::Bool(*b),
            Some(VrmlValue::Number(n)) => Jv::Num(*n),
            Some(VrmlValue::String(s) | VrmlValue::Hex(s)) => Jv::Str(s.clone()),
            Some(VrmlValue::Node(_) | VrmlValue::Use(_)) => Jv::Obj,
        }
    }
    /// JS truthiness.
    pub fn truthy(&self) -> bool {
        match self {
            Jv::Undef | Jv::Null => false,
            Jv::Bool(b) => *b,
            Jv::Num(n) => *n != 0.0 && !n.is_nan(),
            Jv::Str(s) => !s.is_empty(),
            Jv::Obj => true,
        }
    }
    /// `value === true`
    pub fn is_true(&self) -> bool {
        matches!(self, Jv::Bool(true))
    }
    /// `value === false`
    pub fn is_false(&self) -> bool {
        matches!(self, Jv::Bool(false))
    }
    /// JS `ToNumber`.
    pub fn num(&self) -> f64 {
        match self {
            Jv::Undef | Jv::Obj => f64::NAN,
            Jv::Null => 0.0,
            Jv::Bool(b) => f64::from(u8::from(*b)),
            Jv::Num(n) => *n,
            Jv::Str(s) => string_to_number(s),
        }
    }
    /// Value of a JS default parameter: `undefined` selects `default`.
    pub fn num_or(&self, default: f64) -> f64 {
        if *self == Jv::Undef {
            default
        } else {
            self.num()
        }
    }
}

/// JS `ToNumber` of `array[ i ]`.
pub(super) fn to_number(v: Option<&VrmlValue>) -> f64 {
    match v {
        None | Some(VrmlValue::Node(_) | VrmlValue::Use(_)) => f64::NAN,
        Some(VrmlValue::Null) => 0.0,
        Some(VrmlValue::Bool(b)) => f64::from(u8::from(*b)),
        Some(VrmlValue::Number(n)) => *n,
        Some(VrmlValue::String(s) | VrmlValue::Hex(s)) => string_to_number(s),
    }
}

fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// JS `Number( string )` (StringToNumber).
pub(super) fn string_to_number(s: &str) -> f64 {
    let t = s.trim_matches(is_js_space);
    if t.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ] {
        if let Some(d) = t.strip_prefix(prefix) {
            if d.is_empty() || !d.chars().all(|c| c.is_digit(radix)) {
                return f64::NAN;
            }
            return d.chars().fold(0.0, |acc, c| {
                acc * radix as f64 + c.to_digit(radix).map_or(0.0, f64::from)
            });
        }
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    if !t
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'))
    {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// JS `parseInt( string )` with no radix.
pub(super) fn parse_int(s: &str) -> f64 {
    let t = s.trim_start_matches(is_js_space);
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let (radix, t) = if let Some(r) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        (16, r)
    } else {
        (10, t)
    };
    let digits: Vec<u32> = t.chars().map_while(|c| c.to_digit(radix)).collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    let v = digits
        .iter()
        .fold(0.0, |acc, &d| acc * radix as f64 + d as f64);
    if neg {
        -v
    } else {
        v
    }
}

/// Approximate JS `String( value )` for a raw field value.
pub(super) fn to_js_string(v: &Jv) -> String {
    match v {
        Jv::Undef => "undefined".into(),
        Jv::Null => "null".into(),
        Jv::Bool(b) => b.to_string(),
        Jv::Num(n) => number_to_string(*n),
        Jv::Str(s) => s.clone(),
        Jv::Obj => "[object Object]".into(),
    }
}

fn number_to_string(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        }
    } else if n == n.trunc() && n.abs() < 1e21 {
        format!("{}", n as i128)
    } else {
        format!("{n}")
    }
}

/// JS `value1 === value2` for two array elements (objects compare unequal).
pub(super) fn strict_eq(a: Option<&VrmlValue>, b: Option<&VrmlValue>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(VrmlValue::Null), Some(VrmlValue::Null)) => true,
        (Some(VrmlValue::Bool(x)), Some(VrmlValue::Bool(y))) => x == y,
        (Some(VrmlValue::Number(x)), Some(VrmlValue::Number(y))) => x == y,
        (
            Some(VrmlValue::String(x) | VrmlValue::Hex(x)),
            Some(VrmlValue::String(y) | VrmlValue::Hex(y)),
        ) => x == y,
        _ => false,
    }
}

/// `Math.max( a, b )` (NaN-propagating).
pub(super) fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `Math.min( a, b )` (NaN-propagating).
pub(super) fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// JS `ToInt32`.
pub(super) fn to_int32(n: f64) -> i32 {
    if !n.is_finite() {
        return 0;
    }
    let m = n.trunc().rem_euclid(4_294_967_296.0);
    (m as u32) as i32
}

/// JS `ToUint8` (typed-array store into `Uint8Array`).
pub(super) fn to_uint8(n: f64) -> u8 {
    if !n.is_finite() {
        return 0;
    }
    n.trunc().rem_euclid(256.0) as u8
}

/// Number of integers `k >= 0` with `k < x` (`for ( k = 0; k < x; k ++ )`).
pub(super) fn loop_count(x: f64) -> f64 {
    if x > 0.0 {
        x.ceil()
    } else {
        0.0
    }
}
