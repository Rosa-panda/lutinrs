//! Native Three.js-compatible static object JSON export, bounded local data.
//! See pinned r188 Object3D.toJSON and BufferGeometry/Material serializers.
use crate::{AttributeError,BufferAttribute,BufferGeometryData,Color,GeometryError,MeshStandardMaterial,Node,Object3D,Scene,Vector3};
use std::{collections::{BTreeMap,BTreeSet,HashMap},fmt,sync::Arc};

const MAX_BYTES:usize=64*1024*1024;
const MAX_JSON_VALUES:usize=1_000_000;
const MAX_RECORDS:usize=100_000;
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum ThreeJsonError{Invalid,TooLarge,UnsupportedFeature(&'static str),Geometry(GeometryError),Attribute(AttributeError)}
impl fmt::Display for ThreeJsonError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"Three JSON export: {self:?}")}}
impl std::error::Error for ThreeJsonError{}
impl From<GeometryError> for ThreeJsonError{fn from(e:GeometryError)->Self{Self::Geometry(e)}}
impl From<AttributeError> for ThreeJsonError{fn from(e:AttributeError)->Self{Self::Attribute(e)}}
pub(crate) fn quote(text:&str)->String{
    let mut out=String::with_capacity(text.len()+2);out.push('"');
    for c in text.chars(){match c{
        '"' =>out.push_str("\\\""),'\\'=>out.push_str("\\\\"),'\n'=>out.push_str("\\n"),'\r'=>out.push_str("\\r"),'\t'=>out.push_str("\\t"),
        c if c<'\u{20}'=>{use std::fmt::Write;let _=write!(out,"\\u{:04x}",c as u32);},c=>out.push(c),
    }}out.push('"');out
}
fn nums(v:&[f32])->Result<String,ThreeJsonError>{
    if v.iter().any(|x|!x.is_finite()){return Err(ThreeJsonError::Invalid);}
    Ok(format!("[{}]",v.iter().map(ToString::to_string).collect::<Vec<_>>().join(",")))
}
fn color(c:Color)->Result<u32,ThreeJsonError>{
    if c.to_array().iter().any(|v|!(0.0..=1.0).contains(v)){return Err(ThreeJsonError::UnsupportedFeature("native JSON hex color outside linear unit interval"));}Ok(c.to_hex())
}
fn object_json(id:&str,kind:&str,o:&Object3D,extra:&str,children:&[String])->Result<String,ThreeJsonError>{
    if o.name.len()>4096||!o.up.is_finite()||o.user_data.len()>128||o.user_data.iter().any(|(k,v)|k.len()>4096||v.len()>4096){return Err(ThreeJsonError::TooLarge);}
    let matrix=o.local_matrix().map_err(|_|ThreeJsonError::Invalid)?.elements;
    if matrix[3]!=0.0||matrix[7]!=0.0||matrix[11]!=0.0||matrix[15]!=1.0{return Err(ThreeJsonError::Invalid);}
    let data=o.user_data.iter().map(|(k,v)|format!("{}:{}",quote(k),quote(v))).collect::<Vec<_>>().join(",");
    let pivot=if let Some(p)=o.pivot{format!(",\"pivot\":{}",nums(&p.to_array())?)}else{String::new()};
    let auto=o.pivot.is_some()&&o.matrix_auto_update;
    let descendants=if children.is_empty(){String::new()}else{format!(",\"children\":[{}]",children.join(","))};
    Ok(format!("{{\"uuid\":{},\"type\":{},\"name\":{},\"matrix\":{},\"matrixAutoUpdate\":{auto}{pivot},\"up\":{},\"visible\":{},\"layers\":{},\"castShadow\":{},\"receiveShadow\":{},\"renderOrder\":{},\"userData\":{{{data}}}{extra}{descendants}}}",
        quote(id),quote(kind),quote(&o.name),nums(&matrix)?,nums(&o.up.to_array())?,o.visible,o.layers.mask,o.cast_shadow,o.receive_shadow,o.render_order))
}
#[derive(Default)]
struct Writer<'a>{ids:usize,geometry:Vec<String>,materials:Vec<String>,json_bytes:usize,
    texture_ids:Option<&'a HashMap<usize,&'a str>>,reserved_ids:Option<&'a BTreeSet<String>>,
}
impl Writer<'_>{
    fn id(&mut self)->Result<String,ThreeJsonError>{
        self.ids=self.ids.checked_add(1).filter(|&n|n<=MAX_RECORDS).ok_or(ThreeJsonError::TooLarge)?;
        let id=format!("00000000-0000-4000-8000-{:012x}",self.ids);
        if self.reserved_ids.is_some_and(|ids|ids.contains(&id)){return Err(ThreeJsonError::Invalid);}
        Ok(id)
    }
    fn account(&mut self,n:usize)->Result<(),ThreeJsonError>{
        self.json_bytes=self.json_bytes.checked_add(n).filter(|&n|n<=MAX_BYTES).ok_or(ThreeJsonError::TooLarge)?;Ok(())
    }
    fn geometry(&mut self,g:&BufferGeometryData)->Result<String,ThreeJsonError>{
        let id=self.id()?;let record=crate::three_json_records::geometry_record(&id,g)?;self.account(record.len()+1)?;self.geometry.push(record);Ok(id)
    }
    fn material(&mut self,m:&MeshStandardMaterial)->Result<String,ThreeJsonError>{
        let id=self.id()?;
        let record=if let Some(ids)=self.texture_ids{m.to_three_json_record_with_texture_ids(&id,ids)?}
            else{crate::three_json_records::material_record(&id,m)?};
        self.account(record.len()+1)?;self.materials.push(record);Ok(id)
    }
    fn finish_object(&mut self,id:&str,kind:&str,o:&Object3D,extra:&str,children:&[String])->Result<String,ThreeJsonError>{
        // Descendants have already been counted. Account only this node's own
        // record overhead; final document length is checked again.
        let child_size=children.iter().try_fold(0usize,|n,c|n.checked_add(c.len())).ok_or(ThreeJsonError::TooLarge)?;
        let value=object_json(id,kind,o,extra,children)?;
        self.account(value.len().checked_sub(child_size).ok_or(ThreeJsonError::Invalid)?)?;Ok(value)
    }
    fn mesh(&mut self,id:&str,o:&Object3D,g:&BufferGeometryData,m:&[MeshStandardMaterial],morph:Option<(&[f32],&[String])>)->Result<String,ThreeJsonError>{
        if m.is_empty(){return Err(ThreeJsonError::Invalid);}
        let geometry=self.geometry(g)?;
        let material=if m.len()==1&&g.groups.is_empty(){quote(&self.material(&m[0])?)}else{
            let ids=m.iter().map(|v|self.material(v).map(|id|quote(&id))).collect::<Result<Vec<_>,_>>()?;
            format!("[{}]",ids.join(","))
        };
        let mut extra=format!(",\"geometry\":{},\"material\":{material}",quote(&geometry));
        if let Some((weights,names))=morph{
            if weights.len()!=g.morph_target_count()||names.len()!=weights.len(){return Err(ThreeJsonError::Invalid);}
            if !weights.is_empty(){
                if names.iter().any(|n|n.is_empty()||n.len()>4096)||names.iter().collect::<std::collections::BTreeSet<_>>().len()!=names.len(){return Err(ThreeJsonError::Invalid);}
                let dictionary=names.iter().enumerate().map(|(i,n)|format!("{}:{i}",quote(n))).collect::<Vec<_>>().join(",");
                extra.push_str(&format!(",\"morphTargetInfluences\":{},\"morphTargetDictionary\":{{{dictionary}}}",nums(weights)?));
            }
        }
        self.finish_object(id,"Mesh",o,&extra,&[])
    }
    fn primitive_data(points:&[Vector3],colors:&[Color],indices:Option<Vec<u32>>)->Result<BufferGeometryData,ThreeJsonError>{
        if points.len()>1_000_000||points.is_empty(){return Err(ThreeJsonError::TooLarge);}
        let mut data=BufferGeometryData::new();
        data.set_attribute("position",BufferAttribute::<f32>::new(points.iter().flat_map(|v|v.to_array()).collect(),3,false)?)?;
        if !colors.is_empty(){data.set_attribute("color",BufferAttribute::<f32>::new(colors.iter().flat_map(|v|v.to_array()).collect(),3,false)?)?;}
        data.set_index(indices)?;data.validate()?;Ok(data)
    }
    fn linear_data(points:&[Vector3],colors:&[Color],alpha:&[f32],uvs:&[crate::Vector2],indices:Option<Vec<u32>>)->Result<BufferGeometryData,ThreeJsonError>{
        if !colors.is_empty()&&colors.len()!=points.len()||!alpha.is_empty()&&alpha.len()!=points.len()||!uvs.is_empty()&&uvs.len()!=points.len(){return Err(ThreeJsonError::Invalid);}
        let mut data=Self::primitive_data(points,if alpha.is_empty(){colors}else{&[]},indices)?;
        if !alpha.is_empty(){
            let mut rgba=Vec::with_capacity(points.len()*4);
            for (i,&a) in alpha.iter().enumerate(){let [r,g,b]=colors.get(i).copied().unwrap_or(Color::WHITE).to_array();if !(0.0..=1.0).contains(&a){return Err(ThreeJsonError::Invalid);}rgba.extend([r,g,b,a]);}
            data.set_attribute("color",BufferAttribute::<f32>::new(rgba,4,false)?)?;
        }
        if !uvs.is_empty(){data.set_attribute("uv",BufferAttribute::<f32>::new(uvs.iter().flat_map(|v|v.to_array()).collect(),2,false)?)?;}
        data.validate()?;Ok(data)
    }
    fn line(&mut self,id:&str,line:&crate::LineObject,kind:&str)->Result<String,ThreeJsonError>{
        line.geometry.validate()?;line.validate_colors().map_err(|_|ThreeJsonError::Invalid)?;line.validate_uvs().map_err(|_|ThreeJsonError::Invalid)?;
        let index=if kind=="LineSegments"{line.geometry.indices.clone()}else{
            let mut order=Vec::new();for pair in line.geometry.indices.chunks_exact(2){
                if let Some(&previous)=order.last(){if previous!=pair[0]{return Err(ThreeJsonError::UnsupportedFeature("noncontiguous strip topology"));}}
                else{order.push(pair[0]);}order.push(pair[1]);
            }
            if kind=="LineLoop"{if order.first()!=order.last(){return Err(ThreeJsonError::Invalid);}let _=order.pop();}
            order
        };
        let g=Self::linear_data(&line.geometry.positions,&line.colors,&line.vertex_alpha,&line.uvs,Some(index))?;let geometry=self.geometry(&g)?;let material=self.material(&line.material)?;
        self.finish_object(id,kind,&line.object,&format!(",\"geometry\":{},\"material\":{}",quote(&geometry),quote(&material)),&[])
    }
    fn node(&mut self,node:&Node,depth:usize)->Result<String,ThreeJsonError>{
        if depth>=128{return Err(ThreeJsonError::TooLarge);}let id=self.id()?;
        match node{
            Node::Group(g)=>{let children=g.children.iter().map(|c|self.node(c,depth+1)).collect::<Result<Vec<_>,_>>()?;self.finish_object(&id,"Group",&g.object,"",&children)}
            Node::Mesh(m)=>self.mesh(&id,&m.object,&m.geometry.to_typed()?,std::slice::from_ref(&m.material),None),
            Node::Instanced(m)=>{
                if m.instances.len()>100_000{return Err(ThreeJsonError::TooLarge);}
                let geometry=self.geometry(&m.geometry.to_typed()?)?;let mut by_color=BTreeMap::<[u32;3],String>::new();
                let mut children=Vec::with_capacity(m.instances.len());
                for(i,instance)in m.instances.iter().enumerate(){
                    let color=m.get_color_at(i)?;
                    let key=color.to_array().map(f32::to_bits);
                    let material=if let Some(id)=by_color.get(&key){id.clone()}else{
                        let mut material=m.material.clone();material.color=Color::linear(material.color.r*color.r,material.color.g*color.g,material.color.b*color.b);
                        let id=self.material(&material)?;by_color.insert(key,id.clone());id
                    };
                    let child=self.id()?;let mut object=instance.clone();object.layers=m.layers;object.cast_shadow=m.cast_shadow||instance.cast_shadow;object.receive_shadow=m.receive_shadow||instance.receive_shadow;
                    children.push(self.finish_object(&child,"Mesh",&object,&format!(",\"geometry\":{},\"material\":{}",quote(&geometry),quote(&material)),&[])?);
                }
                self.finish_object(&id,"Group",&m.object,"",&children)
            }
            Node::Camera(camera)=>{
                let mut object=camera.camera().object.clone();object.up=camera.camera().up;
                if camera.camera().clip_space!=crate::ClipSpace::OpenGl||camera.camera().reversed_depth{return Err(ThreeJsonError::UnsupportedFeature("nonstandard native JSON camera clip convention"));}
                let view=|view:Option<crate::ViewOffset>|->Result<String,ThreeJsonError>{
                    let Some(v)=view else{return Ok(String::new());};v.validate().map_err(|_|ThreeJsonError::Invalid)?;
                    Ok(format!(",\"view\":{{\"enabled\":true,\"fullWidth\":{},\"fullHeight\":{},\"offsetX\":{},\"offsetY\":{},\"width\":{},\"height\":{}}}",v.full_width,v.full_height,v.offset_x,v.offset_y,v.width,v.height))
                };
                match camera.as_ref(){
                    crate::CameraNode::Perspective(c)=>{
                        let values=[c.fov,c.aspect,c.near,c.far,c.zoom,c.focus,c.film_gauge,c.film_offset];if values.iter().any(|v|!v.is_finite()){return Err(ThreeJsonError::Invalid);}
                        let extra=format!(",\"fov\":{},\"aspect\":{},\"near\":{},\"far\":{},\"zoom\":{},\"focus\":{},\"filmGauge\":{},\"filmOffset\":{}{}",c.fov,c.aspect,c.near,c.far,c.zoom,c.focus,c.film_gauge,c.film_offset,view(c.view)?);
                        self.finish_object(&id,"PerspectiveCamera",&object,&extra,&[])
                    }
                    crate::CameraNode::Orthographic(c)=>{
                        let values=[c.left,c.right,c.top,c.bottom,c.near,c.far,c.zoom];if values.iter().any(|v|!v.is_finite()){return Err(ThreeJsonError::Invalid);}
                        let extra=format!(",\"left\":{},\"right\":{},\"top\":{},\"bottom\":{},\"near\":{},\"far\":{},\"zoom\":{}{}",c.left,c.right,c.top,c.bottom,c.near,c.far,c.zoom,view(c.view)?);
                        self.finish_object(&id,"OrthographicCamera",&object,&extra,&[])
                    }
                }
            }
            Node::Light(l)=>{
                l.validate_spot_projection().map_err(|_|ThreeJsonError::Invalid)?;
                // r188 deprecated LightProbe is retained in static scene
                // documents as 9 RGB coefficients, independent of rendering.
                if l.kind==crate::LightKind::Probe{
                    if !l.intensity.is_finite()||l.intensity<0.0{return Err(ThreeJsonError::Invalid);}
                    if l.shadow_parameters!=crate::ShadowParameters::default()||l.shadow_camera.is_some(){return Err(ThreeJsonError::UnsupportedFeature("light probe shadow record"));}
                    let sh=l.harmonics.ok_or(ThreeJsonError::Invalid)?;
                    let values:[f32;27]=std::array::from_fn(|i|sh.coefficients[i/3].to_array()[i%3]);
                    let extra=format!(",\"color\":{},\"intensity\":{},\"sh\":{}",color(l.color)?,l.intensity,nums(&values)?);
                    return self.finish_object(&id,"LightProbe",&l.object,&extra,&[]);
                }
                if l.spot_map.is_some()||l.ies_map.is_some()||l.spot_projection!=crate::SpotProjection::Cone{return Err(ThreeJsonError::UnsupportedFeature("projected/IES spot light native JSON texture resources"));}
                let kind=match l.kind{crate::LightKind::Ambient=>"AmbientLight",crate::LightKind::Directional=>"DirectionalLight",crate::LightKind::Hemisphere=>"HemisphereLight",crate::LightKind::Point=>"PointLight",crate::LightKind::Spot=>"SpotLight",crate::LightKind::RectArea=>"RectAreaLight",_=>return Err(ThreeJsonError::UnsupportedFeature("native JSON custom light"))};
                if [l.intensity,l.distance,l.decay,l.angle,l.penumbra,l.area_size.x,l.area_size.y].iter().any(|v|!v.is_finite()){return Err(ThreeJsonError::Invalid);}
                let mut o=l.object.clone();o.cast_shadow=l.cast_shadow;
                let mut extra=format!(",\"color\":{},\"intensity\":{},\"groundColor\":{},\"distance\":{},\"decay\":{},\"angle\":{},\"penumbra\":{},\"width\":{},\"height\":{}",color(l.color)?,l.intensity,color(l.ground_color)?,l.distance,l.decay,l.angle,l.penumbra,l.area_size.x,l.area_size.y);
                if l.shadow_parameters!=crate::ShadowParameters::default()||l.shadow_camera.is_some()||l.spot_focus!=1.0||l.spot_aspect.is_some(){
                    if !matches!(l.kind,crate::LightKind::Directional|crate::LightKind::Spot|crate::LightKind::Point){return Err(ThreeJsonError::UnsupportedFeature("shadow record for nonshadow light"));}
                    let p=l.shadow_parameters;
                    let mut shadow=format!("{{\"intensity\":{},\"bias\":{},\"normalBias\":{},\"radius\":{},\"mapSize\":[{},{}],\"blurSamples\":{},\"mapType\":{},\"autoUpdate\":{}",p.intensity,p.bias,p.normal_bias,p.radius,p.map_size[0],p.map_size[1],p.blur_samples,p.map_type.three_id(),p.auto_update);
                    if l.kind==crate::LightKind::Spot{
                        shadow.push_str(&format!(",\"focus\":{}",l.spot_focus));
                        if let Some(aspect)=l.spot_aspect{shadow.push_str(&format!(",\"aspect\":{aspect}"));}
                    }
                    if let Some(camera)=&l.shadow_camera{let record=self.node(&Node::Camera(camera.clone()),depth+1)?;shadow.push_str(&format!(",\"camera\":{record}"));}
                    shadow.push('}');extra.push_str(&format!(",\"shadow\":{shadow}"));
                }
                if matches!(l.kind,crate::LightKind::Directional|crate::LightKind::Spot){
                    let target_id=self.id()?;let mut target=Object3D::new();target.position=l.target;
                    extra.push_str(&format!(",\"target\":{}",quote(&target_id)));
                    let light=self.finish_object(&id,kind,&o,&extra,&[])?;let target=self.finish_object(&target_id,"Object3D",&target,"",&[])?;
                    let group=self.id()?;self.finish_object(&group,"Group",&Object3D::new(),"",&[light,target])
                }else{self.finish_object(&id,kind,&o,&extra,&[])}
            }
            Node::Additional(a)=>match a.as_ref(){
                crate::AdditionalObject::Lod(lod)=>{
                    if lod.levels.len()!=lod.children.len()||lod.levels.len()>4096{return Err(ThreeJsonError::Invalid);}
                    if lod.levels.iter().any(|l|!l.distance.is_finite()||l.distance<0.0||!(0.0..=1.0).contains(&l.hysteresis))||
                        lod.levels.windows(2).any(|l|l[0].distance>l[1].distance){return Err(ThreeJsonError::Invalid);}
                    let mut children=Vec::with_capacity(lod.children.len());let mut records=Vec::with_capacity(lod.levels.len());
                    for (node,level) in lod.children.iter().zip(&lod.levels){
                        let child=self.node(node,depth+1)?;
                        // All generated object records begin with their actual
                        // root UUID. A child may expand into an authored Group
                        // (e.g. light target), so use the emitted root, not a
                        // guessed writer counter or the original node address.
                        let suffix=child.strip_prefix("{\"uuid\":\"").ok_or(ThreeJsonError::Invalid)?;
                        let (uuid,_)=suffix.split_once('"').ok_or(ThreeJsonError::Invalid)?;
                        if uuid.len()!=36{return Err(ThreeJsonError::Invalid);}
                        records.push(format!("{{\"object\":{},\"distance\":{},\"hysteresis\":{}}}",quote(uuid),level.distance,level.hysteresis));
                        children.push(child);
                    }
                    let extra=format!(",\"autoUpdate\":{},\"transition\":{},\"levels\":[{}]",lod.auto_update,lod.transition,records.join(","));
                    self.finish_object(&id,"LOD",&lod.object,&extra,&children)
                }
                crate::AdditionalObject::TypedInstanced(batch)=>{
                    if batch.instances.len()>100_000||batch.materials.is_empty()||batch.materials.len()>4096{return Err(ThreeJsonError::TooLarge);}
                    if batch.geometry.groups.iter().any(|g|g.material_index>=batch.materials.len()){return Err(ThreeJsonError::Invalid);}
                    let grouped;let data=if batch.materials.len()>1&&batch.geometry.groups.is_empty(){
                        let mut g=(*batch.geometry).clone();let count=g.index.as_ref().map_or(g.vertex_count()?,Vec::len);g.add_group(0,count,0)?;grouped=g;&grouped
                    }else{batch.geometry.as_ref()};
                    let geometry=self.geometry(data)?;
                    let targets=data.morph_target_count();let names=&batch.morph_target_names;
                    if names.len()!=targets||names.iter().any(|n|n.is_empty()||n.len()>4096)||names.iter().collect::<std::collections::BTreeSet<_>>().len()!=targets{return Err(ThreeJsonError::Invalid);}
                    let dictionary=names.iter().enumerate().map(|(i,n)|format!("{}:{i}",quote(n))).collect::<Vec<_>>().join(",");
                    let mut material_ids=BTreeMap::<[u32;3],String>::new();let mut children=Vec::new();
                    for (i,instance) in batch.instances.iter().enumerate(){
                        let tint=batch.get_color_at(i).map_err(|_|ThreeJsonError::Invalid)?;let key=tint.to_array().map(f32::to_bits);
                        let material=if let Some(v)=material_ids.get(&key){v.clone()}else{
                            let mut ids=Vec::with_capacity(batch.materials.len());
                            for source in &batch.materials{let mut m=source.clone();m.color=Color::linear(m.color.r*tint.r,m.color.g*tint.g,m.color.b*tint.b);ids.push(quote(&self.material(&m)?));}
                            let value=if ids.len()==1&&data.groups.is_empty(){ids.pop().ok_or(ThreeJsonError::Invalid)?}else{format!("[{}]",ids.join(","))};
                            material_ids.insert(key,value.clone());value
                        };
                        let mut extra=format!(",\"geometry\":{},\"material\":{material}",quote(&geometry));
                        if targets>0{let weights=batch.get_morph_at(i).map_err(|_|ThreeJsonError::Invalid)?;extra.push_str(&format!(",\"morphTargetInfluences\":{},\"morphTargetDictionary\":{{{dictionary}}}",nums(&weights)?));}
                        let mut o=instance.clone();o.layers=batch.layers;o.cast_shadow|=batch.cast_shadow;o.receive_shadow|=batch.receive_shadow;
                        let child=self.id()?;children.push(self.finish_object(&child,"Mesh",&o,&extra,&[])?);
                    }
                    self.finish_object(&id,"Group",&batch.object,"",&children)
                },
                crate::AdditionalObject::TypedMesh(m)=>{
                    let mut data=m.geometry.clone();
                    if m.materials.len()>1&&data.groups.is_empty(){
                        let count=data.index.as_ref().map_or(data.vertex_count()?,Vec::len);
                        data.add_group(0,count,0)?;
                    }
                    self.mesh(&id,&m.object,&data,&m.materials,Some((&m.morph_weights,&m.morph_target_names)))
                }
                crate::AdditionalObject::MultiMesh(m)=>{
                    let mut geometry=crate::BufferGeometry::new();
                    let mut groups=Vec::new();let mut materials=Vec::new();
                    for p in &m.primitives{
                        let start=geometry.indices.len();if geometry.positions.is_empty(){geometry=p.geometry.clone();}else{geometry.merge(&p.geometry)?;}
                        groups.push(crate::GeometryGroup{start,count:p.geometry.indices.len(),material_index:materials.len()});materials.push(p.material.clone());
                    }
                    let mut data=geometry.to_typed()?;data.groups=groups;data.validate()?;
                    self.mesh(&id,&m.object,&data,&materials,None)
                }
                crate::AdditionalObject::Batched(batch)=>{
                    let mut geometry_ids=BTreeMap::<usize,String>::new();let mut material_ids=BTreeMap::<[u32;3],String>::new();let mut children=Vec::new();
                    for instance in batch.instances.iter().flatten(){
                        if !instance.color.is_finite(){return Err(ThreeJsonError::Invalid);}
                        let geometry=if let Some(id)=geometry_ids.get(&instance.geometry_id){id.clone()}else{
                            let g=batch.geometries.get(instance.geometry_id).and_then(Option::as_ref).ok_or(ThreeJsonError::Invalid)?;
                            let id=self.geometry(&g.to_typed()?)?;geometry_ids.insert(instance.geometry_id,id.clone());id
                        };
                        let key=instance.color.to_array().map(f32::to_bits);
                        let material=if let Some(id)=material_ids.get(&key){id.clone()}else{
                            let mut mat=batch.material.clone();mat.color=Color::linear(mat.color.r*instance.color.r,mat.color.g*instance.color.g,mat.color.b*instance.color.b);
                            let id=self.material(&mat)?;material_ids.insert(key,id.clone());id
                        };
                        let mut o=instance.object.clone();o.layers=batch.layers;o.cast_shadow=batch.cast_shadow||o.cast_shadow;o.receive_shadow=batch.receive_shadow||o.receive_shadow;
                        let child=self.id()?;children.push(self.finish_object(&child,"Mesh",&o,&format!(",\"geometry\":{},\"material\":{}",quote(&geometry),quote(&material)),&[])?);
                    }
                    self.finish_object(&id,"Group",&batch.object,"",&children)
                }
                crate::AdditionalObject::Line(l)=>self.line(&id,l,"Line"),
                crate::AdditionalObject::LineLoop(l)=>self.line(&id,l,"LineLoop"),
                crate::AdditionalObject::LineSegments(l)=>self.line(&id,l,"LineSegments"),
                crate::AdditionalObject::Points(p)=>{
                    p.geometry.validate().map_err(|_|ThreeJsonError::Invalid)?;p.validate_vertex_alpha().map_err(|_|ThreeJsonError::Invalid)?;p.validate_uvs().map_err(|_|ThreeJsonError::Invalid)?;
                    let data=Self::linear_data(&p.geometry.positions,&p.geometry.colors,&p.vertex_alpha,&p.uvs,None)?;
                    let geometry=self.geometry(&data)?;let material=self.material(&p.material)?;
                    self.finish_object(&id,"Points",&p.object,&format!(",\"geometry\":{},\"material\":{}",quote(&geometry),quote(&material)),&[])
                }
                crate::AdditionalObject::Sprite(sprite)=>{
                    let material=self.material(&sprite.material)?;
                    self.finish_object(&id,"Sprite",&sprite.object,&format!(",\"center\":{},\"material\":{}",nums(&sprite.center.to_array())?,quote(&material)),&[])
                }
                _=>Err(ThreeJsonError::UnsupportedFeature("native JSON additional object variant")),
            }
        }
    }
}
/// Serialize ordinary static scene and resource records to native Three.js JSON.
/// No implicit filesystem/network, no animation, shader execution or camera
/// capture. Unsupported texture/graph/precision semantics return errors.
pub fn export_three_json(scene:&Scene)->Result<String,ThreeJsonError>{
    export_three_json_internal(scene,None,None,None)
}

