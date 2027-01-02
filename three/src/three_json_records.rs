//! Local JSON records for the static subset of Three.js r188.
//! Reference: ef8cc6431ec0caea30aa9326dcf5d55d83f77391,
//! src/core/{BufferGeometry,BufferAttribute}.js and src/materials/Material.js
//! toJSON contracts. The accepted-field boundary is the crate's aae9b0c
//! BufferGeometryLoader/MaterialLoader. There is no shader or renderer execution.
use crate::{AttributeData,AttributeScalar,BufferAttribute,BufferGeometryData,BufferUsage,Color,ColorManagement,ColorSpace,MaterialModel,MeshStandardMaterial,ThreeJsonError};
use crate::three_json::quote;
use std::fmt::{Display,Write as _};

// The importer has 64 MiB / one million JSON-value limits on a whole document.
// Leave headroom per geometry for record metadata; the scene-level writer must
// also enforce its combined value and byte budgets.
const MAX_BYTES:usize=32*1024*1024;
const MAX_VALUES:usize=900_000;
const MAX_TEXT:usize=4096;
type Error=ThreeJsonError;

struct Writer{out:String}
impl Writer{
    fn new()->Self{Self{out:String::new()}}
    fn check(&self)->Result<(),Error>{if self.out.len()>MAX_BYTES{Err(Error::TooLarge)}else{Ok(())}}
    fn push(&mut self,text:&str)->Result<(),Error>{
        if self.out.len().checked_add(text.len()).is_none_or(|n|n>MAX_BYTES){return Err(Error::TooLarge)}
        self.out.push_str(text);Ok(())
    }
    fn text(&mut self,text:&str)->Result<(),Error>{
        if text.len()>MAX_TEXT{return Err(Error::TooLarge)}
        self.push(&quote(text))
    }
    fn number(&mut self,v:f64)->Result<(),Error>{
        if !v.is_finite(){return Err(Error::Invalid)}
        // Scientific shortest representation stays below the JSON parser's
        // 128-character token limit even for extreme finite f64 values.
        write!(&mut self.out,"{v:e}").map_err(|_|Error::TooLarge)?;self.check()
    }
    fn integer(&mut self,v:impl Display)->Result<(),Error>{
        write!(&mut self.out,"{v}").map_err(|_|Error::TooLarge)?;self.check()
    }
    /// For object members following an already emitted first member.
    fn field(&mut self,key:&str)->Result<(),Error>{self.push(",")?;self.text(key)?;self.push(":")}
    fn s(&mut self,key:&str,value:&str)->Result<(),Error>{self.field(key)?;self.text(value)}
    fn f(&mut self,key:&str,value:f32)->Result<(),Error>{self.field(key)?;self.number(value as f64)}
    fn i(&mut self,key:&str,value:impl Display)->Result<(),Error>{self.field(key)?;self.integer(value)}
    fn b(&mut self,key:&str,value:bool)->Result<(),Error>{self.field(key)?;self.push(if value{"true"}else{"false"})}
    fn floats(&mut self,key:&str,values:&[f32])->Result<(),Error>{
        self.field(key)?;self.push("[")?;
        for(i,&v)in values.iter().enumerate(){if i!=0{self.push(",")?;}self.number(v as f64)?;}
        self.push("]")
    }
    fn color(&mut self,key:&str,value:Color)->Result<(),Error>{self.i(key,color_hex(value)?)}
}
fn check_uuid(uuid:&str)->Result<(),Error>{
    if uuid.is_empty(){return Err(Error::Invalid)}
    if uuid.len()>MAX_TEXT{return Err(Error::TooLarge)}Ok(())
}
fn word(n:usize)->Result<u32,Error>{u32::try_from(n).map_err(|_|Error::TooLarge)}
fn count_values(g:&BufferGeometryData)->Result<(),Error>{
    let mut count=g.index.as_ref().map_or(0,Vec::len);
    for a in g.attributes.values().chain(g.morph_attributes.values().flatten()){
        let n=a.item_size().checked_mul(a.count()).ok_or(Error::TooLarge)?;
        // Include a conservative allowance for attribute object fields.
        count=count.checked_add(n).and_then(|n|n.checked_add(16)).ok_or(Error::TooLarge)?;
    }
    count=count.checked_add(g.groups.len().checked_mul(8).ok_or(Error::TooLarge)?).ok_or(Error::TooLarge)?;
    if count>MAX_VALUES{return Err(Error::TooLarge)}Ok(())
}
fn attr<T:AttributeScalar>(w:&mut Writer,a:&BufferAttribute<T>,kind:&str,float:bool,allow_name:bool)->Result<(),Error>{
    if !allow_name&&!a.name.is_empty(){return Err(Error::UnsupportedFeature("named Uint8ClampedBufferAttribute"))}
    // Update ranges/version are transient CPU update state, not persisted in
    // Three.js BufferAttribute.toJSON. Normalization does not alter stored bits.
    w.push("{\"itemSize\":")?;w.integer(a.item_size())?;
    w.s("type",kind)?;w.b("normalized",a.normalized())?;
    if !a.name.is_empty(){w.s("name",&a.name)?;}
    w.i("usage",match a.usage(){BufferUsage::Static=>35044,BufferUsage::Dynamic=>35048,BufferUsage::Stream=>35040})?;
    w.field("array")?;w.push("[")?;
    for (i,&value) in a.array().iter().enumerate(){
        if i!=0{w.push(",")?;}
        let raw=value.decode(false);
        if !raw.is_finite(){return Err(Error::Invalid)}
        if float{w.number(raw)?;}else{w.integer(raw as i64)?;}
    }
    w.push("]}")
}
fn attribute(w:&mut Writer,a:&AttributeData)->Result<(),Error>{
    match a{
        AttributeData::F32(a)=>attr(w,a,"Float32Array",true,true),
        AttributeData::F64(a)=>attr(w,a,"Float64Array",true,true),
        AttributeData::U8(a)=>attr(w,a,"Uint8Array",false,true),
        AttributeData::U16(a)=>attr(w,a,"Uint16Array",false,true),
        AttributeData::U32(a)=>attr(w,a,"Uint32Array",false,true),
        AttributeData::I8(a)=>attr(w,a,"Int8Array",false,true),
        AttributeData::I16(a)=>attr(w,a,"Int16Array",false,true),
        AttributeData::I32(a)=>attr(w,a,"Int32Array",false,true),
        AttributeData::U8Clamped(a)=>attr(w,a,"Uint8ClampedArray",false,true),
        AttributeData::F16(a)=>attr(w,a,"Float16Array",true,true),
    }
}

