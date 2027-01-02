//! Static, unhinted OpenType design-outline reader. Reference OpenType 1.9.1
//! glyf/loca/cmap/head/hhea/hmtx/maxp and r188 TTFLoader interface. Unlike the
//! JS converter, native Font retains one common original design-unit scale.
use super::{Font,FontError,Outline,TypefaceGlyph};
use std::collections::{BTreeMap,BTreeSet};

type R<T>=Result<T,FontError>;
const BAD:FontError=FontError::InvalidOutline;
fn slice(b:&[u8],p:usize,n:usize)->R<&[u8]> {
    b.get(p..p.checked_add(n).ok_or(FontError::TooLarge)?).ok_or(BAD)
}
fn u16at(b:&[u8],p:usize)->R<u16>{Ok(u16::from_be_bytes(slice(b,p,2)?.try_into().map_err(|_|BAD)?))}
fn i16at(b:&[u8],p:usize)->R<i16>{Ok(u16at(b,p)? as i16)}
fn u32at(b:&[u8],p:usize)->R<u32>{Ok(u32::from_be_bytes(slice(b,p,4)?.try_into().map_err(|_|BAD)?))}
struct Reader<'a>{bytes:&'a[u8],pos:usize}
impl<'a> Reader<'a>{
    fn take(&mut self,n:usize)->R<&'a[u8]>{let v=slice(self.bytes,self.pos,n)?;self.pos+=n;Ok(v)}
    fn u8(&mut self)->R<u8>{Ok(self.take(1)?[0])}
    fn u16(&mut self)->R<u16>{Ok(u16::from_be_bytes(self.take(2)?.try_into().map_err(|_|BAD)?))}
    fn i16(&mut self)->R<i16>{Ok(self.u16()? as i16)}
    fn f2dot14(&mut self)->R<f64>{Ok(f64::from(self.i16()?)/16384.0)}
}
// W3C WOFF 1.0 packages each table separately using zlib or original bytes.
// Reconstruct bounded sfnt storage, never read or decompress private/XML metadata.
fn woff1(bytes:&[u8])->R<Vec<u8>>{
    if bytes.len()>128*1024*1024{return Err(FontError::TooLarge);}
    if bytes.len()<44{return Err(BAD);}
    if u32at(bytes,0)?!=0x774f4646{return Err(BAD);}
    let flavor=u32at(bytes,4)?;
    if !matches!(flavor,0x00010000|0x74727565|0x4f54544f){
        return Err(FontError::Unsupported("WOFF container does not contain supported OpenType outlines"));
    }
    if u32at(bytes,8)? as usize!=bytes.len()||u16at(bytes,14)?!=0{return Err(BAD);}
    let n=usize::from(u16at(bytes,12)?);
    let total=u32at(bytes,16)? as usize;
    if n==0||n>128||total>128*1024*1024||total%4!=0{return Err(FontError::TooLarge);}
    let data_start=44+n*20;
    let sfnt_start=12+n*16;
    let records=slice(bytes,44,n*20)?;
    let align=|v:usize|v.checked_add(3).map(|v|v&!3).ok_or(FontError::TooLarge);
    let mut size=sfnt_start;
    let mut intervals=Vec::new();
    let mut last_tag:Option<[u8;4]>=None;
    for r in records.chunks_exact(20){
        let tag:[u8;4]=r[..4].try_into().map_err(|_|BAD)?;
        if last_tag.is_some_and(|t|t>=tag){return Err(BAD);}
        last_tag=Some(tag);
        let (offset,compressed,original)=(u32at(r,4)? as usize,u32at(r,8)? as usize,u32at(r,12)? as usize);
        if offset<data_start||offset%4!=0||compressed>original{return Err(BAD);}
        let padded=align(compressed)?;
        let data=slice(bytes,offset,padded)?;
        if data[compressed..].iter().any(|&x|x!=0){return Err(BAD);}
        intervals.push((offset,offset+padded));
        size=size.checked_add(align(original)?).filter(|&n|n<=total).ok_or(BAD)?;
    }
    if size!=total{return Err(BAD);}
    let meta_offset=u32at(bytes,24)? as usize;let meta_len=u32at(bytes,28)? as usize;
    let meta_original=u32at(bytes,32)? as usize;
    let private_offset=u32at(bytes,36)? as usize;let private_len=u32at(bytes,40)? as usize;
    if (meta_offset==0)!=(meta_len==0)||(meta_offset==0)!=(meta_original==0)||
        (private_offset==0)!=(private_len==0){return Err(BAD);}
    for (offset,len) in [(meta_offset,meta_len),(private_offset,private_len)]{
        if len!=0{
            if offset<data_start||offset%4!=0{return Err(BAD);}
            slice(bytes,offset,len)?;intervals.push((offset,offset+len));
        }
    }
    intervals.sort_unstable();
    if intervals.windows(2).any(|w|w[0].1>w[1].0){return Err(BAD);}
    let mut sfnt=vec![0u8;total];
    sfnt[0..4].copy_from_slice(&flavor.to_be_bytes());sfnt[4..6].copy_from_slice(&(n as u16).to_be_bytes());
    let selector=n.ilog2() as u16;let range=16u16<<selector;
    sfnt[6..8].copy_from_slice(&range.to_be_bytes());
    sfnt[8..10].copy_from_slice(&selector.to_be_bytes());
    sfnt[10..12].copy_from_slice(&((n as u16)*16-range).to_be_bytes());
    let checksum=|bytes:&[u8]|bytes.chunks_exact(4).fold(0u32,|sum,c|
        sum.wrapping_add(u32::from_be_bytes([c[0],c[1],c[2],c[3]])));
    let mut write_at=sfnt_start;let mut head=None;
    for (i,r) in records.chunks_exact(20).enumerate(){
        let (offset,compressed,original)=(u32at(r,4)? as usize,u32at(r,8)? as usize,u32at(r,12)? as usize);
        let raw=slice(bytes,offset,compressed)?;
        if compressed==original{sfnt[write_at..write_at+original].copy_from_slice(raw);}
        else{
            let decoded=crate::png_decode::inflate(raw,original).map_err(|_|BAD)?;
            if decoded.len()!=original{return Err(BAD);}
            sfnt[write_at..write_at+original].copy_from_slice(&decoded);
        }
        if &r[..4]==b"head"{
            if original<12{return Err(BAD);}
            head=Some(write_at+8);sfnt[write_at+8..write_at+12].fill(0);
        }
        let end=write_at+align(original)?;
        if checksum(&sfnt[write_at..end])!=u32at(r,16)?{return Err(BAD);}
        let d=12+16*i;
        sfnt[d..d+4].copy_from_slice(&r[..4]);sfnt[d+4..d+8].copy_from_slice(&r[16..20]);
        sfnt[d+8..d+12].copy_from_slice(&(write_at as u32).to_be_bytes());
        sfnt[d+12..d+16].copy_from_slice(&(original as u32).to_be_bytes());
        write_at=end;
    }
    let p=head.ok_or(BAD)?;let adjusted=0xb1b0afbAu32.wrapping_sub(checksum(&sfnt));
    sfnt[p..p+4].copy_from_slice(&adjusted.to_be_bytes());
    Ok(sfnt)
}

