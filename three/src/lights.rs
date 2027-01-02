//! Portable light objects, with Three.js r188 constructor order.
//!
//! A directional or spot target is a point in the parent's coordinate space,
//! instead of an independently shared Object3D handle. Light scale does not
//! affect emitted intensity. Scene lights are owned nodes.

use crate::{Color, Node, Object3D, Vector3};
use std::ops::{Deref, DerefMut};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightKind {
    Ambient,
    Hemisphere,
    Directional,
    Point,
    Spot,
    Environment,
    RectArea,
    Probe,
}

/// Shared light parameters; fields not applicable to a given kind are ignored.
/// Intensities are linear and non-negative. Point/spot decay defaults to 2,
/// distance 0 means unbounded, and spot angles are radians.
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub object: Object3D,
    pub kind: LightKind,
    pub color: Color,
    pub intensity: f32,
    pub ground_color: Color,
    pub target: Vector3,
    pub distance: f32,
    pub decay: f32,
    pub angle: f32,
    pub penumbra: f32,
    pub cast_shadow: bool,
    pub area_size:crate::Vector2,
    pub harmonics:Option<crate::SphericalHarmonics3>,
}

impl Light {
    pub(crate) fn new(kind: LightKind, color: Color, intensity: f32) -> Self {
        let mut object = Object3D::new();
        if matches!(kind, LightKind::Directional | LightKind::Spot | LightKind::Hemisphere) {
            object.position = Vector3::Y;
        }
        Self {
            object,
            kind,
            color,
            intensity,
            ground_color: Color::BLACK,
            target: Vector3::ZERO,
            distance: 0.0,
            decay: 2.0,
            angle: std::f32::consts::FRAC_PI_3,
            penumbra: 0.0,
            cast_shadow: false,
            area_size:crate::Vector2::new(1.0,1.0),
            harmonics:None,
        }
    }
}

impl Deref for Light {
    type Target = Object3D;
    fn deref(&self) -> &Object3D {
        &self.object
    }
}
impl DerefMut for Light {
    fn deref_mut(&mut self) -> &mut Object3D {
        &mut self.object
    }
}

macro_rules! light_type {
    ($name:ident) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name(pub Light);
        impl Deref for $name {
            type Target = Light;
            fn deref(&self) -> &Light {
                &self.0
            }
        }
        impl DerefMut for $name {
            fn deref_mut(&mut self) -> &mut Light {
                &mut self.0
            }
        }
        impl From<$name> for Light {
            fn from(value: $name) -> Light {
                value.0
            }
        }
        impl From<$name> for Node {
            fn from(value: $name) -> Node {
                Node::Light(value.0)
            }
        }
    };
}

light_type!(AmbientLight);
impl AmbientLight {
    pub fn new(color: impl Into<Color>, intensity: f32) -> Self {
        Self(Light::new(LightKind::Ambient, color.into(), intensity))
    }
}

light_type!(HemisphereLight);
impl HemisphereLight {
    pub fn new(sky_color: impl Into<Color>, ground_color: impl Into<Color>, intensity: f32) -> Self {
        let mut light = Light::new(LightKind::Hemisphere, sky_color.into(), intensity);
        light.ground_color = ground_color.into();
        Self(light)
    }
}

light_type!(DirectionalLight);
impl DirectionalLight {
    pub fn new(color: impl Into<Color>, intensity: f32) -> Self {
        Self(Light::new(LightKind::Directional, color.into(), intensity))
    }
}

light_type!(PointLight);
impl PointLight {
    pub fn new(color: impl Into<Color>, intensity: f32, distance: f32, decay: f32) -> Self {
        let mut light = Light::new(LightKind::Point, color.into(), intensity);
        light.distance = distance;
        light.decay = decay;
        Self(light)
    }
}

light_type!(SpotLight);
impl SpotLight {
    pub fn new(
        color: impl Into<Color>,
        intensity: f32,
        distance: f32,
        angle: f32,
        penumbra: f32,
        decay: f32,
    ) -> Self {
        let mut light = Light::new(LightKind::Spot, color.into(), intensity);
        light.distance = distance;
        light.angle = angle;
        light.penumbra = penumbra;
        light.decay = decay;
        Self(light)
    }
}

light_type!(EnvironmentLight);
impl EnvironmentLight {
    /// Procedural hemispheric diffuse and reflected environment; this is a
    /// Rust studio extension, not a Three.js class.
    pub fn new(sky_color: impl Into<Color>, ground_color: impl Into<Color>, intensity: f32) -> Self {
        let mut light = Light::new(LightKind::Environment, sky_color.into(), intensity);
        light.ground_color = ground_color.into();
        Self(light)
    }
}

