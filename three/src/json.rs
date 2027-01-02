//! Restricted bounded JSON parser for static GLB input.
use crate::ImportError;
use std::collections::BTreeMap;

#[derive(Debug)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}
impl Json {
    pub fn get(&self, k: &str) -> Option<&Self> {
        match self {
            Self::Object(o) => o.get(k),
            _ => None,
        }
    }
    pub fn object(&self) -> Result<&BTreeMap<String, Json>, ImportError> {
        if let Self::Object(o) = self {
            Ok(o)
        } else {
            Err(ImportError::InvalidJson)
        }
    }
    pub fn array(&self) -> Result<&[Self], ImportError> {
        if let Self::Array(a) = self {
            Ok(a)
        } else {
            Err(ImportError::InvalidJson)
        }
    }
    pub fn string(&self) -> Result<&str, ImportError> {
        if let Self::String(s) = self {
            Ok(s)
        } else {
            Err(ImportError::InvalidJson)
        }
    }
    pub fn number(&self) -> Result<f64, ImportError> {
        if let Self::Number(n) = self {
            Ok(*n)
        } else {
            Err(ImportError::InvalidJson)
        }
    }
    pub fn boolean(&self) -> Result<bool, ImportError> {
        if let Self::Bool(b) = self {
            Ok(*b)
        } else {
            Err(ImportError::InvalidJson)
        }
    }
    pub fn uint(&self) -> Result<usize, ImportError> {
        let n = self.number()?;
        if n.fract() != 0.0 || !(0.0..=u32::MAX as f64).contains(&n) {
            return Err(ImportError::InvalidJson);
        }
        usize::try_from(n as u32).map_err(|_| ImportError::TooLarge)
    }
}
struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    count: usize,
}
impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }
    fn ws(&mut self) {
        while self
            .peek()
            .is_some_and(|b| matches!(b, b' ' | b'\n' | b'\r' | b'\t'))
        {
            self.pos += 1;
        }
    }
    fn take(&mut self, b: u8) -> Result<(), ImportError> {
        if self.peek() != Some(b) {
            return Err(ImportError::InvalidJson);
        }
        self.pos += 1;
        Ok(())
    }
    fn literal(&mut self, s: &[u8]) -> Result<(), ImportError> {
        if !self.bytes[self.pos..].starts_with(s) {
            return Err(ImportError::InvalidJson);
        }
        self.pos += s.len();
        Ok(())
    }
    fn hex4(&mut self) -> Result<u32, ImportError> {
        let mut n = 0;
        for _ in 0..4 {
            let c = self
                .peek()
                .and_then(|x| char::from(x).to_digit(16))
                .ok_or(ImportError::InvalidJson)?;
            self.pos += 1;
            n = n * 16 + c;
        }
        Ok(n)
    }
    fn string(&mut self) -> Result<String, ImportError> {
        self.take(b'"')?;
        let mut out = Vec::new();
        loop {
            let b = self.peek().ok_or(ImportError::InvalidJson)?;
            self.pos += 1;
            match b {
                b'"' => break,
                b'\\' => {
                    let e = self.peek().ok_or(ImportError::InvalidJson)?;
                    self.pos += 1;
                    match e {
                        b'"' | b'\\' | b'/' => out.push(e),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(10),
                        b'r' => out.push(13),
                        b't' => out.push(9),
                        b'u' => {
                            let mut n = self.hex4()?;
                            if (0xd800..=0xdbff).contains(&n) {
                                self.literal(b"\\u")?;
                                let lo = self.hex4()?;
                                if !(0xdc00..=0xdfff).contains(&lo) {
                                    return Err(ImportError::InvalidJson);
                                }
                                n = 0x10000 + ((n - 0xd800) << 10) + (lo - 0xdc00);
                            }
                            let ch = char::from_u32(n).ok_or(ImportError::InvalidJson)?;
                            let mut buf = [0u8; 4];
                            out.extend(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return Err(ImportError::InvalidJson),
                    }
                }
                0..=31 => return Err(ImportError::InvalidJson),
                b => out.push(b),
            }
            if out.len() > 1024 * 1024 {
                return Err(ImportError::TooLarge);
            }
        }
        String::from_utf8(out).map_err(|_| ImportError::InvalidJson)
    }
    fn digits(&mut self) -> Result<(), ImportError> {
        let start = self.pos;
        while self.peek().is_some_and(|b| b.is_ascii_digit()) {
            self.pos += 1;
        }
        if start == self.pos {
            Err(ImportError::InvalidJson)
        } else {
            Ok(())
        }
    }
    fn number(&mut self) -> Result<Json, ImportError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        if self.peek() == Some(b'0') {
            self.pos += 1;
        } else {
            self.digits()?;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            self.digits()?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            self.digits()?;
        }
        if self.pos - start > 128 {
            return Err(ImportError::TooLarge);
        }
        let n = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| ImportError::InvalidJson)?
            .parse::<f64>()
            .map_err(|_| ImportError::InvalidJson)?;
        if !n.is_finite() {
            return Err(ImportError::InvalidJson);
        }
        Ok(Json::Number(n))
    }
    fn value(&mut self, depth: u8) -> Result<Json, ImportError> {
        self.ws();
        self.count += 1;
        if depth > 64 || self.count > 1_000_000 {
            return Err(ImportError::TooLarge);
        }
        match self.peek() {
            Some(b'n') => {
                self.literal(b"null")?;
                Ok(Json::Null)
            }
            Some(b't') => {
                self.literal(b"true")?;
                Ok(Json::Bool(true))
            }
            Some(b'f') => {
                self.literal(b"false")?;
                Ok(Json::Bool(false))
            }
            Some(b'"') => self.string().map(Json::String),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b'[') => {
                self.pos += 1;
                self.ws();
                let mut a = Vec::new();
                if self.peek() != Some(b']') {
                    loop {
                        a.push(self.value(depth + 1)?);
                        self.ws();
                        if self.peek() != Some(b',') {
                            break;
                        }
                        self.pos += 1;
                    }
                }
                self.take(b']')?;
                Ok(Json::Array(a))
            }
            Some(b'{') => {
                self.pos += 1;
                self.ws();
                let mut a = BTreeMap::new();
                if self.peek() != Some(b'}') {
                    loop {
                        self.ws();
                        let key = self.string()?;
                        self.ws();
                        self.take(b':')?;
                        let value = self.value(depth + 1)?;
                        if a.insert(key, value).is_some() {
                            return Err(ImportError::InvalidJson);
                        }
                        self.ws();
                        if self.peek() != Some(b',') {
                            break;
                        }
                        self.pos += 1;
                    }
                }
                self.take(b'}')?;
                Ok(Json::Object(a))
            }
            _ => Err(ImportError::InvalidJson),
        }
    }
}
pub(crate) fn parse(bytes: &[u8]) -> Result<Json, ImportError> {
    if bytes.len() > 64 * 1024 * 1024 {
        return Err(ImportError::TooLarge);
    }
    let mut p = Parser {
        bytes,
        pos: 0,
        count: 0,
    };
    let value = p.value(0)?;
    p.ws();
    if p.pos != bytes.len() {
        return Err(ImportError::InvalidJson);
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escaped_unicode_and_invalid_tokens() {
        let j = parse(br#"{"name":"A\ud83d\udc08\n","items":[0,-1.2e3,true,null]}"#).unwrap();
        assert_eq!(j.get("name").unwrap().string().unwrap(), "A🐈\n");
        assert_eq!(
            j.get("items").unwrap().array().unwrap()[1]
                .number()
                .unwrap(),
            -1200.0
        );
        for malformed in [
            br#"{"a":1,"a":2}"#.as_slice(),
            br#""\ud800""#,
            br#"01"#,
            br#"1."#,
            br#"[1,]"#,
            br#"[1e]"#,
        ] {
            assert!(parse(malformed).is_err());
        }
    }
}