// TTC directory offsets AND table offsets are relative to the complete
// collection, even when a table is shared by several selected faces.
fn collection_offsets(bytes:&[u8])->R<Vec<usize>>{
    if bytes.len()>128*1024*1024{return Err(FontError::TooLarge);}
    if !bytes.starts_with(b"ttcf"){return Err(BAD);}
    let version=u32at(bytes,4)?;
    if !matches!(version,0x00010000|0x00020000){return Err(FontError::Unsupported("TTC version"));}
    let count=u32at(bytes,8)? as usize;
    if count==0||count>256{return Err(FontError::TooLarge);}
    let offset_end=12+count*4;
    let header_end=offset_end+if version==0x00020000{12}else{0};
    slice(bytes,0,header_end)?;
    if version==0x00020000{
        let tag=u32at(bytes,offset_end)?;let len=u32at(bytes,offset_end+4)? as usize;let off=u32at(bytes,offset_end+8)? as usize;
        if tag!=0||len!=0||off!=0{
            if tag!=0x44534947||len==0||off<header_end||off%4!=0{return Err(BAD);}
            // Signature presence only; not cryptographically verified.
            slice(bytes,off,len)?;
        }
    }
    let mut offsets=Vec::with_capacity(count);
    let mut ranges=Vec::with_capacity(count);
    for i in 0..count{
        let off=u32at(bytes,12+i*4)? as usize;
        if off<header_end||off%4!=0{return Err(BAD);}
        let dir=slice(bytes,off,12)?;
        let n=usize::from(u16at(dir,4)?);
        if n==0||n>128{return Err(BAD);}
        let len=12+n*16;
        slice(bytes,off,len)?;
        offsets.push(off);ranges.push((off,off+len));
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|w|w[0].1>w[1].0){return Err(BAD);}
    Ok(offsets)
}
fn tables_at(bytes:&[u8],offset:usize)->R<BTreeMap<[u8;4],&[u8]>>{
    if bytes.len()>128*1024*1024{return Err(FontError::TooLarge);}
    let header=slice(bytes,offset,12)?;
    let magic=u32at(header,0)?;
    if !matches!(magic,0x00010000|0x74727565|0x4f54544f){return Err(FontError::Unsupported("not an OpenType sfnt"));}
    let n=usize::from(u16at(header,4)?);
    if n==0||n>128{return Err(BAD);}
    let dir=slice(bytes,offset+12,n*16)?;
    let mut out=BTreeMap::new();
    for entry in dir.chunks_exact(16){
        let tag:[u8;4]=entry[0..4].try_into().map_err(|_|BAD)?;
        let (p,n)=(u32at(entry,8)? as usize,u32at(entry,12)? as usize);
        if out.insert(tag,slice(bytes,p,n)?).is_some(){return Err(BAD);}
    }
    Ok(out)
}
fn face_offset(bytes:&[u8],face:Option<usize>)->R<usize>{
    if bytes.starts_with(b"ttcf"){
        let index=face.ok_or(FontError::Unsupported("select TTC face explicitly"))?;
        collection_offsets(bytes)?.get(index).copied().ok_or(FontError::InvalidParameter)
    }else if face.unwrap_or(0)==0{Ok(0)}else{Err(FontError::InvalidParameter)}
}
fn table<'a>(t:&BTreeMap<[u8;4],&'a[u8]>,name:&[u8;4])->R<&'a[u8]>{
    t.get(name).copied().ok_or(FontError::Unsupported("missing requisite TrueType table"))
}
fn cmap(b:&[u8],num:usize,selected:Option<&BTreeSet<char>>)->R<BTreeMap<char,usize>>{
    if u16at(b,0)?!=0{return Err(BAD);}
    let records=usize::from(u16at(b,2)?);
    if records==0||records>128{return Err(BAD);}
    let mut best=None;
    for record in slice(b,4,records*8)?.chunks_exact(8){
        let platform=u16at(record,0)?;let encoding=u16at(record,2)?;
        if platform!=0&&!(platform==3&&matches!(encoding,1|10)){continue;}
        let start=u32at(record,4)? as usize;
        let format=u16at(b,start)?;
        let priority=match format{12=>2,4=>1,_=>continue};
        let length=if format==12{u32at(b,start.checked_add(4).ok_or(FontError::TooLarge)?)? as usize}
            else{usize::from(u16at(b,start.checked_add(2).ok_or(FontError::TooLarge)?)?)};
        let sub=slice(b,start,length)?;
        if best.is_none_or(|(p,_,_)|priority>p){best=Some((priority,format,sub));}
    }
    let (_,format,sub)=best.ok_or(FontError::Unsupported("Unicode cmap format 4 or 12 required"))?;
    let mut map=BTreeMap::new();
    let mut add=|code:u32,id:usize|->R<()>{
        if id>=num{return Err(BAD);}
        if id==0{return Ok(());}
        if let Some(c)=char::from_u32(code){
            if selected.is_none_or(|s|s.contains(&c)){
                if map.len()>=100_000{return Err(FontError::TooLarge);}
                map.insert(c,id);
            }
        }
        Ok(())
    };
    if format==12{
        if u16at(sub,2)?!=0{return Err(BAD);}
        let groups=u32at(sub,12)? as usize;
        if groups>200_000{return Err(FontError::TooLarge);}
        let mut last=None;
        for g in slice(sub,16,groups*12)?.chunks_exact(12){
            let start=u32at(g,0)?;let end=u32at(g,4)?;let id=u32at(g,8)?;
            if start>end||end>0x10ffff||last.is_some_and(|v|start<=v)||
                id.checked_add(end-start).is_none_or(|n|n>=num as u32){return Err(BAD);}
            for c in start..=end{add(c,(id+c-start)as usize)?;}
            last=Some(end);
        }
    }else{
        let segx2=usize::from(u16at(sub,6)?);
        if segx2==0||segx2%2!=0{return Err(BAD);}
        let n=segx2/2;
        let end_at=14;let start_at=16+segx2;let delta_at=start_at+segx2;
        let range_at=delta_at+segx2;let glyph_at=range_at+segx2;
        slice(sub,0,glyph_at)?;
        let mut last=None;
        for i in 0..n{
            let end=u16at(sub,end_at+2*i)?;let start=u16at(sub,start_at+2*i)?;
            let delta=u16at(sub,delta_at+2*i)?;
            let offset=u16at(sub,range_at+2*i)? as usize;
            if start>end||last.is_some_and(|v|start<=v)||offset%2!=0{return Err(BAD);}
            for c in u32::from(start)..=u32::from(end){
                let id=if offset==0{(c as u16).wrapping_add(delta)}else{
                    let pos=range_at+2*i+offset+(c-u32::from(start))as usize*2;
                    if pos<glyph_at{return Err(BAD);}
                    let raw=u16at(sub,pos)?;if raw==0{0}else{raw.wrapping_add(delta)}
                };
                add(c,usize::from(id))?;
            }
            last=Some(end);
        }
        if last!=Some(u16::MAX){return Err(BAD);}
    }
    Ok(map)
}

