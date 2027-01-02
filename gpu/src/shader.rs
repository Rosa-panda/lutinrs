//! Bounded, typed expression graph for visual fragment shaders.
//!
//! A single DAG emits both a complete SPIR-V 1.0 fragment module and equivalent
//! MSL source. This initial scalar/vector subset covers arithmetic, interpolation
//! and common lighting expressions. Textures, matrices, uniform blocks, control
//! flow and arbitrary vertex/compute entry points are separate future lowering.
use crate::GpuError;
use std::fmt::Write;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_NODES: usize = 4096;
const MAX_INPUTS: usize = 32;
static NEXT_GRAPH: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ValueKind { Scalar = 1, Vec2 = 2, Vec3 = 3, Vec4 = 4 }

impl ValueKind {
    const fn lanes(self) -> usize { self as usize }
    const fn msl(self) -> &'static str {
        match self { Self::Scalar => "float", Self::Vec2 => "float2", Self::Vec3 => "float3", Self::Vec4 => "float4" }
    }
    const fn spirv_type(self) -> u32 { self as u32 }
    const fn input_pointer(self) -> u32 { 6 + self.spirv_type() }
}

mod sealed { pub trait Sealed {} }
pub trait Value: sealed::Sealed + Copy { const KIND: ValueKind; }
pub trait Vector: Value {}

macro_rules! value {
    ($name:ident, $kind:ident) => {
        #[derive(Clone, Copy, Debug)]
        pub struct $name;
        impl sealed::Sealed for $name {}
        impl Value for $name { const KIND: ValueKind = ValueKind::$kind; }
    };
}
value!(Float, Scalar);
value!(Float2, Vec2);
value!(Float3, Vec3);
value!(Float4, Vec4);
impl Vector for Float2 {}
impl Vector for Float3 {}
impl Vector for Float4 {}

/// Typed handle to a node in its creating graph. Foreign graph IDs and types
/// are checked before every operation.
#[derive(Clone, Copy, Debug)]
pub struct Expr<T: Value> {
    graph: u64,
    index: usize,
    marker: PhantomData<fn() -> T>,
}

#[derive(Clone, Copy)]
enum Binary { Add, Sub, Mul, Div }

impl Binary {
    const fn symbol(self) -> &'static str {
        match self { Self::Add => "+", Self::Sub => "-", Self::Mul => "*", Self::Div => "/" }
    }
    const fn opcode(self) -> u16 {
        match self { Self::Add => 129, Self::Sub => 131, Self::Mul => 133, Self::Div => 136 }
    }
}

#[derive(Clone, Copy)]
enum Op {
    Constant([f32; 4]), Input(u8), Binary(Binary, usize, usize), Scale(usize, usize),
    Dot(usize, usize), Normalize(usize), Cross(usize, usize), Reflect(usize, usize),
    Clamp(usize, usize, usize), Mix(usize, usize, usize), Pow(usize, usize),
    Compose4(usize, usize), Xyz(usize), Extract(usize, u8),
}

#[derive(Clone, Copy)]
struct Node { kind: ValueKind, op: Op }

pub struct Graph {
    id: u64,
    nodes: Vec<Node>,
    inputs: [Option<usize>; MAX_INPUTS],
}

/// Native shader source for one fragment entry named gpu_fragment. SPIR-V
/// is a full module and MSL is a complete fragment translation unit.
#[derive(Clone, Debug)]
pub struct FragmentShader {
    pub spirv: Vec<u32>,
    pub metal: String,
}

