//! Ordinary r188 MathUtils foundations not covered by the native
//! Tait-Bryan EulerOrder and SplitMix64 SeededRandom. This module is
//! independent of Matrix4/view/projection changes.
use crate::{MathError,MathUtils,Quaternion};

/// Intrinsic proper Euler angles repeat the first axis as the third.
/// These are not the XYZ-style Tait-Bryan orders in EulerOrder.
#[allow(clippy::upper_case_acronyms)]
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ProperEulerOrder{XYX,XZX,YXY,YZY,ZXZ,ZYZ}
impl MathUtils{
    pub const DEG2RAD:f64=std::f64::consts::PI/180.0;
    pub const RAD2DEG:f64=180.0/std::f64::consts::PI;
    /// r188 MathUtils.setQuaternionFromProperEuler half-angle formula.
    /// Inputs are finite radians; the order is typed rather than a string.
    #[doc(alias="setQuaternionFromProperEuler")]
    pub fn quaternion_from_proper_euler(a:f32,b:f32,c:f32,order:ProperEulerOrder)->Result<Quaternion,MathError>{
        if ![a,b,c].into_iter().all(f32::is_finite){return Err(MathError::NonFinite);}
        let(a,b,c)=(f64::from(a),f64::from(b),f64::from(c));
        let(s2,c2)=(b*0.5).sin_cos();
        let(s13,c13)=((a+c)*0.5).sin_cos();
        let(s1_3,c1_3)=((a-c)*0.5).sin_cos();
        let(s3_1,c3_1)=((c-a)*0.5).sin_cos();
        let [x,y,z,w]=match order{
            ProperEulerOrder::XYX=>[c2*s13,s2*c1_3,s2*s1_3,c2*c13],
            ProperEulerOrder::YZY=>[s2*s1_3,c2*s13,s2*c1_3,c2*c13],
            ProperEulerOrder::ZXZ=>[s2*c1_3,s2*s1_3,c2*s13,c2*c13],
            ProperEulerOrder::XZX=>[c2*s13,s2*s3_1,s2*c3_1,c2*c13],
            ProperEulerOrder::YXY=>[s2*c3_1,c2*s13,s2*s3_1,c2*c13],
            ProperEulerOrder::ZYZ=>[s2*s3_1,s2*c3_1,c2*s13,c2*c13],
        };Ok(Quaternion::new(x as f32,y as f32,z as f32,w as f32))
    }
    pub fn set_quaternion_from_proper_euler(q:&mut Quaternion,a:f32,b:f32,c:f32,order:ProperEulerOrder)->Result<&mut Quaternion,MathError>{
        *q=Self::quaternion_from_proper_euler(a,b,c,order)?;Ok(q)
    }
}

/// Caller-owned Mulberry32 state from r188 seededRandom. Unlike JavaScript's
/// mutable module-global seed, independent native callers never affect one
/// another, and the existing SplitMix64 SeededRandom behavior is untouched.
/// Intended solely for procedural modeling/sampling, not cryptography.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct R188SeededRandom{seed:u32}
impl Default for R188SeededRandom{fn default()->Self{Self::new(1234567)}}
impl R188SeededRandom{
    pub const fn new(seed:u32)->Self{Self{seed}}
    pub fn reseed(&mut self,seed:u32){self.seed=seed;}
    pub fn next_u32(&mut self)->u32{
        self.seed=self.seed.wrapping_add(0x6d2b79f5);
        let mut t=self.seed;
        t=(t^(t>>15)).wrapping_mul(t|1);
        t^=t.wrapping_add((t^(t>>7)).wrapping_mul(t|61));
        t^(t>>14)
    }
    #[doc(alias="seededRandom")]
    pub fn next_f64(&mut self)->f64{f64::from(self.next_u32())/4294967296.0}
    /// Uniform selection over the inclusive signed integer interval.
    #[doc(alias="randInt")]
    pub fn rand_int(&mut self,low:i32,high:i32)->Result<i32,MathError>{
        if low>high{return Err(MathError::InvalidParameter);}
        let width=i64::from(high)-i64::from(low)+1;
        Ok((i64::from(low)+(self.next_f64()*width as f64).floor()as i64)as i32)
    }
    #[doc(alias="randFloat")]
    pub fn rand_float(&mut self,low:f64,high:f64)->Result<f64,MathError>{
        let span=high-low;
        if !low.is_finite()||!high.is_finite()||!span.is_finite()||low>high{return Err(MathError::InvalidParameter);}
        Ok(low+self.next_f64()*span)
    }
    #[doc(alias="randFloatSpread")]
    pub fn rand_float_spread(&mut self,range:f64)->Result<f64,MathError>{
        if !range.is_finite()||range<0.0{return Err(MathError::InvalidParameter);}
        Ok(range*(0.5-self.next_f64()))
    }
}

