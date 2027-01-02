//! Explicit CPU decode of unsigned BC1/BC2/BC3/BC4/BC5 texture blocks.
//! Based on public Microsoft block compression format contracts; this Rust
//! implementation is independent of a GPU, DDS container or external codec.
//! https://learn.microsoft.com/en-us/windows/win32/direct3d10/d3d10-graphics-programming-guide-resources-block-compression
use crate::{ColorSpace,CompressedMip,PixelFormat,Source,SourceData,TexelData,Texture,TextureError,TextureImage,TextureMapping,TextureMipKind};
use std::sync::Arc;
const MAX_PIXELS:usize=16_777_216;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Bc{Bc1,Bc1Rgb,Bc2,Bc3,Bc4,Bc5}
impl Bc{
    fn parse(format:&str)->Result<(Self,bool),TextureError>{
        let (name,srgb)=format.strip_suffix("-SRGB").or_else(||format.strip_suffix("_SRGB")).map_or((format,false),|n|(n,true));
        let kind=match name{
            "BC1"|"BC1_UNORM"|"DXT1"=>Self::Bc1,
            "BC1-RGB"|"DXT1-RGB"=>Self::Bc1Rgb,
            "BC2"|"BC2_UNORM"|"DXT3"=>Self::Bc2,
            "BC3"|"BC3_UNORM"|"DXT5"=>Self::Bc3,
            "BC4"|"BC4_UNORM"=>Self::Bc4,
            "BC5"|"BC5_UNORM"=>Self::Bc5,
            _=>return Err(TextureError::UnsupportedFeature("unsigned BC1-5 CPU subset")),
        };
        if srgb&&matches!(kind,Self::Bc4|Self::Bc5){return Err(TextureError::InvalidData);}Ok((kind,srgb))
    }
    fn block_bytes(self)->usize{if matches!(self,Self::Bc1|Self::Bc1Rgb|Self::Bc4){8}else{16}}
    fn format(self)->PixelFormat{match self{Self::Bc4=>PixelFormat::Red,Self::Bc5=>PixelFormat::RedGreen,_=>PixelFormat::Rgba}}
}
fn rgb565(value:u16)->[u8;4]{
    let r=((value>>11)&31)as u8;let g=((value>>5)&63)as u8;let b=(value&31)as u8;
    [(r<<3)|(r>>2),(g<<2)|(g>>4),(b<<3)|(b>>2),255]
}
fn color_block(data:&[u8],force_four:bool,opaque_three:bool)->[[u8;4];16]{
    let a=u16::from_le_bytes([data[0],data[1]]);let b=u16::from_le_bytes([data[2],data[3]]);
    let c0=rgb565(a);let c1=rgb565(b);
    let mix=|a:[u8;4],b:[u8;4],wa:u16,wb:u16,d:u16|std::array::from_fn(|c|((u16::from(a[c])*wa+u16::from(b[c])*wb)/d)as u8);
    let colors=if a>b||force_four{[c0,c1,mix(c0,c1,2,1,3),mix(c0,c1,1,2,3)]}
        else{[c0,c1,mix(c0,c1,1,1,2),[0,0,0,if opaque_three{255}else{0}]]};
    let bits=u32::from_le_bytes([data[4],data[5],data[6],data[7]]);
    std::array::from_fn(|i|colors[((bits>>(i*2))&3)as usize])
}
fn channel_block(data:&[u8])->[u8;16]{
    let a=data[0];let b=data[1];let mut table=[0u8;8];table[0]=a;table[1]=b;
    if a>b{for j in 1..=6{table[j+1]=((u16::from(a)*(7-j as u16)+u16::from(b)*j as u16)/7)as u8;}}
    else{for j in 1..=4{table[j+1]=((u16::from(a)*(5-j as u16)+u16::from(b)*j as u16)/5)as u8;}table[6]=0;table[7]=255;}
    let mut bits=0u64;for (i,&v)in data[2..8].iter().enumerate(){bits|=u64::from(v)<<(i*8);}
    std::array::from_fn(|i|table[((bits>>(i*3))&7)as usize])
}
fn decode_block(kind:Bc,data:&[u8])->[[u8;4];16]{
    match kind{
        Bc::Bc1|Bc::Bc1Rgb=>color_block(data,false,kind==Bc::Bc1Rgb),
        Bc::Bc2=>{
            let mut out=color_block(&data[8..],true,false);
            for (i,p)in out.iter_mut().enumerate(){let a=(data[i/2]>>(4*(i%2)))&15;p[3]=(a<<4)|a;}out
        }
        Bc::Bc3=>{
            let mut out=color_block(&data[8..],true,false);let a=channel_block(data);
            for(i,p)in out.iter_mut().enumerate(){p[3]=a[i];}out
        }
        Bc::Bc4=>{let r=channel_block(data);std::array::from_fn(|i|[r[i],0,0,255])}
        Bc::Bc5=>{let r=channel_block(data);let g=channel_block(&data[8..]);std::array::from_fn(|i|[r[i],g[i],0,255])}
    }
}
impl CompressedMip{
    /// Decode one level (face/layer-major order), retaining red and red-green
    /// formats for BC4/BC5 rather than silently inventing normal-map Z.
    /// Edge blocks outside the declared dimensions are cropped, not exposed.
    pub fn decode_bc(&self,format:&str)->Result<TextureImage,TextureError>{
        let(kind,_)=Bc::parse(format)?;
        let(w,h,d)=(self.width as usize,self.height as usize,self.depth as usize);
        let count=w.checked_mul(h).and_then(|n|n.checked_mul(d)).filter(|&n|n>0&&n<=MAX_PIXELS).ok_or(TextureError::TooLarge)?;
        let bw=w.div_ceil(4);let bh=h.div_ceil(4);let block_bytes=kind.block_bytes();
        let expected=bw.checked_mul(bh).and_then(|n|n.checked_mul(d)).and_then(|n|n.checked_mul(block_bytes)).ok_or(TextureError::TooLarge)?;
        if self.data.len()!=expected{return Err(TextureError::InvalidData);}
        let channels=kind.format().channels();
        let mut pixels=vec![0u8;count.checked_mul(channels).ok_or(TextureError::TooLarge)?];
        for z in 0..d{for y in 0..bh{for x in 0..bw{
            let offset=((z*bh+y)*bw+x)*block_bytes;
            let block=decode_block(kind,&self.data[offset..offset+block_bytes]);
            for j in 0..4{for i in 0..4{
                let(px,py)=(x*4+i,y*4+j);if px>=w||py>=h{continue;}
                let i0=((z*h+py)*w+px)*channels;
                pixels[i0..i0+channels].copy_from_slice(&block[j*4+i][..channels]);
            }}
        }}}
        TextureImage::new(self.width,self.height,self.depth,kind.format(),TexelData::U8(pixels))
    }
}
impl Texture{
    /// Convert an explicitly selected compressed mip to an ordinary CPU
    /// texture. The caller specifies dimensional meaning (six layers may be
    /// an array or a cube); unused levels and compression metadata are not
    /// presented as an automatically preserved GPU mip chain.
    pub fn decode_bc_mip(&self,level:usize,kind:TextureMipKind)->Result<Texture,TextureError>{
        let SourceData::Compressed{format,mips}=&self.source.data else{return Err(TextureError::UnsupportedFeature("not BC compressed data"));};
        let (_,srgb)=Bc::parse(format)?;
        let image=mips.get(level).ok_or(TextureError::OutOfRange)?.decode_bc(format)?;
        let source=match kind{
            TextureMipKind::Image=>{if image.depth!=1{return Err(TextureError::InvalidSize);}SourceData::Image(image)}
            TextureMipKind::Array=>SourceData::Array(image),
            TextureMipKind::Volume=>SourceData::Volume(image),
            TextureMipKind::Cube=>{
                if image.depth!=6||image.width!=image.height{return Err(TextureError::InvalidSize);}
                let TexelData::U8(values)=image.data else{return Err(TextureError::InvalidData);};
                let mut faces=Vec::with_capacity(6);let slice=image.width as usize*image.height as usize*image.format.channels();
                for face in values.chunks_exact(slice){faces.push(TextureImage::new(image.width,image.height,1,image.format,TexelData::U8(face.to_vec()))?);}
                let faces:Box<[TextureImage;6]>=faces.into_boxed_slice().try_into().map_err(|_|TextureError::InvalidSize)?;
                SourceData::Cube(faces)
            }
        };
        let mut out=self.clone();out.source=Arc::new(Source::new(source));out.update_ranges.clear();
        if srgb{out.color_space=ColorSpace::Srgb;}
        if kind==TextureMipKind::Cube&&!matches!(out.mapping,TextureMapping::CubeReflection|TextureMapping::CubeRefraction){out.mapping=TextureMapping::CubeReflection;}
        out.generate_mipmaps=false;Ok(out)
    }
}
