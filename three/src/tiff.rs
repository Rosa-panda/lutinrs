//! Native local TIFF 6.0 strip decoder, compared with r188 TIFFLoader.
//! No external image resolution, metadata execution or runtime codec dependency.
use crate::{ColorSpace,Loader,LoaderError,PixelFormat,Source,SourceData,TexelData,Texture,TextureError,TextureFilter,TextureImage};
use std::collections::{BTreeMap,HashSet};
use std::fmt;
const MAX_INPUT:usize=128*1024*1024;
const MAX_MEMORY:usize=256*1024*1024;
const MAX_PIXELS:usize=16*1024*1024;
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum TiffError{Truncated,Malformed,Limit,Unsupported(&'static str),Texture(TextureError)}
impl fmt::Display for TiffError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"TIFF error: {self:?}")}}
impl std::error::Error for TiffError{}
impl From<TextureError> for TiffError{fn from(e:TextureError)->Self{Self::Texture(e)}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TiffByteOrder{Little,Big}
impl TiffByteOrder{
    fn u16(self,b:&[u8],at:usize)->Result<u16,TiffError>{
        let v:[u8;2]=b.get(at..at.checked_add(2).ok_or(TiffError::Limit)?).ok_or(TiffError::Truncated)?.try_into().map_err(|_|TiffError::Truncated)?;
        Ok(match self{Self::Little=>u16::from_le_bytes(v),Self::Big=>u16::from_be_bytes(v)})
    }
    fn u32(self,b:&[u8],at:usize)->Result<u32,TiffError>{
        let v:[u8;4]=b.get(at..at.checked_add(4).ok_or(TiffError::Limit)?).ok_or(TiffError::Truncated)?.try_into().map_err(|_|TiffError::Truncated)?;
        Ok(match self{Self::Little=>u32::from_le_bytes(v),Self::Big=>u32::from_be_bytes(v)})
    }
    fn u64(self,b:&[u8],at:usize)->Result<u64,TiffError>{
        let v:[u8;8]=b.get(at..at.checked_add(8).ok_or(TiffError::Limit)?).ok_or(TiffError::Truncated)?.try_into().map_err(|_|TiffError::Truncated)?;
        Ok(match self{Self::Little=>u64::from_le_bytes(v),Self::Big=>u64::from_be_bytes(v)})
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TiffContainer{Classic,BigTiff}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TiffCompression{None,PackBits,Lzw,Deflate}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TiffPhotometric{WhiteIsZero,BlackIsZero,Rgb,Palette}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TiffSampleFormat{Unsigned,Float32}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TiffStorage{Strips{rows_per_strip:u32},Tiles{tile_width:u32,tile_height:u32}}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct TiffMetadata{
    pub byte_order:TiffByteOrder,pub container:TiffContainer,pub page:usize,pub stored_width:u32,pub stored_height:u32,
    pub orientation:u16,pub bits_per_sample:u16,pub samples_per_pixel:u16,
    pub planar_separate:bool,pub compression:TiffCompression,pub photometric:TiffPhotometric,pub sample_format:TiffSampleFormat,
    pub predictor:u16,pub storage:TiffStorage,pub next_ifd_offset:Option<u32>,
}
#[derive(Clone,Debug,PartialEq)]
pub struct TiffImage{pub image:TextureImage,pub metadata:TiffMetadata}

#[derive(Clone,Copy)]
struct Entry{kind:u16,count:u64,offset:u64,value_field:usize}
struct Directory{fields:BTreeMap<u16,Entry>,next:u64,container:TiffContainer}
fn directory(b:&[u8],order:TiffByteOrder,container:TiffContainer,offset:u64)->Result<Directory,TiffError>{
    let at=usize::try_from(offset).map_err(|_|TiffError::Limit)?;
    let big=container==TiffContainer::BigTiff;
    if at<(if big{16}else{8})||big&&at%8!=0{return Err(TiffError::Malformed);}
    let count=if big{order.u64(b,at)?}else{u64::from(order.u16(b,at)?)};
    if count>4096{return Err(TiffError::Limit);}let count=count as usize;
    let start=at.checked_add(if big{8}else{2}).ok_or(TiffError::Limit)?;let stride=if big{20}else{12};
    let end=start.checked_add(count*stride).ok_or(TiffError::Limit)?;
    let next=if big{order.u64(b,end)?}else{u64::from(order.u32(b,end)?)};
    let mut fields=BTreeMap::new();
    for i in 0..count{
        let p=start+stride*i;let tag=order.u16(b,p)?;let kind=order.u16(b,p+2)?;
        let count=if big{order.u64(b,p+4)?}else{u64::from(order.u32(b,p+4)?)};
        let value_field=p+(if big{12}else{8});
        let offset=if big{order.u64(b,value_field)?}else{u64::from(order.u32(b,value_field)?)};
        if fields.insert(tag,Entry{kind,count,offset,value_field}).is_some(){return Err(TiffError::Malformed);}
    }Ok(Directory{fields,next,container})
}
impl Directory{
    fn values(&self,b:&[u8],order:TiffByteOrder,tag:u16,max:usize)->Result<Option<Vec<u32>>,TiffError>{
        let Some(e)=self.fields.get(&tag)else{return Ok(None);};
        let big=self.container==TiffContainer::BigTiff;
        let width=match e.kind{1=>1,3=>2,4=>4,16|18 if big=>8,_=>return Err(TiffError::Unsupported("TIFF numeric field type"))};
        if e.count==0||e.count>max as u64{return Err(TiffError::Malformed);}let count=e.count as usize;
        let size=count.checked_mul(width).ok_or(TiffError::Limit)?;
        let offset=if size<=(if big{8}else{4}){e.value_field}else{
            let offset=usize::try_from(e.offset).map_err(|_|TiffError::Limit)?;
            if big&&offset%8!=0{return Err(TiffError::Malformed);}offset
        };
        let data=b.get(offset..offset.checked_add(size).ok_or(TiffError::Limit)?).ok_or(TiffError::Truncated)?;
        let values=(0..count).map(|i|match width{1=>Ok(u32::from(data[i])),2=>Ok(u32::from(order.u16(data,i*2)?)),4=>order.u32(data,i*4),_=>u32::try_from(order.u64(data,i*8)?).map_err(|_|TiffError::Limit)}).collect::<Result<Vec<_>,TiffError>>()?;
        Ok(Some(values))
    }
    fn scalar(&self,b:&[u8],order:TiffByteOrder,tag:u16,default:Option<u32>)->Result<u32,TiffError>{
        self.values(b,order,tag,1)?.map(|v|v[0]).or(default).ok_or(TiffError::Malformed)
    }
}
fn packbits(input:&[u8],expected:usize,row:usize)->Result<Vec<u8>,TiffError>{
    let mut out=Vec::with_capacity(expected);let mut at=0;
    while at<input.len(){
        let n=input[at] as i8;at+=1;
        if n== -128{continue;}
        let count=if n>=0{n as usize+1}else{(1i16-i16::from(n))as usize};
        if count>expected-out.len()||count>row-out.len()%row{return Err(TiffError::Malformed);}
        if n>=0{let end=at.checked_add(count).ok_or(TiffError::Limit)?;out.extend_from_slice(input.get(at..end).ok_or(TiffError::Truncated)?);at=end;}
        else{let v=*input.get(at).ok_or(TiffError::Truncated)?;at+=1;out.resize(out.len()+count,v);}
    }
    if out.len()!=expected{return Err(TiffError::Truncated);}Ok(out)
}
fn lzw(input:&[u8],expected:usize)->Result<Vec<u8>,TiffError>{
    // TIFF6 MSB-first codes, early width change. Dictionary lives in fixed
    // arrays and decoded expansion is limited by the expected strip size.
    let mut prefix=[0u16;4096];let mut suffix=[0u8;4096];let mut stack=[0u8;4096];
    let(mut at,mut reservoir,mut remaining)=(0usize,0u32,0u8);
    let mut next=258usize;let mut width=9u8;let mut previous=None::<usize>;let mut reset=false;
    let mut out=Vec::with_capacity(expected);
    loop{
        while remaining<width{let byte=*input.get(at).ok_or(TiffError::Truncated)?;at+=1;reservoir=(reservoir<<8)|u32::from(byte);remaining+=8;}
        remaining-=width;let code=((reservoir>>remaining)&((1u32<<width)-1))as usize;reservoir&=(1u32<<remaining)-1;
        if code==256{next=258;width=9;previous=None;reset=true;continue;}
        if !reset{return Err(TiffError::Malformed);}
        if code==257{break;}
        let special=code==next&&previous.is_some()&&next<4096;
        if code>=next&&!special||code==256||code==257{return Err(TiffError::Malformed);}
        let mut walk=if special{previous.ok_or(TiffError::Malformed)?}else{code};let mut n=0usize;
        while walk>=258{
            if walk>=next||n>=stack.len()-1{return Err(TiffError::Malformed);}
            stack[n]=suffix[walk];n+=1;walk=usize::from(prefix[walk]);
        }
        if walk>=256||n>=stack.len(){return Err(TiffError::Malformed);}
        let first=walk as u8;stack[n]=first;n+=1;
        if n+usize::from(special)>expected-out.len(){return Err(TiffError::Malformed);}
        out.extend(stack[..n].iter().rev().copied());if special{out.push(first);}
        if let Some(prev)=previous{if next<4096{prefix[next]=prev as u16;suffix[next]=first;next+=1;if width<12&&next==(1usize<<width)-1{width+=1;}}}
        previous=Some(code);
    }
    if out.len()!=expected{return Err(TiffError::Truncated);}
    // A final partial byte is padding, not another code; tolerate only zero
    // additional whole padding bytes after the EOI.
    if input[at..].iter().any(|&v|v!=0){return Err(TiffError::Malformed);}Ok(out)
}
fn decode_strip(input:&[u8],expected:usize,row:usize,compression:TiffCompression)->Result<Vec<u8>,TiffError>{
    if expected>64*1024*1024{return Err(TiffError::Limit);}
    match compression{
        TiffCompression::None=>{if input.len()!=expected{return Err(TiffError::Malformed);}Ok(input.to_vec())},
        TiffCompression::PackBits=>packbits(input,expected,row),
        TiffCompression::Lzw=>lzw(input,expected),
        TiffCompression::Deflate=>crate::png_decode::inflate(input,expected).map_err(Into::into),
    }
}
fn to_rgba8(image:TextureImage)->Result<TextureImage,TiffError>{
    let TextureImage{width,height,depth,format,data}=image;
    let data=match data{
        TexelData::U16(v)=>TexelData::U8(v.into_iter().map(|x|((u32::from(x)*255+32767)/65535)as u8).collect()),
        TexelData::F32(v)=>TexelData::U8(v.into_iter().map(|x|(x.clamp(0.0,1.0)*255.0).round()as u8).collect()),data=>data,
    };
    Ok(TextureImage::new(width,height,depth,format,data)?)
}
fn oriented(x:usize,y:usize,w:usize,h:usize,o:u32)->(usize,usize){
    match o{1=>(x,y),2=>(w-1-x,y),3=>(w-1-x,h-1-y),4=>(x,h-1-y),5=>(y,x),6=>(h-1-y,x),7=>(h-1-y,w-1-x),8=>(y,w-1-x),_=>unreachable!()}
}
pub struct TIFFLoader;
impl TIFFLoader{
    pub fn new()->Self{Self}
    /// First page RGBA8, matching the upstream addon. Use parse_page to
    /// preserve admitted 16-bit samples and choose another checked IFD.
    pub fn parse(&self,b:&[u8])->Result<TextureImage,TiffError>{to_rgba8(self.parse_page(b,0)?.image)}
    pub fn parse_page(&self,b:&[u8],page:usize)->Result<TiffImage,TiffError>{
        if b.len()>MAX_INPUT||page>=64{return Err(TiffError::Limit);}
        let order=match b.get(..2){Some(b"II")=>TiffByteOrder::Little,Some(b"MM")=>TiffByteOrder::Big,_=>return Err(TiffError::Malformed)};
        let (container,mut at)=match order.u16(b,2)?{
            42=>(TiffContainer::Classic,u64::from(order.u32(b,4)?)),
            43=>{if order.u16(b,4)?!=8||order.u16(b,6)?!=0{return Err(TiffError::Unsupported("BigTIFF offset format"));}(TiffContainer::BigTiff,order.u64(b,8)?)},
            _=>return Err(TiffError::Unsupported("TIFF version")),
        };
        let mut visited=HashSet::new();
        let mut selected=None;for i in 0..=page{if at==0||!visited.insert(at){return Err(TiffError::Malformed);}let dir=directory(b,order,container,at)?;at=dir.next;if i==page{selected=Some(dir);break;}}
        let dir=selected.ok_or(TiffError::Malformed)?;
        let tiled=[322,323,324,325].into_iter().any(|tag|dir.fields.contains_key(&tag));
        if tiled&&[273,279].into_iter().any(|tag|dir.fields.contains_key(&tag)){return Err(TiffError::Malformed);}
        let value=|tag,default|dir.scalar(b,order,tag,default);
        let width=value(256,None)?;let height=value(257,None)?;let(w,h)=(width as usize,height as usize);
        let pixels=w.checked_mul(h).filter(|&n|n>0&&n<=MAX_PIXELS).ok_or(TiffError::Limit)?;
        let compression=match value(259,Some(1))?{1=>TiffCompression::None,32773=>TiffCompression::PackBits,5=>TiffCompression::Lzw,8|32946=>TiffCompression::Deflate,_=>return Err(TiffError::Unsupported("TIFF compression"))};
        let photo=match value(262,None)?{0=>TiffPhotometric::WhiteIsZero,1=>TiffPhotometric::BlackIsZero,2=>TiffPhotometric::Rgb,3=>TiffPhotometric::Palette,_=>return Err(TiffError::Unsupported("TIFF photometric"))};
        let samples=value(277,Some(1))? as usize;if !(1..=4).contains(&samples){return Err(TiffError::Unsupported("TIFF samples per pixel"));}
        let bits_list=dir.values(b,order,258,4)?.unwrap_or_else(||vec![1]);
        if bits_list.len()!=samples||bits_list.iter().any(|&x|x!=bits_list[0]){return Err(TiffError::Unsupported("TIFF mixed sample depths"));}
        let bits=bits_list[0]as usize;
        let sample_formats=dir.values(b,order,339,4)?.unwrap_or_else(||vec![1;samples]);
        if sample_formats.len()!=samples||sample_formats.iter().any(|&v|v!=sample_formats[0]){return Err(TiffError::Unsupported("mixed TIFF sample format"));}
        let sample_format=match sample_formats[0]{1=>TiffSampleFormat::Unsigned,3=>TiffSampleFormat::Float32,_=>return Err(TiffError::Unsupported("TIFF sample format"))};
        let floating=sample_format==TiffSampleFormat::Float32;
        if floating{
            if bits!=32||photo==TiffPhotometric::Palette{return Err(TiffError::Unsupported("TIFF floating sample depth or photometric"));}
        }else if !matches!(bits,1|2|4|8|16)||bits<8&&samples!=1||photo==TiffPhotometric::Palette&&bits>8{return Err(TiffError::Unsupported("TIFF sample depth"));}
        if value(266,Some(1))?!=1{return Err(TiffError::Unsupported("TIFF alternate bit fill order"));}
        let orientation=value(274,Some(1))?;if !(1..=8).contains(&orientation){return Err(TiffError::Malformed);}
        let planar=match value(284,Some(1))?{1=>false,2=>true,_=>return Err(TiffError::Unsupported("TIFF planar config"))};
        let predictor=value(317,Some(1))?;if (floating&&!matches!(predictor,1|3))||(!floating&&!matches!(predictor,1|2)){return Err(TiffError::Unsupported("TIFF predictor"));}
        let base=if photo==TiffPhotometric::Rgb{3}else{1};let extra=dir.values(b,order,338,4)?.unwrap_or_default();
        let alpha=match samples.checked_sub(base){
            Some(0) if extra.is_empty()=>false,
            Some(1) if photo!=TiffPhotometric::Palette&&extra.len()==1&&matches!(extra[0],1|2)=>true,
            _=>return Err(TiffError::Unsupported("TIFF extra channels")),
        };
        let associated=alpha&&extra[0]==1;if associated&&photo==TiffPhotometric::WhiteIsZero{return Err(TiffError::Unsupported("associated WhiteIsZero alpha"));}
        let palette=if photo==TiffPhotometric::Palette{
            let len=3*(1usize<<bits);let p=dir.values(b,order,320,len)?.ok_or(TiffError::Malformed)?;
            if p.len()!=len||p.iter().any(|&x|x>65535){return Err(TiffError::Malformed);}Some(p)
        }else{None};
        let (bw,bh,storage)=if tiled{
            let tw=value(322,None)? as usize;let th=value(323,None)? as usize;
            if tw==0||th==0||tw%16!=0||th%16!=0{return Err(TiffError::Malformed);}
            (tw,th,TiffStorage::Tiles{tile_width:tw as u32,tile_height:th as u32})
        }else{
            let rows=value(278,Some(height))? as usize;if rows==0{return Err(TiffError::Malformed);}
            (w,rows.min(h),TiffStorage::Strips{rows_per_strip:rows as u32})
        };
        let cols=w.div_ceil(bw);let rows=h.div_ceil(bh);
        let blocks=cols.checked_mul(rows).ok_or(TiffError::Limit)?;
        let planes=if planar{samples}else{1};let block_count=blocks.checked_mul(planes).filter(|&n|n<=262_144).ok_or(TiffError::Limit)?;
        let offsets=dir.values(b,order,if tiled{324}else{273},block_count)?.ok_or(TiffError::Malformed)?;
        let sizes=dir.values(b,order,if tiled{325}else{279},block_count)?.ok_or(TiffError::Malformed)?;
        if offsets.len()!=block_count||sizes.len()!=block_count{return Err(TiffError::Malformed);}
        sizes.iter().try_fold(0usize,|n,&v|n.checked_add(v as usize).filter(|&n|n<=MAX_INPUT).ok_or(TiffError::Limit))?;
        let sample_count=pixels.checked_mul(samples).ok_or(TiffError::Limit)?;
        let components=if planar{1}else{samples};let row_samples=bw.checked_mul(components).ok_or(TiffError::Limit)?;
        let row_bytes=row_samples.checked_mul(bits).ok_or(TiffError::Limit)?.div_ceil(8);
        let precision16=bits==16||palette.is_some();
        let rgba_bytes=pixels.checked_mul(if floating{16}else if precision16{8}else{4}).ok_or(TiffError::Limit)?;
        let block_bytes=row_bytes.checked_mul(bh).ok_or(TiffError::Limit)?;
        // Tiled input has full padded tiles at right/bottom edges. Limit both
        // resident memory and total decompressed tile bytes, including padding.
        if block_bytes.checked_mul(block_count).is_none_or(|n|n>MAX_MEMORY)||sample_count.checked_mul(if floating{4}else{2}).and_then(|n|n.checked_add(rgba_bytes)).and_then(|n|n.checked_add(block_bytes)).and_then(|n|n.checked_add(if predictor==3{row_bytes}else{0})).is_none_or(|n|n>MAX_MEMORY){return Err(TiffError::Limit);}
        let mut data=if floating{Vec::new()}else{vec![0u16;sample_count]};
        let mut float_data=if floating{vec![0.0f32;sample_count]}else{Vec::new()};
        let maximum=if floating{0}else{((1u32<<bits)-1) as u16};
        for plane in 0..planes{for block in 0..blocks{
            let slot=plane*blocks+block;let x0=block%cols*bw;let y0=block/cols*bh;
            let nrows=if tiled{bh}else{bh.min(h-y0)};
            let offset=offsets[slot]as usize;let end=offset.checked_add(sizes[slot]as usize).ok_or(TiffError::Limit)?;
            let input=b.get(offset..end).ok_or(TiffError::Truncated)?;
            let raw=decode_strip(input,nrows*row_bytes,row_bytes,compression)?;
            for y in 0..nrows{
                let row=&raw[y*row_bytes..(y+1)*row_bytes];
                if floating{
                    // FP predictor: horizontal byte differencing over the
                    // significance-plane stream, then unshuffle planes
                    // in most-significant-first order (independent of
                    // container endianness), compared with libtiff fpAcc.
                    let mut predicted=if predictor==3{row.to_vec()}else{Vec::new()};
                    if predictor==3{for j in components..predicted.len(){predicted[j]=predicted[j].wrapping_add(predicted[j-components]);}}
                    for i in 0..row_samples{
                        let x=x0+i/components;let y=y0+y;if x>=w||y>=h{continue;}
                        let word=if predictor==3{u32::from_be_bytes(std::array::from_fn(|j|predicted[j*row_samples+i]))}else{order.u32(row,i*4)?};
                        let v=f32::from_bits(word);if !v.is_finite(){return Err(TiffError::Unsupported("nonfinite TIFF floating sample"));}
                        let dst=(y*w+x)*samples+if planar{plane}else{i%components};float_data[dst]=v;
                    }continue;
                }
                let mut prior=[0u16;4];for i in 0..row_samples{
                    let mut sample=match bits{16=>order.u16(row,i*2)?,8=>u16::from(row[i]),_=>{
                        let bit=i*bits;u16::from((row[bit/8]>>(8-bits-bit%8))&maximum as u8)
                    }};
                    let c=i%components;if predictor==2{sample=sample.wrapping_add(prior[c])&maximum;prior[c]=sample;}
                    let x=x0+i/components;let y=y0+y;
                    if x<w&&y<h{
                        let dst=(y*w+x)*samples+if planar{plane}else{c};data[dst]=sample;
                    }
                }
            }
        }}
        let (ow,oh)=if orientation>=5{(h,w)}else{(w,h)};
        let mut rgba16=if precision16{vec![0u16;pixels*4]}else{Vec::new()};
        let mut rgba8=if precision16||floating{Vec::new()}else{vec![0u8;pixels*4]};
        let mut rgba_f32=if floating{vec![0.0f32;pixels*4]}else{Vec::new()};
        let scale=|v:u16|((u32::from(v)*65535+u32::from(maximum)/2)/u32::from(maximum))as u16;
        for y in 0..h{for x in 0..w{
            if floating{
                let p=&float_data[(y*w+x)*samples..(y*w+x+1)*samples];let a=if alpha{p[base]}else{1.0};
                if !(0.0..=1.0).contains(&a){return Err(TiffError::Malformed);}
                let mut rgb=match photo{TiffPhotometric::Rgb=>[p[0],p[1],p[2]],TiffPhotometric::BlackIsZero=>[p[0];3],TiffPhotometric::WhiteIsZero=>[1.0-p[0];3],_=>unreachable!()};
                if associated{for v in &mut rgb{*v=if a==0.0{0.0}else{*v/a};}}
                if rgb.iter().any(|x|!x.is_finite()){return Err(TiffError::Malformed);}
                let (x,y)=oriented(x,y,w,h,orientation);let at=(y*ow+x)*4;
                rgba_f32[at..at+4].copy_from_slice(&[rgb[0],rgb[1],rgb[2],a]);continue;
            }
            let p=&data[(y*w+x)*samples..(y*w+x+1)*samples];let a=if alpha{scale(p[base])}else{65535};
            let mut rgb=match photo{
                TiffPhotometric::Rgb=>[scale(p[0]),scale(p[1]),scale(p[2])],
                TiffPhotometric::BlackIsZero=>[scale(p[0]);3],TiffPhotometric::WhiteIsZero=>[65535-scale(p[0]);3],
                TiffPhotometric::Palette=>{let map=palette.as_ref().expect("palette");let n=1usize<<bits;let i=p[0]as usize;[map[i]as u16,map[i+n]as u16,map[i+2*n]as u16]},
            };
            if associated{for v in &mut rgb{*v=if a==0{0}else{((u32::from(*v)*65535+u32::from(a)/2)/u32::from(a)).min(65535)as u16};}}
            let(x,y)=oriented(x,y,w,h,orientation);
            let at=(y*ow+x)*4;let value=[rgb[0],rgb[1],rgb[2],a];
            if precision16{rgba16[at..at+4].copy_from_slice(&value);}else{rgba8[at..at+4].copy_from_slice(&value.map(|v|((u32::from(v)*255+32767)/65535)as u8));}
        }}
        let image=TextureImage::new(ow as u32,oh as u32,1,PixelFormat::Rgba,if floating{TexelData::F32(rgba_f32)}else if precision16{TexelData::U16(rgba16)}else{TexelData::U8(rgba8)})?;
        Ok(TiffImage{image,metadata:TiffMetadata{byte_order:order,container,page,stored_width:width,stored_height:height,orientation:orientation as u16,bits_per_sample:bits as u16,samples_per_pixel:samples as u16,planar_separate:planar,compression,photometric:photo,sample_format,predictor:predictor as u16,storage,next_ifd_offset:if dir.next==0{None}else{Some(u32::try_from(dir.next).map_err(|_|TiffError::Limit)?)}}})
    }
    pub fn parse_texture(&self,b:&[u8],space:ColorSpace)->Result<Texture,TiffError>{
        let mut t=Texture::new(Source::new(SourceData::Image(self.parse(b)?)));t.color_space=space;t.flip_y=true;t.mag_filter=TextureFilter::Linear;t.min_filter=TextureFilter::LinearMipmapLinear;Ok(t)
    }
}
impl Loader for TIFFLoader{
    type Output=TextureImage;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{TIFFLoader::parse(self,bytes).map_err(|e|match e{
        TiffError::Limit|TiffError::Texture(TextureError::TooLarge)=>LoaderError::Limit,
        TiffError::Unsupported(_)=>LoaderError::Unsupported{line:0},_=>LoaderError::Malformed{line:0},
    })}
}
