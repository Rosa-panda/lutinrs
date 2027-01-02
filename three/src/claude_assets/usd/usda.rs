//! Port of r188 `examples/jsm/loaders/usd/USDAParser.js`: comment/multiline
//! preprocessing, the line-based `parseText` object tree (including the
//! `VALUE_METADATA` side table), and `parseData` (specsByPath building,
//! attribute value parsing, skel elementSize inference).
use super::value::{
    is_word, js_is_space, js_trim, js_trim_end, json_parse, LayerData, OrderedMap, Spec, UsdValue,
    SPEC_ATTRIBUTE, SPEC_PRIM, SPEC_RELATIONSHIP,
};
use super::UsdError;
use crate::claude_assets::amf::js_parse_float;

const MAX_DEPTH: usize = 1024;
const MAX_OBJECTS: usize = 4_000_000;

#[derive(Clone, Debug)]
enum Node {
    Str(String),
    Obj(usize),
}

#[derive(Default)]
struct Obj {
    map: OrderedMap<Node>,
    /// `target[VALUE_METADATA]`: lhs -> metadata object.
    meta: Option<usize>,
}

#[derive(Clone, Copy)]
enum Target {
    Obj(usize),
    /// A string primitive used as a group (assignment throws in strict JS).
    Str,
    /// `undefined` (stack underflow after `)`).
    Undef,
}

struct Tree {
    arena: Vec<Obj>,
}

impl Tree {
    fn new_obj(&mut self) -> Result<usize, UsdError> {
        if self.arena.len() >= MAX_OBJECTS {
            return Err(UsdError::Limit);
        }
        self.arena.push(Obj::default());
        Ok(self.arena.len() - 1)
    }
    fn assign(&mut self, target: Target, key: &str, value: Node) -> Result<(), UsdError> {
        match target {
            Target::Obj(i) => {
                self.arena[i].map.insert(key, value);
                Ok(())
            }
            Target::Str => Err(UsdError::Malformed(
                "USDA: property assignment on a string value",
            )),
            Target::Undef => Err(UsdError::Malformed(
                "USDA: property assignment on undefined",
            )),
        }
    }
}

fn node_target(n: &Node) -> Target {
    match n {
        Node::Obj(i) => Target::Obj(*i),
        Node::Str(_) => Target::Str,
    }
}

/// `USDAParser` (r188).
#[derive(Clone, Copy, Debug, Default)]
pub struct USDAParser;

impl USDAParser {
    pub fn new() -> Self {
        Self
    }

