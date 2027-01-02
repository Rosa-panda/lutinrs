//! CPU projection of caller-owned direction textures onto order-2 real SH.
//! r188 LightProbeGenerator is deprecated and deliberately returns an empty
//! probe. This is a native useful operation, not a replacement no-op.
//! Historical r187 source 7e89746a687bb88271253698fa108b1dd59825d0 and
//! r188 SphericalHarmonics3 basis, plus analytic solid-angle quadrature.
use crate::{Color,ColorManagement,ColorSpace,LightProbe,MathError,Quaternion,SphericalHarmonics3,SourceData,Texture,TextureError,TextureFilter,TextureMapping,Vector2,Vector3};
use std::fmt;
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct EnvironmentShOptions{
    /// Rotation from authored environment directions to world directions.
    pub rotation:Quaternion,
    /// Hard cap on decoded direction texels evaluated.
    pub max_texels:usize,
}
impl Default for EnvironmentShOptions{fn default()->Self{Self{rotation:Quaternion::default(),max_texels:2_097_152}}}
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum EnvironmentShError{InvalidOptions,Limit,InvalidRadiance,Texture(TextureError),Math(MathError)}
impl fmt::Display for EnvironmentShError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"environment projection: {self:?}")}}
impl std::error::Error for EnvironmentShError{}
impl From<TextureError> for EnvironmentShError{fn from(e:TextureError)->Self{Self::Texture(e)}}
impl From<MathError> for EnvironmentShError{fn from(e:MathError)->Self{Self::Math(e)}}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct EnvironmentShProjection{
    /// Radiance coefficients, NOT preconvolved irradiance. LightProbe's
    /// cosine convolution is applied once when evaluating irradiance.
    pub coefficients:SphericalHarmonics3,
    pub total_solid_angle:f64,pub texels:usize,
}
type D=[f64;3];
fn cross(a:D,b:D)->D{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn unit(v:D)->D{let n=v[0].hypot(v[1]).hypot(v[2]);v.map(|x|x/n)}
fn rotate(q:[f64;4],v:D)->D{let u=[q[0],q[1],q[2]];let t=cross(u,v).map(|x|2.0*x);let w=cross(u,t);std::array::from_fn(|i|v[i]+q[3]*t[i]+w[i])}
fn basis([x,y,z]:D)->[f64;9]{[0.282095,0.488603*y,0.488603*z,0.488603*x,1.092548*x*y,1.092548*y*z,0.315392*(3.0*z*z-1.0),1.092548*x*z,0.546274*(x*x-y*y)]}
#[derive(Clone,Copy,Default)]
struct Sum{value:f64,correction:f64}
impl Sum{
    fn add(&mut self,x:f64){let y=x-self.correction;let t=self.value+y;self.correction=(t-self.value)-y;self.value=t;}
}
#[derive(Default)]
struct Accumulator{rgb:[[Sum;3];9],angle:Sum,texels:usize}
impl Accumulator{
    fn accumulate(&mut self,d:D,rgba:[f32;4],omega:f64,q:[f64;4])->Result<(),EnvironmentShError>{
        if rgba.iter().any(|v|!v.is_finite())||!omega.is_finite()||omega<=0.0{return Err(EnvironmentShError::InvalidRadiance);}
        let basis=basis(rotate(q,d));self.angle.add(omega);self.texels+=1;
        for (row,b) in self.rgb.iter_mut().zip(basis){for (acc,c) in row.iter_mut().zip(&rgba[..3]){acc.add(f64::from(*c)*omega*b);}}
        Ok(())
    }
    fn finish(self)->Result<EnvironmentShProjection,EnvironmentShError>{
        let angle=self.angle.value;if !angle.is_finite()||angle<=0.0{return Err(EnvironmentShError::InvalidRadiance);}
        let normalization=4.0*std::f64::consts::PI/angle;
        let coefficients=self.rgb.map(|row|{let [r,g,b]=row.map(|v|(v.value*normalization)as f32);Vector3::new(r,g,b)});
        if coefficients.iter().any(|v|!v.is_finite()){return Err(EnvironmentShError::InvalidRadiance);}
        Ok(EnvironmentShProjection{coefficients:SphericalHarmonics3{coefficients},total_solid_angle:angle,texels:self.texels})
    }
}
/// Finite rectangular unit-cube projection solid angle from four corner
/// antiderivatives. Unlike an equal-weight cube texel sum this does not
/// overrepresent face corners. The texel-center SH basis is quadrature.
fn solid_angle(u0:f64,u1:f64,v0:f64,v1:f64)->f64{
    let f=|x:f64,y:f64|(x*y).atan2((1.0+x*x+y*y).sqrt());
    f(u1,v1)-f(u0,v1)-f(u1,v0)+f(u0,v0)
}
fn cube_dir(face:usize,u:f64,v:f64)->D{
    // Inverse of Texture::sample_cube's native +X,-X,+Y,-Y,+Z,-Z mapping.
    // The historic JS texture orientation differs; do not apply its
    // additional renderer/canvas flip to this native sampler convention.
    unit(match face{0=>[1.0,-v,-u],1=>[-1.0,-v,u],2=>[u,1.0,v],3=>[u,-1.0,-v],4=>[u,-v,1.0],_=>[-u,-v,-1.0]})
}
fn cube_color(texture:&Texture,texel:[f32;4])->[f32;4]{
    let c=ColorManagement::convert(Color::linear(texel[0],texel[1],texel[2]),texture.color_space,ColorSpace::LinearSrgb);
    let a=texel[3];let f=if texture.premultiply_alpha{a}else{1.0};[c.r*f,c.g*f,c.b*f,a]
}
/// Project a decoded equirectangular image or cubemap to order-2 SH.
/// The cube path uses analytic per-texel solid angles; latitude-longitude
/// uses exact strip solid angles and the texture's ordinary UV transform.
/// Arbitrary finite signed linear channel values are retained in the
/// integral (no tone mapping or clipping); the existing LightProbe applies
/// cosine-convolved irradiance, not a second radiance projection.
///
/// Does not generate specular PMREM or read render targets.
pub fn project_environment_sh(texture:&Texture,options:EnvironmentShOptions)->Result<EnvironmentShProjection,EnvironmentShError>{
    if options.max_texels==0||options.max_texels>8_388_608{return Err(EnvironmentShError::InvalidOptions);}
    let q=options.rotation.to_array().map(f64::from);let len=q.iter().map(|x|x*x).sum::<f64>().sqrt();
    if !len.is_finite()||len==0.0{return Err(EnvironmentShError::InvalidOptions);}let q=q.map(|x|x/len);
    let mut out=Accumulator::default();
    match (&texture.source.data,texture.mapping){
        (SourceData::Cube(faces),TextureMapping::CubeReflection|TextureMapping::CubeRefraction)=>{
            let size=faces[0].width as usize;
            let count=size.checked_mul(size).and_then(|n|n.checked_mul(6)).filter(|&n|n>0&&n<=options.max_texels).ok_or(EnvironmentShError::Limit)?;
            for face in faces.iter(){
                if face.width as usize!=size||face.height as usize!=size||face.depth!=1||face.format!=faces[0].format{return Err(EnvironmentShError::InvalidOptions);}
                face.validate()?;
            }
            let step=2.0/size as f64;
            // Cube faces share the same angular weights; calculate a row
            // once before integrating six directions at each coordinate.
            for y in 0..size{let v0= -1.0+y as f64*step;let v1=v0+step;
                for x in 0..size{let u0= -1.0+x as f64*step;let u1=u0+step;
                    let omega=solid_angle(u0,u1,v0,v1);let u=(u0+u1)*0.5;let v=(v0+v1)*0.5;
                    for (i,face) in faces.iter().enumerate(){
                        out.accumulate(cube_dir(i,u,v),cube_color(texture,face.texel(x as u32,y as u32,0)?),omega,q)?;
                    }
                }
            }
            if out.texels!=count{return Err(EnvironmentShError::InvalidOptions);}
        },
        (SourceData::Image(image),TextureMapping::EquirectangularReflection|TextureMapping::EquirectangularRefraction)=>{
            let (w,h)=(image.width as usize,image.height as usize);
            if image.depth!=1||w.checked_mul(h).is_none_or(|n|n==0||n>options.max_texels){return Err(EnvironmentShError::Limit);}
            image.validate()?;
            let longitude_step=std::f64::consts::TAU/w as f64;let latitude_step=std::f64::consts::PI/h as f64;
            for y in 0..h{
                let v=(y as f64+0.5)/h as f64;let low= -std::f64::consts::FRAC_PI_2+y as f64*latitude_step;let high=low+latitude_step;
                let latitude=(low+high)*0.5;let (s,c)=latitude.sin_cos();let omega=longitude_step*(high.sin()-low.sin());
                for x in 0..w{
                    let u=(x as f64+0.5)/w as f64;let (sl,cl)=((u-0.5)*std::f64::consts::TAU).sin_cos();
                    let rgba=texture.sample(Vector2::new(u as f32,v as f32),TextureFilter::Nearest)?;
                    out.accumulate([cl*c,s,sl*c],rgba,omega,q)?;
                }
            }
        },
        _=>return Err(EnvironmentShError::Texture(TextureError::UnsupportedFeature("expected decoded cubemap or equirectangular texture"))),
    }out.finish()
}
impl LightProbe{
    /// Caller opts into authored radiance SH; no mutation of the environment
    /// or implicit addition to a scene. Use as an ordinary native LightProbe.
    pub fn from_environment(texture:&Texture,options:EnvironmentShOptions,intensity:f32)->Result<Self,EnvironmentShError>{
        if !intensity.is_finite()||intensity<0.0{return Err(EnvironmentShError::InvalidOptions);}
        Ok(Self::new(project_environment_sh(texture,options)?.coefficients,intensity))
    }
}
