//! Original scalar decoder for ratified EXT_meshopt_compression Appendix A/B.
//! Reference Khronos spec blob 0595ea72 and meshoptimizer f098fa61 codec source
//! for boundary conventions. No foreign runtime/FFI; no encoder or v1 vertex
//! codec support is claimed here.
use std::{error::Error,fmt};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum MeshoptMode { Attributes, Triangles, Indices }
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum MeshoptFilter { #[default] None, Octahedral, Quaternion, Exponential }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum MeshoptError { InvalidLayout, InvalidData, UnsupportedVersion(u8), TooLarge }
impl fmt::Display for MeshoptError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"meshopt decode error: {self:?}")}}
impl Error for MeshoptError{}
type R<T>=Result<T,MeshoptError>;
const LIMIT:usize=256*1024*1024;
const BAD:MeshoptError=MeshoptError::InvalidData;

struct Cursor<'a>{bytes:&'a[u8],offset:usize}
impl<'a> Cursor<'a>{
    fn new(bytes:&'a[u8])->Self{Self{bytes,offset:0}}
    fn take(&mut self,n:usize)->R<&'a[u8]>{
        let end=self.offset.checked_add(n).ok_or(MeshoptError::TooLarge)?;
        let out=self.bytes.get(self.offset..end).ok_or(BAD)?;
        self.offset=end;Ok(out)
    }
    fn byte(&mut self)->R<u8>{Ok(self.take(1)?[0])}
    fn leb(&mut self)->R<u32>{
        let mut value=0u32;
        for k in 0..5{
            let b=self.byte()?;
            if k==4&&b>15{return Err(BAD);}
            value|=u32::from(b&127)<<(7*k);
            if b&128==0{return Ok(value);}
        }
        Err(BAD)
    }
    fn finished(&self)->R<()>{if self.offset==self.bytes.len(){Ok(())}else{Err(BAD)}}
}
fn header(bytes:&[u8],expected:u8)->R<()>{
    let b=*bytes.first().ok_or(BAD)?;
    if b==expected{Ok(())}
    else if b&0xf0==expected&0xf0{Err(MeshoptError::UnsupportedVersion(b&15))}
    else{Err(BAD)}
}
fn unzig8(v:u8)->u8{(v>>1)^0u8.wrapping_sub(v&1)}
fn unzig32(v:u32)->u32{(v>>1)^0u32.wrapping_sub(v&1)}
fn attributes(bytes:&[u8],count:usize,stride:usize,out:&mut[u8])->R<()>{
    header(bytes,0xa0)?;
    let tail=stride.max(32);
    if bytes.len()<1+tail{return Err(BAD);}
    // Baseline is the last stride bytes; short strides have leading tail pad.
    let mut last=[0u8;256];
    last[..stride].copy_from_slice(&bytes[bytes.len()-stride..]);
    let mut r=Cursor::new(&bytes[1..bytes.len()-tail]);
    let block_max=((8192/stride)&!15).min(256);
    let mut base=0;
    while base<count{
        let n=(count-base).min(block_max);
        let groups=n.div_ceil(16);
        for lane in 0..stride{
            let headers=r.take(groups.div_ceil(4))?;
            let mut previous=last[lane];
            for group in 0..groups{
                let encoding=(headers[group/4]>>(2*(group%4)))&3;
                let mut deltas=[0u8;16];
                match encoding{
                    0=>{},
                    1|2=>{
                        let bits=if encoding==1{2}else{4};
                        let packed=r.take(16*bits/8)?;
                        let mask=(1u8<<bits)-1;
                        for (i,d) in deltas.iter_mut().enumerate(){
                            let bit=i*bits;
                            let raw=(packed[bit/8]>>(8-bits-bit%8))&mask;
                            *d=if raw==mask{r.byte()?}else{raw};
                        }
                    }
                    3=>deltas.copy_from_slice(r.take(16)?),
                    _=>return Err(BAD),
                }
                let valid=(n-group*16).min(16);
                for (i,&d) in deltas[..valid].iter().enumerate(){
                    previous=previous.wrapping_add(unzig8(d));
                    out[(base+group*16+i)*stride+lane]=previous;
                }
            }
            last[lane]=previous;
        }
        base+=n;
    }
    r.finished()
}
struct Fifo<T:Copy>{entries:[Option<T>;16],front:usize}
impl<T:Copy> Fifo<T>{
    fn new()->Self{Self{entries:[None;16],front:0}}
    fn push(&mut self,v:T){self.front=(self.front+15)&15;self.entries[self.front]=Some(v);}
    fn get(&self,i:usize)->R<T>{if i>=16{return Err(BAD);}self.entries[(self.front+i)&15].ok_or(BAD)}
}
fn emit(out:&mut[u8],stride:usize,i:usize,v:u32)->R<()>{
    let p=i*stride;
    if stride==2{let v=u16::try_from(v).map_err(|_|BAD)?;out[p..p+2].copy_from_slice(&v.to_le_bytes());}
    else{out[p..p+4].copy_from_slice(&v.to_le_bytes());}
    Ok(())
}
fn next_index(next:&mut u32)->u32{let v=*next;*next=next.wrapping_add(1);v}
fn free_index(r:&mut Cursor<'_>,last:&mut u32)->R<u32>{
    *last=last.wrapping_add(unzig32(r.leb()?));Ok(*last)
}
fn aux_vertex(code:u8,vertices:&Fifo<u32>,next:&mut u32,last:&mut u32,r:&mut Cursor<'_>)->R<u32>{
    match code{0=>Ok(next_index(next)),15=>free_index(r,last),1..=14=>vertices.get(usize::from(code-1)),_=>Err(BAD)}
}
fn triangles(bytes:&[u8],count:usize,stride:usize,out:&mut[u8])->R<()>{
    header(bytes,0xe1)?;
    let n=count/3;
    if bytes.len()<1+n+16{return Err(BAD);}
    let codes=&bytes[1..1+n];let table=&bytes[bytes.len()-16..];
    if table[14..]!=[0,0]||table[..14].iter().any(|&v|v&15==15||v>>4==15){return Err(BAD);}
    let mut r=Cursor::new(&bytes[1+n..bytes.len()-16]);
    let mut edges=Fifo::<(u32,u32)>::new();
    let mut vertices=Fifo::<u32>::new();
    let (mut next,mut last)=(0u32,0u32);
    for (i,&code) in codes.iter().enumerate(){
        let (a,b,c)=if code<0xf0{
            let (a,b)=edges.get(usize::from(code>>4))?;
            let low=code&15;
            let c=match low{
                0=>next_index(&mut next),
                1..=12=>vertices.get(usize::from(low))?,
                13=>{last=last.wrapping_sub(1);last},
                14=>{last=last.wrapping_add(1);last},
                15=>free_index(&mut r,&mut last)?,
                _=>return Err(BAD),
            };
            edges.push((c,b));edges.push((a,c));
            if low==0||low>=13{vertices.push(c);}
            (a,b,c)
        }else{
            let auxiliary=if code<0xfe{table[usize::from(code&15)]}else{r.byte()?};
            if code>=0xfe&&auxiliary==0{next=0;}
            let (z,w)=(auxiliary>>4,auxiliary&15);
            // Both auxiliary reads see the same old vertex FIFO; updates
            // happen only after all three vertices are reconstructed.
            let a=if code==0xff{free_index(&mut r,&mut last)?}else{next_index(&mut next)};
            let b=aux_vertex(z,&vertices,&mut next,&mut last,&mut r)?;
            let c=aux_vertex(w,&vertices,&mut next,&mut last,&mut r)?;
            edges.push((b,a));edges.push((c,b));edges.push((a,c));
            vertices.push(a);
            if z==0||z==15{vertices.push(b);}
            if w==0||w==15{vertices.push(c);}
            (a,b,c)
        };
        for (j,v) in [a,b,c].into_iter().enumerate(){emit(out,stride,3*i+j,v)?;}
    }
    r.finished()
}
fn indices(bytes:&[u8],count:usize,stride:usize,out:&mut[u8])->R<()>{
    header(bytes,0xd1)?;
    if bytes.len()<5||bytes[bytes.len()-4..]!=[0u8;4]{return Err(BAD);}
    let mut r=Cursor::new(&bytes[1..bytes.len()-4]);let mut last=[0u32;2];
    for i in 0..count{
        let v=r.leb()?;
        let which=(v&1)as usize;
        last[which]=last[which].wrapping_add(unzig32(v>>1));
        emit(out,stride,i,last[which])?;
    }
    r.finished()
}
fn component(p:&[u8],width:usize,i:usize)->i32{
    if width==1{i32::from(p[i]as i8)}else{i32::from(i16::from_le_bytes([p[i*2],p[i*2+1]]))}
}
fn put_component(p:&mut[u8],width:usize,i:usize,v:i32){
    if width==1{p[i]=v as i8 as u8;}else{p[i*2..i*2+2].copy_from_slice(&(v as i16).to_le_bytes());}
}
fn valid_one(one:i32,minimum:i32,maximum:i32)->bool{one>=minimum&&one<=maximum&&(one&(one+1))==0}
fn octahedral(out:&mut[u8],stride:usize)->R<()>{
    let width=stride/4;let maximum=if width==1{127}else{32767};
    for p in out.chunks_exact_mut(stride){
        let one=component(p,width,2);
        let (a,b)=(component(p,width,0),component(p,width,1));
        if !valid_one(one,1,maximum)||a.abs()>one||b.abs()>one{return Err(BAD);}
        let mut x=f64::from(a)/f64::from(one);let mut y=f64::from(b)/f64::from(one);
        let z=1.0-x.abs()-y.abs();
        if z<0.0{x-=(-z).copysign(x);y-=(-z).copysign(y);}
        let length=x.hypot(y).hypot(z);
        if length<=0.0||!length.is_finite(){return Err(BAD);}
        for(i,v) in [x,y,z].into_iter().enumerate(){put_component(p,width,i,(v/length*f64::from(maximum)).round()as i32);}
        // Fourth component (e.g. handedness) remains raw.
    }
    Ok(())
}
fn quaternion(out:&mut[u8])->R<()>{
    for p in out.chunks_exact_mut(8){
        let encoded=component(p,2,3);
        let one=encoded|3;
        if !valid_one(one,7,32767){return Err(BAD);}
        let which=(encoded&3)as usize;
        let original=[component(p,2,0),component(p,2,1),component(p,2,2)];
        if original.iter().any(|v|v.abs()>one){return Err(BAD);}
        let k=std::f64::consts::FRAC_1_SQRT_2/f64::from(one);
        let [x,y,z]=original.map(|v|f64::from(v)*k);
        let w=(1.0-x*x-y*y-z*z).max(0.0).sqrt();
        for(i,v) in [w,x,y,z].into_iter().enumerate(){put_component(p,2,(which+i)%4,(v*32767.0).round()as i32);}
    }
    Ok(())
}
fn exponential(out:&mut[u8])->R<()>{
    for p in out.chunks_exact_mut(4){
        let raw=i32::from_le_bytes([p[0],p[1],p[2],p[3]]);
        let exponent=raw>>24;
        if !(-100..=100).contains(&exponent){return Err(BAD);}
        let mantissa=(raw<<8)>>8;
        let value=(f64::from(mantissa)*2.0f64.powi(exponent))as f32;
        if !value.is_finite(){return Err(BAD);}
        p.copy_from_slice(&value.to_le_bytes());
    }
    Ok(())
}