impl crate::FrustumArray{
    pub fn new()->Self{Self::default()}
    /// Construct one world-space frustum from each subcamera's current
    /// projection and view matrix. Both ordinary clip intervals remain
    /// explicit in each camera. Existing cached frusta stay unchanged on
    /// failure; no renderer update or camera pose mutation.
    #[doc(alias="setFromArrayCamera")]
    pub fn set_from_array_camera(&mut self,camera_array:&crate::ArrayCamera)->Result<&mut Self,MathError>{
        if camera_array.cameras.len()>1024{return Err(MathError::InvalidParameter);}
        let mut next=Vec::with_capacity(camera_array.cameras.len());
        for camera in &camera_array.cameras{
            let view_projection=camera.projection_matrix.multiplied(camera.view_matrix()?);
            if view_projection.elements.iter().any(|v|!v.is_finite()){return Err(MathError::NonFinite);}
            next.push(crate::Frustum::from_projection_matrix(view_projection,camera.clip_space)?);
        }
        self.frustums=next;Ok(self)
    }
    #[doc(alias="getFrustum")]
    pub fn get_frustum(&self,index:usize)->Option<&crate::Frustum>{self.frustums.get(index)}
    pub fn intersects_sphere(&self,sphere:crate::Sphere)->bool{self.frustums.iter().any(|f|f.intersects_sphere(sphere))}
    /// Native object query via the scene's current world-space bounds.
    /// This is a bounding-box cull, not a renderer-specific sprite test.
    pub fn intersects_scene_at(&self,scene:&crate::Scene,path:&crate::NodePath,precise:bool)->Result<bool,MathError>{
        Ok(self.intersects_box(scene.bounding_box_at(path,precise,false)?))
    }
}
impl crate::Triangle{
    /// r188 constructor adapter for three indexed rows of a typed attribute.
    /// The original native attribute decoder handles normalized integers and
    /// rejects invalid or nonfinite components before constructing the face.
    #[doc(alias="setFromAttributeAndIndices")]
    pub fn from_attribute_and_indices(attribute:&crate::AttributeData,a:usize,b:usize,c:usize)->Result<Self,MathError>{
        Ok(Self::new(crate::Vector3::from_buffer_attribute(attribute,a)?,crate::Vector3::from_buffer_attribute(attribute,b)?,crate::Vector3::from_buffer_attribute(attribute,c)?))
    }
    pub fn set_from_attribute_and_indices(&mut self,attribute:&crate::AttributeData,a:usize,b:usize,c:usize)->Result<&mut Self,MathError>{
        *self=Self::from_attribute_and_indices(attribute,a,b,c)?;Ok(self)
    }
}
impl crate::Vector4{
    /// Copy all four values of the matrix's translation column, including w.
    #[doc(alias="setFromMatrixPosition")]
    pub fn set_from_matrix_position(&mut self,m:crate::Matrix4)->&mut Self{
        let e=m.elements;self.set(e[12],e[13],e[14],e[15])
    }
}

// Static r188 math records: Box3, Sphere, Plane, Quaternion and Color.
// Native JSON deliberately rejects nonfinite scalars (including sentinel
// infinite empty bounds), instead of serializing them as null.
use crate::{Box3,Color,Plane,Sphere,ThreeJsonError,Vector3};
use crate::json::Json;

