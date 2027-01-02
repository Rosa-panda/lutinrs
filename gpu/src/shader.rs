//! Bounded, typed expression graph for visual vertex and fragment shaders.
//!
//! A single DAG emits both a complete SPIR-V 1.0 shader module and equivalent
//! MSL source. This initial scalar/vector subset covers arithmetic, interpolation
//! and common lighting expressions, including texture/sampler bindings and
//! typed uniform blocks. General matrix expressions, storage bindings, control
//! flow and general compute stages remain future lowering.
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
type InverseColumns3=([Expr<Float3>;3],Expr<Float>,Expr<Float>);
type InverseColumns4=([Expr<Float4>;4],Expr<Float>,Expr<Float>);

#[derive(Clone, Copy)]
enum Binary { Add, Sub, Mul, Div, ModFloor, RemTrunc }

impl Binary {
    const fn symbol(self) -> &'static str {
        match self { Self::Add => "+", Self::Sub => "-", Self::Mul => "*", Self::Div => "/", Self::ModFloor | Self::RemTrunc => unreachable!() }
    }
    const fn opcode(self) -> u16 {
        match self { Self::Add => 129, Self::Sub => 131, Self::Mul => 133, Self::Div => 136, Self::ModFloor => 141, Self::RemTrunc => 140 }
    }
}

// GLSL.std.450 instruction IDs, paired with Metal standard-library names.
// https://registry.khronos.org/SPIR-V/specs/unified1/GLSL.std.450.html
#[derive(Clone, Copy)]
enum MathUnary { Abs, Sign, Floor, Ceil, Fract, Trunc, RoundEven, Sin, Cos, Tan, Asin, Acos, Atan, Sinh, Cosh, Tanh, Exp, Log, Exp2, Log2, Sqrt, Rsqrt }
impl MathUnary {
    fn instruction(self) -> u32 { match self {
        Self::Abs => 4, Self::Sign => 6, Self::Floor => 8, Self::Ceil => 9, Self::Fract => 10,
        Self::Trunc => 3, Self::RoundEven => 2,
        Self::Sin => 13, Self::Cos => 14, Self::Tan => 15, Self::Asin => 16, Self::Acos => 17, Self::Atan => 18,
        Self::Sinh => 19, Self::Cosh => 20, Self::Tanh => 21, Self::Exp => 27, Self::Log => 28,
        Self::Exp2 => 29, Self::Log2 => 30, Self::Sqrt => 31, Self::Rsqrt => 32,
    } }
    fn metal(self) -> &'static str { match self {
        Self::Abs => "fabs", Self::Sign => "sign", Self::Floor => "floor", Self::Ceil => "ceil", Self::Fract => "fract",
        Self::Trunc => "trunc", Self::RoundEven => "rint",
        Self::Sin => "sin", Self::Cos => "cos", Self::Tan => "tan", Self::Asin => "asin", Self::Acos => "acos", Self::Atan => "atan",
        Self::Sinh => "sinh", Self::Cosh => "cosh", Self::Tanh => "tanh", Self::Exp => "exp", Self::Log => "log",
        Self::Exp2 => "exp2", Self::Log2 => "log2", Self::Sqrt => "sqrt", Self::Rsqrt => "rsqrt",
    } }
}

#[derive(Clone, Copy)]
enum MathBinary { Min, Max, Step, Atan2 }
impl MathBinary {
    fn instruction(self) -> u32 { match self { Self::Min => 37, Self::Max => 40, Self::Step => 48, Self::Atan2 => 25 } }
    fn metal(self) -> &'static str { match self { Self::Min => "min", Self::Max => "max", Self::Step => "step", Self::Atan2 => "atan2" } }
}

#[derive(Clone, Copy)]
enum Derivative { X, Y, Width }
impl Derivative {
    fn spirv(self) -> u16 { match self { Self::X => 207, Self::Y => 208, Self::Width => 209 } }
    fn metal(self) -> &'static str { match self { Self::X => "dfdx", Self::Y => "dfdy", Self::Width => "fwidth" } }
}

/// Scalar comparison used to select an already evaluated shader value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScalarComparison { Less, LessEqual, Equal, NotEqual, Greater, GreaterEqual }
impl ScalarComparison {
    const fn spirv(self) -> u16 { match self { Self::Less => 184, Self::LessEqual => 188,
        Self::Equal => 180, Self::NotEqual => 183, Self::Greater => 186, Self::GreaterEqual => 190 } }
    const fn metal(self) -> &'static str { match self { Self::Less => "<", Self::LessEqual => "<=",
        Self::Equal => "==", Self::NotEqual => "!=", Self::Greater => ">", Self::GreaterEqual => ">=" } }
}

#[derive(Clone, Copy)]
enum ArrayLayer { Fixed(u32), Bounded { index: usize, count: u32 } }

#[derive(Clone, Copy)]
enum Op {
    Constant([f32; 4]), Input(u8), UintInput(u8), SintInput(u8), VertexIndex, InstanceIndex, PointCoord, FragmentPosition, FrontFacing, SampleIndex, Binary(Binary, usize, usize), Scale(usize, usize),
    Dot(usize, usize), Normalize(usize), Cross(usize, usize), Reflect(usize, usize),
    Select(ScalarComparison, usize, usize, usize, usize),
    SelectComponents(ScalarComparison,usize,usize,usize,usize),
    Clamp(usize, usize, usize), Mix(usize, usize, usize), Pow(usize, usize),
    MathUnary(MathUnary, usize), MathBinary(MathBinary, usize, usize), SmoothStep(usize, usize, usize),
    Length(usize), Distance(usize, usize), FaceForward(usize, usize, usize), Fma(usize, usize, usize), Refract(usize, usize, usize), Derivative(Derivative, usize), Compose2(usize, usize), Compose3(usize, usize, usize),
    Compose4(usize, usize), Compose4Scalars(usize, usize, usize, usize), Xyz(usize), Extract(usize, u8),
    Swizzle(usize, [u8; 4]), Splat(usize), Negate(usize),
    Sample { texture: u8, sampler: u8, uv: usize, lod: Option<usize> },
    SampleOffset2d { texture: u8, sampler: u8, uv: usize, lod: Option<usize>, offset: [i8; 2] },
    SampleGrad { texture: u8, sampler: u8, uv: usize, dx: usize, dy: usize },
    SampleBias2d { texture: u8, sampler: u8, uv: usize, bias: usize },
    TextureExtent { texture: u8, levels: bool, mip: u32 },
    Fetch2d { texture: u8, x: ArrayLayer, y: ArrayLayer, mip: u32,sample:Option<ArrayLayer> },
    Fetch3 { texture: u8, coordinate: [ArrayLayer; 3], mip: u32, sample: Option<ArrayLayer> },
    ArraySample { texture: u8, sampler: u8, uv: usize, layer: ArrayLayer, lod: Option<usize>, grad:Option<(usize,usize)> },
    DepthSample { texture: u8, sampler: u8, uv: usize, reference: usize, level_zero: bool },
    DepthValue { texture: u8, sampler: u8, uv: usize, level_zero: bool },
    DepthGather { texture: u8, sampler: u8, uv: usize, reference: usize },
    DepthArraySample{texture:u8,sampler:u8,uv:usize,layer:ArrayLayer,reference:Option<usize>,level_zero:bool},
    DepthArrayGather{texture:u8,sampler:u8,uv:usize,layer:ArrayLayer,reference:usize},
    DepthCubeSample{texture:u8,sampler:u8,direction:usize,layer:Option<ArrayLayer>,reference:Option<usize>,level_zero:bool},
    ColorGather {texture:u8,sampler:u8,uv:usize,component:u8,layer:Option<ArrayLayer>},
    Uniform(u8), MatrixTransform { matrix: u8, value: usize },
    PaletteTransform { matrix: u8, index: ArrayLayer, value: usize },
    PaletteLoad { binding: u8, index: ArrayLayer },
}

#[derive(Clone, Copy)]
struct Node { kind: ValueKind, op: Op }

pub struct Graph {
    id: u64,
    nodes: Vec<Node>,
    inputs: [Option<usize>; MAX_INPUTS],
    input_interpolation: [Interpolation; MAX_INPUTS],
    bindings: [Option<BindingKind>; MAX_INPUTS],
    array_layers: [u32; MAX_INPUTS],
    fetch_requirements: [[u32; 4]; MAX_INPUTS],
    query_mips: [u32; MAX_INPUTS],
}

