//! PCD 0.7 local ordinary point-model data. Independent bounded parser.
//! Pinned Three.js r188 PCDLoader.js and PCL format reference:
//! https://pointclouds.org/documentation/tutorials/pcd_file_format.html
use crate::{AttributeData,AttributeError,BufferAttribute,BufferGeometryData,Color,Loader,LoaderError,Points,PointsGeometry,PointsMaterial,Vector3};
use std::{collections::BTreeMap,fmt};
const MAX_BYTES:usize=128*1024*1024;
const MAX_HEADER:usize=64*1024;
const MAX_POINTS:usize=1_000_000;
const MAX_FIELDS:usize=64;
const MAX_VALUES:usize=8_000_000;
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum PcdError{Invalid,Unsupported(&'static str),TooLarge,Truncated,Attributes(AttributeError)}
impl fmt::Display for PcdError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"PCD error: {self:?}")}}
impl std::error::Error for PcdError{}
impl From<AttributeError> for PcdError{fn from(v:AttributeError)->Self{Self::Attributes(v)}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum PcdEncoding{Ascii,Binary,BinaryCompressed}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Scalar{F32,F64,U8,U16,U32,I8,I16,I32}
impl Scalar{
    fn new(ty:&str,n:usize)->Result<Self,PcdError>{Ok(match (ty,n){
        ("F",4)=>Self::F32,("F",8)=>Self::F64,
        ("U",1)=>Self::U8,("U",2)=>Self::U16,("U",4)=>Self::U32,
        ("I",1)=>Self::I8,("I",2)=>Self::I16,("I",4)=>Self::I32,
        _=>return Err(PcdError::Unsupported("PCD scalar type")),
    })}
    fn read(self,raw:&[u8],little:bool)->Result<f64,PcdError>{
        macro_rules! scalar{($ty:ty)=>{{let b=raw.try_into().map_err(|_|PcdError::Truncated)?;if little{<$ty>::from_le_bytes(b)}else{<$ty>::from_be_bytes(b)}}};}
        let v=match self{
            Self::F32=>scalar!(f32)as f64,Self::F64=>scalar!(f64),Self::U8=>*raw.first().ok_or(PcdError::Truncated)? as f64,
            Self::I8=>*raw.first().ok_or(PcdError::Truncated)? as i8 as f64,Self::U16=>scalar!(u16)as f64,Self::U32=>scalar!(u32)as f64,
            Self::I16=>scalar!(i16)as f64,Self::I32=>scalar!(i32)as f64,
        };if !v.is_finite(){return Err(PcdError::Unsupported("nonfinite PCD numeric field"));}Ok(v)
    }
    fn parse(self,text:&str)->Result<f64,PcdError>{
        macro_rules! num{($ty:ty)=>{text.parse::<$ty>().map_err(|_|PcdError::Invalid)? as f64};}
        let v=match self{Self::F32=>num!(f32),Self::F64=>num!(f64),Self::U8=>num!(u8),Self::U16=>num!(u16),Self::U32=>num!(u32),Self::I8=>num!(i8),Self::I16=>num!(i16),Self::I32=>num!(i32)};
        if !v.is_finite(){return Err(PcdError::Unsupported("nonfinite PCD numeric field"));}Ok(v)
    }
    fn attribute(self,v:Vec<f64>,count:usize)->Result<AttributeData,PcdError>{
        macro_rules! typed{($ty:ty)=>{BufferAttribute::new(v.into_iter().map(|x|x as $ty).collect(),count,false)?.into()};}
        Ok(match self{Self::F32=>typed!(f32),Self::F64=>typed!(f64),Self::U8=>typed!(u8),Self::U16=>typed!(u16),Self::U32=>typed!(u32),Self::I8=>typed!(i8),Self::I16=>typed!(i16),Self::I32=>typed!(i32)})
    }
}
struct Field<'a>{name:&'a str,scalar:Scalar,size:usize,count:usize,offset:usize}
struct Header<'a>{encoding:PcdEncoding,width:usize,height:usize,viewpoint:[f64;7],points:usize,fields:Vec<Field<'a>>,stride:usize,body:&'a[u8]}
fn header(bytes:&[u8])->Result<Header<'_>,PcdError>{
    if bytes.len()>MAX_BYTES{return Err(PcdError::TooLarge);}
    let mut pos=0usize;let mut map=BTreeMap::<&str,Vec<&str>>::new();
    let encoding=loop{
        let rest=bytes.get(pos..bytes.len().min(MAX_HEADER)).ok_or(PcdError::Truncated)?;
        let end=rest.iter().position(|&b|b==b'\n').ok_or(PcdError::Invalid)?;
        let line=std::str::from_utf8(&rest[..end]).map_err(|_|PcdError::Invalid)?;
        pos+=end+1;let line=line.split('#').next().unwrap_or("").trim();if line.is_empty(){continue;}
        let mut tokens=line.split_whitespace();let key=tokens.next().ok_or(PcdError::Invalid)?;
        let mut values=Vec::new();for v in tokens{if values.len()>=MAX_FIELDS{return Err(PcdError::TooLarge);}values.push(v);}
        if key=="DATA"{if values.len()!=1{return Err(PcdError::Invalid);}break match values[0]{"ascii"=>PcdEncoding::Ascii,"binary"=>PcdEncoding::Binary,"binary_compressed"=>PcdEncoding::BinaryCompressed,_=>return Err(PcdError::Unsupported("PCD encoding"))};}
        if !matches!(key,"VERSION"|"FIELDS"|"SIZE"|"TYPE"|"COUNT"|"WIDTH"|"HEIGHT"|"VIEWPOINT"|"POINTS")||map.insert(key,values).is_some(){return Err(PcdError::Invalid);}
    };
    let one=|name:&str|->Result<&str,PcdError>{let v=map.get(name).ok_or(PcdError::Invalid)?;if v.len()!=1{return Err(PcdError::Invalid);}Ok(v[0])};
    if !matches!(one("VERSION")?,".7"|"0.7"){return Err(PcdError::Unsupported("PCD version"));}
    let width=one("WIDTH")?.parse::<usize>().map_err(|_|PcdError::Invalid)?;
    let height=one("HEIGHT")?.parse::<usize>().map_err(|_|PcdError::Invalid)?;
    let points=width.checked_mul(height).filter(|&n|n>0&&n<=MAX_POINTS).ok_or(PcdError::TooLarge)?;
    if map.contains_key("POINTS")&&one("POINTS")?.parse::<usize>().map_err(|_|PcdError::Invalid)?!=points{return Err(PcdError::Invalid);}
    let mut viewpoint=[0.0,0.0,0.0,1.0,0.0,0.0,0.0];
    if let Some(v)=map.get("VIEWPOINT"){if v.len()!=7{return Err(PcdError::Invalid);}for (o,t) in viewpoint.iter_mut().zip(v){*o=t.parse::<f64>().map_err(|_|PcdError::Invalid)?;if !o.is_finite(){return Err(PcdError::Invalid);}}}
    let names=map.get("FIELDS").ok_or(PcdError::Invalid)?;let sizes=map.get("SIZE").ok_or(PcdError::Invalid)?;let types=map.get("TYPE").ok_or(PcdError::Invalid)?;
    let counts=map.get("COUNT");let n=names.len();if n==0||sizes.len()!=n||types.len()!=n||counts.is_some_and(|v|v.len()!=n){return Err(PcdError::Invalid);}
    let mut fields=Vec::with_capacity(n);let mut stride=0usize;let mut scalar_count=0usize;
    for i in 0..n{
        let name=names[i];if name.len()>128||fields.iter().any(|f:&Field<'_>|f.name==name){return Err(PcdError::Invalid);}
        if name=="_"&&encoding==PcdEncoding::BinaryCompressed{return Err(PcdError::Unsupported("compressed PCD padding field"));}
        if matches!(name,"position"|"normal"|"color"){return Err(PcdError::Unsupported("colliding native PCD attribute"));}
        let size=sizes[i].parse::<usize>().map_err(|_|PcdError::Invalid)?;
        let count=if let Some(v)=counts{v[i].parse::<usize>().map_err(|_|PcdError::Invalid)?}else{1};
        if !(1..=256).contains(&count){return Err(PcdError::TooLarge);}
        let scalar=Scalar::new(types[i],size)?;
        if matches!(name,"x"|"y"|"z"|"normal_x"|"normal_y"|"normal_z"|"rgb"|"intensity"|"label")&&count!=1{return Err(PcdError::Invalid);}
        if name=="rgb"&&!matches!(scalar,Scalar::F32|Scalar::U32|Scalar::I32){return Err(PcdError::Unsupported("PCD RGB packing"));}
        fields.push(Field{name,scalar,size,count,offset:stride});
        stride=stride.checked_add(size*count).ok_or(PcdError::TooLarge)?;scalar_count=scalar_count.checked_add(count).ok_or(PcdError::TooLarge)?;
    }
    if stride.checked_mul(points).filter(|&n|n<=MAX_BYTES).is_none()||scalar_count.checked_mul(points).filter(|&n|n<=MAX_VALUES).is_none(){return Err(PcdError::TooLarge);}
    Ok(Header{encoding,width,height,viewpoint,points,fields,stride,body:&bytes[pos..]})
}
// Independent bounded LZF byte-stream decoding. Backreferences may overlap;
// every copied byte is read from the already produced prefix.
fn lzf(input:&[u8],length:usize)->Result<Vec<u8>,PcdError>{
    if length>MAX_BYTES{return Err(PcdError::TooLarge);}
    let mut output=Vec::with_capacity(length);let mut at=0usize;
    while at<input.len(){
        let tag=input[at] as usize;at+=1;
        if tag<32{
            let count=tag+1;let end=at.checked_add(count).ok_or(PcdError::TooLarge)?;
            if output.len()+count>length{return Err(PcdError::Invalid);}
            output.extend_from_slice(input.get(at..end).ok_or(PcdError::Truncated)?);at=end;
        }else{
            let top=tag>>5;let mut count=top+2;
            if top==7{count+=*input.get(at).ok_or(PcdError::Truncated)? as usize;at+=1;}
            let distance=((tag&31)<<8)+*input.get(at).ok_or(PcdError::Truncated)? as usize+1;at+=1;
            if distance>output.len()||output.len()+count>length{return Err(PcdError::Invalid);}
            for _ in 0..count{let byte=output[output.len()-distance];output.push(byte);}
        }
    }
    if output.len()!=length{return Err(PcdError::Truncated);}Ok(output)
}
fn packed_text(s:Scalar,t:&str)->Result<u32,PcdError>{Ok(match s{
    Scalar::F32=>{let f=t.parse::<f32>().map_err(|_|PcdError::Invalid)?;if !f.is_finite(){return Err(PcdError::Invalid);}f.to_bits()},Scalar::U32=>t.parse::<u32>().map_err(|_|PcdError::Invalid)?,
    Scalar::I32=>t.parse::<i32>().map_err(|_|PcdError::Invalid)? as u32,_=>return Err(PcdError::Invalid),
})}
fn packed_word(raw:&[u8],little:bool)->Result<u32,PcdError>{
    let b:[u8;4]=raw.try_into().map_err(|_|PcdError::Truncated)?;Ok(if little{u32::from_le_bytes(b)}else{u32::from_be_bytes(b)})
}
/// Organized source dimensions and unmodified numeric viewpoint metadata.
/// Geometry retains custom scalar/vector attributes, including intensity/label.
#[derive(Clone,Debug,PartialEq)]
pub struct PcdData{pub width:usize,pub height:usize,pub viewpoint:[f64;7],pub encoding:PcdEncoding,pub geometry:BufferGeometryData}
impl PcdData{
    /// Explicit display projection into the legacy point primitive: positions
    /// and linear colors only. Original labels/normals/custom channels stay in geometry.
    pub fn to_points(&self)->Result<Points,PcdError>{
        self.geometry.validate()?;let p=self.geometry.get_attribute("position").ok_or(PcdError::Invalid)?;
        let mut g=PointsGeometry{positions:Vec::with_capacity(p.count()),colors:Vec::new()};
        for i in 0..p.count(){let v=Vector3::new(p.get_component(i,0)? as f32,p.get_component(i,1)? as f32,p.get_component(i,2)? as f32);if !v.is_finite(){return Err(PcdError::Invalid);}g.positions.push(v);}
        if let Some(c)=self.geometry.get_attribute("color"){
            if c.item_size()!=3{return Err(PcdError::Invalid);}for i in 0..c.count(){g.colors.push(Color::linear(c.get_component(i,0)? as f32,c.get_component(i,1)? as f32,c.get_component(i,2)? as f32));}
        }
        let mut material=PointsMaterial::default();material.base.model=crate::MaterialModel::Points{size:0.005,size_attenuation:true};material.base.vertex_colors=!g.colors.is_empty();
        Points::new(g,material).map_err(|_|PcdError::Invalid)
    }
}
#[derive(Clone,Copy,Debug)]
pub struct PCDLoader{pub little_endian:bool}
impl Default for PCDLoader{fn default()->Self{Self{little_endian:true}}}
impl PCDLoader{
    pub fn new()->Self{Self::default()}
    pub fn parse(&self,bytes:&[u8])->Result<PcdData,PcdError>{
        let h=header(bytes)?;
        let mut values=h.fields.iter().map(|f|Vec::with_capacity(h.points*f.count)).collect::<Vec<Vec<f64>>>();
        if h.encoding==PcdEncoding::Ascii{
            let text=std::str::from_utf8(h.body).map_err(|_|PcdError::Invalid)?;let mut tokens=text.split_whitespace();
            for _ in 0..h.points{for (i,f) in h.fields.iter().enumerate(){for _ in 0..f.count{
                let t=tokens.next().ok_or(PcdError::Truncated)?;values[i].push(if f.name=="rgb"{packed_text(f.scalar,t)? as f64}else{f.scalar.parse(t)?});
            }}}
            if tokens.next().is_some(){return Err(PcdError::Invalid);}
        }else{
            let unpacked;let raw=if h.encoding==PcdEncoding::BinaryCompressed{
                let compressed=packed_word(h.body.get(..4).ok_or(PcdError::Truncated)?,self.little_endian)? as usize;
                let expected=packed_word(h.body.get(4..8).ok_or(PcdError::Truncated)?,self.little_endian)? as usize;
                if expected!=h.stride*h.points||h.body.len().checked_sub(8)!=Some(compressed){return Err(PcdError::Invalid);}
                unpacked=lzf(&h.body[8..],expected)?;&unpacked[..]
            }else{if h.body.len()!=h.stride*h.points{return Err(PcdError::Invalid);}h.body};
            for (i,f) in h.fields.iter().enumerate(){for point in 0..h.points{
                let start=if h.encoding==PcdEncoding::BinaryCompressed{f.offset*h.points+point*f.size*f.count}else{point*h.stride+f.offset};
                for j in 0..f.count{let at=start+j*f.size;let b=raw.get(at..at+f.size).ok_or(PcdError::Truncated)?;
                    values[i].push(if f.name=="rgb"{packed_word(b,self.little_endian)? as f64}else{f.scalar.read(b,self.little_endian)?});
                }
            }}
        }
        let get=|name:&str|h.fields.iter().position(|f|f.name==name);
        let mut geometry=BufferGeometryData::new();
        let triple=|names:[&str;3],required:bool|->Result<Option<Vec<f32>>,PcdError>{
            let a=names.map(get);if a.iter().all(Option::is_none)&&!required{return Ok(None);}
            let [Some(x),Some(y),Some(z)]=a else{return Err(PcdError::Invalid);};
            let mut out=Vec::with_capacity(h.points*3);for i in 0..h.points{
                for field in [x,y,z]{let v=values[field][i] as f32;if !v.is_finite(){return Err(PcdError::Unsupported("PCD position/normal precision"));}out.push(v);}
            }Ok(Some(out))
        };
        geometry.set_attribute("position",BufferAttribute::new(triple(["x","y","z"],true)?.ok_or(PcdError::Invalid)?,3,false)?)?;
        if let Some(n)=triple(["normal_x","normal_y","normal_z"],false)?{geometry.set_attribute("normal",BufferAttribute::new(n,3,false)?)?;}
        if let Some(i)=get("rgb"){
            let colors=values[i].iter().flat_map(|&v|Color::hex(v as u32).to_array()).collect::<Vec<_>>();
            geometry.set_attribute("color",BufferAttribute::new(colors,3,false)?)?;
        }
        for (f,v) in h.fields.iter().zip(values){
            if matches!(f.name,"x"|"y"|"z"|"normal_x"|"normal_y"|"normal_z"|"rgb"){continue;}
            geometry.set_attribute(f.name,f.scalar.attribute(v,f.count)?)?;
        }
        geometry.validate()?;
        Ok(PcdData{width:h.width,height:h.height,viewpoint:h.viewpoint,encoding:h.encoding,geometry})
    }
}
impl Loader for PCDLoader{
    type Output=PcdData;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{
        PCDLoader::parse(self,bytes).map_err(|e|match e{PcdError::TooLarge=>LoaderError::Limit,PcdError::Unsupported(_)=>LoaderError::Unsupported{line:0},_=>LoaderError::Malformed{line:0}})
    }
}