/// Standalone raw typed BufferAttribute record, retaining storage layout,
/// usage and normalization. Update bookkeeping stays transient.
impl AttributeData{
    #[doc(alias="toJSON")]
    pub fn to_three_json_record(&self)->Result<String,ThreeJsonError>{
        if self.item_size().checked_mul(self.count()).is_none_or(|n|n>MAX_VALUES-16){return Err(Error::TooLarge);}
        let mut w=Writer::new();attribute(&mut w,self)?;Ok(w.out)
    }
}
macro_rules! standalone_attribute_record{
    ($kind:ty,$name:literal,$float:literal)=>{
        impl BufferAttribute<$kind>{
            #[doc(alias="toJSON")]
            pub fn to_three_json_record(&self)->Result<String,ThreeJsonError>{
                if self.array().len()>MAX_VALUES-16{return Err(Error::TooLarge);}
                let mut w=Writer::new();attr(&mut w,self,$name,$float,true)?;Ok(w.out)
            }
        }
    };
}
standalone_attribute_record!(f32,"Float32Array",true);
standalone_attribute_record!(f64,"Float64Array",true);
standalone_attribute_record!(u8,"Uint8Array",false);
standalone_attribute_record!(u16,"Uint16Array",false);
standalone_attribute_record!(u32,"Uint32Array",false);
standalone_attribute_record!(i8,"Int8Array",false);
standalone_attribute_record!(i16,"Int16Array",false);
standalone_attribute_record!(i32,"Int32Array",false);
standalone_attribute_record!(crate::Uint8Clamped,"Uint8ClampedArray",false);
standalone_attribute_record!(crate::Float16,"Float16Array",true);