/// Native shader source for one fragment entry named gpu_fragment. SPIR-V
/// is a full module and MSL is a complete fragment translation unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterfaceVariable { pub location: u8, pub kind: ValueKind, pub unsigned_input: bool, pub signed_input:bool, pub interpolation: Interpolation }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Interpolation { #[default] Perspective, Flat, NoPerspective,CentroidPerspective,CentroidNoPerspective,SamplePerspective,SampleNoPerspective }
impl Interpolation {
    const fn spirv(self,fragment_input:bool)->[Option<u32>;2]{
        let interpolation=match self{Self::Flat=>Some(14),Self::NoPerspective|Self::CentroidNoPerspective|Self::SampleNoPerspective=>Some(13),_=>None};
        let sampling=if fragment_input{match self{Self::CentroidPerspective|Self::CentroidNoPerspective=>Some(16),Self::SamplePerspective|Self::SampleNoPerspective=>Some(17),_=>None}}else{None};
        [interpolation,sampling]
    }
    const fn metal(self)->&'static str{match self{Self::Perspective=>"",Self::Flat=>", flat",Self::NoPerspective=>", center_no_perspective",Self::CentroidPerspective=>", centroid_perspective",Self::CentroidNoPerspective=>", centroid_no_perspective",Self::SamplePerspective=>", sample_perspective",Self::SampleNoPerspective=>", sample_no_perspective"}}
    pub const fn samples_per_fragment(self)->bool{matches!(self,Self::SamplePerspective|Self::SampleNoPerspective)}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingKind { ColorTexture1d, ColorTexture1dArray, ColorTexture2d, ColorTexture2dMs(u8), ColorTexture2dMsArray(u8), ColorTexture3d, ColorTextureCube, ColorTexture2dArray, ColorTextureCubeArray, DepthTexture2d,DepthTexture2dMs(u8),DepthTexture2dMsArray(u8),DepthTexture2dArray,DepthTextureCube,DepthTextureCubeArray, Sampler, ComparisonSampler, Uniform(ValueKind), UniformMat3, UniformMat4, UniformMat4Array(u16), UniformMat3Array(u16), UniformVec4Array(u16) }

/// Fixed descriptor-set zero binding. Metal texture/sampler indices match the
/// binding, while uniform buffers reserve indices 0..7 for vertex streams.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShaderBinding { pub binding: u8, pub kind: BindingKind, pub minimum_layers: u32, pub minimum_query_mips: u32, pub fetch_minimum: [u32; 4] }

impl ShaderBinding {
    pub const fn metal_index(self) -> Option<u8> {
        match self.kind {
            BindingKind::Uniform(_) | BindingKind::UniformMat3 | BindingKind::UniformMat4 | BindingKind::UniformMat4Array(_) | BindingKind::UniformMat3Array(_) | BindingKind::UniformVec4Array(_) if self.binding < 23 => Some(self.binding + 8),
            BindingKind::Sampler | BindingKind::ComparisonSampler if self.binding < 16 => Some(self.binding),
            BindingKind::ColorTexture1d | BindingKind::ColorTexture1dArray | BindingKind::ColorTexture2d | BindingKind::ColorTexture2dMs(_) | BindingKind::ColorTexture2dMsArray(_) | BindingKind::ColorTexture3d | BindingKind::ColorTextureCube | BindingKind::ColorTexture2dArray | BindingKind::ColorTextureCubeArray | BindingKind::DepthTexture2d | BindingKind::DepthTexture2dMs(_) | BindingKind::DepthTexture2dMsArray(_) | BindingKind::DepthTexture2dArray | BindingKind::DepthTextureCube | BindingKind::DepthTextureCubeArray if self.binding < 32 => Some(self.binding),
            _ => None,
        }
    }
    /// Conservative std140-compatible descriptor range, with a whole vec4
    /// slot for each scalar/vector and four slots for a column-major mat4.
    pub const fn minimum_uniform_bytes(self) -> Option<u64> {
        match self.kind { BindingKind::Uniform(_) => Some(16), BindingKind::UniformMat3 => Some(48), BindingKind::UniformMat4 => Some(64), BindingKind::UniformMat4Array(count) => Some(count as u64 * 64), BindingKind::UniformMat3Array(count) => Some(count as u64 * 48), BindingKind::UniformVec4Array(count) => Some(count as u64 * 16), _ => None }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Texture2d { graph: u64, binding: u8 }
#[derive(Clone, Copy, Debug)]
pub struct Texture1d { graph: u64, binding: u8 }
#[derive(Clone, Copy, Debug)]
pub struct Texture1dArray { graph: u64, binding: u8 }
#[derive(Clone, Copy, Debug)]
pub struct SpatialTexture { graph: u64, binding: u8, kind: BindingKind }
#[derive(Clone, Copy, Debug)]
pub struct Texture2dArray { graph: u64, binding: u8 }
#[derive(Clone, Copy, Debug)]
pub struct TextureCubeArray { graph: u64, binding: u8 }
#[derive(Clone, Copy, Debug)]
pub struct Sampler { graph: u64, binding: u8 }
#[derive(Clone, Copy, Debug)]
pub struct DepthTexture2d { graph: u64, binding: u8 }
#[derive(Clone,Copy,Debug)]
pub struct ColorTexture2dMs{graph:u64,binding:u8,samples:u8}
#[derive(Clone,Copy,Debug)]
pub struct DepthTexture2dMs{graph:u64,binding:u8,samples:u8}
#[derive(Clone,Copy,Debug)]
pub struct ColorTexture2dMsArray{graph:u64,binding:u8,samples:u8}
#[derive(Clone,Copy,Debug)]
pub struct DepthTexture2dMsArray{graph:u64,binding:u8,samples:u8}

#[derive(Clone,Copy,Debug)]
pub struct DepthTexture2dArray{graph:u64,binding:u8}
#[derive(Clone,Copy,Debug)]
pub struct DepthTextureCube{graph:u64,binding:u8}
#[derive(Clone,Copy,Debug)]
pub struct DepthTextureCubeArray{graph:u64,binding:u8}
#[derive(Clone, Copy, Debug)]
pub struct ComparisonSampler { graph: u64, binding: u8 }
#[derive(Clone, Copy, Debug)]
pub struct Uniform<T: Value> { graph: u64, binding: u8, marker: PhantomData<fn() -> T> }
#[derive(Clone, Copy, Debug)]
pub struct UniformMat4 { graph: u64, binding: u8 }
#[derive(Clone, Copy, Debug)]
pub struct UniformMat4Array { graph: u64, binding: u8, count: u16 }
#[derive(Clone, Copy, Debug)]
pub struct UniformMat3Array { graph: u64, binding: u8, count: u16 }
#[derive(Clone, Copy, Debug)]
pub struct UniformVec4Array { graph: u64, binding: u8, count: u16 }
/// Uniform scalar/vector arrays use exact 16-byte padded elements on both backends.
#[derive(Clone,Copy,Debug)]
pub struct UniformPaddedArray<T:Value>{palette:UniformVec4Array,marker:PhantomData<fn()->T>}
impl<T:Value> UniformPaddedArray<T>{
    pub const fn count(self)->u16{self.palette.count}
    pub const fn binding_kind(self)->BindingKind{BindingKind::UniformVec4Array(self.palette.count)}
    /// Exact CPU staging representation; use the existing uniform packer/arena.
    pub fn data(self,values:&[f32])->crate::uniform::UniformData<'_>{crate::uniform::UniformData::PaddedVectorPalette{kind:T::KIND,values}}
}

#[derive(Clone, Copy, Debug)]
pub struct UniformMat3 { graph: u64, binding: u8 }
/// Portable column-major 2x2 uniform represented by two native padded vec4 slots.
#[derive(Clone,Copy,Debug)]
pub struct UniformMat2{palette:UniformVec4Array}
#[derive(Clone,Copy,Debug)]
pub struct UniformMat2Array{palette:UniformVec4Array,count:u16}
impl UniformMat2{
    pub const fn binding_kind(self)->BindingKind{BindingKind::UniformVec4Array(2)}
    pub fn data(self,matrix:&[[f32;2];2])->crate::uniform::UniformData<'_>{crate::uniform::UniformData::Mat2(matrix)}
}
impl UniformMat2Array{
    pub const fn count(self)->u16{self.count}
    pub const fn binding_kind(self)->BindingKind{BindingKind::UniformVec4Array(self.count*2)}
    pub fn data(self,matrices:&[[[f32;2];2]])->crate::uniform::UniformData<'_>{crate::uniform::UniformData::Mat2Palette(matrices)}
}


#[derive(Clone, Debug)]
pub struct FragmentShader {
    color_outputs: u8,
    dual_source:bool,
    point_coords: bool,
    sample_index:bool,
    coverage_samples:Option<u8>,
    writes_depth: bool,
    spirv: Vec<u32>,
    metal: String,
    inputs: Vec<InterfaceVariable>,
    bindings: Vec<ShaderBinding>,
}

impl FragmentShader {
    pub const fn color_outputs(&self) -> u8 { self.color_outputs }
    pub const fn dual_source(&self)->bool{self.dual_source}
    pub const fn uses_point_coordinates(&self) -> bool { self.point_coords }
    pub const fn uses_sample_index(&self)->bool{self.sample_index}
    pub const fn coverage_samples(&self)->Option<u8>{self.coverage_samples}
    pub fn requires_sample_shading(&self)->bool{self.sample_index||self.inputs.iter().any(|input|input.interpolation.samples_per_fragment())}
    pub const fn writes_depth(&self) -> bool { self.writes_depth }
    pub fn spirv(&self) -> &[u32] { &self.spirv }
    pub fn metal(&self) -> &str { &self.metal }
    pub fn inputs(&self) -> &[InterfaceVariable] { &self.inputs }
    pub fn bindings(&self) -> &[ShaderBinding] { &self.bindings }
    pub fn into_sources(self) -> (Vec<u32>, String) { (self.spirv, self.metal) }
}

#[derive(Clone, Debug)]
pub struct VertexShader {
    point_size: Option<u8>,
    spirv: Vec<u32>,
    metal: String,
    inputs: Vec<InterfaceVariable>,
    varyings: Vec<InterfaceVariable>,
    bindings: Vec<ShaderBinding>,
}

impl VertexShader {
    pub const fn point_size_one(&self) -> bool { matches!(self.point_size, Some(1)) }
    pub const fn point_size(&self) -> Option<u8> { self.point_size }
    pub fn spirv(&self) -> &[u32] { &self.spirv }
    pub fn metal(&self) -> &str { &self.metal }
    pub fn inputs(&self) -> &[InterfaceVariable] { &self.inputs }
    pub fn varyings(&self) -> &[InterfaceVariable] { &self.varyings }
    pub fn bindings(&self) -> &[ShaderBinding] { &self.bindings }
    pub fn into_sources(self) -> (Vec<u32>, String) { (self.spirv, self.metal) }
}

/// A bounded RGBA8 image map: one input color, one output color at the same coordinate.
/// Native storage-image dispatch is separate from the source contract.
#[derive(Clone, Debug, PartialEq)]
pub struct ComputeImageMapShader { spirv: Vec<u32>, metal: String, source_count: u8, format:crate::TextureFormat, source_format:crate::TextureFormat,second_format:Option<crate::TextureFormat> }
impl ComputeImageMapShader {
    /// Destination storage-image format.
    pub const fn format(&self) -> crate::TextureFormat { self.format }
    pub const fn source_format(&self) -> crate::TextureFormat { self.source_format }
    pub const fn second_format(&self) -> Option<crate::TextureFormat> { self.second_format }
    pub fn spirv(&self) -> &[u32] { &self.spirv }
    pub fn metal(&self) -> &str { &self.metal }
    pub const fn workgroup_size(&self) -> [u32; 3] { [8, 8, 1] }
    pub const fn source_count(&self) -> u8 { self.source_count }
    pub fn dispatch_groups(&self, extent: crate::Extent2d) -> Result<[u32; 3], GpuError> {
        let groups = [extent.width().div_ceil(8), extent.height().div_ceil(8), 1];
        if groups[0] > 65_535 || groups[1] > 65_535 { return Err(GpuError::InvalidDescriptor("image map exceeds portable workgroup count")); }
        Ok(groups)
    }
}

#[derive(Clone, Copy)]
enum ComputeInput { Buffer(u32), Color(u32), Absent }
struct ComputeNodeContext { id_base: u32, ext: u32, bool_types: [u32; 4], inputs: [ComputeInput; 2] }

/// A bounded one-dimensional compute map over owned vec4 storage buffers.
/// Source at binding 0, destination at binding 1, count uniform at binding 2.
/// Native submission is the responsibility of the general device adapter.
#[derive(Clone, Debug, PartialEq)]
pub struct ComputeMapShader {
    spirv: Vec<u32>,
    metal: String,
    workgroup_size: u32,
    source_count: u8,
    element_kind:ValueKind,
    source_kind:ValueKind,
    second_kind:Option<ValueKind>,
}

impl ComputeMapShader {
    pub fn spirv(&self) -> &[u32] { &self.spirv }
    pub fn metal(&self) -> &str { &self.metal }
    pub const fn workgroup_size(&self) -> u32 { self.workgroup_size }
    pub const fn source_count(&self) -> u8 { self.source_count }
    pub const fn element_kind(&self)->ValueKind{self.element_kind}
    /// Native float-array stride; Vec3 is aligned to 16 bytes (padding unspecified).
    const fn stride_for(kind:ValueKind)->u64{match kind{ValueKind::Scalar=>4,ValueKind::Vec2=>8,ValueKind::Vec3|ValueKind::Vec4=>16}}
    pub const fn element_stride(&self)->u64{Self::stride_for(self.element_kind)}
    pub const fn source_kind(&self)->ValueKind{self.source_kind}
    pub const fn second_kind(&self)->Option<ValueKind>{self.second_kind}
    pub const fn source_stride(&self)->u64{Self::stride_for(self.source_kind)}
    pub const fn second_stride(&self)->u64{match self.second_kind{Some(kind)=>Self::stride_for(kind),None=>0}}
    pub fn into_sources(self) -> (Vec<u32>, String) { (self.spirv, self.metal) }
    pub fn dispatch_groups(&self, elements: u32) -> Result<[u32; 3], GpuError> {
        if elements == 0 || !(1..=128).contains(&self.workgroup_size) {
            return Err(GpuError::InvalidDescriptor("invalid compute element/workgroup count"));
        }
        let groups = elements.div_ceil(self.workgroup_size);
        if groups > 65_535 { return Err(GpuError::InvalidDescriptor("compute dispatch exceeds portable group count")); }
        Ok([groups, 1, 1])
    }

    /// Check descriptor bounds before a native adapter binds its buffers.
    /// Actual resources still need device-identity and usage validation.
    pub fn validate_buffers(&self, elements: u32, source: crate::BufferDescriptor,
        destination: crate::BufferDescriptor, count: crate::BufferDescriptor) -> Result<(), GpuError> {
        if self.source_count != 1 { return Err(GpuError::InvalidDescriptor("two-source shader requires zip dispatch")); }
        self.validate_map_buffer_ranges(elements, source, destination, count)
    }

    pub fn validate_zip_buffers(&self, elements: u32, sources: [crate::BufferDescriptor; 2], destination: crate::BufferDescriptor, count: crate::BufferDescriptor) -> Result<(), GpuError> {
        if self.source_count != 2 { return Err(GpuError::InvalidDescriptor("zip dispatch requires two-source shader")); }
        self.validate_map_buffer_ranges(elements, sources[0], destination, count)?;
        if !sources[1].usage().contains(crate::BufferUsage::STORAGE) { return Err(GpuError::InvalidDescriptor("second compute source requires storage usage")); }
        sources[1].validate_range(0, u64::from(elements) * self.second_stride())
    }

    fn validate_map_buffer_ranges(&self, elements: u32, source: crate::BufferDescriptor, destination: crate::BufferDescriptor, count: crate::BufferDescriptor) -> Result<(), GpuError> {
        self.dispatch_groups(elements)?;
        let bytes = u64::from(elements).checked_mul(self.element_stride()).ok_or(GpuError::SizeOverflow)?;
        if !source.usage().contains(crate::BufferUsage::STORAGE)
            || !destination.usage().contains(crate::BufferUsage::STORAGE)
            || !count.usage().contains(crate::BufferUsage::UNIFORM) {
            return Err(GpuError::InvalidDescriptor("compute map binding usage mismatch"));
        }
        source.validate_range(0,u64::from(elements).checked_mul(self.source_stride()).ok_or(GpuError::SizeOverflow)?)?;
        destination.validate_range(0, bytes)?;
        count.validate_range(0, 4)
    }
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
    FragmentPair(usize, usize),
    FragmentColors(&'a [usize]),
    FragmentAdvanced { colors:&'a [usize],depth:Option<usize>,cutout:Option<(usize,usize)>,dual_source:bool,coverage:Option<(usize,u8)> },
    FragmentCutout(usize, usize),
    DepthCutout(usize, usize),
    FragmentDepth(usize, usize),
    Vertex { position: usize, varyings: &'a [Varying], point_size: Option<PointOutput> },
}

#[derive(Clone,Copy)]
enum PointOutput { Fixed(u8), Dynamic { index:usize, maximum:u8 } }
impl PointOutput {
    fn maximum(self)->u8 { match self { Self::Fixed(size)=>size,Self::Dynamic {maximum,..}=>maximum } }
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
        Ok(Self { id, nodes: Vec::new(), inputs: [None; MAX_INPUTS], input_interpolation: [Interpolation::Perspective; MAX_INPUTS], bindings: [None; MAX_INPUTS], array_layers: [0; MAX_INPUTS], fetch_requirements: [[0; 4]; MAX_INPUTS], query_mips: [0; MAX_INPUTS] })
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
        self.input_interpolated(location, Interpolation::Perspective)
    }

    /// Fragment inputs may specify a matching interpolation policy.
    pub fn input_interpolated<T: Value>(&mut self, location: u8, interpolation: Interpolation) -> Result<Expr<T>, GpuError> {
        let slot = usize::from(location);
        if slot >= MAX_INPUTS { return Err(GpuError::InvalidDescriptor("shader input location limit")); }
        if let Some(index) = self.inputs[slot] {
            if self.nodes[index].kind != T::KIND || !matches!(self.nodes[index].op, Op::Input(_)) || self.input_interpolation[slot] != interpolation {
                return Err(GpuError::InvalidDescriptor("shader input location type mismatch"));
            }
            return Ok(Expr { graph: self.id, index, marker: PhantomData });
        }
        let expr = self.push(Op::Input(location))?;
        self.inputs[slot] = Some(expr.index);
        self.input_interpolation[slot] = interpolation;
        Ok(expr)
    }

    /// Read an unsigned integer vertex attribute and convert explicitly into
    /// the corresponding float graph value. Integers beyond float32 exact
    /// precision may round; this is not an integer arithmetic expression.
    pub fn vertex_uint_input_as_float<T: Value>(&mut self, location: u8) -> Result<Expr<T>, GpuError> {
        let slot = usize::from(location);
        if slot >= MAX_INPUTS { return Err(GpuError::InvalidDescriptor("unsigned vertex input location out of range")); }
        if let Some(index) = self.inputs[slot] {
            if self.nodes[index].kind != T::KIND || !matches!(self.nodes[index].op, Op::UintInput(_)) {
                return Err(GpuError::InvalidDescriptor("shader input location type mismatch"));
            }
            return Ok(Expr { graph: self.id, index, marker: PhantomData });
        }
        let expr = self.push(Op::UintInput(location))?;
        self.inputs[slot] = Some(expr.index);
        Ok(expr)
    }

    /// Read and explicitly convert signed integer vertex attributes to graph
    /// floats. Values beyond float32 exact integer range may round.
    pub fn vertex_sint_input_as_float<T:Value>(&mut self,location:u8)->Result<Expr<T>,GpuError>{
        let slot=usize::from(location);if slot>=MAX_INPUTS{return Err(GpuError::InvalidDescriptor("signed vertex input location out of range"));}
        if let Some(index)=self.inputs[slot]{
            if self.nodes[index].kind!=T::KIND||!matches!(self.nodes[index].op,Op::SintInput(_)){return Err(GpuError::InvalidDescriptor("shader input location type mismatch"));}
            return Ok(Expr{graph:self.id,index,marker:PhantomData});
        }
        let expr=self.push(Op::SintInput(location))?;self.inputs[slot]=Some(expr.index);Ok(expr)
    }

    /// Normalized fragment position within an ordinary rasterized point sprite.
    /// The render plan requires point-list topology before native submission.
    pub fn point_coord(&mut self) -> Result<Expr<Float2>, GpuError> { self.push(Op::PointCoord) }

    fn uses_point_coord(&self) -> bool { self.nodes.iter().any(|node| matches!(node.op, Op::PointCoord)) }

    /// Window-relative fragment x/y, normalized depth and reciprocal clip w.
    pub fn fragment_position(&mut self) -> Result<Expr<Float4>, GpuError> { self.push(Op::FragmentPosition) }
    /// Face orientation as a float flag: 1.0 front, 0.0 back.
    pub fn front_facing(&mut self) -> Result<Expr<Float>, GpuError> { self.push(Op::FrontFacing) }
    fn uses_fragment_position(&self) -> bool { self.nodes.iter().any(|node| matches!(node.op, Op::FragmentPosition)) }
    fn uses_front_facing(&self) -> bool { self.nodes.iter().any(|node| matches!(node.op, Op::FrontFacing)) }
    /// Current multisample fragment sample id, exact f32 in the admitted
    /// 2/4/8 sample count. Use in a fragment graph requests per-sample shading.
    pub fn fragment_sample_index_as_float(&mut self)->Result<Expr<Float>,GpuError>{self.push(Op::SampleIndex)}
    fn uses_sample_index(&self)->bool{self.nodes.iter().any(|node|matches!(node.op,Op::SampleIndex))}
    fn uses_fragment_builtins(&self) -> bool { self.uses_point_coord() || self.uses_fragment_position() || self.uses_front_facing() || self.uses_sample_index() }

    /// Absolute, nonnegative vertex identifier as f32; exact integer precision through 2^24.
    pub fn vertex_index_as_float(&mut self) -> Result<Expr<Float>, GpuError> { self.push(Op::VertexIndex) }
    /// Absolute instance identifier as f32; includes the first instance offset.
    pub fn instance_index_as_float(&mut self) -> Result<Expr<Float>, GpuError> { self.push(Op::InstanceIndex) }
    fn uses_vertex_index(&self) -> bool { self.nodes.iter().any(|node| matches!(node.op, Op::VertexIndex)) }
    fn uses_instance_index(&self) -> bool { self.nodes.iter().any(|node| matches!(node.op, Op::InstanceIndex)) }

    fn validate_fragment_inputs(&self) -> Result<(), GpuError> {
        if self.uses_vertex_index() || self.uses_instance_index() || self.nodes.iter().any(|node| matches!(node.op, Op::UintInput(_)|Op::SintInput(_))) {
            return Err(GpuError::InvalidDescriptor("integer vertex input and draw indices are only available in vertex stage"));
        }
        Ok(())
    }

    fn bind(&mut self, binding: u8, kind: BindingKind) -> Result<(), GpuError> {
        let index = usize::from(binding);
        // Keep within the common Metal sampler-index baseline and one
        // descriptor-set-zero namespace for Vulkan.
        if index >= MAX_INPUTS
            || (matches!(kind, BindingKind::Sampler | BindingKind::ComparisonSampler) && index >= 16)
            || (matches!(kind, BindingKind::Uniform(_) | BindingKind::UniformMat3 | BindingKind::UniformMat4 | BindingKind::UniformMat4Array(_) | BindingKind::UniformMat3Array(_) | BindingKind::UniformVec4Array(_)) && index >= 23) {
            return Err(GpuError::InvalidDescriptor("shader resource binding limit"));
        }
        if self.bindings[index].is_some_and(|previous| previous != kind) {
            return Err(GpuError::InvalidDescriptor("shader resource binding type conflict"));
        }
        self.bindings[index] = Some(kind);
        Ok(())
    }

    pub fn texture1d(&mut self, binding: u8) -> Result<Texture1d, GpuError> {
        self.bind(binding, BindingKind::ColorTexture1d)?;
        Ok(Texture1d { graph: self.id, binding })
    }
    /// Fragment-stage single-mip line sampling with a scalar coordinate.
    pub fn sample_line(&mut self, texture: Texture1d, sampler: Sampler, coordinate: Expr<Float>) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || sampler.graph != self.id
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture1d)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible line texture/sampler"));
        }
        self.push(Op::Sample { texture: texture.binding, sampler: sampler.binding, uv: self.get(coordinate)?, lod: None })
    }

    pub fn texture1d_array(&mut self, binding: u8) -> Result<Texture1dArray, GpuError> {
        self.bind(binding, BindingKind::ColorTexture1dArray)?;
        Ok(Texture1dArray { graph: self.id, binding })
    }

    /// Fragment sampling of a single-mip line array at a checked fixed layer.
    pub fn sample_line_array(&mut self, texture: Texture1dArray, sampler: Sampler, coordinate: Expr<Float>, layer: u32) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || sampler.graph != self.id || layer >= 32768
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture1dArray)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible line array texture/sampler/layer"));
        }
        let output = self.push(Op::ArraySample { texture: texture.binding, sampler: sampler.binding, uv: self.get(coordinate)?, layer: ArrayLayer::Fixed(layer), lod: None, grad:None })?;
        self.array_layers[usize::from(texture.binding)] = self.array_layers[usize::from(texture.binding)].max(layer + 1);
        Ok(output)
    }

    /// Fragment sampling with a bounded dynamic layer index and one mip.
    /// Non-finite indices select zero; finite indices clamp and floor.
    pub fn sample_line_array_dynamic(&mut self, texture: Texture1dArray, sampler: Sampler, coordinate: Expr<Float>, index: Expr<Float>, count: u32) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || sampler.graph != self.id || !(1..=32768).contains(&count)
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture1dArray)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible dynamic line array texture/sampler/count"));
        }
        let output = self.push(Op::ArraySample { texture: texture.binding, sampler: sampler.binding, uv: self.get(coordinate)?,
            layer: ArrayLayer::Bounded { index: self.get(index)?, count }, lod: None, grad:None })?;
        self.array_layers[usize::from(texture.binding)] = self.array_layers[usize::from(texture.binding)].max(count);
        Ok(output)
    }

    pub fn texture2d(&mut self, binding: u8) -> Result<Texture2d, GpuError> {
        self.bind(binding, BindingKind::ColorTexture2d)?;
        Ok(Texture2d { graph: self.id, binding })
    }

    /// Exact unfiltered color texel read, with integer coordinates and a
    /// view-relative mip. The bound view must contain this texel.
    pub fn fetch_texel2d(&mut self, texture: Texture2d, x: u32, y: u32, mip: u32) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || mip >= 32 || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture2d) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible texel fetch texture/mip"));
        }
        self.fetch_2d_fixed(texture.binding, x, y, mip)
    }

    /// Exact scalar depth texel read, without filtering or comparison sampling.
    pub fn fetch_depth2d(&mut self, texture: DepthTexture2d, x: u32, y: u32, mip: u32) -> Result<Expr<Float>, GpuError> {
        if texture.graph != self.id || mip >= 32 || self.bindings[usize::from(texture.binding)] != Some(BindingKind::DepthTexture2d) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible depth texel fetch texture/mip"));
        }
        self.fetch_2d_fixed(texture.binding, x, y, mip)
    }

    fn fetch_2d_fixed<T: Value>(&mut self, texture: u8, x: u32, y: u32, mip: u32) -> Result<Expr<T>, GpuError> {
        let minimum = |coordinate: u32| -> Result<u32, GpuError> {
            if coordinate == 0 { return Ok(1); }
            let scaled = (u64::from(coordinate) + 1) << mip;
            u32::try_from(scaled).map_err(|_| GpuError::SizeOverflow)
        };
        let required = [minimum(x)?, minimum(y)?, 1, mip + 1];
        let output = self.push(Op::Fetch2d { texture, x: ArrayLayer::Fixed(x), y: ArrayLayer::Fixed(y), mip,sample:None })?;
        let entry = &mut self.fetch_requirements[usize::from(texture)];
        for (current, required) in entry.iter_mut().zip(required) { *current = (*current).max(required); }
        Ok(output)
    }

    /// Read an unfiltered texel from the declared prefix of a view mip.
    /// Dynamic x/y indices are clamped/floored independently; nonfinite selects zero.
    pub fn fetch_texel2d_dynamic(&mut self, texture: Texture2d, x: Expr<Float>, y: Expr<Float>, width: u32, height: u32, mip: u32) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture2d) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible dynamic texel fetch texture"));
        }
        self.fetch_2d_dynamic(texture.binding, x, y, width, height, mip)
    }

    /// Bounded dynamic scalar depth read with a declared view-relative rectangle.
    pub fn fetch_depth2d_dynamic(&mut self, texture: DepthTexture2d, x: Expr<Float>, y: Expr<Float>, width: u32, height: u32, mip: u32) -> Result<Expr<Float>, GpuError> {
        if texture.graph != self.id || self.bindings[usize::from(texture.binding)] != Some(BindingKind::DepthTexture2d) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible dynamic depth fetch texture"));
        }
        self.fetch_2d_dynamic(texture.binding, x, y, width, height, mip)
    }

    /// Multisample texture texel access without a sampler. Sample count and
    /// individual sample index are statically bounded; only owned 2D views.
    pub fn multisample_color_texture2d(&mut self,binding:u8,samples:u8)->Result<ColorTexture2dMs,GpuError>{
        if !matches!(samples,2|4|8){return Err(GpuError::InvalidDescriptor("multisample color binding requires 2/4/8 samples"));}
        self.bind(binding,BindingKind::ColorTexture2dMs(samples))?;Ok(ColorTexture2dMs{graph:self.id,binding,samples})
    }
    pub fn multisample_depth_texture2d(&mut self,binding:u8,samples:u8)->Result<DepthTexture2dMs,GpuError>{
        if !matches!(samples,2|4|8){return Err(GpuError::InvalidDescriptor("multisample depth binding requires 2/4/8 samples"));}
        self.bind(binding,BindingKind::DepthTexture2dMs(samples))?;Ok(DepthTexture2dMs{graph:self.id,binding,samples})
    }
    pub fn fetch_color_ms2d_dynamic(&mut self,texture:ColorTexture2dMs,coordinate:[Expr<Float>;2],extent:[u32;2],sample:u8)->Result<Expr<Float4>,GpuError>{
        if texture.graph!=self.id||sample>=texture.samples||self.bindings[usize::from(texture.binding)]!=Some(BindingKind::ColorTexture2dMs(texture.samples)){return Err(GpuError::InvalidDescriptor("foreign color MS texture or out-of-range sample"));}
        self.fetch_ms2d_dynamic(texture.binding,coordinate,extent,ArrayLayer::Fixed(u32::from(sample)))
    }
    /// Native Vulkan sampled multisample array declarations. Metal shaped
    /// multisample resources are currently unadmitted by the native device.
    pub fn multisample_color_texture2d_array(&mut self,binding:u8,samples:u8)->Result<ColorTexture2dMsArray,GpuError>{
        if !matches!(samples,2|4|8){return Err(GpuError::InvalidDescriptor("multisample array requires 2/4/8 samples"));}
        self.bind(binding,BindingKind::ColorTexture2dMsArray(samples))?;
        Ok(ColorTexture2dMsArray{graph:self.id,binding,samples})
    }
    pub fn multisample_depth_texture2d_array(&mut self,binding:u8,samples:u8)->Result<DepthTexture2dMsArray,GpuError>{
        if !matches!(samples,2|4|8){return Err(GpuError::InvalidDescriptor("multisample array requires 2/4/8 samples"));}
        self.bind(binding,BindingKind::DepthTexture2dMsArray(samples))?;
        Ok(DepthTexture2dMsArray{graph:self.id,binding,samples})
    }
    /// Bounded x/y/layer/sample indices. Extent component 2 is view-relative
    /// layer count rather than 3D depth. Source must initialize every declared
    /// layer of the bound view before drawing.
    pub fn fetch_color_ms2d_array(&mut self,texture:ColorTexture2dMsArray,coordinate:[Expr<Float>;3],extent:[u32;3],sample:Expr<Float>)->Result<Expr<Float4>,GpuError>{
        if texture.graph!=self.id||self.bindings[usize::from(texture.binding)]!=Some(BindingKind::ColorTexture2dMsArray(texture.samples)){return Err(GpuError::InvalidDescriptor("foreign color multisample array"));}
        let sample=ArrayLayer::Bounded{index:self.get(sample)?,count:u32::from(texture.samples)};
        self.fetch_ms_array(texture.binding,coordinate,extent,sample)
    }
    pub fn fetch_depth_ms2d_array(&mut self,texture:DepthTexture2dMsArray,coordinate:[Expr<Float>;3],extent:[u32;3],sample:Expr<Float>)->Result<Expr<Float>,GpuError>{
        if texture.graph!=self.id||self.bindings[usize::from(texture.binding)]!=Some(BindingKind::DepthTexture2dMsArray(texture.samples)){return Err(GpuError::InvalidDescriptor("foreign depth multisample array"));}
        let sample=ArrayLayer::Bounded{index:self.get(sample)?,count:u32::from(texture.samples)};
        self.fetch_ms_array(texture.binding,coordinate,extent,sample)
    }
    fn fetch_ms_array<T:Value>(&mut self,texture:u8,coordinate:[Expr<Float>;3],extent:[u32;3],sample:ArrayLayer)->Result<Expr<T>,GpuError>{
        if extent.iter().any(|count|!(1..=32768).contains(count)){return Err(GpuError::InvalidDescriptor("multisample array fetch bound"));}
        let coordinate=[ArrayLayer::Bounded{index:self.get(coordinate[0])?,count:extent[0]},ArrayLayer::Bounded{index:self.get(coordinate[1])?,count:extent[1]},ArrayLayer::Bounded{index:self.get(coordinate[2])?,count:extent[2]}];
        let output=self.push(Op::Fetch3{texture,coordinate,mip:0,sample:Some(sample)})?;
        let entry=&mut self.fetch_requirements[usize::from(texture)];
        for (current,required) in entry.iter_mut().zip([extent[0],extent[1],1,1]){*current=(*current).max(required);}
        self.array_layers[usize::from(texture)]=self.array_layers[usize::from(texture)].max(extent[2]);
        Ok(output)
    }

    pub fn fetch_depth_ms2d_dynamic(&mut self,texture:DepthTexture2dMs,coordinate:[Expr<Float>;2],extent:[u32;2],sample:u8)->Result<Expr<Float>,GpuError>{
        if texture.graph!=self.id||sample>=texture.samples||self.bindings[usize::from(texture.binding)]!=Some(BindingKind::DepthTexture2dMs(texture.samples)){return Err(GpuError::InvalidDescriptor("foreign depth MS texture or out-of-range sample"));}
        self.fetch_ms2d_dynamic(texture.binding,coordinate,extent,ArrayLayer::Fixed(u32::from(sample)))
    }
    /// Dynamic index, clamped/floored within declared sample count; nonfinite
    /// selects zero. The bound comes from the typed native resource, not an
    /// independently supplied array length.
    pub fn fetch_color_ms2d_indexed(&mut self,texture:ColorTexture2dMs,coordinate:[Expr<Float>;2],extent:[u32;2],sample:Expr<Float>)->Result<Expr<Float4>,GpuError>{
        if texture.graph!=self.id||self.bindings[usize::from(texture.binding)]!=Some(BindingKind::ColorTexture2dMs(texture.samples)){return Err(GpuError::InvalidDescriptor("foreign color MS texture"));}
        let sample=ArrayLayer::Bounded{index:self.get(sample)?,count:u32::from(texture.samples)};
        self.fetch_ms2d_dynamic(texture.binding,coordinate,extent,sample)
    }
    pub fn fetch_depth_ms2d_indexed(&mut self,texture:DepthTexture2dMs,coordinate:[Expr<Float>;2],extent:[u32;2],sample:Expr<Float>)->Result<Expr<Float>,GpuError>{
        if texture.graph!=self.id||self.bindings[usize::from(texture.binding)]!=Some(BindingKind::DepthTexture2dMs(texture.samples)){return Err(GpuError::InvalidDescriptor("foreign depth MS texture"));}
        let sample=ArrayLayer::Bounded{index:self.get(sample)?,count:u32::from(texture.samples)};
        self.fetch_ms2d_dynamic(texture.binding,coordinate,extent,sample)
    }
    fn fetch_ms2d_dynamic<T:Value>(&mut self,texture:u8,coordinate:[Expr<Float>;2],extent:[u32;2],sample:ArrayLayer)->Result<Expr<T>,GpuError>{
        if extent.into_iter().any(|count|!(1..=32768).contains(&count)){return Err(GpuError::InvalidDescriptor("multisample fetch extent outside graph bound"));}
        let x=ArrayLayer::Bounded{index:self.get(coordinate[0])?,count:extent[0]};
        let y=ArrayLayer::Bounded{index:self.get(coordinate[1])?,count:extent[1]};
        let output=self.push(Op::Fetch2d{texture,x,y,mip:0,sample:Some(sample)})?;
        let entry=&mut self.fetch_requirements[usize::from(texture)];
        for (current,required) in entry.iter_mut().zip([extent[0],extent[1],1,1]){*current=(*current).max(required);}
        Ok(output)
    }

    fn fetch_2d_dynamic<T: Value>(&mut self, texture: u8, x: Expr<Float>, y: Expr<Float>, width: u32, height: u32, mip: u32) -> Result<Expr<T>, GpuError> {
        if mip >= 32 || !(1..=32768).contains(&width) || !(1..=32768).contains(&height) {
            return Err(GpuError::InvalidDescriptor("dynamic texel fetch mip or extent is out of bounds"));
        }
        let minimum = |count: u32| -> Result<u32, GpuError> {
            if count == 1 { return Ok(1); }
            u32::try_from(u64::from(count) << mip).map_err(|_| GpuError::SizeOverflow)
        };
        let required = [minimum(width)?, minimum(height)?, 1, mip + 1];
        let output = self.push(Op::Fetch2d { texture,
            x: ArrayLayer::Bounded { index: self.get(x)?, count: width },
            y: ArrayLayer::Bounded { index: self.get(y)?, count: height }, mip,sample:None })?;
        let entry = &mut self.fetch_requirements[usize::from(texture)];
        for (current, required) in entry.iter_mut().zip(required) { *current = (*current).max(required); }
        Ok(output)
    }

    pub fn texture2d_array(&mut self, binding: u8) -> Result<Texture2dArray, GpuError> {
        self.bind(binding, BindingKind::ColorTexture2dArray)?;
        Ok(Texture2dArray { graph: self.id, binding })
    }

    /// A fixed layer index is checked against the bound view before submission.
    pub fn sample_array_lod(&mut self, texture: Texture2dArray, sampler: Sampler, uv: Expr<Float2>, layer: u32, lod: Expr<Float>) -> Result<Expr<Float4>, GpuError> {
        self.sample_array_inner(texture, sampler, uv, layer, Some(lod))
    }

    /// Implicit LOD sampling is fragment-only.
    pub fn sample_array(&mut self, texture: Texture2dArray, sampler: Sampler, uv: Expr<Float2>, layer: u32) -> Result<Expr<Float4>, GpuError> {
        self.sample_array_inner(texture, sampler, uv, layer, None)
    }

    fn sample_array_inner(&mut self, texture: Texture2dArray, sampler: Sampler, uv: Expr<Float2>, layer: u32, lod: Option<Expr<Float>>) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || sampler.graph != self.id || layer >= 32768
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture2dArray)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible array texture/sampler/layer"));
        }
        let output = self.push(Op::ArraySample { texture: texture.binding, sampler: sampler.binding, uv: self.get(uv)?,
            layer: ArrayLayer::Fixed(layer), lod: lod.map(|value| self.get(value)).transpose()?, grad:None })?;
        self.array_layers[usize::from(texture.binding)] = self.array_layers[usize::from(texture.binding)].max(layer + 1);
        Ok(output)
    }

    pub fn texture_cube_array(&mut self, binding: u8) -> Result<TextureCubeArray, GpuError> {
        self.bind(binding, BindingKind::ColorTextureCubeArray)?;
        Ok(TextureCubeArray { graph: self.id, binding })
    }

    /// Sample a cube direction from a fixed cube index (six image layers).
    pub fn sample_cube_array_lod(&mut self, texture: TextureCubeArray, sampler: Sampler, direction: Expr<Float3>, cube: u32, lod: Expr<Float>) -> Result<Expr<Float4>, GpuError> {
        self.sample_cube_array_inner(texture, sampler, direction, cube, Some(lod))
    }

    /// Implicit LOD sampling is fragment-only.
    pub fn sample_cube_array(&mut self, texture: TextureCubeArray, sampler: Sampler, direction: Expr<Float3>, cube: u32) -> Result<Expr<Float4>, GpuError> {
        self.sample_cube_array_inner(texture, sampler, direction, cube, None)
    }

    fn sample_cube_array_inner(&mut self, texture: TextureCubeArray, sampler: Sampler, direction: Expr<Float3>, cube: u32, lod: Option<Expr<Float>>) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || sampler.graph != self.id || cube >= 5461
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTextureCubeArray)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible cube-array texture/sampler/index"));
        }
        let output = self.push(Op::ArraySample { texture: texture.binding, sampler: sampler.binding, uv: self.get(direction)?,
            layer: ArrayLayer::Fixed(cube), lod: lod.map(|value| self.get(value)).transpose()?, grad:None })?;
        self.array_layers[usize::from(texture.binding)] = self.array_layers[usize::from(texture.binding)].max((cube + 1) * 6);
        Ok(output)
    }

    /// Dynamic layer selection is bounded by a declared view-relative count.
    /// Non-finite indices select zero; finite indices are clamped and floored.
    pub fn sample_array_dynamic_lod(&mut self, texture: Texture2dArray, sampler: Sampler, uv: Expr<Float2>, index: Expr<Float>, count: u32, lod: Expr<Float>) -> Result<Expr<Float4>, GpuError> {
        self.sample_array_dynamic_inner(texture, sampler, uv, index, count, Some(lod))
    }

    /// Implicit LOD sampling is fragment-only.
    pub fn sample_array_dynamic(&mut self, texture: Texture2dArray, sampler: Sampler, uv: Expr<Float2>, index: Expr<Float>, count: u32) -> Result<Expr<Float4>, GpuError> {
        self.sample_array_dynamic_inner(texture, sampler, uv, index, count, None)
    }

    fn sample_array_dynamic_inner(&mut self, texture: Texture2dArray, sampler: Sampler, uv: Expr<Float2>, index: Expr<Float>, count: u32, lod: Option<Expr<Float>>) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || sampler.graph != self.id || !(1..=32768).contains(&count)
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture2dArray)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible dynamic array texture/sampler/count"));
        }
        let output = self.push(Op::ArraySample { texture: texture.binding, sampler: sampler.binding, uv: self.get(uv)?,
            layer: ArrayLayer::Bounded { index: self.get(index)?, count }, lod: lod.map(|value| self.get(value)).transpose()?, grad:None })?;
        self.array_layers[usize::from(texture.binding)] = self.array_layers[usize::from(texture.binding)].max(count);
        Ok(output)
    }

    /// Fragment-only explicit derivatives, excluding the checked array index.
    pub fn sample_array_grad(&mut self,texture:Texture2dArray,sampler:Sampler,uv:Expr<Float2>,layer:u32,dx:Expr<Float2>,dy:Expr<Float2>) -> Result<Expr<Float4>,GpuError> {
        if layer>=32768 { return Err(GpuError::InvalidDescriptor("array layer exceeds bound")); }
        self.array_gradient(texture.graph,texture.binding,BindingKind::ColorTexture2dArray,sampler,uv,ArrayLayer::Fixed(layer),layer+1,dx,dy)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn sample_array_dynamic_grad(&mut self,texture:Texture2dArray,sampler:Sampler,uv:Expr<Float2>,index:Expr<Float>,count:u32,dx:Expr<Float2>,dy:Expr<Float2>) -> Result<Expr<Float4>,GpuError> {
        if !(1..=32768).contains(&count) { return Err(GpuError::InvalidDescriptor("array gradient layer bound")); }
        let index=self.get(index)?;
        self.array_gradient(texture.graph,texture.binding,BindingKind::ColorTexture2dArray,sampler,uv,ArrayLayer::Bounded {index,count},count,dx,dy)
    }
    pub fn sample_cube_array_grad(&mut self,texture:TextureCubeArray,sampler:Sampler,direction:Expr<Float3>,cube:u32,dx:Expr<Float3>,dy:Expr<Float3>) -> Result<Expr<Float4>,GpuError> {
        if cube>=5461 { return Err(GpuError::InvalidDescriptor("cube index exceeds bound")); }
        self.array_gradient(texture.graph,texture.binding,BindingKind::ColorTextureCubeArray,sampler,direction,ArrayLayer::Fixed(cube),(cube+1)*6,dx,dy)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn sample_cube_array_dynamic_grad(&mut self,texture:TextureCubeArray,sampler:Sampler,direction:Expr<Float3>,index:Expr<Float>,count:u32,dx:Expr<Float3>,dy:Expr<Float3>) -> Result<Expr<Float4>,GpuError> {
        if !(1..=5461).contains(&count) { return Err(GpuError::InvalidDescriptor("cube gradient layer bound")); }
        let index=self.get(index)?;
        self.array_gradient(texture.graph,texture.binding,BindingKind::ColorTextureCubeArray,sampler,direction,ArrayLayer::Bounded {index,count},count*6,dx,dy)
    }
    #[allow(clippy::too_many_arguments)]
    fn array_gradient<T:Vector>(&mut self,graph:u64,texture:u8,kind:BindingKind,sampler:Sampler,coordinate:Expr<T>,layer:ArrayLayer,required_layers:u32,dx:Expr<T>,dy:Expr<T>) -> Result<Expr<Float4>,GpuError> {
        if graph!=self.id || sampler.graph!=self.id || self.bindings[usize::from(texture)]!=Some(kind) || self.bindings[usize::from(sampler.binding)]!=Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign array gradient texture or sampler"));
        }
        let output=self.push(Op::ArraySample { texture,sampler:sampler.binding,uv:self.get(coordinate)?,layer,lod:None,grad:Some((self.get(dx)?,self.get(dy)?)) })?;
        self.array_layers[usize::from(texture)]=self.array_layers[usize::from(texture)].max(required_layers);
        Ok(output)
    }

    /// As above, but the view count is expressed in cubes, each spanning six layers.
    pub fn sample_cube_array_dynamic_lod(&mut self, texture: TextureCubeArray, sampler: Sampler, direction: Expr<Float3>, index: Expr<Float>, count: u32, lod: Expr<Float>) -> Result<Expr<Float4>, GpuError> {
        self.sample_cube_array_dynamic_inner(texture, sampler, direction, index, count, Some(lod))
    }

    /// Implicit LOD sampling is fragment-only.
    pub fn sample_cube_array_dynamic(&mut self, texture: TextureCubeArray, sampler: Sampler, direction: Expr<Float3>, index: Expr<Float>, count: u32) -> Result<Expr<Float4>, GpuError> {
        self.sample_cube_array_dynamic_inner(texture, sampler, direction, index, count, None)
    }

    fn sample_cube_array_dynamic_inner(&mut self, texture: TextureCubeArray, sampler: Sampler, direction: Expr<Float3>, index: Expr<Float>, count: u32, lod: Option<Expr<Float>>) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || sampler.graph != self.id || !(1..=5461).contains(&count)
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTextureCubeArray)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible dynamic cube-array texture/sampler/count"));
        }
        let output = self.push(Op::ArraySample { texture: texture.binding, sampler: sampler.binding, uv: self.get(direction)?,
            layer: ArrayLayer::Bounded { index: self.get(index)?, count }, lod: lod.map(|value| self.get(value)).transpose()?, grad:None })?;
        self.array_layers[usize::from(texture.binding)] = self.array_layers[usize::from(texture.binding)].max(count * 6);
        Ok(output)
    }

    /// Fixed unfiltered texel read from a specific layer of a 2D-array view.
    pub fn fetch_texel2d_array(&mut self, texture: Texture2dArray, x: u32, y: u32, layer: u32, mip: u32) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || mip >= 32 || layer >= 32768
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture2dArray) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible array texel fetch"));
        }
        self.fetch_shaped(texture.binding, [x, y, layer].map(ArrayLayer::Fixed), mip, [x, y, 0], layer + 1)
    }

    /// Fixed unfiltered texel read from a 3D volume view.
    pub fn fetch_texel3d(&mut self, texture: SpatialTexture, x: u32, y: u32, z: u32, mip: u32) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || mip >= 32 || texture.kind != BindingKind::ColorTexture3d
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture3d) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible volume texel fetch"));
        }
        self.fetch_shaped(texture.binding, [x, y, z].map(ArrayLayer::Fixed), mip, [x, y, z], 0)
    }

    /// Bounded dynamic 3D texel reads in a declared view-relative box.
    pub fn fetch_texel3d_dynamic(&mut self, texture: SpatialTexture, coordinate: [Expr<Float>; 3], extent: [u32; 3], mip: u32) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || texture.kind != BindingKind::ColorTexture3d || mip >= 32
            || extent.iter().any(|count| !(1..=32768).contains(count))
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture3d) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible dynamic volume texel fetch"));
        }
        let coordinate = [
            ArrayLayer::Bounded { index: self.get(coordinate[0])?, count: extent[0] },
            ArrayLayer::Bounded { index: self.get(coordinate[1])?, count: extent[1] },
            ArrayLayer::Bounded { index: self.get(coordinate[2])?, count: extent[2] },
        ];
        self.fetch_shaped(texture.binding, coordinate, mip, extent.map(|count| count - 1), 0)
    }

    /// Bounded dynamic rectangle and layer index inside one 2D-array view mip.
    pub fn fetch_texel2d_array_dynamic(&mut self, texture: Texture2dArray, coordinate: [Expr<Float>; 2], extent: [u32; 2], layer: Expr<Float>, layers: u32, mip: u32) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || mip >= 32 || !(1..=32768).contains(&layers)
            || extent.iter().any(|count| !(1..=32768).contains(count))
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture2dArray) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible dynamic array texel fetch"));
        }
        let coordinate = [
            ArrayLayer::Bounded { index: self.get(coordinate[0])?, count: extent[0] },
            ArrayLayer::Bounded { index: self.get(coordinate[1])?, count: extent[1] },
            ArrayLayer::Bounded { index: self.get(layer)?, count: layers },
        ];
        self.fetch_shaped(texture.binding, coordinate, mip, [extent[0] - 1, extent[1] - 1, 0], layers)
    }

    pub fn fetch_depth_array(&mut self,texture:DepthTexture2dArray,x:u32,y:u32,layer:u32,mip:u32)->Result<Expr<Float>,GpuError>{
        if texture.graph!=self.id||mip>=32||layer>=32768||self.bindings[usize::from(texture.binding)]!=Some(BindingKind::DepthTexture2dArray){return Err(GpuError::InvalidDescriptor("invalid depth-array texel fetch"));}
        self.fetch_shaped(texture.binding,[ArrayLayer::Fixed(x),ArrayLayer::Fixed(y),ArrayLayer::Fixed(layer)],mip,[x,y,0],layer+1)
    }
    pub fn fetch_depth_array_dynamic(&mut self,texture:DepthTexture2dArray,coordinate:[Expr<Float>;2],extent:[u32;2],layer:Expr<Float>,layers:u32,mip:u32)->Result<Expr<Float>,GpuError>{
        if texture.graph!=self.id||mip>=32||!(1..=32768).contains(&layers)||extent.iter().any(|count|!(1..=32768).contains(count))||self.bindings[usize::from(texture.binding)]!=Some(BindingKind::DepthTexture2dArray){return Err(GpuError::InvalidDescriptor("invalid bounded depth-array texel fetch"));}
        let coordinate=[ArrayLayer::Bounded{index:self.get(coordinate[0])?,count:extent[0]},ArrayLayer::Bounded{index:self.get(coordinate[1])?,count:extent[1]},ArrayLayer::Bounded{index:self.get(layer)?,count:layers}];
        self.fetch_shaped(texture.binding,coordinate,mip,[extent[0]-1,extent[1]-1,0],layers)
    }
    fn fetch_shaped<T:Value>(&mut self, texture: u8, coordinate: [ArrayLayer; 3], mip: u32, extent: [u32; 3], layers: u32) -> Result<Expr<T>, GpuError> {
        let minimum = |index: u32| -> Result<u32, GpuError> {
            if index == 0 { Ok(1) } else { u32::try_from((u64::from(index) + 1) << mip).map_err(|_| GpuError::SizeOverflow) }
        };
        let required = [minimum(extent[0])?, minimum(extent[1])?, minimum(extent[2])?, mip + 1];
        let output = self.push(Op::Fetch3 { texture, coordinate, mip, sample:None })?;
        let entry = &mut self.fetch_requirements[usize::from(texture)];
        for (current, required) in entry.iter_mut().zip(required) { *current = (*current).max(required); }
        self.array_layers[usize::from(texture)] = self.array_layers[usize::from(texture)].max(layers);
        Ok(output)
    }

    pub fn texture3d(&mut self, binding: u8) -> Result<SpatialTexture, GpuError> {
        self.bind(binding, BindingKind::ColorTexture3d)?;
        Ok(SpatialTexture { graph: self.id, binding, kind: BindingKind::ColorTexture3d })
    }

    pub fn texture_cube(&mut self, binding: u8) -> Result<SpatialTexture, GpuError> {
        self.bind(binding, BindingKind::ColorTextureCube)?;
        Ok(SpatialTexture { graph: self.id, binding, kind: BindingKind::ColorTextureCube })
    }

    /// Sample a volume coordinate or cube direction, with explicit mip LOD.
    pub fn sample_spatial_lod(&mut self, texture: SpatialTexture, sampler: Sampler, coordinate: Expr<Float3>, lod: Expr<Float>) -> Result<Expr<Float4>, GpuError> {
        self.sample_spatial_inner(texture, sampler, coordinate, Some(lod))
    }

    /// Implicit LOD sampling is fragment-only.
    pub fn sample_spatial(&mut self, texture: SpatialTexture, sampler: Sampler, coordinate: Expr<Float3>) -> Result<Expr<Float4>, GpuError> {
        self.sample_spatial_inner(texture, sampler, coordinate, None)
    }

    /// Fragment-only explicit volume/cube texture gradients.
    /// Direction derivatives use the three-dimensional coordinate before the
    /// native sampler's cube projection, rather than face-local 2D derivatives.
    pub fn sample_spatial_grad(&mut self,texture:SpatialTexture,sampler:Sampler,coordinate:Expr<Float3>,dx:Expr<Float3>,dy:Expr<Float3>) -> Result<Expr<Float4>,GpuError> {
        if texture.graph!=self.id || sampler.graph!=self.id || !matches!(texture.kind,BindingKind::ColorTexture3d|BindingKind::ColorTextureCube) || self.bindings[usize::from(texture.binding)]!=Some(texture.kind) || self.bindings[usize::from(sampler.binding)]!=Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign/incompatible spatial gradient texture or sampler"));
        }
        self.push(Op::SampleGrad { texture:texture.binding,sampler:sampler.binding,uv:self.get(coordinate)?,dx:self.get(dx)?,dy:self.get(dy)? })
    }

    fn sample_spatial_inner(&mut self, texture: SpatialTexture, sampler: Sampler, coordinate: Expr<Float3>, lod: Option<Expr<Float>>) -> Result<Expr<Float4>, GpuError> {
        if texture.graph != self.id || sampler.graph != self.id
            || self.bindings[usize::from(texture.binding)] != Some(texture.kind)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible spatial texture/sampler"));
        }
        self.push(Op::Sample { texture: texture.binding, sampler: sampler.binding, uv: self.get(coordinate)?, lod: lod.map(|value| self.get(value)).transpose()? })
    }

    /// View-relative base-level dimensions, returned as graph float values.
    /// No arbitrary mip or texel address is accessed.
    fn texture_extent<T: Value>(&mut self, graph: u64, binding: u8, kind: BindingKind) -> Result<Expr<T>, GpuError> {
        self.texture_extent_at(graph, binding, kind, 0)
    }
    fn texture_extent_at<T: Value>(&mut self, graph: u64, binding: u8, kind: BindingKind, mip: u32) -> Result<Expr<T>, GpuError> {
        if graph != self.id || self.bindings[usize::from(binding)] != Some(kind) || mip >= 32 {
            return Err(GpuError::InvalidDescriptor("foreign, incompatible or nonportable texture extent query"));
        }
        let result = self.push(Op::TextureExtent { texture: binding, levels: false, mip })?;
        self.query_mips[usize::from(binding)] = self.query_mips[usize::from(binding)].max(mip + 1);
        Ok(result)
    }

    pub fn texture_extent1d(&mut self, texture: Texture1d) -> Result<Expr<Float>, GpuError> {
        self.texture_extent(texture.graph, texture.binding, BindingKind::ColorTexture1d)
    }
    pub fn texture_extent1d_array(&mut self, texture: Texture1dArray) -> Result<Expr<Float2>, GpuError> {
        self.texture_extent(texture.graph, texture.binding, BindingKind::ColorTexture1dArray)
    }
    pub fn texture_extent2d(&mut self, texture: Texture2d) -> Result<Expr<Float2>, GpuError> {
        self.texture_extent(texture.graph, texture.binding, BindingKind::ColorTexture2d)
    }
    /// View-relative multisample width/height; multisample textures have no
    /// selectable mip level. Uses native non-LOD image size query.
    pub fn texture_extent_color_ms2d(&mut self,texture:ColorTexture2dMs)->Result<Expr<Float2>,GpuError>{
        self.texture_extent(texture.graph,texture.binding,BindingKind::ColorTexture2dMs(texture.samples))
    }
    pub fn texture_extent_depth_ms2d(&mut self,texture:DepthTexture2dMs)->Result<Expr<Float2>,GpuError>{
        self.texture_extent(texture.graph,texture.binding,BindingKind::DepthTexture2dMs(texture.samples))
    }
    pub fn texture_extent_color_ms2d_array(&mut self,texture:ColorTexture2dMsArray)->Result<Expr<Float3>,GpuError>{
        self.texture_extent(texture.graph,texture.binding,BindingKind::ColorTexture2dMsArray(texture.samples))
    }
    pub fn texture_extent_depth_ms2d_array(&mut self,texture:DepthTexture2dMsArray)->Result<Expr<Float3>,GpuError>{
        self.texture_extent(texture.graph,texture.binding,BindingKind::DepthTexture2dMsArray(texture.samples))
    }
    pub fn texture_extent2d_array(&mut self, texture: Texture2dArray) -> Result<Expr<Float3>, GpuError> {
        self.texture_extent(texture.graph, texture.binding, BindingKind::ColorTexture2dArray)
    }
    pub fn texture_extent3d(&mut self, texture: SpatialTexture) -> Result<Expr<Float3>, GpuError> {
        self.texture_extent(texture.graph, texture.binding, BindingKind::ColorTexture3d)
    }
    pub fn texture_extent_cube(&mut self, texture: SpatialTexture) -> Result<Expr<Float2>, GpuError> {
        self.texture_extent(texture.graph, texture.binding, BindingKind::ColorTextureCube)
    }
    /// Cube-array third component is cube count, not individual face count.
    pub fn texture_extent_cube_array(&mut self, texture: TextureCubeArray) -> Result<Expr<Float3>, GpuError> {
        self.texture_extent(texture.graph, texture.binding, BindingKind::ColorTextureCubeArray)
    }
    /// View-relative depth array width/height/layer count.
    pub fn texture_extent_depth_cube(&mut self,texture:DepthTextureCube,mip:u32)->Result<Expr<Float2>,GpuError>{self.texture_extent_at(texture.graph,texture.binding,BindingKind::DepthTextureCube,mip)}
    /// Third component is number of cubes, not number of individual faces.
    pub fn texture_extent_depth_cube_array(&mut self,texture:DepthTextureCubeArray,mip:u32)->Result<Expr<Float3>,GpuError>{self.texture_extent_at(texture.graph,texture.binding,BindingKind::DepthTextureCubeArray,mip)}
    pub fn texture_levels_depth_cube(&mut self,texture:DepthTextureCube)->Result<Expr<Float>,GpuError>{self.texture_levels(texture.graph,texture.binding,BindingKind::DepthTextureCube)}
    pub fn texture_levels_depth_cube_array(&mut self,texture:DepthTextureCubeArray)->Result<Expr<Float>,GpuError>{self.texture_levels(texture.graph,texture.binding,BindingKind::DepthTextureCubeArray)}
    pub fn texture_extent_depth_array(&mut self,texture:DepthTexture2dArray,mip:u32)->Result<Expr<Float3>,GpuError>{self.texture_extent_at(texture.graph,texture.binding,BindingKind::DepthTexture2dArray,mip)}
    pub fn texture_levels_depth_array(&mut self,texture:DepthTexture2dArray)->Result<Expr<Float>,GpuError>{self.texture_levels(texture.graph,texture.binding,BindingKind::DepthTexture2dArray)}
    pub fn texture_extent_depth2d(&mut self, texture: DepthTexture2d) -> Result<Expr<Float2>, GpuError> {
        self.texture_extent(texture.graph, texture.binding, BindingKind::DepthTexture2d)
    }

    /// Dimensions of one validated view-relative mip; no texel content is accessed.
    pub fn texture_extent2d_at(&mut self, texture: Texture2d, mip: u32) -> Result<Expr<Float2>, GpuError> {
        self.texture_extent_at(texture.graph, texture.binding, BindingKind::ColorTexture2d, mip)
    }
    pub fn texture_extent2d_array_at(&mut self, texture: Texture2dArray, mip: u32) -> Result<Expr<Float3>, GpuError> {
        self.texture_extent_at(texture.graph, texture.binding, BindingKind::ColorTexture2dArray, mip)
    }
    pub fn texture_extent3d_at(&mut self, texture: SpatialTexture, mip: u32) -> Result<Expr<Float3>, GpuError> {
        self.texture_extent_at(texture.graph, texture.binding, BindingKind::ColorTexture3d, mip)
    }
    pub fn texture_extent_cube_at(&mut self, texture: SpatialTexture, mip: u32) -> Result<Expr<Float2>, GpuError> {
        self.texture_extent_at(texture.graph, texture.binding, BindingKind::ColorTextureCube, mip)
    }
    pub fn texture_extent_cube_array_at(&mut self, texture: TextureCubeArray, mip: u32) -> Result<Expr<Float3>, GpuError> {
        self.texture_extent_at(texture.graph, texture.binding, BindingKind::ColorTextureCubeArray, mip)
    }
    pub fn texture_extent_depth2d_at(&mut self, texture: DepthTexture2d, mip: u32) -> Result<Expr<Float2>, GpuError> {
        self.texture_extent_at(texture.graph, texture.binding, BindingKind::DepthTexture2d, mip)
    }

    fn texture_levels(&mut self, graph: u64, binding: u8, kind: BindingKind) -> Result<Expr<Float>, GpuError> {
        if graph != self.id || self.bindings[usize::from(binding)] != Some(kind) { return Err(GpuError::InvalidDescriptor("foreign or incompatible texture levels query")); }
        self.push(Op::TextureExtent { texture: binding, levels: true, mip: 0 })
    }

    /// Actual mip count of the sampled view (not the underlying image).
    pub fn texture_levels1d(&mut self, texture: Texture1d) -> Result<Expr<Float>, GpuError> {
        self.texture_levels(texture.graph, texture.binding, BindingKind::ColorTexture1d)
    }
    pub fn texture_levels1d_array(&mut self, texture: Texture1dArray) -> Result<Expr<Float>, GpuError> {
        self.texture_levels(texture.graph, texture.binding, BindingKind::ColorTexture1dArray)
    }
    pub fn texture_levels2d(&mut self, texture: Texture2d) -> Result<Expr<Float>, GpuError> {
        self.texture_levels(texture.graph, texture.binding, BindingKind::ColorTexture2d)
    }
    pub fn texture_levels2d_array(&mut self, texture: Texture2dArray) -> Result<Expr<Float>, GpuError> {
        self.texture_levels(texture.graph, texture.binding, BindingKind::ColorTexture2dArray)
    }
    pub fn texture_levels_spatial(&mut self, texture: SpatialTexture) -> Result<Expr<Float>, GpuError> {
        self.texture_levels(texture.graph, texture.binding, texture.kind)
    }
    pub fn texture_levels_cube_array(&mut self, texture: TextureCubeArray) -> Result<Expr<Float>, GpuError> {
        self.texture_levels(texture.graph, texture.binding, BindingKind::ColorTextureCubeArray)
    }
    pub fn texture_levels_depth2d(&mut self, texture: DepthTexture2d) -> Result<Expr<Float>, GpuError> {
        self.texture_levels(texture.graph, texture.binding, BindingKind::DepthTexture2d)
    }

    pub fn sampler(&mut self, binding: u8) -> Result<Sampler, GpuError> {
        self.bind(binding, BindingKind::Sampler)?;
        Ok(Sampler { graph: self.id, binding })
    }

    pub fn depth_texture2d(&mut self, binding: u8) -> Result<DepthTexture2d, GpuError> {
        self.bind(binding, BindingKind::DepthTexture2d)?;
        Ok(DepthTexture2d { graph: self.id, binding })
    }

    pub fn comparison_sampler(&mut self, binding: u8) -> Result<ComparisonSampler, GpuError> {
        self.bind(binding, BindingKind::ComparisonSampler)?;
        Ok(ComparisonSampler { graph: self.id, binding })
    }

    pub fn uniform<T: Value>(&mut self, binding: u8) -> Result<Uniform<T>, GpuError> {
        self.bind(binding, BindingKind::Uniform(T::KIND))?;
        Ok(Uniform { graph: self.id, binding, marker: PhantomData })
    }

    pub fn load_uniform<T: Value>(&mut self, uniform: Uniform<T>) -> Result<Expr<T>, GpuError> {
        if uniform.graph != self.id || self.bindings[usize::from(uniform.binding)] != Some(BindingKind::Uniform(T::KIND)) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible uniform"));
        }
        self.push(Op::Uniform(uniform.binding))
    }

    /// Column-major mat3 uniform with 16-byte column stride (48 bytes).
    /// Suitable for normal transforms, including inverse-transpose matrices.
    pub fn uniform_mat3(&mut self, binding: u8) -> Result<UniformMat3, GpuError> {
        self.bind(binding, BindingKind::UniformMat3)?;
        Ok(UniformMat3 { graph: self.id, binding })
    }
    pub fn transform3(&mut self, matrix: UniformMat3, value: Expr<Float3>) -> Result<Expr<Float3>, GpuError> {
        if matrix.graph != self.id || self.bindings[usize::from(matrix.binding)] != Some(BindingKind::UniformMat3) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible mat3 uniform"));
        }
        self.push(Op::MatrixTransform { matrix: matrix.binding, value: self.get(value)? })
    }

    /// Column-major mat4 uniform (64 bytes), suitable for transforming clip-space positions.
    pub fn uniform_mat4(&mut self, binding: u8) -> Result<UniformMat4, GpuError> {
        self.bind(binding, BindingKind::UniformMat4)?;
        Ok(UniformMat4 { graph: self.id, binding })
    }

    pub fn transform(&mut self, matrix: UniformMat4, value: Expr<Float4>) -> Result<Expr<Float4>, GpuError> {
        if matrix.graph != self.id || self.bindings[usize::from(matrix.binding)] != Some(BindingKind::UniformMat4) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible matrix uniform"));
        }
        self.push(Op::MatrixTransform { matrix: matrix.binding, value: self.get(value)? })
    }

    /// Bounded column-major uniform matrix palette (one to 256 padded mat4s, at most 16 KiB).
    pub fn uniform_mat4_array(&mut self, binding: u8, count: u16) -> Result<UniformMat4Array, GpuError> {
        if !(1..=256).contains(&count) { return Err(GpuError::InvalidDescriptor("matrix palette count must be 1..256")); }
        self.bind(binding, BindingKind::UniformMat4Array(count))?;
        Ok(UniformMat4Array { graph: self.id, binding, count })
    }

    pub fn transform_palette_at(&mut self, matrix: UniformMat4Array, index: u32, value: Expr<Float4>) -> Result<Expr<Float4>, GpuError> {
        if matrix.graph != self.id || index >= u32::from(matrix.count) || self.bindings[usize::from(matrix.binding)] != Some(BindingKind::UniformMat4Array(matrix.count)) {
            return Err(GpuError::InvalidDescriptor("foreign or out-of-range matrix palette index"));
        }
        self.push(Op::PaletteTransform { matrix: matrix.binding, index: ArrayLayer::Fixed(index), value: self.get(value)? })
    }

    /// Dynamic palette index is clamped/floored to this palette's declared capacity.
    pub fn transform_palette_dynamic(&mut self, matrix: UniformMat4Array, index: Expr<Float>, value: Expr<Float4>) -> Result<Expr<Float4>, GpuError> {
        if matrix.graph != self.id || self.bindings[usize::from(matrix.binding)] != Some(BindingKind::UniformMat4Array(matrix.count)) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible matrix palette"));
        }
        self.push(Op::PaletteTransform { matrix: matrix.binding, index: ArrayLayer::Bounded { index: self.get(index)?, count: u32::from(matrix.count) }, value: self.get(value)? })
    }

    /// Bounded padded mat3 palette, e.g. normal transforms.
    pub fn uniform_mat3_array(&mut self, binding: u8, count: u16) -> Result<UniformMat3Array, GpuError> {
        if !(1..=256).contains(&count) { return Err(GpuError::InvalidDescriptor("matrix palette count must be 1..256")); }
        self.bind(binding, BindingKind::UniformMat3Array(count))?;
        Ok(UniformMat3Array { graph: self.id, binding, count })
    }

    pub fn transform3_palette_at(&mut self, matrix: UniformMat3Array, index: u32, value: Expr<Float3>) -> Result<Expr<Float3>, GpuError> {
        if matrix.graph != self.id || index >= u32::from(matrix.count) || self.bindings[usize::from(matrix.binding)] != Some(BindingKind::UniformMat3Array(matrix.count)) {
            return Err(GpuError::InvalidDescriptor("foreign or out-of-range matrix palette index"));
        }
        self.push(Op::PaletteTransform { matrix: matrix.binding, index: ArrayLayer::Fixed(index), value: self.get(value)? })
    }

    pub fn transform3_palette_dynamic(&mut self, matrix: UniformMat3Array, index: Expr<Float>, value: Expr<Float3>) -> Result<Expr<Float3>, GpuError> {
        if matrix.graph != self.id || self.bindings[usize::from(matrix.binding)] != Some(BindingKind::UniformMat3Array(matrix.count)) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible matrix palette"));
        }
        self.push(Op::PaletteTransform { matrix: matrix.binding, index: ArrayLayer::Bounded { index: self.get(index)?, count: u32::from(matrix.count) }, value: self.get(value)? })
    }

    /// A bounded vec4 parameter palette (one to 1024 slots, at most 16 KiB).
    pub fn uniform_vec4_array(&mut self, binding: u8, count: u16) -> Result<UniformVec4Array, GpuError> {
        if !(1..=1024).contains(&count) { return Err(GpuError::InvalidDescriptor("vec4 palette count must be 1..1024")); }
        self.bind(binding, BindingKind::UniformVec4Array(count))?;
        Ok(UniformVec4Array { graph: self.id, binding, count })
    }

    pub fn load_vec4_at(&mut self, palette: UniformVec4Array, index: u32) -> Result<Expr<Float4>, GpuError> {
        if palette.graph != self.id || index >= u32::from(palette.count) || self.bindings[usize::from(palette.binding)] != Some(BindingKind::UniformVec4Array(palette.count)) {
            return Err(GpuError::InvalidDescriptor("foreign or out-of-range vec4 palette index"));
        }
        self.push(Op::PaletteLoad { binding: palette.binding, index: ArrayLayer::Fixed(index) })
    }

    pub fn load_vec4_dynamic(&mut self, palette: UniformVec4Array, index: Expr<Float>) -> Result<Expr<Float4>, GpuError> {
        if palette.graph != self.id || self.bindings[usize::from(palette.binding)] != Some(BindingKind::UniformVec4Array(palette.count)) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible vec4 palette"));
        }
        self.push(Op::PaletteLoad { binding: palette.binding, index: ArrayLayer::Bounded { index: self.get(index)?, count: u32::from(palette.count) } })
    }

    /// 2x2 uniform matrix, represented by two 16-byte column slots.
    pub fn uniform_mat2(&mut self,binding:u8)->Result<UniformMat2,GpuError>{Ok(UniformMat2{palette:self.uniform_vec4_array(binding,2)?})}
    pub fn uniform_mat2_array(&mut self,binding:u8,count:u16)->Result<UniformMat2Array,GpuError>{
        if !(1..=512).contains(&count){return Err(GpuError::InvalidDescriptor("mat2 palette count requires 1..512"));}
        Ok(UniformMat2Array{palette:self.uniform_vec4_array(binding,count*2)?,count})
    }
    fn transform_padded_mat2(&mut self,column0:Expr<Float4>,column1:Expr<Float4>,value:Expr<Float2>)->Result<Expr<Float2>,GpuError>{
        let c0:Expr<Float2>=self.swizzle(column0,&[0,1])?;let c1:Expr<Float2>=self.swizzle(column1,&[0,1])?;
        let x=self.extract(value,0)?;let y=self.extract(value,1)?;
        let a=self.scale(c0,x)?;let b=self.scale(c1,y)?;self.add(a,b)
    }
    pub fn transform_mat2(&mut self,matrix:UniformMat2,value:Expr<Float2>)->Result<Expr<Float2>,GpuError>{
        let a=self.load_vec4_at(matrix.palette,0)?;let b=self.load_vec4_at(matrix.palette,1)?;self.transform_padded_mat2(a,b,value)
    }
    pub fn transform_mat2_array_at(&mut self,matrix:UniformMat2Array,index:u32,value:Expr<Float2>)->Result<Expr<Float2>,GpuError>{
        if index>=u32::from(matrix.count){return Err(GpuError::InvalidDescriptor("mat2 array index outside palette"));}
        let a=self.load_vec4_at(matrix.palette,index*2)?;let b=self.load_vec4_at(matrix.palette,index*2+1)?;self.transform_padded_mat2(a,b,value)
    }
    pub fn transform_mat2_array_dynamic(&mut self,matrix:UniformMat2Array,index:Expr<Float>,value:Expr<Float2>)->Result<Expr<Float2>,GpuError>{
        let zero=self.constant::<Float>(&[0.])?;let one=self.constant::<Float>(&[1.])?;let two=self.constant::<Float>(&[2.])?;
        let last=self.constant::<Float>(&[(matrix.count-1) as f32])?;
        // Ordered self equality replaces NaN before matrix-index clamping.
        let index=self.select(ScalarComparison::Equal,index,index,index,zero)?;
        let index=self.clamp(index,zero,last)?;let index=self.floor(index)?;
        let column=self.mul(index,two)?;let next=self.add(column,one)?;
        let a=self.load_vec4_dynamic(matrix.palette,column)?;let b=self.load_vec4_dynamic(matrix.palette,next)?;self.transform_padded_mat2(a,b,value)
    }

    /// Typed scalar/vec2/vec3/vec4 array, with standard 16-byte slot ABI.
    /// Reuses the real native vec4 palette binding without reinterpretation.
    pub fn uniform_padded_array<T:Value>(&mut self,binding:u8,count:u16)->Result<UniformPaddedArray<T>,GpuError>{
        Ok(UniformPaddedArray{palette:self.uniform_vec4_array(binding,count)?,marker:PhantomData})
    }
    fn unpack_padded_array<T:Value>(&mut self,value:Expr<Float4>)->Result<Expr<T>,GpuError>{
        let index=self.get(value)?;
        match T::KIND{
            ValueKind::Scalar=>self.push(Op::Extract(index,0)),
            ValueKind::Vec2=>self.push(Op::Swizzle(index,[0,1,0,0])),
            ValueKind::Vec3=>self.push(Op::Xyz(index)),
            ValueKind::Vec4=>Ok(Expr{graph:self.id,index,marker:PhantomData}),
        }
    }
    pub fn load_uniform_padded_at<T:Value>(&mut self,palette:UniformPaddedArray<T>,index:u32)->Result<Expr<T>,GpuError>{
        let value=self.load_vec4_at(palette.palette,index)?;self.unpack_padded_array(value)
    }
    pub fn load_uniform_padded_dynamic<T:Value>(&mut self,palette:UniformPaddedArray<T>,index:Expr<Float>)->Result<Expr<T>,GpuError>{
        let value=self.load_vec4_dynamic(palette.palette,index)?;self.unpack_padded_array(value)
    }

    /// Fragment-stage depth comparison sampling; the native sampler must use
    /// a comparison function and compatible depth texture.
    pub fn depth_cube(&mut self,binding:u8)->Result<DepthTextureCube,GpuError>{self.bind(binding,BindingKind::DepthTextureCube)?;Ok(DepthTextureCube{graph:self.id,binding})}
    pub fn depth_cube_array(&mut self,binding:u8)->Result<DepthTextureCubeArray,GpuError>{self.bind(binding,BindingKind::DepthTextureCubeArray)?;Ok(DepthTextureCubeArray{graph:self.id,binding})}
    pub fn sample_depth_cube_compare(&mut self,texture:DepthTextureCube,sampler:ComparisonSampler,direction:Expr<Float3>,reference:Expr<Float>,level_zero:bool)->Result<Expr<Float>,GpuError>{
        if texture.graph!=self.id||sampler.graph!=self.id{return Err(GpuError::InvalidDescriptor("foreign depth cube/sampler"));}
        self.depth_cube_sample(texture.binding,sampler.binding,direction,None,Some(reference),level_zero)
    }
    pub fn sample_depth_cube_value(&mut self,texture:DepthTextureCube,sampler:Sampler,direction:Expr<Float3>,level_zero:bool)->Result<Expr<Float>,GpuError>{
        if texture.graph!=self.id||sampler.graph!=self.id{return Err(GpuError::InvalidDescriptor("foreign depth cube/sampler"));}
        self.depth_cube_sample(texture.binding,sampler.binding,direction,None,None,level_zero)
    }
    pub fn sample_depth_cube_array_compare(&mut self,texture:DepthTextureCubeArray,sampler:ComparisonSampler,direction:Expr<Float3>,cube:u32,reference:Expr<Float>,level_zero:bool)->Result<Expr<Float>,GpuError>{
        if cube>=5461||texture.graph!=self.id||sampler.graph!=self.id{return Err(GpuError::InvalidDescriptor("invalid depth cube array index/sampler"));}
        self.depth_cube_sample(texture.binding,sampler.binding,direction,Some(ArrayLayer::Fixed(cube)),Some(reference),level_zero)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn sample_depth_cube_array_compare_dynamic(&mut self,texture:DepthTextureCubeArray,sampler:ComparisonSampler,direction:Expr<Float3>,cube:Expr<Float>,count:u32,reference:Expr<Float>,level_zero:bool)->Result<Expr<Float>,GpuError>{
        if !(1..=5461).contains(&count)||texture.graph!=self.id||sampler.graph!=self.id{return Err(GpuError::InvalidDescriptor("invalid depth cube array count/sampler"));}
        let index=self.get(cube)?;self.depth_cube_sample(texture.binding,sampler.binding,direction,Some(ArrayLayer::Bounded{index,count}),Some(reference),level_zero)
    }
    pub fn sample_depth_cube_array_value(&mut self,texture:DepthTextureCubeArray,sampler:Sampler,direction:Expr<Float3>,cube:u32,level_zero:bool)->Result<Expr<Float>,GpuError>{
        if cube>=5461||texture.graph!=self.id||sampler.graph!=self.id{return Err(GpuError::InvalidDescriptor("invalid depth cube array index/sampler"));}
        self.depth_cube_sample(texture.binding,sampler.binding,direction,Some(ArrayLayer::Fixed(cube)),None,level_zero)
    }
    pub fn sample_depth_cube_array_value_dynamic(&mut self,texture:DepthTextureCubeArray,sampler:Sampler,direction:Expr<Float3>,cube:Expr<Float>,count:u32,level_zero:bool)->Result<Expr<Float>,GpuError>{
        if !(1..=5461).contains(&count)||texture.graph!=self.id||sampler.graph!=self.id{return Err(GpuError::InvalidDescriptor("invalid depth cube array count/sampler"));}
        let index=self.get(cube)?;self.depth_cube_sample(texture.binding,sampler.binding,direction,Some(ArrayLayer::Bounded{index,count}),None,level_zero)
    }
    fn depth_cube_sample(&mut self,texture:u8,sampler:u8,direction:Expr<Float3>,layer:Option<ArrayLayer>,reference:Option<Expr<Float>>,level_zero:bool)->Result<Expr<Float>,GpuError>{
        if self.bindings[usize::from(texture)]!=Some(if layer.is_some(){BindingKind::DepthTextureCubeArray}else{BindingKind::DepthTextureCube})||self.bindings[usize::from(sampler)]!=Some(if reference.is_some(){BindingKind::ComparisonSampler}else{BindingKind::Sampler}){return Err(GpuError::InvalidDescriptor("incompatible depth cube bindings"));}
        let output=self.push(Op::DepthCubeSample{texture,sampler,direction:self.get(direction)?,layer,reference:reference.map(|value|self.get(value)).transpose()?,level_zero})?;
        if let Some(layer)=layer{let count=match layer{ArrayLayer::Fixed(index)=>index+1,ArrayLayer::Bounded{count,..}=>count};self.array_layers[usize::from(texture)]=self.array_layers[usize::from(texture)].max(count*6);}
        Ok(output)
    }

    pub fn depth_texture2d_array(&mut self,binding:u8)->Result<DepthTexture2dArray,GpuError>{self.bind(binding,BindingKind::DepthTexture2dArray)?;Ok(DepthTexture2dArray{graph:self.id,binding})}
    /// Fixed depth-array layer with native comparison sampling.
    pub fn sample_depth_array_compare(&mut self,texture:DepthTexture2dArray,sampler:ComparisonSampler,uv:Expr<Float2>,layer:u32,reference:Expr<Float>,level_zero:bool)->Result<Expr<Float>,GpuError>{
        if layer>=32768{return Err(GpuError::InvalidDescriptor("depth array layer outside bound"));}
        if sampler.graph!=self.id{return Err(GpuError::InvalidDescriptor("foreign comparison sampler"));}
        self.depth_array_sample(texture,sampler.binding,uv,ArrayLayer::Fixed(layer),Some(reference),level_zero)
    }
    /// Dynamic bounded layer clamps and floors; nonfinite coordinates choose zero.
    #[allow(clippy::too_many_arguments)]
    pub fn sample_depth_array_compare_dynamic(&mut self,texture:DepthTexture2dArray,sampler:ComparisonSampler,uv:Expr<Float2>,layer:Expr<Float>,count:u32,reference:Expr<Float>,level_zero:bool)->Result<Expr<Float>,GpuError>{
        if !(1..=32768).contains(&count)||sampler.graph!=self.id{return Err(GpuError::InvalidDescriptor("invalid depth array count or sampler"));}
        let index=self.get(layer)?;self.depth_array_sample(texture,sampler.binding,uv,ArrayLayer::Bounded{index,count},Some(reference),level_zero)
    }
    pub fn sample_depth_array_value(&mut self,texture:DepthTexture2dArray,sampler:Sampler,uv:Expr<Float2>,layer:u32,level_zero:bool)->Result<Expr<Float>,GpuError>{
        if layer>=32768||sampler.graph!=self.id{return Err(GpuError::InvalidDescriptor("invalid depth array layer or sampler"));}
        self.depth_array_sample(texture,sampler.binding,uv,ArrayLayer::Fixed(layer),None,level_zero)
    }
    pub fn sample_depth_array_value_dynamic(&mut self,texture:DepthTexture2dArray,sampler:Sampler,uv:Expr<Float2>,layer:Expr<Float>,count:u32,level_zero:bool)->Result<Expr<Float>,GpuError>{
        if !(1..=32768).contains(&count)||sampler.graph!=self.id{return Err(GpuError::InvalidDescriptor("invalid depth array count or sampler"));}
        let index=self.get(layer)?;self.depth_array_sample(texture,sampler.binding,uv,ArrayLayer::Bounded{index,count},None,level_zero)
    }
    /// Four native base-level comparison taps from one selected depth-array layer.
    /// Lane ordering is backend-native; symmetric reductions are portable.
    pub fn gather_depth_array_taps(&mut self,texture:DepthTexture2dArray,sampler:ComparisonSampler,uv:Expr<Float2>,layer:u32,reference:Expr<Float>)->Result<Expr<Float4>,GpuError>{
        if layer>=32768{return Err(GpuError::InvalidDescriptor("depth gather layer outside bound"));}
        self.depth_array_gather(texture,sampler,uv,ArrayLayer::Fixed(layer),reference)
    }
    pub fn gather_depth_array_taps_dynamic(&mut self,texture:DepthTexture2dArray,sampler:ComparisonSampler,uv:Expr<Float2>,layer:Expr<Float>,count:u32,reference:Expr<Float>)->Result<Expr<Float4>,GpuError>{
        if !(1..=32768).contains(&count){return Err(GpuError::InvalidDescriptor("depth gather layer count outside bound"));}
        let index=self.get(layer)?;self.depth_array_gather(texture,sampler,uv,ArrayLayer::Bounded{index,count},reference)
    }
    fn depth_array_gather(&mut self,texture:DepthTexture2dArray,sampler:ComparisonSampler,uv:Expr<Float2>,layer:ArrayLayer,reference:Expr<Float>)->Result<Expr<Float4>,GpuError>{
        if texture.graph!=self.id||sampler.graph!=self.id||self.bindings[usize::from(texture.binding)]!=Some(BindingKind::DepthTexture2dArray)||self.bindings[usize::from(sampler.binding)]!=Some(BindingKind::ComparisonSampler){return Err(GpuError::InvalidDescriptor("incompatible depth array gather"));}
        let required=match layer{ArrayLayer::Fixed(layer)=>layer+1,ArrayLayer::Bounded{count,..}=>count};
        let output=self.push(Op::DepthArrayGather{texture:texture.binding,sampler:sampler.binding,uv:self.get(uv)?,layer,reference:self.get(reference)?})?;
        self.array_layers[usize::from(texture.binding)]=self.array_layers[usize::from(texture.binding)].max(required);Ok(output)
    }

    fn depth_array_sample(&mut self,texture:DepthTexture2dArray,sampler:u8,uv:Expr<Float2>,layer:ArrayLayer,reference:Option<Expr<Float>>,level_zero:bool)->Result<Expr<Float>,GpuError>{
        if texture.graph!=self.id||self.bindings[usize::from(texture.binding)]!=Some(BindingKind::DepthTexture2dArray)||self.bindings[usize::from(sampler)]!=Some(if reference.is_some(){BindingKind::ComparisonSampler}else{BindingKind::Sampler}){return Err(GpuError::InvalidDescriptor("incompatible depth array texture/sampler"));}
        let required=match layer{ArrayLayer::Fixed(layer)=>layer+1,ArrayLayer::Bounded{count,..}=>count};
        let output=self.push(Op::DepthArraySample{texture:texture.binding,sampler,uv:self.get(uv)?,layer,reference:reference.map(|value|self.get(value)).transpose()?,level_zero})?;
        self.array_layers[usize::from(texture.binding)]=self.array_layers[usize::from(texture.binding)].max(required);Ok(output)
    }

    pub fn sample_depth(&mut self, texture: DepthTexture2d, sampler: ComparisonSampler, uv: Expr<Float2>, reference: Expr<Float>) -> Result<Expr<Float>, GpuError> {
        self.sample_depth_inner(texture, sampler, uv, reference, false)
    }

    /// Portable explicit level-zero comparison sample for ordinary shadow maps.
    /// Dynamic comparison LOD and gradient modes are not exposed on this subset.
    pub fn sample_depth_level_zero(&mut self, texture: DepthTexture2d, sampler: ComparisonSampler, uv: Expr<Float2>, reference: Expr<Float>) -> Result<Expr<Float>, GpuError> {
        self.sample_depth_inner(texture, sampler, uv, reference, true)
    }

    /// Sample a regular initialized depth view as a scalar, without comparison.
    /// Implicit derivatives require the fragment stage.
    pub fn sample_depth_value(&mut self, texture: DepthTexture2d, sampler: Sampler, uv: Expr<Float2>) -> Result<Expr<Float>, GpuError> {
        self.sample_depth_value_inner(texture, sampler, uv, false)
    }
    /// Explicit base-level depth sample; may also be used in a vertex graph.
    pub fn sample_depth_value_level_zero(&mut self, texture: DepthTexture2d, sampler: Sampler, uv: Expr<Float2>) -> Result<Expr<Float>, GpuError> {
        self.sample_depth_value_inner(texture, sampler, uv, true)
    }
    fn sample_depth_value_inner(&mut self, texture: DepthTexture2d, sampler: Sampler, uv: Expr<Float2>, level_zero: bool) -> Result<Expr<Float>, GpuError> {
        if texture.graph != self.id || sampler.graph != self.id
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::DepthTexture2d)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible raw depth/sampler binding"));
        }
        self.push(Op::DepthValue { texture: texture.binding, sampler: sampler.binding, uv: self.get(uv)?, level_zero })
    }

    /// Uniform average of the four base-level depth comparisons of the native 2x2 gather.
    /// Order-independent, fragment-only, with no arbitrary offsets or raw image addressing.
    /// Fragment-only average of the four gathered texels for one checked
    /// channel of an ordinary sampled 2D texture. Equal weights intentionally
    /// avoid a dependency on backend-specific gather component ordering.
    pub fn gather_color_average(&mut self,texture:Texture2d,sampler:Sampler,uv:Expr<Float2>,component:u8) -> Result<Expr<Float>,GpuError> {
        self.validate_sample2d(texture,sampler)?;
        if component>=4 {return Err(GpuError::InvalidDescriptor("gather channel must be 0..3"));}
        self.push(Op::ColorGather {texture:texture.binding,sampler:sampler.binding,uv:self.get(uv)?,component,layer:None})
    }

    /// Four native base-level selected-channel taps. The lane ordering is
    /// backend-native; portable code should use symmetric reductions.
    pub fn gather_color_taps(&mut self,texture:Texture2d,sampler:Sampler,uv:Expr<Float2>,component:u8)->Result<Expr<Float4>,GpuError>{
        self.validate_sample2d(texture,sampler)?;
        if component>=4 { return Err(GpuError::InvalidDescriptor("gather channel must be 0..3")); }
        self.push(Op::ColorGather {texture:texture.binding,sampler:sampler.binding,uv:self.get(uv)?,component,layer:None})
    }

    /// Four native selected-channel taps from a fixed or bounded dynamic 2D
    /// array layer. The native component/lane order is not portable; use
    /// symmetric reductions when consistent visual results matter.
    pub fn gather_color_array_taps(&mut self,texture:Texture2dArray,sampler:Sampler,uv:Expr<Float2>,layer:u32,component:u8)->Result<Expr<Float4>,GpuError>{
        if layer>=32768{return Err(GpuError::InvalidDescriptor("color gather layer outside bound"));}
        self.gather_color_array(texture,sampler,uv,ArrayLayer::Fixed(layer),component,layer+1)
    }
    pub fn gather_color_array_taps_dynamic(&mut self,texture:Texture2dArray,sampler:Sampler,uv:Expr<Float2>,layer:Expr<Float>,count:u32,component:u8)->Result<Expr<Float4>,GpuError>{
        if !(1..=32768).contains(&count){return Err(GpuError::InvalidDescriptor("color gather layer bound"));}
        let layer=ArrayLayer::Bounded{index:self.get(layer)?,count};
        self.gather_color_array(texture,sampler,uv,layer,component,count)
    }
    fn gather_color_array(&mut self,texture:Texture2dArray,sampler:Sampler,uv:Expr<Float2>,layer:ArrayLayer,component:u8,count:u32)->Result<Expr<Float4>,GpuError>{
        if texture.graph!=self.id||sampler.graph!=self.id||component>=4||self.bindings[usize::from(texture.binding)]!=Some(BindingKind::ColorTexture2dArray)||self.bindings[usize::from(sampler.binding)]!=Some(BindingKind::Sampler){return Err(GpuError::InvalidDescriptor("invalid color-array gather binding/channel"));}
        let result=self.push(Op::ColorGather{texture:texture.binding,sampler:sampler.binding,uv:self.get(uv)?,component,layer:Some(layer)})?;
        self.array_layers[usize::from(texture.binding)]=self.array_layers[usize::from(texture.binding)].max(count);
        Ok(result)
    }

    pub fn gather_depth_comparison_average(&mut self, texture: DepthTexture2d, sampler: ComparisonSampler, uv: Expr<Float2>, reference: Expr<Float>) -> Result<Expr<Float>, GpuError> {
        if texture.graph != self.id || sampler.graph != self.id
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::DepthTexture2d)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::ComparisonSampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible depth gather binding"));
        }
        self.push(Op::DepthGather { texture: texture.binding, sampler: sampler.binding, uv: self.get(uv)?, reference: self.get(reference)? })
    }

    /// Four comparison taps at the native base-level footprint, fragment-only.
    /// Not a portable lane order; use order-independent reductions for shared code.
    pub fn gather_depth_comparison_taps(&mut self,texture:DepthTexture2d,sampler:ComparisonSampler,uv:Expr<Float2>,reference:Expr<Float>)->Result<Expr<Float4>,GpuError>{
        if texture.graph!=self.id || sampler.graph!=self.id || self.bindings[usize::from(texture.binding)]!=Some(BindingKind::DepthTexture2d) || self.bindings[usize::from(sampler.binding)]!=Some(BindingKind::ComparisonSampler) {return Err(GpuError::InvalidDescriptor("foreign or incompatible depth gather binding"));}
        self.push(Op::DepthGather {texture:texture.binding,sampler:sampler.binding,uv:self.get(uv)?,reference:self.get(reference)?})
    }

    fn sample_depth_inner(&mut self, texture: DepthTexture2d, sampler: ComparisonSampler, uv: Expr<Float2>, reference: Expr<Float>, level_zero: bool) -> Result<Expr<Float>, GpuError> {
        if texture.graph != self.id || sampler.graph != self.id
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::DepthTexture2d)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::ComparisonSampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible depth/sampler binding"));
        }
        self.push(Op::DepthSample { texture: texture.binding, sampler: sampler.binding, uv: self.get(uv)?, reference: self.get(reference)?, level_zero })
    }

    fn sample_node(&mut self, texture: Texture2d, sampler: Sampler, uv: Expr<Float2>, lod: Option<Expr<Float>>) -> Result<Expr<Float4>, GpuError> {
        self.validate_sample2d(texture, sampler)?;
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

    /// Ordinary 2D sampling with a small compile-time texel offset relative to the
    /// selected mip. Implicit derivatives are available only in fragment graphs.
    pub fn sample_offset(&mut self, texture: Texture2d, sampler: Sampler, uv: Expr<Float2>, offset: [i8; 2]) -> Result<Expr<Float4>, GpuError> {
        self.sample_offset_inner(texture, sampler, uv, None, offset)
    }
    pub fn sample_offset_lod(&mut self, texture: Texture2d, sampler: Sampler, uv: Expr<Float2>, lod: Expr<Float>, offset: [i8; 2]) -> Result<Expr<Float4>, GpuError> {
        self.sample_offset_inner(texture, sampler, uv, Some(lod), offset)
    }
    fn sample_offset_inner(&mut self, texture: Texture2d, sampler: Sampler, uv: Expr<Float2>, lod: Option<Expr<Float>>, offset: [i8; 2]) -> Result<Expr<Float4>, GpuError> {
        self.validate_sample2d(texture, sampler)?;
        if offset.iter().any(|value| !(-4..=4).contains(value)) { return Err(GpuError::InvalidDescriptor("sample offset must be in -4..4")); }
        self.push(Op::SampleOffset2d { texture: texture.binding, sampler: sampler.binding, uv: self.get(uv)?, lod: lod.map(|value| self.get(value)).transpose()?, offset })
    }

    /// Fragment-only explicit texture-space gradients (for custom UV transforms/LOD).
    pub fn sample_grad(&mut self, texture: Texture2d, sampler: Sampler, uv: Expr<Float2>, dx: Expr<Float2>, dy: Expr<Float2>) -> Result<Expr<Float4>, GpuError> {
        self.validate_sample2d(texture, sampler)?;
        self.push(Op::SampleGrad { texture: texture.binding, sampler: sampler.binding, uv: self.get(uv)?, dx: self.get(dx)?, dy: self.get(dy)? })
    }

    /// Fragment-only offset to the implicitly selected texture LOD.
    pub fn sample_bias(&mut self, texture: Texture2d, sampler: Sampler, uv: Expr<Float2>, bias: Expr<Float>) -> Result<Expr<Float4>, GpuError> {
        self.validate_sample2d(texture, sampler)?;
        self.push(Op::SampleBias2d { texture: texture.binding, sampler: sampler.binding, uv: self.get(uv)?, bias: self.get(bias)? })
    }

    fn validate_sample2d(&self, texture: Texture2d, sampler: Sampler) -> Result<(), GpuError> {
        if texture.graph != self.id || sampler.graph != self.id
            || self.bindings[usize::from(texture.binding)] != Some(BindingKind::ColorTexture2d)
            || self.bindings[usize::from(sampler.binding)] != Some(BindingKind::Sampler) {
            return Err(GpuError::InvalidDescriptor("foreign or incompatible texture/sampler binding"));
        }
        Ok(())
    }

    fn binary<T: Value>(&mut self, op: Binary, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Binary(op, self.get(a)?, self.get(b)?))
    }

    pub fn add<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.binary(Binary::Add, a, b) }
    pub fn sub<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.binary(Binary::Sub, a, b) }
    pub fn mul<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.binary(Binary::Mul, a, b) }
    pub fn div<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.binary(Binary::Div, a, b) }

    /// Componentwise a - b*floor(a/b); divisor sign determines mathematical remainder sign.
    /// Zero/nonfinite divisors are outside this operation's portable domain.
    pub fn mod_floor<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.binary(Binary::ModFloor, a, b) }
    /// Componentwise a - b*trunc(a/b); distinct from floor modulo for negative coordinates.
    pub fn rem_trunc<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.binary(Binary::RemTrunc, a, b) }

    pub fn scale<T: Value>(&mut self, value: Expr<T>, scalar: Expr<Float>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Scale(self.get(value)?, self.get(scalar)?))
    }
    pub fn dot<T: Vector>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<Float>, GpuError> { self.push(Op::Dot(self.get(a)?, self.get(b)?)) }
    pub fn normalize<T: Vector>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.push(Op::Normalize(self.get(value)?)) }
    pub fn cross(&mut self, a: Expr<Float3>, b: Expr<Float3>) -> Result<Expr<Float3>, GpuError> { self.push(Op::Cross(self.get(a)?, self.get(b)?)) }
    pub fn reflect<T: Vector>(&mut self, incident: Expr<T>, normal: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Reflect(self.get(incident)?, self.get(normal)?))
    }
    /// Select one already evaluated scalar or vector using two scalar inputs.
    /// This is value selection, not control flow: both value expressions are evaluated.
    pub fn select<T: Value>(&mut self, comparison: ScalarComparison, a: Expr<Float>, b: Expr<Float>, when_true: Expr<T>, when_false: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Select(comparison, self.get(a)?, self.get(b)?, self.get(when_true)?, self.get(when_false)?))
    }

    /// Componentwise typed vector comparison and selection. Unlike scalar
    /// select, each output lane chooses independently; no data-dependent
    /// control flow, resource index or unbounded operation is introduced.
    pub fn select_components<T:Vector>(&mut self,comparison:ScalarComparison,a:Expr<T>,b:Expr<T>,when_true:Expr<T>,when_false:Expr<T>) -> Result<Expr<T>,GpuError> {
        self.push(Op::SelectComponents(comparison,self.get(a)?,self.get(b)?,self.get(when_true)?,self.get(when_false)?))
    }

    /// Explicit signed extended-sRGB transfer decoding for finite RGB values.
    /// Do not apply to an sRGB texture sample: the native format already
    /// decodes its RGB channels. Alpha is deliberately not a parameter.
    pub fn srgb_decode_rgb(&mut self,rgb:Expr<Float3>) -> Result<Expr<Float3>,GpuError> {
        let magnitude=self.abs(rgb)?;
        let threshold=self.constant::<Float3>(&[0.04045;3])?;
        let slope=self.constant::<Float3>(&[12.92;3])?;
        let linear=self.div(magnitude,slope)?;
        let offset=self.constant::<Float3>(&[0.055;3])?;
        let gain=self.constant::<Float3>(&[1.055;3])?;
        let exponent=self.constant::<Float3>(&[2.4;3])?;
        let shifted=self.add(magnitude,offset)?;
        let scaled=self.div(shifted,gain)?;
        let curved=self.pow(scaled,exponent)?;
        let decoded=self.select_components(ScalarComparison::LessEqual,magnitude,threshold,linear,curved)?;
        let sign=self.sign(rgb)?;
        self.mul(decoded,sign)
    }

    /// Explicit signed extended-sRGB transfer encoding of finite linear RGB.
    /// Native sRGB render targets already encode their RGB channels.
    pub fn srgb_encode_rgb(&mut self,rgb:Expr<Float3>) -> Result<Expr<Float3>,GpuError> {
        let magnitude=self.abs(rgb)?;
        let threshold=self.constant::<Float3>(&[0.0031308;3])?;
        let slope=self.constant::<Float3>(&[12.92;3])?;
        let linear=self.mul(magnitude,slope)?;
        let offset=self.constant::<Float3>(&[0.055;3])?;
        let gain=self.constant::<Float3>(&[1.055;3])?;
        let exponent=self.constant::<Float3>(&[1.0/2.4;3])?;
        let curved=self.pow(magnitude,exponent)?;
        let scaled=self.mul(curved,gain)?;
        let encoded_curve=self.sub(scaled,offset)?;
        let encoded=self.select_components(ScalarComparison::LessEqual,magnitude,threshold,linear,encoded_curve)?;
        let sign=self.sign(rgb)?;
        self.mul(encoded,sign)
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
    fn unary<T: Value>(&mut self, function: MathUnary, value: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::MathUnary(function, self.get(value)?))
    }
    fn math_binary<T: Value>(&mut self, function: MathBinary, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::MathBinary(function, self.get(a)?, self.get(b)?))
    }
    pub fn abs<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Abs, value) }
    pub fn sign<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Sign, value) }
    pub fn floor<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Floor, value) }
    pub fn ceil<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Ceil, value) }
    pub fn fract<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Fract, value) }
    pub fn sin<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Sin, value) }
    pub fn cos<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Cos, value) }
    pub fn tan<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Tan, value) }
    pub fn asin<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Asin, value) }
    pub fn acos<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Acos, value) }
    pub fn atan<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Atan, value) }
    pub fn atan2<T: Value>(&mut self, y: Expr<T>, x: Expr<T>) -> Result<Expr<T>, GpuError> { self.math_binary(MathBinary::Atan2, y, x) }
    pub fn sinh<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Sinh, value) }
    pub fn cosh<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Cosh, value) }
    pub fn tanh<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Tanh, value) }
    pub fn exp<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Exp, value) }
    pub fn log<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Log, value) }
    pub fn trunc<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Trunc, value) }
    pub fn round_even<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::RoundEven, value) }

    pub fn exp2<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Exp2, value) }
    pub fn log2<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Log2, value) }
    pub fn sqrt<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Sqrt, value) }
    pub fn inverse_sqrt<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.unary(MathUnary::Rsqrt, value) }
    pub fn min<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.math_binary(MathBinary::Min, a, b) }
    pub fn max<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.math_binary(MathBinary::Max, a, b) }
    pub fn step<T: Value>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<T>, GpuError> { self.math_binary(MathBinary::Step, a, b) }
    pub fn smoothstep<T: Value>(&mut self, edge0: Expr<T>, edge1: Expr<T>, value: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::SmoothStep(self.get(edge0)?, self.get(edge1)?, self.get(value)?))
    }
    pub fn length<T: Vector>(&mut self, value: Expr<T>) -> Result<Expr<Float>, GpuError> { self.push(Op::Length(self.get(value)?)) }
    pub fn distance<T: Vector>(&mut self, a: Expr<T>, b: Expr<T>) -> Result<Expr<Float>, GpuError> { self.push(Op::Distance(self.get(a)?, self.get(b)?)) }
    pub fn face_forward<T: Vector>(&mut self, normal: Expr<T>, incident: Expr<T>, reference: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::FaceForward(self.get(normal)?, self.get(incident)?, self.get(reference)?))
    }
    pub fn fma<T: Value>(&mut self, a: Expr<T>, b: Expr<T>, c: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Fma(self.get(a)?, self.get(b)?, self.get(c)?))
    }

    pub fn refract<T: Vector>(&mut self, incident: Expr<T>, normal: Expr<T>, eta: Expr<Float>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Refract(self.get(incident)?, self.get(normal)?, self.get(eta)?))
    }
    /// Fragment-space partial derivative in X. Vertex and compute lowering reject it.
    pub fn derivative_x<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Derivative(Derivative::X, self.get(value)?))
    }
    pub fn derivative_y<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Derivative(Derivative::Y, self.get(value)?))
    }
    pub fn fwidth<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> {
        self.push(Op::Derivative(Derivative::Width, self.get(value)?))
    }
    pub fn vec2(&mut self, x: Expr<Float>, y: Expr<Float>) -> Result<Expr<Float2>, GpuError> {
        self.push(Op::Compose2(self.get(x)?, self.get(y)?))
    }
    pub fn vec3(&mut self, x: Expr<Float>, y: Expr<Float>, z: Expr<Float>) -> Result<Expr<Float3>, GpuError> {
        self.push(Op::Compose3(self.get(x)?, self.get(y)?, self.get(z)?))
    }
    pub fn vec4(&mut self, x: Expr<Float>, y: Expr<Float>, z: Expr<Float>, w: Expr<Float>) -> Result<Expr<Float4>, GpuError> {
        self.push(Op::Compose4Scalars(self.get(x)?, self.get(y)?, self.get(z)?, self.get(w)?))
    }
    pub fn splat<T: Vector>(&mut self, value: Expr<Float>) -> Result<Expr<T>, GpuError> { self.push(Op::Splat(self.get(value)?)) }
    pub fn negate<T: Value>(&mut self, value: Expr<T>) -> Result<Expr<T>, GpuError> { self.push(Op::Negate(self.get(value)?)) }
    /// Checked channel permutation; result vector width is selected by its Rust type.
    pub fn swizzle<T: Vector, U: Vector>(&mut self, value: Expr<T>, channels: &[u8]) -> Result<Expr<U>, GpuError> {
        if channels.len() != U::KIND.lanes() || channels.iter().any(|channel| usize::from(*channel) >= T::KIND.lanes()) {
            return Err(GpuError::InvalidDescriptor("invalid typed shader swizzle"));
        }
        let mut indices = [0; 4];
        indices[..channels.len()].copy_from_slice(channels);
        self.push(Op::Swizzle(self.get(value)?, indices))
    }
    /// Matrix-vector product with caller-supplied dynamic column expressions.
    /// Unlike uniforms, columns may themselves be arbitrary typed graph values.
    pub fn transform_columns2(&mut self,columns:[Expr<Float2>;2],value:Expr<Float2>)->Result<Expr<Float2>,GpuError>{
        let x=self.extract(value,0)?;let y=self.extract(value,1)?;
        let a=self.scale(columns[0],x)?;let b=self.scale(columns[1],y)?;self.add(a,b)
    }
    pub fn transform_columns3(&mut self,columns:[Expr<Float3>;3],value:Expr<Float3>)->Result<Expr<Float3>,GpuError>{
        let x=self.extract(value,0)?;let y=self.extract(value,1)?;let z=self.extract(value,2)?;
        let a=self.scale(columns[0],x)?;let b=self.scale(columns[1],y)?;let c=self.scale(columns[2],z)?;
        let sum=self.add(a,b)?;self.add(sum,c)
    }
    pub fn transform_columns4(&mut self,columns:[Expr<Float4>;4],value:Expr<Float4>)->Result<Expr<Float4>,GpuError>{
        let x=self.extract(value,0)?;let mut sum=self.scale(columns[0],x)?;
        for (lane,column) in columns.into_iter().enumerate().skip(1){let x=self.extract(value,lane as u8)?;let term=self.scale(column,x)?;sum=self.add(sum,term)?;}
        Ok(sum)
    }
    pub fn transpose_transform_columns3(&mut self,columns:[Expr<Float3>;3],value:Expr<Float3>)->Result<Expr<Float3>,GpuError>{
        let x=self.dot(columns[0],value)?;let y=self.dot(columns[1],value)?;let z=self.dot(columns[2],value)?;self.vec3(x,y,z)
    }
    pub fn determinant_columns3(&mut self,columns:[Expr<Float3>;3])->Result<Expr<Float>,GpuError>{
        let cross=self.cross(columns[1],columns[2])?;self.dot(columns[0],cross)
    }
    fn inverse_columns3_parts(&mut self,columns:[Expr<Float3>;3],epsilon:f32)->Result<InverseColumns3,GpuError>{
        if !epsilon.is_finite()||epsilon<=0.{return Err(GpuError::InvalidDescriptor("matrix inverse epsilon must be positive finite"));}
        let a=self.cross(columns[1],columns[2])?;let b=self.cross(columns[2],columns[0])?;let c=self.cross(columns[0],columns[1])?;
        let determinant=self.dot(columns[0],a)?;let magnitude=self.abs(determinant)?;
        let eps=self.constant::<Float>(&[epsilon])?;let maximum=self.constant::<Float>(&[f32::MAX])?;
        let zero=self.constant::<Float>(&[0.])?;let one=self.constant::<Float>(&[1.])?;
        let nonzero=self.select(ScalarComparison::Greater,magnitude,eps,one,zero)?;
        let valid=self.select(ScalarComparison::LessEqual,magnitude,maximum,nonzero,zero)?;
        // Keep even the inactive inverse calculation away from divide-by-zero.
        let safe=self.select(ScalarComparison::Greater,valid,zero,determinant,one)?;
        let reciprocal=self.div(one,safe)?;
        Ok(([a,b,c],reciprocal,valid))
    }
    /// Dynamic 3x3 inverse transform, choosing an explicit fallback for
    /// non-finite or near-singular determinant. No unsafe inverse instruction.
    pub fn inverse_transform_columns3(&mut self,columns:[Expr<Float3>;3],value:Expr<Float3>,epsilon:f32,fallback:Expr<Float3>)->Result<Expr<Float3>,GpuError>{
        let (cofactors,reciprocal,valid)=self.inverse_columns3_parts(columns,epsilon)?;
        let transformed=self.transpose_transform_columns3(cofactors,value)?;let transformed=self.scale(transformed,reciprocal)?;
        let zero=self.constant::<Float>(&[0.])?;self.select(ScalarComparison::Greater,valid,zero,transformed,fallback)
    }
    /// Dynamic inverse-transpose 3x3 for ordinary normal vectors. Result is
    /// not implicitly normalized; the caller controls that separately.
    pub fn inverse_transpose_transform_columns3(&mut self,columns:[Expr<Float3>;3],value:Expr<Float3>,epsilon:f32,fallback:Expr<Float3>)->Result<Expr<Float3>,GpuError>{
        let (cofactors,reciprocal,valid)=self.inverse_columns3_parts(columns,epsilon)?;
        let transformed=self.transform_columns3(cofactors,value)?;let transformed=self.scale(transformed,reciprocal)?;
        let zero=self.constant::<Float>(&[0.])?;self.select(ScalarComparison::Greater,valid,zero,transformed,fallback)
    }

    pub fn transpose_transform_columns4(&mut self,columns:[Expr<Float4>;4],value:Expr<Float4>)->Result<Expr<Float4>,GpuError>{
        let x=self.dot(columns[0],value)?;let y=self.dot(columns[1],value)?;let z=self.dot(columns[2],value)?;let w=self.dot(columns[3],value)?;self.vec4(x,y,z,w)
    }
    fn cofactor4(&mut self,columns:[Expr<Float4>;4],row:usize,column:usize)->Result<Expr<Float>,GpuError>{
        let rows:Vec<_>=(0..4u8).filter(|&index|usize::from(index)!=row).collect();
        let mut reduced=Vec::with_capacity(3);
        for (index,col) in columns.into_iter().enumerate(){
            if index==column{continue;}
            let a=self.extract(col,rows[0])?;let b=self.extract(col,rows[1])?;let c=self.extract(col,rows[2])?;
            reduced.push(self.vec3(a,b,c)?);
        }
        let minor=self.determinant_columns3([reduced[0],reduced[1],reduced[2]])?;
        if (row+column).is_multiple_of(2){Ok(minor)}else{self.negate(minor)}
    }
    fn cofactor_column4(&mut self,columns:[Expr<Float4>;4],column:usize)->Result<Expr<Float4>,GpuError>{
        let x=self.cofactor4(columns,0,column)?;let y=self.cofactor4(columns,1,column)?;let z=self.cofactor4(columns,2,column)?;let w=self.cofactor4(columns,3,column)?;
        self.vec4(x,y,z,w)
    }
    pub fn determinant_columns4(&mut self,columns:[Expr<Float4>;4])->Result<Expr<Float>,GpuError>{
        let cofactors=self.cofactor_column4(columns,0)?;self.dot(columns[0],cofactors)
    }
    fn inverse_columns4_parts(&mut self,columns:[Expr<Float4>;4],epsilon:f32)->Result<InverseColumns4,GpuError>{
        if !epsilon.is_finite()||epsilon<=0.{return Err(GpuError::InvalidDescriptor("matrix inverse epsilon must be positive finite"));}
        let cofactors=[self.cofactor_column4(columns,0)?,self.cofactor_column4(columns,1)?,self.cofactor_column4(columns,2)?,self.cofactor_column4(columns,3)?];
        let determinant=self.dot(columns[0],cofactors[0])?;let magnitude=self.abs(determinant)?;
        let eps=self.constant::<Float>(&[epsilon])?;let maximum=self.constant::<Float>(&[f32::MAX])?;
        let zero=self.constant::<Float>(&[0.])?;let one=self.constant::<Float>(&[1.])?;
        let nonzero=self.select(ScalarComparison::Greater,magnitude,eps,one,zero)?;
        let valid=self.select(ScalarComparison::LessEqual,magnitude,maximum,nonzero,zero)?;
        let safe=self.select(ScalarComparison::Greater,valid,zero,determinant,one)?;
        let reciprocal=self.div(one,safe)?;
        Ok((cofactors,reciprocal,valid))
    }

    /// Dynamic inverse 4x4 transform through cofactors; finite determinant
    /// guard and explicit fallback for singular or invalid matrices.
    pub fn inverse_transform_columns4(&mut self,columns:[Expr<Float4>;4],value:Expr<Float4>,epsilon:f32,fallback:Expr<Float4>)->Result<Expr<Float4>,GpuError>{
        let (cofactors,reciprocal,valid)=self.inverse_columns4_parts(columns,epsilon)?;
        let transformed=self.transpose_transform_columns4(cofactors,value)?;let transformed=self.scale(transformed,reciprocal)?;
        let zero=self.constant::<Float>(&[0.])?;self.select(ScalarComparison::Greater,valid,zero,transformed,fallback)
    }
    pub fn inverse_transpose_transform_columns4(&mut self,columns:[Expr<Float4>;4],value:Expr<Float4>,epsilon:f32,fallback:Expr<Float4>)->Result<Expr<Float4>,GpuError>{
        let (cofactors,reciprocal,valid)=self.inverse_columns4_parts(columns,epsilon)?;
        let transformed=self.transform_columns4(cofactors,value)?;let transformed=self.scale(transformed,reciprocal)?;
        let zero=self.constant::<Float>(&[0.])?;self.select(ScalarComparison::Greater,valid,zero,transformed,fallback)
    }

    /// Quaternion Hamilton product using ordinary (x,y,z,w) convention.
    pub fn quaternion_multiply(&mut self,a:Expr<Float4>,b:Expr<Float4>)->Result<Expr<Float4>,GpuError>{
        let av=self.xyz(a)?;let bv=self.xyz(b)?;let aw=self.extract(a,3)?;let bw=self.extract(b,3)?;
        let x=self.scale(bv,aw)?;let y=self.scale(av,bw)?;let z=self.cross(av,bv)?;
        let v=self.add(x,y)?;let v=self.add(v,z)?;
        let w=self.mul(aw,bw)?;let dot=self.dot(av,bv)?;let w=self.sub(w,dot)?;self.rgba(v,w)
    }
    /// Rotate a vector with a unit quaternion; callers may explicitly normalize
    /// non-unit inputs using quaternion_normalize_safe.
    pub fn quaternion_rotate_vector(&mut self,quaternion:Expr<Float4>,value:Expr<Float3>)->Result<Expr<Float3>,GpuError>{
        let axis=self.xyz(quaternion)?;let w=self.extract(quaternion,3)?;
        let c=self.cross(axis,value)?;let weighted=self.scale(value,w)?;let sum=self.add(c,weighted)?;
        let c=self.cross(axis,sum)?;let two=self.constant::<Float>(&[2.])?;let c=self.scale(c,two)?;self.add(value,c)
    }
    /// Normalize with an explicit fallback for zero/nonfinite squared length.
    pub fn quaternion_normalize_safe(&mut self,value:Expr<Float4>,epsilon:f32,fallback:Expr<Float4>)->Result<Expr<Float4>,GpuError>{
        if !epsilon.is_finite()||epsilon<=0.{return Err(GpuError::InvalidDescriptor("quaternion epsilon must be finite positive"));}
        let length=self.dot(value,value)?;let eps=self.constant::<Float>(&[epsilon])?;let max=self.constant::<Float>(&[f32::MAX])?;
        let zero=self.constant::<Float>(&[0.])?;let one=self.constant::<Float>(&[1.])?;
        let nonzero=self.select(ScalarComparison::Greater,length,eps,one,zero)?;
        let valid=self.select(ScalarComparison::LessEqual,length,max,nonzero,zero)?;
        let safe=self.select(ScalarComparison::Greater,valid,zero,length,one)?;let reciprocal=self.inverse_sqrt(safe)?;
        let normalized=self.scale(value,reciprocal)?;
        self.select(ScalarComparison::Greater,valid,zero,normalized,fallback)
    }
    /// Shortest-path quaternion interpolation with finite clamped factor.
    /// Invalid inputs use the ordinary identity quaternion as fallback.
    pub fn quaternion_slerp(&mut self,a:Expr<Float4>,b:Expr<Float4>,factor:Expr<Float>)->Result<Expr<Float4>,GpuError>{
        let identity=self.constant::<Float4>(&[0.,0.,0.,1.])?;
        let a=self.quaternion_normalize_safe(a,1e-12,identity)?;let b=self.quaternion_normalize_safe(b,1e-12,identity)?;
        let zero=self.constant::<Float>(&[0.])?;let one=self.constant::<Float>(&[1.])?;let minus=self.constant::<Float>(&[-1.])?;
        let dot=self.dot(a,b)?;let neg_b=self.scale(b,minus)?;let b=self.select(ScalarComparison::Less,dot,zero,neg_b,b)?;
        let dot=self.abs(dot)?;let dot=self.clamp(dot,zero,one)?;
        let factor=self.select(ScalarComparison::Equal,factor,factor,factor,zero)?;let factor=self.clamp(factor,zero,one)?;
        let left=self.sub(one,factor)?;
        let l=self.scale(a,left)?;let r=self.scale(b,factor)?;let linear=self.add(l,r)?;
        let theta=self.acos(dot)?;let denom=self.sin(theta)?;let eps=self.constant::<Float>(&[1e-6])?;let denom=self.max(denom,eps)?;
        let left_angle=self.mul(theta,left)?;let right_angle=self.mul(theta,factor)?;
        let wl=self.sin(left_angle)?;let wr=self.sin(right_angle)?;
        let wl=self.div(wl,denom)?;let wr=self.div(wr,denom)?;
        let l=self.scale(a,wl)?;let r=self.scale(b,wr)?;let spherical=self.add(l,r)?;
        let threshold=self.constant::<Float>(&[0.9995])?;
        let value=self.select(ScalarComparison::Greater,dot,threshold,linear,spherical)?;
        self.quaternion_normalize_safe(value,1e-12,identity)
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
        self.validate_fragment_inputs()?;
        let stage = StageOutput::Fragment(self.get(output)?);
        Ok(FragmentShader { dual_source:false,color_outputs: 1, point_coords: self.uses_point_coord(), sample_index:self.uses_sample_index(),coverage_samples:None, writes_depth: false, spirv: self.emit_spirv(stage), metal: self.emit_metal(stage), inputs: self.interface(), bindings: self.resource_interface() })
    }

    /// Write one ordinary color and a custom normalized depth; nonfinite depth maps to 1.
    pub fn fragment_depth(&self, color: Expr<Float4>, depth: Expr<Float>) -> Result<FragmentShader, GpuError> {
        self.validate_fragment_inputs()?;
        let stage = StageOutput::FragmentDepth(self.get(color)?, self.get(depth)?);
        Ok(FragmentShader { dual_source:false,color_outputs: 1, point_coords: self.uses_point_coord(), sample_index:self.uses_sample_index(),coverage_samples:None, writes_depth: true, spirv: self.emit_spirv(stage), metal: self.emit_metal(stage), inputs: self.interface(), bindings: self.resource_interface() })
    }

    /// Fragment alpha cutout: discard when output alpha is below a typed threshold.
    pub fn fragment_cutout(&self, output: Expr<Float4>, threshold: Expr<Float>) -> Result<FragmentShader, GpuError> {
        self.validate_fragment_inputs()?;
        let stage = StageOutput::FragmentCutout(self.get(output)?, self.get(threshold)?);
        Ok(FragmentShader { dual_source:false,color_outputs: 1, point_coords: self.uses_point_coord(), sample_index:self.uses_sample_index(),coverage_samples:None, writes_depth: false, spirv: self.emit_spirv(stage), metal: self.emit_metal(stage), inputs: self.interface(), bindings: self.resource_interface() })
    }

    /// Depth-only fragment coverage: discard if alpha < threshold, otherwise
    /// keep the fixed raster depth; no color outputs or custom depth are emitted.
    pub fn depth_cutout(&self, alpha: Expr<Float>, threshold: Expr<Float>) -> Result<FragmentShader, GpuError> {
        self.validate_fragment_inputs()?;
        let stage = StageOutput::DepthCutout(self.get(alpha)?, self.get(threshold)?);
        Ok(FragmentShader { dual_source:false,color_outputs: 0, point_coords: self.uses_point_coord(), sample_index:self.uses_sample_index(),coverage_samples:None, writes_depth: false, spirv: self.emit_spirv(stage), metal: self.emit_metal(stage), inputs: self.interface(), bindings: self.resource_interface() })
    }

    /// Compile two independently typed color outputs at locations zero and one.
    pub fn fragment_pair(&self, first: Expr<Float4>, second: Expr<Float4>) -> Result<FragmentShader, GpuError> {
        self.validate_fragment_inputs()?;
        let stage = StageOutput::FragmentPair(self.get(first)?, self.get(second)?);
        Ok(FragmentShader { dual_source:false,color_outputs: 2, point_coords: self.uses_point_coord(), sample_index:self.uses_sample_index(),coverage_samples:None, writes_depth: false, spirv: self.emit_spirv(stage), metal: self.emit_metal(stage), inputs: self.interface(), bindings: self.resource_interface() })
    }

    /// Compile one to four typed color outputs. Native attachment creation must
    /// accept exactly this number; no output is silently discarded.
    pub fn fragment_colors(&self, colors: &[Expr<Float4>]) -> Result<FragmentShader, GpuError> {
        self.validate_fragment_inputs()?;
        if !(1..=4).contains(&colors.len()) { return Err(GpuError::InvalidDescriptor("fragment color output count must be 1..4")); }
        let indices: Vec<_> = colors.iter().copied().map(|color| self.get(color)).collect::<Result<_, _>>()?;
        let stage = StageOutput::FragmentColors(&indices);
        Ok(FragmentShader { dual_source:false,color_outputs: colors.len() as u8, point_coords: self.uses_point_coord(), sample_index:self.uses_sample_index(),coverage_samples:None, writes_depth: false, spirv: self.emit_spirv(stage), metal: self.emit_metal(stage), inputs: self.interface(), bindings: self.resource_interface() })
    }

    /// Ordinary G-buffer fragment: up to four typed color outputs, optional
    /// normalized custom depth and optional scalar alpha-cutout coverage.
    /// Native pipeline still enforces writable single-sample depth for a
    /// custom depth output.
    pub fn fragment_attachments(&self,colors:&[Expr<Float4>],depth:Option<Expr<Float>>,cutout:Option<(Expr<Float>,Expr<Float>)>) -> Result<FragmentShader,GpuError> {
        self.validate_fragment_inputs()?;
        if !(1..=4).contains(&colors.len()) { return Err(GpuError::InvalidDescriptor("fragment color output count must be 1..4")); }
        let indices:Vec<_>=colors.iter().copied().map(|color|self.get(color)).collect::<Result<_,_>>()?;
        let depth=depth.map(|value|self.get(value)).transpose()?;
        let cutout=cutout.map(|(alpha,threshold)|Ok::<_,GpuError>((self.get(alpha)?,self.get(threshold)?))).transpose()?;
        let stage=StageOutput::FragmentAdvanced {colors:&indices,depth,cutout,dual_source:false,coverage:None};
        Ok(FragmentShader {dual_source:false,color_outputs:colors.len() as u8,point_coords:self.uses_point_coord(),sample_index:self.uses_sample_index(),coverage_samples:None,writes_depth:depth.is_some(),spirv:self.emit_spirv(stage),metal:self.emit_metal(stage),inputs:self.interface(),bindings:self.resource_interface()})
    }

    /// Two blend inputs at native color location zero (Index 0 and 1).
    /// Not MRT. Pipeline must use a dual-source blend factor and native feature.
    pub fn fragment_dual_source(&self,primary:Expr<Float4>,secondary:Expr<Float4>)->Result<FragmentShader,GpuError>{
        self.validate_fragment_inputs()?;
        let values=[self.get(primary)?,self.get(secondary)?];
        let stage=StageOutput::FragmentAdvanced{colors:&values,depth:None,cutout:None,dual_source:true,coverage:None};
        Ok(FragmentShader{dual_source:true,color_outputs:1,point_coords:self.uses_point_coord(),sample_index:self.uses_sample_index(),coverage_samples:None,writes_depth:false,spirv:self.emit_spirv(stage),metal:self.emit_metal(stage),inputs:self.interface(),bindings:self.resource_interface()})
    }

    /// Output a sample coverage mask from an ordinary color fragment graph.
    /// The finite scalar is floored/clamped into the exact 2/4/8-bit mask;
    /// NaN/infinity selects zero. This can remove existing coverage but never
    /// makes samples outside the rasterized primitive covered.
    pub fn fragment_with_sample_mask(&self,color:Expr<Float4>,mask:Expr<Float>,samples:u8)->Result<FragmentShader,GpuError>{
        self.fragment_multisample_attachments(&[color],mask,samples,None)
    }

    /// Native coverage mask for ordinary 1–4 color outputs, or zero colors
    /// for a writable pure-depth attachment. Optional scalar cutout is
    /// applied before coverage output. Custom depth remains single sample.
    pub fn fragment_multisample_attachments(&self,colors:&[Expr<Float4>],mask:Expr<Float>,samples:u8,cutout:Option<(Expr<Float>,Expr<Float>)>)->Result<FragmentShader,GpuError>{
        self.validate_fragment_inputs()?;
        if !matches!(samples,2|4|8)||colors.len()>4{return Err(GpuError::InvalidDescriptor("fragment coverage requires 0..4 colors and 2/4/8 samples"));}
        let values:Vec<_>=colors.iter().copied().map(|color|self.get(color)).collect::<Result<_,_>>()?;
        let mask=self.get(mask)?;
        let cutout=cutout.map(|(alpha,threshold)|Ok::<_,GpuError>((self.get(alpha)?,self.get(threshold)?))).transpose()?;
        let stage=StageOutput::FragmentAdvanced{colors:&values,depth:None,cutout,dual_source:false,coverage:Some((mask,samples))};
        Ok(FragmentShader{dual_source:false,color_outputs:colors.len() as u8,point_coords:self.uses_point_coord(),sample_index:self.uses_sample_index(),coverage_samples:Some(samples),writes_depth:false,spirv:self.emit_spirv(stage),metal:self.emit_metal(stage),inputs:self.interface(),bindings:self.resource_interface()})
    }
    /// Depth-only fragment output with optional scalar coverage cutout.
    /// The depth value follows the same normalized and finite policy as color
    /// attachment custom depth; no color variable is declared.
    pub fn depth_output(&self,depth:Expr<Float>,cutout:Option<(Expr<Float>,Expr<Float>)>) -> Result<FragmentShader,GpuError> {
        self.validate_fragment_inputs()?;
        let depth=Some(self.get(depth)?);
        let cutout=cutout.map(|(alpha,threshold)|Ok::<_,GpuError>((self.get(alpha)?,self.get(threshold)?))).transpose()?;
        let stage=StageOutput::FragmentAdvanced {colors:&[],depth,cutout,dual_source:false,coverage:None};
        Ok(FragmentShader {dual_source:false,color_outputs:0,point_coords:self.uses_point_coord(),sample_index:self.uses_sample_index(),coverage_samples:None,writes_depth:true,spirv:self.emit_spirv(stage),metal:self.emit_metal(stage),inputs:self.interface(),bindings:self.resource_interface()})
    }

    fn interface(&self) -> Vec<InterfaceVariable> {
        self.inputs.iter().enumerate().filter_map(|(location, index)| {
            index.map(|index| InterfaceVariable { location: location as u8, kind: self.nodes[index].kind, unsigned_input: matches!(self.nodes[index].op, Op::UintInput(_)), signed_input:matches!(self.nodes[index].op,Op::SintInput(_)), interpolation: self.input_interpolation[location] })
        }).collect()
    }

    fn resource_interface(&self) -> Vec<ShaderBinding> {
        self.bindings.iter().enumerate().filter_map(|(binding, kind)| {
            kind.map(|kind| ShaderBinding { binding: binding as u8, kind, minimum_layers: self.array_layers[binding], minimum_query_mips: self.query_mips[binding], fetch_minimum: self.fetch_requirements[binding] })
        }).collect()
    }

    pub fn varying<T: Value>(&self, location: u8, value: Expr<T>) -> Result<Varying, GpuError> {
        self.varying_interpolated(location, value, Interpolation::Perspective)
    }

    pub fn varying_interpolated<T: Value>(&self, location: u8, value: Expr<T>, interpolation: Interpolation) -> Result<Varying, GpuError> {
        if usize::from(location) >= MAX_INPUTS { return Err(GpuError::InvalidDescriptor("shader varying location limit")); }
        Ok(Varying { graph: self.id, index: self.get(value)?, variable: InterfaceVariable { location, kind: T::KIND, unsigned_input: false, signed_input:false, interpolation } })
    }

    /// Lower clip-space position and typed vertex outputs. Metal flips clip
    /// Y to preserve the Vulkan-positive-height viewport convention.
    pub fn vertex(&self, position: Expr<Float4>, varyings: &[Varying]) -> Result<VertexShader, GpuError> {
        self.vertex_inner(position, varyings, None)
    }

    /// Vertex stage for one-pixel point primitives. Larger sizes require optional native features.
    pub fn vertex_points(&self, position: Expr<Float4>, varyings: &[Varying]) -> Result<VertexShader, GpuError> {
        self.vertex_inner(position, varyings, Some(PointOutput::Fixed(1)))
    }

    /// Fixed integer point size, conservatively bounded to 1..32 pixels.
    pub fn vertex_points_size(&self, position: Expr<Float4>, varyings: &[Varying], size: u8) -> Result<VertexShader, GpuError> {
        if !(1..=32).contains(&size) { return Err(GpuError::InvalidDescriptor("point size must be 1..32 pixels")); }
        self.vertex_inner(position, varyings, Some(PointOutput::Fixed(size)))
    }

    /// Per-vertex point size constrained to 1..maximum pixels; nonfinite values become one.
    /// Native large-point capability is required whenever maximum exceeds one.
    pub fn vertex_points_dynamic(&self,position:Expr<Float4>,varyings:&[Varying],size:Expr<Float>,maximum:u8) -> Result<VertexShader,GpuError> {
        if !(1..=32).contains(&maximum) {return Err(GpuError::InvalidDescriptor("point-size maximum must be 1..32"));}
        self.vertex_inner(position,varyings,Some(PointOutput::Dynamic {index:self.get(size)?,maximum}))
    }

    fn vertex_inner(&self, position: Expr<Float4>, varyings: &[Varying], point_size: Option<PointOutput>) -> Result<VertexShader, GpuError> {
        let position = self.get(position)?;
        if self.uses_fragment_builtins() { return Err(GpuError::InvalidDescriptor("fragment built-in inputs require fragment stage")); }
        if self.input_interpolation.iter().any(|mode| *mode != Interpolation::Perspective) {
            return Err(GpuError::InvalidDescriptor("vertex attributes cannot specify varying interpolation"));
        }
        if self.nodes.iter().any(|node| matches!(node.op, Op::Sample { lod: None, .. } | Op::SampleOffset2d { lod: None, .. } | Op::SampleGrad { .. } | Op::SampleBias2d { .. } | Op::ArraySample { lod: None, .. } | Op::DepthSample { .. } | Op::DepthArraySample {..} | Op::DepthArrayGather{..} | Op::DepthCubeSample{..} | Op::DepthValue { level_zero: false, .. } | Op::DepthGather { .. } | Op::ColorGather { .. })) {
            return Err(GpuError::InvalidDescriptor("vertex shader sampling requires explicit level or bounded fetch"));
        }
        if self.nodes.iter().any(|node| matches!(node.op, Op::Derivative(..))) {
            return Err(GpuError::InvalidDescriptor("screen-space derivatives require fragment stage"));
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
        let stage = StageOutput::Vertex { position, varyings, point_size };
        Ok(VertexShader { point_size:point_size.map(PointOutput::maximum), spirv: self.emit_spirv(stage), metal: self.emit_metal(stage),
            inputs: self.interface(), varyings: varyings.iter().map(|v| v.variable).collect(), bindings: self.resource_interface() })
    }

    fn emit_metal(&self, output: StageOutput<'_>) -> String {
        let mut source = String::from("#include <metal_stdlib>\nusing namespace metal;\n");
        for (binding, kind) in self.bindings.iter().enumerate() {
            match kind {
                Some(BindingKind::UniformMat4Array(count)) => { let _ = writeln!(source, "struct GpuPalette{binding} {{ float4x4 matrices[{count}]; }};"); }
                Some(BindingKind::UniformMat3Array(count)) => { let _ = writeln!(source, "struct GpuPalette{binding} {{ float3x3 matrices[{count}]; }};"); }
                Some(BindingKind::UniformVec4Array(count)) => { let _ = writeln!(source, "struct GpuPalette{binding} {{ float4 values[{count}]; }};"); }
                _ => {}
            }
        }
        let has_inputs = self.inputs.iter().any(Option::is_some);
        if has_inputs {
            source.push_str("struct GpuInput {\n");
            for (location, index) in self.inputs.iter().enumerate() {
                if let Some(index) = index {
                    if output.is_vertex() {
                        let node = self.nodes[*index];
                        let kind = if matches!(node.op, Op::UintInput(_)) { match node.kind { ValueKind::Scalar => "uint", ValueKind::Vec2 => "uint2", ValueKind::Vec3 => "uint3", ValueKind::Vec4 => "uint4" } } else if matches!(node.op,Op::SintInput(_)){match node.kind{ValueKind::Scalar=>"int",ValueKind::Vec2=>"int2",ValueKind::Vec3=>"int3",ValueKind::Vec4=>"int4"}} else { node.kind.msl() };
                        let _ = writeln!(source, "  {kind} i{location} [[attribute({location})]];");
                    } else {
                        let qualifier = self.input_interpolation[location].metal();
                        let _ = writeln!(source, "  {} i{} [[user(locn{}){}]];", self.nodes[*index].kind.msl(), location, location, qualifier);
                    }
                }
            }
            source.push_str("};\n");
        }
        match output {
            StageOutput::Fragment(_) | StageOutput::FragmentCutout(..) => source.push_str("fragment float4 gpu_fragment("),
            StageOutput::DepthCutout(..) => source.push_str("fragment void gpu_fragment("),
            StageOutput::FragmentDepth(..) => source.push_str("struct GpuColorDepth { float4 color [[color(0)]]; float depth [[depth(any)]]; };\nfragment GpuColorDepth gpu_fragment("),
            StageOutput::FragmentPair(..) => source.push_str("struct GpuColorPair { float4 first [[color(0)]]; float4 second [[color(1)]]; };\nfragment GpuColorPair gpu_fragment("),
            StageOutput::FragmentColors(colors) => {
                source.push_str("struct GpuColors {\n");
                for index in 0..colors.len() { let _ = writeln!(source, "  float4 c{index} [[color({index})]];"); }
                source.push_str("};\nfragment GpuColors gpu_fragment(");
            }
            StageOutput::FragmentAdvanced {colors,depth,dual_source,coverage,..} => {
                source.push_str("struct GpuAttachments {\n");
                for index in 0..colors.len() {
                    if dual_source{let _=writeln!(source,"  float4 c{index} [[color(0), index({index})]];");}
                    else{let _=writeln!(source,"  float4 c{index} [[color({index})]];");}
                }
                if depth.is_some(){source.push_str("  float depth [[depth(any)]];\n");}
                if coverage.is_some(){source.push_str("  uint coverage [[sample_mask]];\n");}
                source.push_str("};\nfragment GpuAttachments gpu_fragment(");
            }
            StageOutput::Vertex { varyings, point_size, .. } => {
                source.push_str("struct GpuOutput {\n  float4 position [[position]];\n");
                if point_size.is_some() { source.push_str("  float pointSize [[point_size]];\n"); }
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
        if self.uses_vertex_index() {
            if comma { source.push_str(", "); }
            source.push_str("uint vertexIndex [[vertex_id]]"); comma = true;
        }
        if self.uses_instance_index() {
            if comma { source.push_str(", "); }
            source.push_str("uint instanceIndex [[instance_id]]"); comma = true;
        }
        if self.uses_point_coord() {
            if comma { source.push_str(", "); }
            source.push_str("float2 spriteCoord [[point_coord]]"); comma = true;
        }
        if self.uses_fragment_position() {
            if comma { source.push_str(", "); }
            source.push_str("float4 windowPosition [[position]]"); comma = true;
        }
        if self.uses_front_facing() {
            if comma { source.push_str(", "); }
            source.push_str("bool faceIsFront [[front_facing]]"); comma = true;
        }
        if self.uses_sample_index(){if comma{source.push_str(", ");}source.push_str("uint fragmentSampleId [[sample_id]]");comma=true;}
        for (binding, kind) in self.bindings.iter().enumerate() {
            if let Some(kind) = kind {
                if comma { source.push_str(", "); }
                comma = true;
                match kind {
                    BindingKind::ColorTexture1d => { let _ = write!(source, "texture1d<float> t{binding} [[texture({binding})]]"); }
                    BindingKind::ColorTexture1dArray => { let _ = write!(source, "texture1d_array<float> t{binding} [[texture({binding})]]"); }
                    BindingKind::ColorTexture2d => { let _ = write!(source, "texture2d<float> t{binding} [[texture({binding})]]"); }
                    BindingKind::ColorTexture3d => { let _ = write!(source, "texture3d<float> t{binding} [[texture({binding})]]"); }
                    BindingKind::ColorTextureCube => { let _ = write!(source, "texturecube<float> t{binding} [[texture({binding})]]"); }
                    BindingKind::ColorTexture2dArray => { let _ = write!(source, "texture2d_array<float> t{binding} [[texture({binding})]]"); }
                    BindingKind::ColorTextureCubeArray => { let _ = write!(source, "texturecube_array<float> t{binding} [[texture({binding})]]"); }
                    BindingKind::DepthTexture2d => { let _ = write!(source, "depth2d<float> d{binding} [[texture({binding})]]"); }
                BindingKind::DepthTexture2dMsArray(_)=>{let _=write!(source,"depth2d_ms_array<float, access::read> d{binding} [[texture({binding})]]");}
                BindingKind::ColorTexture2dMsArray(_)=>{let _=write!(source,"texture2d_ms_array<float, access::read> t{binding} [[texture({binding})]]");}
                BindingKind::DepthTexture2dMs(_)=>{let _=write!(source,"depth2d_ms<float, access::read> d{binding} [[texture({binding})]]");}
                BindingKind::ColorTexture2dMs(_)=>{let _=write!(source,"texture2d_ms<float, access::read> t{binding} [[texture({binding})]]");}
                    BindingKind::DepthTexture2dArray=>{let _=write!(source,"depth2d_array<float> d{binding} [[texture({binding})]]");}
                    BindingKind::DepthTextureCube=>{let _=write!(source,"depthcube<float> d{binding} [[texture({binding})]]");}
                    BindingKind::DepthTextureCubeArray=>{let _=write!(source,"depthcube_array<float> d{binding} [[texture({binding})]]");}
                    BindingKind::Sampler | BindingKind::ComparisonSampler => { let _ = write!(source, "sampler s{binding} [[sampler({binding})]]"); }
                    BindingKind::Uniform(kind) => { let _ = write!(source, "constant {}& u{binding} [[buffer({})]]", kind.msl(), binding + 8); }
                    BindingKind::UniformMat4 => { let _ = write!(source, "constant float4x4& u{binding} [[buffer({})]]", binding + 8); }
                    BindingKind::UniformMat4Array(_) | BindingKind::UniformMat3Array(_) | BindingKind::UniformVec4Array(_) => { let _ = write!(source, "constant GpuPalette{binding}& u{binding} [[buffer({})]]", binding + 8); }
                    BindingKind::UniformMat3 => { let _ = write!(source, "constant float3x3& u{binding} [[buffer({})]]", binding + 8); }
                }
            }
        }
        source.push_str(") {\n");

        self.emit_metal_nodes(&mut source, false, false);
        match output {
            StageOutput::Fragment(index) => { let _ = writeln!(source, "  return n{index};\n}}"); }
            StageOutput::DepthCutout(alpha, threshold) => { let _ = writeln!(source, "  if (n{alpha} < n{threshold}) discard_fragment();\n}}"); }
            StageOutput::FragmentDepth(color, depth) => { let _ = writeln!(source, "  GpuColorDepth output;\n  output.color = n{color};\n  output.depth = clamp((as_type<uint>(n{depth}) & 0x7f800000u) == 0x7f800000u ? 1.0f : n{depth}, 0.0f, 1.0f);\n  return output;\n}}"); }
            StageOutput::FragmentCutout(index, threshold) => { let _ = writeln!(source, "  if (n{index}.a < n{threshold}) discard_fragment();\n  return n{index};\n}}"); }
            StageOutput::FragmentPair(first, second) => { let _ = writeln!(source, "  GpuColorPair output;\n  output.first = n{first};\n  output.second = n{second};\n  return output;\n}}"); }
            StageOutput::FragmentColors(colors) => {
                source.push_str("  GpuColors output;\n");
                for (slot, index) in colors.iter().enumerate() { let _ = writeln!(source, "  output.c{slot} = n{index};"); }
                source.push_str("  return output;\n}\n");
            }
            StageOutput::FragmentAdvanced {colors,depth,cutout,coverage,..} => {
                if let Some((alpha,threshold))=cutout {let _=writeln!(source,"  if (n{alpha} < n{threshold}) discard_fragment();");}
                source.push_str("  GpuAttachments output;\n");
                for (slot,index) in colors.iter().enumerate() {let _=writeln!(source,"  output.c{slot} = n{index};");}
                if let Some(depth)=depth {let _=writeln!(source,"  output.depth = clamp((as_type<uint>(n{depth}) & 0x7f800000u) == 0x7f800000u ? 1.0f : n{depth}, 0.0f, 1.0f);");}
                if let Some((index,samples))=coverage{source.push_str("  output.coverage = ");metal_bounded_uint(&mut source,ArrayLayer::Bounded{index,count:1u32<<samples});source.push_str(";\n");}
                source.push_str("  return output;\n}\n");
            }
            StageOutput::Vertex { position, varyings, point_size } => {
                source.push_str("  GpuOutput output;\n");
                let _ = writeln!(source, "  output.position = float4(n{position}.x, -n{position}.y, n{position}.z, n{position}.w);");
                match point_size {
                    Some(PointOutput::Fixed(size))=>{let _=writeln!(source,"  output.pointSize = {size}.0f;");}
                    Some(PointOutput::Dynamic {index,maximum})=>{let _=writeln!(source,"  output.pointSize = clamp((as_type<uint>(n{index}) & 0x7f800000u) == 0x7f800000u ? 1.0f : n{index}, 1.0f, {maximum}.0f);");}
                    None=>{}
                }
                for v in varyings {
                    let _ = writeln!(source, "  output.o{} = n{};", v.variable.location, v.index);
                }
                source.push_str("  return output;\n}\n");
            }
        }
        source
    }

    fn emit_metal_nodes(&self, source: &mut String, compute: bool, image: bool) {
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
                Op::Input(location) => {
                    if image { if location == 1 { source.push_str("second.read(second_gid)"); } else { source.push_str("source.read(src_gid)"); } match node.kind {ValueKind::Scalar=>source.push_str(".x"),ValueKind::Vec2=>source.push_str(".xy"),ValueKind::Vec3=>source.push_str(".xyz"),_=>{}} }
                    else if compute { if location == 1 { source.push_str("second[gid]"); } else { source.push_str("source[gid]"); } }
                    else { let _ = write!(source, "input.i{location}"); }
                }
                Op::UintInput(location)|Op::SintInput(location) => { let _ = write!(source, "{}(input.i{location})", node.kind.msl()); }
                Op::VertexIndex => source.push_str("float(vertexIndex)"),
                Op::InstanceIndex => source.push_str("float(instanceIndex)"),
                Op::PointCoord => source.push_str("spriteCoord"),
                Op::FragmentPosition => source.push_str("windowPosition"),
                Op::FrontFacing => source.push_str("(faceIsFront ? 1.0f : 0.0f)"),
                Op::SampleIndex=>source.push_str("float(fragmentSampleId)"),
                Op::Binary(Binary::ModFloor, a, b) => { let _ = write!(source, "(n{a} - n{b} * floor(n{a} / n{b}))"); }
                Op::Binary(Binary::RemTrunc, a, b) => { let _ = write!(source, "(n{a} - n{b} * trunc(n{a} / n{b}))"); }
                Op::Binary(op, a, b) => { let _ = write!(source, "n{a} {} n{b}", op.symbol()); }
                Op::Scale(a, b) => { let _ = write!(source, "n{a} * n{b}"); }
                Op::Dot(a, b) => { let _ = write!(source, "dot(n{a}, n{b})"); }
                Op::Normalize(a) => { let _ = write!(source, "normalize(n{a})"); }
                Op::Cross(a, b) => { let _ = write!(source, "cross(n{a}, n{b})"); }
                Op::Reflect(a, b) => { let _ = write!(source, "reflect(n{a}, n{b})"); }
                Op::Select(comparison, a, b, yes, no) => { let _ = write!(source, "(n{a} {} n{b}) ? n{yes} : n{no}", comparison.metal()); }
                Op::SelectComponents(comparison,a,b,yes,no)=>{let _=write!(source,"select(n{no}, n{yes}, n{a} {} n{b})",comparison.metal());}
                Op::Clamp(a, b, c) => { let _ = write!(source, "clamp(n{a}, n{b}, n{c})"); }
                Op::Mix(a, b, c) => { let _ = write!(source, "mix(n{a}, n{b}, n{c})"); }
                Op::Pow(a, b) => { let _ = write!(source, "pow(n{a}, n{b})"); }
                Op::MathUnary(function, a) => { let _ = write!(source, "{}(n{a})", function.metal()); }
                Op::MathBinary(function, a, b) => { let _ = write!(source, "{}(n{a}, n{b})", function.metal()); }
                Op::SmoothStep(a, b, c) => { let _ = write!(source, "smoothstep(n{a}, n{b}, n{c})"); }
                Op::Length(a) => { let _ = write!(source, "length(n{a})"); }
                Op::Distance(a, b) => { let _ = write!(source, "distance(n{a}, n{b})"); }
                Op::FaceForward(a, b, c) => { let _ = write!(source, "faceforward(n{a}, n{b}, n{c})"); }
                Op::Fma(a,b,c) => { let _ = write!(source, "fma(n{a}, n{b}, n{c})"); }
                Op::Derivative(function, a) => { let _ = write!(source, "{}(n{a})", function.metal()); }
                Op::Refract(a, b, c) => { let _ = write!(source, "refract(n{a}, n{b}, n{c})"); }
                Op::Compose2(a, b) => { let _ = write!(source, "float2(n{a}, n{b})"); }
                Op::Compose3(a, b, c) => { let _ = write!(source, "float3(n{a}, n{b}, n{c})"); }
                Op::Compose4(a, b) => { let _ = write!(source, "float4(n{a}, n{b})"); }
                Op::Compose4Scalars(a,b,c,d) => { let _ = write!(source, "float4(n{a}, n{b}, n{c}, n{d})"); }
                Op::Splat(a) => { let _ = write!(source, "{}(n{a})", node.kind.msl()); }
                Op::Negate(a) => { let _ = write!(source, "-n{a}"); }
                Op::Swizzle(a, channels) => {
                    let _ = write!(source, "n{a}.");
                    for channel in &channels[..node.kind.lanes()] { source.push(char::from(b"xyzw"[usize::from(*channel)])); }
                }
                Op::Xyz(a) => { let _ = write!(source, "n{a}.xyz"); }
                Op::Extract(a, component) => { let _ = write!(source, "n{a}[{component}]"); }
                Op::Sample { texture, sampler, uv, lod } => {
                    let _ = write!(source, "t{texture}.sample(s{sampler}, n{uv}");
                    if let Some(lod) = lod { let _ = write!(source, ", level(n{lod})"); }
                    source.push(')');
                }
                Op::SampleOffset2d { texture, sampler, uv, lod, offset: [x, y] } => {
                    let _ = write!(source, "t{texture}.sample(s{sampler}, n{uv}");
                    if let Some(lod) = lod { let _ = write!(source, ", level(n{lod})"); }
                    let _ = write!(source, ", int2({x}, {y}))");
                }
                Op::SampleGrad { texture, sampler, uv, dx, dy } => {
                    let gradient=match self.bindings[usize::from(texture)] { Some(BindingKind::ColorTexture3d)=>"gradient3d",Some(BindingKind::ColorTextureCube)=>"gradientcube",_=>"gradient2d" };
                    let _ = write!(source, "t{texture}.sample(s{sampler}, n{uv}, {gradient}(n{dx}, n{dy}))");
                }
                Op::SampleBias2d { texture, sampler, uv, bias } => {
                    let _ = write!(source, "t{texture}.sample(s{sampler}, n{uv}, bias(n{bias}))");
                }
                Op::TextureExtent { texture, levels, mip } => {
                    let kind = self.bindings[usize::from(texture)];
                    if levels && matches!(kind, Some(BindingKind::ColorTexture1d | BindingKind::ColorTexture1dArray)) {
                        // The admitted native Metal 1D texture/view baseline has one mip.
                        source.push_str("1.0f");
                    } else if levels {
                        let prefix = if matches!(kind,Some(BindingKind::DepthTexture2d|BindingKind::DepthTexture2dArray|BindingKind::DepthTextureCube|BindingKind::DepthTextureCubeArray)) { 'd' } else { 't' };
                        let _ = write!(source, "float({prefix}{texture}.get_num_mip_levels())");
                    } else { match kind {
                        Some(BindingKind::ColorTexture2dMsArray(_))=>{let _=write!(source,"float3(t{texture}.get_width(),t{texture}.get_height(),t{texture}.get_array_size())");}
                        Some(BindingKind::DepthTexture2dMsArray(_))=>{let _=write!(source,"float3(d{texture}.get_width(),d{texture}.get_height(),d{texture}.get_array_size())");}
                        Some(BindingKind::ColorTexture2dMs(_))=>{let _=write!(source,"float2(t{texture}.get_width(),t{texture}.get_height())");}
                        Some(BindingKind::DepthTexture2dMs(_))=>{let _=write!(source,"float2(d{texture}.get_width(),d{texture}.get_height())");}
                        Some(BindingKind::ColorTexture1d) => { let _ = write!(source, "float(t{texture}.get_width())"); }
                        Some(BindingKind::ColorTexture1dArray) => { let _ = write!(source, "float2(t{texture}.get_width(), t{texture}.get_array_size())"); }
                        Some(BindingKind::ColorTexture3d) => { let _ = write!(source, "float3(t{texture}.get_width({mip}u), t{texture}.get_height({mip}u), t{texture}.get_depth({mip}u))"); }
                        Some(BindingKind::ColorTexture2dArray) => { let _ = write!(source, "float3(t{texture}.get_width({mip}u), t{texture}.get_height({mip}u), t{texture}.get_array_size())"); }
                        Some(BindingKind::DepthTexture2dArray|BindingKind::DepthTextureCubeArray)=>{let _=write!(source,"float3(d{texture}.get_width({mip}u),d{texture}.get_height({mip}u),d{texture}.get_array_size())");}
                        Some(BindingKind::ColorTextureCube) => { let _ = write!(source, "float2(t{texture}.get_width({mip}u))"); }
                        Some(BindingKind::ColorTextureCubeArray) => { let _ = write!(source, "float3(t{texture}.get_width({mip}u), t{texture}.get_width({mip}u), t{texture}.get_array_size())"); }
                        Some(BindingKind::DepthTexture2d|BindingKind::DepthTextureCube) => { let _ = write!(source, "float2(d{texture}.get_width({mip}u), d{texture}.get_height({mip}u))"); }
                        _ => { let _ = write!(source, "float2(t{texture}.get_width({mip}u), t{texture}.get_height({mip}u))"); }
                    }}
                }
                Op::Fetch3 { texture, coordinate: [x,y,z], mip, sample } => {
                    let volume = self.bindings[usize::from(texture)] == Some(BindingKind::ColorTexture3d);
                    let prefix=if matches!(self.bindings[usize::from(texture)],Some(BindingKind::DepthTexture2dArray|BindingKind::DepthTexture2dMsArray(_))){'d'}else{'t'};
                    let _ = write!(source, "{prefix}{texture}.read(uint{}(", if volume { 3 } else { 2 });
                    metal_bounded_uint(source, x);
                    source.push_str(", ");
                    metal_bounded_uint(source, y);
                    if volume { source.push_str(", "); } else { source.push_str("), "); }
                    metal_bounded_uint(source, z);
                    if volume { source.push(')'); }
                    source.push_str(", ");metal_bounded_uint(source,sample.unwrap_or(ArrayLayer::Fixed(mip)));source.push(')');
                }
                Op::Fetch2d { texture, x, y, mip,sample } => {
                    let prefix=if matches!(self.bindings[usize::from(texture)],Some(BindingKind::DepthTexture2d|BindingKind::DepthTexture2dMs(_))){'d'}else{'t'};
                    let _ = write!(source, "{prefix}{texture}.read(uint2(");
                    metal_bounded_uint(source, x);
                    source.push_str(", ");
                    metal_bounded_uint(source, y);
                    source.push_str("), ");
                    metal_bounded_uint(source,sample.unwrap_or(ArrayLayer::Fixed(mip)));
                    source.push(')');
                }
                Op::ArraySample { texture, sampler, uv, layer, lod, grad } => {
                    let _ = write!(source, "t{texture}.sample(s{sampler}, n{uv}, ");
                    metal_bounded_uint(source, layer);
                    if let Some((dx,dy))=grad { let gradient=if self.bindings[usize::from(texture)]==Some(BindingKind::ColorTextureCubeArray) { "gradientcube" } else {"gradient2d"}; let _=write!(source,", {gradient}(n{dx},n{dy})"); }
                    else if let Some(lod) = lod { let _ = write!(source, ", level(n{lod})"); }
                    source.push(')');
                }
                Op::DepthCubeSample{texture,sampler,direction,layer,reference,level_zero}=>{
                    let method=if reference.is_some(){"sample_compare"}else{"sample"};let _=write!(source,"d{texture}.{method}(s{sampler}, n{direction}");
                    if let Some(layer)=layer{source.push_str(", ");metal_bounded_uint(source,layer);}
                    if let Some(reference)=reference{let _=write!(source,", n{reference}");}
                    if level_zero{source.push_str(", level(0.0f)");}source.push(')');
                }
                Op::DepthArrayGather{texture,sampler,uv,layer,reference}=>{
                    let _=write!(source,"d{texture}.gather_compare(s{sampler}, n{uv}, ");metal_bounded_uint(source,layer);let _=write!(source,", n{reference})");
                }
                Op::DepthArraySample{texture,sampler,uv,layer,reference,level_zero}=>{
                    let method=if reference.is_some(){"sample_compare"}else{"sample"};let _=write!(source,"d{texture}.{method}(s{sampler}, n{uv}, ");metal_bounded_uint(source,layer);
                    if let Some(reference)=reference{let _=write!(source,", n{reference}");}
                    if level_zero{source.push_str(", level(0.0f)");}source.push(')');
                }
                Op::ColorGather {texture,sampler,uv,component,layer} => {
                    let channel=["x","y","z","w"][usize::from(component)];
                    if node.kind==ValueKind::Scalar{source.push_str("dot(");}
                    let _=write!(source,"t{texture}.gather(s{sampler}, n{uv}");
                    if let Some(layer)=layer{source.push_str(", ");metal_bounded_uint(source,layer);}
                    let _=write!(source,", int2(0), component::{channel})");
                    if node.kind==ValueKind::Scalar{source.push_str(", float4(0.25f))");}
                }
                Op::DepthGather { texture, sampler, uv, reference } => {
                    if node.kind==ValueKind::Scalar {let _=write!(source,"dot(d{texture}.gather_compare(s{sampler}, n{uv}, n{reference}), float4(0.25f))");}
                    else {let _=write!(source,"d{texture}.gather_compare(s{sampler}, n{uv}, n{reference})");}
                }
                Op::DepthValue { texture, sampler, uv, level_zero } => {
                    let _ = write!(source, "d{texture}.sample(s{sampler}, n{uv}");
                    if level_zero { source.push_str(", level(0.0f)"); }
                    source.push(')');
                }
                Op::DepthSample { texture, sampler, uv, reference, level_zero } => {
                    let _ = write!(source, "d{texture}.sample_compare(s{sampler}, n{uv}, n{reference}");
                    if level_zero { source.push_str(", level(0.0f)"); }
                    source.push(')');
                }
                Op::Uniform(binding) => { let _ = write!(source, "u{binding}"); }
                Op::MatrixTransform { matrix, value } => { let _ = write!(source, "u{matrix} * n{value}"); }
                Op::PaletteLoad { binding, index } => {
                    let _ = write!(source, "u{binding}.values[");
                    metal_bounded_uint(source, index);
                    source.push(']');
                }
                Op::PaletteTransform { matrix, index, value } => {
                    let _ = write!(source, "u{matrix}.matrices[");
                    metal_bounded_uint(source, index);
                    let _ = write!(source, "] * n{value}");
                }
            }
            source.push_str(";\n");
        }
    }

    /// Compile a bounded one-dimensional element map: one vec4 input at
    /// location zero is the current source element, and the returned vec4 is
    /// the corresponding destination element. No arbitrary indexing, external
    /// pointers or graph resource bindings are accepted in this subset.
    pub fn compute_map(&self, output: Expr<Float4>, workgroup_size: u32) -> Result<ComputeMapShader, GpuError> {
        self.compute_element_map(output, workgroup_size, 1)
    }

    /// Zip two corresponding owned vec4 streams. Both input and output indices
    /// are the same checked invocation index, not user-controlled pointers.
    pub fn compute_zip_map(&self, output: Expr<Float4>, workgroup_size: u32) -> Result<ComputeMapShader, GpuError> {
        self.compute_element_map(output, workgroup_size, 2)
    }

    /// Compact native scalar/vector stream transform, preserving element type.
    /// Supports Float, Float2 and padded Float3 in addition to Float4.
    pub fn compute_typed_map<T:Value>(&self,output:Expr<T>,workgroup_size:u32)->Result<ComputeMapShader,GpuError>{self.compute_element_map(output,workgroup_size,1)}
    pub fn compute_typed_zip_map<T:Value>(&self,output:Expr<T>,workgroup_size:u32)->Result<ComputeMapShader,GpuError>{self.compute_element_map(output,workgroup_size,2)}
    /// Explicitly compose/extract channels between independently typed owned
    /// streams, always at the same element index and bounded logical count.
    pub fn compute_stream_map<T:Value>(&self,output:Expr<T>,workgroup_size:u32)->Result<ComputeMapShader,GpuError>{self.compute_element_channels(output,workgroup_size,1)}
    pub fn compute_stream_zip<T:Value>(&self,output:Expr<T>,workgroup_size:u32)->Result<ComputeMapShader,GpuError>{self.compute_element_channels(output,workgroup_size,2)}
    fn compute_element_map<T:Value>(&self,output:Expr<T>,workgroup_size:u32,source_count:u8)->Result<ComputeMapShader,GpuError>{
        if self.inputs[..usize::from(source_count)].iter().any(|input|input.is_none_or(|index|self.nodes[index].kind!=T::KIND)){return Err(GpuError::InvalidDescriptor("typed map requires matching element kinds"));}
        self.compute_element_channels(output,workgroup_size,source_count)
    }
    fn compute_element_channels<T:Value>(&self, output: Expr<T>, workgroup_size: u32, source_count: u8) -> Result<ComputeMapShader, GpuError> {
        self.validate_fragment_inputs()?;
        let output = self.get(output)?;
        if !(1..=128).contains(&workgroup_size)
            || self.inputs[..usize::from(source_count)].iter().any(Option::is_none)
            || self.inputs[usize::from(source_count)..].iter().any(Option::is_some)
            || self.input_interpolation.iter().any(|mode| *mode != Interpolation::Perspective)
            || self.uses_fragment_builtins() || self.bindings.iter().any(Option::is_some) {
            return Err(GpuError::InvalidDescriptor("compute map requires matching typed inputs, no extra resource bindings and workgroup 1..128"));
        }
        if self.nodes.iter().any(|node| matches!(node.op, Op::Derivative(..))) {
            return Err(GpuError::InvalidDescriptor("screen-space derivatives require fragment stage"));
        }
        let mut metal = String::from("#include <metal_stdlib>\nusing namespace metal;\n");
        let source_kind=self.nodes[self.inputs[0].ok_or(GpuError::InvalidDescriptor("missing compute source"))?].kind;
        let second_kind=if source_count==2{Some(self.nodes[self.inputs[1].ok_or(GpuError::InvalidDescriptor("missing compute second source"))?].kind)}else{None};
        let element=T::KIND.msl();let source=source_kind.msl();
        let _=write!(metal,"kernel void gpu_compute(device const {source}* source [[buffer(0)]], device {element}* destination [[buffer(1)]], constant uint& count [[buffer(2)]], ");
        if let Some(second)=second_kind {let _=write!(metal,"device const {}* second [[buffer(3)]], ",second.msl());}
        metal.push_str("uint gid [[thread_position_in_grid]]) {\n  if (gid >= count) return;\n");
        self.emit_metal_nodes(&mut metal, true, false);
        let _ = writeln!(metal, "  destination[gid] = n{output};\n}}");
        Ok(ComputeMapShader { spirv: self.emit_compute_spirv(output,workgroup_size,source_kind,T::KIND,second_kind)?,metal,workgroup_size,source_count,element_kind:T::KIND,source_kind,second_kind })
    }

    fn emit_compute_nodes(&self, globals: &mut Vec<u32>, body: &mut Vec<u32>, alloc: &mut impl FnMut() -> u32, context: ComputeNodeContext) -> Result<(), GpuError> {
        let id = |index: usize| context.id_base + index as u32;
        for (index, node) in self.nodes.iter().enumerate() {
            let ty = node.kind.spirv_type();
            let value = id(index);
            match node.op {
                Op::Constant(components) => {
                    if node.kind == ValueKind::Scalar { inst(globals, 43, &[1, value, components[0].to_bits()]); }
                    else {
                        let mut operands = vec![ty, value];
                        for component in &components[..node.kind.lanes()] {
                            let component_id = alloc();
                            inst(globals, 43, &[1, component_id, component.to_bits()]);
                            operands.push(component_id);
                        }
                        inst(globals, 44, &operands);
                    }
                }
                Op::Input(location) if usize::from(location) < context.inputs.len() => match context.inputs[usize::from(location)] {
                    ComputeInput::Buffer(pointer) => inst(body, 61, &[ty, value, pointer]),
                    ComputeInput::Color(color) => { match node.kind {ValueKind::Scalar=>inst(body,81,&[ty,value,color,0]),ValueKind::Vec2=>inst(body,79,&[ty,value,color,color,0,1]),ValueKind::Vec3=>inst(body,79,&[ty,value,color,color,0,1,2]),_=>inst(body,83,&[ty,value,color])} },
                    ComputeInput::Absent => return Err(GpuError::InvalidDescriptor("unavailable compute input")),
                },
                Op::Binary(op, a, b) => inst(body, op.opcode(), &[ty, value, id(a), id(b)]),
                Op::Scale(a, b) => inst(body, if node.kind == ValueKind::Scalar { 133 } else { 142 }, &[ty, value, id(a), id(b)]),
                Op::Dot(a, b) => inst(body, 148, &[ty, value, id(a), id(b)]),
                Op::Normalize(a) => inst(body, 12, &[ty, value, context.ext, 69, id(a)]),
                Op::Cross(a, b) => inst(body, 12, &[ty, value, context.ext, 68, id(a), id(b)]),
                Op::Reflect(a, b) => inst(body, 12, &[ty, value, context.ext, 71, id(a), id(b)]),
                Op::Select(comparison, a, b, yes, no) => {
                    let condition = alloc();
                    inst(body, comparison.spirv(), &[context.bool_types[0], condition, id(a), id(b)]);
                    // SPIR-V 1.0 vector OpSelect requires a per-component bool vector.
                    let condition = if node.kind.lanes() == 1 { condition } else {
                        let vector = alloc();
                        let mut operands = [condition; 6];
                        operands[0] = context.bool_types[node.kind.lanes() - 1];
                        operands[1] = vector;
                        inst(body, 80, &operands[..2 + node.kind.lanes()]);
                        vector
                    };
                    inst(body, 169, &[ty, value, condition, id(yes), id(no)]);
                }
                Op::SelectComponents(comparison,a,b,yes,no)=>{
                    let condition=alloc();
                    inst(body,comparison.spirv(),&[context.bool_types[node.kind.lanes()-1],condition,id(a),id(b)]);
                    inst(body,169,&[ty,value,condition,id(yes),id(no)]);
                }
                Op::Clamp(a, b, c) => inst(body, 12, &[ty, value, context.ext, 43, id(a), id(b), id(c)]),
                Op::Mix(a, b, c) => inst(body, 12, &[ty, value, context.ext, 46, id(a), id(b), id(c)]),
                Op::Pow(a, b) => inst(body, 12, &[ty, value, context.ext, 26, id(a), id(b)]),
                Op::MathUnary(function, a) => inst(body, 12, &[ty, value, context.ext, function.instruction(), id(a)]),
                Op::MathBinary(function, a, b) => inst(body, 12, &[ty, value, context.ext, function.instruction(), id(a), id(b)]),
                Op::SmoothStep(a, b, c) => inst(body, 12, &[ty, value, context.ext, 49, id(a), id(b), id(c)]),
                Op::Length(a) => inst(body, 12, &[ty, value, context.ext, 66, id(a)]),
                Op::Distance(a,b) => inst(body, 12, &[ty, value, context.ext, 67, id(a), id(b)]),
                Op::FaceForward(a,b,c) => inst(body, 12, &[ty, value, context.ext, 70, id(a), id(b), id(c)]),
                Op::Fma(a,b,c) => inst(body, 12, &[ty, value, context.ext, 50, id(a), id(b), id(c)]),
                Op::Refract(a, b, c) => inst(body, 12, &[ty, value, context.ext, 72, id(a), id(b), id(c)]),
                Op::Compose2(a, b) => inst(body, 80, &[ty, value, id(a), id(b)]),
                Op::Compose3(a, b, c) => inst(body, 80, &[ty, value, id(a), id(b), id(c)]),
                Op::Compose4(a, b) => inst(body, 80, &[ty, value, id(a), id(b)]),
                Op::Compose4Scalars(a,b,c,d) => inst(body, 80, &[ty, value, id(a), id(b), id(c), id(d)]),
                Op::Splat(a) => {
                    let mut operands = [id(a); 6]; operands[0] = ty; operands[1] = value;
                    inst(body, 80, &operands[..2 + node.kind.lanes()]);
                }
                Op::Negate(a) => inst(body, 127, &[ty, value, id(a)]),
                Op::Swizzle(a, channels) => {
                    let mut operands = [0u32; 8]; operands[..4].copy_from_slice(&[ty, value, id(a), id(a)]);
                    for (slot, channel) in channels[..node.kind.lanes()].iter().enumerate() { operands[4 + slot] = u32::from(*channel); }
                    inst(body, 79, &operands[..4 + node.kind.lanes()]);
                }
                Op::Xyz(a) => inst(body, 79, &[ty, value, id(a), id(a), 0, 1, 2]),
                Op::Extract(a, component) => inst(body, 81, &[ty, value, id(a), u32::from(component)]),
                _ => return Err(GpuError::InvalidDescriptor("unsupported node in compute element map")),
            }
        }
        Ok(())
    }

    /// Compile an ordinary color-image transformation. Each invocation reads and
    /// writes its own coordinate only; no resource indexing, extra bindings or
    /// externally supplied shader source.
    pub fn compute_image_map(&self, output: Expr<Float4>) -> Result<ComputeImageMapShader, GpuError> { self.compute_image_map_inner(output, 1, crate::TextureFormat::Rgba8Unorm,crate::TextureFormat::Rgba8Unorm,None) }

    /// Combine two same-coordinate RGBA8 colors, for ordinary material compositing.
    pub fn compute_image_zip_map(&self, output: Expr<Float4>) -> Result<ComputeImageMapShader, GpuError> { self.compute_image_map_inner(output, 2, crate::TextureFormat::Rgba8Unorm,crate::TextureFormat::Rgba8Unorm,Some(crate::TextureFormat::Rgba8Unorm)) }

    /// Bounded same-coordinate HDR and normalized RGBA image map.
    pub fn compute_image_map_with_format(&self,output:Expr<Float4>,format:crate::TextureFormat) -> Result<ComputeImageMapShader,GpuError> { self.compute_image_map_inner(output,1,format,format,None) }
    pub fn compute_image_zip_map_with_format(&self,output:Expr<Float4>,format:crate::TextureFormat) -> Result<ComputeImageMapShader,GpuError> { self.compute_image_map_inner(output,2,format,format,Some(format)) }

    /// Explicit owned same-coordinate conversion, e.g. HDR tone map into RGBA8.
    pub fn compute_image_map_convert(&self,output:Expr<Float4>,source:crate::TextureFormat,destination:crate::TextureFormat) -> Result<ComputeImageMapShader,GpuError> { self.compute_image_map_inner(output,1,source,destination,None) }
    pub fn compute_image_zip_map_convert(&self,output:Expr<Float4>,source:crate::TextureFormat,destination:crate::TextureFormat) -> Result<ComputeImageMapShader,GpuError> { self.compute_image_map_inner(output,2,source,destination,Some(source)) }

    /// Two independent exact source color formats, e.g. an HDR image and UNORM mask.
    pub fn compute_image_zip_map_formats(&self,output:Expr<Float4>,sources:[crate::TextureFormat;2],destination:crate::TextureFormat) -> Result<ComputeImageMapShader,GpuError> { self.compute_image_map_inner(output,2,sources[0],destination,Some(sources[1])) }

    fn compute_image_map_inner(&self,output:Expr<Float4>,source_count:u8,source_format:crate::TextureFormat,format:crate::TextureFormat,second_format:Option<crate::TextureFormat>)->Result<ComputeImageMapShader,GpuError>{
        if [Some(source_format),Some(format),second_format].into_iter().flatten().any(|format|format.storage_channels()!=4){return Err(GpuError::InvalidDescriptor("RGBA image maps require four-channel storage formats"));}
        self.compute_image_preserve_channels(self.get(output)?,source_count,source_format,format,second_format,4)
    }

    /// Same-coordinate scalar R32Float image transform for ordinary height,
    /// mask and related graphics channels. Only the red component is read.
    pub fn compute_scalar_image_map(&self,output:Expr<Float>)->Result<ComputeImageMapShader,GpuError>{
        self.compute_image_preserve_channels(self.get(output)?,1,crate::TextureFormat::R32Float,crate::TextureFormat::R32Float,None,1)
    }
    pub fn compute_scalar_image_zip_map(&self,output:Expr<Float>)->Result<ComputeImageMapShader,GpuError>{
        self.compute_image_preserve_channels(self.get(output)?,2,crate::TextureFormat::R32Float,crate::TextureFormat::R32Float,Some(crate::TextureFormat::R32Float),1)
    }

    /// Same-coordinate scalar image conversion or two-source combination.
    pub fn compute_scalar_image_map_convert(&self,output:Expr<Float>,source:crate::TextureFormat,destination:crate::TextureFormat)->Result<ComputeImageMapShader,GpuError>{
        self.compute_image_preserve_channels(self.get(output)?,1,source,destination,None,1)
    }
    pub fn compute_scalar_image_zip_map_formats(&self,output:Expr<Float>,sources:[crate::TextureFormat;2],destination:crate::TextureFormat)->Result<ComputeImageMapShader,GpuError>{
        self.compute_image_preserve_channels(self.get(output)?,2,sources[0],destination,Some(sources[1]),1)
    }

    /// Same-coordinate two-channel image maps, e.g. normal-map XY and UV fields.
    pub fn compute_vec2_image_map_convert(&self,output:Expr<Float2>,source:crate::TextureFormat,destination:crate::TextureFormat)->Result<ComputeImageMapShader,GpuError>{
        self.compute_image_preserve_channels(self.get(output)?,1,source,destination,None,2)
    }
    pub fn compute_vec2_image_zip_map_formats(&self,output:Expr<Float2>,sources:[crate::TextureFormat;2],destination:crate::TextureFormat)->Result<ComputeImageMapShader,GpuError>{
        self.compute_image_preserve_channels(self.get(output)?,2,sources[0],destination,Some(sources[1]),2)
    }

    /// Explicit channel composition: source and destination channel counts may differ.
    /// Graph input 0 must match the source format, and output must match destination.
    pub fn compute_image_channel_map<T:Value>(&self,output:Expr<T>,source:crate::TextureFormat,destination:crate::TextureFormat)->Result<ComputeImageMapShader,GpuError>{
        self.compute_image_inner(self.get(output)?,1,source,destination,None,T::KIND as u8)
    }
    /// Independently typed source images, e.g. an RGB material with a scalar mask.
    /// Both sources and destination are separately validated and use exact formats.
    pub fn compute_image_channel_zip<T:Value>(&self,output:Expr<T>,sources:[crate::TextureFormat;2],destination:crate::TextureFormat)->Result<ComputeImageMapShader,GpuError>{
        self.compute_image_inner(self.get(output)?,2,sources[0],destination,Some(sources[1]),T::KIND as u8)
    }

    fn compute_image_preserve_channels(&self,output:usize,source_count:u8,source_format:crate::TextureFormat,format:crate::TextureFormat,second_format:Option<crate::TextureFormat>,channels:u8)->Result<ComputeImageMapShader,GpuError>{
        if [Some(source_format),Some(format),second_format].into_iter().flatten().any(|format|format.storage_channels()!=channels){return Err(GpuError::InvalidDescriptor("image format does not match graph channel count"));}
        self.compute_image_inner(output,source_count,source_format,format,second_format,channels)
    }
    fn compute_image_inner(&self,output:usize,source_count:u8,source_format:crate::TextureFormat,format:crate::TextureFormat,second_format:Option<crate::TextureFormat>,channels:u8)->Result<ComputeImageMapShader,GpuError>{
        if !format.supports_graph_storage() || format.storage_channels()!=channels || !source_format.supports_graph_storage() || second_format.is_some_and(|f| !f.supports_graph_storage()) {return Err(GpuError::InvalidDescriptor("image format does not match graph output or is unsupported"));}
        let image_code=|format| match format { crate::TextureFormat::Rgba8Unorm=>Ok(4),crate::TextureFormat::Rgba8Snorm=>Ok(5),crate::TextureFormat::Rgba16Float=>Ok(2),crate::TextureFormat::Rgba32Float=>Ok(1),crate::TextureFormat::R32Float=>Ok(3),crate::TextureFormat::R16Float=>Ok(9),crate::TextureFormat::Rgba16Unorm=>Ok(10),crate::TextureFormat::R16Unorm=>Ok(14),crate::TextureFormat::R8Unorm=>Ok(15),crate::TextureFormat::Rgba16Snorm=>Ok(16),crate::TextureFormat::R16Snorm=>Ok(19),crate::TextureFormat::R8Snorm=>Ok(20),crate::TextureFormat::Rg32Float=>Ok(6),crate::TextureFormat::Rg16Float=>Ok(7),crate::TextureFormat::Rg16Unorm=>Ok(12),crate::TextureFormat::Rg8Unorm=>Ok(13),crate::TextureFormat::Rg16Snorm=>Ok(17),crate::TextureFormat::Rg8Snorm=>Ok(18),crate::TextureFormat::Rg11b10Float=>Ok(8),crate::TextureFormat::Rgb10a2Unorm=>Ok(11),_=>Err(GpuError::InvalidDescriptor("unsupported typed source format")) };
        let source_image_format=image_code(source_format)?;
        let second_image_format=second_format.map(image_code).transpose()?;
        let image_format=image_code(format)?;
        let (minimum,maximum,min_literal,max_literal)=match format {
            crate::TextureFormat::Rgba8Unorm | crate::TextureFormat::Rgba16Unorm | crate::TextureFormat::R8Unorm | crate::TextureFormat::R16Unorm | crate::TextureFormat::Rg8Unorm | crate::TextureFormat::Rg16Unorm | crate::TextureFormat::Rgb10a2Unorm => (0.0,1.0,"0.0f","1.0f"),
            crate::TextureFormat::Rgba8Snorm | crate::TextureFormat::Rgba16Snorm | crate::TextureFormat::R8Snorm | crate::TextureFormat::R16Snorm | crate::TextureFormat::Rg8Snorm | crate::TextureFormat::Rg16Snorm => (-1.0,1.0,"-1.0f","1.0f"),
            crate::TextureFormat::Rgba16Float | crate::TextureFormat::R16Float | crate::TextureFormat::Rg16Float => (-65504.0,65504.0,"-65504.0f","65504.0f"),
            crate::TextureFormat::Rgba32Float | crate::TextureFormat::R32Float | crate::TextureFormat::Rg32Float => (-f32::MAX,f32::MAX,"-3.402823466e38f","3.402823466e38f"),
            // Packed positive-only R11G11B10 uses one lower B limit in the vector output.
            crate::TextureFormat::Rg11b10Float => (0.0,65024.0,"0.0f","65024.0f"),
            _ => return Err(GpuError::InvalidDescriptor("unsupported typed storage image format")),
        };
        self.validate_fragment_inputs()?;
        let source_channels=[source_format.storage_channels(),second_format.map_or(0,crate::TextureFormat::storage_channels)];
        if self.inputs[..usize::from(source_count)].iter().enumerate().any(|(i,input)| input.is_none_or(|index| self.nodes[index].kind as u8 != source_channels[i]))
            || self.inputs[usize::from(source_count)..].iter().any(Option::is_some) || self.input_interpolation.iter().any(|mode| *mode != Interpolation::Perspective) || self.uses_fragment_builtins() || self.bindings.iter().any(Option::is_some)
            || self.nodes.iter().any(|node| matches!(node.op, Op::Derivative(..))) {
            return Err(GpuError::InvalidDescriptor("image map requires specified typed color inputs, no external bindings or derivatives"));
        }
        let mut metal = String::from("#include <metal_stdlib>\nusing namespace metal;\n");
        metal.push_str("struct Bounds {uint4 origins;uint4 extra;};\nkernel void gpu_compute(texture2d<float, access::read> source [[texture(0)]], texture2d<float, access::write> destination [[texture(1)]], ");
        if source_count == 2 { metal.push_str("texture2d<float, access::read> second [[texture(2)]], "); }
        metal.push_str("constant Bounds& bounds [[buffer(0)]], uint2 local [[thread_position_in_grid]]) {\n  if (local.x >= bounds.extra.z || local.y >= bounds.extra.w) return;\n  uint2 src_gid = local + bounds.origins.xy;\n  uint2 gid = local + bounds.origins.zw;\n  if (src_gid.x >= source.get_width() || src_gid.y >= source.get_height() || gid.x >= destination.get_width() || gid.y >= destination.get_height()) return;\n");
        if source_count == 2 { metal.push_str("  uint2 second_gid = local + bounds.extra.xy;\n  if (second_gid.x >= second.get_width() || second_gid.y >= second.get_height()) return;\n"); }
        self.emit_metal_nodes(&mut metal, false, true);
        if channels==1 {let _=writeln!(metal,"  float finite = isnan(n{output}) ? 0.0f : n{output};\n  destination.write(float4(clamp(finite, {min_literal}, {max_literal}), 0.0f, 0.0f, 0.0f), gid);\n}}");}
        else if channels==2 {let _=writeln!(metal,"  float2 finite = select(n{output}, float2(0.0f), isnan(n{output}));\n  destination.write(float4(clamp(finite, float2({min_literal}), float2({max_literal})), 0.0f, 0.0f), gid);\n}}");}
        else if channels==3 {let _=writeln!(metal,"  float3 finite = select(n{output}, float3(0.0f), isnan(n{output}));\n  destination.write(float4(clamp(finite, float3(0.0f), float3(65024.0f, 65024.0f, 64512.0f)), 0.0f), gid);\n}}");}
        else {let _ = writeln!(metal, "  float4 finite = select(n{output}, float4(0.0f), isnan(n{output}));\n  destination.write(clamp(finite, float4({min_literal}), float4({max_literal})), gid);\n}}");}
        Ok(ComputeImageMapShader { spirv: self.emit_compute_image_spirv(output, source_count == 2,[source_image_format,image_format],second_image_format,minimum,maximum,channels)?, metal, source_count,format,source_format,second_format })
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_compute_image_spirv(&self, output: usize, zip: bool,image_formats:[u32;2],second_format:Option<u32>,minimum:f32,maximum:f32,channels:u8) -> Result<Vec<u32>, GpuError> {
        const UINT: u32 = 7; const BOOL: u32 = 9; const GID: u32 = 11; const UINT2: u32 = 12;
        const IMAGE: u32 = 13; const IMAGE_PTR: u32 = 14; const SRC: u32 = 15; const DST: u32 = 16;
        const SRC_IMAGE: u32 = 17; const DST_IMAGE: u32 = 18; const EXT: u32 = 19; const MAIN: u32 = 20;
        const ENTRY: u32 = 21; const GID_VALUE: u32 = 22; const COORD: u32 = 23;
        const SRC_SIZE: u32 = 24; const DST_SIZE: u32 = 25; const BOOL2: u32 = 26; const SRC_WITHIN: u32 = 27;
        const DST_WITHIN: u32 = 28; const SRC_ALL: u32 = 29; const DST_ALL: u32 = 30; const VALID: u32 = 31;
        const THEN: u32 = 32; const MERGE: u32 = 33; const INPUT_COLOR: u32 = 34;
        let id = |index: usize| 35 + index as u32;
        let mut next = id(self.nodes.len());
        let mut alloc = || { let current = next; next += 1; current };
        let mut annotations = Vec::new(); let mut globals = Vec::new(); let mut body = Vec::new();
        let second = if zip { Some((alloc(), alloc(), alloc(), alloc(), alloc(), alloc(), alloc())) } else { None };
        let region_vec=alloc();let region_block=alloc();let region_ptr=alloc();let region_value_ptr=alloc();let region_var=alloc();let region_zero=alloc();let region_one=alloc();let region_loaded_ptr=alloc();let second_loaded_ptr=alloc();let region=alloc();let extra=alloc();let local=alloc();let origin=alloc();let destination_origin=alloc();let second_origin=alloc();let source_coord=alloc();let second_coord=alloc();let region_size=alloc();let local_valid=alloc();let region_valid=alloc();let region_and=alloc();
        let (dest_image_type,dest_image_ptr)=if image_formats[0]==image_formats[1] { (IMAGE,IMAGE_PTR) } else { (alloc(),alloc()) };
        let (second_image_type,second_image_ptr)=match second_format { None=>(IMAGE,IMAGE_PTR),Some(format) if format==image_formats[0]=>(IMAGE,IMAGE_PTR),Some(format) if format==image_formats[1]=>(dest_image_type,dest_image_ptr),Some(_)=>(alloc(),alloc()) };
        inst(&mut annotations,71,&[region_block,2]);inst(&mut annotations,72,&[region_block,0,35,0]);inst(&mut annotations,72,&[region_block,1,35,16]);
        inst(&mut annotations,71,&[region_var,34,0]);inst(&mut annotations,71,&[region_var,33,if zip{3}else{2}]);
        inst(&mut annotations, 71, &[GID, 11, 28]);
        for (binding, variable) in [SRC, DST].into_iter().enumerate() {
            inst(&mut annotations, 71, &[variable, 34, 0]);
            inst(&mut annotations, 71, &[variable, 33, binding as u32]);
        }
        inst(&mut annotations, 71, &[SRC, 24]); // NonWritable
        inst(&mut annotations, 71, &[DST, 25]); // NonReadable
        if let Some((variable, _, _, _, _, _, _)) = second {
            inst(&mut annotations, 71, &[variable, 34, 0]); inst(&mut annotations, 71, &[variable, 33, 2]);
            inst(&mut annotations, 71, &[variable, 24]);
        }
        inst(&mut globals, 22, &[1, 32]);
        for lanes in 2..=4 { inst(&mut globals, 23, &[lanes, 1, lanes]); }
        inst(&mut globals, 19, &[5]); inst(&mut globals, 33, &[6, 5]);
        inst(&mut globals, 21, &[UINT, 32, 0]); inst(&mut globals, 23, &[8, UINT, 3]);
        inst(&mut globals, 20, &[BOOL]); inst(&mut globals, 23, &[BOOL2, BOOL, 2]);
        // Avoid duplicate bool vector types even if the graph has vector select.
        let mut bool_types = [BOOL, BOOL2, 0, 0];
        for node in &self.nodes {
            let lanes = node.kind.lanes();
            if matches!(node.op, Op::Select(..)|Op::SelectComponents(..)) && lanes > 2 && bool_types[lanes - 1] == 0 {
                bool_types[lanes - 1] = alloc();
                inst(&mut globals, 23, &[bool_types[lanes - 1], BOOL, lanes as u32]);
            }
        }
        if bool_types[3] == 0 { bool_types[3] = alloc(); inst(&mut globals, 23, &[bool_types[3], BOOL, 4]); }
        if channels==3 && bool_types[2]==0 { bool_types[2]=alloc();inst(&mut globals,23,&[bool_types[2],BOOL,3]); }
        inst(&mut globals, 32, &[10, 1, 8]); inst(&mut globals, 59, &[10, GID, 1]);
        inst(&mut globals,23,&[region_vec,UINT,4]);inst(&mut globals,30,&[region_block,region_vec,region_vec]);inst(&mut globals,32,&[region_ptr,2,region_block]);inst(&mut globals,32,&[region_value_ptr,2,region_vec]);inst(&mut globals,59,&[region_ptr,region_var,2]);inst(&mut globals,43,&[UINT,region_zero,0]);inst(&mut globals,43,&[UINT,region_one,1]);
        inst(&mut globals, 23, &[UINT2, UINT, 2]);
        inst(&mut globals, 25, &[IMAGE, 1, 1, 0, 0, 0, 2, image_formats[0]]); // exact source format
        inst(&mut globals, 32, &[IMAGE_PTR, 0, IMAGE]);
        if dest_image_type!=IMAGE { inst(&mut globals,25,&[dest_image_type,1,1,0,0,0,2,image_formats[1]]);inst(&mut globals,32,&[dest_image_ptr,0,dest_image_type]); }
        if second_image_type!=IMAGE && second_image_type!=dest_image_type { inst(&mut globals,25,&[second_image_type,1,1,0,0,0,2,second_format.ok_or(GpuError::InvalidDescriptor("missing second source image format"))?]);inst(&mut globals,32,&[second_image_ptr,0,second_image_type]); }
        inst(&mut globals, 59, &[IMAGE_PTR, SRC, 0]); inst(&mut globals, 59, &[dest_image_ptr, DST, 0]);
        if let Some((variable, _, _, _, _, _, _)) = second { inst(&mut globals, 59, &[second_image_ptr, variable, 0]); }
        self.emit_compute_nodes(&mut globals, &mut body, &mut alloc, ComputeNodeContext { id_base: 35, ext: EXT, bool_types,
            inputs: [ComputeInput::Color(INPUT_COLOR), second.map_or(ComputeInput::Absent, |s| ComputeInput::Color(s.6))] })?;
        let zero = alloc(); let lo = alloc(); let hi = alloc(); let zeros = alloc(); let lows=alloc(); let highs=alloc();
        inst(&mut globals,43,&[1,zero,0]); inst(&mut globals,43,&[1,lo,minimum.to_bits()]); inst(&mut globals,43,&[1,hi,maximum.to_bits()]);
        inst(&mut globals,44,&[4,zeros,zero,zero,zero,zero]); inst(&mut globals,44,&[4,lows,lo,lo,lo,lo]); inst(&mut globals,44,&[4,highs,hi,hi,hi,hi]);
        let nan=alloc();let finite=alloc();let clamped=alloc();
        let written=if channels==1 {
            inst(&mut body,156,&[BOOL,nan,id(output)]);
            inst(&mut body,169,&[1,finite,nan,zero,id(output)]);
            inst(&mut body,12,&[1,clamped,EXT,43,finite,lo,hi]);
            let rgba=alloc();inst(&mut body,80,&[4,rgba,clamped,zero,zero,zero]);rgba
        }else if channels==2 {
            let zeros=alloc();let lows=alloc();let highs=alloc();
            inst(&mut globals,44,&[2,zeros,zero,zero]);inst(&mut globals,44,&[2,lows,lo,lo]);inst(&mut globals,44,&[2,highs,hi,hi]);
            inst(&mut body,156,&[BOOL2,nan,id(output)]);inst(&mut body,169,&[2,finite,nan,zeros,id(output)]);inst(&mut body,12,&[2,clamped,EXT,43,finite,lows,highs]);
            let rgba=alloc();inst(&mut body,80,&[4,rgba,clamped,zero,zero]);rgba
        }else if channels==3 {
            let zeros=alloc();let lows=alloc();let blue_max=alloc();let highs=alloc();
            inst(&mut globals,43,&[1,blue_max,64512.0f32.to_bits()]);inst(&mut globals,44,&[3,zeros,zero,zero,zero]);inst(&mut globals,44,&[3,lows,lo,lo,lo]);inst(&mut globals,44,&[3,highs,hi,hi,blue_max]);
            inst(&mut body,156,&[bool_types[2],nan,id(output)]);inst(&mut body,169,&[3,finite,nan,zeros,id(output)]);inst(&mut body,12,&[3,clamped,EXT,43,finite,lows,highs]);
            let rgba=alloc();inst(&mut body,80,&[4,rgba,clamped,zero]);rgba
        }else{
            inst(&mut body,156,&[bool_types[3],nan,id(output)]);
            inst(&mut body,169,&[4,finite,nan,zeros,id(output)]);
            inst(&mut body,12,&[4,clamped,EXT,43,finite,lows,highs]);clamped
        };
        let mut words = vec![0x0723_0203, 0x0001_0000, 0, next, 0];
        inst(&mut words, 17, &[1]); inst(&mut words, 17, &[50]); // Shader + ImageQuery
        if image_formats.into_iter().chain(second_format).any(|code|code>=6) { inst(&mut words,17,&[49]); } // StorageImageExtendedFormats (exact device format support checked)
        let mut import = vec![EXT]; import.extend(string_words("GLSL.std.450")); inst(&mut words, 11, &import);
        inst(&mut words, 14, &[0, 1]);
        let mut entry = vec![5, MAIN]; entry.extend(string_words("gpu_compute")); entry.push(GID);
        inst(&mut words, 15, &entry); inst(&mut words, 16, &[MAIN, 17, 8, 8, 1]);
        words.extend(annotations); words.extend(globals);
        inst(&mut words, 54, &[5, MAIN, 0, 6]); inst(&mut words, 248, &[ENTRY]);
        inst(&mut words, 61, &[8, GID_VALUE, GID]);
        inst(&mut words,79,&[UINT2,local,GID_VALUE,GID_VALUE,0,1]);
        inst(&mut words,65,&[region_value_ptr,region_loaded_ptr,region_var,region_zero]);inst(&mut words,61,&[region_vec,region,region_loaded_ptr]);
        inst(&mut words,65,&[region_value_ptr,second_loaded_ptr,region_var,region_one]);inst(&mut words,61,&[region_vec,extra,second_loaded_ptr]);
        inst(&mut words,79,&[UINT2,origin,region,region,0,1]);inst(&mut words,79,&[UINT2,destination_origin,region,region,2,3]);inst(&mut words,79,&[UINT2,second_origin,extra,extra,0,1]);inst(&mut words,79,&[UINT2,region_size,extra,extra,2,3]);
        inst(&mut words,176,&[BOOL2,local_valid,local,region_size]);inst(&mut words,155,&[BOOL,region_valid,local_valid]);
        inst(&mut words,128,&[UINT2,source_coord,local,origin]);inst(&mut words,128,&[UINT2,COORD,local,destination_origin]);inst(&mut words,128,&[UINT2,second_coord,local,second_origin]);
        inst(&mut words, 61, &[IMAGE, SRC_IMAGE, SRC]); inst(&mut words, 61, &[dest_image_type, DST_IMAGE, DST]);
        inst(&mut words, 104, &[UINT2, SRC_SIZE, SRC_IMAGE]); inst(&mut words, 104, &[UINT2, DST_SIZE, DST_IMAGE]);
        inst(&mut words, 176, &[BOOL2, SRC_WITHIN, source_coord, SRC_SIZE]); inst(&mut words, 176, &[BOOL2, DST_WITHIN, COORD, DST_SIZE]);
        inst(&mut words, 155, &[BOOL, SRC_ALL, SRC_WITHIN]); inst(&mut words, 155, &[BOOL, DST_ALL, DST_WITHIN]);
        inst(&mut words, 167, &[BOOL, VALID, SRC_ALL, DST_ALL]);
        inst(&mut words,167,&[BOOL,region_and,VALID,region_valid]);
        let valid = if let Some((variable, image, size, within, all, combined, _)) = second {
            inst(&mut words, 61, &[second_image_type, image, variable]); inst(&mut words, 104, &[UINT2, size, image]);
            inst(&mut words, 176, &[BOOL2, within, second_coord, size]); inst(&mut words, 155, &[BOOL, all, within]);
            inst(&mut words, 167, &[BOOL, combined, region_and, all]); combined
        } else { region_and };
        inst(&mut words, 247, &[MERGE, 0]);
        inst(&mut words, 250, &[valid, THEN, MERGE]); inst(&mut words, 248, &[THEN]);
        inst(&mut words, 98, &[4, INPUT_COLOR, SRC_IMAGE, source_coord]);
        if let Some((_, image, _, _, _, _, color)) = second { inst(&mut words, 98, &[4, color, image, second_coord]); }
        words.extend(body); inst(&mut words, 99, &[DST_IMAGE, COORD, written]);
        inst(&mut words, 249, &[MERGE]); inst(&mut words, 248, &[MERGE]);
        inst(&mut words, 253, &[]); inst(&mut words, 56, &[]);
        Ok(words)
    }

    fn emit_compute_spirv(&self, output: usize, workgroup_size: u32,source_kind:ValueKind,element_kind:ValueKind,second_kind:Option<ValueKind>) -> Result<Vec<u32>, GpuError> {
        // Fixed IDs for buffer/uniform types and the guarded invocation flow.
        const UINT: u32 = 7;
        const BOOL: u32 = 9;
        const GID: u32 = 11;
        const SRC: u32 = 15;
        const DST: u32 = 16;
        const ELEMENT_PTR: u32 = 17;
        const COUNT: u32 = 20;
        const UINT_PTR: u32 = 21;
        const ZERO: u32 = 22;
        const EXT: u32 = 23;
        const MAIN: u32 = 24;
        const ENTRY: u32 = 25;
        const GID_VALUE: u32 = 26;
        const INDEX: u32 = 27;
        const SRC_LEN: u32 = 28;
        const DST_LEN: u32 = 29;
        const COUNT_PTR: u32 = 30;
        const COUNT_VALUE: u32 = 31;
        const COND_COUNT: u32 = 32;
        const COND_SRC: u32 = 33;
        const COND_DST: u32 = 34;
        const COND_A: u32 = 35;
        const COND_ALL: u32 = 36;
        const THEN: u32 = 37;
        const MERGE: u32 = 38;
        const SOURCE_PTR: u32 = 39;
        const DEST_PTR: u32 = 40;
        let id = |index: usize| 41 + index as u32;
        let mut next = id(self.nodes.len());
        let mut alloc = || { let current = next; next += 1; current };
        let mut annotations = Vec::new();
        let mut globals = Vec::new();
        let mut body = Vec::new();
        let second = second_kind.map(|_|(alloc(),alloc(),alloc(),alloc(),alloc()));
        let src_types=[12,13,14,ELEMENT_PTR];
        let dst_types=if element_kind==source_kind {src_types}else{[alloc(),alloc(),alloc(),alloc()]};
        let second_types=match second_kind{None=>src_types,Some(kind) if kind==source_kind=>src_types,Some(kind) if kind==element_kind=>dst_types,Some(_)=>[alloc(),alloc(),alloc(),alloc()]};
        let mut classes=vec![(source_kind,src_types)];if dst_types!=src_types{classes.push((element_kind,dst_types));}
        if let Some(kind)=second_kind{if second_types!=src_types&&second_types!=dst_types{classes.push((kind,second_types));}}
        inst(&mut annotations,71,&[GID,11,28]);
        for &(kind,[array,block,..]) in &classes{
            let stride=ComputeMapShader::stride_for(kind) as u32;
            inst(&mut annotations,71,&[array,6,stride]);inst(&mut annotations,71,&[block,3]);inst(&mut annotations,72,&[block,0,35,0]);
        }
        inst(&mut annotations, 71, &[18, 2]); // count Block
        inst(&mut annotations, 72, &[18, 0, 35, 0]);
        for (binding, variable) in [SRC, DST, COUNT].into_iter().enumerate() {
            inst(&mut annotations, 71, &[variable, 34, 0]);
            inst(&mut annotations, 71, &[variable, 33, binding as u32]);
        }

        if let Some((variable, _, _, _, _)) = second {
            inst(&mut annotations, 71, &[variable, 34, 0]);
            inst(&mut annotations, 71, &[variable, 33, 3]);
        }
        inst(&mut globals, 22, &[1, 32]);
        for lanes in 2..=4 { inst(&mut globals, 23, &[lanes, 1, lanes]); }
        inst(&mut globals, 19, &[5]);
        inst(&mut globals, 33, &[6, 5]);
        inst(&mut globals, 21, &[UINT, 32, 0]);
        inst(&mut globals, 23, &[8, UINT, 3]);
        inst(&mut globals, 20, &[BOOL]);
        let bool_types = selection_types(&self.nodes, &mut globals, BOOL, &mut alloc);
        inst(&mut globals, 32, &[10, 1, 8]);
        inst(&mut globals, 59, &[10, GID, 1]);
        for &(kind,[array,block,block_ptr,element_ptr]) in &classes{
            inst(&mut globals,29,&[array,kind.spirv_type()]);inst(&mut globals,30,&[block,array]);inst(&mut globals,32,&[block_ptr,2,block]);inst(&mut globals,32,&[element_ptr,2,kind.spirv_type()]);
        }
        inst(&mut globals,59,&[src_types[2],SRC,2]);inst(&mut globals,59,&[dst_types[2],DST,2]);
        if let Some((variable,..))=second{inst(&mut globals,59,&[second_types[2],variable,2]);}
        inst(&mut globals, 30, &[18, UINT]);
        inst(&mut globals, 32, &[19, 2, 18]);
        inst(&mut globals, 59, &[19, COUNT, 2]);
        inst(&mut globals, 32, &[UINT_PTR, 2, UINT]);
        inst(&mut globals, 43, &[UINT, ZERO, 0]);

        self.emit_compute_nodes(&mut globals, &mut body, &mut alloc, ComputeNodeContext { id_base: 41, ext: EXT, bool_types,
            inputs: [ComputeInput::Buffer(SOURCE_PTR), second.map_or(ComputeInput::Absent, |source| ComputeInput::Buffer(source.4))] })?;
        let mut words = vec![0x0723_0203, 0x0001_0000, 0, next, 0];
        inst(&mut words, 17, &[1]);
        let mut import = vec![EXT];
        import.extend(string_words("GLSL.std.450"));
        inst(&mut words, 11, &import);
        inst(&mut words, 14, &[0, 1]);
        let mut entry = vec![5, MAIN];
        entry.extend(string_words("gpu_compute"));
        entry.push(GID);
        inst(&mut words, 15, &entry);
        inst(&mut words, 16, &[MAIN, 17, workgroup_size, 1, 1]); // LocalSize
        words.extend(annotations);
        words.extend(globals);
        inst(&mut words, 54, &[5, MAIN, 0, 6]);
        inst(&mut words, 248, &[ENTRY]);
        inst(&mut words, 61, &[8, GID_VALUE, GID]);
        inst(&mut words, 81, &[UINT, INDEX, GID_VALUE, 0]);
        inst(&mut words, 68, &[UINT, SRC_LEN, SRC, 0]);
        inst(&mut words, 68, &[UINT, DST_LEN, DST, 0]);
        inst(&mut words, 65, &[UINT_PTR, COUNT_PTR, COUNT, ZERO]);
        inst(&mut words, 61, &[UINT, COUNT_VALUE, COUNT_PTR]);
        // Guard all storage accesses against the logical count and the actual
        // descriptor runtime array lengths, including padded final workgroups.
        inst(&mut words, 176, &[BOOL, COND_COUNT, INDEX, COUNT_VALUE]);
        inst(&mut words, 176, &[BOOL, COND_SRC, INDEX, SRC_LEN]);
        inst(&mut words, 176, &[BOOL, COND_DST, INDEX, DST_LEN]);
        inst(&mut words, 167, &[BOOL, COND_A, COND_COUNT, COND_SRC]);
        inst(&mut words, 167, &[BOOL, COND_ALL, COND_A, COND_DST]);
        let valid = if let Some((variable, length, condition, all, _)) = second {
            inst(&mut words, 68, &[UINT, length, variable, 0]);
            inst(&mut words, 176, &[BOOL, condition, INDEX, length]);
            inst(&mut words, 167, &[BOOL, all, COND_ALL, condition]);
            all
        } else { COND_ALL };
        inst(&mut words, 247, &[MERGE, 0]);
        inst(&mut words, 250, &[valid, THEN, MERGE]);
        inst(&mut words, 248, &[THEN]);
        inst(&mut words, 65, &[src_types[3], SOURCE_PTR, SRC, ZERO, INDEX]);
        if let Some((variable, _, _, _, pointer)) = second { inst(&mut words, 65, &[second_types[3], pointer, variable, ZERO, INDEX]); }
        words.extend(body);
        inst(&mut words, 65, &[dst_types[3], DEST_PTR, DST, ZERO, INDEX]);
        inst(&mut words, 62, &[DEST_PTR, id(output)]);
        inst(&mut words, 249, &[MERGE]);
        inst(&mut words, 248, &[MERGE]);
        inst(&mut words, 253, &[]);
        inst(&mut words, 56, &[]);
        Ok(words)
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
        let pair_output = if matches!(output, StageOutput::FragmentPair(..)) { Some(alloc()) } else { None };
        let extra_outputs: Vec<_> = match output { StageOutput::FragmentColors(colors) | StageOutput::FragmentAdvanced {colors,..} => (1..colors.len()).map(|_| alloc()).collect(), _ => Vec::new() };
        let point_size = match output { StageOutput::Vertex { point_size, .. } => point_size, _ => None };
        let point_ids = point_size.map(|_| (alloc(), alloc(), alloc()));
        let vertex_index = self.uses_vertex_index().then(&mut alloc);
        let instance_index = self.uses_instance_index().then(&mut alloc);
        let point_coord = self.uses_point_coord().then(&mut alloc);
        let fragment_position = self.uses_fragment_position().then(&mut alloc);
        let sample_index=self.uses_sample_index().then(||(alloc(),alloc()));
        let coverage=match output{StageOutput::FragmentAdvanced{coverage,..}=>coverage,_=>None};
        let coverage_ids=coverage.map(|_|(alloc(),alloc(),alloc(),alloc(),alloc(),alloc()));
        let front_facing = self.uses_front_facing().then(|| (alloc(), alloc(), alloc(), alloc()));
        let depth_variable = if matches!(output, StageOutput::FragmentDepth(..) | StageOutput::FragmentAdvanced {depth:Some(_),..}) { Some(alloc()) } else { None };
        let cutout_ids = if matches!(output, StageOutput::FragmentCutout(..) | StageOutput::DepthCutout(..) | StageOutput::FragmentAdvanced {cutout:Some(_),..}) { Some((alloc(), alloc(), alloc(), alloc(), alloc())) } else { None };
        let dynamic_array = self.nodes.iter().any(|node| matches!(node.op, Op::ArraySample { layer: ArrayLayer::Bounded { .. }, .. } | Op::DepthArraySample{layer:ArrayLayer::Bounded{..},..} | Op::DepthArrayGather{layer:ArrayLayer::Bounded{..},..} | Op::ColorGather{layer:Some(ArrayLayer::Bounded{..}),..} | Op::DepthCubeSample{layer:Some(ArrayLayer::Bounded{..}),..} | Op::Fetch2d { x: ArrayLayer::Bounded { .. }, .. } | Op::Fetch2d{sample:Some(ArrayLayer::Bounded{..}),..} | Op::Fetch3 { coordinate: [ArrayLayer::Bounded { .. }, ..], .. } | Op::PaletteTransform { index: ArrayLayer::Bounded { .. }, .. } | Op::PaletteLoad { index: ArrayLayer::Bounded { .. }, .. }));
        let selection = self.nodes.iter().any(|node| matches!(node.op, Op::Select(..)|Op::SelectComponents(..)));
        let boolean = if dynamic_array || coverage.is_some() || selection || front_facing.is_some() || depth_variable.is_some() || matches!(point_size,Some(PointOutput::Dynamic{..})) { Some(cutout_ids.map_or_else(&mut alloc, |ids| ids.0)) } else { cutout_ids.map(|ids| ids.0) };
        let array_boolean = if dynamic_array { boolean } else { None };
        let mut resource_vars = [0u32; MAX_INPUTS];

        let bool_types = if let Some(boolean) = boolean {
            inst(&mut globals, 20, &[boolean]);
            selection_types(&self.nodes, &mut globals, boolean, &mut alloc)
        } else { [0; 4] };
        inst(&mut globals, 22, &[1, 32]);
        for lanes in 2..=4 { inst(&mut globals, 23, &[lanes, 1, lanes]); }
        inst(&mut globals, 19, &[5]);
        inst(&mut globals, 33, &[6, 5]);
        for ty in 1..=4 { inst(&mut globals, 32, &[6 + ty, 1, ty]); }
        for ty in 1..=4 { inst(&mut globals, 32, &[10 + ty, 3, ty]); }
        // Separate sampled image/sampler and std140 uniform blocks in set zero.
        let image_type = alloc();
        let depth_image_type = alloc();
        let depth_ms_image_type=alloc();let color_ms_image_type=alloc();let depth_ms_pointer=alloc();let color_ms_pointer=alloc();
        let depth_ms_array_type=alloc();let color_ms_array_type=alloc();let depth_ms_array_pointer=alloc();let color_ms_array_pointer=alloc();
        let sampler_type = alloc();
        let sampled_type = alloc();
        let depth_sampled_type = alloc();
        let image_pointer = alloc();
        let depth_pointer = alloc();let depth_array_type=alloc();let depth_array_sampled=alloc();let depth_array_pointer=alloc();let depth_cube_type=alloc();let depth_cube_sampled=alloc();let depth_cube_pointer=alloc();let depth_cube_array_type=alloc();let depth_cube_array_sampled=alloc();let depth_cube_array_pointer=alloc();
        let sampler_pointer = alloc();
        let image3_type = alloc();
        let image_cube_type = alloc();
        let sampled3_type = alloc();
        let sampled_cube_type = alloc();
        let image3_pointer = alloc();
        let image_cube_pointer = alloc();
        let image_array_type = alloc();
        let sampled_array_type = alloc();
        let image_array_pointer = alloc();
        let image_cube_array_type = alloc();
        let sampled_cube_array_type = alloc();
        let image_cube_array_pointer = alloc();
        let image1_type = alloc();
        let sampled1_type = alloc();
        let image1_pointer = alloc();
        let image1_array_type = alloc();
        let sampled1_array_type = alloc();
        let image1_array_pointer = alloc();
        let matrix_type = alloc();
        let matrix3_type = alloc();
        let mut uniform_ptr = [0u32; 6];
        let mut block_ptr = [0u32; 6];
        let has_images = self.bindings.iter().flatten().any(|kind| matches!(kind,
            BindingKind::ColorTexture1d | BindingKind::ColorTexture1dArray | BindingKind::ColorTexture2d | BindingKind::ColorTexture2dMs(_) | BindingKind::ColorTexture2dMsArray(_) | BindingKind::ColorTexture3d | BindingKind::ColorTextureCube | BindingKind::ColorTexture2dArray | BindingKind::ColorTextureCubeArray | BindingKind::DepthTexture2d | BindingKind::DepthTexture2dMs(_) | BindingKind::DepthTexture2dMsArray(_) | BindingKind::DepthTexture2dArray | BindingKind::DepthTextureCube | BindingKind::DepthTextureCubeArray | BindingKind::Sampler | BindingKind::ComparisonSampler));
        let has_uniform = self.bindings.iter().flatten().any(|kind| matches!(kind, BindingKind::Uniform(_) | BindingKind::UniformMat3 | BindingKind::UniformMat4 | BindingKind::UniformMat4Array(_) | BindingKind::UniformMat3Array(_) | BindingKind::UniformVec4Array(_)));
        let mut uint_lanes = [vertex_index.is_some() || instance_index.is_some(), false, false, false];
        for node in &self.nodes { if matches!(node.op, Op::UintInput(_)) { uint_lanes[node.kind.lanes() - 1] = true; } }
        let has_query = self.nodes.iter().any(|node| matches!(node.op, Op::TextureExtent { .. }));
        let mut sint_lanes=[false;4];for node in &self.nodes{if matches!(node.op,Op::SintInput(_)){sint_lanes[node.kind.lanes()-1]=true;}}
        let offsets=self.nodes.iter().any(|node|matches!(node.op,Op::SampleOffset2d{..}));
        let mut sint_types=[0;4];let mut sint_pointers=[0;4];
        if offsets||sint_lanes.iter().any(|used|*used){
            sint_types[0]=alloc();inst(&mut globals,21,&[sint_types[0],32,1]);
            for (lane,used) in sint_lanes.into_iter().enumerate(){
                if lane>0&&(used||offsets&&lane==1){sint_types[lane]=alloc();inst(&mut globals,23,&[sint_types[lane],sint_types[0],lane as u32+1]);}
                if used{sint_pointers[lane]=alloc();inst(&mut globals,32,&[sint_pointers[lane],1,sint_types[lane]]);}
            }
        }
        let sample_offset_types=offsets.then_some((sint_types[0],sint_types[1]));
        let fetch_coordinate_type = if uint_lanes[1] || self.nodes.iter().any(|node| matches!(node.op, Op::Fetch2d { .. }) || matches!(node.op, Op::TextureExtent { .. }) && node.kind == ValueKind::Vec2) { Some(alloc()) } else { None };
        let fetch_coordinate3_type = if uint_lanes[2] || self.nodes.iter().any(|node| matches!(node.op, Op::Fetch3 { .. }) || matches!(node.op, Op::TextureExtent { .. }) && node.kind == ValueKind::Vec3) { Some(alloc()) } else { None };
        if output.is_vertex() || sample_index.is_some() || coverage.is_some() || has_uniform || has_query || fetch_coordinate_type.is_some() || fetch_coordinate3_type.is_some() || self.nodes.iter().any(|node|matches!(node.op,Op::ColorGather{..})) {
            inst(&mut globals, 21, &[UINT, 32, 0]);
            inst(&mut globals, 43, &[UINT, ZERO, 0]);
        }
        if let Some(coordinate_type) = fetch_coordinate_type { inst(&mut globals, 23, &[coordinate_type, UINT, 2]); }
        if let Some(coordinate_type) = fetch_coordinate3_type { inst(&mut globals, 23, &[coordinate_type, UINT, 3]); }
        let uint4 = if uint_lanes[3] { let id = alloc(); inst(&mut globals, 23, &[id, UINT, 4]); id } else { 0 };
        let uint_types = [UINT, fetch_coordinate_type.unwrap_or(0), fetch_coordinate3_type.unwrap_or(0), uint4];
        let mut uint_pointers = [0; 4];
        for (lane, used) in uint_lanes.into_iter().enumerate() {
            if used { uint_pointers[lane] = alloc(); inst(&mut globals, 32, &[uint_pointers[lane], 1, uint_types[lane]]); }
        }
        if has_images {
            inst(&mut globals, 25, &[image_type, 1, 1, 0, 0, 0, 1, 0]); // color 2D image
            inst(&mut globals, 25, &[depth_image_type, 1, 1, 1, 0, 0, 1, 0]); // depth 2D image
            inst(&mut globals, 26, &[sampler_type]);
            inst(&mut globals, 27, &[sampled_type, image_type]);
            inst(&mut globals, 27, &[depth_sampled_type, depth_image_type]);
            inst(&mut globals, 32, &[image_pointer, 0, image_type]);
            inst(&mut globals, 32, &[depth_pointer, 0, depth_image_type]);
            if self.bindings.iter().flatten().any(|kind|matches!(kind,BindingKind::DepthTexture2dMsArray(_))){inst(&mut globals,25,&[depth_ms_array_type,1,1,1,1,1,1,0]);inst(&mut globals,32,&[depth_ms_array_pointer,0,depth_ms_array_type]);}
            if self.bindings.iter().flatten().any(|kind|matches!(kind,BindingKind::ColorTexture2dMsArray(_))){inst(&mut globals,25,&[color_ms_array_type,1,1,0,1,1,1,0]);inst(&mut globals,32,&[color_ms_array_pointer,0,color_ms_array_type]);}
            if self.bindings.iter().flatten().any(|kind|matches!(kind,BindingKind::DepthTexture2dMs(_))){inst(&mut globals,25,&[depth_ms_image_type,1,1,1,0,1,1,0]);inst(&mut globals,32,&[depth_ms_pointer,0,depth_ms_image_type]);}
            if self.bindings.iter().flatten().any(|kind|matches!(kind,BindingKind::ColorTexture2dMs(_))){inst(&mut globals,25,&[color_ms_image_type,1,1,0,0,1,1,0]);inst(&mut globals,32,&[color_ms_pointer,0,color_ms_image_type]);}
            if self.bindings.contains(&Some(BindingKind::DepthTexture2dArray)){inst(&mut globals,25,&[depth_array_type,1,1,1,1,0,1,0]);inst(&mut globals,27,&[depth_array_sampled,depth_array_type]);inst(&mut globals,32,&[depth_array_pointer,0,depth_array_type]);}
            if self.bindings.contains(&Some(BindingKind::DepthTextureCube)){inst(&mut globals,25,&[depth_cube_type,1,3,1,0,0,1,0]);inst(&mut globals,27,&[depth_cube_sampled,depth_cube_type]);inst(&mut globals,32,&[depth_cube_pointer,0,depth_cube_type]);}
            if self.bindings.contains(&Some(BindingKind::DepthTextureCubeArray)){inst(&mut globals,25,&[depth_cube_array_type,1,3,1,1,0,1,0]);inst(&mut globals,27,&[depth_cube_array_sampled,depth_cube_array_type]);inst(&mut globals,32,&[depth_cube_array_pointer,0,depth_cube_array_type]);}
            inst(&mut globals, 32, &[sampler_pointer, 0, sampler_type]);
            if self.bindings.contains(&Some(BindingKind::ColorTexture1dArray)) {
                inst(&mut globals, 25, &[image1_array_type, 1, 0, 0, 1, 0, 1, 0]);
                inst(&mut globals, 27, &[sampled1_array_type, image1_array_type]);
                inst(&mut globals, 32, &[image1_array_pointer, 0, image1_array_type]);
            }
            if self.bindings.contains(&Some(BindingKind::ColorTexture1d)) {
                inst(&mut globals, 25, &[image1_type, 1, 0, 0, 0, 0, 1, 0]);
                inst(&mut globals, 27, &[sampled1_type, image1_type]);
                inst(&mut globals, 32, &[image1_pointer, 0, image1_type]);
            }
            if self.bindings.contains(&Some(BindingKind::ColorTexture3d)) {
                inst(&mut globals, 25, &[image3_type, 1, 2, 0, 0, 0, 1, 0]);
                inst(&mut globals, 27, &[sampled3_type, image3_type]);
                inst(&mut globals, 32, &[image3_pointer, 0, image3_type]);
            }
            if self.bindings.contains(&Some(BindingKind::ColorTextureCube)) {
                inst(&mut globals, 25, &[image_cube_type, 1, 3, 0, 0, 0, 1, 0]);
                inst(&mut globals, 27, &[sampled_cube_type, image_cube_type]);
                inst(&mut globals, 32, &[image_cube_pointer, 0, image_cube_type]);
            }
            if self.bindings.contains(&Some(BindingKind::ColorTextureCubeArray)) {
                inst(&mut globals, 25, &[image_cube_array_type, 1, 3, 0, 1, 0, 1, 0]);
                inst(&mut globals, 27, &[sampled_cube_array_type, image_cube_array_type]);
                inst(&mut globals, 32, &[image_cube_array_pointer, 0, image_cube_array_type]);
            }
            if self.bindings.contains(&Some(BindingKind::ColorTexture2dArray)) {
                inst(&mut globals, 25, &[image_array_type, 1, 1, 0, 1, 0, 1, 0]);
                inst(&mut globals, 27, &[sampled_array_type, image_array_type]);
                inst(&mut globals, 32, &[image_array_pointer, 0, image_array_type]);
            }
        }
        if self.bindings.iter().flatten().any(|kind| matches!(kind, BindingKind::UniformMat3 | BindingKind::UniformMat3Array(_))) {
            inst(&mut globals, 24, &[matrix3_type, 3, 3]);
            uniform_ptr[5] = alloc();
            inst(&mut globals, 32, &[uniform_ptr[5], 2, matrix3_type]);
        }
        let mut palette_ptrs = [[0u32; 257]; 2];
        let mut vec4_palette_ptrs = [0u32; 1025];
        if self.bindings.iter().flatten().any(|kind| matches!(kind, BindingKind::UniformVec4Array(_))) {
            uniform_ptr[3] = alloc();
            inst(&mut globals, 32, &[uniform_ptr[3], 2, 4]);
        }
        if self.bindings.iter().flatten().any(|kind| matches!(kind, BindingKind::UniformMat4 | BindingKind::UniformMat4Array(_))) {
            inst(&mut globals, 24, &[matrix_type, 4, 4]); // four vec4 columns
            uniform_ptr[4] = alloc();
            inst(&mut globals, 32, &[uniform_ptr[4], 2, matrix_type]);
        }
        for (binding, kind) in self.bindings.iter().enumerate() {
            if let Some(kind) = kind {
                let (pointer, storage) = match kind {
                    BindingKind::ColorTexture1d => (image1_pointer, 0),
                    BindingKind::ColorTexture1dArray => (image1_array_pointer, 0),
                    BindingKind::ColorTexture2d => (image_pointer, 0),
                    BindingKind::ColorTexture3d => (image3_pointer, 0),
                    BindingKind::ColorTextureCube => (image_cube_pointer, 0),
                    BindingKind::ColorTexture2dArray => (image_array_pointer, 0),
                    BindingKind::ColorTextureCubeArray => (image_cube_array_pointer, 0),
                    BindingKind::DepthTexture2d => (depth_pointer, 0),BindingKind::DepthTexture2dMs(_)=>(depth_ms_pointer,0),BindingKind::ColorTexture2dMs(_)=>(color_ms_pointer,0),BindingKind::ColorTexture2dMsArray(_)=>(color_ms_array_pointer,0),BindingKind::DepthTexture2dMsArray(_)=>(depth_ms_array_pointer,0),BindingKind::DepthTexture2dArray=>(depth_array_pointer,0),BindingKind::DepthTextureCube=>(depth_cube_pointer,0),BindingKind::DepthTextureCubeArray=>(depth_cube_array_pointer,0),
                    BindingKind::Sampler | BindingKind::ComparisonSampler => (sampler_pointer, 0),
                    BindingKind::UniformVec4Array(count) => {
                        let count_index = usize::from(*count);
                        if vec4_palette_ptrs[count_index] == 0 {
                            let length = alloc(); let array = alloc(); let block = alloc(); let pointer = alloc();
                            vec4_palette_ptrs[count_index] = pointer;
                            inst(&mut globals, 43, &[UINT, length, u32::from(*count)]);
                            inst(&mut globals, 28, &[array, 4, length]);
                            inst(&mut annotations, 71, &[array, 6, 16]);
                            inst(&mut globals, 30, &[block, array]);
                            inst(&mut annotations, 71, &[block, 2]);
                            inst(&mut annotations, 72, &[block, 0, 35, 0]);
                            inst(&mut globals, 32, &[pointer, 2, block]);
                        }
                        (vec4_palette_ptrs[count_index], 2)
                    }
                    BindingKind::UniformMat4Array(count) | BindingKind::UniformMat3Array(count) => {
                        let (kind_index, matrix, stride) = if matches!(kind, BindingKind::UniformMat3Array(_)) { (1, matrix3_type, 48) } else { (0, matrix_type, 64) };
                        let count_index = usize::from(*count);
                        if palette_ptrs[kind_index][count_index] == 0 {
                            let length = alloc();
                            let array = alloc();
                            let block = alloc();
                            let pointer = alloc();
                            palette_ptrs[kind_index][count_index] = pointer;
                            inst(&mut globals, 43, &[UINT, length, u32::from(*count)]);
                            inst(&mut globals, 28, &[array, matrix, length]); // OpTypeArray
                            inst(&mut annotations, 71, &[array, 6, stride]); // ArrayStride
                            inst(&mut globals, 30, &[block, array]);
                            inst(&mut annotations, 71, &[block, 2]); // Block
                            inst(&mut annotations, 72, &[block, 0, 35, 0]); // Offset
                            inst(&mut annotations, 72, &[block, 0, 5]); // ColMajor
                            inst(&mut annotations, 72, &[block, 0, 7, 16]); // MatrixStride
                            inst(&mut globals, 32, &[pointer, 2, block]);
                        }
                        (palette_ptrs[kind_index][count_index], 2)
                    }
                    BindingKind::Uniform(_) | BindingKind::UniformMat3 | BindingKind::UniformMat4 => {
                        let (index, ty) = match kind {
                            BindingKind::Uniform(kind) => (kind.lanes() - 1, kind.spirv_type()),
                            BindingKind::UniformMat3 => (5, matrix3_type),
                            _ => (4, matrix_type),
                        };
                        if block_ptr[index] == 0 {
                            let block = alloc();
                            let block_pointer = alloc();
                            let new_value_pointer = uniform_ptr[index] == 0;
                            if new_value_pointer { uniform_ptr[index] = alloc(); }
                            let value_pointer = uniform_ptr[index];
                            block_ptr[index] = block_pointer;
                            inst(&mut annotations, 71, &[block, 2]); // Block
                            inst(&mut annotations, 72, &[block, 0, 35, 0]); // Offset
                            if index >= 4 {
                                inst(&mut annotations, 72, &[block, 0, 5]); // ColMajor
                                inst(&mut annotations, 72, &[block, 0, 7, 16]); // MatrixStride
                            }
                            inst(&mut globals, 30, &[block, ty]);
                            inst(&mut globals, 32, &[block_pointer, 2, block]);
                            if new_value_pointer { inst(&mut globals, 32, &[value_pointer, 2, ty]); }
                        }
                        (block_ptr[index], 2)
                    }
                };
                let variable = alloc();
                resource_vars[binding] = variable;
                inst(&mut annotations, 71, &[variable, 34, 0]); // DescriptorSet
                inst(&mut annotations, 71, &[variable, 33, binding as u32]); // Binding
                inst(&mut globals, 59, &[pointer, variable, storage]);
            }
        }
        for (index, builtin) in [(vertex_index, 42), (instance_index, 43)] {
            if let Some(variable) = index {
                interface.push(variable);
                inst(&mut annotations, 71, &[variable, 11, builtin]);
                inst(&mut globals, 59, &[uint_pointers[0], variable, 1]);
            }
        }
        if let Some(variable) = point_coord {
            interface.push(variable);
            inst(&mut annotations, 71, &[variable, 11, 16]); // BuiltIn PointCoord
            inst(&mut globals, 59, &[ValueKind::Vec2.input_pointer(), variable, 1]);
        }
        if let Some(variable) = fragment_position {
            interface.push(variable);
            inst(&mut annotations, 71, &[variable, 11, 15]); // BuiltIn FragCoord
            inst(&mut globals, 59, &[ValueKind::Vec4.input_pointer(), variable, 1]);
        }
        if let Some((variable,array,output_pointer,element_type_pointer,length,_))=coverage_ids{
            interface.push(variable);
            inst(&mut annotations,71,&[variable,11,20]); // BuiltIn SampleMask
            inst(&mut globals,43,&[UINT,length,1]);
            inst(&mut globals,28,&[array,UINT,length]);
            inst(&mut globals,32,&[output_pointer,3,array]);
            inst(&mut globals,32,&[element_type_pointer,3,UINT]);
            inst(&mut globals,59,&[output_pointer,variable,3]);
        }
        if let Some((variable,pointer))=sample_index{
            interface.push(variable);
            inst(&mut annotations,71,&[variable,11,18]); // BuiltIn SampleId
            inst(&mut globals,32,&[pointer,1,UINT]);
            inst(&mut globals,59,&[pointer,variable,1]);
        }
        if let Some((variable, pointer, zero, one)) = front_facing {
            interface.push(variable);
            inst(&mut annotations, 71, &[variable, 11, 17]); // BuiltIn FrontFacing
            inst(&mut globals, 32, &[pointer, 1, boolean.expect("front-facing bool declared")]);
            inst(&mut globals, 59, &[pointer, variable, 1]);
            inst(&mut globals, 43, &[1, zero, 0]);
            inst(&mut globals, 43, &[1, one, 1.0f32.to_bits()]);
        }
        if let Some(variable)=depth_variable {
            interface.push(variable);
            inst(&mut annotations,71,&[variable,11,22]); // BuiltIn FragDepth
            inst(&mut globals,59,&[11,variable,3]);
        }
        match output {
            StageOutput::FragmentAdvanced { colors: [], .. } => {}
            StageOutput::Fragment(_) | StageOutput::FragmentPair(..) | StageOutput::FragmentColors(..) | StageOutput::FragmentAdvanced{..} | StageOutput::FragmentCutout(..) | StageOutput::FragmentDepth(..) => {
                interface.push(OUT);
                inst(&mut annotations, 71, &[OUT, 30, 0]);
                if matches!(output,StageOutput::FragmentAdvanced{dual_source:true,..}){inst(&mut annotations,71,&[OUT,32,0]);}
                inst(&mut globals, 59, &[14, OUT, 3]);
                if let Some(second) = pair_output {
                    interface.push(second);
                    inst(&mut annotations, 71, &[second, 30, 1]);
                    inst(&mut globals, 59, &[14, second, 3]);
                }
                for (slot, variable) in extra_outputs.iter().enumerate() {
                    interface.push(*variable);
                    if matches!(output,StageOutput::FragmentAdvanced{dual_source:true,..}){
                        inst(&mut annotations,71,&[*variable,30,0]);
                        inst(&mut annotations,71,&[*variable,32,slot as u32+1]); // Index
                    }else{inst(&mut annotations, 71, &[*variable, 30, slot as u32 + 1]);}
                    inst(&mut globals, 59, &[14, *variable, 3]);
                }
            }
            StageOutput::DepthCutout(..) => {} // no color or custom depth output
            StageOutput::Vertex { varyings, .. } => {
                interface.push(OUT_BLOCK);
                inst(&mut annotations, 72, &[PER_VERTEX, 0, 11, 0]); // Position member
                inst(&mut annotations, 71, &[PER_VERTEX, 2]); // Block
                if let Some((one, point_value, _)) = point_ids {
                    inst(&mut annotations, 72, &[PER_VERTEX, 1, 11, 1]); // PointSize member
                    inst(&mut globals, 43, &[UINT, one, 1]);
                    if let Some(PointOutput::Fixed(size))=point_size { inst(&mut globals,43,&[1,point_value,f32::from(size).to_bits()]); }
                    inst(&mut globals, 30, &[PER_VERTEX, 4, 1]);
                } else { inst(&mut globals, 30, &[PER_VERTEX, 4]); }
                inst(&mut globals, 32, &[OUT_BLOCK_POINTER, 3, PER_VERTEX]);
                inst(&mut globals, 59, &[OUT_BLOCK_POINTER, OUT_BLOCK, 3]);
                for varying in varyings {
                    let variable = alloc();
                    interface.push(variable);
                    inst(&mut annotations, 71, &[variable, 30, u32::from(varying.variable.location)]);
                    for mode in varying.variable.interpolation.spirv(false).into_iter().flatten(){inst(&mut annotations,71,&[variable,mode]);}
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
                    if !output.is_vertex(){for mode in self.input_interpolation[usize::from(location)].spirv(true).into_iter().flatten(){inst(&mut annotations,71,&[variable,mode]);}}
                    inst(&mut globals, 59, &[node.kind.input_pointer(), variable, 1]);
                    inst(&mut body, 61, &[ty, value, variable]);
                }
                Op::VertexIndex | Op::InstanceIndex => {
                    let variable = if matches!(node.op, Op::VertexIndex) { vertex_index } else { instance_index }.expect("vertex draw index declared");
                    let loaded = alloc(); inst(&mut body, 61, &[UINT, loaded, variable]);
                    inst(&mut body, 112, &[ty, value, loaded]);
                }
                Op::PointCoord => inst(&mut body, 61, &[ty, value, point_coord.expect("point-coordinate input declared")]),
                Op::FragmentPosition => inst(&mut body, 61, &[ty, value, fragment_position.expect("fragment position declared")]),
                Op::SampleIndex=>{let id=alloc();inst(&mut body,61,&[UINT,id,sample_index.expect("sample index declared").0]);inst(&mut body,112,&[1,value,id]);}
                Op::FrontFacing => {
                    let (variable, _, zero, one) = front_facing.expect("front-facing input declared");
                    let loaded = alloc(); inst(&mut body, 61, &[boolean.expect("front-facing bool declared"), loaded, variable]);
                    inst(&mut body, 169, &[ty, value, loaded, one, zero]);
                }
                Op::SintInput(location)=>{
                    let lane=node.kind.lanes()-1;let variable=alloc();let loaded=alloc();interface.push(variable);
                    inst(&mut annotations,71,&[variable,30,u32::from(location)]);inst(&mut globals,59,&[sint_pointers[lane],variable,1]);inst(&mut body,61,&[sint_types[lane],loaded,variable]);inst(&mut body,111,&[ty,value,loaded]); // OpConvertSToF
                }
                Op::UintInput(location) => {
                    let lane = node.kind.lanes() - 1;
                    let variable = alloc();
                    let loaded = alloc();
                    interface.push(variable);
                    inst(&mut annotations, 71, &[variable, 30, u32::from(location)]);
                    inst(&mut globals, 59, &[uint_pointers[lane], variable, 1]);
                    inst(&mut body, 61, &[uint_types[lane], loaded, variable]);
                    inst(&mut body, 112, &[ty, value, loaded]); // OpConvertUToF
                }
                Op::Binary(op, a, b) => inst(&mut body, op.opcode(), &[ty, value, id(a), id(b)]),
                Op::Scale(a, b) => inst(&mut body, if node.kind == ValueKind::Scalar { 133 } else { 142 }, &[ty, value, id(a), id(b)]),
                Op::Dot(a, b) => inst(&mut body, 148, &[ty, value, id(a), id(b)]),
                Op::Normalize(a) => inst(&mut body, 12, &[ty, value, EXT, 69, id(a)]),
                Op::Cross(a, b) => inst(&mut body, 12, &[ty, value, EXT, 68, id(a), id(b)]),
                Op::Reflect(a, b) => inst(&mut body, 12, &[ty, value, EXT, 71, id(a), id(b)]),
                Op::Select(comparison, a, b, yes, no) => {
                    let condition = alloc();
                    inst(&mut body, comparison.spirv(), &[bool_types[0], condition, id(a), id(b)]);
                    // SPIR-V 1.0 vector OpSelect requires a per-component bool vector.
                    let condition = if node.kind.lanes() == 1 { condition } else {
                        let vector = alloc();
                        let mut operands = [condition; 6];
                        operands[0] = bool_types[node.kind.lanes() - 1];
                        operands[1] = vector;
                        inst(&mut body, 80, &operands[..2 + node.kind.lanes()]);
                        vector
                    };
                    inst(&mut body, 169, &[ty, value, condition, id(yes), id(no)]);
                }
                Op::SelectComponents(comparison,a,b,yes,no)=>{
                    let condition=alloc();
                    inst(&mut body,comparison.spirv(),&[bool_types[node.kind.lanes()-1],condition,id(a),id(b)]);
                    inst(&mut body,169,&[ty,value,condition,id(yes),id(no)]);
                }
                Op::Clamp(a, b, c) => inst(&mut body, 12, &[ty, value, EXT, 43, id(a), id(b), id(c)]),
                Op::Mix(a, b, c) => inst(&mut body, 12, &[ty, value, EXT, 46, id(a), id(b), id(c)]),
                Op::Pow(a, b) => inst(&mut body, 12, &[ty, value, EXT, 26, id(a), id(b)]),
                Op::MathUnary(function, a) => inst(&mut body, 12, &[ty, value, EXT, function.instruction(), id(a)]),
                Op::MathBinary(function, a, b) => inst(&mut body, 12, &[ty, value, EXT, function.instruction(), id(a), id(b)]),
                Op::SmoothStep(a, b, c) => inst(&mut body, 12, &[ty, value, EXT, 49, id(a), id(b), id(c)]),
                Op::Length(a) => inst(&mut body, 12, &[ty, value, EXT, 66, id(a)]),
                Op::Distance(a,b) => inst(&mut body, 12, &[ty, value, EXT, 67, id(a), id(b)]),
                Op::FaceForward(a,b,c) => inst(&mut body, 12, &[ty, value, EXT, 70, id(a), id(b), id(c)]),
                Op::Fma(a,b,c) => inst(&mut body, 12, &[ty, value, EXT, 50, id(a), id(b), id(c)]),
                Op::Derivative(function, a) => inst(&mut body, function.spirv(), &[ty, value, id(a)]),
                Op::Refract(a, b, c) => inst(&mut body, 12, &[ty, value, EXT, 72, id(a), id(b), id(c)]),
                Op::Compose2(a, b) => inst(&mut body, 80, &[ty, value, id(a), id(b)]),
                Op::Compose3(a, b, c) => inst(&mut body, 80, &[ty, value, id(a), id(b), id(c)]),
                Op::Compose4(a, b) => inst(&mut body, 80, &[ty, value, id(a), id(b)]),
                Op::Compose4Scalars(a,b,c,d) => inst(&mut body, 80, &[ty, value, id(a), id(b), id(c), id(d)]),
                Op::Splat(a) => {
                    let mut operands = [id(a); 6]; operands[0] = ty; operands[1] = value;
                    inst(&mut body, 80, &operands[..2 + node.kind.lanes()]);
                }
                Op::Negate(a) => inst(&mut body, 127, &[ty, value, id(a)]),
                Op::Swizzle(a, channels) => {
                    let mut operands = [0u32; 8]; operands[..4].copy_from_slice(&[ty, value, id(a), id(a)]);
                    for (slot, channel) in channels[..node.kind.lanes()].iter().enumerate() { operands[4 + slot] = u32::from(*channel); }
                    inst(&mut body, 79, &operands[..4 + node.kind.lanes()]);
                }
                Op::Xyz(a) => inst(&mut body, 79, &[ty, value, id(a), id(a), 0, 1, 2]),
                Op::Extract(a, component) => inst(&mut body, 81, &[ty, value, id(a), u32::from(component)]),
                Op::Sample { texture, sampler, uv, lod } => {
                    let image = alloc();
                    let sample = alloc();
                    let combined = alloc();
                    let (image_type, sampled_type) = match self.bindings[usize::from(texture)] {
                        Some(BindingKind::ColorTexture1d) => (image1_type, sampled1_type),
                        Some(BindingKind::ColorTexture3d) => (image3_type, sampled3_type),
                        Some(BindingKind::ColorTextureCube) => (image_cube_type, sampled_cube_type),
                        _ => (image_type, sampled_type),
                    };
                    inst(&mut body, 61, &[image_type, image, resource_vars[usize::from(texture)]]);
                    inst(&mut body, 61, &[sampler_type, sample, resource_vars[usize::from(sampler)]]);
                    inst(&mut body, 86, &[sampled_type, combined, image, sample]);
                    if let Some(lod) = lod {
                        inst(&mut body, 88, &[ty, value, combined, id(uv), 2, id(lod)]);
                    } else {
                        inst(&mut body, 87, &[ty, value, combined, id(uv)]);
                    }
                }
                Op::SampleOffset2d { texture, sampler, uv, lod, offset: [x, y] } => {
                    let (scalar, vector) = sample_offset_types.expect("sample offset types declared");
                    let ix = alloc(); let iy = alloc(); let offset = alloc();
                    inst(&mut globals, 43, &[scalar, ix, i32::from(x) as u32]);
                    inst(&mut globals, 43, &[scalar, iy, i32::from(y) as u32]);
                    inst(&mut globals, 44, &[vector, offset, ix, iy]);
                    let image = alloc(); let sample = alloc(); let combined = alloc();
                    inst(&mut body, 61, &[image_type, image, resource_vars[usize::from(texture)]]);
                    inst(&mut body, 61, &[sampler_type, sample, resource_vars[usize::from(sampler)]]);
                    inst(&mut body, 86, &[sampled_type, combined, image, sample]);
                    if let Some(lod) = lod { inst(&mut body, 88, &[ty, value, combined, id(uv), 0x0a, id(lod), offset]); }
                    else { inst(&mut body, 87, &[ty, value, combined, id(uv), 8, offset]); }
                }
                Op::SampleGrad { texture, sampler, uv, dx, dy } => {
                    let image = alloc(); let sample = alloc(); let combined = alloc();
                    let (image_type,sampled_type)=match self.bindings[usize::from(texture)] { Some(BindingKind::ColorTexture3d)=>(image3_type,sampled3_type),Some(BindingKind::ColorTextureCube)=>(image_cube_type,sampled_cube_type),_=>(image_type,sampled_type) };
                    inst(&mut body, 61, &[image_type, image, resource_vars[usize::from(texture)]]);
                    inst(&mut body, 61, &[sampler_type, sample, resource_vars[usize::from(sampler)]]);
                    inst(&mut body, 86, &[sampled_type, combined, image, sample]);
                    inst(&mut body, 88, &[ty, value, combined, id(uv), 4, id(dx), id(dy)]); // Grad
                }
                Op::SampleBias2d { texture, sampler, uv, bias } => {
                    let image = alloc(); let sample = alloc(); let combined = alloc();
                    inst(&mut body, 61, &[image_type, image, resource_vars[usize::from(texture)]]);
                    inst(&mut body, 61, &[sampler_type, sample, resource_vars[usize::from(sampler)]]);
                    inst(&mut body, 86, &[sampled_type, combined, image, sample]);
                    inst(&mut body, 87, &[ty, value, combined, id(uv), 1, id(bias)]); // Bias
                }
                Op::TextureExtent { texture, levels, mip } => {
                    let image = alloc(); let size = alloc();
                    let image_type = match self.bindings[usize::from(texture)] {
                        Some(BindingKind::ColorTexture1d) => image1_type,
                        Some(BindingKind::ColorTexture1dArray) => image1_array_type,
                        Some(BindingKind::ColorTexture3d) => image3_type,
                        Some(BindingKind::ColorTextureCube) => image_cube_type,
                        Some(BindingKind::ColorTextureCubeArray) => image_cube_array_type,
                        Some(BindingKind::ColorTexture2dArray) => image_array_type,
                        Some(BindingKind::ColorTexture2dMsArray(_))=>color_ms_array_type,
                        Some(BindingKind::DepthTexture2dMsArray(_))=>depth_ms_array_type,
                        Some(BindingKind::ColorTexture2dMs(_))=>color_ms_image_type,
                        Some(BindingKind::DepthTexture2dMs(_))=>depth_ms_image_type,
                        Some(BindingKind::DepthTexture2d) => depth_image_type,
                        Some(BindingKind::DepthTexture2dArray)=>depth_array_type,
                        Some(BindingKind::DepthTextureCube)=>depth_cube_type,Some(BindingKind::DepthTextureCubeArray)=>depth_cube_array_type,
                        _ => image_type,
                    };
                    let size_type = match node.kind {
                        ValueKind::Scalar => UINT,
                        ValueKind::Vec2 => fetch_coordinate_type.expect("query uvec2 allocated"),
                        ValueKind::Vec3 => fetch_coordinate3_type.expect("query uvec3 allocated"),
                        _ => unreachable!("validated texture extent type"),
                    };
                    inst(&mut body, 61, &[image_type, image, resource_vars[usize::from(texture)]]);
                    if levels { inst(&mut body, 106, &[size_type, size, image]); } // OpImageQueryLevels
                    else if matches!(self.bindings[usize::from(texture)],Some(BindingKind::ColorTexture2dMs(_)|BindingKind::DepthTexture2dMs(_)|BindingKind::ColorTexture2dMsArray(_)|BindingKind::DepthTexture2dMsArray(_))){
                        inst(&mut body,104,&[size_type,size,image]); // OpImageQuerySize (no LOD)
                    }else {
                        let level = if mip == 0 { ZERO } else {
                            let level = alloc(); inst(&mut globals, 43, &[UINT, level, mip]); level
                        };
                        inst(&mut body, 103, &[size_type, size, image, level]); // OpImageQuerySizeLod
                    }
                    inst(&mut body, 112, &[ty, value, size]); // OpConvertUToF
                }
                Op::Fetch3 { texture, coordinate, mip, sample } => {
                    let mut dynamic = false;
                    let components = coordinate.map(|component| match component {
                        ArrayLayer::Fixed(component) => {
                            let id = alloc();
                            inst(&mut globals, 43, &[UINT, id, component]);
                            id
                        }
                        ArrayLayer::Bounded { index, count } => {
                            dynamic = true;
                            let integral = spirv_bounded_float(&mut body, &mut globals, &mut alloc, array_boolean.expect("bounded index boolean allocated"), EXT, id(index), count);
                            let value = alloc();
                            inst(&mut body, 109, &[UINT, value, integral]);
                            value
                        }
                    });
                    let mip_id=match sample.unwrap_or(ArrayLayer::Fixed(mip)){
                        ArrayLayer::Fixed(index)=>{let value=alloc();inst(&mut globals,43,&[UINT,value,index]);value}
                        ArrayLayer::Bounded{index,count}=>{let integral=spirv_bounded_float(&mut body,&mut globals,&mut alloc,array_boolean.expect("sample index boolean allocated"),EXT,id(index),count);let value=alloc();inst(&mut body,109,&[UINT,value,integral]);value}
                    };
                    let coordinate=alloc();let image=alloc();
                    let operands = [fetch_coordinate3_type.expect("fetch3 coordinate allocated"), coordinate, components[0], components[1], components[2]];
                    if dynamic { inst(&mut body, 80, &operands); } else { inst(&mut globals, 44, &operands); }
                    let depth=matches!(self.bindings[usize::from(texture)],Some(BindingKind::DepthTexture2dArray|BindingKind::DepthTexture2dMsArray(_)));
                    let image_type=if sample.is_some(){if depth{depth_ms_array_type}else{color_ms_array_type}}else if depth{depth_array_type}else if self.bindings[usize::from(texture)]==Some(BindingKind::ColorTexture3d){image3_type}else{image_array_type};
                    let operand=if sample.is_some(){0x40}else{2};
                    inst(&mut body,61,&[image_type,image,resource_vars[usize::from(texture)]]);
                    if depth{let texel=alloc();inst(&mut body,95,&[4,texel,image,coordinate,operand,mip_id]);inst(&mut body,81,&[1,value,texel,0]);}else{inst(&mut body,95,&[ty,value,image,coordinate,operand,mip_id]);}
                }
                Op::Fetch2d { texture, x, y, mip,sample } => {
                    let mut coordinates = [0; 2];
                    let mut dynamic = false;
                    for (axis, component) in [x, y].into_iter().enumerate() {
                        coordinates[axis] = match component {
                            ArrayLayer::Fixed(component) => {
                                let value = alloc();
                                inst(&mut globals, 43, &[UINT, value, component]);
                                value
                            }
                            ArrayLayer::Bounded { index, count } => {
                                dynamic = true;
                                let integral = spirv_bounded_float(&mut body, &mut globals, &mut alloc, array_boolean.expect("bounded index boolean allocated"), EXT, id(index), count);
                                let value = alloc();
                                inst(&mut body, 109, &[UINT, value, integral]); // OpConvertFToU
                                value
                            }
                        };
                    }
                    let mip_id=match sample.unwrap_or(ArrayLayer::Fixed(mip)){
                        ArrayLayer::Fixed(index)=>{let value=alloc();inst(&mut globals,43,&[UINT,value,index]);value}
                        ArrayLayer::Bounded{index,count}=>{
                            let integral=spirv_bounded_float(&mut body,&mut globals,&mut alloc,array_boolean.expect("sample index boolean allocated"),EXT,id(index),count);
                            let value=alloc();inst(&mut body,109,&[UINT,value,integral]);value
                        }
                    };
                    let coordinate=alloc();
                    let image=alloc();
                    let operands = [fetch_coordinate_type.expect("fetch coordinate type allocated"), coordinate, coordinates[0], coordinates[1]];
                    if dynamic { inst(&mut body, 80, &operands); } else { inst(&mut globals, 44, &operands); }
                    let depth=matches!(self.bindings[usize::from(texture)],Some(BindingKind::DepthTexture2d|BindingKind::DepthTexture2dMs(_)));
                    let image_type=if sample.is_some(){if depth{depth_ms_image_type}else{color_ms_image_type}}else if depth{depth_image_type}else{image_type};
                    let operand=if sample.is_some(){0x40}else{2}; // Sample or Lod
                    inst(&mut body, 61, &[image_type, image, resource_vars[usize::from(texture)]]);
                    if depth {
                        let fetched = alloc();
                        inst(&mut body, 95, &[4, fetched, image, coordinate, operand, mip_id]);
                        inst(&mut body, 81, &[1, value, fetched, 0]); // depth component
                    } else { inst(&mut body, 95, &[ty, value, image, coordinate, operand, mip_id]); }
                }
                Op::ArraySample { texture, sampler, uv, layer, lod, grad } => {
                    let layer_id = match layer {
                        ArrayLayer::Fixed(layer) => {
                            let layer_id = alloc();
                            inst(&mut globals, 43, &[1, layer_id, (layer as f32).to_bits()]);
                            layer_id
                        }
                        ArrayLayer::Bounded { index, count } => {
                            spirv_bounded_float(&mut body, &mut globals, &mut alloc, array_boolean.expect("dynamic array boolean allocated"), EXT, id(index), count)
                        }
                    };
                    let coordinate = alloc();
                    let (coordinate_type, image_type, sampled_type) = if self.bindings[usize::from(texture)] == Some(BindingKind::ColorTextureCubeArray) {
                        (4, image_cube_array_type, sampled_cube_array_type)
                    } else if self.bindings[usize::from(texture)] == Some(BindingKind::ColorTexture1dArray) {
                        (2, image1_array_type, sampled1_array_type)
                    } else { (3, image_array_type, sampled_array_type) };
                    inst(&mut body, 80, &[coordinate_type, coordinate, id(uv), layer_id]);
                    let image = alloc();
                    let sample = alloc();
                    let combined = alloc();
                    inst(&mut body, 61, &[image_type, image, resource_vars[usize::from(texture)]]);
                    inst(&mut body, 61, &[sampler_type, sample, resource_vars[usize::from(sampler)]]);
                    inst(&mut body, 86, &[sampled_type, combined, image, sample]);
                    if let Some((dx,dy))=grad { inst(&mut body,88,&[ty,value,combined,coordinate,4,id(dx),id(dy)]); }
                    else if let Some(lod) = lod { inst(&mut body, 88, &[ty, value, combined, coordinate, 2, id(lod)]); }
                    else { inst(&mut body, 87, &[ty, value, combined, coordinate]); }
                }
                Op::DepthCubeSample{texture,sampler,direction,layer,reference,level_zero}=>{
                    let (coordinate,image_type,sampled_type)=if let Some(layer)=layer{
                        let layer_id=match layer{ArrayLayer::Fixed(layer)=>{let value=alloc();inst(&mut globals,43,&[1,value,(layer as f32).to_bits()]);value},ArrayLayer::Bounded{index,count}=>spirv_bounded_float(&mut body,&mut globals,&mut alloc,array_boolean.expect("depth cube array index boolean"),EXT,id(index),count)};
                        let coordinate=alloc();inst(&mut body,80,&[4,coordinate,id(direction),layer_id]);(coordinate,depth_cube_array_type,depth_cube_array_sampled)
                    }else{(id(direction),depth_cube_type,depth_cube_sampled)};
                    let image=alloc();let sample=alloc();let combined=alloc();inst(&mut body,61,&[image_type,image,resource_vars[usize::from(texture)]]);inst(&mut body,61,&[sampler_type,sample,resource_vars[usize::from(sampler)]]);inst(&mut body,86,&[sampled_type,combined,image,sample]);
                    let lod=if level_zero{let zero=alloc();inst(&mut globals,43,&[1,zero,0]);Some(zero)}else{None};
                    if let Some(reference)=reference{if let Some(lod)=lod{inst(&mut body,90,&[1,value,combined,coordinate,id(reference),2,lod]);}else{inst(&mut body,89,&[1,value,combined,coordinate,id(reference)]);}}
                    else{let texel=alloc();if let Some(lod)=lod{inst(&mut body,88,&[4,texel,combined,coordinate,2,lod]);}else{inst(&mut body,87,&[4,texel,combined,coordinate]);}inst(&mut body,81,&[1,value,texel,0]);}
                }
                Op::DepthArrayGather{texture,sampler,uv,layer,reference}=>{
                    let layer_id=match layer{ArrayLayer::Fixed(layer)=>{let value=alloc();inst(&mut globals,43,&[1,value,(layer as f32).to_bits()]);value},ArrayLayer::Bounded{index,count}=>spirv_bounded_float(&mut body,&mut globals,&mut alloc,array_boolean.expect("depth gather layer boolean"),EXT,id(index),count)};
                    let coordinate=alloc();inst(&mut body,80,&[3,coordinate,id(uv),layer_id]);let image=alloc();let sample=alloc();let combined=alloc();
                    inst(&mut body,61,&[depth_array_type,image,resource_vars[usize::from(texture)]]);inst(&mut body,61,&[sampler_type,sample,resource_vars[usize::from(sampler)]]);inst(&mut body,86,&[depth_array_sampled,combined,image,sample]);inst(&mut body,97,&[4,value,combined,coordinate,id(reference)]);
                }
                Op::DepthArraySample{texture,sampler,uv,layer,reference,level_zero}=>{
                    let layer_id=match layer{ArrayLayer::Fixed(layer)=>{let value=alloc();inst(&mut globals,43,&[1,value,(layer as f32).to_bits()]);value},ArrayLayer::Bounded{index,count}=>spirv_bounded_float(&mut body,&mut globals,&mut alloc,array_boolean.expect("depth array index boolean"),EXT,id(index),count)};
                    let coordinate=alloc();inst(&mut body,80,&[3,coordinate,id(uv),layer_id]);let image=alloc();let sample=alloc();let combined=alloc();
                    inst(&mut body,61,&[depth_array_type,image,resource_vars[usize::from(texture)]]);inst(&mut body,61,&[sampler_type,sample,resource_vars[usize::from(sampler)]]);inst(&mut body,86,&[depth_array_sampled,combined,image,sample]);
                    let lod=if level_zero{let zero=alloc();inst(&mut globals,43,&[1,zero,0]);Some(zero)}else{None};
                    if let Some(reference)=reference{if let Some(lod)=lod{inst(&mut body,90,&[1,value,combined,coordinate,id(reference),2,lod]);}else{inst(&mut body,89,&[1,value,combined,coordinate,id(reference)]);}}
                    else{let texel=alloc();if let Some(lod)=lod{inst(&mut body,88,&[4,texel,combined,coordinate,2,lod]);}else{inst(&mut body,87,&[4,texel,combined,coordinate]);}inst(&mut body,81,&[1,value,texel,0]);}
                }
                Op::ColorGather {texture,sampler,uv,component,layer} => {
                    let image=alloc();let sample=alloc();let combined=alloc();let result=if node.kind==ValueKind::Scalar {alloc()}else{value};let channel=alloc();
                    inst(&mut globals,43,&[UINT,channel,u32::from(component)]);
                    let (image_type,sampled_type,coordinate)=if let Some(layer)=layer{
                        let index=match layer{ArrayLayer::Fixed(layer)=>{let id=alloc();inst(&mut globals,43,&[1,id,(layer as f32).to_bits()]);id},ArrayLayer::Bounded{index,count}=>spirv_bounded_float(&mut body,&mut globals,&mut alloc,array_boolean.expect("color gather layer boolean"),EXT,id(index),count)};
                        let coordinate=alloc();inst(&mut body,80,&[3,coordinate,id(uv),index]);
                        (image_array_type,sampled_array_type,coordinate)
                    }else{(image_type,sampled_type,id(uv))};
                    inst(&mut body,61,&[image_type,image,resource_vars[usize::from(texture)]]);
                    inst(&mut body,61,&[sampler_type,sample,resource_vars[usize::from(sampler)]]);
                    inst(&mut body,86,&[sampled_type,combined,image,sample]);
                    inst(&mut body,96,&[4,result,combined,coordinate,channel]);
                    if node.kind==ValueKind::Scalar {
                        let weight=alloc();let weights=alloc();inst(&mut globals,43,&[1,weight,0.25f32.to_bits()]);inst(&mut globals,44,&[4,weights,weight,weight,weight,weight]);
                        inst(&mut body,148,&[1,value,result,weights]);
                    }
                }
                Op::DepthGather { texture, sampler, uv, reference } => {
                    let image=alloc();let sample=alloc();let combined=alloc();let result=if node.kind==ValueKind::Scalar {alloc()}else{value};
                    inst(&mut body, 61, &[depth_image_type, image, resource_vars[usize::from(texture)]]);
                    inst(&mut body, 61, &[sampler_type, sample, resource_vars[usize::from(sampler)]]);
                    inst(&mut body, 86, &[depth_sampled_type, combined, image, sample]);
                    inst(&mut body, 97, &[4, result, combined, id(uv), id(reference)]);
                    if node.kind==ValueKind::Scalar {
                        let weight=alloc();let weights=alloc();inst(&mut globals,43,&[1,weight,0.25f32.to_bits()]);inst(&mut globals,44,&[4,weights,weight,weight,weight,weight]);
                        inst(&mut body,148,&[1,value,result,weights]);
                    }
                }
                Op::DepthValue { texture, sampler, uv, level_zero } => {
                    let image = alloc(); let sample = alloc(); let combined = alloc(); let texel = alloc();
                    inst(&mut body, 61, &[depth_image_type, image, resource_vars[usize::from(texture)]]);
                    inst(&mut body, 61, &[sampler_type, sample, resource_vars[usize::from(sampler)]]);
                    inst(&mut body, 86, &[depth_sampled_type, combined, image, sample]);
                    if level_zero {
                        let zero = alloc(); inst(&mut globals, 43, &[1, zero, 0]);
                        inst(&mut body, 88, &[4, texel, combined, id(uv), 2, zero]);
                    } else { inst(&mut body, 87, &[4, texel, combined, id(uv)]); }
                    inst(&mut body, 81, &[ty, value, texel, 0]);
                }
                Op::DepthSample { texture, sampler, uv, reference, level_zero } => {
                    let image = alloc();
                    let sample = alloc();
                    let combined = alloc();
                    inst(&mut body, 61, &[depth_image_type, image, resource_vars[usize::from(texture)]]);
                    inst(&mut body, 61, &[sampler_type, sample, resource_vars[usize::from(sampler)]]);
                    inst(&mut body, 86, &[depth_sampled_type, combined, image, sample]);
                    if level_zero {
                        let zero = alloc(); inst(&mut globals, 43, &[1, zero, 0]);
                        inst(&mut body, 90, &[ty, value, combined, id(uv), id(reference), 2, zero]);
                    } else { inst(&mut body, 89, &[ty, value, combined, id(uv), id(reference)]); }
                }
                Op::Uniform(binding) => {
                    let pointer = alloc();
                    inst(&mut body, 65, &[uniform_ptr[node.kind.lanes() - 1], pointer, resource_vars[usize::from(binding)], ZERO]);
                    inst(&mut body, 61, &[ty, value, pointer]);
                }
                Op::PaletteLoad { binding, index } => {
                    let index = match index {
                        ArrayLayer::Fixed(index) => { let id = alloc(); inst(&mut globals, 43, &[UINT, id, index]); id }
                        ArrayLayer::Bounded { index, count } => {
                            let integral = spirv_bounded_float(&mut body, &mut globals, &mut alloc, array_boolean.expect("palette index boolean allocated"), EXT, id(index), count);
                            let result = alloc(); inst(&mut body, 109, &[UINT, result, integral]); result
                        }
                    };
                    let pointer = alloc();
                    inst(&mut body, 65, &[uniform_ptr[3], pointer, resource_vars[usize::from(binding)], ZERO, index]);
                    inst(&mut body, 61, &[ty, value, pointer]);
                }
                Op::PaletteTransform { matrix, index, value: input } => {
                    let index = match index {
                        ArrayLayer::Fixed(index) => {
                            let id = alloc();
                            inst(&mut globals, 43, &[UINT, id, index]);
                            id
                        }
                        ArrayLayer::Bounded { index, count } => {
                            let integral = spirv_bounded_float(&mut body, &mut globals, &mut alloc, array_boolean.expect("palette index boolean allocated"), EXT, id(index), count);
                            let result = alloc();
                            inst(&mut body, 109, &[UINT, result, integral]);
                            result
                        }
                    };
                    let pointer = alloc();
                    let loaded = alloc();
                    let (slot, matrix_type) = if matches!(self.bindings[usize::from(matrix)], Some(BindingKind::UniformMat3Array(_))) { (5, matrix3_type) } else { (4, matrix_type) };
                    inst(&mut body, 65, &[uniform_ptr[slot], pointer, resource_vars[usize::from(matrix)], ZERO, index]);
                    inst(&mut body, 61, &[matrix_type, loaded, pointer]);
                    inst(&mut body, 145, &[ty, value, loaded, id(input)]);
                }
                Op::MatrixTransform { matrix, value: input } => {
                    let pointer = alloc();
                    let loaded = alloc();
                    let (index, matrix_type) = if self.bindings[usize::from(matrix)] == Some(BindingKind::UniformMat3) { (5, matrix3_type) } else { (4, matrix_type) };
                    inst(&mut body, 65, &[uniform_ptr[index], pointer, resource_vars[usize::from(matrix)], ZERO]);
                    inst(&mut body, 61, &[matrix_type, loaded, pointer]);
                    inst(&mut body, 145, &[ty, value, loaded, id(input)]);
                }
            }
        }
        let coverage_value=coverage.map(|(index,samples)|{
            let integral=spirv_bounded_float(&mut body,&mut globals,&mut alloc,boolean.expect("coverage boolean type"),EXT,id(index),1u32<<samples);
            let mask=alloc();inst(&mut body,109,&[UINT,mask,integral]);mask
        });
        let sanitized_depth = if let StageOutput::FragmentDepth(_, index) | StageOutput::FragmentAdvanced {depth:Some(index),..} = output {
            let zero = alloc(); let one = alloc();
            inst(&mut globals, 43, &[1, zero, 0]);
            inst(&mut globals, 43, &[1, one, 1.0f32.to_bits()]);
            let boolean = boolean.expect("depth classification type declared");
            let nan = alloc(); let infinite = alloc(); let nonfinite = alloc();
            let safe = alloc(); let clamped = alloc();
            inst(&mut body, 156, &[boolean, nan, id(index)]);
            inst(&mut body, 157, &[boolean, infinite, id(index)]);
            inst(&mut body, 166, &[boolean, nonfinite, nan, infinite]);
            inst(&mut body, 169, &[1, safe, nonfinite, one, id(index)]);
            inst(&mut body, 12, &[1, clamped, EXT, 43, safe, zero, one]); // FClamp
            Some(clamped)
        } else { None };
        if let (Some(PointOutput::Dynamic {index,maximum}),Some((_,point_value,_)))=(point_size,point_ids) {
            let one=alloc();let max=alloc();
            inst(&mut globals,43,&[1,one,1.0f32.to_bits()]);inst(&mut globals,43,&[1,max,f32::from(maximum).to_bits()]);
            let boolean=boolean.expect("dynamic point size classification type");
            let nan=alloc();let infinite=alloc();let nonfinite=alloc();let safe=alloc();
            inst(&mut body,156,&[boolean,nan,id(index)]);
            inst(&mut body,157,&[boolean,infinite,id(index)]);
            inst(&mut body,166,&[boolean,nonfinite,nan,infinite]);
            inst(&mut body,169,&[1,safe,nonfinite,one,id(index)]);
            inst(&mut body,12,&[1,point_value,EXT,43,safe,one,max]);
        }
        let mut words = vec![0x0723_0203, 0x0001_0000, 0, next, 0];
        inst(&mut words, 17, &[1]);
        if sample_index.is_some()||!output.is_vertex()&&self.inputs.iter().enumerate().any(|(i,input)|input.is_some()&&self.input_interpolation[i].samples_per_fragment()){inst(&mut words,17,&[35]);} // SampleRateShading
        if has_query { inst(&mut words, 17, &[50]); }
        if self.bindings.contains(&Some(BindingKind::ColorTextureCubeArray))||self.bindings.contains(&Some(BindingKind::DepthTextureCubeArray)){inst(&mut words,17,&[45]);}
        if self.bindings.contains(&Some(BindingKind::ColorTexture1d)) || self.bindings.contains(&Some(BindingKind::ColorTexture1dArray)) { inst(&mut words, 17, &[43]); } // Shader capability
        let mut import = vec![EXT];
        import.extend(string_words("GLSL.std.450"));
        inst(&mut words, 11, &import);
        inst(&mut words, 14, &[0, 1]); // Logical / GLSL450
        let mut entry = vec![if output.is_vertex() { 0 } else { 4 }, MAIN];
        entry.extend(string_words(if output.is_vertex() { "gpu_vertex" } else { "gpu_fragment" }));
        entry.extend(interface);
        inst(&mut words, 15, &entry);
        if !output.is_vertex() { inst(&mut words, 16, &[MAIN, 7]); } // OriginUpperLeft
        if depth_variable.is_some() { inst(&mut words, 16, &[MAIN, 12]); } // DepthReplacing
        words.extend(annotations);
        words.extend(globals);
        inst(&mut words, 54, &[5, MAIN, 0, 6]);
        inst(&mut words, 248, &[LABEL]);
        words.extend(body);
        match output {
            StageOutput::Fragment(index) => inst(&mut words, 62, &[OUT, id(index)]),
            StageOutput::FragmentDepth(color, _) => {
                inst(&mut words, 62, &[OUT, id(color)]);
                inst(&mut words, 62, &[depth_variable.expect("depth output declared"), sanitized_depth.expect("depth value computed")]);
            }
            StageOutput::DepthCutout(alpha, threshold) => {
                let (boolean, _, condition, discard, merge) = cutout_ids.expect("depth cutoff IDs allocated");
                inst(&mut words, 184, &[boolean, condition, id(alpha), id(threshold)]);
                inst(&mut words, 247, &[merge, 0]);
                inst(&mut words, 250, &[condition, discard, merge]);
                inst(&mut words, 248, &[discard]);
                inst(&mut words, 252, &[]); // Kill
                inst(&mut words, 248, &[merge]);
            }
            StageOutput::FragmentCutout(index, threshold) => {
                let (boolean, alpha, condition, discard, merge) = cutout_ids.expect("cutout IDs allocated");
                inst(&mut words, 81, &[1, alpha, id(index), 3]); // alpha component
                inst(&mut words, 184, &[boolean, condition, alpha, id(threshold)]); // FOrdLessThan
                inst(&mut words, 247, &[merge, 0]); // SelectionMerge
                inst(&mut words, 250, &[condition, discard, merge]);
                inst(&mut words, 248, &[discard]);
                inst(&mut words, 252, &[]); // Kill
                inst(&mut words, 248, &[merge]);
                inst(&mut words, 62, &[OUT, id(index)]);
            }
            StageOutput::FragmentPair(first, second) => {
                inst(&mut words, 62, &[OUT, id(first)]);
                inst(&mut words, 62, &[pair_output.expect("pair output allocated"), id(second)]);
            }
            StageOutput::FragmentColors(colors) => {
                inst(&mut words, 62, &[OUT, id(colors[0])]);
                for (&variable, &index) in extra_outputs.iter().zip(&colors[1..]) {
                    inst(&mut words, 62, &[variable, id(index)]);
                }
            }
            StageOutput::FragmentAdvanced {colors,depth,cutout,..} => {
                if let Some((alpha,threshold))=cutout {
                    let (boolean,_,condition,discard,merge)=cutout_ids.expect("advanced cutout IDs allocated");
                    inst(&mut words,184,&[boolean,condition,id(alpha),id(threshold)]);
                    inst(&mut words,247,&[merge,0]);
                    inst(&mut words,250,&[condition,discard,merge]);
                    inst(&mut words,248,&[discard]);
                    inst(&mut words,252,&[]);
                    inst(&mut words,248,&[merge]);
                }
                if let Some(&first)=colors.first(){inst(&mut words,62,&[OUT,id(first)]);}
                for (&variable,&index) in extra_outputs.iter().zip(colors.iter().skip(1)) {inst(&mut words,62,&[variable,id(index)]);}
                if depth.is_some(){inst(&mut words,62,&[depth_variable.expect("depth output declared"),sanitized_depth.expect("depth value computed")]);}
                if let (Some((variable,_,_,element_type_pointer,_,element)),Some(value))=(coverage_ids,coverage_value){inst(&mut words,65,&[element_type_pointer,element,variable,ZERO]);inst(&mut words,62,&[element,value]);}
            }
            StageOutput::Vertex { position, .. } => {
                inst(&mut words, 65, &[14, POSITION_POINTER, OUT_BLOCK, ZERO]);
                inst(&mut words, 62, &[POSITION_POINTER, id(position)]);
                if let Some((one, point_value, pointer)) = point_ids {
                    inst(&mut words, 65, &[11, pointer, OUT_BLOCK, one]);
                    inst(&mut words, 62, &[pointer, point_value]);
                }
                for (variable, index) in vertex_outputs { inst(&mut words, 62, &[variable, id(index)]); }
            }
        }
        inst(&mut words, 253, &[]);
        inst(&mut words, 56, &[]);
        words
    }
}

fn metal_bounded_uint(source: &mut String, layer: ArrayLayer) {
    match layer {
        ArrayLayer::Fixed(layer) => { let _ = write!(source, "{layer}u"); }
        ArrayLayer::Bounded { index, count } => {
            // Bit classification before conversion remains explicit under finite-math optimization.
            let _ = write!(source, "uint(clamp((as_type<uint>(n{index}) & 0x7f800000u) == 0x7f800000u ? 0.0f : n{index}, 0.0f, {}.0f))", count - 1);
        }
    }
}

fn spirv_bounded_float(body: &mut Vec<u32>, globals: &mut Vec<u32>, mut alloc: impl FnMut() -> u32, boolean: u32, ext: u32, index: u32, count: u32) -> u32 {
    let zero = alloc();
    let maximum = alloc();
    inst(globals, 43, &[1, zero, 0]);
    inst(globals, 43, &[1, maximum, ((count - 1) as f32).to_bits()]);
    let nan = alloc();
    let infinite = alloc();
    let nonfinite = alloc();
    let safe = alloc();
    let clamped = alloc();
    let integral = alloc();
    inst(body, 156, &[boolean, nan, index]); // OpIsNan
    inst(body, 157, &[boolean, infinite, index]); // OpIsInf
    inst(body, 166, &[boolean, nonfinite, nan, infinite]); // OpLogicalOr
    inst(body, 169, &[1, safe, nonfinite, zero, index]); // OpSelect
    inst(body, 12, &[1, clamped, ext, 43, safe, zero, maximum]);
    inst(body, 12, &[1, integral, ext, 8, clamped]);
    integral
}

fn selection_types(nodes: &[Node], globals: &mut Vec<u32>, boolean: u32, mut alloc: impl FnMut() -> u32) -> [u32; 4] {
    let mut types = [boolean, 0, 0, 0];
    for node in nodes {
        if matches!(node.op, Op::Select(..)|Op::SelectComponents(..)) && node.kind.lanes() > 1 {
            let index = node.kind.lanes() - 1;
            if types[index] == 0 {
                types[index] = alloc();
                inst(globals, 23, &[types[index], boolean, node.kind.lanes() as u32]);
            }
        }
    }
    types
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
    fn array_gradient_bounds_and_types() {
        let mut graph=Graph::new().unwrap();
        let sampler=graph.sampler(0).unwrap();
        let array=graph.texture2d_array(1).unwrap();
        let cube=graph.texture_cube_array(2).unwrap();
        let uv=graph.constant::<Float2>(&[0.5,0.5]).unwrap();
        let direction=graph.constant::<Float3>(&[1.0,0.0,0.0]).unwrap();
        let index=graph.constant::<Float>(&[99.0]).unwrap();
        let first=graph.sample_array_dynamic_grad(array,sampler,uv,index,3,uv,uv).unwrap();
        let second=graph.sample_cube_array_grad(cube,sampler,direction,1,direction,direction).unwrap();
        let result=graph.mul(first,second).unwrap();
        let shader=graph.fragment(result).unwrap();
        assert_eq!(shader.bindings.iter().find(|value|value.binding==1).unwrap().minimum_layers,3);
        assert_eq!(shader.bindings.iter().find(|value|value.binding==2).unwrap().minimum_layers,12);
        assert!(shader.metal.contains("gradient2d(")&&shader.metal.contains("gradientcube("));
        assert!(crate::api::ShaderSource::SpirV(&shader.spirv).validate_structure().is_ok());
        assert!(graph.sample_cube_array_grad(cube,sampler,direction,5461,direction,direction).is_err());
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
