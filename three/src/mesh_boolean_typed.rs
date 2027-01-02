//! Typed vertex-corner propagation for the bounded surface Boolean. Original
//! attributes survive by source triangle provenance, not by welding attribute
//! tuples. Unsupported discrete interpolation or topology/state fails explicitly.
use crate::{AttributeData,BufferGeometry,BufferGeometryData,Color,MeshBooleanCorner,MeshBooleanOperand,
    MeshBooleanOperation,MeshBooleanOptions,MeshBooleanStats,MeshBooleanError as E,Vector2,Vector3};
use std::collections::BTreeSet;

type R<T>=Result<T,E>;
const MAX_SCALARS:usize=16_777_216;
const MAX_FACES:usize=50_000;
#[derive(Clone,Debug,PartialEq)]
pub struct TypedMeshBooleanResult{
    pub geometry:Option<BufferGeometryData>,pub stats:MeshBooleanStats,pub corners:Vec<MeshBooleanCorner>,
}
fn floating(a:&AttributeData)->bool{matches!(a,AttributeData::F16(_)|AttributeData::F32(_)|AttributeData::F64(_))}
fn interpolable(a:&AttributeData)->bool{floating(a)||a.normalized()}
fn read<const N:usize>(a:&AttributeData,i:usize,exact:bool)->R<[f32;N]>{
    if a.item_size()<N{return Err(E::InvalidParameter);}
    let mut values=[0.0;N];
    for(c,v)in values.iter_mut().enumerate(){
        let x=a.get_component(i,c)?;let y=x as f32;
        if !y.is_finite()||exact&&f64::from(y)!=x{return Err(E::Precision);}
        *v=y;
    }
    Ok(values)
}
fn prepare(data:&BufferGeometryData,material:usize)->R<(BufferGeometry,Vec<usize>)>{
    data.validate()?;
    if !data.morph_attributes.is_empty()||data.attributes.keys().any(|s|matches!(s.as_str(),"skinIndex"|"skinWeight")){
        return Err(E::UnsupportedAttribute("animated/skin/morph data; bake static geometry first".into()));
    }
    let pos=data.get_attribute("position").ok_or(E::InvalidParameter)?;
    if !floating(pos)||pos.item_size()!=3{return Err(E::UnsupportedAttribute("position must be losslessly representable as f32".into()));}
    let n=pos.count();let count=data.index.as_ref().map_or(n,Vec::len);
    if n>300_000||count==0||count%3!=0||count/3>MAX_FACES{return Err(E::Limit);}
    if data.draw_range.start!=0||data.draw_range.count.is_some_and(|v|v!=count){
        return Err(E::UnsupportedAttribute("partial primitive draw range".into()));
    }
    let normals=data.get_attribute("normal");let uv=data.get_attribute("uv");let colors=data.get_attribute("color");
    if normals.is_some_and(|a|a.item_size()!=3||!interpolable(a))||
        uv.is_some_and(|a|a.item_size()!=2||!interpolable(a))||
        colors.is_some_and(|a|!matches!(a.item_size(),3|4)||!interpolable(a)){
        return Err(E::UnsupportedAttribute("normal/UV/color scalar layout".into()));
    }
    let mut mesh=BufferGeometry::new();mesh.positions.reserve(n);
    for i in 0..n{
        let [x,y,z]=read(pos,i,true)?;mesh.positions.push(Vector3::new(x,y,z));
        if let Some(a)=normals{let[x,y,z]=read(a,i,false)?;mesh.normals.push(Vector3::new(x,y,z));}
        if let Some(a)=uv{let[x,y]=read(a,i,false)?;mesh.uvs.push(Vector2::new(x,y));}
        if let Some(a)=colors{let[r,g,b]=read(a,i,false)?;mesh.colors.push(Color::linear(r,g,b));}
    }
    mesh.indices=data.index.as_ref().cloned().unwrap_or_else(||(0..n as u32).collect());
    mesh.validate()?;
    let mut materials=vec![material;count/3];
    if !data.groups.is_empty(){
        let mut covered=vec![false;count/3];
        for g in &data.groups{
            if g.start%3!=0||g.count%3!=0{return Err(E::UnsupportedAttribute("non-triangle material group".into()));}
            for i in g.start/3..(g.start+g.count)/3{
                if covered[i]{return Err(E::InvalidParameter);}
                covered[i]=true;materials[i]=g.material_index;
            }
        }
        if covered.contains(&false){return Err(E::UnsupportedAttribute("material group gaps".into()));}
    }
    Ok((mesh,materials))
}
fn face_indices(mesh:&BufferGeometry,corner:MeshBooleanCorner)->R<[usize;3]>{
    let start=corner.face.checked_mul(3).ok_or(E::Limit)?;
    let t=mesh.indices.get(start..start.checked_add(3).ok_or(E::Limit)?).ok_or(E::InvalidParameter)?;
    Ok([t[0]as usize,t[1]as usize,t[2]as usize])
}
fn blend(a:&AttributeData,vertices:[usize;3],weights:[f64;3],component:usize)->R<f64>{
    let mut result=0.0;
    let mut discrete=None;
    for (i,&v) in vertices.iter().enumerate(){
        let w=weights[i];if w==0.0{continue;}
        let value=a.get_component(v,component)?;
        if interpolable(a){result+=value*w;}
        else{
            // Unlike normalized integer values (continuous attributes with
            // quantized storage), arbitrary integer IDs have no defined blend.
            if discrete.is_some_and(|x|x!=value){return Err(E::UnsupportedAttribute("nonconstant discrete vertex attribute at generated corner".into()));}
            discrete=Some(value);
        }
    }
    let value=if interpolable(a){result}else{discrete.ok_or(E::Precision)?};
    if value.is_finite(){Ok(value)}else{Err(E::Precision)}
}
fn default_known(key:&str,component:usize)->Option<f64>{
    if key=="color"{Some(1.0)}
    else if matches!(key,"uv"|"uv1"|"uv2"|"uv3")&&component<2{Some(0.0)}
    else{None}
}
fn tangent(
    a:&AttributeData,vertices:[usize;3],corner:MeshBooleanCorner,normal:Vector3,
)->R<[f64;4]>{
    if !interpolable(a)||a.item_size()!=4{return Err(E::UnsupportedAttribute("tangent layout".into()));}
    let w=corner.barycentric;
    let mut sign=None;
    for(i,&v)in vertices.iter().enumerate(){
        if w[i]==0.0{continue;}
        let s=a.get_component(v,3)?;
        if (s!= -1.0&&s!=1.0)||sign.is_some_and(|v|v!=s){
            return Err(E::UnsupportedAttribute("mixed or invalid tangent handedness".into()));
        }
        sign=Some(s);
    }
    let direction=[blend(a,vertices,w,0)?,blend(a,vertices,w,1)?,blend(a,vertices,w,2)?];
    let n=[f64::from(normal.x),f64::from(normal.y),f64::from(normal.z)];
    let normal_sq=n.into_iter().map(|a|a*a).sum::<f64>();
    if normal_sq<=0.0||!normal_sq.is_finite(){return Err(E::Precision);}
    let d=direction.into_iter().zip(n).map(|(a,b)|a*b).sum::<f64>()/normal_sq;
    let v:[f64;3]=std::array::from_fn(|i|direction[i]-n[i]*d);
    let len=v[0].hypot(v[1]).hypot(v[2]);
    if len<=1e-12||!len.is_finite(){return Err(E::Precision);}
    let handedness=sign.ok_or(E::Precision)?*if corner.flipped{-1.0}else{1.0};
    Ok([v[0]/len,v[1]/len,v[2]/len,handedness])
}
fn template<'a>(key:&str,left:Option<&'a AttributeData>,right:Option<&'a AttributeData>)->R<&'a AttributeData>{
    let a=left.or(right).ok_or(E::InvalidParameter)?;
    if let (Some(l),Some(r))=(left,right){
        if l.item_size()!=r.item_size()||l.normalized()!=r.normalized()||
            std::mem::discriminant(l)!=std::mem::discriminant(r){
            return Err(E::UnsupportedAttribute(format!("mismatched typed attribute {key}")));
        }
    }else if default_known(key,0).is_none(){
        return Err(E::UnsupportedAttribute(format!("missing vertex attribute {key} on one operand")));
    }
    if matches!(key,"uv"|"uv1"|"uv2"|"uv3")&&(a.item_size()!=2||!interpolable(a))||
        key=="color"&&(!matches!(a.item_size(),3|4)||!interpolable(a))||
        key=="tangent"&&(a.item_size()!=4||!interpolable(a)){
        return Err(E::UnsupportedAttribute(format!("invalid typed attribute {key}")));
    }
    Ok(a)
}
/// Full static typed corner propagation over the original geometric Boolean.
/// Positions must be exactly representable in its current f32 geometric
/// contract. Matching typed continuous channels retain scalar layout;
/// normalized integers quantize to their original storage, discrete integer
/// IDs cannot be blended. Missing standard UV/color optionally use zero/white
/// while custom/tangent channels require both operands. No skin/morph/partial
/// draw, material-gap or independently transformed object semantics.
pub fn boolean_closed_typed_mesh(
    left:&BufferGeometryData,right:&BufferGeometryData,operation:MeshBooleanOperation,options:MeshBooleanOptions,
)->R<TypedMeshBooleanResult>{
    let (l,materials_l)=prepare(left,options.left_material)?;
    let (r,materials_r)=prepare(right,options.right_material)?;
    let result=crate::boolean_closed_mesh(&l,Some(&materials_l),&r,Some(&materials_r),operation,options)?;
    let mut stats=result.stats;let corners=result.corners;
    let Some(part)=result.mesh else{return Ok(TypedMeshBooleanResult{geometry:None,stats,corners});};
    let count=corners.len();
    if count!=part.geometry.positions.len(){return Err(E::Precision);}
    let mut keys=left.attributes.keys().chain(right.attributes.keys()).map(String::as_str).collect::<BTreeSet<_>>();
    keys.remove("position");keys.remove("normal");
    let mut scalars=count.checked_mul(7).ok_or(E::Limit)?; // position, normal, index
    // Validate all typed layouts and the aggregate allocation before creating
    // a single output attribute. The legacy corner material/position path is
    // shared, but typed values are read from their actual source face.
    for &key in &keys{
        let a=template(key,left.get_attribute(key),right.get_attribute(key))?;
        scalars=scalars.checked_add(count.checked_mul(a.item_size()).ok_or(E::Limit)?)
            .filter(|&n|n<=MAX_SCALARS).ok_or(E::Limit)?;
        let work=count.checked_mul(a.item_size()).and_then(|v|v.checked_mul(4)).ok_or(E::Limit)?;
        stats.work=stats.work.checked_add(work).filter(|&v|v<=options.max_work).ok_or(E::Limit)?;
    }
    if options.cut_color.is_some()&&!keys.contains("color")&&scalars.checked_add(count*3).is_none_or(|v|v>MAX_SCALARS){return Err(E::Limit);}
    let mut geometry=part.geometry.to_typed()?;geometry.groups=part.groups;
    let gather=vec![0u32;count];
    for key in keys{
        let source_left=left.get_attribute(key);let source_right=right.get_attribute(key);
        let a=template(key,source_left,source_right)?;
        let mut out=a.gather(&gather)?;
        for (i,&corner) in corners.iter().enumerate(){
            let (source,mesh)=match corner.operand{MeshBooleanOperand::Left=>(source_left,&l),MeshBooleanOperand::Right=>(source_right,&r)};
            let vertices=face_indices(mesh,corner)?;
            if key=="tangent"{
                let values=tangent(source.ok_or(E::InvalidParameter)?,vertices,corner,part.geometry.normals[i])?;
                for (c,value) in values.into_iter().enumerate(){out.set_component(i,c,value)?;}
                continue;
            }
            for c in 0..a.item_size(){
                let value=if key=="color"&&c<3&&corner.cut&&options.cut_color.is_some(){
                    f64::from(options.cut_color.ok_or(E::InvalidParameter)?.to_array()[c])
                }else if let Some(attr)=source{blend(attr,vertices,corner.barycentric,c)?}
                else{default_known(key,c).ok_or(E::InvalidParameter)?};
                out.set_component(i,c,value)?;
            }
        }
        geometry.attributes.insert(key.to_owned(),out);
    }
    geometry.validate()?;
    Ok(TypedMeshBooleanResult{geometry:Some(geometry),stats,corners})
}
impl BufferGeometryData{
    pub fn boolean_with(&self,other:&Self,operation:MeshBooleanOperation,options:MeshBooleanOptions)->R<TypedMeshBooleanResult>{
        boolean_closed_typed_mesh(self,other,operation,options)
    }
}