    fn parse_text(&self, text: &str) -> Result<Tree, UsdError> {
        let text = preprocess(text);
        let mut tree = Tree {
            arena: vec![Obj::default()],
        };
        let mut string: Option<String> = None;
        let mut target = Target::Obj(0);
        let mut stack: Vec<Target> = vec![Target::Obj(0)];

        for line in text.split('\n') {
            if line.contains('=') {
                let Some(eq) = find_assignment_operator(line) else {
                    string = Some(js_trim(line).to_owned());
                    continue;
                };
                let lhs = js_trim(&line[..eq]).to_owned();
                let rhs = js_trim(&line[eq + 1..]);
                if rhs.ends_with('{') {
                    let group = tree.new_obj()?;
                    stack.push(Target::Obj(group));
                    tree.assign(target, &lhs, Node::Obj(group))?;
                    target = Target::Obj(group);
                } else if let Some(stripped) = rhs.strip_suffix('(') {
                    let values = js_trim(stripped).to_owned();
                    tree.assign(target, &lhs, Node::Str(values))?;
                    let meta = tree.new_obj()?;
                    let Target::Obj(t) = target else {
                        return Err(UsdError::Malformed("USDA: metadata on non-object"));
                    };
                    let table = match tree.arena[t].meta {
                        Some(m) => m,
                        None => {
                            let m = tree.new_obj()?;
                            tree.arena[t].meta = Some(m);
                            m
                        }
                    };
                    tree.arena[table].map.insert(lhs, Node::Obj(meta));
                    stack.push(Target::Obj(meta));
                    target = Target::Obj(meta);
                } else {
                    tree.assign(target, &lhs, Node::Str(rhs.to_owned()))?;
                }
            } else if line.contains(':') {
                // Dictionary entries like "0: [(...)...]" for timeSamples.
                let colon = line.find(':').unwrap_or(0);
                let key = js_trim(&line[..colon]);
                let value = js_trim(&line[colon + 1..]);
                if is_time_key(key) {
                    tree.assign(target, key, Node::Str(value.to_owned()))?;
                }
            } else if let Some(stripped) = line.strip_suffix('{') {
                let s = js_trim(stripped);
                if !s.is_empty() {
                    string = Some(s.to_owned());
                }
                let key = string.clone().unwrap_or_else(|| "null".to_owned());
                let existing = match target {
                    Target::Obj(i) => tree.arena[i].map.get(&key).cloned(),
                    Target::Str => None,
                    Target::Undef => {
                        return Err(UsdError::Malformed("USDA: property read on undefined"))
                    }
                };
                let group = match existing {
                    Some(Node::Obj(i)) => Node::Obj(i),
                    Some(Node::Str(s)) if !s.is_empty() => Node::Str(s),
                    _ => Node::Obj(tree.new_obj()?),
                };
                stack.push(node_target(&group));
                let gt = node_target(&group);
                tree.assign(target, &key, group)?;
                target = gt;
            } else if line.ends_with('}') {
                stack.pop();
                if stack.is_empty() {
                    continue;
                }
                target = *stack.last().unwrap_or(&Target::Undef);
            } else if line.ends_with('(') {
                let meta = tree.new_obj()?;
                stack.push(Target::Obj(meta));
                let head = js_trim(line.split('(').next().unwrap_or(""));
                if !head.is_empty() {
                    string = Some(head.to_owned());
                }
                let key = string.clone().unwrap_or_else(|| "null".to_owned());
                tree.assign(target, &key, Node::Obj(meta))?;
                target = Target::Obj(meta);
            } else if line.ends_with(')') {
                stack.pop();
                target = stack.last().copied().unwrap_or(Target::Undef);
            } else if !js_trim(line).is_empty() {
                string = Some(js_trim(line).to_owned());
            }
            if stack.len() > MAX_DEPTH * 4 {
                return Err(UsdError::Limit);
            }
        }
        Ok(tree)
    }

    /// `parseData(text)`: USDA text to specsByPath.
    pub fn parse_data(&self, text: &str) -> Result<LayerData, UsdError> {
        let tree = self.parse_text(text)?;
        let mut specs: OrderedMap<Spec> = OrderedMap::new();
        let root = &tree.arena[0];

        let mut root_fields = OrderedMap::new();
        if let Some(Node::Obj(h)) = root.map.get("#usda 1.0") {
            {
                let h = &tree.arena[*h].map;
                for key in ["upAxis", "defaultPrim"] {
                    // `if ( header.upAxis )` is a truthiness test.
                    match h.get(key) {
                        Some(Node::Str(s)) if !s.is_empty() => {
                            root_fields.insert(key, UsdValue::String(s.replace('"', "")));
                        }
                        Some(v @ Node::Obj(_)) => {
                            node_str(v)?;
                        }
                        _ => {}
                    }
                }
                for key in ["metersPerUnit", "framesPerSecond", "timeCodesPerSecond"] {
                    if let Some(v) = h.get(key) {
                        let n = match v {
                            Node::Str(s) => js_parse_float(s),
                            Node::Obj(_) => f64::NAN,
                        };
                        root_fields.insert(key, UsdValue::Number(n));
                    }
                }
            }
        }
        specs.insert(
            "/",
            Spec {
                spec_type: SPEC_PRIM,
                fields: root_fields,
            },
        );

        self.walk_tree(&tree, &Node::Obj(0), "/", &mut specs, 0)?;
        infer_skel_element_size(&mut specs);
        Ok(LayerData {
            specs_by_path: specs,
        })
    }