/// Decode EXT_meshopt_compression's published attribute (a0), triangle (e1)
/// or index (d1) stream into exactly count*stride little-endian bytes. Strict
/// bounds include the complete tail and undefined FIFO references; filters
/// use independent scalar normalized arithmetic, not a SIMD-parity claim.
pub fn decode_meshopt(bytes:&[u8],count:usize,stride:usize,mode:MeshoptMode,filter:MeshoptFilter)->R<Vec<u8>>{
    if count==0{return Err(MeshoptError::InvalidLayout);}
    if bytes.len()>LIMIT{return Err(MeshoptError::TooLarge);}
    let valid=match mode{
        MeshoptMode::Attributes=>(4..=256).contains(&stride)&&stride%4==0,
        MeshoptMode::Triangles=>matches!(stride,2|4)&&count%3==0&&filter==MeshoptFilter::None,
        MeshoptMode::Indices=>matches!(stride,2|4)&&filter==MeshoptFilter::None,
    };
    let filter_valid=match filter{
        MeshoptFilter::None=>true,MeshoptFilter::Octahedral=>matches!(stride,4|8),
        MeshoptFilter::Quaternion=>stride==8,MeshoptFilter::Exponential=>stride%4==0,
    };
    if !valid||!filter_valid{return Err(MeshoptError::InvalidLayout);}
    let n=count.checked_mul(stride).filter(|&n|n<=LIMIT).ok_or(MeshoptError::TooLarge)?;
    // Reject impossible streams before allocating their declared output.
    let minimum=match mode{
        MeshoptMode::Attributes=>{
            header(bytes,0xa0)?;
            let max=((8192/stride)&!15).min(256);
            let (full,remainder)=(count/max,count%max);
            let lane_headers=full*(max.div_ceil(16).div_ceil(4))+remainder.div_ceil(16).div_ceil(4);
            1+stride.max(32)+stride*lane_headers
        },
        MeshoptMode::Triangles=>{header(bytes,0xe1)?;17+count/3},
        MeshoptMode::Indices=>{header(bytes,0xd1)?;5+count},
    };
    if bytes.len()<minimum{return Err(BAD);}
    let mut out=Vec::new();out.try_reserve_exact(n).map_err(|_|MeshoptError::TooLarge)?;out.resize(n,0);
    match mode{
        MeshoptMode::Attributes=>attributes(bytes,count,stride,&mut out)?,
        MeshoptMode::Triangles=>triangles(bytes,count,stride,&mut out)?,
        MeshoptMode::Indices=>indices(bytes,count,stride,&mut out)?,
    }
    match filter{
        MeshoptFilter::None=>{},MeshoptFilter::Octahedral=>octahedral(&mut out,stride)?,
        MeshoptFilter::Quaternion=>quaternion(&mut out)?,MeshoptFilter::Exponential=>exponential(&mut out)?,
    }
    Ok(out)
}

