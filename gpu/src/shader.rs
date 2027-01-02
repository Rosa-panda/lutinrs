//! Bounded, typed expression graph for visual vertex and fragment shaders.
//!
//! A single DAG emits both a complete SPIR-V 1.0 shader module and equivalent
//! MSL source. This initial scalar/vector subset covers arithmetic, interpolation
//! and common lighting expressions, including color texture/sampler bindings.
//! Matrices, uniform blocks, control flow and compute stages remain future lowering.
use crate::GpuError;
use std::fmt::Write;
use std::marker::PhantomData;
use std::sync::atomic::AtomicU64;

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
    Sample { texture: u8, sampler: u8, uv: usize, lod: Option<usize> },
}

#[derive(Clone, Copy)]
struct Node { kind: ValueKind, op: Op }

pub struct Graph {
    id: u64,
    nodes: Vec<Node>,
    inputs: [Option<usize>; MAX_INPUTS],
    bindings: [Option<BindingKind>; MAX_INPUTS],
}

/// Native shader source for one fragment entry named gpu_fragment. SPIR-V
/// is a full module and MSL is a complete fragment translation unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterfaceVariable { pub location: u8, pub kind: ValueKind }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingKind { ColorTexture2d, Sampler }

/// Fixed descriptor-set zero binding, mapped to the same Metal texture or sampler index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShaderBinding { pub binding: u8, pub kind: BindingKind }

#[derive(Clone, Copy, Debug)]
pub struct Texture2d { graph: u64, binding: u8 }
#[derive(Clone, Copy, Debug)]
pub struct Sampler { graph: u64, binding: u8 }

#[derive(Clone, Debug)]
pub struct FragmentShader {
    pub spirv: Vec<u32>,
    pub metal: String,
    pub inputs: Vec<InterfaceVariable>,
    pub bindings: Vec<ShaderBinding>,
}

#[derive(Clone, Debug)]
pub struct VertexShader {
    pub spirv: Vec<u32>,
    pub metal: String,
    pub inputs: Vec<InterfaceVariable>,
    pub varyings: Vec<InterfaceVariable>,
    pub bindings: Vec<ShaderBinding>,
}

/// Typed graph output associated with one interpolated vertex/fragment location.
#[derive(Clone, Copy, Debug)]
pub struct Varying {
    graph: u64,
    index: usize,
    variable: InterfaceVariable,
}

#[derive(Clone, Copy)]
enum StageOutput<'a> {
    Fragment(usize),
    Vertex { position: usize, varyings: &'a [Varying] },
}

impl StageOutput<'_> {
    fn is_vertex(self) -> bool { matches!(self, Self::Vertex { .. }) }
}

/// Compare the typed interface before creating a native render pipeline.
/// Extra vertex outputs are allowed; all fragment inputs must be provided.
pub fn validate_link(vertex: &VertexShader, fragment: &FragmentShader) -> Result<(), GpuError> {
    for input in &fragment.inputs {
        if !vertex.varyings.contains(input) {
            return Err(GpuError::InvalidDescriptor("vertex varying does not match fragment input"));
        }
    }
    for binding in &fragment.bindings {
        if vertex.bindings.iter().any(|other| other.binding == binding.binding && other.kind != binding.kind) {
            return Err(GpuError::InvalidDescriptor("vertex and fragment shader binding type conflict"));
        }
    }
    Ok(())
}