    fn walk_tree(
        &self,
        tree: &Tree,
        data: &Node,
        parent_path: &str,
        specs: &mut OrderedMap<Spec>,
        depth: usize,
    ) -> Result<(), UsdError> {
        if depth > MAX_DEPTH {
            return Err(UsdError::Limit);
        }
        // `for key in <string>` only yields index keys, which never match.
        let Node::Obj(d) = data else { return Ok(()) };
        let mut prim_children = Vec::new();
        let entries: Vec<(String, Node)> = tree.arena[*d]
            .map
            .iter()
            .map(|(k, v)| (k.to_owned(), v.clone()))
            .collect();
        for (key, prim_data) in &entries {
            if key == "#usda 1.0" || key == "variants" {
                continue;
            }
            let Some((type_name, name)) = match_def(key) else {
                continue;
            };
            let path = if parent_path == "/" {
                format!("/{name}")
            } else {
                format!("{parent_path}/{name}")
            };
            prim_children.push(UsdValue::String(name.clone()));
            let mut prim_fields = OrderedMap::new();
            prim_fields.insert("typeName", UsdValue::String(type_name));
            self.extract_prim_data(tree, prim_data, &path, &mut prim_fields, specs)?;
            specs.insert(
                path.clone(),
                Spec {
                    spec_type: SPEC_PRIM,
                    fields: prim_fields,
                },
            );
            self.walk_tree(tree, prim_data, &path, specs, depth + 1)?;
        }
        if !prim_children.is_empty() {
            if let Some(parent) = specs.get_mut(parent_path) {
                parent
                    .fields
                    .insert("primChildren", UsdValue::Array(prim_children));
            }
        }
        Ok(())
    }

