//! Hand-written replacement for the chevrotain lexer/parser/visitor used by
//! r188 `VRMLLoader.js` (`createTokens`, `VRMLLexer`, `VRMLParser`,
//! `createVisitor`/`processField`).
//!
//! Lexing follows chevrotain 9.0.1 semantics as configured by the JS: token
//! patterns are tried in the JS `tokens` order at each position, the first
//! match wins, and a single (non-chained) `longer_alt` is consulted when the
//! matched token declares one. The grammar is LL(1) and is implemented as
//! recursive descent; chevrotain's error recovery is disabled in the JS, so
//! any lexing or parsing error is fatal (the JS throws as well).

use super::{
    VrmlError, VrmlField, VrmlFieldType, VrmlNode, VrmlRoute, VrmlTree, VrmlValue, MAX_DEPTH,
    MAX_VALUES,
};

/// `nodeTypes` of `createTokens()`, in JS order (the regex alternation is
/// ordered, so e.g. `CoordinateInterpolator` is tried before `Coordinate`).
const NODE_TYPES: [&str; 55] = [
    "Anchor",
    "Billboard",
    "Collision",
    "Group",
    "Transform",
    "Inline",
    "LOD",
    "Switch",
    "PerspectiveCamera",
    "OrthographicCamera",
    "AudioClip",
    "DirectionalLight",
    "PointLight",
    "Script",
    "Shape",
    "Sound",
    "SpotLight",
    "WorldInfo",
    "CylinderSensor",
    "PlaneSensor",
    "ProximitySensor",
    "SphereSensor",
    "TimeSensor",
    "TouchSensor",
    "VisibilitySensor",
    "Box",
    "Cone",
    "Cylinder",
    "ElevationGrid",
    "Extrusion",
    "IndexedFaceSet",
    "IndexedLineSet",
    "PointSet",
    "Sphere",
    "ColorInterpolator",
    "CoordinateInterpolator",
    "NormalInterpolator",
    "OrientationInterpolator",
    "PositionInterpolator",
    "ScalarInterpolator",
    "Color",
    "Coordinate",
    "Normal",
    "TextureCoordinate",
    "Appearance",
    "FontStyle",
    "ImageTexture",
    "Material",
    "MovieTexture",
    "PixelTexture",
    "TextureTransform",
    "Background",
    "Fog",
    "NavigationInfo",
    "Viewpoint",
];
// `Text` is the last alternative of the JS regex; kept separate so that the
// array above stays exactly the JS list minus its final entry.
const NODE_TYPE_TEXT: &str = "Text";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    NodeName,
    Def,
    Use,
    Route,
    To,
    True,
    False,
    Null,
    Version,
    Identifier,
    RouteIdentifier,
    Str,
    Hex,
    Number,
    LSquare,
    RSquare,
    LCurly,
    RCurly,
    Eof,
}

#[derive(Clone, Copy, Debug)]
struct Token {
    kind: Kind,
    start: usize,
    end: usize,
}

/// JavaScript `\s` (WhiteSpace + LineTerminator code points).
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
/// JavaScript regex `.` excludes these line terminators.
fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}
/// Characters excluded by both Identifier classes: `\0-\x20 " ' # + , . [ ] \ { }`.
fn id_excluded(c: char) -> bool {
    (c as u32) <= 0x20
        || matches!(
            c,
            '"' | '\'' | '#' | '+' | ',' | '.' | '[' | ']' | '\\' | '{' | '}'
        )
}
/// First char of Identifier / RouteIdentifier: additionally no digit and no `-`.
fn id_first(c: char) -> bool {
    !id_excluded(c) && !c.is_ascii_digit() && c != '-'
}
/// Following chars of Identifier (digits and `-` allowed).
fn id_rest(c: char) -> bool {
    !id_excluded(c)
}
/// Following chars of each RouteIdentifier half (digits allowed, `-` not).
fn route_rest(c: char) -> bool {
    !id_excluded(c) && c != '-'
}

