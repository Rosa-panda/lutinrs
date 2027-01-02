//! Synthetic geometry attribute fixture for tests/r188_parity.mjs.
//! No device, external asset or renderer access; input is one case per line.
use lutinrs_three::{BufferGeometryData, ExtrudeGeometry, ExtrudeOptions, Path, Shape, Vector2};
use std::fmt::Write as _;
use std::io::{self, BufRead};

#[path = "r188_parity/frames.rs"]
mod frames;
#[path = "r188_parity/primitives.rs"]
mod primitives;

fn points(s: &str) -> Result<Vec<Vector2>, Box<dyn std::error::Error>> {
    s.split(';')
        .map(|point| {
            let (x, y) = point.split_once(',').ok_or("expected x,y")?;
            Ok(Vector2::new(x.parse()?, y.parse()?))
        })
        .collect()
}

fn json_array<T: std::fmt::Display>(out: &mut String, values: impl IntoIterator<Item = T>) {
    out.push('[');
    for (i, v) in values.into_iter().enumerate() {
        if i != 0 {
            out.push(',');
        }
        write!(out, "{v}").expect("String writes cannot fail");
    }
    out.push(']');
}

fn encode(id: &str, geometry: &BufferGeometryData) -> Result<String, Box<dyn std::error::Error>> {
    let mut out = format!("{{\"id\":\"{id}\"");
    for (name, lanes) in [("position", 3), ("normal", 3), ("uv", 2)] {
        let attribute = geometry.attributes.get(name).ok_or("missing attribute")?;
        if attribute.item_size() != lanes {
            return Err("wrong component count".into());
        }
        let mut values = Vec::with_capacity(attribute.count() * lanes);
        for vertex in 0..attribute.count() {
            for component in 0..lanes {
                let value = attribute.get_component(vertex, component)?;
                if !value.is_finite() {
                    return Err("nonfinite attribute".into());
                }
                values.push(value);
            }
        }
        write!(out, ",\"{name}\":")?;
        json_array(&mut out, values);
    }
    out.push_str(",\"index\":");
    if let Some(index) = &geometry.index {
        json_array(&mut out, index.iter().copied());
    } else {
        out.push_str("null");
    }
    out.push('}');
    Ok(out)
}

fn fixture(line: &str) -> Result<String, Box<dyn std::error::Error>> {
    // ID<TAB>depth<TAB>steps<TAB>bevel-enabled<TAB>size<TAB>thickness<TAB>segments<TAB>offset<TAB>rings.
    let fields: Vec<_> = line.split('\t').collect();
    let id = fields[0];
    if fields.len() == 1 {
        if let Some(g) = frames::geometry(id) {
            return encode(id, &g.to_typed()?);
        }
        return encode(id, &primitives::geometry(id).ok_or("unknown primitive")?);
    }
    if fields.len() != 9 {
        return Err("expected 9 fields".into());
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("invalid fixture id".into());
    }
    let options = ExtrudeOptions {
        depth: fields[1].parse()?,
        steps: fields[2].parse()?,
        bevel_enabled: fields[3].parse()?,
        bevel_size: fields[4].parse()?,
        bevel_thickness: fields[5].parse()?,
        bevel_segments: fields[6].parse()?,
        bevel_offset: fields[7].parse()?,
        curve_segments: 12,
    };
    let mut rings = fields[8].split('|');
    let mut shape = Shape::from_points(&points(rings.next().ok_or("missing contour")?)?)?;
    for ring in rings {
        shape.holes.push(Path::from_points(&points(ring)?)?);
    }
    let options = if id == "extrude-square-default" {
        ExtrudeOptions::default()
    } else {
        options
    };
    let geometry = ExtrudeGeometry::try_new_grouped(&shape, options)?;
    encode(id, &geometry)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let line = line?;
        let id = line.split('\t').next().unwrap_or("unknown");
        if !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("invalid fixture id".into());
        }
        match fixture(&line) {
            Ok(json) => println!("{json}"),
            Err(_) => println!("{{\"id\":\"{id}\",\"error\":\"Rust geometry rejected fixture\"}}"),
        }
    }
    Ok(())
}