    fn extract_prim_data(
        &self,
        tree: &Tree,
        data: &Node,
        path: &str,
        prim_fields: &mut OrderedMap<UsdValue>,
        specs: &mut OrderedMap<Spec>,
    ) -> Result<(), UsdError> {
        let Node::Obj(d) = data else { return Ok(()) };
        let obj = &tree.arena[*d];
        for (key, value) in obj.map.iter() {
            if key.starts_with("def ") {
                continue;
            }
            if key == "prepend references" {
                prim_fields.insert(
                    "references",
                    UsdValue::Array(vec![node_value(tree, value, 0)?]),
                );
                continue;
            }
            if key == "payload" {
                prim_fields.insert("payload", node_value(tree, value, 0)?);
                continue;
            }
            if key == "variants" {
                let mut selection = OrderedMap::new();
                if let Node::Obj(v) = value {
                    for (vkey, vval) in tree.arena[*v].map.iter() {
                        if let Some(set_name) = match_variant_string(vkey) {
                            let sel = node_str(vval)?.replace('"', "");
                            selection.insert(set_name, UsdValue::String(sel));
                        }
                    }
                }
                if !selection.is_empty() {
                    prim_fields.insert("variantSelection", UsdValue::Dict(selection));
                }
                continue;
            }
            if let Some(rel_name) = key.strip_prefix("rel ") {
                let rel_path = format!("{path}.{rel_name}");
                let target: String = node_str(value)?
                    .chars()
                    .filter(|&c| c != '<' && c != '>')
                    .collect();
                let mut fields = OrderedMap::new();
                fields.insert(
                    "targetPaths",
                    UsdValue::Array(vec![UsdValue::String(target)]),
                );
                let metadata = obj.meta.and_then(|m| tree.arena[m].map.get(key));
                if let Some(Node::Obj(m)) = metadata {
                    if let Some(Node::Str(bind)) = tree.arena[*m].map.get("bindMaterialAs") {
                        fields.insert(
                            "bindMaterialAs",
                            UsdValue::String(parse_string(js_trim(bind))),
                        );
                    }
                }
                specs.insert(
                    rel_path,
                    Spec {
                        spec_type: SPEC_RELATIONSHIP,
                        fields,
                    },
                );
                continue;
            }
            if key.contains("xformOpOrder") {
                let raw = node_str(value)?;
                let cleaned: String = raw.chars().filter(|&c| c != '[' && c != ']').collect();
                let ops = cleaned
                    .split(',')
                    .map(|s| UsdValue::String(js_trim(s).replace('"', "")))
                    .collect();
                prim_fields.insert("xformOpOrder", UsdValue::Array(ops));
                continue;
            }
            let Some((value_type, attr_name)) = match_attr(key) else {
                continue;
            };

            if let Some(base) = attr_name.strip_suffix(".connect") {
                let Node::Str(raw) = value else { continue };
                let attr_path = format!("{path}.{base}");
                let mut conn = js_trim(raw);
                if let Some(r) = conn.strip_prefix('<') {
                    conn = r;
                }
                if let Some(r) = conn.strip_suffix('>') {
                    conn = r;
                }
                if !specs.contains_key(&attr_path) {
                    let mut f = OrderedMap::new();
                    f.insert("typeName", UsdValue::String(value_type.to_owned()));
                    specs.insert(
                        attr_path.clone(),
                        Spec {
                            spec_type: SPEC_ATTRIBUTE,
                            fields: f,
                        },
                    );
                }
                if let Some(s) = specs.get_mut(&attr_path) {
                    s.fields.insert(
                        "connectionPaths",
                        UsdValue::Array(vec![UsdValue::String(conn.to_owned())]),
                    );
                }
                continue;
            }

            match value {
                Node::Obj(samples) if attr_name.ends_with(".timeSamples") => {
                    let base = &attr_name[..attr_name.len() - ".timeSamples".len()];
                    let attr_path = format!("{path}.{base}");
                    let mut pairs: Vec<(f64, UsdValue)> = Vec::new();
                    for (frame_key, frame_val) in tree.arena[*samples].map.iter() {
                        let frame = js_parse_float(frame_key);
                        if frame.is_nan() {
                            continue;
                        }
                        let v = match frame_val {
                            Node::Str(s) => parse_attribute_value(value_type, Some(s)),
                            Node::Obj(_) => UsdValue::Undefined,
                        };
                        pairs.push((frame, v));
                    }
                    // Array.prototype.sort is stable; (a,b)=>a.t-b.t.
                    pairs
                        .sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                    let times = pairs.iter().map(|p| UsdValue::Number(p.0)).collect();
                    let values = pairs.into_iter().map(|p| p.1).collect();
                    let mut f = OrderedMap::new();
                    f.insert("timeSamples", UsdValue::TimeSamples { times, values });
                    f.insert("typeName", UsdValue::String(value_type.to_owned()));
                    specs.insert(
                        attr_path,
                        Spec {
                            spec_type: SPEC_ATTRIBUTE,
                            fields: f,
                        },
                    );
                }
                Node::Obj(_) => {}
                Node::Str(raw) => {
                    let parsed = parse_attribute_value(value_type, Some(raw));
                    let attr_path = format!("{path}.{attr_name}");
                    if let Some(s) = specs.get_mut(&attr_path) {
                        s.fields.insert("default", parsed);
                        s.fields
                            .insert("typeName", UsdValue::String(value_type.to_owned()));
                    } else {
                        let mut f = OrderedMap::new();
                        f.insert("default", parsed);
                        f.insert("typeName", UsdValue::String(value_type.to_owned()));
                        specs.insert(
                            attr_path,
                            Spec {
                                spec_type: SPEC_ATTRIBUTE,
                                fields: f,
                            },
                        );
                    }
                }
            }
        }
        Ok(())
    }
}