/// Serialize ordinary typed BufferGeometry data (not a constructor record).
/// Scalar storage and normalization are retained, as are groups, morph targets
/// and draw range. Runtime buffer update bookkeeping is not serialized.
/// Finite f32/f64 arrays use shortest round-trippable scientific numbers;
/// integer arrays retain raw integer channels rather than decoded normalized values.
pub(crate) fn geometry_record(uuid:&str,g:&BufferGeometryData)->Result<String,ThreeJsonError>{
    geometry_record_inner(uuid,g,None)
}
impl crate::InstancedBufferGeometry{
    /// Descriptor JSON with ordinary vertex-rate attributes and instance
    /// count. An unbounded count is represented as null, as JSON.stringify
    /// transports the r188 default Infinity. No per-instance GPU attributes.
    #[doc(alias="toJSON")]
    pub fn to_three_json_record(&self,uuid:&str)->Result<String,ThreeJsonError>{
        geometry_record_inner(uuid,&self.geometry,Some(self.instance_count))
    }
}
fn geometry_record_inner(uuid:&str,g:&BufferGeometryData,instanced:Option<Option<u32>>)->Result<String,ThreeJsonError>{
    check_uuid(uuid)?;g.validate().map_err(Error::Attribute)?;count_values(g)?;
    let mut w=Writer::new();
    w.push("{\"metadata\":{\"version\":4.7,\"type\":\"BufferGeometry\",\"generator\":\"lutinrs-three\"}")?;
    w.s("uuid",uuid)?;w.s("type",if instanced.is_some(){"InstancedBufferGeometry"}else{"BufferGeometry"})?;
    if let Some(count)=instanced{
        w.b("isInstancedBufferGeometry",true)?;
        if let Some(count)=count{w.i("instanceCount",count)?;}else{w.field("instanceCount")?;w.push("null")?;}
    }
    w.field("data")?;w.push("{\"attributes\":{")?;
    for(i,(name,a))in g.attributes.iter().enumerate(){
        if i!=0{w.push(",")?;}w.text(name)?;w.push(":")?;attribute(&mut w,a)?;
    }
    w.push("}")?;
    if let Some(indices)=&g.index{
        w.field("index")?;w.push("{\"type\":\"Uint32Array\",\"array\":[")?;
        for(i,index)in indices.iter().enumerate(){if i!=0{w.push(",")?;}w.integer(index)?;}
        w.push("]}")?;
    }
    if !g.groups.is_empty(){
        w.field("groups")?;w.push("[")?;
        for(i,group)in g.groups.iter().enumerate(){
            if i!=0{w.push(",")?;}w.push("{\"start\":")?;w.integer(word(group.start)?)?;
            w.i("count",word(group.count)?)?;w.i("materialIndex",word(group.material_index)?)?;w.push("}")?;
        }w.push("]")?;
    }
    if !g.morph_attributes.is_empty(){
        w.field("morphAttributes")?;w.push("{")?;
        for(i,(name,list))in g.morph_attributes.iter().enumerate(){
            if i!=0{w.push(",")?;}w.text(name)?;w.push(":[")?;
            for(j,a)in list.iter().enumerate(){if j!=0{w.push(",")?;}attribute(&mut w,a)?;}
            w.push("]")?;
        }
        w.push("}")?;
    }
    if g.morph_targets_relative{w.b("morphTargetsRelative",true)?;}
    if g.draw_range.start!=0||g.draw_range.count.is_some(){
        // Static snapshot of the active range when the end is open-ended.
        // This extension is consumed by the crate's raw BufferGeometryLoader.
        let elements=g.index.as_ref().map_or(g.vertex_count().map_err(Error::Attribute)?,Vec::len);
        let count=g.draw_range.count.unwrap_or(elements.checked_sub(g.draw_range.start).ok_or(Error::Invalid)?);
        w.field("drawRange")?;w.push("{\"start\":")?;w.integer(word(g.draw_range.start)?)?;
        w.i("count",word(count)?)?;w.push("}")?;
    }
    w.push("}}")?;Ok(w.out)
}