/// Release-candidate KHR_meshopt_compression filters. Existing ratified EXT
/// filter values are reused; COLOR is intentionally a separate opt-in type.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum MeshoptKhrFilter { Ext(MeshoptFilter), Color }
impl Default for MeshoptKhrFilter{fn default()->Self{Self::Ext(MeshoptFilter::None)}}
fn lane_v1(r:&mut Cursor<'_>,n:usize,control:u8,out:&mut[u8;256])->R<()>{
    match control{
        2=>{out[..n].fill(0);return Ok(());}
        3=>{out[..n].copy_from_slice(r.take(n)?);return Ok(());}
        0|1=>{},
        _=>return Err(BAD),
    }
    let groups=n.div_ceil(16);let headers=r.take(groups.div_ceil(4))?;
    if groups%4!=0&&headers[headers.len()-1]>>(2*(groups%4))!=0{return Err(BAD);}
    let widths=if control==0{[0,1,2,4]}else{[1,2,4,8]};
    for group in 0..groups{
        let bits=widths[usize::from((headers[group/4]>>(2*(group%4)))&3)];
        let mut deltas=[0u8;16];
        match bits{
            0=>{},
            8=>deltas.copy_from_slice(r.take(16)?),
            1|2|4=>{
                let packed=r.take(16*bits/8)?;
                let mask=(1u8<<bits)-1;
                for (i,v) in deltas.iter_mut().enumerate(){
                    let bit=i*bits;
                    // RC 1-bit groups pack from the low end of each byte.
                    let shift=if bits==1{bit%8}else{8-bits-bit%8};
                    let delta=(packed[bit/8]>>shift)&mask;
                    *v=if delta==mask{r.byte()?}else{delta};
                }
            }
            _=>return Err(BAD),
        }
        let start=group*16;let valid=(n-start).min(16);
        out[start..start+valid].copy_from_slice(&deltas[..valid]);
    }
    Ok(())
}
fn unzig16(v:u16)->u16{(v>>1)^0u16.wrapping_sub(v&1)}
fn attributes_v1(bytes:&[u8],count:usize,stride:usize,out:&mut[u8])->R<()>{
    header(bytes,0xa1)?;
    let channels_count=stride/4;
    let tail_size=stride+channels_count;
    let padded=tail_size.max(24);
    let max=((8192/stride)&!15).min(256);
    let minimum=1+padded+count.div_ceil(max)*channels_count;
    if bytes.len()<minimum{return Err(BAD);}
    let tail_start=bytes.len()-tail_size;
    let body_end=bytes.len()-padded;
    if bytes[body_end..tail_start].iter().any(|&x|x!=0){return Err(BAD);}
    let baseline=&bytes[tail_start..tail_start+stride];
    let channels=&bytes[tail_start+stride..];
    if channels.iter().any(|&v|v&15>2||v&15<2&&v>>4!=0){return Err(BAD);}
    let mut last=[0u8;256];last[..stride].copy_from_slice(baseline);
    let mut r=Cursor::new(&bytes[1..body_end]);
    let mut base=0usize;
    while base<count{
        let n=(count-base).min(max);
        let controls=r.take(channels_count)?;
        for (channel,&mode) in channels.iter().enumerate(){
            // Only four aligned lanes at a time: channel transform carries
            // little endian words and no full deinterleaved mesh allocation.
            let mut lanes=[[0u8;256];4];
            for(j,lane) in lanes.iter_mut().enumerate(){
                lane_v1(&mut r,n,(controls[channel]>>(j*2))&3,lane)?;
            }
            let k=4*channel;let mut previous:[u8;4]=last[k..k+4].try_into().map_err(|_|BAD)?;
            for i in 0..n{
                let delta=[lanes[0][i],lanes[1][i],lanes[2][i],lanes[3][i]];
                match mode&15{
                    0=>for j in 0..4{previous[j]=previous[j].wrapping_add(unzig8(delta[j]));},
                    1=>for j in [0,2]{
                        let p=u16::from_le_bytes([previous[j],previous[j+1]]);
                        let d=u16::from_le_bytes([delta[j],delta[j+1]]);
                        previous[j..j+2].copy_from_slice(&p.wrapping_add(unzig16(d)).to_le_bytes());
                    },
                    2=>{
                        let p=u32::from_le_bytes(previous);
                        let d=u32::from_le_bytes(delta).rotate_right(u32::from(mode>>4));
                        previous=(p^d).to_le_bytes();
                    }
                    _=>return Err(BAD),
                }
                let at=(base+i)*stride+k;
                out[at..at+4].copy_from_slice(&previous);
            }
            last[k..k+4].copy_from_slice(&previous);
        }
        base+=n;
    }
    r.finished()
}
fn unsigned_component(p:&[u8],width:usize,i:usize)->i32{
    if width==1{i32::from(p[i])}else{i32::from(u16::from_le_bytes([p[i*2],p[i*2+1]]))}
}
fn color_filter(out:&mut[u8],stride:usize)->R<()>{
    let width=stride/4;let maximum=if width==1{255}else{65535};
    for p in out.chunks_exact_mut(stride){
        let a=unsigned_component(p,width,3);
        if a<2{return Err(BAD);}
        let bits=(a as u32).ilog2()+1;
        let mask=(1i32<<bits)-1;let half=mask>>1;
        let y=unsigned_component(p,width,0);
        let co=component(p,width,1);let cg=component(p,width,2);
        if y>mask||co.abs()>half||cg.abs()>half{return Err(BAD);}
        let a=(a&half)*2+(a&1);
        let rgb=[y+co-cg,y+cg,y-co-cg,a];
        if rgb.iter().any(|&v|v<0||v>mask){return Err(BAD);}
        for(i,v) in rgb.into_iter().enumerate(){
            let q=(i64::from(v)*i64::from(maximum)+i64::from(mask/2))/i64::from(mask);
            // put_component preserves the low 8/16 bits of this unsigned
            // color even though the EXT vector path uses signed components.
            put_component(p,width,i,q as i32);
        }
    }
    Ok(())
}