fn math_json_number(value:f32)->Result<String,ThreeJsonError>{
    if !value.is_finite(){return Err(ThreeJsonError::Invalid);}
    Ok(format!("{:e}",f64::from(value)))
}
fn math_json_array<const N:usize>(value:[f32;N])->Result<String,ThreeJsonError>{
    let entries=value.into_iter().map(math_json_number).collect::<Result<Vec<_>,_>>()?;
    Ok(format!("[{}]",entries.join(",")))
}
fn parse_math_json(text:&str)->Result<Json,ThreeJsonError>{
    if text.len()>4096{return Err(ThreeJsonError::TooLarge);}
    crate::json::parse(text.as_bytes()).map_err(|_|ThreeJsonError::Invalid)
}
fn json_field<'a>(value:&'a Json,key:&str)->Result<&'a Json,ThreeJsonError>{
    value.get(key).ok_or(ThreeJsonError::Invalid)
}
fn math_f32(value:&Json)->Result<f32,ThreeJsonError>{
    let number=value.number().map_err(|_|ThreeJsonError::Invalid)? as f32;
    if !number.is_finite(){return Err(ThreeJsonError::Invalid);}
    Ok(number)
}
fn math_vec3(value:&Json)->Result<Vector3,ThreeJsonError>{
    let values=value.array().map_err(|_|ThreeJsonError::Invalid)?;
    let [x,y,z]=values else{return Err(ThreeJsonError::Invalid);};
    Ok(Vector3::new(math_f32(x)?,math_f32(y)?,math_f32(z)?))
}
impl Box3{
    /// r188 `{min:[x,y,z],max:[x,y,z]}`, finite native f32 bounds only.
    /// Reversed finite bounds are preserved rather than normalized.
    pub fn to_three_json(self)->Result<String,ThreeJsonError>{
        Ok(format!(r#"{{"min":{},"max":{}}}"#,math_json_array(self.min.to_array())?,math_json_array(self.max.to_array())?))
    }
    pub fn from_three_json(text:&str)->Result<Self,ThreeJsonError>{
        let root=parse_math_json(text)?;
        Ok(Self::new(math_vec3(json_field(&root,"min")?)?,math_vec3(json_field(&root,"max")?)?))
    }
    pub fn set_from_three_json(&mut self,text:&str)->Result<&mut Self,ThreeJsonError>{
        *self=Self::from_three_json(text)?;Ok(self)
    }
}
impl Plane{
    /// r188 `{normal:[x,y,z],constant:c}`; no implicit normalization.
    pub fn to_three_json(self)->Result<String,ThreeJsonError>{
        Ok(format!(r#"{{"normal":{},"constant":{}}}"#,math_json_array(self.normal.to_array())?,math_json_number(self.constant)?))
    }
    pub fn from_three_json(text:&str)->Result<Self,ThreeJsonError>{
        let root=parse_math_json(text)?;
        Ok(Self::new(math_vec3(json_field(&root,"normal")?)?,math_f32(json_field(&root,"constant")?)?))
    }
    pub fn set_from_three_json(&mut self,text:&str)->Result<&mut Self,ThreeJsonError>{
        *self=Self::from_three_json(text)?;Ok(self)
    }
}
impl Sphere{
    /// r188 `{radius:r,center:[x,y,z]}`; finite negative radius retained.
    pub fn to_three_json(self)->Result<String,ThreeJsonError>{
        Ok(format!(r#"{{"radius":{},"center":{}}}"#,math_json_number(self.radius)?,math_json_array(self.center.to_array())?))
    }
    pub fn from_three_json(text:&str)->Result<Self,ThreeJsonError>{
        let root=parse_math_json(text)?;
        Ok(Self::new(math_vec3(json_field(&root,"center")?)?,math_f32(json_field(&root,"radius")?)?))
    }
    pub fn set_from_three_json(&mut self,text:&str)->Result<&mut Self,ThreeJsonError>{
        *self=Self::from_three_json(text)?;Ok(self)
    }
}
impl Quaternion{
    /// r188 Quaternion.toJSON emits the four array components, not Euler angles.
    pub fn to_three_json(self)->Result<String,ThreeJsonError>{
        math_json_array(self.to_array())
    }
}
impl Color{
    /// r188 Color.toJSON emits an encoded sRGB 24-bit RGB integer.
    /// Uses the existing finite-color validation and hex conversion policy.
    pub fn to_three_json(self)->Result<String,ThreeJsonError>{
        if !self.is_finite(){return Err(ThreeJsonError::Invalid);}
        Ok(self.to_hex().to_string())
    }
}

/// Static transfer metadata, not a renderer tone-mapping or surface setting.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ColorTransfer{Linear,Srgb}
/// Chromaticities in red/green/blue xy order and coefficients for linear RGB.
/// r188 core Rec709; Display P3 follows examples/jsm/math/ColorSpaces.js.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct ColorSpaceInfo{
    pub primaries:[f32;6],
    pub white_point:[f32;2],
    pub transfer:ColorTransfer,
    pub luminance_coefficients:[f32;3],
}
impl crate::ColorManagement{
    pub const fn get_transfer(space:crate::ColorSpace)->ColorTransfer{
        match space{
            crate::ColorSpace::Srgb|crate::ColorSpace::DisplayP3=>ColorTransfer::Srgb,
            _=>ColorTransfer::Linear,
        }
    }
    /// NoColorSpace has no chromaticity or luminance definition.
    /// This does not change the native working-space conversion policy.
    pub const fn space_info(space:crate::ColorSpace)->Option<ColorSpaceInfo>{
        use crate::ColorSpace::*;
        let (primaries,luminance_coefficients)=match space{
            Srgb|LinearSrgb=>([0.640,0.330,0.300,0.600,0.150,0.060],[0.2126,0.7152,0.0722]),
            DisplayP3|LinearDisplayP3=>([0.680,0.320,0.265,0.690,0.150,0.060],[0.2289,0.6917,0.0793]),
            NoColorSpace=>return None,
        };
        Some(ColorSpaceInfo{primaries,white_point:[0.3127,0.3290],transfer:Self::get_transfer(space),luminance_coefficients})
    }
    pub fn get_primaries(space:crate::ColorSpace)->Option<[f32;6]>{
        Self::space_info(space).map(|info|info.primaries)
    }
    pub fn get_luminance_coefficients(space:crate::ColorSpace)->Option<Vector3>{
        Self::space_info(space).map(|info|Vector3::from_array(info.luminance_coefficients))
    }
}