fn color_hex(c:Color)->Result<u32,Error>{
    if c.to_array().into_iter().any(|x|!x.is_finite()||!(0.0..=1.0).contains(&x)){return Err(Error::Invalid)}
    // Native Three.js material JSON encodes an ordinary sRGB hex integer.
    // Arbitrary linear colors are quantized to eight encoded bits per channel.
    let rgb=ColorManagement::convert(c,ColorSpace::LinearSrgb,ColorSpace::Srgb)
        .to_array().map(|x|(x.clamp(0.0,1.0)*255.0).round() as u32);
    Ok((rgb[0]<<16)|(rgb[1]<<8)|rgb[2])
}
fn depth_func(f:crate::DepthFunction)->u32{
    use crate::DepthFunction::*;
    match f{Never=>0,Always=>1,Less=>2,LessEqual=>3,Equal=>4,GreaterEqual=>5,Greater=>6,NotEqual=>7}
}
fn stencil_func(f:crate::DepthFunction)->u32{
    use crate::DepthFunction::*;
    match f{Never=>512,Less=>513,Equal=>514,LessEqual=>515,Greater=>516,NotEqual=>517,GreaterEqual=>518,Always=>519}
}
fn blend_factor(f:crate::BlendFactor)->u32{
    use crate::BlendFactor::*;
    match f{Zero=>200,One=>201,SrcColor=>202,OneMinusSrcColor=>203,SrcAlpha=>204,OneMinusSrcAlpha=>205,
        DstAlpha=>206,OneMinusDstAlpha=>207,DstColor=>208,OneMinusDstColor=>209,SrcAlphaSaturate=>210,
        ConstantColor=>211,OneMinusConstantColor=>212,ConstantAlpha=>213,OneMinusConstantAlpha=>214}
}
fn stencil_op(op:crate::StencilOperation)->u32{
    use crate::StencilOperation::*;
    match op{Keep=>7680,Zero=>0,Replace=>7681,Increment=>7682,Decrement=>7683,IncrementWrap=>34055,DecrementWrap=>34056,Invert=>5386}
}