fn node_str(n: &Node) -> Result<&str, UsdError> {
    match n {
        Node::Str(s) => Ok(s),
        Node::Obj(_) => Err(UsdError::Malformed(
            "USDA: string method called on an object value",
        )),
    }
}

fn node_value(tree: &Tree, n: &Node, depth: usize) -> Result<UsdValue, UsdError> {
    if depth > 64 {
        return Err(UsdError::Limit);
    }
    Ok(match n {
        Node::Str(s) => UsdValue::String(s.clone()),
        Node::Obj(i) => {
            let mut m = OrderedMap::new();
            for (k, v) in tree.arena[*i].map.iter() {
                m.insert(k, node_value(tree, v, depth + 1)?);
            }
            UsdValue::Dict(m)
        }
    })
}

/// `/^-?[\d.]+$/`
fn is_time_key(k: &str) -> bool {
    let k = k.strip_prefix('-').unwrap_or(k);
    !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

fn leading_ws(s: &str) -> usize {
    s.char_indices()
        .find(|&(_, c)| !js_is_space(c))
        .map_or(s.len(), |(i, _)| i)
}

fn leading_word(s: &str) -> usize {
    s.char_indices()
        .find(|&(_, c)| !is_word(c))
        .map_or(s.len(), |(i, _)| i)
}

/// `"?([^"]+)"?$` anchored at the start of `s`.
fn match_quoted_name(s: &str) -> Option<String> {
    let options: &[usize] = if s.starts_with('"') { &[1, 0] } else { &[0] };
    for &q in options {
        let t = &s[q..];
        let run = t.find('"').unwrap_or(t.len());
        if run == 0 {
            continue;
        }
        let rem = &t[run..];
        if rem.is_empty() || rem == "\"" {
            return Some(t[..run].to_owned());
        }
    }
    None
}

/// `DEF_MATCH_REGEX = /^def\s+(?:(\w+)\s+)?"?([^"]+)"?$/`, with the regex
/// engine's backtracking order. Returns (typeName or "", name).
fn match_def(key: &str) -> Option<(String, String)> {
    let rest = key.strip_prefix("def")?;
    let ws1 = leading_ws(rest);
    if ws1 == 0 {
        return None;
    }
    // Backtrack \s+ from greedy (all) down to one whitespace character.
    let ws_ends: Vec<usize> = rest[..ws1]
        .char_indices()
        .map(|(i, c)| i + c.len_utf8())
        .rev()
        .collect();
    for end in ws_ends {
        let r = &rest[end..];
        let w = leading_word(r);
        if w > 0 {
            let after = &r[w..];
            let ws2 = leading_ws(after);
            if ws2 > 0 {
                let ends2: Vec<usize> = after[..ws2]
                    .char_indices()
                    .map(|(i, c)| i + c.len_utf8())
                    .rev()
                    .collect();
                for e2 in ends2 {
                    if let Some(name) = match_quoted_name(&after[e2..]) {
                        return Some((r[..w].to_owned(), name));
                    }
                }
            }
        }
        if let Some(name) = match_quoted_name(r) {
            return Some((String::new(), name));
        }
    }
    None
}

/// `VARIANT_STRING_REGEX = /^string\s+(\w+)$/`
fn match_variant_string(key: &str) -> Option<String> {
    let rest = key.strip_prefix("string")?;
    let ws = leading_ws(rest);
    if ws == 0 {
        return None;
    }
    let w = &rest[ws..];
    if !w.is_empty() && w.chars().all(is_word) {
        Some(w.to_owned())
    } else {
        None
    }
}

/// `ATTR_MATCH_REGEX = /^(?:uniform\s+)?(\w+(?:\[\])?)\s+(.+)$/`
fn match_attr(key: &str) -> Option<(&str, &str)> {
    fn body(s: &str) -> Option<(&str, &str)> {
        let w = leading_word(s);
        if w == 0 {
            return None;
        }
        let mut t = w;
        if s[t..].starts_with("[]") {
            t += 2;
        }
        let try_at = |t: usize| -> Option<(&str, &str)> {
            let after = &s[t..];
            let ws = leading_ws(after);
            if ws == 0 {
                return None;
            }
            let rest = &after[ws..];
            if rest.is_empty() || rest.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
                return None;
            }
            Some((&s[..t], rest))
        };
        try_at(t).or_else(|| if t != w { try_at(w) } else { None })
    }
    if let Some(rest) = key.strip_prefix("uniform") {
        let ws = leading_ws(rest);
        if ws > 0 {
            if let Some(m) = body(&rest[ws..]) {
                return Some(m);
            }
        }
    }
    body(key)
}