#[derive(Clone,Copy)]
struct Point { p:[f64;2], on:bool }
#[derive(Default)]
struct Glyph { contours:Vec<Vec<Point>>, count:usize, advance:f64 }
struct Face<'a> {
    glyf:&'a[u8], offsets:Vec<usize>, advances:Vec<f64>, work:usize, calls:usize,
}
impl Face<'_>{
    fn glyph(&mut self,id:usize,active:&mut Vec<usize>)->R<Glyph>{
        if active.len()>=16||active.contains(&id)||id>=self.advances.len(){return Err(BAD);}
        self.calls+=1;if self.calls>200_000{return Err(FontError::TooLarge);}
        let b=slice(self.glyf,self.offsets[id],self.offsets[id+1]-self.offsets[id])?;
        let advance=self.advances[id];
        if b.is_empty(){return Ok(Glyph{advance,..Default::default()});}
        let contours=i16at(b,0)?;
        let mut reader=Reader{bytes:b,pos:10};
        if contours>=0{
            let n=contours as usize;
            if n>256{return Err(FontError::TooLarge);}
            if n==0{return Ok(Glyph{advance,..Default::default()});}
            let mut ends=Vec::with_capacity(n);
            for _ in 0..n{
                let end=usize::from(reader.u16()?);
                if ends.last().is_some_and(|&v|end<=v){return Err(BAD);}
                ends.push(end);
            }
            let count=ends[n-1]+1;
            if count>4096{return Err(FontError::TooLarge);}
            self.work=self.work.checked_add(count).filter(|&n|n<=2_000_000).ok_or(FontError::TooLarge)?;
            let instructions=usize::from(reader.u16()?);reader.take(instructions)?;
            let mut flags=Vec::with_capacity(count);
            while flags.len()<count{
                let x=reader.u8()?;
                if x&0x80!=0{return Err(BAD);}
                let copies=if x&8!=0{usize::from(reader.u8()?)+1}else{1};
                if flags.len()+copies>count{return Err(BAD);}
                flags.extend(std::iter::repeat_n(x,copies));
            }
            let mut points=vec![Point{p:[0.0;2],on:false};count];
            for (axis,(short,same)) in [(2,16),(4,32)].into_iter().enumerate(){
                let mut value=0i32;
                for (p,&flag) in points.iter_mut().zip(&flags){
                    let delta=if flag&short!=0{let v=i32::from(reader.u8()?);if flag&same!=0{v}else{-v}}
                        else if flag&same!=0{0}else{i32::from(reader.i16()?)};
                    value=value.checked_add(delta).ok_or(BAD)?;
                    p.p[axis]=f64::from(value);p.on=flag&1!=0;
                }
            }
            let mut result=Glyph{advance,count,contours:Vec::with_capacity(n)};
            let mut start=0;
            for end in ends{result.contours.push(points[start..=end].to_vec());start=end+1;}
            return Ok(result);
        }
        if contours!=-1{return Err(BAD);}
        active.push(id);
        let mut result=Glyph{advance,..Default::default()};
        let mut instructions=false;
        let mut used_metrics=false;
        let mut components=0;
        loop{
            components+=1;if components>256{return Err(FontError::TooLarge);}
            let flag=reader.u16()?;let child_id=usize::from(reader.u16()?);
            if flag&0xe010!=0||(flag&0x1800)==0x1800||((flag&0xc8).count_ones()>1){return Err(BAD);}
            let xy=flag&2!=0;
            let args=if flag&1!=0{[reader.u16()?,reader.u16()?]}else{[u16::from(reader.u8()?),u16::from(reader.u8()?)]};
            let m=if flag&8!=0{let k=reader.f2dot14()?;[k,0.0,0.0,k]}
                else if flag&0x40!=0{[reader.f2dot14()?,0.0,0.0,reader.f2dot14()?]}
                else if flag&0x80!=0{[reader.f2dot14()?,reader.f2dot14()?,reader.f2dot14()?,reader.f2dot14()?]}
                else{[1.0,0.0,0.0,1.0]};
            let transform=|p:[f64;2]|[p[0]*m[0]+p[1]*m[2],p[0]*m[1]+p[1]*m[3]];
            let mut child=self.glyph(child_id,active)?;
            if result.count+child.count>4096||result.contours.len()+child.contours.len()>256{return Err(FontError::TooLarge);}
            self.work=self.work.checked_add(child.count).filter(|&n|n<=2_000_000).ok_or(FontError::TooLarge)?;
            for p in child.contours.iter_mut().flatten(){p.p=transform(p.p);}
            let offset=if xy{
                let signed=|v:u16|if flag&1!=0{f64::from(v as i16)}else{f64::from(v as u8 as i8)};
                let v=[signed(args[0]),signed(args[1])];
                // Unhinted design units: no pixel-grid rounding. When neither
                // offset convention is set use unscaled offsets (modern default).
                if flag&0x0800!=0{transform(v)}else{v}
            }else{
                let a=result.contours.iter().flatten().nth(usize::from(args[0])).ok_or(FontError::Unsupported("phantom or absent parent attachment point"))?.p;
                let b=child.contours.iter().flatten().nth(usize::from(args[1])).ok_or(FontError::Unsupported("phantom or absent component attachment point"))?.p;
                [a[0]-b[0],a[1]-b[1]]
            };
            for p in child.contours.iter_mut().flatten(){
                p.p=[p.p[0]+offset[0],p.p[1]+offset[1]];
                if p.p.iter().any(|v|!v.is_finite()||v.abs()>1e12){return Err(BAD);}
            }
            if flag&0x0200!=0{
                if used_metrics{return Err(BAD);}
                result.advance=child.advance;used_metrics=true;
            }
            result.count+=child.count;result.contours.extend(child.contours);
            instructions|=flag&0x0100!=0;
            if flag&0x0020==0{break;}
        }
        if instructions{let n=usize::from(reader.u16()?);reader.take(n)?;}
        active.pop();
        Ok(result)
    }
}

