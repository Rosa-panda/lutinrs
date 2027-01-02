//! Bounded PNG standard sample-type decoder and RGBA8 encoder. Original Rust, references W3C PNG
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


/// Explicit lossless compressed PNG path. Choose the minimum total
/// signed-byte residual cost per scanline, then bounded native Zlib.
/// The original stored-block encoder remains unchanged for existing callers.
pub fn encode_png_rgba8_compressed(width:u32,height:u32,rgba:&[u8],srgb:bool)->Result<Vec<u8>,TextureError>{
    let count=(width as usize).checked_mul(height as usize).filter(|&n|n>0&&n<=MAX_PIXELS&&width<=4096&&height<=4096).ok_or(TextureError::TooLarge)?;
    if rgba.len()!=count*4{return Err(TextureError::InvalidData);}
    let row_bytes=width as usize*4;let mut raw=Vec::with_capacity(rgba.len()+height as usize);
    for y in 0..height as usize{
        let start=y*row_bytes;let row=&rgba[start..start+row_bytes];
        let previous=if y==0{None}else{Some(&rgba[start-row_bytes..start])};
        let predictors=|i:usize|->[u8;5]{
            let a=if i>=4{row[i-4]}else{0};let b=previous.map_or(0,|p|p[i]);let c=if i>=4{previous.map_or(0,|p|p[i-4])}else{0};
            [0,a,b,((u16::from(a)+u16::from(b))/2)as u8,paeth(a,b,c)]
        };
        let mut score=[0u64;5];for (i,&v) in row.iter().enumerate(){
            for (s,p) in score.iter_mut().zip(predictors(i)){*s+=u64::from((v.wrapping_sub(p)as i8).unsigned_abs());}
        }
        // Stable first-filter tie resolution. Filter numbering is the PNG
        // specification's None/Sub/Up/Average/Paeth order.
        let filter=(0..5).min_by_key(|&i|(score[i],i)).ok_or(TextureError::InvalidData)?;
        raw.push(filter as u8);for (i,&v) in row.iter().enumerate(){raw.push(v.wrapping_sub(predictors(i)[filter]));}
    }
    let compressed=crate::zlib_encode::encode_zlib(&raw)?;
    let mut out=Vec::new();out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut h=[0u8;13];h[..4].copy_from_slice(&width.to_be_bytes());h[4..8].copy_from_slice(&height.to_be_bytes());h[8]=8;h[9]=6;
    chunk(&mut out,b"IHDR",&h);if srgb{chunk(&mut out,b"sRGB",&[0]);}chunk(&mut out,b"IDAT",&compressed);chunk(&mut out,b"IEND",&[]);Ok(out)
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
pub(crate) fn inflate(z:&[u8],expected:usize)->Result<Vec<u8>,TextureError>{
    if expected>MAX_COMPRESSED||z.len()>MAX_COMPRESSED{return Err(TextureError::TooLarge);}
    if z.len()<6{return Err(TextureError::InvalidData);}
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
/// Decode standard PNG sample types and Adam7 passes into canonical rows.
/// Grayscale/indexed images are expanded to RGB(A); 16-bit samples preserve
/// U16 precision. Color profiles are not applied by this raw pixel decoder.
pub fn decode_png_texture(bytes:&[u8])->Result<TextureImage,TextureError>{
    if bytes.get(..8)!=Some(b"\x89PNG\r\n\x1a\n")||bytes.len()>MAX_COMPRESSED+1024*1024{return Err(TextureError::InvalidData);}
    let mut pos=8usize;let mut dims=None;let mut z=Vec::new();let mut ended=false;
    let mut idat_ended=false;let mut idat_seen=false;let mut chunks=0;
    let mut palette:Option<Vec<[u8;3]>>=None;let mut transparency:Option<Vec<u8>>=None;
    while pos<bytes.len(){
        chunks+=1;if chunks>4096{return Err(TextureError::TooLarge);}
        let header=bytes.get(pos..pos.checked_add(8).ok_or(TextureError::TooLarge)?).ok_or(TextureError::InvalidData)?;
        let n=u32::from_be_bytes(header[..4].try_into().map_err(|_|TextureError::InvalidData)?)as usize;
        let kind=&header[4..];let start=pos+8;let end=start.checked_add(n).ok_or(TextureError::TooLarge)?;let next=end.checked_add(4).ok_or(TextureError::TooLarge)?;
        let data=bytes.get(start..end).ok_or(TextureError::InvalidData)?;
        let checksum=u32::from_be_bytes(bytes.get(end..next).ok_or(TextureError::InvalidData)?.try_into().map_err(|_|TextureError::InvalidData)?);
        if crc32(&bytes[pos+4..end])!=checksum{return Err(TextureError::InvalidData);}
        if pos==8&&kind!=b"IHDR"{return Err(TextureError::InvalidData);}
        if kind!=b"IDAT"&&idat_seen{idat_ended=true;}
        match kind{
            b"IHDR"=>{
                if dims.is_some()||data.len()!=13||data[10]!=0||data[11]!=0||data[12]>1{return Err(TextureError::UnsupportedFeature("PNG header methods"));}
                let w=u32::from_be_bytes(data[..4].try_into().map_err(|_|TextureError::InvalidData)?);let h=u32::from_be_bytes(data[4..8].try_into().map_err(|_|TextureError::InvalidData)?);
                let depth=data[8];let color=data[9];
                let channels=match color{
                    0 if matches!(depth,1|2|4|8|16)=>1usize,
                    2 if matches!(depth,8|16)=>3,
                    3 if matches!(depth,1|2|4|8)=>1,
                    4 if matches!(depth,8|16)=>2,
                    6 if matches!(depth,8|16)=>4,
                    _=>return Err(TextureError::UnsupportedFeature("PNG color/depth combination")),
                };
                if w==0||h==0||w>4096||h>4096||(w as usize).checked_mul(h as usize).is_none_or(|n|n>MAX_PIXELS){return Err(TextureError::TooLarge);}
                dims=Some((w,h,channels,depth,color,data[12]));
            }
            b"PLTE"=>{
                let (_,_,_,depth,color,_)=dims.ok_or(TextureError::InvalidData)?;
                if idat_seen||palette.is_some()||transparency.is_some()||n==0||n%3!=0||n>768||matches!(color,0|4)||color==3&&n/3>(1usize<<depth){return Err(TextureError::InvalidData);}
                palette=Some(data.chunks_exact(3).map(|v|[v[0],v[1],v[2]]).collect());
            }
            b"tRNS"=>{
                let (_,_,_,depth,color,_)=dims.ok_or(TextureError::InvalidData)?;
                if idat_seen||transparency.is_some(){return Err(TextureError::InvalidData);}
                let max=if depth==16{u16::MAX}else{((1u32<<depth)-1)as u16};
                let valid=match color{
                    0=>n==2&&u16::from_be_bytes([data[0],data[1]])<=max,
                    2=>n==6&&data.chunks_exact(2).all(|v|u16::from_be_bytes([v[0],v[1]])<=max),
                    3=>palette.as_ref().is_some_and(|p|n>0&&n<=p.len()),
                    _=>false,
                };
                if !valid{return Err(TextureError::InvalidData);}transparency=Some(data.to_vec());
            }
            b"IDAT"=>{
                if dims.is_none()||idat_ended||dims.is_some_and(|d|d.4==3)&&palette.is_none(){return Err(TextureError::InvalidData);}
                if z.len().checked_add(n).is_none_or(|n|n>MAX_COMPRESSED){return Err(TextureError::TooLarge);}z.extend(data);idat_seen=true;
            }
            b"IEND"=>{if n!=0||z.is_empty()||next!=bytes.len(){return Err(TextureError::InvalidData);}ended=true;break;}
            b"iCCP"=>return Err(TextureError::UnsupportedFeature("PNG ICC profile conversion")),
            _=>{if kind[0]&32==0{return Err(TextureError::UnsupportedFeature("unknown critical PNG chunk"));}}
        }
        pos=next;
    }
    if !ended{return Err(TextureError::InvalidData);}
    let(w,h,channels,depth,color,interlace)=dims.ok_or(TextureError::InvalidData)?;
    let (width,height)=(w as usize,h as usize);
    if color==3&&palette.is_none(){return Err(TextureError::InvalidData);}
    let bpp=(channels*depth as usize).div_ceil(8).max(1);
    let passes:&[(usize,usize,usize,usize)]=if interlace==0{&[(0,0,1,1)]}else{&[(0,0,8,8),(4,0,8,8),(0,4,4,8),(2,0,4,4),(0,2,2,4),(1,0,2,2),(0,1,1,2)]};
    let dim=|n:usize,start:usize,step:usize|if n>start{(n-start).div_ceil(step)}else{0};
    let mut expected=0usize;
    for &(x,y,dx,dy)in passes{
        let pw=dim(width,x,dx);let ph=dim(height,y,dy);if pw==0||ph==0{continue;}
        let row=pw.checked_mul(channels*depth as usize).ok_or(TextureError::TooLarge)?.div_ceil(8);
        expected=expected.checked_add((row+1).checked_mul(ph).ok_or(TextureError::TooLarge)?).filter(|&n|n<=MAX_COMPRESSED).ok_or(TextureError::TooLarge)?;
    }
    let raw=inflate(&z,expected)?;
    let out_channels=if matches!(color,4|6)||transparency.is_some()||color==3{4}else{3};
    let total=width.checked_mul(height).and_then(|n|n.checked_mul(out_channels)).ok_or(TextureError::TooLarge)?;
    let mut pixels8=if depth==16{Vec::new()}else{vec![0u8;total]};
    let mut pixels16=if depth==16{vec![0u16;total]}else{Vec::new()};
    let maximum=if depth==16{u16::MAX}else{((1u32<<depth)-1)as u16};
    let read_sample=|row:&[u8],index:usize|->Result<u16,TextureError>{
        match depth{
            16=>{let i=index.checked_mul(2).ok_or(TextureError::TooLarge)?;let b=row.get(i..i+2).ok_or(TextureError::InvalidData)?;Ok(u16::from_be_bytes([b[0],b[1]]))}
            8=>Ok(u16::from(*row.get(index).ok_or(TextureError::InvalidData)?)),
            d=>{let bit=index.checked_mul(d as usize).ok_or(TextureError::TooLarge)?;let shift=8-d as usize-bit%8;Ok(u16::from((*row.get(bit/8).ok_or(TextureError::InvalidData)?>>shift)&((1u8<<d)-1)))}
        }
    };
    let transparency=transparency.as_deref();
    let mut cursor=0usize;
    for &(x0,y0,dx,dy)in passes{
        let pw=dim(width,x0,dx);let ph=dim(height,y0,dy);if pw==0||ph==0{continue;}
        let row_bytes=(pw*channels*depth as usize).div_ceil(8);
        let mut prior=vec![0u8;row_bytes];let mut row=vec![0u8;row_bytes];
        for y in 0..ph{
            let filter=*raw.get(cursor).ok_or(TextureError::InvalidData)?;if filter>4{return Err(TextureError::InvalidData);}cursor+=1;
            let end=cursor.checked_add(row_bytes).ok_or(TextureError::TooLarge)?;let src=raw.get(cursor..end).ok_or(TextureError::InvalidData)?;cursor=end;
            for x in 0..row_bytes{
                let a=if x>=bpp{row[x-bpp]}else{0};let b=prior[x];let d=if x>=bpp{prior[x-bpp]}else{0};
                let predict=match filter{0=>0,1=>a,2=>b,3=>((u16::from(a)+u16::from(b))/2)as u8,_=>paeth(a,b,d)};
                row[x]=src[x].wrapping_add(predict);
            }
            for x in 0..pw{
                let sample=|c|read_sample(&row,x*channels+c);
                let rgba=match color{
                    0|4=>{let gray=sample(0)?;let a=if color==4{sample(1)?}else if transparency.is_some_and(|t|u16::from_be_bytes([t[0],t[1]])==gray){0}else{maximum};[gray,gray,gray,a]}
                    2|6=>{let r=sample(0)?;let g=sample(1)?;let b=sample(2)?;
                        let a=if color==6{sample(3)?}else if transparency.is_some_and(|t|[u16::from_be_bytes([t[0],t[1]]),u16::from_be_bytes([t[2],t[3]]),u16::from_be_bytes([t[4],t[5]])]==[r,g,b]){0}else{maximum};[r,g,b,a]}
                    3=>{let i=sample(0)?as usize;let color=palette.as_ref().and_then(|p|p.get(i)).ok_or(TextureError::InvalidData)?;
                        [u16::from(color[0]),u16::from(color[1]),u16::from(color[2]),u16::from(transparency.and_then(|t|t.get(i)).copied().unwrap_or(255))]}
                    _=>return Err(TextureError::InvalidData),
                };
                let i=((y0+y*dy)*width+x0+x*dx)*out_channels;
                if depth==16{pixels16[i..i+out_channels].copy_from_slice(&rgba[..out_channels]);}
                else{
                    let max=if color==3{255}else{maximum as u32};
                    for c in 0..out_channels{pixels8[i+c]=((rgba[c]as u32*255+max/2)/max)as u8;}
                }
            }
            std::mem::swap(&mut prior,&mut row);
        }
    }
    if cursor!=raw.len(){return Err(TextureError::InvalidData);}
    TextureImage::new(w,h,1,if out_channels==3{PixelFormat::Rgb}else{PixelFormat::Rgba},if depth==16{TexelData::U16(pixels16)}else{TexelData::U8(pixels8)})
}