/// `_parseString`: strip one pair of surrounding quotes and resolve escapes.
pub fn parse_string(s: &str) -> String {
    let mut s = s;
    if (s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')) {
        s = if s.len() >= 2 { &s[1..s.len() - 1] } else { "" };
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            let next = chars[i + 1];
            out.push(match next {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                other => other,
            });
            i += 2;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn num_list(s: &str) -> Vec<UsdValue> {
    let cleaned: String = s.chars().filter(|&c| c != '(' && c != ')').collect();
    cleaned
        .split(',')
        .map(|p| UsdValue::Number(js_parse_float(js_trim(p))))
        .collect()
}

/// `_parseAttributeValue(valueType, rawValue)`; `None` raw is undefined.
pub fn parse_attribute_value(value_type: &str, raw: Option<&str>) -> UsdValue {
    let Some(raw) = raw else {
        return UsdValue::Undefined;
    };
    if raw == "None" {
        return UsdValue::Undefined;
    }
    let s = js_trim(raw);

    if value_type.ends_with("[]") {
        let mut cleaned: String = s
            .chars()
            .map(|c| {
                if c == '(' {
                    '['
                } else if c == ')' {
                    ']'
                } else {
                    c
                }
            })
            .collect();
        if cleaned.ends_with(',') {
            cleaned.pop();
        }
        let mut result = match json_parse(&cleaned) {
            Ok(UsdValue::Array(a)) if a.first().is_some_and(UsdValue::is_js_array) => {
                let mut flat = Vec::with_capacity(a.len() * 3);
                for v in a {
                    match v {
                        UsdValue::Array(inner) => flat.extend(inner),
                        other => flat.push(other),
                    }
                }
                UsdValue::Array(flat)
            }
            Ok(v) => v,
            Err(()) => {
                let cleaned: String = s.chars().filter(|&c| c != '[' && c != ']').collect();
                UsdValue::Array(
                    cleaned
                        .split(',')
                        .map(|p| {
                            let t = js_trim(p);
                            let n = js_parse_float(t);
                            if n.is_nan() {
                                UsdValue::String(t.replace('"', ""))
                            } else {
                                UsdValue::Number(n)
                            }
                        })
                        .collect(),
                )
            }
        };
        // Reorder (w, x, y, z) to (x, y, z, w); out-of-range writes extend
        // the JS array with holes.
        if value_type.starts_with("quat") {
            if let UsdValue::Array(a) = &mut result {
                let mut i = 0;
                while i < a.len() {
                    if a.len() < i + 4 {
                        a.resize(i + 4, UsdValue::Undefined);
                    }
                    let w = a[i].clone();
                    a[i] = a[i + 1].clone();
                    a[i + 1] = a[i + 2].clone();
                    a[i + 2] = a[i + 3].clone();
                    a[i + 3] = w;
                    i += 4;
                }
            }
        }
        return result;
    }

    if value_type.contains('3') || value_type.contains('2') || value_type.contains('4') {
        return UsdValue::Array(num_list(s));
    }

    if value_type.starts_with("quat") {
        let v = num_list(s);
        let g = |i: usize| v.get(i).cloned().unwrap_or_default();
        return UsdValue::Array(vec![g(1), g(2), g(3), g(0)]);
    }

    if value_type.contains("matrix") {
        return UsdValue::Array(num_list(s));
    }

    if value_type == "float" || value_type == "double" || value_type == "int" {
        return UsdValue::Number(js_parse_float(s));
    }

    if value_type == "string" || value_type == "token" {
        return UsdValue::String(parse_string(s));
    }

    if value_type == "asset" {
        return UsdValue::String(s.replace(['@', '"'], ""));
    }

    UsdValue::String(parse_string(s))
}

fn infer_skel_element_size(specs: &mut OrderedMap<Spec>) {
    let mut work: Vec<(String, f64)> = Vec::new();
    for (path, spec) in specs.iter() {
        if spec.spec_type != SPEC_PRIM
            || spec.fields.get("typeName").and_then(UsdValue::as_str) != Some("Mesh")
        {
            continue;
        }
        let Some(points) = specs.get(&format!("{path}.points")) else {
            continue;
        };
        let Some(def) = points.fields.get("default").filter(|v| v.truthy()) else {
            continue;
        };
        let num_vertices = def.length().map_or(f64::NAN, |n| n as f64) / 3.0;
        if num_vertices == 0.0 {
            continue;
        }
        work.push((path.to_owned(), num_vertices));
    }
    for (path, nv) in work {
        for suffix in [".primvars:skel:jointIndices", ".primvars:skel:jointWeights"] {
            let Some(spec) = specs.get_mut(&format!("{path}{suffix}")) else {
                continue;
            };
            if spec
                .fields
                .get("elementSize")
                .is_some_and(|v| !v.is_undefined())
            {
                continue;
            }
            let Some(def) = spec.fields.get("default").filter(|v| v.truthy()) else {
                continue;
            };
            let len = def.length().map_or(f64::NAN, |n| n as f64);
            if len > 0.0 && len % nv == 0.0 {
                spec.fields
                    .insert("elementSize", UsdValue::Number(len / nv));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Preprocessing
// ---------------------------------------------------------------------------

fn preprocess(text: &str) -> String {
    let text = strip_block_comments(text);
    let text = collapse_triple_quoted_strings(&text);
    let mut processed: Vec<String> = Vec::new();
    let mut in_multiline = false;
    let mut bracket_depth: i64 = 0;
    let mut paren_depth: i64 = 0;
    let mut accumulated = String::new();

    for raw in text.split('\n') {
        let line = strip_inline_comment(raw);
        let trimmed = js_trim(line);
        if in_multiline {
            accumulated.push(' ');
            accumulated.push_str(trimmed);
            for ch in trimmed.chars() {
                match ch {
                    '[' => bracket_depth += 1,
                    ']' => bracket_depth -= 1,
                    '(' if bracket_depth > 0 => paren_depth += 1,
                    ')' if bracket_depth > 0 => paren_depth -= 1,
                    _ => {}
                }
            }
            if bracket_depth == 0 && paren_depth == 0 {
                processed.push(std::mem::take(&mut accumulated));
                in_multiline = false;
            }
        } else {
            if trimmed.contains('=') {
                if let Some(eq) = find_assignment_operator(trimmed) {
                    let rhs = js_trim(&trimmed[eq + 1..]);
                    let open = rhs.matches('[').count() as i64;
                    let close = rhs.matches(']').count() as i64;
                    if open > close {
                        in_multiline = true;
                        bracket_depth = open - close;
                        paren_depth = 0;
                        accumulated = trimmed.to_owned();
                        continue;
                    }
                }
            }
            processed.push(trimmed.to_owned());
        }
    }
    // An unterminated multiline value is dropped, as in the JS.
    processed.join("\n")
}

fn strip_block_comments(text: &str) -> String {
    let b = text.as_bytes();
    let mut result = String::with_capacity(text.len());
    let mut i = 0;
    while i < b.len() {
        // Next token among /\/\*|"""|'''|["']/ at or after i.
        let mut j = i;
        let mut found: Option<(usize, &str)> = None;
        while j < b.len() {
            let r = &b[j..];
            if r.starts_with(b"/*") {
                found = Some((j, "/*"));
            } else if r.starts_with(b"\"\"\"") {
                found = Some((j, "\"\"\""));
            } else if r.starts_with(b"'''") {
                found = Some((j, "'''"));
            } else if r[0] == b'"' {
                found = Some((j, "\""));
            } else if r[0] == b'\'' {
                found = Some((j, "'"));
            }
            if found.is_some() {
                break;
            }
            j += 1;
        }
        let Some((start, token)) = found else {
            result.push_str(&text[i..]);
            break;
        };
        if token == "/*" {
            result.push_str(&text[i..start]);
            i = match text[start + 2..].find("*/") {
                Some(e) => start + 2 + e + 2,
                None => b.len(),
            };
        } else {
            let end = find_string_end(text, start, token);
            result.push_str(&text[i..end]);
            i = end;
        }
    }
    result
}

fn find_string_end(text: &str, start: usize, quote: &str) -> usize {
    let b = text.as_bytes();
    if quote.len() == 3 {
        return match text[start + 3..].find(quote) {
            Some(e) => start + 3 + e + 3,
            None => b.len(),
        };
    }
    let q = quote.as_bytes()[0];
    let mut i = start + 1;
    while i < b.len() {
        let ch = b[i];
        if ch == b'\\' {
            i += 1;
        } else if ch == q {
            return i + 1;
        } else if ch == b'\n' {
            return i;
        }
        i += 1;
    }
    b.len()
}

fn collapse_triple_quoted_strings(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let a = text[i..].find("'''").map(|p| p + i);
        let d = text[i..].find("\"\"\"").map(|p| p + i);
        let m = match (a, d) {
            (Some(x), Some(y)) => Some(if x <= y { (x, "'''") } else { (y, "\"\"\"") }),
            (Some(x), None) => Some((x, "'''")),
            (None, Some(y)) => Some((y, "\"\"\"")),
            (None, None) => None,
        };
        let Some((start, q)) = m else {
            result.push_str(&text[i..]);
            break;
        };
        result.push_str(&text[i..start]);
        let end = text[start + 3..].find(q).map(|e| e + start + 3);
        let content = &text[start + 3..end.unwrap_or(text.len())];
        result.push_str(q);
        result.push_str(&content.replace('\r', "").replace('\n', "\\n"));
        let Some(end) = end else { break };
        result.push_str(q);
        i = end + 3;
    }
    result
}

fn strip_inline_comment(line: &str) -> &str {
    if js_trim(line).starts_with("#usda") {
        return line;
    }
    let b = line.as_bytes();
    let mut in_string = false;
    let mut string_char = 0u8;
    let mut escaped = false;
    for (i, &ch) in b.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == b'\\' {
            escaped = true;
            continue;
        }
        if !in_string && (ch == b'"' || ch == b'\'') {
            in_string = true;
            string_char = ch;
        } else if in_string && ch == string_char {
            in_string = false;
            string_char = 0;
        } else if !in_string && ch == b'#' {
            return js_trim_end(&line[..i]);
        }
    }
    line
}

fn find_assignment_operator(line: &str) -> Option<usize> {
    let b = line.as_bytes();
    let mut in_string = false;
    let mut string_char = 0u8;
    let mut escaped = false;
    for (i, &ch) in b.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == b'\\' {
            escaped = true;
            continue;
        }
        if !in_string && (ch == b'"' || ch == b'\'') {
            in_string = true;
            string_char = ch;
        } else if in_string && ch == string_char {
            in_string = false;
            string_char = 0;
        } else if !in_string && ch == b'=' {
            return Some(i);
        }
    }
    None
}