/// Export a supported static Scene and explicit local texture/source resource
/// tables as a single ordinary Three JSON document. This extends only static
/// material map references plus ordinary background/environment texture
/// UUIDs; supported existing finite Scene metadata is preserved. Resource IDs must be distinct from each other and generated
/// object/geometry/material UUIDs. No URL resolution or renderer evaluation.
///
/// TextureAssetRecord's passive userData remains available in the standalone
/// asset library; the existing ObjectLoader scene entry does not accept it,
/// so this compatible scene output rejects nonempty texture metadata options.
pub fn export_three_json_with_resources(
    scene:&Scene,sources:&BTreeMap<String,Arc<crate::Source>>,
    textures:&BTreeMap<String,Arc<crate::Texture>>,options:&crate::LocalAssetExportOptions<'_>,
)->Result<String,ThreeJsonError>{
    if options.metadata.is_some()||!options.texture_user_data.is_empty(){
        return Err(ThreeJsonError::UnsupportedFeature("standalone resource metadata in scene JSON"));
    }
    let mut reserved=BTreeSet::new();
    for id in sources.keys().chain(textures.keys()){
        if !reserved.insert(id.clone()){return Err(ThreeJsonError::Invalid);}
    }
    let texture_ids=crate::material_texture_record::registered_texture_ids(textures)?;
    // The existing native library serializer's explicit source/texture
    // tables are reused with no material records; the Scene writer creates
    // its own material UUIDs below. Its deterministic resource-only object
    // has exactly these images/textures fields and an empty materials tail.
    let empty_materials=BTreeMap::<String,Arc<MeshStandardMaterial>>::new();
    let assets=crate::LocalAssetLibrary::export_native(sources,textures,&empty_materials,options)?;
    let fields=assets.strip_prefix('{').and_then(|s|s.strip_suffix(",\"materials\":[]}")).ok_or(ThreeJsonError::Invalid)?;
    export_three_json_internal(scene,Some(&texture_ids),Some(&reserved),Some(fields))
}
/// Export a static scene referencing an already parsed local asset library.
/// Geometry and owned material records are emitted normally; texture
/// references resolve to the supplied library's registered Arc identities
/// without embedding images/textures or encoding their pixels again.
/// The result is not a self-contained Three JSON document. Pair with
/// ObjectLoader::parse_with_asset_library using the same UUID library.
/// A coincident generated UUID or ambiguous registration is rejected.
pub fn export_three_json_with_asset_library(scene:&Scene,library:&crate::LocalAssetLibrary)->Result<String,ThreeJsonError>{
    let mut reserved=BTreeSet::new();
    for id in library.image_ids().iter().chain(library.texture_ids()).chain(library.material_ids()){
        if !reserved.insert(id.clone()){return Err(ThreeJsonError::Invalid);}
    }
    let texture_ids=crate::material_texture_record::registered_texture_ids(library.texture_table())?;
    export_three_json_internal(scene,Some(&texture_ids),Some(&reserved),None)
}

