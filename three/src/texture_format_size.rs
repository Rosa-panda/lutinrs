//! Pure byte-layout equivalent of r188 TextureUtils.getByteLength with typed
//! Three.js format/type constants. No backend allocation, codec decoding,
//! GPU upload or assumption that a given device supports a particular format.
use crate::{TextureLayout,TextureUtils,UtilsError};

macro_rules! numeric_texture_enum {
    ($name:ident {$($variant:ident=$value:literal),+$(,)?}) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
        #[repr(u32)]
        pub enum $name {$($variant=$value),+}
        impl TryFrom<u32> for $name{
            type Error=UtilsError;
            fn try_from(value:u32)->Result<Self,Self::Error>{
                match value{$($value=>Ok(Self::$variant),)+_=>Err(UtilsError::InvalidLayout)}
            }
        }
        impl From<$name> for u32{fn from(value:$name)->Self{value as u32}}
    };
}

// Numeric values correspond to pinned r188 src/constants.js. Only the actual
// formats/types accepted by TextureUtils.getByteLength are included.
numeric_texture_enum!(ThreeTextureType{
    UnsignedByte=1009,Byte=1010,Short=1011,UnsignedShort=1012,
    Int=1013,UnsignedInt=1014,Float=1015,HalfFloat=1016,
    UnsignedShort4444=1017,UnsignedShort5551=1018,
    UnsignedInt5999=35902,UnsignedInt101111=35899,
});
numeric_texture_enum!(ThreeTextureFormat{
    Alpha=1021,Rgb=1022,Rgba=1023,Red=1028,RedInteger=1029,
    Rg=1030,RgInteger=1031,RgbaInteger=1033,
    RgbS3tcDxt1=33776,RgbaS3tcDxt1=33777,RgbaS3tcDxt3=33778,RgbaS3tcDxt5=33779,
    RgbPvrtc4bppV1=35840,RgbPvrtc2bppV1=35841,RgbaPvrtc4bppV1=35842,RgbaPvrtc2bppV1=35843,
    RgbEtc1=36196,RgbEtc2=37492,RgbaEtc2Eac=37496,
    R11Eac=37488,SignedR11Eac=37489,Rg11Eac=37490,SignedRg11Eac=37491,
    RgbaAstc4x4=37808,RgbaAstc5x4=37809,RgbaAstc5x5=37810,RgbaAstc6x5=37811,
    RgbaAstc6x6=37812,RgbaAstc8x5=37813,RgbaAstc8x6=37814,RgbaAstc8x8=37815,
    RgbaAstc10x5=37816,RgbaAstc10x6=37817,RgbaAstc10x8=37818,RgbaAstc10x10=37819,
    RgbaAstc12x10=37820,RgbaAstc12x12=37821,
    RgbaBptc=36492,RgbBptcSigned=36494,RgbBptcUnsigned=36495,
    RedRgtc1=36283,SignedRedRgtc1=36284,RedGreenRgtc2=36285,SignedRedGreenRgtc2=36286,
});
use ThreeTextureFormat as F;
use ThreeTextureType as T;

fn scalar_width(kind:T)->Option<usize>{
    Some(match kind{
        T::UnsignedByte|T::Byte=>1,
        T::Short|T::UnsignedShort|T::HalfFloat=>2,
        T::Int|T::UnsignedInt|T::Float=>4,
        _=>return None,
    })
}
fn components(format:F)->Option<usize>{
    Some(match format{
        F::Alpha|F::Red|F::RedInteger=>1,
        F::Rg|F::RgInteger=>2,
        F::Rgb=>3,
        F::Rgba|F::RgbaInteger=>4,
        _=>return None,
    })
}
fn integer_format(format:F)->bool{matches!(format,F::RedInteger|F::RgInteger|F::RgbaInteger)}
fn integer_type(kind:T)->bool{matches!(kind,T::UnsignedByte|T::Byte|T::Short|T::UnsignedShort|T::Int|T::UnsignedInt)}