fn identifier_len(s: &str) -> usize {
    let mut it = s.char_indices();
    match it.next() {
        Some((_, c)) if id_first(c) => {}
        _ => return 0,
    }
    for (i, c) in it {
        if !id_rest(c) {
            return i;
        }
    }
    s.len()
}

fn route_half(s: &str, from: usize) -> Option<usize> {
    let mut it = s[from..].char_indices();
    match it.next() {
        Some((_, c)) if id_first(c) => {}
        _ => return None,
    }
    for (i, c) in it {
        if !route_rest(c) {
            return Some(from + i);
        }
    }
    Some(s.len())
}

fn route_identifier_len(s: &str) -> usize {
    let Some(head) = route_half(s, 0) else {
        return 0;
    };
    if s.as_bytes().get(head) != Some(&b'.') {
        return 0;
    }
    route_half(s, head + 1).unwrap_or(0)
}

fn line_len(s: &str) -> usize {
    s.char_indices()
        .find(|&(_, c)| is_line_terminator(c))
        .map_or(s.len(), |(i, _)| i)
}

/// `"(?:[^\\"]|\\[bfnrtv"\\/]|\\u[0-9a-fA-F]{4})*"`
fn string_len(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.first() != Some(&b'"') {
        return None;
    }
    let mut i = 1;
    while i < b.len() {
        match b[i] {
            b'"' => return Some(i + 1),
            b'\\' => match b.get(i + 1) {
                Some(b'b' | b'f' | b'n' | b'r' | b't' | b'v' | b'"' | b'\\' | b'/') => i += 2,
                Some(b'u')
                    if b.len() >= i + 6 && b[i + 2..i + 6].iter().all(u8::is_ascii_hexdigit) =>
                {
                    i += 6
                }
                _ => return None,
            },
            _ => i += 1,
        }
    }
    None
}

