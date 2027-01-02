//! Bounded PNG RGB/RGBA8 texture codec. Original Rust, references W3C PNG
//! and RFC 1950/1951 (zlib/DEFLATE). No OS or filesystem I/O.
use crate::{PixelFormat,TexelData,TextureError,TextureImage};
use crate::png::{adler32,crc32,chunk};
const MAX_PIXELS:usize=4_194_304;
const MAX_COMPRESSED:usize=64*1024*1024;

pub fn encode_png_rgba8(width:u32,height:u32,rgba:&[u8],srgb:bool)->Result<Vec<u8>,TextureError>{
    let count=(width as usize).checked_mul(height as usize).filter(|&n|n>0&&n<=MAX_PIXELS&&width<=4096&&height<=4096).ok_or(TextureError::TooLarge)?;
    if rgba.len()!=count*4{return Err(TextureError::InvalidData);}
    let row=width as usize*4;let mut raw=Vec::with_capacity(rgba.len()+height as usize);
    for bytes in rgba.chunks_exact(row){raw.push(0);raw.extend(bytes);}
    let mut z=Vec::with_capacity(raw.len()+raw.len().div_ceil(65535)*5+6);z.extend([0x78,0x01]);
    let n=raw.len().div_ceil(65535);
    for (i,block) in raw.chunks(65535).enumerate(){z.push(u8::from(i+1==n));let len=block.len()as u16;z.extend(len.to_le_bytes());z.extend((!len).to_le_bytes());z.extend(block);}
    z.extend(adler32(&raw).to_be_bytes());
    let mut out=Vec::new();out.extend(b"\x89PNG\r\n\x1a\n");
    let mut h=[0u8;13];h[..4].copy_from_slice(&width.to_be_bytes());h[4..8].copy_from_slice(&height.to_be_bytes());h[8]=8;h[9]=6;
    chunk(&mut out,b"IHDR",&h);if srgb{chunk(&mut out,b"sRGB",&[0]);}chunk(&mut out,b"IDAT",&z);chunk(&mut out,b"IEND",&[]);Ok(out)
}

