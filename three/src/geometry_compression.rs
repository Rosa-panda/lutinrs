//! Portable CPU vertex encoding inspired by the public r188 addon
//! examples/jsm/utils/GeometryCompressionUtils.js (MIT).
//! Payloads carry their decode range instead of pretending a compressed
//! attribute is a normal/position array suitable for the existing renderer.
use crate::{Vector2,Vector3};
use std::fmt;

const MAX_VERTICES:usize=4_000_000;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum GeometryCompressionError{InvalidValue,TooLarge,Empty,OutOfRange}
impl fmt::Display for GeometryCompressionError{
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"geometry compression: {self:?}")}
}
impl std::error::Error for GeometryCompressionError{}

/// Dequantization is origin + code * scale, per component. Constant axes
/// have scale zero and use code zero; f64 range avoids f32 span overflow.
#[derive(Clone,Debug,PartialEq)]
pub struct QuantizedVertexAttribute<const N:usize>{
    codes:Vec<[u16;N]>,origin:[f64;N],scale:[f64;N],
}
impl<const N:usize> QuantizedVertexAttribute<N>{
    pub fn codes(&self)->&[[u16;N]]{&self.codes}
    pub fn decode_origin(&self)->[f64;N]{self.origin}
    pub fn decode_scale(&self)->[f64;N]{self.scale}
    pub fn decode(&self,index:usize)->Result<[f32;N],GeometryCompressionError>{
        let code=self.codes.get(index).ok_or(GeometryCompressionError::OutOfRange)?;
        Ok(std::array::from_fn(|i|(self.origin[i]+f64::from(code[i])*self.scale[i])as f32))
    }
}
fn quantize<const N:usize>(points:impl Iterator<Item=[f32;N]>+Clone,len:usize,unit_range:bool)->Result<QuantizedVertexAttribute<N>,GeometryCompressionError>{
    if len==0{return Err(GeometryCompressionError::Empty);}
    if len>MAX_VERTICES{return Err(GeometryCompressionError::TooLarge);}
    let mut min=[f64::INFINITY;N];let mut max=[f64::NEG_INFINITY;N];
    for point in points.clone(){
        for i in 0..N{
            if !point[i].is_finite(){return Err(GeometryCompressionError::InvalidValue);}
            let v=f64::from(point[i]);min[i]=min[i].min(v);max[i]=max[i].max(v);
        }
    }
    // r188 UV DEFAULT branch uses a fixed [-1,1] quantization domain;
    // other attributes use per-axis observed range.
    let fixed=unit_range&&min.iter().all(|&v|v>=-1.0)&&max.iter().all(|&v|v<=1.0);
    if fixed{min=[-1.0;N];max=[1.0;N];}
    let scale=std::array::from_fn(|i|(max[i]-min[i])/65535.0);
    let mut codes=Vec::with_capacity(len);
    for point in points{
        codes.push(std::array::from_fn(|i|{
            if scale[i]==0.0{return 0;}
            let v=(f64::from(point[i])-min[i])/scale[i];
            // Bound the top code explicitly instead of wrapping a rounded
            // floating-point intermediate through an integer cast.
            (if fixed{v.round()}else{v.floor()}).clamp(0.0,65535.0)as u16
        }));
    }
    Ok(QuantizedVertexAttribute{codes,origin:min,scale})
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum NormalEncoding{Default,Oct1Byte,Oct2Byte,Angles}
/// Explicit storage layout; unlike a source BufferAttribute the encoded
/// data has two or three channels and requires the corresponding decoder.
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum CompressedNormals{
    Default(Vec<[u8;3]>),Oct1Byte(Vec<[i8;2]>),Oct2Byte(Vec<[i16;2]>),Angles(Vec<[u16;2]>),
}
impl CompressedNormals{
    pub fn len(&self)->usize{match self{Self::Default(v)=>v.len(),Self::Oct1Byte(v)=>v.len(),Self::Oct2Byte(v)=>v.len(),Self::Angles(v)=>v.len()}}
    pub fn is_empty(&self)->bool{self.len()==0}
    pub fn bytes_per_normal(&self)->usize{match self{Self::Default(_)=>3,Self::Oct1Byte(_)=>2,Self::Oct2Byte(_)|Self::Angles(_)=>4}}
    pub fn decode(&self,index:usize)->Result<Vector3,GeometryCompressionError>{
        let absent=GeometryCompressionError::OutOfRange;
        let n=match self{
            Self::Default(v)=>v.get(index).ok_or(absent)?.map(|x|2.0*f64::from(x)/255.0-1.0),
            Self::Oct1Byte(v)=>oct_decode(v.get(index).ok_or(absent)?.map(|x|f64::from(x)/127.0)),
            Self::Oct2Byte(v)=>oct_decode(v.get(index).ok_or(absent)?.map(|x|f64::from(x)/32767.0)),
            Self::Angles(v)=>{
                let [angle,z]=*v.get(index).ok_or(absent)?;
                let azimuth=(2.0*f64::from(angle)/65535.0-1.0)*std::f64::consts::PI;
                let z=2.0*f64::from(z)/65535.0-1.0;
                let r=(1.0-z*z).max(0.0).sqrt();[r*azimuth.cos(),r*azimuth.sin(),z]
            }
        };
        let n=unit(n)?;Ok(Vector3::new(n[0]as f32,n[1]as f32,n[2]as f32))
    }
}
fn unit(n:[f64;3])->Result<[f64;3],GeometryCompressionError>{
    if n.iter().any(|x|!x.is_finite()){return Err(GeometryCompressionError::InvalidValue);}
    let length=n.iter().map(|x|x*x).sum::<f64>().sqrt();
    if length==0.0||!length.is_finite(){return Err(GeometryCompressionError::InvalidValue);}
    Ok(n.map(|x|x/length))
}
fn sign_not_zero(x:f64)->f64{if x<0.0{-1.0}else{1.0}}
fn oct_decode([mut x,mut y]:[f64;2])->[f64;3]{
    let z=1.0-x.abs()-y.abs();
    if z<0.0{let old=x;x=(1.0-y.abs())*sign_not_zero(x);y=(1.0-old.abs())*sign_not_zero(y);}
    [x,y,z]
}
fn oct_best(n:[f64;3],max:f64)->[i16;2]{
    let sum=n.iter().map(|v|v.abs()).sum::<f64>();
    let mut x=n[0]/sum;let mut y=n[1]/sum;
    if n[2]<0.0{let old=x;x=(1.0-y.abs())*sign_not_zero(x);y=(1.0-old.abs())*sign_not_zero(y);}
    let (x,y)=(x*max,y*max);
    let mut best=[0i16;2];let mut best_dot=f64::NEG_INFINITY;
    // Four nearest floor/ceil combinations, choose the best decoded cosine.
    for a in [x.floor(),x.ceil()]{for b in [y.floor(),y.ceil()]{
        let a=a.clamp(-max,max);let b=b.clamp(-max,max);
        if let Ok(decoded)=unit(oct_decode([a/max,b/max])){
            let dot=(0..3).map(|i|n[i]*decoded[i]).sum::<f64>();
            if dot>best_dot{best_dot=dot;best=[a as i16,b as i16];}
        }
    }}best
}

/// The r188 addon operations adapted to standalone native typed payloads.
/// Uses conventional symmetric signed octahedral range, explicit f64 decode
/// ranges and checked finite inputs. Not a binary match to every JS typed
/// array coercion or a renderer attribute mutation.
pub struct GeometryCompressionUtils;
impl GeometryCompressionUtils{
    #[doc(alias="compressPositions")]
    pub fn compress_positions(positions:&[Vector3])->Result<QuantizedVertexAttribute<3>,GeometryCompressionError>{
        quantize(positions.iter().map(|v|v.to_array()),positions.len(),false)
    }
    #[doc(alias="compressUvs")]
    pub fn compress_uvs(uvs:&[Vector2])->Result<QuantizedVertexAttribute<2>,GeometryCompressionError>{
        quantize(uvs.iter().map(|v|v.to_array()),uvs.len(),true)
    }
    #[doc(alias="compressNormals")]
    pub fn compress_normals(normals:&[Vector3],encoding:NormalEncoding)->Result<CompressedNormals,GeometryCompressionError>{
        if normals.is_empty(){return Err(GeometryCompressionError::Empty);}
        if normals.len()>MAX_VERTICES{return Err(GeometryCompressionError::TooLarge);}
        let iter=||normals.iter().map(|v|unit(v.to_array().map(f64::from)));
        Ok(match encoding{
            NormalEncoding::Default=>CompressedNormals::Default(iter().map(|n|Ok(n?.map(|x|((x+1.0)*0.5*255.0).round().clamp(0.0,255.0)as u8))).collect::<Result<_,GeometryCompressionError>>()?),
            NormalEncoding::Oct1Byte=>CompressedNormals::Oct1Byte(iter().map(|n|Ok(oct_best(n?,127.0).map(|v|v as i8))).collect::<Result<_,GeometryCompressionError>>()?),
            NormalEncoding::Oct2Byte=>CompressedNormals::Oct2Byte(iter().map(|n|Ok(oct_best(n?,32767.0))).collect::<Result<_,GeometryCompressionError>>()?),
            NormalEncoding::Angles=>CompressedNormals::Angles(iter().map(|n|{let [x,y,z]=n?;
                Ok([(0.5*(1.0+y.atan2(x)/std::f64::consts::PI)*65535.0).floor().clamp(0.0,65535.0)as u16,
                    (0.5*(1.0+z)*65535.0).floor().clamp(0.0,65535.0)as u16])
            }).collect::<Result<_,GeometryCompressionError>>()?),
        })
    }
}
