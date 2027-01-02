//! Native CFF1 Type 2 design-outline subset: Adobe TN 5176/5177, OpenType CFF.
//! No PostScript, hinter, rasterizer, or external code is executed. Bounded
//! vector-outline operation decoding is independent of glyph metadata.
use super::{BAD,R,Reader,slice,u16at,u32at,i16at,table,cmap,family_name};
use crate::font::{Font,FontError,TypefaceGlyph,Outline};
use std::collections::{BTreeMap,BTreeSet};

const STACK:usize=48;
const GLYPH_WORK:usize=100_000;
const FONT_WORK:usize=16_000_000;
type Dict=BTreeMap<u16,Vec<f64>>;
fn offset(v:f64)->R<usize>{
    if v.is_finite()&&v.fract()==0.0&&v>=0.0&&v<=u32::MAX as f64{Ok(v as usize)}else{Err(BAD)}
}
fn integer(v:f64)->R<i32>{
    if v.is_finite()&&v.fract()==0.0&&(i32::MIN as f64..=i32::MAX as f64).contains(&v){Ok(v as i32)}else{Err(BAD)}
}
fn index<'a>(bytes:&'a[u8],at:&mut usize)->R<Vec<&'a[u8]>>{
    let mut r=Reader{bytes,pos:*at};
    let n=usize::from(r.u16()?);
    if n==0{*at=r.pos;return Ok(Vec::new());}
    let width=usize::from(r.u8()?);
    if !(1..=4).contains(&width){return Err(BAD);}
    let mut offsets=Vec::with_capacity(n+1);
    for _ in 0..=n{
        let mut v=0u32;
        for _ in 0..width{v=(v<<8)|u32::from(r.u8()?);}
        if v==0||offsets.last().is_some_and(|&p|p>v){return Err(BAD);}
        offsets.push(v);
    }
    if offsets[0]!=1{return Err(BAD);}
    let data=r.take((offsets[n]-1)as usize)?;
    let out=offsets.windows(2).map(|w|slice(data,(w[0]-1)as usize,(w[1]-w[0])as usize)).collect::<R<Vec<_>>>()?;
    *at=r.pos;Ok(out)
}
fn real(r:&mut Reader<'_>)->R<f64>{
    let mut s=String::new();
    while s.len()<64{
        let b=r.u8()?;
        for n in [b>>4,b&15]{
            match n{
                0..=9=>s.push(char::from(b'0'+n)),10=>s.push('.'),11=>s.push('e'),12=>s.push_str("e-"),
                14=>s.push('-'),15=>{let v=s.parse::<f64>().map_err(|_|BAD)?;return if v.is_finite(){Ok(v)}else{Err(BAD)}},
                _=>return Err(BAD),
            }
        }
    }
    Err(BAD)
}
fn operand(first:u8,r:&mut Reader<'_>,dict:bool)->R<Option<f64>>{
    Ok(Some(match first{
        32..=246=>f64::from(first)-139.0,
        247..=250=>f64::from(first-247)*256.0+f64::from(r.u8()?)+108.0,
        251..=254=>-f64::from(first-251)*256.0-f64::from(r.u8()?)-108.0,
        28=>f64::from(r.i16()?),
        29 if dict=>f64::from(i32::from_be_bytes(r.take(4)?.try_into().map_err(|_|BAD)?)),
        30 if dict=>real(r)?,
        255 if !dict=>f64::from(i32::from_be_bytes(r.take(4)?.try_into().map_err(|_|BAD)?))/65536.0,
        _=>return Ok(None),
    }))
}
fn dict(bytes:&[u8])->R<Dict>{
    if bytes.len()>64*1024{return Err(FontError::TooLarge);}
    let mut r=Reader{bytes,pos:0};let mut args=Vec::new();let mut out=Dict::new();
    while r.pos<bytes.len(){
        let first=r.u8()?;
        if let Some(v)=operand(first,&mut r,true)?{
            if args.len()>=STACK{return Err(BAD);}
            args.push(v);
        }else{
            let op=if first==12{0x0c00|u16::from(r.u8()?)}else if first<=21{u16::from(first)}else{return Err(BAD)};
            if out.insert(op,std::mem::take(&mut args)).is_some(){return Err(BAD);}
        }
    }
    if !args.is_empty(){return Err(BAD);}
    Ok(out)
}
fn single(d:&Dict,op:u16)->R<Option<f64>>{
    if let Some(a)=d.get(&op){if a.len()!=1{return Err(BAD);}Ok(Some(a[0]))}else{Ok(None)}
}
fn required(d:&Dict,op:u16)->R<usize>{offset(single(d,op)?.ok_or(BAD)?)}
fn private_subrs<'a>(bytes:&'a[u8],d:&Dict,necessary:bool)->R<Vec<&'a[u8]>>{
    let Some(a)=d.get(&18)else{return if necessary{Err(BAD)}else{Ok(Vec::new())}};
    if a.len()!=2{return Err(BAD);}
    let size=offset(a[0])?;let start=offset(a[1])?;
    let p=dict(slice(bytes,start,size)?)?;
    if let Some(n)=single(&p,19)?{
        let n=offset(n)?;
        if n<size{return Err(BAD);}
        let mut pos=start.checked_add(n).ok_or(BAD)?;
        index(bytes,&mut pos)
    }else{Ok(Vec::new())}
}
fn fd_selection(bytes:&[u8],at:usize,n:usize,fd_count:usize)->R<Vec<usize>>{
    let mut r=Reader{bytes,pos:at};
    let mut out=Vec::with_capacity(n);
    match r.u8()?{
        0=>for &fd in r.take(n)?{
            if usize::from(fd)>=fd_count{return Err(BAD);}
            out.push(usize::from(fd));
        },
        3=>{
            let count=usize::from(r.u16()?);
            if count==0||count>n{return Err(BAD);}
            let mut ranges=Vec::with_capacity(count);
            for _ in 0..count{
                let start=usize::from(r.u16()?);let fd=usize::from(r.u8()?);
                if fd>=fd_count||start>=n||ranges.last().is_some_and(|&(p,_)|p>=start){return Err(BAD);}
                ranges.push((start,fd));
            }
            if ranges[0].0!=0||usize::from(r.u16()?)!=n{return Err(BAD);}
            for(i,&(start,fd))in ranges.iter().enumerate(){
                let end=ranges.get(i+1).map_or(n,|r|r.0);
                out.extend(std::iter::repeat_n(fd,end-start));
            }
        }
        _=>return Err(FontError::Unsupported("CFF1 FDSelect format")),
    }
    Ok(out)
}
struct Cff<'a>{
    chars:Vec<&'a[u8]>,global:Vec<&'a[u8]>,local:Vec<Vec<&'a[u8]>>,
    selectors:Vec<usize>,matrix:[f64;6],
}
impl<'a> Cff<'a>{
    fn parse(bytes:&'a[u8],num:usize,units:u16)->R<Self>{
        let h=slice(bytes,0,4)?;
        if h[0]!=1||h[1]!=0||h[2]<4||!(1..=4).contains(&h[3]){
            return Err(FontError::Unsupported("CFF1 header"));
        }
        let mut pos=usize::from(h[2]);
        if index(bytes,&mut pos)?.len()!=1{return Err(FontError::Unsupported("CFF FontSet"));}
        let top=index(bytes,&mut pos)?;
        if top.len()!=1{return Err(BAD);}
        let top=dict(top[0])?;
        let _strings=index(bytes,&mut pos)?;
        let global=index(bytes,&mut pos)?;
        if single(&top,0x0c06)?.unwrap_or(2.0)!=2.0||single(&top,0x0c05)?.unwrap_or(0.0)!=0.0||
            top.contains_key(&0x0c14){
            return Err(FontError::Unsupported("non-Type2/stroked/synthetic CFF"));
        }
        let mut matrix=[0.001,0.0,0.0,0.001,0.0,0.0];
        if let Some(m)=top.get(&0x0c07){matrix=m.as_slice().try_into().map_err(|_|BAD)?;}
        if matrix.iter().any(|v|!v.is_finite()){return Err(BAD);}
        for x in &mut matrix{*x *= f64::from(units);}
        let determinant=matrix[0]*matrix[3]-matrix[1]*matrix[2];
        if !determinant.is_finite()||determinant==0.0{return Err(BAD);}
        let mut at=required(&top,17)?;
        let chars=index(bytes,&mut at)?;
        if chars.len()!=num{return Err(BAD);}
        let (local,selectors)=if top.contains_key(&0x0c1e){
            let mut at=required(&top,0x0c24)?;
            let fds=index(bytes,&mut at)?;
            if fds.is_empty()||fds.len()>256{return Err(BAD);}
            let mut local=Vec::with_capacity(fds.len());
            let mut total=global.len();
            for fd in fds{
                let d=dict(fd)?;
                // Per-FD custom matrices have distinct composition semantics;
                // admit only the common absent/identity variant here.
                if d.get(&0x0c07).is_some_and(|m|m.as_slice()!=[1.0,0.0,0.0,1.0,0.0,0.0]){
                    return Err(FontError::Unsupported("CFF1 per-FD font matrix"));
                }
                let subrs=private_subrs(bytes,&d,true)?;
                total=total.checked_add(subrs.len()).filter(|&n|n<=1_000_000).ok_or(FontError::TooLarge)?;
                local.push(subrs);
            }
            let selectors=fd_selection(bytes,required(&top,0x0c25)?,num,local.len())?;
            (local,selectors)
        }else{
            (vec![private_subrs(bytes,&top,false)?],vec![0;num])
        };
        Ok(Self{chars,global,local,selectors,matrix})
    }
    fn glyph(&self,id:usize,advance:f64,reversed:bool,budget:&mut usize)->R<TypefaceGlyph>{
        let b=*self.chars.get(id).ok_or(BAD)?;
        let local=&self.local[*self.selectors.get(id).ok_or(BAD)?];
        let mut state=State::default();
        if state.read(b,local,&self.global,&mut Vec::new(),budget)?!=Flow::End{return Err(BAD);}
        let m=self.matrix;
        let transform=|p:[f64;2]|{
            let q=[m[0]*p[0]+m[2]*p[1]+m[4],m[1]*p[0]+m[3]*p[1]+m[5]];
            if q.iter().any(|v|!v.is_finite()||v.abs()>1e12){Err(BAD)}else{Ok(q)}
        };
        let mut outline=Vec::with_capacity(state.outline.len());
        for command in state.outline{
            outline.push(match command{
                Outline::Move(p)=>Outline::Move(transform(p)?),
                Outline::Line(p)=>Outline::Line(transform(p)?),
                Outline::Cubic{end,first,second}=>Outline::Cubic{end:transform(end)?,first:transform(first)?,second:transform(second)?},
                Outline::Close=>Outline::Close,
                _=>return Err(BAD),
            });
        }
        if reversed{outline=reverse(&outline)?;}
        Ok(TypefaceGlyph{advance,outline})
    }
}
fn reverse(outline:&[Outline])->R<Vec<Outline>>{
    let mut out=Vec::with_capacity(outline.len());let mut run=Vec::new();let mut pos=None;
    for &command in outline{
        match command{
            Outline::Move(p)=>{if pos.is_some(){return Err(BAD);}pos=Some(p);}
            Outline::Line(end)=>{let orig=pos.ok_or(BAD)?;run.push(Outline::Line(orig));pos=Some(end);}
            Outline::Cubic{end,first,second}=>{
                let orig=pos.ok_or(BAD)?;run.push(Outline::Cubic{end:orig,first:second,second:first});pos=Some(end);
            }
            Outline::Close=>{out.push(Outline::Move(pos.take().ok_or(BAD)?));out.extend(run.drain(..).rev());out.push(Outline::Close);}
            _=>return Err(BAD),
        }
    }
    if pos.is_some(){return Err(BAD);}
    Ok(out)
}
#[derive(Clone,Copy,PartialEq,Eq)]
enum Flow{End,Return}
#[derive(Default)]
struct State{
    stack:Vec<f64>,point:[f64;2],outline:Vec<Outline>,open:bool,
    width_seen:bool,hints:usize,work:usize,transient:[Option<f64>;32],
}
impl State{
    fn push(&mut self,v:f64)->R<()>{
        if self.stack.len()>=STACK||!v.is_finite()||v.abs()>1e12{return Err(BAD);}
        self.stack.push(v);Ok(())
    }
    fn pop(&mut self)->R<f64>{self.stack.pop().ok_or(BAD)}
    fn emit(&mut self,o:Outline)->R<()>{
        if self.outline.len()>=4096{return Err(FontError::TooLarge);}
        self.outline.push(o);Ok(())
    }
    fn relative(&mut self,dx:f64,dy:f64)->R<[f64;2]>{
        let p=[self.point[0]+dx,self.point[1]+dy];
        if p.iter().any(|v|!v.is_finite()||v.abs()>1e12){return Err(BAD);}
        self.point=p;Ok(p)
    }
    fn close(&mut self)->R<()>{
        if self.open{self.emit(Outline::Close)?;self.open=false;}
        Ok(())
    }
    fn mov(&mut self,dx:f64,dy:f64)->R<()>{
        self.close()?;let p=self.relative(dx,dy)?;self.open=true;self.emit(Outline::Move(p))
    }
    fn line(&mut self,dx:f64,dy:f64)->R<()>{
        if !self.open{return Err(BAD);}
        let end=self.relative(dx,dy)?;self.emit(Outline::Line(end))
    }
    fn curve(&mut self,v:[f64;6])->R<()>{
        if !self.open{return Err(BAD);}
        let first=self.relative(v[0],v[1])?;
        let second=self.relative(v[2],v[3])?;
        let end=self.relative(v[4],v[5])?;
        self.emit(Outline::Cubic{end,first,second})
    }
    fn width(&mut self,expected:usize)->R<()>{
        if !self.width_seen {
            if self.stack.len()==expected+1{self.stack.remove(0);}
            self.width_seen=true;
        }
        if self.stack.len()!=expected{return Err(BAD);}
        Ok(())
    }
    fn stems(&mut self)->R<()>{
        if !self.width_seen{
            if self.stack.len()%2!=0{self.stack.remove(0);}
            self.width_seen=true;
        }
        if self.stack.len()%2!=0{return Err(BAD);}
        self.hints=self.hints.checked_add(self.stack.len()/2).filter(|&n|n<=96).ok_or(BAD)?;
        self.stack.clear();Ok(())
    }
    fn escaped(&mut self,op:u8)->R<()>{
        // Standard scalar stack operators only; no general-purpose VM.
        match op{
            0=>{if !self.stack.is_empty(){return Err(BAD);}} // historical dotsection
            3|4|10|11|12|15|24=>{
                let b=self.pop()?;let a=self.pop()?;
                let v=match op{
                    3=>f64::from(u8::from(a!=0.0&&b!=0.0)),
                    4=>f64::from(u8::from(a!=0.0||b!=0.0)),
                    10=>a+b,11=>a-b,12=>a/b,
                    15=>f64::from(u8::from(a==b)),24=>a*b,_=>return Err(BAD),
                };self.push(v)?;
            }
            5|9|14|26=>{let a=self.pop()?;self.push(match op{5=>f64::from(u8::from(a==0.0)),9=>a.abs(),14=>-a,26=>a.sqrt(),_=>return Err(BAD)})?;}
            18=>{self.pop()?;}
            20=>{let i=offset(self.pop()?)?;let v=self.pop()?;*self.transient.get_mut(i).ok_or(BAD)?=Some(v);}
            21=>{let i=offset(self.pop()?)?;let v=self.transient.get(i).copied().flatten().ok_or(BAD)?;self.push(v)?;}
            22=>{let v2=self.pop()?;let v1=self.pop()?;let s2=self.pop()?;let s1=self.pop()?;self.push(if v1<=v2{s1}else{s2})?;}
            23=>return Err(FontError::Unsupported("CFF1 random operator")),
            27=>{let a=*self.stack.last().ok_or(BAD)?;self.push(a)?;}
            28=>{let n=self.stack.len();if n<2{return Err(BAD);}self.stack.swap(n-2,n-1);}
            29=>{let i=integer(self.pop()?)?.max(0)as usize;let at=self.stack.len().checked_sub(i+1).ok_or(BAD)?;self.push(self.stack[at])?;}
            30=>{
                let j=integer(self.pop()?)?;let n=offset(self.pop()?)?;
                if n==0||n>self.stack.len(){return Err(BAD);}
                let at=self.stack.len()-n;self.stack[at..].rotate_right(j.rem_euclid(n as i32)as usize);
            }
            34..=37=>{
                let a=std::mem::take(&mut self.stack);
                match(op,a.as_slice()){
                    (34,&[a,b,c,d,e,f,g])=>{self.curve([a,0.0,b,c,d,0.0])?;self.curve([e,0.0,f,-c,g,0.0])?;}
                    (35,a) if a.len()==13=>{self.curve(a[..6].try_into().map_err(|_|BAD)?)?;self.curve(a[6..12].try_into().map_err(|_|BAD)?)?;}
                    (36,&[a,b,c,d,e,f,g,h,i])=>{self.curve([a,b,c,d,e,0.0])?;self.curve([f,0.0,g,h,i,-b-d-h])?;}
                    (37,a) if a.len()==11=>{
                        let x=a[..10].iter().step_by(2).sum::<f64>();let y=a[1..10].iter().step_by(2).sum::<f64>();
                        let (dx,dy)=if x.abs()>y.abs(){(a[10],-y)}else{(-x,a[10])};
                        self.curve(a[..6].try_into().map_err(|_|BAD)?)?;self.curve([a[6],a[7],a[8],a[9],dx,dy])?;
                    }
                    _=>return Err(BAD),
                }
            }
            _=>return Err(FontError::Unsupported("CFF1 escaped outline operator")),
        }
        Ok(())
    }
    fn path(&mut self,op:u8)->R<()>{
        if matches!(op,4|21|22){
            self.width(if op==21{2}else{1})?;
            let a=std::mem::take(&mut self.stack);
            return match op{4=>self.mov(0.0,a[0]),21=>self.mov(a[0],a[1]),22=>self.mov(a[0],0.0),_=>Err(BAD)};
        }
        if !self.width_seen{return Err(BAD);}
        let a=std::mem::take(&mut self.stack);let n=a.len();
        match op{
            5 if n>=2&&n%2==0=>for p in a.chunks_exact(2){self.line(p[0],p[1])?;},
            6|7 if n>0=>{
                let mut horizontal=op==6;
                for v in a{if horizontal{self.line(v,0.0)?;}else{self.line(0.0,v)?;}horizontal=!horizontal;}
            }
            8 if n>=6&&n%6==0=>for p in a.chunks_exact(6){self.curve(p.try_into().map_err(|_|BAD)?)?;},
            24 if n>=8&&(n-2)%6==0=>{
                for p in a[..n-2].chunks_exact(6){self.curve(p.try_into().map_err(|_|BAD)?)?;}
                self.line(a[n-2],a[n-1])?;
            }
            25 if n>=8&&(n-6)%2==0=>{
                for p in a[..n-6].chunks_exact(2){self.line(p[0],p[1])?;}
                self.curve(a[n-6..].try_into().map_err(|_|BAD)?)?;
            }
            26|27 if n>=4&&matches!(n%4,0|1)=>{
                let odd=n%4;
                for(i,p) in a[odd..].chunks_exact(4).enumerate(){
                    let extra=if i==0&&odd!=0{a[0]}else{0.0};
                    if op==26{self.curve([extra,p[0],p[1],p[2],0.0,p[3]])?;}
                    else{self.curve([p[0],extra,p[1],p[2],p[3],0.0])?;}
                }
            }
            30|31 if n>=4&&matches!(n%4,0|1)=>{
                let count=n/4;let mut horizontal=op==31;
                for(i,p) in a[..count*4].chunks_exact(4).enumerate(){
                    let extra=if i+1==count&&n%4!=0{a[n-1]}else{0.0};
                    if horizontal{self.curve([p[0],0.0,p[1],p[2],extra,p[3]])?;}
                    else{self.curve([0.0,p[0],p[1],p[2],p[3],extra])?;}
                    horizontal=!horizontal;
                }
            }
            _=>return Err(FontError::Unsupported("invalid/unsupported CFF1 path arguments")),
        }
        Ok(())
    }
    fn read(
        &mut self,b:&[u8],local:&[&[u8]],global:&[&[u8]],
        active:&mut Vec<(bool,usize)>,budget:&mut usize,
    )->R<Flow>{
        let mut r=Reader{bytes:b,pos:0};
        while r.pos<b.len(){
            self.work+=1;*budget+=1;
            if self.work>GLYPH_WORK||*budget>FONT_WORK{return Err(FontError::TooLarge);}
            let first=r.u8()?;
            if let Some(v)=operand(first,&mut r,false)?{self.push(v)?;continue;}
            match first{
                1|3|18|23=>self.stems()?,
                19|20=>{self.stems()?;r.take(self.hints.div_ceil(8))?;}
                4..=8|21|22|24..=27|30|31=>self.path(first)?,
                10|29=>{
                    let is_global=first==29;let list=if is_global{global}else{local};
                    let bias=if list.len()<1240{107}else if list.len()<33900{1131}else{32768};
                    let id=integer(self.pop()?)?.checked_add(bias).and_then(|v|usize::try_from(v).ok()).ok_or(BAD)?;
                    let sub=*list.get(id).ok_or(BAD)?;let key=(is_global,id);
                    if active.len()>=10||active.contains(&key){return Err(FontError::TooLarge);}
                    active.push(key);
                    let flow=self.read(sub,local,global,active,budget)?;
                    active.pop();
                    if flow==Flow::End{return Ok(Flow::End);}
                }
                11=>{if active.is_empty(){return Err(BAD);}return Ok(Flow::Return);}
                12=>{let op=r.u8()?;self.escaped(op)?;}
                14=>{
                    if !self.width_seen{
                        if self.stack.len()==1||self.stack.len()==5{self.stack.remove(0);}
                        self.width_seen=true;
                    }
                    if self.stack.len()==4{return Err(FontError::Unsupported("CFF1 deprecated seac composition"));}
                    if !self.stack.is_empty(){return Err(BAD);}
                    self.close()?;return Ok(Flow::End);
                }
                _=>return Err(FontError::Unsupported("CFF1 outline operator")),
            }
        }
        Err(BAD)
    }
}
pub(super) fn parse_cff(
    t:&BTreeMap<[u8;4],&[u8]>,selected:Option<&BTreeSet<char>>,reversed:bool,
)->R<Font>{
    if t.contains_key(b"CFF2")||t.contains_key(b"fvar"){return Err(FontError::Unsupported("CFF2/variable font"));}
    let head=table(t,b"head")?;let maxp=table(t,b"maxp")?;let hhea=table(t,b"hhea")?;let hmtx=table(t,b"hmtx")?;
    if u32at(head,12)?!=0x5f0f3cf5||u32at(maxp,0)?!=0x00005000{return Err(BAD);}
    let units=u16at(head,18)?;let num=usize::from(u16at(maxp,4)?);let metrics=usize::from(u16at(hhea,34)?);
    if !(16..=16384).contains(&units)||num==0||!(1..=num).contains(&metrics){return Err(BAD);}
    slice(hmtx,0,metrics*4+(num-metrics)*2)?;
    let cff=Cff::parse(table(t,b"CFF ")?,num,units)?;
    let map=cmap(table(t,b"cmap")?,num,selected)?;
    let mut cache=BTreeMap::<usize,TypefaceGlyph>::new();
    let mut glyphs=BTreeMap::new();let mut budget=0usize;let mut commands=0usize;
    for(c,id) in map{
        if !cache.contains_key(&id){
            let advance=f64::from(u16at(hmtx,id.min(metrics-1)*4)?);
            cache.insert(id,cff.glyph(id,advance,reversed,&mut budget)?);
        }
        let g=cache.get(&id).ok_or(BAD)?;
        commands=commands.checked_add(g.outline.len()).filter(|&n|n<=1_000_000).ok_or(FontError::TooLarge)?;
        glyphs.insert(c,g.clone());
    }
    let family_name=if let Some(n)=t.get(b"name"){family_name(n)?.unwrap_or_else(||"OpenType CFF".into())}else{"OpenType CFF".into()};
    let underline_thickness=if let Some(post)=t.get(b"post"){f64::from(i16at(post,10)?).max(0.0)}else{0.0};
    let y_min=f64::from(i16at(head,38)?);let y_max=f64::from(i16at(head,42)?);
    if y_min>y_max{return Err(BAD);}
    Ok(Font{family_name,resolution:f64::from(units),ascender:Some(f64::from(i16at(hhea,4)?)),y_min,y_max,underline_thickness,glyphs})
}
