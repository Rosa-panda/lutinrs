//! Exact numeric data-boundary adapters for ordinary native Three.js style enums.
//! Values match pinned r188 src/constants.js, not Rust discriminant order.
//! These conversions describe authored data, not backend feature support.
use crate::{MaterialSide,Blending,BlendEquation,BlendFactor,DepthFunction,StencilOperation,NormalMapType,DepthPacking,Wrapping,TextureFilter,TextureMapping,BufferUsage,ToneMapping,TriangleDrawMode,PixelFormat,ThreeTextureFormat,ThreeTextureType,UniformUsage,ShadowMapType,ColorSpace,ColorTransfer};

/// Convert a Three.js r188 numeric constant into a supported native typed enum,
/// or return its corresponding Three.js number. Unsupported values and purely
/// native variants are None rather than guessed or silently collapsed.
pub trait R188NumericConstant:Sized{
    fn from_r188_id(id:u32)->Option<Self>;
    fn r188_id(self)->Option<u32>;
}
macro_rules! numeric {
    ($ty:ty {$($variant:ident=$number:literal),+ $(,)?} $(; $native:ident)?)=>{
        impl R188NumericConstant for $ty{
            fn from_r188_id(id:u32)->Option<Self>{match id{$($number=>Some(Self::$variant),)+_=>None}}
            fn r188_id(self)->Option<u32>{match self{$(Self::$variant=>Some($number),)+$(Self::$native=>None,)?}}
        }
    }
}
numeric!(MaterialSide{Front=0,Back=1,Double=2});
numeric!(Blending{None=0,Normal=1,Additive=2,Subtractive=3,Multiply=4,Custom=5});
numeric!(BlendEquation{Add=100,Subtract=101,ReverseSubtract=102,Min=103,Max=104});
numeric!(BlendFactor{Zero=200,One=201,SrcColor=202,OneMinusSrcColor=203,SrcAlpha=204,OneMinusSrcAlpha=205,DstAlpha=206,OneMinusDstAlpha=207,DstColor=208,OneMinusDstColor=209,SrcAlphaSaturate=210,ConstantColor=211,OneMinusConstantColor=212,ConstantAlpha=213,OneMinusConstantAlpha=214});
numeric!(DepthFunction{Never=0,Always=1,Less=2,LessEqual=3,Equal=4,GreaterEqual=5,Greater=6,NotEqual=7});
numeric!(StencilOperation{Zero=0,Keep=7680,Replace=7681,Increment=7682,Decrement=7683,IncrementWrap=34055,DecrementWrap=34056,Invert=5386});
numeric!(NormalMapType{TangentSpace=0,ObjectSpace=1});
numeric!(DepthPacking{Basic=3200,Rgba=3201,Rgb=3202,Rg=3203});
numeric!(Wrapping{Repeat=1000,ClampToEdge=1001,MirroredRepeat=1002});
numeric!(TextureFilter{Nearest=1003,NearestMipmapNearest=1004,NearestMipmapLinear=1005,Linear=1006,LinearMipmapNearest=1007,LinearMipmapLinear=1008});
numeric!(TextureMapping{Uv=300,CubeReflection=301,CubeRefraction=302,EquirectangularReflection=303,EquirectangularRefraction=304}; CubeUvReflection);
numeric!(BufferUsage{Static=35044,Dynamic=35048,Stream=35040});
numeric!(UniformUsage{Static=35044,Dynamic=35048,Stream=35040});
numeric!(ToneMapping{NoToneMapping=0,Linear=1,Reinhard=2,Cineon=3,AcesFilmic=4,AgX=6,Neutral=7}; LegacyStudio);
numeric!(TriangleDrawMode{Triangles=0,Strip=1,Fan=2});
numeric!(PixelFormat{Red=1028,RedGreen=1030,Rgb=1022,Rgba=1023,Depth=1026});

// A native depth comparison also serves stencil state, but the authored
// stencil constants have different numeric IDs; do not conflate the two.
impl DepthFunction{
    pub fn from_r188_stencil_id(id:u32)->Option<Self>{match id{
        512=>Some(Self::Never),513=>Some(Self::Less),514=>Some(Self::Equal),
        515=>Some(Self::LessEqual),516=>Some(Self::Greater),517=>Some(Self::NotEqual),
        518=>Some(Self::GreaterEqual),519=>Some(Self::Always),_=>None,
    }}
    pub fn r188_stencil_id(self)->u32{match self{
        Self::Never=>512,Self::Less=>513,Self::Equal=>514,Self::LessEqual=>515,
        Self::Greater=>516,Self::NotEqual=>517,Self::GreaterEqual=>518,Self::Always=>519,
    }}
}
impl R188NumericConstant for ThreeTextureFormat{
    fn from_r188_id(id:u32)->Option<Self>{Self::try_from(id).ok()}
    fn r188_id(self)->Option<u32>{Some(self.into())}
}
impl R188NumericConstant for ThreeTextureType{
    fn from_r188_id(id:u32)->Option<Self>{Self::try_from(id).ok()}
    fn r188_id(self)->Option<u32>{Some(self.into())}
}

impl R188NumericConstant for ShadowMapType{
    fn from_r188_id(id:u32)->Option<Self>{Self::from_three_id(id).ok()}
    fn r188_id(self)->Option<u32>{Some(self.three_id())}
}

/// Exact r188 string names for ordinary authored native data. Native-only
/// variants have no upstream r188 constant and return None.
pub trait R188StringConstant:Sized{
    fn from_r188_name(name:&str)->Option<Self>;
    fn r188_name(self)->Option<&'static str>;
}
impl R188StringConstant for ColorSpace{
    fn from_r188_name(name:&str)->Option<Self>{match name{
        ""=>Some(Self::NoColorSpace),"srgb"=>Some(Self::Srgb),
        "srgb-linear"=>Some(Self::LinearSrgb),_=>None,
    }}
    fn r188_name(self)->Option<&'static str>{match self{
        Self::NoColorSpace=>Some(""),Self::Srgb=>Some("srgb"),
        Self::LinearSrgb=>Some("srgb-linear"),
        Self::LinearDisplayP3|Self::DisplayP3=>None,
    }}
}
impl R188StringConstant for ColorTransfer{
    fn from_r188_name(name:&str)->Option<Self>{match name{
        "linear"=>Some(Self::Linear),"srgb"=>Some(Self::Srgb),_=>None,
    }}
    fn r188_name(self)->Option<&'static str>{Some(match self{
        Self::Linear=>"linear",Self::Srgb=>"srgb",
    })}
}
