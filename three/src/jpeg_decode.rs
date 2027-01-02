//! Original bounded baseline JPEG decoder for local texture bytes.
//! ITU-T T.81 Annex B/F (https://www.w3.org/Graphics/JPEG/itu-t81.pdf),
//! ITU-T T.871/JFIF 1.02, and glTF 2.0 texture encoding conventions.
//! Baseline sequential and complete progressive Huffman scans, 8-bit grayscale or YCbCr.
//! No arithmetic, lossless, CMYK, orientation or ICC transforms.
use crate::{PixelFormat,TexelData,TextureError,TextureImage};
const MAX_PIXELS:usize=4_194_304;
const MAX_BYTES:usize=64*1024*1024;
const MAX_BLOCKS:usize=262_144;
const MAX_PROGRESSIVE_WORK:usize=128_000_000;
const MAX_PROGRESSIVE_SCANS:usize=128;
pub(crate) const ZIGZAG:[usize;64]=[
    0,1,8,16,9,2,3,10,17,24,32,25,18,11,4,5,
    12,19,26,33,40,48,41,34,27,20,13,6,7,14,21,28,
    35,42,49,56,57,50,43,36,29,22,15,23,30,37,44,51,
    58,59,52,45,38,31,39,46,53,60,61,54,47,55,62,63,
];
type E=TextureError;
fn be16(bytes:&[u8],at:usize)->Result<usize,E>{let b=bytes.get(at..at+2).ok_or(E::InvalidData)?;Ok(u16::from_be_bytes([b[0],b[1]])as usize)}
fn marker(bytes:&[u8],at:&mut usize)->Result<u8,E>{
    if bytes.get(*at)!=Some(&0xff){return Err(E::InvalidData);}
    while bytes.get(*at)==Some(&0xff){*at+=1;}
    let v=*bytes.get(*at).ok_or(E::InvalidData)?;*at+=1;
    if v==0{return Err(E::InvalidData);}Ok(v)
}
fn segment<'a>(bytes:&'a[u8],at:&mut usize)->Result<&'a[u8],E>{
    let length=be16(bytes,*at)?;if length<2{return Err(E::InvalidData);}
    let end=at.checked_add(length).ok_or(E::TooLarge)?;
    let data=bytes.get(*at+2..end).ok_or(E::InvalidData)?;*at=end;Ok(data)
}
#[derive(Clone)]
struct Huffman{counts:[u16;16],first:[u16;16],offset:[usize;16],symbols:Vec<u8>}
impl Huffman{
    fn new(lengths:&[u8],symbols:&[u8])->Result<Self,E>{
        if lengths.len()!=16||symbols.is_empty()||symbols.len()>256{return Err(E::InvalidData);}
        let mut counts=[0;16];let mut first=[0;16];let mut offset=[0;16];let(mut code,mut pos)=(0u32,0usize);
        for i in 0..16{
            let n=lengths[i]as u32;let limit=1u32<<(i+1);
            if code+n>limit||n>0&&code+n==limit{return Err(E::InvalidData);}
            counts[i]=n as u16;first[i]=code as u16;offset[i]=pos;pos+=n as usize;
            code=(code+n)<<1;
        }
        if pos!=symbols.len(){return Err(E::InvalidData);}
        Ok(Self{counts,first,offset,symbols:symbols.to_vec()})
    }
    fn read(&self,bits:&mut Entropy<'_>)->Result<u8,E>{
        let mut code=0u32;for i in 0..16{
            code=(code<<1)|bits.bit()?;
            let first=self.first[i]as u32;let count=self.counts[i]as u32;
            if count!=0&&code>=first&&code-first<count{return self.symbols.get(self.offset[i]+(code-first)as usize).copied().ok_or(E::InvalidData);}
        }Err(E::InvalidData)
    }
}
struct Entropy<'a>{bytes:&'a[u8],at:usize,current:u8,remaining:u8}
impl Entropy<'_>{
    fn bit(&mut self)->Result<u32,E>{
        if self.remaining==0{
            self.current=*self.bytes.get(self.at).ok_or(E::InvalidData)?;self.at+=1;
            if self.current==0xff{
                if self.bytes.get(self.at)!=Some(&0){return Err(E::InvalidData);}self.at+=1;
            }
            self.remaining=8;
        }
        self.remaining-=1;Ok(((self.current>>self.remaining)&1)as u32)
    }
    fn read(&mut self,n:u8)->Result<i32,E>{
        if n>16{return Err(E::InvalidData);}let mut out=0i32;for _ in 0..n{out=(out<<1)|self.bit()? as i32;}Ok(out)
    }
    fn extend(&mut self,n:u8)->Result<i32,E>{
        if n==0{return Ok(0);}let v=self.read(n)?;
        Ok(if v<(1i32<<(n-1)){v-((1i32<<n)-1)}else{v})
    }
    fn align(&mut self)->Result<(),E>{
        if self.remaining>0{
            let mask=(1u16<<self.remaining)-1;if u16::from(self.current)&mask!=mask{return Err(E::InvalidData);}
        }
        self.remaining=0;Ok(())
    }
    fn expect_marker(&mut self,expected:u8)->Result<(),E>{
        self.align()?;if marker(self.bytes,&mut self.at)?!=expected{return Err(E::InvalidData);}Ok(())
    }
}
#[derive(Clone)]
struct Component{
    id:u8,h:usize,v:usize,quant:usize,predictor:i32,
    stride:usize,width:usize,height:usize,data:Vec<u8>,scanned:bool,
    coefficients:Vec<[i16;64]>,bands:[i8;64],progressive_quant:Option<[u16;64]>,
}
struct Frame{width:usize,height:usize,components:Vec<Component>,hmax:usize,vmax:usize,progressive:bool,progressive_work:usize,scan_count:usize}
impl Frame{
    fn parse(bytes:&[u8],progressive:bool)->Result<Self,E>{
        if bytes.len()<6{return Err(E::InvalidData);}
        if bytes[0]!=8{return Err(E::UnsupportedFeature("JPEG sample precision"));}
        let height=be16(bytes,1)?;let width=be16(bytes,3)?;let count=bytes[5]as usize;
        if !matches!(count,1|3){return Err(E::UnsupportedFeature("JPEG color components"));}
        if bytes.len()!=6+count*3{return Err(E::InvalidData);}
        if width==0||height==0||width>8192||height>8192||width.checked_mul(height).filter(|&n|n<=MAX_PIXELS).is_none(){return Err(E::TooLarge);}
        let mut components=Vec::with_capacity(count);let(mut hmax,mut vmax,mut blocks)=(0usize,0usize,0usize);
        for f in bytes[6..].chunks_exact(3){
            let h=(f[1]>>4)as usize;let v=(f[1]&15)as usize;let quant=f[2]as usize;
            if h==0||v==0||h>4||v>4||quant>=4||components.iter().any(|c:&Component|c.id==f[0]){return Err(E::InvalidData);}
            hmax=hmax.max(h);vmax=vmax.max(v);blocks+=h*v;
            components.push(Component{id:f[0],h,v,quant,predictor:0,stride:0,width:0,height:0,data:Vec::new(),scanned:false,coefficients:Vec::new(),bands:[-1;64],progressive_quant:None});
        }
        if blocks>10||count==1&&(hmax!=1||vmax!=1)||components.iter().any(|c|hmax%c.h!=0||vmax%c.v!=0){return Err(E::UnsupportedFeature("JPEG sampling factors"));}
        Ok(Self{width,height,components,hmax,vmax,progressive,progressive_work:MAX_PROGRESSIVE_WORK,scan_count:0})
    }
    fn allocate(&mut self)->Result<(usize,usize),E>{
        let cols=self.width.div_ceil(self.hmax*8);let rows=self.height.div_ceil(self.vmax*8);
        let mut blocks=0usize;
        for c in &mut self.components{
            let w=cols*c.h*8;let h=rows*c.v*8;
            blocks=blocks.checked_add(w/8*(h/8)).filter(|&n|n<=MAX_BLOCKS).ok_or(E::TooLarge)?;
            c.stride=w;c.width=(self.width*c.h).div_ceil(self.hmax);c.height=(self.height*c.v).div_ceil(self.vmax);
            c.data=vec![0;w*h];
            if self.progressive{c.coefficients=vec![[0;64];w/8*(h/8)];}
        }
        Ok((cols,rows))
    }
    fn output(&self,adobe:Option<u8>,jfif:bool)->Result<TextureImage,E>{
        let pixels=self.width*self.height;let mut rgba=Vec::with_capacity(pixels*4);
        let ids=if self.components.len()==1{[0,0,0]}else{
            if adobe.is_some_and(|v|v!=1){return Err(E::UnsupportedFeature("JPEG Adobe transform"));}
            // Conventional identifiers or an explicit JFIF/Adobe YCbCr
            // declaration in frame order. Never infer CMYK/direct RGB.
            let mut ids=[0;3];let mut conventional=true;
            for (i,dst) in ids.iter_mut().enumerate(){
                if let Some(j)=self.components.iter().position(|c|c.id==(i+1)as u8){*dst=j;}else{conventional=false;break;}
            }
            if conventional{ids}else if jfif||adobe==Some(1){[0,1,2]}else{return Err(E::UnsupportedFeature("JPEG color interpretation"));}
        };
        let sample=|component:&Component,x:usize,y:usize|{
            if component.h==self.hmax&&component.v==self.vmax{return component.data[y*component.stride+x]as f64;}
            // Centered bilinear reconstruction, cropping the padded MCU
            // extent to the actual component image dimensions.
            let fx=((x as f64+0.5)*component.h as f64/self.hmax as f64-0.5).clamp(0.0,(component.width-1)as f64);
            let fy=((y as f64+0.5)*component.v as f64/self.vmax as f64-0.5).clamp(0.0,(component.height-1)as f64);
            let x0=fx.floor()as usize;let y0=fy.floor()as usize;let x1=(x0+1).min(component.width-1);let y1=(y0+1).min(component.height-1);
            let tx=fx-x0 as f64;let ty=fy-y0 as f64;
            let a=component.data[y0*component.stride+x0]as f64;let b=component.data[y0*component.stride+x1]as f64;
            let c=component.data[y1*component.stride+x0]as f64;let d=component.data[y1*component.stride+x1]as f64;
            (a+(b-a)*tx)*(1.0-ty)+(c+(d-c)*tx)*ty
        };
        let byte=|x:f64|x.round().clamp(0.0,255.0)as u8;
        for y in 0..self.height{for x in 0..self.width{
            let luma=sample(&self.components[ids[0]],x,y);
            if self.components.len()==1{let v=byte(luma);rgba.extend_from_slice(&[v,v,v,255]);}
            else{
                let cb=sample(&self.components[ids[1]],x,y)-128.0;let cr=sample(&self.components[ids[2]],x,y)-128.0;
                rgba.extend_from_slice(&[byte(luma+1.402*cr),byte(luma-0.344136*cb-0.714136*cr),byte(luma+1.772*cb),255]);
            }
        }}
        TextureImage::new(self.width as u32,self.height as u32,1,PixelFormat::Rgba,TexelData::U8(rgba))
    }
}
pub(crate) fn basis()->[[f64;8];8]{std::array::from_fn(|x|std::array::from_fn(|u|{
    let c=if u==0{std::f64::consts::FRAC_1_SQRT_2}else{1.0};
    0.5*c*(((2*x+1)*u)as f64*std::f64::consts::PI/16.0).cos()
}))}
fn idct(coeff:&[i32;64],basis:&[[f64;8];8])->[u8;64]{
    let byte=|v:f64|(v+128.0).round().clamp(0.0,255.0)as u8;
    if coeff[1..].iter().all(|&c|c==0){return [byte(coeff[0]as f64/8.0);64];}
    let mut horizontal=[[0.0;8];8];for v in 0..8{
        if coeff[v*8..v*8+8].iter().all(|&c|c==0){continue;}
        for x in 0..8{let mut sum=0.0;for u in 0..8{sum+=coeff[v*8+u]as f64*basis[x][u];}horizontal[v][x]=sum;}
    }
    let mut out=[0;64];for y in 0..8{for x in 0..8{
        let mut sum=0.0;for v in 0..8{sum+=horizontal[v][x]*basis[y][v];}out[y*8+x]=byte(sum);
    }}out
}
fn block(bits:&mut Entropy<'_>,dc:&Huffman,ac:&Huffman,quant:&[u16;64],predictor:&mut i32,basis:&[[f64;8];8])->Result<[u8;64],E>{
    let mut coeff=[0i32;64];let n=dc.read(bits)?;if n>11{return Err(E::InvalidData);}
    *predictor=predictor.checked_add(bits.extend(n)?).filter(|&v|(-32768..=32767).contains(&v)).ok_or(E::InvalidData)?;
    coeff[0]=*predictor*quant[0]as i32;let mut k=1usize;
    while k<64{
        let symbol=ac.read(bits)?;let run=(symbol>>4)as usize;let size=symbol&15;
        if size==0{
            if run==0{break;}if run!=15||k+16>64{return Err(E::InvalidData);}k+=16;continue;
        }
        if size>10||k+run>=64{return Err(E::InvalidData);}k+=run;
        let i=ZIGZAG[k];coeff[i]=bits.extend(size)?*quant[i]as i32;k+=1;
    }
    Ok(idct(&coeff,basis))
}
fn scan(frame:&mut Frame,header:&[u8],bits:&mut Entropy<'_>,quant:&[Option<[u16;64]>;4],dc:&[Option<Huffman>;4],ac:&[Option<Huffman>;4],restart:usize)->Result<(),E>{
    if header.is_empty(){return Err(E::InvalidData);}
    let n=header[0]as usize;
    if n==0||n>frame.components.len(){return Err(E::InvalidData);}
    if header.len()!=1+2*n+3||header[1+2*n..]!=[0,63,0]{return Err(E::UnsupportedFeature("JPEG scan mode"));}
    let mut selectors=Vec::with_capacity(n);
    for s in header[1..1+2*n].chunks_exact(2){
        let index=frame.components.iter().position(|c|c.id==s[0]).ok_or(E::InvalidData)?;
        if frame.components[index].scanned||selectors.iter().any(|&(i,_,_)|i==index){return Err(E::InvalidData);}
        let td=(s[1]>>4)as usize;let ta=(s[1]&15)as usize;
        if td>=4||ta>=4||dc[td].is_none()||ac[ta].is_none()||quant[frame.components[index].quant].is_none(){return Err(E::InvalidData);}
        selectors.push((index,td,ta));
    }
    if frame.components[0].data.is_empty(){frame.allocate()?;}
    let (cols,rows)=if n==1{
        let c=&frame.components[selectors[0].0];(c.width.div_ceil(8),c.height.div_ceil(8))
    }else{(frame.width.div_ceil(frame.hmax*8),frame.height.div_ceil(frame.vmax*8))};
    let basis=basis();let mut sequence=0u8;let mut mcu=0usize;
    for &(i,_,_) in &selectors{frame.components[i].predictor=0;}
    for row in 0..rows{for col in 0..cols{
        if restart!=0&&mcu!=0&&mcu%restart==0{
            bits.expect_marker(0xd0+sequence)?;sequence=(sequence+1)%8;
            for c in &mut frame.components{c.predictor=0;}
        }
        for &(index,td,ta) in &selectors{
            let c=&mut frame.components[index];
            let q=quant[c.quant].as_ref().ok_or(E::InvalidData)?;let d=dc[td].as_ref().ok_or(E::InvalidData)?;let a=ac[ta].as_ref().ok_or(E::InvalidData)?;
            let (bh,bv)=if n==1{(1,1)}else{(c.h,c.v)};
            for by in 0..bv{for bx in 0..bh{
                let out=block(bits,d,a,q,&mut c.predictor,&basis)?;
                let y=(row*bv+by)*8;let x=(col*bh+bx)*8;
                for i in 0..8{let start=(y+i)*c.stride+x;c.data[start..start+8].copy_from_slice(&out[i*8..i*8+8]);}
            }}
        }
        mcu+=1;
    }}
    for &(i,_,_) in &selectors{frame.components[i].scanned=true;}
    Ok(())
}