fn to_outline(g:Glyph,reversed:bool)->R<TypefaceGlyph>{
    let mut outline=Vec::new();
    let mid=|a:[f64;2],b:[f64;2]|[(a[0]+b[0])*0.5,(a[1]+b[1])*0.5];
    for mut points in g.contours{
        if reversed{points.reverse();}
        let n=points.len();
        if n==0{return Err(BAD);}
        let first=points[0];let last=points[n-1];
        let (start,begin,end)=if first.on{(first.p,1,n)}
            else if last.on{(last.p,0,n-1)}else{(mid(first.p,last.p),0,n)};
        outline.push(Outline::Move(start));
        let mut control=None;
        for p in points[begin..end].iter().copied(){
            if p.on{
                outline.push(if let Some(c)=control.take(){Outline::Quadratic{end:p.p,control:c}}
                    else{Outline::Line(p.p)});
            }else{
                if let Some(c)=control.replace(p.p){outline.push(Outline::Quadratic{end:mid(c,p.p),control:c});}
            }
        }
        if let Some(c)=control{outline.push(Outline::Quadratic{end:start,control:c});}
        outline.push(Outline::Close);
    }
    if outline.len()>4096{return Err(FontError::TooLarge);}
    Ok(TypefaceGlyph{advance:g.advance,outline})
}
fn family_name(bytes:&[u8])->R<Option<String>>{
    let n=usize::from(u16at(bytes,2)?);let storage=usize::from(u16at(bytes,4)?);
    if n>4096{return Err(FontError::TooLarge);}
    let mut best:Option<(u8,String)>=None;
    for r in slice(bytes,6,n*12)?.chunks_exact(12){
        let platform=u16at(r,0)?;let language=u16at(r,4)?;let id=u16at(r,6)?;
        if !matches!(id,1|4)||!matches!(platform,0|3){continue;}
        let n=usize::from(u16at(r,8)?);let off=usize::from(u16at(r,10)?);
        if n%2!=0||n>8192{return Err(BAD);}
        let raw=slice(bytes,storage+off,n)?;
        let value=String::from_utf16(&raw.chunks_exact(2).map(|p|u16::from_be_bytes([p[0],p[1]])).collect::<Vec<_>>()).map_err(|_|BAD)?;
        if value.is_empty(){continue;}
        let rank=(if id==4{2}else{0})+u8::from(language==0x0409);
        if best.as_ref().is_none_or(|(p,_)|rank>*p){best=Some((rank,value));}
    }
    Ok(best.map(|(_,s)|s))
}