/// Explicit release-candidate KHR decode, including upgraded a1 channel
/// controls, a0 compatibility and YCoCg COLOR. Existing decode_meshopt keeps
/// accepting only ratified EXT bitstreams and EXT filters.
pub fn decode_meshopt_khr(bytes:&[u8],count:usize,stride:usize,mode:MeshoptMode,filter:MeshoptKhrFilter)->R<Vec<u8>>{
    let ext_filter=match filter{MeshoptKhrFilter::Ext(f)=>f,MeshoptKhrFilter::Color=>MeshoptFilter::None};
    if filter==MeshoptKhrFilter::Color&&(!matches!(stride,4|8)||mode!=MeshoptMode::Attributes){
        return Err(MeshoptError::InvalidLayout);
    }
    let mut out=if mode==MeshoptMode::Attributes&&bytes.first()==Some(&0xa1){
        if count==0||!(4..=256).contains(&stride)||stride%4!=0{return Err(MeshoptError::InvalidLayout);}
        if bytes.len()>LIMIT{return Err(MeshoptError::TooLarge);}
        let valid=match ext_filter{
            MeshoptFilter::None=>true,MeshoptFilter::Octahedral=>matches!(stride,4|8),
            MeshoptFilter::Quaternion=>stride==8,MeshoptFilter::Exponential=>stride%4==0,
        };
        if !valid{return Err(MeshoptError::InvalidLayout);}
        let n=count.checked_mul(stride).filter(|&n|n<=LIMIT).ok_or(MeshoptError::TooLarge)?;
        let max=((8192/stride)&!15).min(256);
        if bytes.len()<1+(stride+stride/4).max(24)+count.div_ceil(max)*(stride/4){return Err(BAD);}
        let mut out=Vec::new();out.try_reserve_exact(n).map_err(|_|MeshoptError::TooLarge)?;out.resize(n,0);
        attributes_v1(bytes,count,stride,&mut out)?;
        match ext_filter{
            MeshoptFilter::None=>{},MeshoptFilter::Octahedral=>octahedral(&mut out,stride)?,
            MeshoptFilter::Quaternion=>quaternion(&mut out)?,MeshoptFilter::Exponential=>exponential(&mut out)?,
        }
        out
    }else{
        // KHR RC additionally requires zero tail padding in legacy a0.
        if mode==MeshoptMode::Attributes&&bytes.first()==Some(&0xa0)&&
            (4..=256).contains(&stride)&&stride%4==0&&bytes.len()>stride.max(32)&&
            bytes[bytes.len()-stride.max(32)..bytes.len()-stride].iter().any(|&v|v!=0){return Err(BAD);}
        decode_meshopt(bytes,count,stride,mode,ext_filter)?
    };
    if filter==MeshoptKhrFilter::Color{color_filter(&mut out,stride)?;}
    Ok(out)
}
