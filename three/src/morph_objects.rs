//! Static morph authoring for nontriangle primitives. Native line and point
//! views remain separate from the typed authoritative geometry, and baking
//! is explicit; animation mixers and GPU upload are not performed here.
use crate::{BufferGeometryData,Color,GeometryError,Line,LineGeometry,LineLoop,LineObject,LineSegments,MeshStandardMaterial,Node,Object3D,ObjectError,Points,PointsGeometry,Vector2,Vector3};
use std::{collections::BTreeSet,ops::{Deref,DerefMut}};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum LineTopology{Strip,Loop,Segments}
#[derive(Clone,Debug,PartialEq)]
pub struct StaticMorphState{pub weights:Vec<f32>,pub names:Vec<String>}
impl StaticMorphState{
    pub fn new(data:&BufferGeometryData)->Result<Self,ObjectError>{
        data.validate().map_err(|_|ObjectError::InvalidParameter)?;
        let count=data.morph_target_count();Ok(Self{weights:vec![0.0;count],names:(0..count).map(|i|i.to_string()).collect()})
    }
    pub fn set_weights(&mut self,data:&BufferGeometryData,weights:&[f32])->Result<(),ObjectError>{
        if weights.len()!=data.morph_target_count()||weights.iter().any(|v|!v.is_finite()){return Err(ObjectError::InvalidParameter);}self.weights=weights.to_vec();Ok(())
    }
    pub fn set_names(&mut self,data:&BufferGeometryData,names:&[String])->Result<(),ObjectError>{
        if names.len()!=data.morph_target_count()||names.iter().any(|n|n.is_empty()||n.len()>4096)||names.iter().collect::<BTreeSet<_>>().len()!=names.len(){return Err(ObjectError::InvalidParameter);}
        self.names=names.to_vec();Ok(())
    }
    pub fn set_weight(&mut self,name:&str,weight:f32)->Result<(),ObjectError>{
        if !weight.is_finite(){return Err(ObjectError::InvalidParameter);}
        let i=self.names.iter().position(|n|n==name).ok_or(ObjectError::InvalidReference)?;
        *self.weights.get_mut(i).ok_or(ObjectError::InvalidReference)?=weight;Ok(())
    }
    fn bake(&self,data:&BufferGeometryData)->Result<BufferGeometryData,ObjectError>{
        data.bake_morphs(&self.weights).map_err(|_|ObjectError::InvalidParameter)
    }
}
fn check(data:&BufferGeometryData,allowed:&[&str])->Result<(),ObjectError>{
    data.validate().map_err(|_|ObjectError::InvalidParameter)?;
    if !data.groups.is_empty()||data.attributes.keys().any(|k|!allowed.contains(&k.as_str()))||data.morph_attributes.keys().any(|k|!allowed.contains(&k.as_str())){return Err(ObjectError::UnsupportedFeature("extra attributes/material groups for native nontriangle primitive"));}
    Ok(())
}
fn positions(data:&BufferGeometryData)->Result<Vec<Vector3>,ObjectError>{
    let p=data.get_attribute("position").ok_or(ObjectError::InvalidParameter)?;
    if p.item_size()!=3||p.count()>1_000_000{return Err(ObjectError::TooLarge);}
    (0..p.count()).map(|i|{
        let coord=|c|p.get_component(i,c).map(|v|v as f32).map_err(|_|ObjectError::InvalidParameter);
        let v=Vector3::new(coord(0)?,coord(1)?,coord(2)?);if !v.is_finite(){return Err(ObjectError::InvalidParameter);}Ok(v)
    }).collect()
}
fn draw_indices(data:&BufferGeometryData,count:usize)->Result<Vec<u32>,ObjectError>{
    let available=data.index.as_ref().map_or(count,Vec::len);
    let start=data.draw_range.start;
    let end=start.checked_add(data.draw_range.count.unwrap_or(available.saturating_sub(start))).filter(|&n|n<=available).ok_or(ObjectError::InvalidParameter)?;
    if start>end||end-start>1_000_000{return Err(ObjectError::TooLarge);}
    if let Some(ids)=&data.index{Ok(ids[start..end].to_vec())}else{Ok((start..end).map(|v|v as u32).collect())}
}
/// Authoritative static typed line morphs. Native LineObject is obtained only
/// by explicitly baking the selected weights.
#[derive(Clone,Debug,PartialEq)]
pub struct TypedLine{pub object:Object3D,pub geometry:BufferGeometryData,pub material:MeshStandardMaterial,pub topology:LineTopology,pub morphs:StaticMorphState}
impl TypedLine{
    pub fn new(geometry:BufferGeometryData,material:impl Into<MeshStandardMaterial>,topology:LineTopology)->Result<Self,ObjectError>{
        check(&geometry,&["position","color","uv"])?;let morphs=StaticMorphState::new(&geometry)?;
        Ok(Self{object:Object3D::new(),geometry,material:material.into(),topology,morphs})
    }
    #[doc(alias="updateMorphTargets")]
    pub fn update_morph_targets(&mut self)->Result<(),ObjectError>{check(&self.geometry,&["position","color","uv"])?;self.morphs=StaticMorphState::new(&self.geometry)?;Ok(())}
    pub fn get_vertex_position(&self,index:usize)->Result<Vector3,ObjectError>{self.geometry.get_vertex_position(index,&self.morphs.weights).map_err(|_|ObjectError::InvalidParameter)}
    pub fn to_node(&self)->Result<Node,ObjectError>{
        check(&self.geometry,&["position","color","uv"])?;let data=self.morphs.bake(&self.geometry)?;
        let p=positions(&data)?;let drawn=draw_indices(&data,p.len())?;
        if drawn.len()<2||self.topology==LineTopology::Loop&&drawn.len()<3{return Err(ObjectError::InvalidParameter);}
        let indices=match self.topology{
            LineTopology::Segments=>{if drawn.len()%2!=0{return Err(ObjectError::InvalidParameter);}drawn},
            LineTopology::Strip|LineTopology::Loop=>{
                let mut out=Vec::with_capacity(drawn.len()*2);
                for pair in drawn.windows(2){out.extend_from_slice(pair);}
                if self.topology==LineTopology::Loop{out.extend([drawn[drawn.len()-1],drawn[0]]);}out
            }
        };
        let g=LineGeometry{positions:p,indices};g.validate()?;
        let mut line=LineObject::new(g,self.material.clone(),self.topology!=LineTopology::Segments)?;line.object=self.object.clone();
        if let Some(color)=data.get_attribute("color"){
            if !matches!(color.item_size(),3|4)||color.count()!=line.geometry.positions.len(){return Err(ObjectError::InvalidParameter);}
            let mut colors=Vec::with_capacity(color.count());let mut alpha=Vec::new();
            if color.item_size()==4{alpha.reserve(color.count());}
            for i in 0..color.count(){
                let c=|k|color.get_component(i,k).map(|v|v as f32).map_err(|_|ObjectError::InvalidParameter);
                if color.item_size()==4{alpha.push(c(3)?);}
                colors.push(Color::linear(c(0)?,c(1)?,c(2)?));
            }
            line.set_colors(colors)?;line.set_vertex_alpha(alpha)?;
        }
        if let Some(uv)=data.get_attribute("uv"){
            if uv.item_size()!=2||uv.count()!=line.geometry.positions.len(){return Err(ObjectError::InvalidParameter);}
            let mut uvs=Vec::with_capacity(uv.count());for i in 0..uv.count(){let c=|k|uv.get_component(i,k).map(|v|v as f32).map_err(|_|ObjectError::InvalidParameter);uvs.push(Vector2::new(c(0)?,c(1)?));}line.set_uvs(uvs)?;
        }
        Ok(match self.topology{LineTopology::Strip=>Line(line).into(),LineTopology::Loop=>LineLoop(line).into(),LineTopology::Segments=>LineSegments(line).into()})
    }
}
impl Deref for TypedLine{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for TypedLine{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}
#[derive(Clone,Debug,PartialEq)]
pub struct TypedPoints{pub object:Object3D,pub geometry:BufferGeometryData,pub material:MeshStandardMaterial,pub morphs:StaticMorphState}
impl TypedPoints{
    pub fn new(geometry:BufferGeometryData,material:impl Into<MeshStandardMaterial>)->Result<Self,ObjectError>{
        check(&geometry,&["position","color","uv"])?;let morphs=StaticMorphState::new(&geometry)?;
        Ok(Self{object:Object3D::new(),geometry,material:material.into(),morphs})
    }
    #[doc(alias="updateMorphTargets")]
    pub fn update_morph_targets(&mut self)->Result<(),ObjectError>{check(&self.geometry,&["position","color","uv"])?;self.morphs=StaticMorphState::new(&self.geometry)?;Ok(())}
    pub fn get_vertex_position(&self,index:usize)->Result<Vector3,ObjectError>{self.geometry.get_vertex_position(index,&self.morphs.weights).map_err(|_|ObjectError::InvalidParameter)}
    pub fn to_points(&self)->Result<Points,ObjectError>{
        check(&self.geometry,&["position","color","uv"])?;let data=self.morphs.bake(&self.geometry)?;
        let positions=positions(&data)?;let indices=draw_indices(&data,positions.len())?;
        let mut g=PointsGeometry{positions:Vec::with_capacity(indices.len()),colors:Vec::new()};let mut alpha=Vec::new();let mut uvs=Vec::new();
        if let Some(color)=data.get_attribute("color"){
            if !matches!(color.item_size(),3|4){return Err(ObjectError::InvalidParameter);}
            g.colors.reserve(indices.len());if color.item_size()==4{alpha.reserve(indices.len());}
            for &i in &indices{
                let c=|k|color.get_component(i as usize,k).map(|v|v as f32).map_err(|_|ObjectError::InvalidParameter);
                if color.item_size()==4{alpha.push(c(3)?);}
                let v=Color::linear(c(0)?,c(1)?,c(2)?);if !v.is_finite(){return Err(ObjectError::InvalidParameter);}g.colors.push(v);
            }
        }
        if let Some(uv)=data.get_attribute("uv"){
            if uv.item_size()!=2||uv.count()!=positions.len(){return Err(ObjectError::InvalidParameter);}
            uvs.reserve(indices.len());for &i in &indices{let c=|k|uv.get_component(i as usize,k).map(|v|v as f32).map_err(|_|ObjectError::InvalidParameter);uvs.push(Vector2::new(c(0)?,c(1)?));}
        }
        for i in indices{g.positions.push(*positions.get(i as usize).ok_or(GeometryError::IndexOutOfRange)?);}
        let mut points=Points::new(g,self.material.clone())?;points.object=self.object.clone();points.set_vertex_alpha(alpha)?;points.set_uvs(uvs)?;Ok(points)
    }
}
impl Deref for TypedPoints{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for TypedPoints{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}