impl Graph {
    pub fn new() -> Result<Self, GpuError> {
        let id = crate::resource::allocate_id(&NEXT_GRAPH)?;
        Ok(Self { id, nodes: Vec::new(), inputs: [None; MAX_INPUTS], bindings: [None; MAX_INPUTS] })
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

    fn bind(&mut self, binding: u8, kind: BindingKind) -> Result<(), GpuError> {
        let index = usize::from(binding);
        // Keep within the common Metal sampler-index baseline and one
        // descriptor-set-zero namespace for Vulkan.
        if index >= MAX_INPUTS || (kind == BindingKind::Sampler && index >= 16) {
            return Err(GpuError::InvalidDescriptor("shader resource binding limit"));
        }
        if self.bindings[index].is_some_and(|previous| previous != kind) {
            return Err(GpuError::InvalidDescriptor("shader resource binding type conflict"));
        }
        self.bindings[index] = Some(kind);
        Ok(())
    }

    pub fn texture2d(&mut self, binding: u8) -> Result<Texture2d, GpuError> {
        self.bind(binding, BindingKind::ColorTexture2d)?;
        Ok(Texture2d { graph: self.id, binding })
    }

    pub fn sampler(&mut self, binding: u8) -> Result<Sampler, GpuError> {
        self.bind(binding, BindingKind::Sampler)?;
        Ok(Sampler { graph: self.id, binding })
    }

    fn sample_node(&mut self, texture: Texture2d, sampler: Sampler, uv: Expr<Float2>, lod: Option<Expr<Float>>) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || sampler.graph != self.id
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture2d)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible texture/sampler binding"));
        }
        self.push(Op::Sample { texture: texture.binding, sampler: sampler.binding, uv: self.get(uv)?,
            lod: lod.map(|value| self.get(value)).transpose()? })
    }

    /// Implicit derivative sampling is available in fragment graphs only.
    pub fn sample(&mut self, texture: Texture2d, sampler: Sampler, uv: Expr<Float2>) -> Result<Expr<Float4>, GpuError> {
        self.sample_node(texture, sampler, uv, None)
    }

    /// Explicit level-of-detail color sampling works in vertex and fragment graphs.
    pub fn sample_lod(&mut self, texture: Texture2d, sampler: Sampler, uv: Expr<Float2>, lod: Expr<Float>) -> Result<Expr<Float4>, GpuError> {
        self.sample_node(texture, sampler, uv, Some(lod))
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
        let stage = StageOutput::Fragment(self.get(output)?);
        Ok(FragmentShader { spirv: self.emit_spirv(stage), metal: self.emit_metal(stage), inputs: self.interface(), bindings: self.resource_interface() })
    }

    fn interface(&self) -> Vec<InterfaceVariable> {
        self.inputs.iter().enumerate().filter_map(|(location, index)| {
            index.map(|index| InterfaceVariable { location: location as u8, kind: self.nodes[index].kind })
        }).collect()
    }

    fn resource_interface(&self) -> Vec<ShaderBinding> {
        self.bindings.iter().enumerate().filter_map(|(binding, kind)| {
            kind.map(|kind| ShaderBinding { binding: binding as u8, kind })
        }).collect()
    }

    pub fn varying<T: Value>(&self, location: u8, value: Expr<T>) -> Result<Varying, GpuError> {
        if usize::from(location) >= MAX_INPUTS { return Err(GpuError::InvalidDescriptor("shader varying location limit")); }
        Ok(Varying { graph: self.id, index: self.get(value)?, variable: InterfaceVariable { location, kind: T::KIND } })
    }

    /// Lower clip-space position and typed vertex outputs. Metal flips clip
    /// Y to preserve the Vulkan-positive-height viewport convention.
    pub fn vertex(&self, position: Expr<Float4>, varyings: &[Varying]) -> Result<VertexShader, GpuError> {
        let position = self.get(position)?;
        if self.nodes.iter().any(|node| matches!(node.op, Op::Sample { lod: None, .. })) {
            return Err(GpuError::InvalidDescriptor("vertex shader sampling requires explicit LOD"));
        }
        let mut used = [false; MAX_INPUTS];
        for varying in varyings {
            let slot = usize::from(varying.variable.location);
            if varying.graph != self.id || slot >= MAX_INPUTS || used[slot]
                || self.nodes.get(varying.index).is_none_or(|node| node.kind != varying.variable.kind) {
                return Err(GpuError::InvalidDescriptor("invalid, duplicate or foreign shader varying"));
            }
            used[slot] = true;
        }
        let stage = StageOutput::Vertex { position, varyings };
        Ok(VertexShader { spirv: self.emit_spirv(stage), metal: self.emit_metal(stage),
            inputs: self.interface(), varyings: varyings.iter().map(|v| v.variable).collect(), bindings: self.resource_interface() })
    }

    fn emit_metal(&self, output: StageOutput<'_>) -> String {
        let mut source = String::from("#include <metal_stdlib>\nusing namespace metal;\n");
        let has_inputs = self.inputs.iter().any(Option::is_some);
        if has_inputs {
            source.push_str("struct GpuInput {\n");
            for (location, index) in self.inputs.iter().enumerate() {
                if let Some(index) = index {
                    if output.is_vertex() {
                        let _ = writeln!(source, "  {} i{} [[attribute({})]];", self.nodes[*index].kind.msl(), location, location);
                    } else {
                        let _ = writeln!(source, "  {} i{} [[user(locn{})]];", self.nodes[*index].kind.msl(), location, location);
                    }
                }
            }
            source.push_str("};\n");
        }
        match output {
            StageOutput::Fragment(_) => source.push_str("fragment float4 gpu_fragment("),
            StageOutput::Vertex { varyings, .. } => {
                source.push_str("struct GpuOutput {\n  float4 position [[position]];\n");
                for v in varyings {
                    let kind = v.variable.kind.msl();
                    let location = v.variable.location;
                    let _ = writeln!(source, "  {kind} o{location} [[user(locn{location})]];");
                }
                source.push_str("};\nvertex GpuOutput gpu_vertex(");
            }
        }
        let mut comma = false;
        if has_inputs { source.push_str("GpuInput input [[stage_in]]"); comma = true; }
        for (binding, kind) in self.bindings.iter().enumerate() {
            if let Some(kind) = kind {
                if comma { source.push_str(", "); }
                comma = true;
                match kind {
                    BindingKind::ColorTexture2d => { let _ = write!(source, "texture2d<float> t{binding} [[texture({binding})]]"); }
                    BindingKind::Sampler => { let _ = write!(source, "sampler s{binding} [[sampler({binding})]]"); }
                }
            }
        }
        source.push_str(") {\n");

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
                Op::Sample { texture, sampler, uv, lod } => {
                    let _ = write!(source, "t{texture}.sample(s{sampler}, n{uv}");
                    if let Some(lod) = lod { let _ = write!(source, ", level(n{lod})"); }
                    source.push(')');
                }
            }
            source.push_str(";\n");
        }
        match output {
            StageOutput::Fragment(index) => { let _ = writeln!(source, "  return n{index};\n}}"); }
            StageOutput::Vertex { position, varyings } => {
                source.push_str("  GpuOutput output;\n");
                let _ = writeln!(source, "  output.position = float4(n{position}.x, -n{position}.y, n{position}.z, n{position}.w);");
                for v in varyings {
                    let _ = writeln!(source, "  output.o{} = n{};", v.variable.location, v.index);
                }
                source.push_str("  return output;\n}\n");
            }
        }
        source
    }

    fn emit_spirv(&self, output: StageOutput<'_>) -> Vec<u32> {
        // 1..4 scalar/vector types, 5/6 void/function, 7..10 input
        // pointers, 11..14 output pointers. Vertex-specific block IDs follow.
        const OUT: u32 = 15;
        const EXT: u32 = 16;
        const MAIN: u32 = 17;
        const LABEL: u32 = 18;
        const PER_VERTEX: u32 = 19;
        const OUT_BLOCK_POINTER: u32 = 20;
        const OUT_BLOCK: u32 = 21;
        const UINT: u32 = 22;
        const ZERO: u32 = 23;
        const POSITION_POINTER: u32 = 24;
        let id = |index: usize| 25 + index as u32;
        let mut next = id(self.nodes.len());
        let mut alloc = || { let current = next; next += 1; current };
        let mut interface = Vec::new();
        let mut annotations = Vec::new();
        let mut globals = Vec::new();
        let mut body = Vec::new();
        let mut vertex_outputs = Vec::new();
        let mut resource_vars = [0u32; MAX_INPUTS];

        inst(&mut globals, 22, &[1, 32]);
        for lanes in 2..=4 { inst(&mut globals, 23, &[lanes, 1, lanes]); }
        inst(&mut globals, 19, &[5]);
        inst(&mut globals, 33, &[6, 5]);
        for ty in 1..=4 { inst(&mut globals, 32, &[6 + ty, 1, ty]); }
        for ty in 1..=4 { inst(&mut globals, 32, &[10 + ty, 3, ty]); }
        // Separate image and sampler descriptor bindings in set zero. The
        // sampled-image object is combined only in the function's SSA block.
        let image_type = alloc();
        let sampler_type = alloc();
        let sampled_type = alloc();
        let image_pointer = alloc();
        let sampler_pointer = alloc();
        if self.bindings.iter().any(Option::is_some) {
            inst(&mut globals, 25, &[image_type, 1, 1, 0, 0, 0, 1, 0]); // float 2D sampled image
            inst(&mut globals, 26, &[sampler_type]);
            inst(&mut globals, 27, &[sampled_type, image_type]);
            inst(&mut globals, 32, &[image_pointer, 0, image_type]);
            inst(&mut globals, 32, &[sampler_pointer, 0, sampler_type]);
            for (binding, kind) in self.bindings.iter().enumerate() {
                if let Some(kind) = kind {
                    let variable = alloc();
                    resource_vars[binding] = variable;
                    inst(&mut annotations, 71, &[variable, 34, 0]); // DescriptorSet
                    inst(&mut annotations, 71, &[variable, 33, binding as u32]); // Binding
                    let pointer = if *kind == BindingKind::ColorTexture2d { image_pointer } else { sampler_pointer };
                    inst(&mut globals, 59, &[pointer, variable, 0]);
                }
            }
        }
        match output {
            StageOutput::Fragment(_) => {
                interface.push(OUT);
                inst(&mut annotations, 71, &[OUT, 30, 0]);
                inst(&mut globals, 59, &[14, OUT, 3]);
            }
            StageOutput::Vertex { varyings, .. } => {
                interface.push(OUT_BLOCK);
                inst(&mut annotations, 72, &[PER_VERTEX, 0, 11, 0]); // Position member
                inst(&mut annotations, 71, &[PER_VERTEX, 2]); // Block
                inst(&mut globals, 30, &[PER_VERTEX, 4]);
                inst(&mut globals, 32, &[OUT_BLOCK_POINTER, 3, PER_VERTEX]);
                inst(&mut globals, 21, &[UINT, 32, 0]);
                inst(&mut globals, 43, &[UINT, ZERO, 0]);
                inst(&mut globals, 59, &[OUT_BLOCK_POINTER, OUT_BLOCK, 3]);
                for varying in varyings {
                    let variable = alloc();
                    interface.push(variable);
                    inst(&mut annotations, 71, &[variable, 30, u32::from(varying.variable.location)]);
                    inst(&mut globals, 59, &[10 + varying.variable.kind.spirv_type(), variable, 3]);
                    vertex_outputs.push((variable, varying.index));
                }
            }
        }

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
                Op::Sample { texture, sampler, uv, lod } => {
                    let image = alloc();
                    let sample = alloc();
                    let combined = alloc();
                    inst(&mut body, 61, &[image_type, image, resource_vars[usize::from(texture)]]);
                    inst(&mut body, 61, &[sampler_type, sample, resource_vars[usize::from(sampler)]]);
                    inst(&mut body, 86, &[sampled_type, combined, image, sample]);
                    if let Some(lod) = lod {
                        inst(&mut body, 88, &[ty, value, combined, id(uv), 2, id(lod)]);
                    } else {
                        inst(&mut body, 87, &[ty, value, combined, id(uv)]);
                    }
                }
            }
        }
        let mut words = vec![0x0723_0203, 0x0001_0000, 0, next, 0];
        inst(&mut words, 17, &[1]); // Shader capability
        let mut import = vec![EXT];
        import.extend(string_words("GLSL.std.450"));
        inst(&mut words, 11, &import);
        inst(&mut words, 14, &[0, 1]); // Logical / GLSL450
        let mut entry = vec![if output.is_vertex() { 0 } else { 4 }, MAIN];
        entry.extend(string_words(if output.is_vertex() { "gpu_vertex" } else { "gpu_fragment" }));
        entry.extend(interface);
        inst(&mut words, 15, &entry);
        if !output.is_vertex() { inst(&mut words, 16, &[MAIN, 7]); } // OriginUpperLeft
        words.extend(annotations);
        words.extend(globals);
        inst(&mut words, 54, &[5, MAIN, 0, 6]);
        inst(&mut words, 248, &[LABEL]);
        words.extend(body);
        match output {
            StageOutput::Fragment(index) => inst(&mut words, 62, &[OUT, id(index)]),
            StageOutput::Vertex { position, .. } => {
                inst(&mut words, 65, &[14, POSITION_POINTER, OUT_BLOCK, ZERO]);
                inst(&mut words, 62, &[POSITION_POINTER, id(position)]);
                for (variable, index) in vertex_outputs { inst(&mut words, 62, &[variable, id(index)]); }
            }
        }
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