fn export_three_json_internal<'a>(
    scene:&Scene,texture_ids:Option<&'a HashMap<usize,&'a str>>,reserved_ids:Option<&'a BTreeSet<String>>,resource_fields:Option<&str>,
)->Result<String,ThreeJsonError>{
    if scene.ambient_occlusion.is_some()||scene.override_material.is_some()
        ||(texture_ids.is_none()&&(scene.environment.is_some()||scene.background_texture.is_some()))
        ||(scene.background.is_some()&&scene.background_texture.is_some()){
        return Err(ThreeJsonError::UnsupportedFeature("native JSON advanced scene state"));
    }
    if !scene.background_rotation.is_finite()||!scene.environment_rotation.is_finite()
        ||!(0.0..=1.0).contains(&scene.background_blurriness)
        ||!scene.background_intensity.is_finite()||scene.background_intensity<0.0
        ||!scene.environment_intensity.is_finite()||scene.environment_intensity<0.0{
        return Err(ThreeJsonError::Invalid);
    }
    let mut writer=Writer{texture_ids,reserved_ids,..Default::default()};
    if let Some(fields)=resource_fields{writer.account(fields.len().checked_add(1).ok_or(ThreeJsonError::TooLarge)?)?;}
    let root=writer.id()?;let mut extra=String::new();
    if let Some(c)=scene.background{extra.push_str(&format!(",\"background\":{}",color(c)?));}
    else if let Some(background)=&scene.background_texture{
        let ids=texture_ids.ok_or(ThreeJsonError::UnsupportedFeature("scene background texture not registered"))?;
        let id=ids.get(&(Arc::as_ptr(background)as usize)).ok_or(ThreeJsonError::UnsupportedFeature("scene background texture not registered"))?;
        extra.push_str(&format!(",\"background\":{}",quote(id)));
    }
    if let Some(environment)=&scene.environment{
        let ids=texture_ids.ok_or(ThreeJsonError::UnsupportedFeature("scene environment texture not registered"))?;
        let id=ids.get(&(Arc::as_ptr(environment)as usize)).ok_or(ThreeJsonError::UnsupportedFeature("scene environment texture not registered"))?;
        extra.push_str(&format!(",\"environment\":{}",quote(id)));
    }
    // Omit defaults to preserve previous document output; the paired loader
    // supplies the Scene defaults. Native Scene represents XYZ Euler order.
    if scene.background_blurriness!=0.0{extra.push_str(&format!(",\"backgroundBlurriness\":{}",scene.background_blurriness));}
    if scene.background_intensity!=1.0{extra.push_str(&format!(",\"backgroundIntensity\":{}",scene.background_intensity));}
    if scene.environment_intensity!=1.0{extra.push_str(&format!(",\"environmentIntensity\":{}",scene.environment_intensity));}
    for (key,rotation) in [("backgroundRotation",scene.background_rotation),("environmentRotation",scene.environment_rotation)]{
        if rotation!=crate::Euler::default(){extra.push_str(&format!(",\"{key}\":[{},{},{},\"XYZ\"]",rotation.x,rotation.y,rotation.z));}
    }
    if let Some(fog)=scene.fog{
        fog.factor(0.0).map_err(|_|ThreeJsonError::Invalid)?;
        extra.push_str(&match fog{
            crate::FogMode::Linear(f)=>format!(",\"fog\":{{\"type\":\"Fog\",\"color\":{},\"near\":{},\"far\":{}}}",color(f.color)?,f.near,f.far),
            crate::FogMode::Exponential(f)=>format!(",\"fog\":{{\"type\":\"FogExp2\",\"color\":{},\"density\":{}}}",color(f.color)?,f.density),
        });
    }
    let children=scene.children.iter().map(|c|writer.node(c,0)).collect::<Result<Vec<_>,_>>()?;
    let object=writer.finish_object(&root,"Scene",&Object3D::new(),&extra,&children)?;
    let mut json=format!("{{\"metadata\":{{\"version\":4.7,\"type\":\"Object\",\"generator\":\"lutinrs-three\"}},\"geometries\":[{}],\"materials\":[{}]",writer.geometry.join(","),writer.materials.join(","));
    if let Some(fields)=resource_fields{json.push(',');json.push_str(fields);}
    json.push_str(&format!(",\"object\":{object}}}"));
    // Delimiters inside strings may overcount, which is deliberately safe.
    // Keep emitted whole documents within the native JSON reader's value cap.
    if json.len()>MAX_BYTES||json.bytes().filter(|&b|matches!(b,b','|b'['|b'{')).count()>=MAX_JSON_VALUES{return Err(ThreeJsonError::TooLarge);}Ok(json)
}

