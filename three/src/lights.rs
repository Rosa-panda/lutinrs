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

/// Portable shadow settings shared with native shadow cameras. CPU geometric
/// rays consume intensity and world normal bias; depth bias/radius/map size
/// remain renderer metadata, not simulated shadow-map controls.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum ShadowMapType{#[default] UnsignedByte,UnsignedShort,UnsignedInt,Float,HalfFloat}
impl ShadowMapType{
    pub fn three_id(self)->u32{match self{Self::UnsignedByte=>1009,Self::UnsignedShort=>1012,Self::UnsignedInt=>1014,Self::Float=>1015,Self::HalfFloat=>1016}}
    pub fn from_three_id(id:u32)->Result<Self,crate::MathError>{match id{1009=>Ok(Self::UnsignedByte),1012=>Ok(Self::UnsignedShort),1014=>Ok(Self::UnsignedInt),1015=>Ok(Self::Float),1016=>Ok(Self::HalfFloat),_=>Err(crate::MathError::UnsupportedFeature("shadow map scalar type"))}}
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct ShadowParameters{
    pub intensity:f32,pub bias:f32,pub normal_bias:f32,pub radius:f32,pub map_size:[u32;2],pub blur_samples:u32,pub map_type:ShadowMapType,pub auto_update:bool,pub needs_update:bool,
}
impl Default for ShadowParameters{fn default()->Self{Self{intensity:1.0,bias:0.0,normal_bias:0.0,radius:1.0,map_size:[512,512],blur_samples:8,map_type:ShadowMapType::UnsignedByte,auto_update:true,needs_update:false}}}
impl ShadowParameters{
    pub fn validate(self)->Result<(),crate::MathError>{
        if !(0.0..=1.0).contains(&self.intensity)||!self.bias.is_finite()||!self.normal_bias.is_finite()||!self.radius.is_finite()||self.radius<0.0||self.map_size.into_iter().any(|n|n==0||n>16384)||self.blur_samples==0||self.blur_samples>128{return Err(crate::MathError::InvalidParameter);}Ok(())
    }
}
#[derive(Clone,Copy,Debug,Default,PartialEq)]
pub enum SpotProjection{#[default] Cone,Rectangle{aspect:Option<f32>}}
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
    pub shadow_parameters:ShadowParameters,pub shadow_camera:Option<Box<crate::CameraNode>>,
    pub spot_projection:SpotProjection,pub spot_focus:f32,pub spot_aspect:Option<f32>,
    pub spot_map:Option<std::sync::Arc<crate::Texture>>,pub ies_map:Option<std::sync::Arc<crate::Texture>>,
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
            shadow_parameters:ShadowParameters::default(),shadow_camera:None,spot_projection:SpotProjection::Cone,spot_focus:1.0,spot_aspect:None,spot_map:None,ies_map:None,
            area_size:crate::Vector2::new(1.0,1.0),
            harmonics:None,
        }
    }
}