/// r188 ShaderMaterial.toJSON for ordinary typed CPU uniform definitions.
/// Shader text is opaque data, never interpreted here. Texture references
/// require a separate resource table and remain explicitly unsupported.
fn shader_record(w:&mut Writer,p:&crate::ShaderParameters)->Result<(),Error>{
    use crate::UniformValue as U;
    // r188 ShaderMaterial.toJSON omits group bindings and default vertex
    // attribute tables. Reject otherwise lossy native custom data explicitly.
    if !p.uniforms_groups.is_empty()||p.default_attribute_values!=crate::ShaderParameters::default().default_attribute_values{
        return Err(Error::UnsupportedFeature("shader group/default attribute JSON"));
    }
    if p.vertex_shader.len()>1024*1024||p.fragment_shader.len()>1024*1024||p.uniforms.len()>4096||p.defines.len()>4096{return Err(Error::TooLarge);}
    for (key,value) in [("vertexShader",&p.vertex_shader),("fragmentShader",&p.fragment_shader)]{
        w.field(key)?;w.push(&quote(value))?;
    }
    if let Some(version)=&p.glsl_version{w.s("glslVersion",version)?;}else{w.field("glslVersion")?;w.push("null")?;}
    w.b("lights",p.lights)?;w.b("clipping",p.clipping)?;
    w.field("defines")?;w.push("{")?;
    for(i,(name,value))in p.defines.iter().enumerate(){
        if name.is_empty(){return Err(Error::Invalid);}
        if i!=0{w.push(",")?;}w.text(name)?;w.push(":")?;w.text(value)?;
    }
    w.push("}")?;
    w.field("uniforms")?;w.push("{")?;
    let mut count=0usize;
    for(i,(name,value))in p.uniforms.iter().enumerate(){
        if name.is_empty(){return Err(Error::Invalid);}
        if i!=0{w.push(",")?;}w.text(name)?;w.push(":{")?;
        let (kind,array_count)=match value{
            U::Bool(_)=>(Some("b"),1),U::Int(_)=>(Some("i"),1),U::Float(_)=>(None,1),
            U::Color(_)=>(Some("c"),1),U::Vector2(_)=>(Some("v2"),2),U::Vector3(_)=>(Some("v3"),3),
            U::Vector4(_)=>(Some("v4"),4),U::Matrix3(_)=>(Some("m3"),9),U::Matrix4(_)=>(Some("m4"),16),
            U::Texture(_)=>return Err(Error::UnsupportedFeature("shader uniform texture references")),
            U::FloatArray(values)=>{if values.len()>65_536{return Err(Error::TooLarge);}(None,values.len())},
        };
        count=count.checked_add(array_count).filter(|&n|n<MAX_VALUES/2).ok_or(Error::TooLarge)?;
        if let Some(kind)=kind{w.text("type")?;w.push(":")?;w.text(kind)?;w.push(",")?;}
        w.text("value")?;w.push(":")?;
        match value{
            U::Bool(v)=>w.push(if *v{"true"}else{"false"})?,
            U::Int(v)=>w.integer(*v)?,
            U::Float(v)=>w.number(f64::from(*v))?,
            U::Color(v)=>w.integer(color_hex(*v)?)?,
            U::Vector2(v)=>shader_numbers(w,&v.to_array())?,
            U::Vector3(v)=>shader_numbers(w,&v.to_array())?,
            U::Vector4(v)=>shader_numbers(w,&v.to_array())?,
            U::Matrix3(v)=>shader_numbers(w,&v.to_array())?,
            U::Matrix4(v)=>shader_numbers(w,&v.to_array())?,
            U::FloatArray(v)=>shader_numbers(w,v)?,
            U::Texture(_)=>return Err(Error::UnsupportedFeature("shader uniform texture references")),
        }
        w.push("}")?;
    }w.push("}")
}
fn shader_numbers(w:&mut Writer,values:&[f32])->Result<(),Error>{
    w.push("[")?;
    for(i,&value)in values.iter().enumerate(){if i!=0{w.push(",")?;}w.number(f64::from(value))?;}
    w.push("]")
}

fn material_metadata(w:&mut Writer,value:&crate::MaterialUserValue)->Result<(),Error>{
    use crate::MaterialUserValue::*;
    match value{
        Null=>w.push("null"),
        Bool(v)=>w.push(if *v{"true"}else{"false"}),
        Number(v)=>w.number(*v),
        String(v)=>w.push(&quote(v)),
        Array(values)=>{
            w.push("[")?;for(i,v)in values.iter().enumerate(){if i!=0{w.push(",")?;}material_metadata(w,v)?;}w.push("]")
        }
        Object(values)=>{
            w.push("{")?;for(i,(key,v))in values.iter().enumerate(){if i!=0{w.push(",")?;}w.text(key)?;w.push(":")?;material_metadata(w,v)?;}w.push("}")
        }
    }
}

/// Serialize validated passive metadata, reused for glTF material extras.
pub(crate) fn material_user_data_json(data:&std::collections::BTreeMap<String,crate::MaterialUserValue>)->Result<String,ThreeJsonError>{
    crate::MaterialOptions::validate_user_data(data).map_err(|_|Error::Invalid)?;
    let mut w=Writer::new();w.push("{")?;
    for(i,(key,value))in data.iter().enumerate(){if i!=0{w.push(",")?;}w.text(key)?;w.push(":")?;material_metadata(&mut w,value)?;}
    w.push("}")?;Ok(w.out)
}