impl Graph {
    pub fn new() -> Result<Self, GpuError> {
        let id = NEXT_GRAPH.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |old| old.checked_add(1))
            .map_err(|_| GpuError::SizeOverflow)?;
        Ok(Self { id, nodes: Vec::new(), inputs: [None; MAX_INPUTS] })
    }

    pub fn len(&self) -> usize { self.nodes.len() }
    pub fn is_empty(&self) -> bool { self.nodes.is_empty() }

    fn get<T: Value>(&self, expr: Expr<T>) -> Result<usize, GpuError> {
        if expr.graph != self.id || self.nodes.get(expr.index).is_none_or(|node| node.kind != T::KIND) {
            return Err(GpuError::InvalidDescriptor("shader expression belongs to another graph or type"));
        }
        Ok(expr.index)
    }

    fn push<T: Value>(&mut self, op: Op) -> Result<Expr<T>, GpuError> {
        if self.nodes.len() >= MAX_NODES { return Err(GpuError::InvalidDescriptor("shader graph node limit")); }
        let index = self.nodes.len();
        self.nodes.push(Node { kind: T::KIND, op });
        Ok(Expr { graph: self.id, index, marker: PhantomData })
    }

    pub fn constant<T: Value>(&mut self, values: &[f32]) -> Result<Expr<T>, GpuError> {
        if values.len() != T::KIND.lanes() || values.iter().any(|v| !v.is_finite()) {
            return Err(GpuError::InvalidDescriptor("shader constant component mismatch or non-finite value"));
        }
        let mut components = [0.0; 4];
        components[..values.len()].copy_from_slice(values);
        self.push(Op::Constant(components))
    }

    /// Unique fragment input location in the bounded portable subset.
    pub fn input<T: Value>(&mut self, location: u8) -> Result<Expr<T>, GpuError> {
        let slot = usize::from(location);
        if slot >= MAX_INPUTS { return Err(GpuError::InvalidDescriptor("shader input location limit")); }
        if let Some(index) = self.inputs[slot] {
            if self.nodes[index].kind != T::KIND {
                return Err(GpuError::InvalidDescriptor("shader input location type mismatch"));
            }
            return Ok(Expr { graph: self.id, index, marker: PhantomData });
        }
        let expr = self.push(Op::Input(location))?;
        self.inputs[slot] = Some(expr.index);
        Ok(expr)
    }

    fn binary<T: Value>(&mut self, op: Binary, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Binary(op, self.get(a)?, self.get(b)?))
    }

    pub fn add<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.binary(Binary::Add, a, b) }
    pub fn sub<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.binary(Binary::Sub, a, b) }
    pub fn mul<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.binary(Binary::Mul, a, b) }
    pub fn div<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.binary(Binary::Div, a, b) }

    pub fn scale<T: Value>(&mut self, value: Expr<T>, scalar: Expr<Float>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Scale(self.get(value)?, self.get(scalar)?))
    }
    pub fn dot<T: Vector>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<Float>, GpuError> { self.push(Op::Dot(self.get(a)?, self.get(b)?)) }
    pub fn normalize<T: Vector>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.push(Op::Normalize(self.get(value)?)) }
    pub fn cross(&mut self, a: Expr<Float3>, b: Expr<Float3>) -> Result<Expr<Float3>, GpuError> { self.push(Op::Cross(self.get(a)?, self.get(b)?)) }
    pub fn reflect<T: Vector>(&mut self, incident: Expr<T>, normal: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Reflect(self.get(incident)?, self.get(normal)?))
    }
    pub fn clamp<T: Value>(&mut self, value: Expr<T>, low: Expr<T>, high: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Clamp(self.get(value)?, self.get(low)?, self.get(high)?))
    }
    pub fn mix<T: Value>(&mut self, a: Expr<T>, b: Expr<T>, factor: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Mix(self.get(a)?, self.get(b)?, self.get(factor)?))
    }
    pub fn pow<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Pow(self.get(a)?, self.get(b)?))
    }
    pub fn rgba(&mut self, rgb: Expr<Float3>, alpha: Expr<Float>) -> Result<Expr<Float4>, GpuError> {
        self.push(Op::Compose4(self.get(rgb)?, self.get(alpha)?))
    }
    pub fn xyz(&mut self, value: Expr<Float4>) -> Result<Expr<Float3>, GpuError> { self.push(Op::Xyz(self.get(value)?)) }
    pub fn extract<T: Vector>(&mut self, value: Expr<T>, component: u8) -> Result<Expr<Float>, GpuError> {
        if usize::from(component) >= T::KIND.lanes() {
            return Err(GpuError::InvalidDescriptor("shader vector component outside type"));
        }
        self.push(Op::Extract(self.get(value)?, component))
    }

    /// Produce two complete fragment shader inputs. Node emission is linear in
    /// the DAG size; shared intermediates are calculated once in either output.
    pub fn fragment(&self, output: Expr<Float4>) -> Result<FragmentShader, GpuError> {
        let output = self.get(output)?;
        Ok(FragmentShader { spirv: self.emit_spirv(output), metal: self.emit_metal(output) })
    }

    fn emit_metal(&self, output: usize) -> String {
        let mut source = String::from("#include <metal_stdlib>\nusing namespace metal;\n");
        let has_inputs = self.inputs.iter().any(Option::is_some);
        if has_inputs {
            source.push_str("struct GpuInput {\n");
            for (location, index) in self.inputs.iter().enumerate() {
                if let Some(index) = index {
                    let _ = writeln!(source, "  {} i{} [[user(locn{})]];", self.nodes[*index].kind.msl(), location, location);
                }
            }
            source.push_str("};\nfragment float4 gpu_fragment(GpuInput input [[stage_in]]) {\n");
        } else { source.push_str("fragment float4 gpu_fragment() {\n"); }

        for (index, node) in self.nodes.iter().enumerate() {
            let _ = write!(source, "  {} n{} = ", node.kind.msl(), index);
            match node.op {
                Op::Constant(components) => {
                    if node.kind.lanes() > 1 { let _ = write!(source, "{}(", node.kind.msl()); }
                    for (component, value) in components[..node.kind.lanes()].iter().enumerate() {
                        if component != 0 { source.push_str(", "); }
                        let _ = write!(source, "{value:.9e}f");
                    }
                    if node.kind.lanes() > 1 { source.push(')'); }
                }
                Op::Input(location) => { let _ = write!(source, "input.i{location}"); }
                Op::Binary(op, a, b) => { let _ = write!(source, "n{a} {} n{b}", op.symbol()); }
                Op::Scale(a, b) => { let _ = write!(source, "n{a} * n{b}"); }
                Op::Dot(a, b) => { let _ = write!(source, "dot(n{a}, n{b})"); }
                Op::Normalize(a) => { let _ = write!(source, "normalize(n{a})"); }
                Op::Cross(a, b) => { let _ = write!(source, "cross(n{a}, n{b})"); }
                Op::Reflect(a, b) => { let _ = write!(source, "reflect(n{a}, n{b})"); }
                Op::Clamp(a, b, c) => { let _ = write!(source, "clamp(n{a}, n{b}, n{c})"); }
                Op::Mix(a, b, c) => { let _ = write!(source, "mix(n{a}, n{b}, n{c})"); }
                Op::Pow(a, b) => { let _ = write!(source, "pow(n{a}, n{b})"); }
                Op::Compose4(a, b) => { let _ = write!(source, "float4(n{a}, n{b})"); }
                Op::Xyz(a) => { let _ = write!(source, "n{a}.xyz"); }
                Op::Extract(a, component) => { let _ = write!(source, "n{a}[{component}]"); }
            }
            source.push_str(";\n");
        }
        let _ = writeln!(source, "  return n{output};\n}}");
        source
    }

    fn emit_spirv(&self, output: usize) -> Vec<u32> {
        // Reserved IDs for scalar/vector types, void/function, input/output
        // pointers, output variable, extended instruction set, main and label.
        const OUT: u32 = 12;
        const EXT: u32 = 13;
        const MAIN: u32 = 14;
        const LABEL: u32 = 15;
        let id = |index: usize| 16 + index as u32;
        let mut next = id(self.nodes.len());
        let mut alloc = || { let current = next; next += 1; current };
        let mut interface = vec![OUT];
        let mut annotations = Vec::new();
        let mut globals = Vec::new();
        let mut body = Vec::new();
        inst(&mut annotations, 71, &[OUT, 30, 0]);

        inst(&mut globals, 22, &[1, 32]);
        for lanes in 2..=4 { inst(&mut globals, 23, &[lanes, 1, lanes]); }
        inst(&mut globals, 19, &[5]);
        inst(&mut globals, 33, &[6, 5]);
        for ty in 1..=4 { inst(&mut globals, 32, &[6 + ty, 1, ty]); }
        inst(&mut globals, 32, &[11, 3, 4]);
        inst(&mut globals, 59, &[11, OUT, 3]);

        for (index, node) in self.nodes.iter().enumerate() {
            let ty = node.kind.spirv_type();
            let value = id(index);
            match node.op {
                Op::Constant(components) => {
                    if node.kind == ValueKind::Scalar {
                        inst(&mut globals, 43, &[1, value, components[0].to_bits()]);
                    } else {
                        let mut operands = vec![ty, value];
                        for component in &components[..node.kind.lanes()] {
                            let component_id = alloc();
                            inst(&mut globals, 43, &[1, component_id, component.to_bits()]);
                            operands.push(component_id);
                        }
                        inst(&mut globals, 44, &operands);
                    }
                }
                Op::Input(location) => {
                    let variable = alloc();
                    interface.push(variable);
                    inst(&mut annotations, 71, &[variable, 30, u32::from(location)]);
                    inst(&mut globals, 59, &[node.kind.input_pointer(), variable, 1]);
                    inst(&mut body, 61, &[ty, value, variable]);
                }
                Op::Binary(op, a, b) => inst(&mut body, op.opcode(), &[ty, value, id(a), id(b)]),
                Op::Scale(a, b) => inst(&mut body, if node.kind == ValueKind::Scalar { 133 } else { 142 }, &[ty, value, id(a), id(b)]),
                Op::Dot(a, b) => inst(&mut body, 148, &[ty, value, id(a), id(b)]),
                Op::Normalize(a) => inst(&mut body, 12, &[ty, value, EXT, 69, id(a)]),
                Op::Cross(a, b) => inst(&mut body, 12, &[ty, value, EXT, 68, id(a), id(b)]),
                Op::Reflect(a, b) => inst(&mut body, 12, &[ty, value, EXT, 71, id(a), id(b)]),
                Op::Clamp(a, b, c) => inst(&mut body, 12, &[ty, value, EXT, 43, id(a), id(b), id(c)]),
                Op::Mix(a, b, c) => inst(&mut body, 12, &[ty, value, EXT, 46, id(a), id(b), id(c)]),
                Op::Pow(a, b) => inst(&mut body, 12, &[ty, value, EXT, 26, id(a), id(b)]),
                Op::Compose4(a, b) => inst(&mut body, 80, &[ty, value, id(a), id(b)]),
                Op::Xyz(a) => inst(&mut body, 79, &[ty, value, id(a), id(a), 0, 1, 2]),
                Op::Extract(a, component) => inst(&mut body, 81, &[ty, value, id(a), u32::from(component)]),
            }
        }
        let mut words = vec![0x0723_0203, 0x0001_0000, 0, next, 0];
        inst(&mut words, 17, &[1]); // Shader capability
        let mut import = vec![EXT];
        import.extend(string_words("GLSL.std.450"));
        inst(&mut words, 11, &import);
        inst(&mut words, 14, &[0, 1]); // Logical / GLSL450
        let mut entry = vec![4, MAIN];
        entry.extend(string_words("gpu_fragment"));
        entry.extend(interface);
        inst(&mut words, 15, &entry);
        inst(&mut words, 16, &[MAIN, 7]); // OriginUpperLeft
        words.extend(annotations);
        words.extend(globals);
        inst(&mut words, 54, &[5, MAIN, 0, 6]);
        inst(&mut words, 248, &[LABEL]);
        words.extend(body);
        inst(&mut words, 62, &[OUT, id(output)]);
        inst(&mut words, 253, &[]);
        inst(&mut words, 56, &[]);
        words
    }
}