// T.81 Annex G, spectral selection and successive approximation.
// Store quantized coefficients until all admitted precision bands are complete.
#[derive(Clone,Copy)]
struct ProgressiveBand{ss:usize,se:usize,ah:u8,al:u8}
fn shifted(value:i32,al:u8)->Result<i16,E>{
    let scaled=value.checked_mul(1i32<<al).ok_or(E::InvalidData)?;
    i16::try_from(scaled).map_err(|_|E::InvalidData)
}
fn refine_ac(bits:&mut Entropy<'_>,coefficient:&mut i16,step:i32)->Result<(),E>{
    if *coefficient==0{return Ok(());}
    if bits.bit()?!=0{
        let value=*coefficient as i32;
        if value.abs()&step!=0{return Err(E::InvalidData);}
        let next=if value>0{value+step}else{value-step};
        *coefficient=i16::try_from(next).map_err(|_|E::InvalidData)?;
    }Ok(())
}
fn progressive_block(bits:&mut Entropy<'_>,coeff:&mut[i16;64],predictor:&mut i32,band:ProgressiveBand,dc:Option<&Huffman>,ac:Option<&Huffman>,eob:&mut usize)->Result<(),E>{
    let ProgressiveBand{ss,se,ah,al}=band;let step=1i32<<al;
    if ss==0{
        if ah==0{
            let n=dc.ok_or(E::InvalidData)?.read(bits)?;if n>11{return Err(E::InvalidData);}
            *predictor=predictor.checked_add(bits.extend(n)?).ok_or(E::InvalidData)?;
            coeff[0]=shifted(*predictor,al)?;
        }else if bits.bit()?!=0{
            // DC point transform uses signed arithmetic shift, so adding the
            // least significant bit is a two's-complement bit operation.
            let value=coeff[0]as i32;if value&step!=0{return Err(E::InvalidData);}
            coeff[0]=i16::try_from(value|step).map_err(|_|E::InvalidData)?;
        }
        return Ok(());
    }
    let table=ac.ok_or(E::InvalidData)?;let mut k=ss;
    if ah==0{
        if *eob>0{*eob-=1;return Ok(());}
        while k<=se{
            let code=table.read(bits)?;let run=(code>>4)as usize;let size=code&15;
            if size==0{
                if run==15{if k+16>se+1{return Err(E::InvalidData);}k+=16;continue;}
                *eob=(1usize<<run)+bits.read(run as u8)?as usize-1;break;
            }
            if size>10||k+run>se{return Err(E::InvalidData);}
            k+=run;let natural=ZIGZAG[k];
            if coeff[natural]!=0{return Err(E::InvalidData);}
            coeff[natural]=shifted(bits.extend(size)?,al)?;k+=1;
        }
        return Ok(());
    }
    // AC refinement: codes count only zero coefficients. Every preexisting
    // nonzero encountered during a run consumes its own refinement bit.
    while k<=se&&*eob==0{
        let code=table.read(bits)?;let run=(code>>4)as usize;let size=code&15;
        if size==0&&run<15{*eob=(1usize<<run)+bits.read(run as u8)?as usize;break;}
        let new_value=match size{
            0 if run==15=>None,
            1=>Some(if bits.bit()?==0{-(step as i16)}else{step as i16}),
            _=>return Err(E::InvalidData),
        };
        let mut zeros=if new_value.is_none(){16}else{run};
        let mut placed=false;
        while k<=se{
            let c=&mut coeff[ZIGZAG[k]];
            if *c!=0{refine_ac(bits,c,step)?;k+=1;continue;}
            if zeros>0{
                zeros-=1;k+=1;
                if new_value.is_none()&&zeros==0{break;}
                continue;
            }
            *c=new_value.ok_or(E::InvalidData)?;placed=true;k+=1;break;
        }
        if zeros!=0||new_value.is_some()&&!placed{return Err(E::InvalidData);}
    }
    if *eob>0{
        while k<=se{let c=&mut coeff[ZIGZAG[k]];if *c!=0{refine_ac(bits,c,step)?;}k+=1;}
        *eob-=1;
    }Ok(())
}
fn progressive_scan(frame:&mut Frame,header:&[u8],bits:&mut Entropy<'_>,quant:&[Option<[u16;64]>;4],dc:&[Option<Huffman>;4],ac:&[Option<Huffman>;4],restart:usize)->Result<(),E>{
    if header.is_empty(){return Err(E::InvalidData);}
    let n=header[0]as usize;
    if n==0||n>frame.components.len()||header.len()!=1+2*n+3{return Err(E::InvalidData);}
    let params=&header[1+2*n..];let band=ProgressiveBand{ss:params[0]as usize,se:params[1]as usize,ah:params[2]>>4,al:params[2]&15};
    if band.ss>band.se||band.se>=64||band.al>13||band.ah>13||band.ah!=0&&band.ah!=band.al+1||
        band.ss==0&&band.se!=0||band.ss!=0&&n!=1{return Err(E::InvalidData);}
    frame.scan_count=frame.scan_count.checked_add(1).filter(|&v|v<=MAX_PROGRESSIVE_SCANS).ok_or(E::TooLarge)?;
    let mut selectors=Vec::with_capacity(n);
    for s in header[1..1+2*n].chunks_exact(2){
        let index=frame.components.iter().position(|c|c.id==s[0]).ok_or(E::InvalidData)?;
        if selectors.iter().any(|&(i,_,_)|i==index){return Err(E::InvalidData);}
        let td=(s[1]>>4)as usize;let ta=(s[1]&15)as usize;
        if td>=4||ta>=4||band.ss==0&&band.ah==0&&dc[td].is_none()||band.ss!=0&&ac[ta].is_none(){return Err(E::InvalidData);}
        let c=&mut frame.components[index];let q=quant[c.quant].ok_or(E::InvalidData)?;
        if c.progressive_quant.is_some_and(|old|old!=q){return Err(E::UnsupportedFeature("JPEG changing progressive quant table"));}
        c.progressive_quant=Some(q);
        if band.ss!=0&&c.bands[0]<0{return Err(E::InvalidData);}
        for &old in &c.bands[band.ss..=band.se]{
            if band.ah==0&&old!=-1||band.ah!=0&&old!=band.ah as i8{return Err(E::InvalidData);}
        }
        selectors.push((index,td,ta));
    }
    if frame.components[0].data.is_empty(){frame.allocate()?;}
    let (cols,rows)=if n==1{
        let c=&frame.components[selectors[0].0];(c.width.div_ceil(8),c.height.div_ceil(8))
    }else{(frame.width.div_ceil(frame.hmax*8),frame.height.div_ceil(frame.vmax*8))};
    let blocks_per_mcu=if n==1{1}else{selectors.iter().map(|&(i,_,_)|frame.components[i].h*frame.components[i].v).sum()};
    let work=cols.checked_mul(rows).and_then(|v|v.checked_mul(blocks_per_mcu)).and_then(|v|v.checked_mul(band.se-band.ss+1)).ok_or(E::TooLarge)?;
    frame.progressive_work=frame.progressive_work.checked_sub(work).ok_or(E::TooLarge)?;
    let(mut mcu,mut sequence,mut eob)=(0usize,0u8,0usize);
    for &(i,_,_) in &selectors{frame.components[i].predictor=0;}
    for row in 0..rows{for col in 0..cols{
        if restart!=0&&mcu!=0&&mcu%restart==0{
            if eob!=0{return Err(E::InvalidData);}
            bits.expect_marker(0xd0+sequence)?;sequence=(sequence+1)%8;
            for &(i,_,_) in &selectors{frame.components[i].predictor=0;}
        }
        for &(i,td,ta) in &selectors{
            let c=&mut frame.components[i];
            let (bh,bv)=if n==1{(1,1)}else{(c.h,c.v)};
            for by in 0..bv{for bx in 0..bh{
                let block_index=(row*bv+by)*(c.stride/8)+col*bh+bx;
                let coeff=c.coefficients.get_mut(block_index).ok_or(E::InvalidData)?;
                progressive_block(bits,coeff,&mut c.predictor,band,dc[td].as_ref(),ac[ta].as_ref(),&mut eob)?;
            }}
        }
        mcu+=1;
    }}
    if eob!=0{return Err(E::InvalidData);}
    for &(i,_,_) in &selectors{frame.components[i].bands[band.ss..=band.se].fill(band.al as i8);}
    Ok(())
}
fn finish_progressive(frame:&mut Frame)->Result<(),E>{
    let basis=basis();
    for c in &mut frame.components{
        // This local decoder accepts complete progression only. EOI with
        // omitted bands or coarse final refinement is explicit unsupported.
        if c.bands.iter().any(|&b|b!=0){return Err(E::UnsupportedFeature("JPEG incomplete progressive precision"));}
        let q=c.progressive_quant.ok_or(E::InvalidData)?;let stride=c.stride/8;
        if stride==0||c.coefficients.is_empty(){return Err(E::InvalidData);}
        for (i,block) in c.coefficients.iter().enumerate(){
            let coeff=std::array::from_fn(|k|block[k]as i32*q[k]as i32);let output=idct(&coeff,&basis);
            let x=i%stride*8;let y=i/stride*8;
            for row in 0..8{let start=(y+row)*c.stride+x;c.data[start..start+8].copy_from_slice(&output[row*8..row*8+8]);}
        }
        c.coefficients=Vec::new();c.scanned=true;
    }Ok(())
}
/// Decode one bounded local sequential or complete progressive JPEG into opaque-alpha RGBA8.
/// JPEG sample bytes are interpreted according to JFIF YCbCr; ICC and Exif
/// display transforms are not applied (glTF defines encoding at texture use).
pub fn decode_jpeg_texture(bytes:&[u8])->Result<TextureImage,TextureError>{
    if bytes.len()>MAX_BYTES{return Err(E::TooLarge);}
    if bytes.get(..2)!=Some([0xff,0xd8].as_slice()){return Err(E::InvalidData);}
    let mut at=2;let mut frame:Option<Frame>=None;let mut quant:[Option<[u16;64]>;4]=[None;4];
    let mut dc:[Option<Huffman>;4]=std::array::from_fn(|_|None);let mut ac:[Option<Huffman>;4]=std::array::from_fn(|_|None);
    let mut restart=0;let mut jfif=false;let mut adobe=None;
    let mut already_read_marker=None;
    loop{
        let kind=if let Some(v)=already_read_marker.take(){v}else{marker(bytes,&mut at)?};
        if kind==0xd9{
            let mut frame=frame.ok_or(E::InvalidData)?;
            if at!=bytes.len(){return Err(E::InvalidData);}
            if frame.progressive{finish_progressive(&mut frame)?;}
            if frame.components.iter().any(|c|!c.scanned){return Err(E::InvalidData);}
            return frame.output(adobe,jfif);
        }
        if kind==0xd8||(0xd0..=0xd7).contains(&kind)||kind==0x01{return Err(E::InvalidData);}
        let data=segment(bytes,&mut at)?;
        match kind{
            0xc0|0xc2=>{if frame.is_some(){return Err(E::InvalidData);}frame=Some(Frame::parse(data,kind==0xc2)?);}
            0xc1|0xc3|0xc5..=0xc7|0xc9..=0xcb|0xcd..=0xcf=>return Err(E::UnsupportedFeature("unsupported JPEG coding")),
            0xdb=>{
                if data.is_empty(){return Err(E::InvalidData);}
                let mut i=0;while i<data.len(){
                    let info=data[i];i+=1;let index=(info&15)as usize;if info>>4!=0||index>=4{return Err(E::UnsupportedFeature("JPEG quantization type"));}
                    let raw=data.get(i..i+64).ok_or(E::InvalidData)?;let mut q=[0u16;64];
                    for (k,&v) in raw.iter().enumerate(){if v==0{return Err(E::InvalidData);}q[ZIGZAG[k]]=v as u16;}
                    quant[index]=Some(q);i+=64;
                }
            }
            0xc4=>{
                if data.is_empty(){return Err(E::InvalidData);}
                let mut i=0;while i<data.len(){
                    let info=data[i];i+=1;let index=(info&15)as usize;let ty=info>>4;
                    if index>=4||ty>1{return Err(E::InvalidData);}
                    let lengths=data.get(i..i+16).ok_or(E::InvalidData)?;i+=16;let count=lengths.iter().map(|&v|v as usize).sum::<usize>();
                    let symbols=data.get(i..i+count).ok_or(E::InvalidData)?;i+=count;let h=Huffman::new(lengths,symbols)?;
                    if ty==0{dc[index]=Some(h);}else{ac[index]=Some(h);}
                }
            }
            0xdd=>{if data.len()!=2{return Err(E::InvalidData);}restart=be16(data,0)?;}
            0xe0=>{if data.starts_with(b"JFIF\0"){if data.len()<14{return Err(E::InvalidData);}jfif=true;}}
            0xee=>{if data.starts_with(b"Adobe"){if data.len()<12{return Err(E::InvalidData);}let transform=data[11];if adobe.is_some_and(|v|v!=transform){return Err(E::InvalidData);}adobe=Some(transform);}}
            0xe1..=0xed|0xef|0xfe=>{} // Metadata only, no interpretation or external resolution.
            0xda=>{
                let frame=frame.as_mut().ok_or(E::InvalidData)?;
                if frame.components.len()==3&&adobe.is_some_and(|v|v!=1){return Err(E::UnsupportedFeature("JPEG color interpretation"));}
                let mut bits=Entropy{bytes,at,current:0,remaining:0};
                if frame.progressive{progressive_scan(frame,data,&mut bits,&quant,&dc,&ac,restart)?;}else{scan(frame,data,&mut bits,&quant,&dc,&ac,restart)?;}
                bits.align()?;
                already_read_marker=Some(marker(bytes,&mut bits.at)?);at=bits.at;
            }
            _=>return Err(E::UnsupportedFeature("JPEG marker")),
        }
    }
}