/// Serialize an ordinary static material record in the accepted native JSON
/// subset. No texture records or references, no shader/backend evaluation.
/// Color fields are sRGB 24-bit hex in the file. The legacy double-sided flag
/// and modern side option are canonicalized to the one native side value.
/// Fields carried by the common Rust material data model are serialized even
/// when a particular native shader family does not use them.
pub(crate) fn material_record(uuid:&str,m:&MeshStandardMaterial)->Result<String,ThreeJsonError>{
    check_uuid(uuid)?;
    if m.maps.has_any(){return Err(Error::UnsupportedFeature("material texture references"))}
    if !m.options.clipping_planes.is_empty(){return Err(Error::UnsupportedFeature("material clipping planes"))}
    if [m.roughness,m.metalness,m.opacity,m.clearcoat,m.clearcoat_roughness,m.options.alpha_test,m.ao_map_intensity]
        .into_iter().any(|x|!x.is_finite()||!(0.0..=1.0).contains(&x)){return Err(Error::Invalid)}
    m.physical.validate().map_err(|_|Error::Invalid)?;
    use MaterialModel as M;
    let authored_physical=m.physical!=crate::PhysicalParameters::default()||m.clearcoat!=0.0||m.clearcoat_roughness!=0.0;
    if authored_physical&&!matches!(&m.model,M::Standard|M::Physical){return Err(Error::UnsupportedFeature("physical material state on nonphysical model"));}
    let kind=match &m.model{
        M::Standard if authored_physical=>"MeshPhysicalMaterial",
        M::Standard=>"MeshStandardMaterial",M::Physical=>"MeshPhysicalMaterial",M::Basic=>"MeshBasicMaterial",
        M::Lambert=>"MeshLambertMaterial",M::Phong{..}=>"MeshPhongMaterial",
        M::Toon{steps:3}=>"MeshToonMaterial",M::Toon{..}=>return Err(Error::UnsupportedFeature("non-default toon steps")),
        M::Normal=>"MeshNormalMaterial",M::Depth{..}=>"MeshDepthMaterial",M::Distance{..}=>"MeshDistanceMaterial",M::Matcap=>"MeshMatcapMaterial",
        M::LineBasic{..}=>"LineBasicMaterial",M::LineDashed{..}=>"LineDashedMaterial",
        M::Points{..}=>"PointsMaterial",M::Sprite{..}=>"SpriteMaterial",M::Shadow=>"ShadowMaterial",
        M::Shader(_)=>"ShaderMaterial",M::RawShader(_)=>"RawShaderMaterial",
    };
    let o=&m.options;let p=&m.physical;
    crate::MaterialOptions::validate_user_data(&o.user_data).map_err(|_|Error::Invalid)?;
    let side=match (m.double_sided,o.side){
        (true,crate::MaterialSide::Back)=>return Err(Error::Invalid),
        (true,_)|(_,crate::MaterialSide::Double)=>2,
        (_,crate::MaterialSide::Front)=>0,(_,crate::MaterialSide::Back)=>1,
    };
    let mut w=Writer::new();
    w.push("{\"metadata\":{\"version\":4.7,\"type\":\"Material\",\"generator\":\"lutinrs-three\"}")?;
    w.s("uuid",uuid)?;w.s("type",kind)?;
    if !m.name.is_empty(){w.s("name",&m.name)?;}
    w.color("color",m.color)?;w.color("emissive",m.emissive)?;
    w.f("roughness",m.roughness)?;w.f("metalness",m.metalness)?;
    w.f("emissiveIntensity",m.emissive_intensity)?;w.f("opacity",m.opacity)?;
    w.b("transparent",m.transparent)?;w.b("vertexColors",m.vertex_colors)?;
    w.b("flatShading",m.flat_shading)?;w.i("side",side)?;
    w.f("clearcoat",m.clearcoat)?;w.f("clearcoatRoughness",m.clearcoat_roughness)?;
    w.floats("normalScale",&[m.normal_scale.x,m.normal_scale.y])?;
    w.floats("clearcoatNormalScale",&[m.clearcoat_normal_scale.x,m.clearcoat_normal_scale.y])?;
    w.f("aoMapIntensity",m.ao_map_intensity)?;
    if m.light_map_intensity<0.0||m.env_map_intensity<0.0{return Err(Error::Invalid);}
    w.f("lightMapIntensity",m.light_map_intensity)?;w.f("envMapIntensity",m.env_map_intensity)?;
    w.f("bumpScale",m.bump_scale)?;w.f("displacementScale",m.displacement_scale)?;w.f("displacementBias",m.displacement_bias)?;
    w.i("normalMapType",match m.normal_map_type{crate::NormalMapType::TangentSpace=>0,crate::NormalMapType::ObjectSpace=>1})?;
    let r=m.env_map_rotation;let order=match r.order{crate::EulerOrder::XYZ=>"XYZ",crate::EulerOrder::XZY=>"XZY",crate::EulerOrder::YXZ=>"YXZ",crate::EulerOrder::YZX=>"YZX",crate::EulerOrder::ZXY=>"ZXY",crate::EulerOrder::ZYX=>"ZYX"};
    w.field("envMapRotation")?;w.push("[")?;w.number(f64::from(r.angles.x))?;w.push(",")?;w.number(f64::from(r.angles.y))?;w.push(",")?;w.number(f64::from(r.angles.z))?;w.push(",")?;w.text(order)?;w.push("]")?;
    w.s("wireframeLinecap",match o.wireframe_linecap{crate::WireframeCap::Butt=>"butt",crate::WireframeCap::Round=>"round",crate::WireframeCap::Square=>"square"})?;
    w.s("wireframeLinejoin",match o.wireframe_linejoin{crate::WireframeJoin::Round=>"round",crate::WireframeJoin::Bevel=>"bevel",crate::WireframeJoin::Miter=>"miter"})?;
    w.f("ior",p.ior)?;
    if kind=="MeshPhysicalMaterial"{
        if p.ior>7.0/3.0{return Err(Error::UnsupportedFeature("IOR outside native Three reflectivity range"));}
        w.f("reflectivity",p.reflectivity().map_err(|_|Error::Invalid)?)?;
    }
    w.f("transmission",p.transmission)?;w.f("thickness",p.thickness)?;
    // Positive infinity is the documented default for attenuation distance
    // and is represented by absence, not an invalid JSON infinity number.
    if p.attenuation_distance.is_finite(){w.f("attenuationDistance",p.attenuation_distance)?;}
    w.color("attenuationColor",p.attenuation_color)?;w.f("sheen",p.sheen)?;
    w.color("sheenColor",p.sheen_color)?;w.f("sheenRoughness",p.sheen_roughness)?;
    w.f("iridescence",p.iridescence)?;w.f("iridescenceIOR",p.iridescence_ior)?;
    w.f("iridescenceThicknessMinimum",p.iridescence_thickness_range[0])?;w.f("iridescenceThicknessMaximum",p.iridescence_thickness_range[1])?;
    w.f("anisotropy",p.anisotropy)?;w.f("anisotropyRotation",p.anisotropy_rotation)?;
    w.f("specularIntensity",p.specular_intensity)?;w.color("specularColor",p.specular_color)?;w.f("dispersion",p.dispersion)?;w.f("diffuseRoughness",p.diffuse_roughness)?;w.f("retroreflectivity",p.retroreflectivity)?;
    use crate::{Blending as B,BlendEquation as E};
    w.i("blending",match o.blending{B::None=>0,B::Normal=>1,B::Additive=>2,B::Subtractive=>3,B::Multiply=>4,B::Custom=>5})?;
    w.i("blendSrc",blend_factor(o.blend_src))?;w.i("blendDst",blend_factor(o.blend_dst))?;
    let blend_equation=|equation|match equation{E::Add=>100,E::Subtract=>101,E::ReverseSubtract=>102,E::Min=>103,E::Max=>104};
    w.i("blendEquation",blend_equation(o.blend_equation))?;
    for (key,value) in [("blendSrcAlpha",o.blend_src_alpha.map(blend_factor)),("blendDstAlpha",o.blend_dst_alpha.map(blend_factor)),("blendEquationAlpha",o.blend_equation_alpha.map(blend_equation))]{
        if let Some(v)=value{w.i(key,v)?;}else{w.field(key)?;w.push("null")?;}
    }
    w.color("blendColor",o.blend_color)?;w.f("blendAlpha",o.blend_alpha)?;
    if let Some(side)=o.shadow_side{
        w.i("shadowSide",match side{crate::MaterialSide::Front=>0,crate::MaterialSide::Back=>1,crate::MaterialSide::Double=>2})?;
    }else{w.field("shadowSide")?;w.push("null")?;}
    w.b("allowOverride",o.allow_override)?;
    // Native precision metadata extension; r188 stores the property but
    // its Material.toJSON does not persist it.
    if let Some(precision)=o.precision{
        w.s("precision",match precision{crate::ShaderPrecision::Low=>"lowp",crate::ShaderPrecision::Medium=>"mediump",crate::ShaderPrecision::High=>"highp"})?;
    }
    if !o.user_data.is_empty(){
        w.field("userData")?;w.push("{")?;
        for(i,(key,value))in o.user_data.iter().enumerate(){if i!=0{w.push(",")?;}w.text(key)?;w.push(":")?;material_metadata(&mut w,value)?;}
        w.push("}")?;
    }
    w.i("depthFunc",depth_func(o.depth_func))?;
    for(key,val)in [
        ("depthTest",o.depth_test),("depthWrite",o.depth_write),("colorWrite",o.color_write),("visible",o.visible),
        ("fog",o.fog),("toneMapped",o.tone_mapped),("alphaHash",o.alpha_hash),("premultipliedAlpha",o.premultiplied_alpha),("alphaToCoverage",o.alpha_to_coverage),("forceSinglePass",o.force_single_pass),
        ("wireframe",o.wireframe),("dithering",o.dithering),("polygonOffset",o.polygon_offset),
        ("stencilWrite",o.stencil_write),("clipIntersection",o.clip_intersection),("clipShadows",o.clip_shadows),
    ]{w.b(key,val)?;}
    for(key,val)in [("alphaTest",o.alpha_test),("wireframeLinewidth",o.wireframe_linewidth),("polygonOffsetFactor",o.polygon_offset_factor),("polygonOffsetUnits",o.polygon_offset_units)]{w.f(key,val)?;}
    w.i("stencilFunc",stencil_func(o.stencil_func))?;w.i("stencilRef",o.stencil_ref)?;
    w.i("stencilWriteMask",o.stencil_write_mask)?;w.i("stencilFuncMask",o.stencil_func_mask)?;
    w.i("stencilFail",stencil_op(o.stencil_fail))?;w.i("stencilZFail",stencil_op(o.stencil_z_fail))?;
    w.i("stencilZPass",stencil_op(o.stencil_z_pass))?;
    match &m.model{
        M::Phong{specular,shininess}=>{w.color("specular",*specular)?;w.f("shininess",*shininess)?;}
        M::Depth{packing}=>{
            use crate::DepthPacking::*;
            w.i("depthPacking",match packing{Basic=>3200,Rgba=>3201,Rgb=>3202,Rg=>3203})?;
        }
        M::Distance{reference,near,far}=>{
            w.floats("referencePosition",&reference.to_array())?;w.f("nearDistance",*near)?;w.f("farDistance",*far)?;
        }
        M::LineBasic{linewidth}=>w.f("linewidth",*linewidth)?,
        M::LineDashed{linewidth,scale,dash_size,gap_size}=>{
            w.f("linewidth",*linewidth)?;w.f("scale",*scale)?;w.f("dashSize",*dash_size)?;w.f("gapSize",*gap_size)?;
        }
        M::Points{size,size_attenuation}=>{w.f("size",*size)?;w.b("sizeAttenuation",*size_attenuation)?;}
        M::Sprite{rotation,size_attenuation}=>{w.f("rotation",*rotation)?;w.b("sizeAttenuation",*size_attenuation)?;}
        M::Shader(p)|M::RawShader(p)=>shader_record(&mut w,p)?,
        _=>{}
    }
    w.push("}")?;Ok(w.out)
}