impl Light{
    pub fn power(&self)->Result<f32,crate::MathError>{
        let factor=match self.kind{LightKind::Point=>4.0*std::f32::consts::PI,LightKind::Spot=>std::f32::consts::PI,_=>return Err(crate::MathError::UnsupportedFeature("power convention for light kind"))};
        let power=self.intensity*factor;if !power.is_finite()||power<0.0{return Err(crate::MathError::InvalidParameter);}Ok(power)
    }
    pub fn set_power(&mut self,power:f32)->Result<&mut Self,crate::MathError>{
        let factor=match self.kind{LightKind::Point=>4.0*std::f32::consts::PI,LightKind::Spot=>std::f32::consts::PI,_=>return Err(crate::MathError::UnsupportedFeature("power convention for light kind"))};
        if !power.is_finite()||power<0.0{return Err(crate::MathError::InvalidParameter);}self.intensity=power/factor;Ok(self)
    }
    pub fn set_shadow_parameters(&mut self,parameters:ShadowParameters)->Result<&mut Self,crate::MathError>{
        parameters.validate()?;self.shadow_parameters=parameters;Ok(self)
    }
    pub fn has_extended_spot(&self)->bool{self.spot_projection!=SpotProjection::Cone||self.spot_focus!=1.0||self.spot_aspect.is_some()||self.spot_map.is_some()||self.ies_map.is_some()}
    pub fn projection_aspect(&self)->Result<f32,crate::MathError>{
        let aspect=match self.spot_projection{
            SpotProjection::Cone=>self.spot_aspect.unwrap_or(self.shadow_parameters.map_size[0]as f32/self.shadow_parameters.map_size[1]as f32),
            SpotProjection::Rectangle{aspect:Some(v)}=>v,
            SpotProjection::Rectangle{aspect:None}=>{
                if let Some(map)=&self.spot_map{let [w,h,_]=map.source.get_size().map_err(|_|crate::MathError::InvalidParameter)?;w as f32/h as f32}else{1.0}
            }
        };
        if !aspect.is_finite()||aspect<=0.0{return Err(crate::MathError::InvalidParameter);}Ok(aspect)
    }
    pub fn validate_spot_projection(&self)->Result<(),crate::MathError>{
        self.shadow_parameters.validate()?;
        if let Some(camera)=&self.shadow_camera{
            if !matches!(self.kind,LightKind::Directional|LightKind::Spot|LightKind::Point)||camera.camera().projection_matrix.elements.iter().any(|x|!x.is_finite()){return Err(crate::MathError::InvalidParameter);}
        }
        if self.kind!=LightKind::Spot{
            return if self.has_extended_spot(){Err(crate::MathError::UnsupportedFeature("spot projection on other light"))}else{Ok(())};
        }
        if !self.spot_focus.is_finite()||self.spot_focus<=0.0||!self.angle.is_finite()||!(0.0..=std::f32::consts::FRAC_PI_2).contains(&self.angle)||!(0.0..=1.0).contains(&self.penumbra){return Err(crate::MathError::InvalidParameter);}
        if self.spot_map.is_some()||matches!(self.spot_projection,SpotProjection::Rectangle{..}){
            if self.angle*self.spot_focus<=0.0||self.angle*self.spot_focus>=std::f32::consts::FRAC_PI_2{return Err(crate::MathError::InvalidParameter);}
        }
        self.projection_aspect()?;
        if self.ies_map.as_ref().is_some_and(|map|!matches!(map.color_space,crate::ColorSpace::NoColorSpace|crate::ColorSpace::LinearSrgb)){return Err(crate::MathError::UnsupportedFeature("IES data must remain linear"));}
        for map in [&self.spot_map,&self.ies_map].into_iter().flatten(){
            if map.mapping!=crate::TextureMapping::Uv{return Err(crate::MathError::UnsupportedFeature("spot map must use UV mapping"));}
            let [_,_,depth]=map.source.get_size().map_err(|_|crate::MathError::InvalidParameter)?;
            if depth!=1||!matches!(&map.source.data,crate::SourceData::Image(_)){return Err(crate::MathError::UnsupportedFeature("spot map must be decoded 2D data"));}
        }
        Ok(())
    }
    /// CPU photometric/projector authoring evaluation. Direction is from
    /// the light toward the sample in a normalized local frame, +Z forward.
    /// IES data is explicitly caller-provided tilt/twist texture (red channel),
    /// not a parser/loader for external photometric files.
    pub fn spot_modulation(&self,direction:Vector3)->Result<(f32,Color),crate::MathError>{
        self.validate_spot_projection()?;self.spot_modulation_prevalidated(direction)
    }
    pub(crate) fn spot_modulation_prevalidated(&self,direction:Vector3)->Result<(f32,Color),crate::MathError>{
        if self.kind!=LightKind::Spot||!direction.is_finite()||direction==Vector3::ZERO{return Err(crate::MathError::InvalidParameter);}
        let d=direction.normalized();if d==Vector3::ZERO{return Err(crate::MathError::InvalidParameter);}let z=d.z.clamp(-1.0,1.0);
        let outer=self.angle.cos();let inner=(self.angle*(1.0-self.penumbra)).cos();
        let cone=if inner<=outer{if z>=outer{1.0}else{0.0}}else{let t=((z-outer)/(inner-outer)).clamp(0.0,1.0);t*t*(3.0-2.0*t)};
        let mut projection=None;
        if z>0.0&&(self.spot_map.is_some()||matches!(self.spot_projection,SpotProjection::Rectangle{..})){
            let height=(self.angle*self.spot_focus).tan();let width=height*self.projection_aspect()?;
            if !height.is_finite()||!width.is_finite()||height<=0.0||width<=0.0{return Err(crate::MathError::InvalidParameter);}
            let xy=crate::Vector2::new(0.5+d.x/(2.0*z*width),0.5+d.y/(2.0*z*height));
            if !xy.is_finite(){return Err(crate::MathError::NonFinite);}projection=Some(xy);
        }
        let mut attenuation=if let Some(map)=&self.ies_map{
            let [w,h,_]=map.source.get_size().map_err(|_|crate::MathError::InvalidParameter)?;
            let u0=0.5/w as f32;let v0=0.5/h as f32;
            let tilt=u0+(1.0-2.0*u0)*(z.acos()/std::f32::consts::PI);
            let twist=(d.y.atan2(d.x)/std::f32::consts::TAU+0.5+v0).rem_euclid(1.0);
            let a=map.sample(crate::Vector2::new(tilt,twist),crate::TextureFilter::Linear).map_err(|_|crate::MathError::UnsupportedFeature("IES texture sample"))?[0];
            if !a.is_finite()||a<0.0{return Err(crate::MathError::InvalidParameter);}a
        }else{cone};
        if matches!(self.spot_projection,SpotProjection::Rectangle{..}){
            if let Some(uv)=projection{
                let edge=1.0-(2.0*(uv.x-0.5).abs()).max(2.0*(uv.y-0.5).abs());
                let rectangular=if self.penumbra==0.0{if edge>=0.0{1.0}else{0.0}}else{(edge/self.penumbra).clamp(0.0,1.0)};
                attenuation=if self.ies_map.is_some(){attenuation*rectangular}else{rectangular};
            }else{attenuation=0.0;}
        }
        let mut tint=Color::WHITE;
        if let (Some(map),Some(uv))=(&self.spot_map,projection){
            if (0.0..=1.0).contains(&uv.x)&&(0.0..=1.0).contains(&uv.y){
                let c=map.sample(uv,map.mag_filter).map_err(|_|crate::MathError::UnsupportedFeature("spot projection map"))?;
                if c[..3].iter().any(|v|!v.is_finite()||*v<0.0){return Err(crate::MathError::InvalidParameter);}
                tint=Color::linear(c[0],c[1],c[2]);
            }
        }
        Ok((attenuation,tint))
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

light_type!(IESSpotLight);
impl IESSpotLight{
    pub fn new(color:impl Into<Color>,intensity:f32,distance:f32,angle:f32,penumbra:f32,decay:f32)->Self{Self(SpotLight::new(color,intensity,distance,angle,penumbra,decay).0)}
}
light_type!(ProjectorLight);
impl ProjectorLight{
    pub fn new(color:impl Into<Color>,intensity:f32,distance:f32,angle:f32,penumbra:f32,decay:f32)->Self{
        let mut l=SpotLight::new(color,intensity,distance,angle,penumbra,decay).0;l.spot_projection=SpotProjection::Rectangle{aspect:None};Self(l)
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
pub struct LightShadow{pub camera:crate::Camera,pub intensity:f32,pub bias:f32,pub normal_bias:f32,pub radius:f32,pub map_size:[u32;2],pub blur_samples:u32,pub map_type:ShadowMapType,pub auto_update:bool,pub needs_update:bool}
impl LightShadow{
    pub fn new(camera:crate::Camera)->Self{Self{camera,intensity:1.0,bias:0.0,normal_bias:0.0,radius:1.0,map_size:[512,512],blur_samples:8,map_type:ShadowMapType::UnsignedByte,auto_update:true,needs_update:false}}
    pub fn parameters(&self)->ShadowParameters{ShadowParameters{intensity:self.intensity,bias:self.bias,normal_bias:self.normal_bias,radius:self.radius,map_size:self.map_size,blur_samples:self.blur_samples,map_type:self.map_type,auto_update:self.auto_update,needs_update:self.needs_update}}
    pub fn validate(&self)->Result<(),crate::MathError>{self.parameters().validate()}
    pub fn view_projection(&self)->Result<crate::Matrix4,crate::MathError>{self.validate()?;Ok(self.camera.projection_matrix.multiplied(self.camera.view_matrix()?))}
    /// The shadow camera's world-space culling volume (r188 getFrustum).
    #[doc(alias="getFrustum")]
    pub fn frustum(&self)->Result<crate::Frustum,crate::MathError>{
        crate::Frustum::from_projection_matrix(self.view_projection()?,self.camera.clip_space)
    }
    /// r188 LightShadow._updateMatrix world-to-shadow-texture projection for
    /// the default full map. Native ClipSpace controls depth conversion:
    /// even reversed OpenGl matrices retain the [-1,1] clip interval here.
    pub fn shadow_matrix(&self)->Result<crate::Matrix4,crate::MathError>{
        self.shadow_matrix_in_atlas([1,1],[0,0,1,1])
    }
    /// World-to-shadow-texture matrix for an atlas subrectangle, using the
    /// r188 frameExtents and viewport scaling. All coordinates are integer
    /// tile units; no target allocation or shadow rendering is performed.
    pub fn shadow_matrix_in_atlas(&self,frame_extents:[u32;2],viewport:[u32;4])->Result<crate::Matrix4,crate::MathError>{
        shadow_atlas_matrix(&self.camera,self.view_projection()?,frame_extents,viewport)
    }
    /// Render scheduling policy, with no implied map allocation.
    pub fn should_update(&self)->bool{self.auto_update||self.needs_update}
    /// Call after a successful external shadow-map update, not after a failed one.
    pub fn mark_updated(&mut self){self.needs_update=false;}
}
fn shadow_atlas_matrix(camera:&crate::Camera,projection_view:crate::Matrix4,frame_extents:[u32;2],viewport:[u32;4])->Result<crate::Matrix4,crate::MathError>{
    let [fw,fh]=frame_extents;let [x,y,w,h]=viewport;
    if fw==0||fh==0||w==0||h==0||x.checked_add(w).is_none_or(|n|n>fw)||y.checked_add(h).is_none_or(|n|n>fh){return Err(crate::MathError::InvalidParameter);}
    let sx=(0.5*f64::from(w)/f64::from(fw))as f32;let sy=(0.5*f64::from(h)/f64::from(fh))as f32;
    let tx=(f64::from(x)/f64::from(fw)+0.5*f64::from(w)/f64::from(fw))as f32;
    let ty=(f64::from(y)/f64::from(fh)+0.5*f64::from(h)/f64::from(fh))as f32;
    let (sz,tz)=match camera.clip_space{crate::ClipSpace::OpenGl=>(0.5,0.5),crate::ClipSpace::ZeroToOne=>(1.0,0.0)};
    let matrix=crate::Matrix4::from_rows([[sx,0.0,0.0,tx],[0.0,sy,0.0,ty],[0.0,0.0,sz,tz],[0.0,0.0,0.0,1.0]]).multiplied(projection_view);
    if matrix.elements.iter().any(|v|!v.is_finite()){return Err(crate::MathError::NonFinite);}Ok(matrix)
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
        self.shadow.validate()?;light.validate_spot_projection()?;
        let aspect=match light.spot_projection{SpotProjection::Cone=>light.spot_aspect.unwrap_or(self.shadow.map_size[0]as f32/self.shadow.map_size[1]as f32),_=>light.projection_aspect()?};
        let mut c=crate::PerspectiveCamera::try_new((2.0*light.angle*light.spot_focus).to_degrees(),aspect,near,far)?;
        c.position=light.effective_position()?;c.pivot=None;c.look_at(light.target)?;self.shadow.camera=c.camera;Ok(())
    }
}
#[derive(Clone,Debug,PartialEq)]pub struct PointLightShadow{pub cameras:[crate::PerspectiveCamera;6],pub parameters:ShadowParameters}
impl PointLightShadow{
    /// Native cube shadow faces use six independent perspective cameras.
    /// +X,-X,+Y,-Y,+Z,-Z ordering is the same as PointLightShadow.update.
    pub fn face_camera(&self,face:usize)->Option<&crate::PerspectiveCamera>{self.cameras.get(face)}
    pub fn face_frustum(&self,face:usize)->Result<crate::Frustum,crate::MathError>{
        self.parameters.validate()?;
        let camera=&self.face_camera(face).ok_or(crate::MathError::InvalidParameter)?.camera;
        let projection_view=camera.projection_matrix.multiplied(camera.view_matrix()?);
        crate::Frustum::from_projection_matrix(projection_view,camera.clip_space)
    }
    /// Project onto a selected face's ordinary normalized shadow map or a
    /// caller-selected atlas tile. Cube sampling itself is backend-owned.
    pub fn face_shadow_matrix(&self,face:usize,frame_extents:[u32;2],viewport:[u32;4])->Result<crate::Matrix4,crate::MathError>{
        self.parameters.validate()?;
        let camera=&self.face_camera(face).ok_or(crate::MathError::InvalidParameter)?.camera;
        let projection_view=camera.projection_matrix.multiplied(camera.view_matrix()?);
        shadow_atlas_matrix(camera,projection_view,frame_extents,viewport)
    }
    pub fn should_update(&self)->bool{self.parameters.auto_update||self.parameters.needs_update}
    pub fn mark_updated(&mut self){self.parameters.needs_update=false;}
    pub fn new(near:f32,far:f32)->Result<Self,crate::MathError>{
        let c=crate::PerspectiveCamera::try_new(90.0,1.0,near,far)?;Ok(Self{cameras:std::array::from_fn(|_|c.clone()),parameters:ShadowParameters::default()})
    }
    pub fn update(&mut self,position:Vector3)->Result<(),crate::MathError>{
        self.parameters.validate()?;
        for (c,(direction,up)) in self.cameras.iter_mut().zip([
            (Vector3::X,Vector3::Y*(-1.0)),(Vector3::X*(-1.0),Vector3::Y*(-1.0)),
            (Vector3::Y,Vector3::Z),(Vector3::Y*(-1.0),Vector3::Z*(-1.0)),
            (Vector3::Z,Vector3::Y*(-1.0)),(Vector3::Z*(-1.0),Vector3::Y*(-1.0)),
        ]){c.position=position;c.up=up;c.look_at(position+direction)?;}
        Ok(())
    }
}