/// Rectangular local area emitter, with explicit CPU quadrature and conversion
/// into the owned scene light node. Preview uses finite emitter quadrature,
/// not physically exact LTC area-light integration.
#[derive(Clone,Debug,PartialEq)]
pub struct RectAreaLight{pub object:Object3D,pub color:Color,pub intensity:f32,pub width:f32,pub height:f32}
impl RectAreaLight{
    pub fn new(color:impl Into<Color>,intensity:f32,width:f32,height:f32)->Self{Self{object:Object3D::new(),color:color.into(),intensity,width,height}}
    pub fn power(&self)->f32{self.intensity*self.width*self.height*std::f32::consts::PI}
    pub fn set_power(&mut self,power:f32)->Result<(),crate::MathError>{let a=self.width*self.height*std::f32::consts::PI;if !power.is_finite()||power<0.0||!a.is_finite()||a<=0.0{return Err(crate::MathError::InvalidParameter);}self.intensity=power/a;Ok(())}
    /// Approximate diffuse incident irradiance via midpoint quadrature. Face
    /// emits along local -Z. No shadow/visibility or specular integration here.
    pub fn diffuse_irradiance(&self,point:Vector3,normal:Vector3,samples:u32)->Result<Color,crate::MathError>{
        if !point.is_finite()||!normal.is_finite()||normal.normalized()==Vector3::ZERO||!self.width.is_finite()||self.width<=0.0||!self.height.is_finite()||self.height<=0.0||!self.intensity.is_finite()||self.intensity<0.0||!self.color.is_finite()||!(1..=64).contains(&samples){return Err(crate::MathError::InvalidParameter);}
        let matrix=self.object.local_matrix()?;let center=matrix.transform_point(Vector3::ZERO)?;
        let u=matrix.transform_point(Vector3::X)?-center;let v=matrix.transform_point(Vector3::Y)?-center;
        let cross=u.cross(v);let area=cross.length()*self.width*self.height;if !area.is_finite()||area<=0.0{return Err(crate::MathError::InvalidParameter);}
        let emit=cross.normalized()*(-1.0);let n=normal.normalized();let mut total=0.0;
        for y in 0..samples{for x in 0..samples{
            let p=center+u*((x as f32+0.5)/samples as f32-0.5)*self.width+v*((y as f32+0.5)/samples as f32-0.5)*self.height;
            let delta=p-point;let r=delta.length();if r<=1e-6{continue;}
            let d=delta*(1.0/r);total+=n.dot(d).max(0.0)*emit.dot(d*(-1.0)).max(0.0)/(r*r);
        }}
        let k=total*area*self.intensity/(samples*samples)as f32;
        if !k.is_finite(){return Err(crate::MathError::InvalidParameter);}
        Ok(Color::linear(self.color.r*k,self.color.g*k,self.color.b*k))
    }
}
impl Deref for RectAreaLight{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for RectAreaLight{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}
#[derive(Clone,Debug,PartialEq)]
pub struct LightProbe{pub object:Object3D,pub sh:crate::SphericalHarmonics3,pub intensity:f32}
impl LightProbe{
    pub fn new(sh:crate::SphericalHarmonics3,intensity:f32)->Self{Self{object:Object3D::new(),sh,intensity}}
    /// Evaluate cosine-convolved SH irradiance using real order-2 bands.
    pub fn irradiance_at(&self,n:Vector3)->Result<Color,crate::MathError>{
        let n=n.normalized();if n==Vector3::ZERO||!self.intensity.is_finite()||self.intensity<0.0{return Err(crate::MathError::InvalidParameter);}
        let mut sh=self.sh;
        for(i,c)in sh.coefficients.iter_mut().enumerate(){*c=*c*if i==0{std::f32::consts::PI}else if i<4{2.0*std::f32::consts::PI/3.0}else{std::f32::consts::PI/4.0};}
        let c=sh.get_at(n)*self.intensity;if !c.is_finite(){return Err(crate::MathError::InvalidParameter);}Ok(Color::linear(c.x.max(0.0),c.y.max(0.0),c.z.max(0.0)))
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct LightShadow{pub camera:crate::Camera,pub intensity:f32,pub bias:f32,pub normal_bias:f32,pub radius:f32,pub map_size:[u32;2],pub auto_update:bool,pub needs_update:bool}
impl LightShadow{
    pub fn new(camera:crate::Camera)->Self{Self{camera,intensity:1.0,bias:0.0,normal_bias:0.0,radius:1.0,map_size:[512,512],auto_update:true,needs_update:false}}
    pub fn validate(&self)->Result<(),crate::MathError>{
        if !(0.0..=1.0).contains(&self.intensity)||!self.bias.is_finite()||!self.normal_bias.is_finite()||!self.radius.is_finite()||self.radius<0.0||self.map_size.into_iter().any(|n|n==0||n>16384){return Err(crate::MathError::InvalidParameter);}Ok(())
    }
    pub fn view_projection(&self)->Result<crate::Matrix4,crate::MathError>{self.validate()?;Ok(self.camera.projection_matrix.multiplied(self.camera.view_matrix()?))}
}

impl From<RectAreaLight> for Light{
    fn from(v:RectAreaLight)->Self{let mut light=Self::new(LightKind::RectArea,v.color,v.intensity);light.object=v.object;light.area_size=crate::Vector2::new(v.width,v.height);light.cast_shadow=light.object.cast_shadow;light}
}
impl From<RectAreaLight> for Node{fn from(v:RectAreaLight)->Self{Node::Light(v.into())}}
impl From<LightProbe> for Light{
    fn from(v:LightProbe)->Self{let mut light=Self::new(LightKind::Probe,Color::WHITE,v.intensity);light.object=v.object;light.harmonics=Some(v.sh);light}
}
impl From<LightProbe> for Node{fn from(v:LightProbe)->Self{Node::Light(v.into())}}
/// Portable light-specific Shadow projection descriptions. The CPU studio
/// ray visibility does not rasterize these maps; renderer implementations can
/// consume their validated camera matrices separately.
#[derive(Clone,Debug,PartialEq)]pub struct DirectionalLightShadow{pub shadow:LightShadow}
impl DirectionalLightShadow{
    pub fn new(left:f32,right:f32,top:f32,bottom:f32,near:f32,far:f32)->Result<Self,crate::MathError>{
        let camera=crate::OrthographicCamera::try_new(left,right,top,bottom,near,far)?;Ok(Self{shadow:LightShadow::new(camera.camera)})
    }
    pub fn update(&mut self,position:Vector3,target:Vector3)->Result<(),crate::MathError>{self.shadow.camera.position=position;self.shadow.camera.look_at(target)?;Ok(())}
}
#[derive(Clone,Debug,PartialEq)]pub struct SpotLightShadow{pub shadow:LightShadow}
impl SpotLightShadow{
    pub fn new(near:f32,far:f32)->Result<Self,crate::MathError>{let c=crate::PerspectiveCamera::try_new(50.0,1.0,near,far)?;Ok(Self{shadow:LightShadow::new(c.camera)})}
    pub fn update(&mut self,light:&SpotLight,near:f32,far:f32)->Result<(),crate::MathError>{
        self.shadow.validate()?;let aspect=self.shadow.map_size[0]as f32/self.shadow.map_size[1]as f32;
        let mut c=crate::PerspectiveCamera::try_new((2.0*light.angle).to_degrees(),aspect,near,far)?;
        c.position=light.position;c.look_at(light.target)?;self.shadow.camera=c.camera;Ok(())
    }
}
#[derive(Clone,Debug,PartialEq)]pub struct PointLightShadow{pub cameras:[crate::PerspectiveCamera;6]}
impl PointLightShadow{
    pub fn new(near:f32,far:f32)->Result<Self,crate::MathError>{
        let c=crate::PerspectiveCamera::try_new(90.0,1.0,near,far)?;Ok(Self{cameras:std::array::from_fn(|_|c.clone())})
    }
    pub fn update(&mut self,position:Vector3)->Result<(),crate::MathError>{
        for (c,(direction,up)) in self.cameras.iter_mut().zip([
            (Vector3::X,Vector3::Y*(-1.0)),(Vector3::X*(-1.0),Vector3::Y*(-1.0)),
            (Vector3::Y,Vector3::Z),(Vector3::Y*(-1.0),Vector3::Z*(-1.0)),
            (Vector3::Z,Vector3::Y*(-1.0)),(Vector3::Z*(-1.0),Vector3::Y*(-1.0)),
        ]){c.position=position;c.up=up;c.look_at(position+direction)?;}
        Ok(())
    }
}