/// Static TrueType glyf or CFF1 outlines in standalone sfnt, selected TTC/OTC face or WOFF1. No font assets, hinting, rasterization,
/// shaping, external parser or runtime dependency. Optional reversed winding
/// corresponds to the r188 converter's reversed switch.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct TTFLoader{pub reversed:bool}
impl TTFLoader{
    pub fn parse(&self,bytes:&[u8])->R<Font>{self.parse_impl(bytes,None,None)}
    /// Number of faces advertised by the font container. This is not an
    /// assertion that every face's outline format is implemented.
    pub fn face_count(bytes:&[u8])->R<usize>{
        if bytes.starts_with(b"ttcf"){return Ok(collection_offsets(bytes)?.len());}
        if matches!(u32at(bytes,0)?,0x00010000|0x74727565|0x4f54544f|0x774f4646){Ok(1)}
        else{Err(FontError::Unsupported("font container"))}
    }
    /// Query authored face name without decoding its glyphs. An unsupported
    /// outline format may still have a readable name.
    pub fn face_family_name(bytes:&[u8],face:usize)->R<Option<String>>{
        let unpacked;
        let bytes=if bytes.starts_with(b"wOFF"){unpacked=woff1(bytes)?;unpacked.as_slice()}else{bytes};
        let offset=face_offset(bytes,Some(face))?;
        let t=tables_at(bytes,offset)?;
        if let Some(name)=t.get(b"name"){family_name(name)}else{Ok(None)}
    }
    /// Explicitly select a face in a TTC or index zero of a single font.
    pub fn parse_face(&self,bytes:&[u8],face:usize)->R<Font>{
        self.parse_impl(bytes,Some(face),None)
    }
    pub fn parse_face_chars(&self,bytes:&[u8],face:usize,text:&str)->R<Font>{
        let selected=Self::selection(text)?;
        self.parse_impl(bytes,Some(face),Some(&selected))
    }
    /// Restrict decoding to a caller's Unicode scalar set, plus '?' fallback.
    pub fn parse_chars(&self,bytes:&[u8],text:&str)->R<Font>{
        let selected=Self::selection(text)?;
        self.parse_impl(bytes,None,Some(&selected))
    }
    fn selection(text:&str)->R<BTreeSet<char>>{
        let mut selected=text.chars().filter(|&c|c!='\n').take(100_001).collect::<BTreeSet<_>>();
        if selected.len()>100_000||text.chars().count()>100_000{return Err(FontError::TooLarge);}
        selected.insert('?');Ok(selected)
    }
    fn parse_impl(&self,bytes:&[u8],face:Option<usize>,selected:Option<&BTreeSet<char>>)->R<Font>{
        let unpacked;
        let bytes=if bytes.starts_with(b"wOFF"){
            unpacked=woff1(bytes)?;unpacked.as_slice()
        }else{bytes};
        let offset=face_offset(bytes,face)?;
        let t=tables_at(bytes,offset)?;
        if u32at(bytes,offset)?==0x4f54544f{return cff::parse_cff(&t,selected,self.reversed);}
        if t.contains_key(b"fvar"){return Err(FontError::Unsupported("variable TrueType font"));}
        let head=table(&t,b"head")?;let maxp=table(&t,b"maxp")?;let hhea=table(&t,b"hhea")?;
        let hmtx=table(&t,b"hmtx")?;let loca=table(&t,b"loca")?;let glyf=table(&t,b"glyf")?;
        if u32at(head,12)?!=0x5f0f3cf5||u32at(maxp,0)?!=0x00010000{return Err(BAD);}
        let units=u16at(head,18)?;let num=usize::from(u16at(maxp,4)?);
        let format=i16at(head,50)?;let metrics=usize::from(u16at(hhea,34)?);
        if !(16..=16384).contains(&units)||num==0||!(1..=num).contains(&metrics)||!matches!(format,0|1){return Err(BAD);}
        slice(hmtx,0,metrics*4+(num-metrics)*2)?;
        let mut offsets=Vec::with_capacity(num+1);let mut advances=Vec::with_capacity(num);
        for i in 0..=num{
            let off=if format==0{usize::from(u16at(loca,i*2)?)*2}else{u32at(loca,i*4)? as usize};
            if offsets.last().is_some_and(|&v|off<v)||off>glyf.len(){return Err(BAD);}
            offsets.push(off);
            if i<num{advances.push(f64::from(u16at(hmtx,i.min(metrics-1)*4)?));}
        }
        let map=cmap(table(&t,b"cmap")?,num,selected)?;
        let mut face=Face{glyf,offsets,advances,work:0,calls:0};
        let mut cache=BTreeMap::<usize,TypefaceGlyph>::new();
        let mut glyphs=BTreeMap::new();let mut commands=0usize;
        for (c,id) in map{
            if !cache.contains_key(&id){
                let g=to_outline(face.glyph(id,&mut Vec::new())?,self.reversed)?;
                cache.insert(id,g);
            }
            let g=cache.get(&id).ok_or(BAD)?;
            commands=commands.checked_add(g.outline.len()).filter(|&n|n<=1_000_000).ok_or(FontError::TooLarge)?;
            glyphs.insert(c,g.clone());
        }
        let family_name=if let Some(n)=t.get(b"name"){family_name(n)?.unwrap_or_else(||"TrueType".into())}else{"TrueType".into()};
        let underline_thickness=if let Some(post)=t.get(b"post"){f64::from(i16at(post,10)?).max(0.0)}else{0.0};
        let y_min=f64::from(i16at(head,38)?);let y_max=f64::from(i16at(head,42)?);
        if y_min>y_max{return Err(BAD);}
        Ok(Font{family_name,resolution:f64::from(units),ascender:Some(f64::from(i16at(hhea,4)?)),
            y_min,y_max,underline_thickness,glyphs})
    }
}

mod cff;
