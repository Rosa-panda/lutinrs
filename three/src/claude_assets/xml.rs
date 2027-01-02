//! Minimal bounded XML DOM used in place of the browser `DOMParser` by the
//! r188 XML-based loaders in this slice (AMF, 3MF, VTK XML). Elements,
//! attributes, character data, CDATA, comments, processing instructions and
//! the five predefined entities plus numeric character references. No DTD,
//! external entities or namespaces resolution (prefixes are kept verbatim).
use std::fmt;

const MAX_DEPTH: usize = 256;
const MAX_NODES: usize = 4_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum XmlError {
    Malformed(usize),
    Limit,
    Unsupported(&'static str),
}
impl fmt::Display for XmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "XML error: {self:?}")
    }
}
impl std::error::Error for XmlError {}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct XmlElement {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<XmlNode>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum XmlNode {
    Element(XmlElement),
    Text(String),
}

impl XmlElement {
    /// `getAttribute`.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    /// Element children (`children`).
    pub fn elements(&self) -> impl Iterator<Item = &XmlElement> {
        self.children.iter().filter_map(|c| match c {
            XmlNode::Element(e) => Some(e),
            XmlNode::Text(_) => None,
        })
    }
    /// Direct children with the given tag name (local name match allowed
    /// when `name` has no prefix).
    pub fn children_named<'a>(
        &'a self,
        name: &'a str,
    ) -> impl Iterator<Item = &'a XmlElement> + 'a {
        self.elements()
            .filter(move |e| e.name == name || local_name(&e.name) == name)
    }
    pub fn child(&self, name: &str) -> Option<&XmlElement> {
        self.elements()
            .find(|e| e.name == name || local_name(&e.name) == name)
    }
    /// `textContent`.
    pub fn text(&self) -> String {
        let mut s = String::new();
        self.collect_text(&mut s);
        s
    }
    fn collect_text(&self, out: &mut String) {
        for c in &self.children {
            match c {
                XmlNode::Text(t) => out.push_str(t),
                XmlNode::Element(e) => e.collect_text(out),
            }
        }
    }
    /// `querySelectorAll(name)` in document order (descendants only).
    pub fn descendants_named<'a>(&'a self, name: &str, out: &mut Vec<&'a XmlElement>) {
        for e in self.elements() {
            if e.name == name || local_name(&e.name) == name {
                out.push(e);
            }
            e.descendants_named(name, out);
        }
    }
}