/// `0[xX][0-9a-fA-F]+`
fn hex_len(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() < 3 || b[0] != b'0' || !(b[1] == b'x' || b[1] == b'X') {
        return None;
    }
    let n = b[2..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
    (n > 0).then_some(2 + n)
}

fn digits(b: &[u8], from: usize) -> usize {
    b.get(from..)
        .map_or(0, |r| r.iter().take_while(|c| c.is_ascii_digit()).count())
}

/// `[-+]?[0-9]*\.?[0-9]+([eE][-+]?[0-9]+)?` with JS backtracking semantics.
fn number_len(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut p = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        p = 1;
    }
    let d1 = digits(b, p);
    let q = p + d1;
    let mut end = if b.get(q) == Some(&b'.') && digits(b, q + 1) > 0 {
        q + 1 + digits(b, q + 1)
    } else if d1 > 0 {
        q
    } else {
        return None;
    };
    if matches!(b.get(end), Some(b'e' | b'E')) {
        let mut k = end + 1;
        if matches!(b.get(k), Some(b'+' | b'-')) {
            k += 1;
        }
        let d = digits(b, k);
        if d > 0 {
            end = k + d;
        }
    }
    Some(end)
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn emit(&mut self, kind: Kind, len: usize) -> Token {
        let t = Token {
            kind,
            start: self.pos,
            end: self.pos + len,
        };
        self.pos += len;
        t
    }
    /// Token with `longer_alt: Identifier`.
    fn keyword(&mut self, kind: Kind, len: usize) -> Token {
        let id = identifier_len(&self.src[self.pos..]);
        if id > len {
            self.emit(Kind::Identifier, id)
        } else {
            self.emit(kind, len)
        }
    }
    fn next(&mut self) -> Result<Token, VrmlError> {
        loop {
            let rest = &self.src[self.pos..];
            let Some(c) = rest.chars().next() else {
                return Ok(Token {
                    kind: Kind::Eof,
                    start: self.pos,
                    end: self.pos,
                });
            };
            // WhiteSpace: /[ ,\s]/ (skipped)
            if c == ' ' || c == ',' || is_js_space(c) {
                self.pos += c.len_utf8();
                continue;
            }
            // NodeName (longer_alt Identifier)
            if let Some(name) = NODE_TYPES
                .iter()
                .copied()
                .chain(std::iter::once(NODE_TYPE_TEXT))
                .find(|n| rest.starts_with(n))
            {
                return Ok(self.keyword(Kind::NodeName, name.len()));
            }
            for (kw, kind) in [
                ("DEF", Kind::Def),
                ("USE", Kind::Use),
                ("ROUTE", Kind::Route),
                ("TO", Kind::To),
            ] {
                if rest.starts_with(kw) {
                    return Ok(self.keyword(kind, kw.len()));
                }
            }
            // TRUE/FALSE/NULL have no longer_alt in the JS.
            for (kw, kind) in [
                ("TRUE", Kind::True),
                ("FALSE", Kind::False),
                ("NULL", Kind::Null),
            ] {
                if rest.starts_with(kw) {
                    return Ok(self.emit(kind, kw.len()));
                }
            }
            // Version: /#VRML.*/ (its longer_alt Identifier can never match '#')
            if rest.starts_with("#VRML") {
                return Ok(self.emit(Kind::Version, line_len(rest)));
            }
            // Identifier (longer_alt RouteIdentifier). A standalone
            // RouteIdentifier match is unreachable: it shares Identifier's
            // first-char class, so Identifier always matches first.
            let id = identifier_len(rest);
            if id > 0 {
                let route = route_identifier_len(rest);
                return Ok(if route > id {
                    self.emit(Kind::RouteIdentifier, route)
                } else {
                    self.emit(Kind::Identifier, id)
                });
            }
            if let Some(n) = string_len(rest) {
                return Ok(self.emit(Kind::Str, n));
            }
            if let Some(n) = hex_len(rest) {
                return Ok(self.emit(Kind::Hex, n));
            }
            if let Some(n) = number_len(rest) {
                return Ok(self.emit(Kind::Number, n));
            }
            match c {
                '[' => return Ok(self.emit(Kind::LSquare, 1)),
                ']' => return Ok(self.emit(Kind::RSquare, 1)),
                '{' => return Ok(self.emit(Kind::LCurly, 1)),
                '}' => return Ok(self.emit(Kind::RCurly, 1)),
                '#' => {
                    // Comment: /#.*/ (skipped)
                    self.pos += line_len(rest);
                    continue;
                }
                _ => return Err(VrmlError::Lex { offset: self.pos }),
            }
        }
    }
}

/// Values gathered per chevrotain CST key; flattened in `processField` order.
#[derive(Default)]
struct Collected {
    nodes: Vec<usize>,
    uses: Vec<String>,
    strings: Vec<String>,
    numbers: Vec<f64>,
    hexes: Vec<String>,
    trues: usize,
    falses: usize,
    nulls: usize,
}

impl Collected {
    /// `processField()`: categories are visited in the fixed order node, use,
    /// string, number, hex, true, false, null; each one overwrites `type` and
    /// appends its values, so source order is NOT preserved across categories.
    fn finish(self) -> (Option<VrmlFieldType>, Vec<VrmlValue>) {
        let mut ty = None;
        let mut values = Vec::new();
        if !self.nodes.is_empty() {
            ty = Some(VrmlFieldType::Node);
            values.extend(self.nodes.into_iter().map(VrmlValue::Node));
        }
        if !self.uses.is_empty() {
            ty = Some(VrmlFieldType::Use);
            values.extend(self.uses.into_iter().map(VrmlValue::Use));
        }
        if !self.strings.is_empty() {
            ty = Some(VrmlFieldType::String);
            values.extend(self.strings.into_iter().map(VrmlValue::String));
        }
        if !self.numbers.is_empty() {
            ty = Some(VrmlFieldType::Number);
            values.extend(self.numbers.into_iter().map(VrmlValue::Number));
        }
        if !self.hexes.is_empty() {
            ty = Some(VrmlFieldType::Hex);
            values.extend(self.hexes.into_iter().map(VrmlValue::Hex));
        }
        if self.trues > 0 {
            ty = Some(VrmlFieldType::Boolean);
            values.extend(std::iter::repeat_n(VrmlValue::Bool(true), self.trues));
        }
        if self.falses > 0 {
            ty = Some(VrmlFieldType::Boolean);
            values.extend(std::iter::repeat_n(VrmlValue::Bool(false), self.falses));
        }
        if self.nulls > 0 {
            ty = Some(VrmlFieldType::Null);
            values.extend(std::iter::repeat_n(VrmlValue::Null, self.nulls));
        }
        (ty, values)
    }
}