impl TextureUtils{
    /// Byte length of a tightly packed single 2D level in a concrete r188
    /// format/type layout. Invalid dimensions, incompatible packed channel
    /// counts, integer/float combinations and overflowing sizes return errors.
    /// Compressed formats use their block layout rather than scalar type,
    /// just as r188; the provided type must still be a known texture type.
    /// Does not include row alignment, layer/depth, mip chains or GPU memory.
    pub fn get_byte_length_for_three_format(
        width:usize,height:usize,format:F,kind:T,
    )->Result<usize,UtilsError>{
        if width==0||height==0{return Err(UtilsError::InvalidLayout);}
        if let Some(channels)=components(format){
            // r188 AlphaFormat always reports one byte per texel. Only accept
            // that explicitly supported byte layout; no fake float alpha size.
            if format==F::Alpha&&!matches!(kind,T::UnsignedByte|T::Byte){return Err(UtilsError::InvalidLayout);}
            if integer_format(format)&&!integer_type(kind){return Err(UtilsError::InvalidLayout);}
            let layout=if let Some(bytes_per_component)=scalar_width(kind){
                TextureLayout::Uncompressed{channels,bytes_per_component}
            }else{
                let (required,bytes_per_pixel)=match kind{
                    T::UnsignedShort4444|T::UnsignedShort5551=>(4,2),
                    T::UnsignedInt5999|T::UnsignedInt101111=>(3,4),
                    _=>return Err(UtilsError::InvalidLayout),
                };
                if required!=channels{return Err(UtilsError::InvalidLayout);}
                TextureLayout::Packed{bytes_per_pixel}
            };
            return Self::get_byte_length(width,height,layout);
        }

        // PVRTC V1 minimum encoded extent is 16x8 at 2 bpp, or 8x8 at
        // 4 bpp. Admit ordinary power-of-two dimensions only, not a
        // fractional byte length for an invalid odd-width request.
        let pvrtc=match format{
            F::RgbPvrtc2bppV1|F::RgbaPvrtc2bppV1=>Some((16usize,8usize,4usize)),
            F::RgbPvrtc4bppV1|F::RgbaPvrtc4bppV1=>Some((8usize,8usize,2usize)),
            _=>None,
        };
        if let Some((min_w,min_h,divisor))=pvrtc{
            if !width.is_power_of_two()||!height.is_power_of_two(){return Err(UtilsError::InvalidLayout);}
            return width.max(min_w).checked_mul(height.max(min_h))
                .map(|n|n/divisor).ok_or(UtilsError::Limit);
        }
        let (block_width,block_height,bytes_per_block)=match format{
            F::RgbS3tcDxt1|F::RgbaS3tcDxt1|F::RgbEtc1|F::RgbEtc2
            |F::R11Eac|F::SignedR11Eac|F::RedRgtc1|F::SignedRedRgtc1=>(4,4,8),
            F::RgbaS3tcDxt3|F::RgbaS3tcDxt5|F::RgbaEtc2Eac|F::Rg11Eac|F::SignedRg11Eac
            |F::RgbaBptc|F::RgbBptcSigned|F::RgbBptcUnsigned|F::RedGreenRgtc2|F::SignedRedGreenRgtc2=>(4,4,16),
            F::RgbaAstc4x4=>(4,4,16),F::RgbaAstc5x4=>(5,4,16),
            F::RgbaAstc5x5=>(5,5,16),F::RgbaAstc6x5=>(6,5,16),
            F::RgbaAstc6x6=>(6,6,16),F::RgbaAstc8x5=>(8,5,16),
            F::RgbaAstc8x6=>(8,6,16),F::RgbaAstc8x8=>(8,8,16),
            F::RgbaAstc10x5=>(10,5,16),F::RgbaAstc10x6=>(10,6,16),
            F::RgbaAstc10x8=>(10,8,16),F::RgbaAstc10x10=>(10,10,16),
            F::RgbaAstc12x10=>(12,10,16),F::RgbaAstc12x12=>(12,12,16),
            _=>return Err(UtilsError::InvalidLayout),
        };
        Self::get_byte_length(width,height,TextureLayout::Blocks{block_width,block_height,bytes_per_block})
    }

    /// Same checked layout contract for actual serialized Three.js numeric
    /// constants. Unknown format and type codes never silently default.
    pub fn get_byte_length_for_three_constants(
        width:usize,height:usize,format:u32,kind:u32,
    )->Result<usize,UtilsError>{
        Self::get_byte_length_for_three_format(width,height,F::try_from(format)?,T::try_from(kind)?)
    }
}