pub fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn unescape(s: &str, at: usize) -> Result<String, XmlError> {
    if !s.contains('&') {
        return Ok(s.to_owned());
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let end = rest.find(';').ok_or(XmlError::Malformed(at))?;
        let ent = &rest[..end];
        let ch = match ent {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ if ent.starts_with("#x") || ent.starts_with("#X") => char::from_u32(
                u32::from_str_radix(&ent[2..], 16).map_err(|_| XmlError::Malformed(at))?,
            )
            .ok_or(XmlError::Malformed(at))?,
            _ if ent.starts_with('#') => {
                char::from_u32(ent[1..].parse().map_err(|_| XmlError::Malformed(at))?)
                    .ok_or(XmlError::Malformed(at))?
            }
            _ => return Err(XmlError::Unsupported("named entity")),
        };
        out.push(ch);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Parse a document and return its root element.
pub fn parse(text: &str) -> Result<XmlElement, XmlError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let b = text.as_bytes();
    let mut at = 0usize;
    let mut stack: Vec<XmlElement> = Vec::new();
    let mut root: Option<XmlElement> = None;
    let mut nodes = 0usize;
    while at < b.len() {
        if b[at] != b'<' {
            let end = text[at..].find('<').map_or(b.len(), |n| at + n);
            let raw = &text[at..end];
            if let Some(top) = stack.last_mut() {
                top.children.push(XmlNode::Text(unescape(raw, at)?));
            } else if !raw.trim().is_empty() {
                return Err(XmlError::Malformed(at));
            }
            at = end;
            continue;
        }
        let rest = &text[at..];
        if rest.starts_with("<!--") {
            at += rest.find("-->").ok_or(XmlError::Malformed(at))? + 3;
        } else if rest.starts_with("<![CDATA[") {
            let n = rest.find("]]>").ok_or(XmlError::Malformed(at))?;
            let top = stack.last_mut().ok_or(XmlError::Malformed(at))?;
            top.children.push(XmlNode::Text(rest[9..n].to_owned()));
            at += n + 3;
        } else if rest.starts_with("<?") {
            at += rest.find("?>").ok_or(XmlError::Malformed(at))? + 2;
        } else if rest.starts_with("<!DOCTYPE") || rest.starts_with("<!doctype") {
            if rest[..rest.find('>').ok_or(XmlError::Malformed(at))?].contains('[') {
                return Err(XmlError::Unsupported("internal DTD subset"));
            }
            at += rest.find('>').ok_or(XmlError::Malformed(at))? + 1;
        } else if let Some(r) = rest.strip_prefix("</") {
            let end = r.find('>').ok_or(XmlError::Malformed(at))?;
            let name = r[..end].trim();
            let el = stack.pop().ok_or(XmlError::Malformed(at))?;
            if el.name != name {
                return Err(XmlError::Malformed(at));
            }
            at += 2 + end + 1;
            match stack.last_mut() {
                Some(p) => p.children.push(XmlNode::Element(el)),
                None => {
                    if root.is_some() {
                        return Err(XmlError::Malformed(at));
                    }
                    root = Some(el);
                }
            }
        } else {
            at += 1;
            let start = at;
            while at < b.len() && !b[at].is_ascii_whitespace() && b[at] != b'>' && b[at] != b'/' {
                at += 1;
            }
            if start == at {
                return Err(XmlError::Malformed(at));
            }
            let mut el = XmlElement {
                name: text[start..at].to_owned(),
                ..Default::default()
            };
            let self_closing;
            loop {
                while at < b.len() && b[at].is_ascii_whitespace() {
                    at += 1;
                }
                if at >= b.len() {
                    return Err(XmlError::Malformed(at));
                }
                if b[at] == b'>' {
                    at += 1;
                    self_closing = false;
                    break;
                }
                if text[at..].starts_with("/>") {
                    at += 2;
                    self_closing = true;
                    break;
                }
                let ks = at;
                while at < b.len() && b[at] != b'=' && !b[at].is_ascii_whitespace() && b[at] != b'>'
                {
                    at += 1;
                }
                let key = text[ks..at].to_owned();
                while at < b.len() && b[at].is_ascii_whitespace() {
                    at += 1;
                }
                if b.get(at) != Some(&b'=') {
                    return Err(XmlError::Malformed(at));
                }
                at += 1;
                while at < b.len() && b[at].is_ascii_whitespace() {
                    at += 1;
                }
                let q = *b.get(at).ok_or(XmlError::Malformed(at))?;
                if q != b'"' && q != b'\'' {
                    return Err(XmlError::Malformed(at));
                }
                at += 1;
                let vs = at;
                let n = b[at..]
                    .iter()
                    .position(|&c| c == q)
                    .ok_or(XmlError::Malformed(at))?;
                at += n + 1;
                el.attributes.push((key, unescape(&text[vs..vs + n], vs)?));
                if el.attributes.len() > 4096 {
                    return Err(XmlError::Limit);
                }
            }
            nodes += 1;
            if nodes > MAX_NODES || stack.len() >= MAX_DEPTH {
                return Err(XmlError::Limit);
            }
            if self_closing {
                match stack.last_mut() {
                    Some(p) => p.children.push(XmlNode::Element(el)),
                    None => {
                        if root.is_some() {
                            return Err(XmlError::Malformed(at));
                        }
                        root = Some(el);
                    }
                }
            } else {
                stack.push(el);
            }
        }
    }
    if !stack.is_empty() {
        return Err(XmlError::Malformed(at));
    }
    root.ok_or(XmlError::Malformed(0))
}