struct Parser<'a> {
    lex: Lexer<'a>,
    cur: Token,
    nodes: Vec<VrmlNode>,
    depth: usize,
    values: usize,
}

impl<'a> Parser<'a> {
    fn image(&self, t: Token) -> &'a str {
        &self.lex.src[t.start..t.end]
    }
    fn advance(&mut self) -> Result<Token, VrmlError> {
        let t = self.cur;
        self.cur = self.lex.next()?;
        Ok(t)
    }
    fn expect(&mut self, kind: Kind, message: &'static str) -> Result<Token, VrmlError> {
        if self.cur.kind != kind {
            return Err(VrmlError::Parse {
                offset: self.cur.start,
                message,
            });
        }
        self.advance()
    }
    fn count_value(&mut self) -> Result<(), VrmlError> {
        self.values += 1;
        if self.values > MAX_VALUES {
            return Err(VrmlError::Limit);
        }
        Ok(())
    }

    /// `vrml: version node+ route*` followed by EOF (chevrotain reports
    /// `NotAllInputParsedException` for trailing input).
    fn vrml(mut self) -> Result<VrmlTree, VrmlError> {
        let version = self.expect(Kind::Version, "expected #VRML version header")?;
        let version = self.image(version).to_string();
        let mut roots = Vec::new();
        if !matches!(self.cur.kind, Kind::Def | Kind::NodeName) {
            return Err(VrmlError::Parse {
                offset: self.cur.start,
                message: "expected at least one node",
            });
        }
        while matches!(self.cur.kind, Kind::Def | Kind::NodeName) {
            roots.push(self.node()?);
        }
        let mut routes = Vec::new();
        while self.cur.kind == Kind::Route {
            self.advance()?;
            let from = self.expect(Kind::RouteIdentifier, "expected ROUTE source")?;
            self.expect(Kind::To, "expected TO")?;
            let to = self.expect(Kind::RouteIdentifier, "expected ROUTE target")?;
            routes.push(VrmlRoute {
                from: self.image(from).to_string(),
                to: self.image(to).to_string(),
            });
        }
        if self.cur.kind != Kind::Eof {
            return Err(VrmlError::Parse {
                offset: self.cur.start,
                message: "redundant input, expecting EOF",
            });
        }
        Ok(VrmlTree {
            version,
            nodes: self.nodes,
            roots,
            routes,
        })
    }

    /// `node: def? NodeName '{' field* '}'`
    fn node(&mut self) -> Result<usize, VrmlError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(VrmlError::Limit);
        }
        let mut def = None;
        if self.cur.kind == Kind::Def {
            self.advance()?;
            def = Some(self.def_or_use_name("expected DEF name")?);
        }
        let name = self.expect(Kind::NodeName, "expected node type")?;
        let name = self.image(name).to_string();
        self.expect(Kind::LCurly, "expected '{'")?;
        let id = self.nodes.len();
        self.count_value()?;
        self.nodes.push(VrmlNode {
            name,
            def,
            fields: Vec::new(),
        });
        let mut fields = Vec::new();
        while self.cur.kind == Kind::Identifier {
            fields.push(self.field()?);
        }
        self.expect(Kind::RCurly, "expected '}'")?;
        self.nodes[id].fields = fields;
        self.depth -= 1;
        Ok(id)
    }

    fn def_or_use_name(&mut self, message: &'static str) -> Result<String, VrmlError> {
        if matches!(self.cur.kind, Kind::Identifier | Kind::NodeName) {
            let t = self.advance()?;
            Ok(self.image(t).to_string())
        } else {
            Err(VrmlError::Parse {
                offset: self.cur.start,
                message,
            })
        }
    }

    /// `field: Identifier (singleFieldValue | multiFieldValue)`
    fn field(&mut self) -> Result<VrmlField, VrmlError> {
        let name = self.advance()?;
        let name = self.image(name).to_string();
        let mut c = Collected::default();
        if self.cur.kind == Kind::LSquare {
            // multiFieldValue: '[' (node|use|String|Hex|Number|NULL)* ']'
            self.advance()?;
            while matches!(
                self.cur.kind,
                Kind::Def
                    | Kind::NodeName
                    | Kind::Use
                    | Kind::Str
                    | Kind::Hex
                    | Kind::Number
                    | Kind::Null
            ) {
                self.value(&mut c)?;
            }
            self.expect(Kind::RSquare, "expected ']'")?;
        } else {
            // singleFieldValue: (node|use|String|Hex|Number|TRUE|FALSE|NULL)+
            let first = |k: Kind| {
                matches!(
                    k,
                    Kind::Def
                        | Kind::NodeName
                        | Kind::Use
                        | Kind::Str
                        | Kind::Hex
                        | Kind::Number
                        | Kind::True
                        | Kind::False
                        | Kind::Null
                )
            };
            if !first(self.cur.kind) {
                return Err(VrmlError::Parse {
                    offset: self.cur.start,
                    message: "expected field value",
                });
            }
            while first(self.cur.kind) {
                self.value(&mut c)?;
            }
        }
        let (field_type, values) = c.finish();
        Ok(VrmlField {
            name,
            field_type,
            values,
        })
    }

    fn value(&mut self, c: &mut Collected) -> Result<(), VrmlError> {
        match self.cur.kind {
            Kind::Def | Kind::NodeName => {
                let id = self.node()?;
                c.nodes.push(id);
                return Ok(());
            }
            Kind::Use => {
                self.advance()?;
                let name = self.def_or_use_name("expected USE name")?;
                c.uses.push(name);
            }
            Kind::Str => {
                let t = self.advance()?;
                // stringLiteral.image.replace( /'|"/g, '' ): escapes stay verbatim.
                c.strings.push(
                    self.image(t)
                        .chars()
                        .filter(|&ch| ch != '\'' && ch != '"')
                        .collect(),
                );
            }
            Kind::Hex => {
                let t = self.advance()?;
                c.hexes.push(self.image(t).to_string());
            }
            Kind::Number => {
                let t = self.advance()?;
                c.numbers
                    .push(self.image(t).parse::<f64>().unwrap_or(f64::NAN));
            }
            Kind::True => {
                self.advance()?;
                c.trues += 1;
            }
            Kind::False => {
                self.advance()?;
                c.falses += 1;
            }
            Kind::Null => {
                self.advance()?;
                c.nulls += 1;
            }
            _ => {
                return Err(VrmlError::Parse {
                    offset: self.cur.start,
                    message: "unexpected token",
                })
            }
        }
        self.count_value()
    }
}

/// `generateVRMLTree()`: lex + parse + visit into the JSON-like node tree.
pub(super) fn parse_tree(text: &str) -> Result<VrmlTree, VrmlError> {
    let mut lex = Lexer { src: text, pos: 0 };
    let cur = lex.next()?;
    Parser {
        lex,
        cur,
        nodes: Vec::new(),
        depth: 0,
        values: 0,
    }
    .vrml()
}