fn inst(words: &mut Vec<u32>, opcode: u16, operands: &[u32]) {
    words.push(((operands.len() as u32 + 1) << 16) | u32::from(opcode));
    words.extend_from_slice(operands);
}

fn string_words(text: &str) -> Vec<u32> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes.as_chunks::<4>().0.iter().map(|word| u32::from_le_bytes(*word)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_fragment_and_foreign_graph() {
        let mut graph = Graph::new().unwrap();
        let rgb = graph.input::<Float3>(0).unwrap();
        let factor = graph.constant::<Float>(&[0.5]).unwrap();
        let scaled = graph.scale(rgb, factor).unwrap();
        let alpha = graph.constant::<Float>(&[1.0]).unwrap();
        let color = graph.rgba(scaled, alpha).unwrap();
        let shader = graph.fragment(color).unwrap();
        assert!(shader.metal.contains("float3 n2 = n0 * n1;"));
        assert!(shader.metal.contains("return n4;"));
        assert!(crate::api::ShaderSource::SpirV(&shader.spirv).validate_structure().is_ok());
        let mut foreign = Graph::new().unwrap();
        assert!(foreign.xyz(color).is_err());
        assert!(graph.input::<Float4>(0).is_err());
        assert!(graph.extract(rgb, 3).is_err());
    }

    #[test]
    fn graph_is_bounded() {
        let mut graph = Graph::new().unwrap();
        let value = graph.constant::<Float>(&[1.0]).unwrap();
        for _ in 1..MAX_NODES { graph.add(value, value).unwrap(); }
        assert_eq!(graph.len(), MAX_NODES);
        assert!(graph.add(value, value).is_err());
    }
}