impl Scene{
    #[doc(alias="toJSON")]
    pub fn to_three_json(&self)->Result<String,ThreeJsonError>{export_three_json(self)}
    pub fn to_three_json_with_resources(
        &self,sources:&BTreeMap<String,Arc<crate::Source>>,
        textures:&BTreeMap<String,Arc<crate::Texture>>,options:&crate::LocalAssetExportOptions<'_>,
    )->Result<String,ThreeJsonError>{
        export_three_json_with_resources(self,sources,textures,options)
    }
    /// Export texture UUID references to a supplied immutable local library.
    /// Use ObjectLoader::parse_with_asset_library to read the result.
    pub fn to_three_json_with_asset_library(&self,library:&crate::LocalAssetLibrary)->Result<String,ThreeJsonError>{
        export_three_json_with_asset_library(self,library)
    }
}
impl BufferGeometryData{
    /// Standalone BufferGeometry JSON record; caller owns the UUID namespace.
    #[doc(alias="toJSON")]
    pub fn to_three_json_record(&self,uuid:&str)->Result<String,ThreeJsonError>{
        if uuid.is_empty()||uuid.len()>4096{return Err(ThreeJsonError::Invalid);}
        crate::three_json_records::geometry_record(uuid,self)
    }
}
impl MeshStandardMaterial{
    /// Standalone ordinary material JSON record with explicit unsupported
    /// backend/texture state; colors use the native hex representation.
    #[doc(alias="toJSON")]
    pub fn to_three_json_record(&self,uuid:&str)->Result<String,ThreeJsonError>{
        if uuid.is_empty()||uuid.len()>4096{return Err(ThreeJsonError::Invalid);}
        crate::three_json_records::material_record(uuid,self)
    }
}

impl crate::Lod{
    /// Serialize a complete local scene document containing this LOD.
    pub fn to_three_json(&self)->Result<String,ThreeJsonError>{
        let mut scene=Scene::new();scene.add(self.clone());export_three_json(&scene)
    }
}


impl crate::LightProbe{
    /// Serialize a local static scene containing this deprecated r188 probe.
    /// Records coefficients only; no WebGL/WebGPU probe evaluation implied.
    #[doc(alias="toJSON")]
    pub fn to_three_json(&self)->Result<String,ThreeJsonError>{
        let mut scene=Scene::new();scene.add(self.clone());export_three_json(&scene)
    }
}