struct Bits<'a>{bytes:&'a[u8],bit:usize}
impl Bits<'_>{
    fn read(&mut self,n:usize)->Result<u32,TextureError>{
        if n>24||self.bit.checked_add(n).is_none_or(|end|end>self.bytes.len().saturating_mul(8)){return Err(TextureError::InvalidData);}
        let mut out=0;for i in 0..n{out|=u32::from((self.bytes[self.bit/8]>>(self.bit%8))&1)<<i;self.bit+=1;}Ok(out)
    }
    fn align(&mut self){self.bit=self.bit.div_ceil(8)*8;}
}
/// Canonical prefix code lookup by bit length and reversed transmitted code.
/// Codes are read a bit at a time, bounded to 15 bits for every symbol.
struct Huffman{by_length:Vec<Vec<i16>>,max:usize}
impl Huffman{
    fn new(lengths:&[u8])->Result<Self,TextureError>{
        let max=usize::from(lengths.iter().copied().max().unwrap_or(0));
        if max>15{return Err(TextureError::InvalidData);}
        if max==0{return Ok(Self{by_length:vec![Vec::new()],max:0});}
        let mut counts=[0u32;16];for &l in lengths{if l>0{counts[l as usize]+=1;}}
        let mut remaining=1i32;for &count in counts.iter().skip(1){remaining=remaining*2-count as i32;if remaining<0{return Err(TextureError::InvalidData);}}
        let mut codes=[0u32;16];let mut code=0u32;for l in 1..=15{code=(code+counts[l-1])<<1;codes[l]=code;}
        let mut by_length:Vec<Vec<i16>>=(0..=max).map(|l|if counts[l]==0{Vec::new()}else{vec![-1;1usize<<l]}).collect();
        for (symbol,&l) in lengths.iter().enumerate(){if l==0{continue;}let l=l as usize;let code=codes[l];codes[l]+=1;
            if code>=(1u32<<l){return Err(TextureError::InvalidData);}
            let reverse=(code.reverse_bits()>>(32-l)) as usize;by_length[l][reverse]=i16::try_from(symbol).map_err(|_|TextureError::TooLarge)?;
        }
        Ok(Self{by_length,max})
    }
    fn symbol(&self,bits:&mut Bits<'_>)->Result<usize,TextureError>{
        let mut code=0usize;for l in 1..=self.max{code|=(bits.read(1)?as usize)<<(l-1);if let Some(&symbol)=self.by_length[l].get(code){if symbol>=0{return Ok(symbol as usize);}}}
        Err(TextureError::InvalidData)
    }
}
fn fixed_tables()->Result<(Huffman,Huffman),TextureError>{
    let lengths:Vec<_>=(0..288).map(|i|match i{0..=143=>8,144..=255=>9,256..=279=>7,_=>8}).collect();
    Ok((Huffman::new(&lengths)?,Huffman::new(&[5;32])?))
}
fn dynamic_tables(bits:&mut Bits<'_>)->Result<(Huffman,Huffman),TextureError>{
    let hlit=bits.read(5)?as usize+257;let hdist=bits.read(5)?as usize+1;let hclen=bits.read(4)?as usize+4;
    if hlit>286||hdist>32{return Err(TextureError::InvalidData);}
    let order=[16,17,18,0,8,7,9,6,10,5,11,4,12,3,13,2,14,1,15];let mut cl=[0u8;19];
    for &i in &order[..hclen]{cl[i]=bits.read(3)?as u8;}
    let table=Huffman::new(&cl)?;let total=hlit+hdist;let mut lens=Vec::with_capacity(total);
    while lens.len()<total{
        let symbol=table.symbol(bits)?;
        match symbol{
            0..=15=>lens.push(symbol as u8),
            16..=18=>{
                let (value,n)=match symbol{16=>(*lens.last().ok_or(TextureError::InvalidData)?,bits.read(2)?as usize+3),17=>(0,bits.read(3)?as usize+3),_=>(0,bits.read(7)?as usize+11)};
                if lens.len()+n>total{return Err(TextureError::InvalidData);}lens.resize(lens.len()+n,value);
            }
            _=>return Err(TextureError::InvalidData),
        }
    }
    if lens[256]==0{return Err(TextureError::InvalidData);}
    Ok((Huffman::new(&lens[..hlit])?,Huffman::new(&lens[hlit..])?))
}
fn inflate(z:&[u8],expected:usize)->Result<Vec<u8>,TextureError>{
    if z.len()<6||z.len()>MAX_COMPRESSED{return Err(TextureError::InvalidData);}
    let cmf=z[0];let flg=z[1];if cmf&0xf!=8||cmf>>4>7||(u16::from(cmf)*256+u16::from(flg))%31!=0||flg&32!=0{return Err(TextureError::InvalidData);}
    let deflate=&z[2..z.len()-4];let mut bits=Bits{bytes:deflate,bit:0};let mut out=Vec::with_capacity(expected);
    const LB:[usize;29]=[3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258];
    const LE:[usize;29]=[0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0];
    const DB:[usize;30]=[1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,1025,1537,2049,3073,4097,6145,8193,12289,16385,24577];
    const DE:[usize;30]=[0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13];
    let mut blocks=0usize;
    loop{
        blocks+=1;if blocks>1_000_000{return Err(TextureError::TooLarge);}
        let final_block=bits.read(1)?!=0;let ty=bits.read(2)?;
        if ty==0{
            bits.align();let len=bits.read(16)?as usize;let inv=bits.read(16)?as u16;
            if (len as u16)^inv!=0xffff||out.len().checked_add(len).is_none_or(|n|n>expected){return Err(TextureError::InvalidData);}
            for _ in 0..len{out.push(bits.read(8)?as u8);}
        }else{
            let (lit,dist)=match ty{1=>fixed_tables()?,2=>dynamic_tables(&mut bits)?,_=>return Err(TextureError::InvalidData)};
            loop{
                let s=lit.symbol(&mut bits)?;
                match s{
                    0..=255=>{if out.len()>=expected{return Err(TextureError::TooLarge);}out.push(s as u8);}
                    256=>break,
                    257..=285=>{
                        let i=s-257;let len=LB[i]+bits.read(LE[i])?as usize;let ds=dist.symbol(&mut bits)?;
                        if ds>=30{return Err(TextureError::InvalidData);}
                        let distance=DB[ds]+bits.read(DE[ds])?as usize;
                        if distance==0||distance>out.len()||distance>32768||out.len().checked_add(len).is_none_or(|n|n>expected){return Err(TextureError::InvalidData);}
                        for _ in 0..len{let v=out[out.len()-distance];out.push(v);}
                    }
                    _=>return Err(TextureError::InvalidData),
                }
            }
        }
        if final_block{break;}
    }
    if bits.bit.div_ceil(8)!=deflate.len()||out.len()!=expected||adler32(&out)!=u32::from_be_bytes(z[z.len()-4..].try_into().map_err(|_|TextureError::InvalidData)?){return Err(TextureError::InvalidData);}
    Ok(out)
}
fn paeth(a:u8,b:u8,c:u8)->u8{let(a,b,c)=(i32::from(a),i32::from(b),i32::from(c));let p=a+b-c;let (pa,pb,pc)=((p-a).abs(),(p-b).abs(),(p-c).abs());if pa<=pb&&pa<=pc{a as u8}else if pb<=pc{b as u8}else{c as u8}}
/// Decode RGB/RGBA8, non-interlaced PNG. Validates signature, chunk CRCs,
/// bounded IDAT/zlib length and checksum, DEFLATE, and filters 0–4. Palette,
/// grayscale, interlaced PNG, ICC transforms and arbitrary ancillary features
/// are explicitly unsupported or not interpreted as rendering metadata.
pub fn decode_png_texture(bytes:&[u8])->Result<TextureImage,TextureError>{
    if bytes.get(..8)!=Some(b"\x89PNG\r\n\x1a\n")||bytes.len()>MAX_COMPRESSED+1024*1024{return Err(TextureError::InvalidData);}
    let mut pos=8usize;let mut dims=None;let mut z=Vec::new();let mut ended=false;let mut idat_ended=false;let mut chunks=0;
    while pos<bytes.len(){
        chunks+=1;if chunks>4096{return Err(TextureError::TooLarge);}
        let header=bytes.get(pos..pos.checked_add(8).ok_or(TextureError::TooLarge)?).ok_or(TextureError::InvalidData)?;
        let n=u32::from_be_bytes(header[..4].try_into().map_err(|_|TextureError::InvalidData)?)as usize;
        let kind=&header[4..];let start=pos+8;let end=start.checked_add(n).ok_or(TextureError::TooLarge)?;let next=end.checked_add(4).ok_or(TextureError::TooLarge)?;
        let data=bytes.get(start..end).ok_or(TextureError::InvalidData)?;
        let checksum=u32::from_be_bytes(bytes.get(end..next).ok_or(TextureError::InvalidData)?.try_into().map_err(|_|TextureError::InvalidData)?);
        if crc32(&bytes[pos+4..end])!=checksum{return Err(TextureError::InvalidData);}
        if pos==8&&kind!=b"IHDR"{return Err(TextureError::InvalidData);}
        if kind!=b"IDAT"&&!z.is_empty(){idat_ended=true;}
        match kind{
            b"IHDR"=>{
                if dims.is_some()||data.len()!=13||data[8]!=8||data[10]!=0||data[11]!=0||data[12]!=0{return Err(TextureError::UnsupportedFeature("PNG header/bit depth/interlace"));}
                let w=u32::from_be_bytes(data[..4].try_into().map_err(|_|TextureError::InvalidData)?);let h=u32::from_be_bytes(data[4..8].try_into().map_err(|_|TextureError::InvalidData)?);
                let c=match data[9]{2=>3,6=>4,_=>return Err(TextureError::UnsupportedFeature("PNG color type"))};
                if w==0||h==0||w>4096||h>4096||(w as usize).checked_mul(h as usize).is_none_or(|n|n>MAX_PIXELS){return Err(TextureError::TooLarge);}
                dims=Some((w,h,c));
            }
            b"IDAT"=>{if dims.is_none()||idat_ended{return Err(TextureError::InvalidData);}if z.len().checked_add(n).is_none_or(|n|n>MAX_COMPRESSED){return Err(TextureError::TooLarge);}z.extend(data);}
            b"IEND"=>{if n!=0||z.is_empty()||next!=bytes.len(){return Err(TextureError::InvalidData);}ended=true;break;}
            b"tRNS"|b"iCCP"=>return Err(TextureError::UnsupportedFeature("PNG transparency/profile")),
            _=>{if kind[0]&32==0{return Err(TextureError::UnsupportedFeature("unknown critical PNG chunk"));}}
        }
        pos=next;
    }
    if !ended{return Err(TextureError::InvalidData);}
    let(w,h,c)=dims.ok_or(TextureError::InvalidData)?;let row=w as usize*c;
    let raw=inflate(&z,(row+1)*h as usize)?;
    let mut pixels=vec![0u8;row*h as usize];
    for y in 0..h as usize{let start=y*row;let filter=raw[y*(row+1)];if filter>4{return Err(TextureError::InvalidData);}
        for x in 0..row{
            let a=if x>=c{pixels[start+x-c]}else{0};let b=if y>0{pixels[start+x-row]}else{0};let d=if y>0&&x>=c{pixels[start+x-row-c]}else{0};
            let p=match filter{0=>0,1=>a,2=>b,3=>((u16::from(a)+u16::from(b))/2)as u8,_=>paeth(a,b,d)};
            pixels[start+x]=raw[y*(row+1)+1+x].wrapping_add(p);
        }
    }
    TextureImage::new(w,h,1,if c==3{PixelFormat::Rgb}else{PixelFormat::Rgba},TexelData::U8(pixels))
}
