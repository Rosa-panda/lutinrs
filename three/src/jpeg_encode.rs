//! Original bounded baseline JPEG writer, ITU-T T.81 Annex F/C/K and JFIF.
//! Uses measured symbol histograms, length-limited canonical Huffman tables,
//! separable forward DCT, and caller-selected chroma/quality/restart options.
use crate::{jpeg_decode::{basis,ZIGZAG},TextureError};
use std::{cmp::Reverse,collections::BinaryHeap};
type E=TextureError;
const MAX_PIXELS:usize=4_194_304;
const MAX_BLOCKS:usize=262_144;
const MAX_OUTPUT:usize=64*1024*1024;
const LUMA:[u16;64]=[
    16,11,10,16,24,40,51,61,12,12,14,19,26,58,60,55,
    14,13,16,24,40,57,69,56,14,17,22,29,51,87,80,62,
    18,22,37,56,68,109,103,77,24,35,55,64,81,104,113,92,
    49,64,78,87,103,121,120,101,72,92,95,98,112,100,103,99,
];
const CHROMA:[u16;64]=[
    17,18,24,47,99,99,99,99,18,21,26,66,99,99,99,99,
    24,26,56,99,99,99,99,99,47,66,99,99,99,99,99,99,
    99,99,99,99,99,99,99,99,99,99,99,99,99,99,99,99,
    99,99,99,99,99,99,99,99,99,99,99,99,99,99,99,99,
];
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum JpegSubsampling{Yuv444,Yuv422,#[default]Yuv420}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct JpegEncodeOptions{pub quality:u8,pub subsampling:JpegSubsampling,pub restart_interval:u16}
impl Default for JpegEncodeOptions{fn default()->Self{Self{quality:90,subsampling:JpegSubsampling::Yuv420,restart_interval:0}}}
struct Block{component:usize,values:[i16;64]}
fn quant(base:[u16;64],q:u8)->[u8;64]{
    let q=q as u32;let scale=if q<50{5000/q}else{200-2*q};
    base.map(|v|((v as u32*scale+50)/100).clamp(1,255)as u8)
}
fn forward(samples:&[f64;64],q:&[u8;64],basis:&[[f64;8];8])->[i16;64]{
    let mut coeff=[0i16;64];
    if samples[1..].iter().all(|&v|v==samples[0]){
        coeff[0]=(samples[0]*8.0/q[0]as f64).round().clamp(-1024.0,1023.0)as i16;return coeff;
    }
    let mut horizontal=[[0.0;8];8];
    for y in 0..8{for u in 0..8{let mut sum=0.0;for x in 0..8{sum+=samples[y*8+x]*basis[x][u];}horizontal[y][u]=sum;}}
    for v in 0..8{for u in 0..8{
        let mut sum=0.0;for y in 0..8{sum+=horizontal[y][u]*basis[y][v];}
        let i=v*8+u;let lo=if i==0{-1024.0}else{-1023.0};
        coeff[i]=(sum/q[i]as f64).round().clamp(lo,1023.0)as i16;
    }}coeff
}
fn magnitude(value:i32)->u8{(u32::BITS-value.unsigned_abs().leading_zeros())as u8}
fn amplitude(value:i32,n:u8)->u16{if value<0{(value+((1i32<<n)-1))as u16}else{value as u16}}
fn symbols(block:&Block,predictor:&mut i32,mut emit:impl FnMut(usize,u8,i32,u8)->Result<(),E>)->Result<(),E>{
    let dc=block.values[0]as i32;let diff=dc-*predictor;*predictor=dc;let n=magnitude(diff);
    if n>11{return Err(E::InvalidData);}emit(0,n,diff,n)?;
    let mut run=0usize;for &i in &ZIGZAG[1..]{
        let value=block.values[i]as i32;if value==0{run+=1;continue;}
        while run>=16{emit(1,0xf0,0,0)?;run-=16;}
        let n=magnitude(value);if n>10{return Err(E::InvalidData);}
        emit(1,((run as u8)<<4)|n,value,n)?;run=0;
    }
    if run!=0{emit(1,0,0,0)?;}Ok(())
}
struct Codes{counts:[u8;16],symbols:Vec<u8>,codes:[(u16,u8);256]}
impl Codes{
    fn from_histogram(frequency:&[u64;256])->Result<Self,E>{
        // Include one reserved leaf to leave the all-ones code unassigned.
        let mut real:Vec<_>=frequency.iter().enumerate().filter(|(_,f)|**f>0).map(|(s,&f)|(s as u8,f)).collect();
        if real.is_empty(){return Err(E::InvalidData);}
        let mut parents=Vec::<Option<usize>>::new();let mut queue=BinaryHeap::new();
        for &(_,frequency) in &real{let id=parents.len();parents.push(None);queue.push(Reverse((frequency,id)));}
        let dummy=parents.len();parents.push(None);queue.push(Reverse((1u64,dummy)));
        while queue.len()>1{
            let Reverse((a,i))=queue.pop().ok_or(E::InvalidData)?;let Reverse((b,j))=queue.pop().ok_or(E::InvalidData)?;
            let id=parents.len();parents.push(None);parents[i]=Some(id);parents[j]=Some(id);queue.push(Reverse((a.checked_add(b).ok_or(E::TooLarge)?,id)));
        }
        let mut lengths=[0usize;257];
        for i in 0..=dummy{
            let mut depth=0;let mut at=i;while let Some(p)=parents[at]{depth+=1;at=p;}
            if depth==0||depth>=lengths.len(){return Err(E::InvalidData);}lengths[depth]+=1;
        }
        // Preserve Kraft weight while reducing overlong branches. Reassign
        // the available depths by descending real frequency afterwards.
        for i in (17..lengths.len()).rev(){
            while lengths[i]>0{
                if lengths[i]<2{return Err(E::InvalidData);}
                let j=(1..i-1).rev().find(|&j|lengths[j]>0).ok_or(E::InvalidData)?;
                lengths[i]-=2;lengths[i-1]+=1;lengths[j]-=1;lengths[j+1]+=2;
            }
        }
        let last=(1..=16).rev().find(|&n|lengths[n]>0).ok_or(E::InvalidData)?;lengths[last]-=1;
        if lengths[1..=16].iter().sum::<usize>()!=real.len(){return Err(E::InvalidData);}
        real.sort_by_key(|&(s,f)|(Reverse(f),s));
        let symbols=real.into_iter().map(|(s,_)|s).collect::<Vec<_>>();
        let mut counts=[0u8;16];let mut codes=[(0u16,0u8);256];let(mut code,mut pos)=(0u32,0usize);
        for len in 1..=16{
            let n=lengths[len];counts[len-1]=u8::try_from(n).map_err(|_|E::InvalidData)?;
            let limit=1u32<<len;
            if code+n as u32>limit||n>0&&code+n as u32==limit{return Err(E::InvalidData);}
            for _ in 0..n{let symbol=symbols[pos];codes[symbol as usize]=(code as u16,len as u8);code+=1;pos+=1;}
            code<<=1;
        }
        Ok(Self{counts,symbols,codes})
    }
}
struct Writer{out:Vec<u8>,bits:u32,count:u8}
impl Writer{
    fn byte(&mut self,v:u8)->Result<(),E>{
        if self.out.len()>=MAX_OUTPUT{return Err(E::TooLarge);}self.out.push(v);Ok(())
    }
    fn marker(&mut self,kind:u8)->Result<(),E>{self.byte(0xff)?;self.byte(kind)}
    fn segment(&mut self,kind:u8,data:&[u8])->Result<(),E>{
        let n=u16::try_from(data.len().checked_add(2).ok_or(E::TooLarge)?).map_err(|_|E::TooLarge)?;
        self.marker(kind)?;self.out.extend_from_slice(&n.to_be_bytes());
        if self.out.len().checked_add(data.len()).filter(|&len|len<=MAX_OUTPUT).is_none(){return Err(E::TooLarge);}
        self.out.extend_from_slice(data);Ok(())
    }
    fn put(&mut self,value:u16,n:u8)->Result<(),E>{
        if n==0{return if value==0{Ok(())}else{Err(E::InvalidData)};}
        if n>16||value as u32>=1u32<<n{return Err(E::InvalidData);}
        self.bits=(self.bits<<n)|value as u32;self.count+=n;
        while self.count>=8{
            self.count-=8;let v=(self.bits>>self.count)as u8;self.bits&=(1u32<<self.count)-1;
            self.byte(v)?;if v==0xff{self.byte(0)?;}
        }Ok(())
    }
    fn align(&mut self)->Result<(),E>{
        if self.count!=0{let n=8-self.count;self.put((1u16<<n)-1,n)?;}Ok(())
    }
}
fn encode(width:u32,height:u32,data:&[u8],channels:usize,options:JpegEncodeOptions)->Result<Vec<u8>,E>{
    if !(1..=100).contains(&options.quality){return Err(E::InvalidData);}
    let (width,height)=(width as usize,height as usize);
    let pixels=width.checked_mul(height).filter(|&n|n>0&&n<=MAX_PIXELS&&width<=8192&&height<=8192).ok_or(E::TooLarge)?;
    if !matches!(channels,1|3|4)||data.len()!=pixels*channels{return Err(E::InvalidData);}
    if channels==4&&data.chunks_exact(4).any(|p|p[3]!=255){return Err(E::UnsupportedFeature("JPEG cannot encode alpha"));}
    let color=channels!=1;let (h,v)=if color{match options.subsampling{JpegSubsampling::Yuv444=>(1,1),JpegSubsampling::Yuv422=>(2,1),JpegSubsampling::Yuv420=>(2,2)}}else{(1,1)};
    let components=if color{3}else{1};let blocks_per_mcu=if color{h*v+2}else{1};
    let cols=width.div_ceil(h*8);let rows=height.div_ceil(v*8);
    let count=cols.checked_mul(rows).and_then(|n|n.checked_mul(blocks_per_mcu)).filter(|&n|n<=MAX_BLOCKS).ok_or(E::TooLarge)?;
    let q=[quant(LUMA,options.quality),quant(CHROMA,options.quality)];let basis=basis();let mut blocks=Vec::with_capacity(count);
    let sample=|x:usize,y:usize,component:usize|->f64{
        let at=(y.min(height-1)*width+x.min(width-1))*channels;
        if !color{return data[at]as f64-128.0;}
        let r=data[at]as f64;let g=data[at+1]as f64;let b=data[at+2]as f64;
        match component{0=>0.299*r+0.587*g+0.114*b-128.0,1=>-0.168736*r-0.331264*g+0.5*b,_=>0.5*r-0.418688*g-0.081312*b}
    };
    for row in 0..rows{for col in 0..cols{for component in 0..components{
        let (bh,bv,sx,sy)=if component==0{(h,v,1,1)}else{(1,1,h,v)};
        for by in 0..bv{for bx in 0..bh{
            let mut samples=[0.0;64];for y in 0..8{for x in 0..8{
                let px=col*h*8+(bx*8+x)*sx;let py=row*v*8+(by*8+y)*sy;
                let mut sum=0.0;for dy in 0..sy{for dx in 0..sx{sum+=sample(px+dx,py+dy,component);}}
                samples[y*8+x]=(sum/(sx*sy)as f64).clamp(-128.0,127.0);
            }}
            let table=if component==0{0}else{1};
            blocks.push(Block{component,values:forward(&samples,&q[table],&basis)});
        }}
    }}}
    let mut freq=[[[0u64;256];2];2];let mut pred=[0;3];
    let restart=options.restart_interval as usize;
    for (i,b) in blocks.iter().enumerate(){
        if restart!=0&&i%blocks_per_mcu==0&&i/blocks_per_mcu%restart==0{pred=[0;3];}
        let table=if b.component==0{0}else{1};
        symbols(b,&mut pred[b.component],|ty,s,_,_|{freq[table][ty][s as usize]+=1;Ok(())})?;
    }
    let mut tables:Vec<[Codes;2]>=Vec::new();let table_count=if color{2}else{1};for table in 0..table_count{
        tables.push([Codes::from_histogram(&freq[table][0])?,Codes::from_histogram(&freq[table][1])?]);
    }
    let mut w=Writer{out:Vec::new(),bits:0,count:0};w.marker(0xd8)?;
    w.segment(0xe0,b"JFIF\0\x01\x01\x00\x00\x01\x00\x01\x00\x00")?;
    let mut dqt=Vec::new();for t in 0..tables.len(){dqt.push(t as u8);for &i in &ZIGZAG{dqt.push(q[t][i]);}}w.segment(0xdb,&dqt)?;
    let mut sof=vec![8];sof.extend_from_slice(&(height as u16).to_be_bytes());sof.extend_from_slice(&(width as u16).to_be_bytes());
    sof.push(components as u8);sof.extend_from_slice(&[1,((h as u8)<<4)|v as u8,0]);
    if color{sof.extend_from_slice(&[2,0x11,1,3,0x11,1]);}w.segment(0xc0,&sof)?;
    let mut dht=Vec::new();for (t,table) in tables.iter().enumerate(){for (ty,codes) in table.iter().enumerate(){
        dht.push(((ty as u8)<<4)|t as u8);dht.extend_from_slice(&codes.counts);dht.extend_from_slice(&codes.symbols);
    }}w.segment(0xc4,&dht)?;
    if restart!=0{w.segment(0xdd,&options.restart_interval.to_be_bytes())?;}
    let mut sos=vec![components as u8,1,0];if color{sos.extend_from_slice(&[2,0x11,3,0x11]);}sos.extend_from_slice(&[0,63,0]);w.segment(0xda,&sos)?;
    pred=[0;3];let mut sequence=0u8;
    for (i,b) in blocks.iter().enumerate(){
        if restart!=0&&i!=0&&i%blocks_per_mcu==0&&i/blocks_per_mcu%restart==0{
            w.align()?;w.marker(0xd0+sequence)?;sequence=(sequence+1)%8;pred=[0;3];
        }
        let table=&tables[if b.component==0{0}else{1}];
        symbols(b,&mut pred[b.component],|ty,s,value,n|{let (code,len)=table[ty].codes[s as usize];if len==0{return Err(E::InvalidData);}w.put(code,len)?;w.put(amplitude(value,n),n)})?;
    }
    w.align()?;w.marker(0xd9)?;Ok(w.out)
}
/// Native JFIF writer for opaque encoded RGB sample bytes, not linear-light
/// conversion. Baseline Huffman, bounded dimensions, selectable subsampling.
pub fn encode_jpeg_rgb8(width:u32,height:u32,rgb:&[u8],options:JpegEncodeOptions)->Result<Vec<u8>,TextureError>{encode(width,height,rgb,3,options)}
pub fn encode_jpeg_rgba8(width:u32,height:u32,rgba:&[u8],options:JpegEncodeOptions)->Result<Vec<u8>,TextureError>{encode(width,height,rgba,4,options)}
/// Grayscale ignores chroma subsampling, as only one component is present.
pub fn encode_jpeg_gray8(width:u32,height:u32,gray:&[u8],options:JpegEncodeOptions)->Result<Vec<u8>,TextureError>{encode(width,height,gray,1,options)}
