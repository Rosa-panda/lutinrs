//! Bounded two-sided planar cut of an embedded, closed oriented triangle mesh.
//! Unlike ConvexSolid, concave surfaces and multiple cap loops/holes are
//! admitted. This is not arbitrary mesh-vs-mesh Boolean or exact arithmetic.
//! Public references: Manifold library design, VTK closed surface clipping,
//! Zhou et al., Mesh Arrangements for Solid Geometry (2016). Original Rust.
//! Architecture reference (face attribute provenance only, no source copied):
//! https://github.com/larsbrubaker/manifold-rust/blob/40906e875ffba9e3260ba3ea55a9e1584ed434d9/src/boolean_result_assemble.rs
use crate::{AttributeError,BufferGeometry,BufferGeometryData,Color,GeometryError,GeometryGroup,Vector2,Vector3};
use std::{collections::{BTreeMap,BTreeSet,VecDeque},fmt};

const MAX_INPUT_TRIANGLES:usize=100_000;
const MAX_POSITIONS:usize=300_000;
const MAX_OUTPUT_TRIANGLES:usize=333_333;
const MAX_CAP_VERTICES:usize=4096;
const MAX_CAP_LOOPS:usize=256;
type P=[f64;3];
fn p(v:Vector3)->P{[v.x as f64,v.y as f64,v.z as f64]}
fn add(a:P,b:P)->P{[a[0]+b[0],a[1]+b[1],a[2]+b[2]]}
fn sub(a:P,b:P)->P{[a[0]-b[0],a[1]-b[1],a[2]-b[2]]}
fn mul(a:P,t:f64)->P{[a[0]*t,a[1]*t,a[2]*t]}
fn dot(a:P,b:P)->f64{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn cross(a:P,b:P)->P{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn unit(a:P)->Result<P,MeshCutError>{
    let n=dot(a,a).sqrt();if n==0.0||!n.is_finite(){return Err(MeshCutError::Invalid);}Ok(mul(a,1.0/n))
}
fn vec3(a:P)->Result<Vector3,MeshCutError>{
    let v=Vector3::new(a[0]as f32,a[1]as f32,a[2]as f32);
    if !v.is_finite(){return Err(MeshCutError::Precision);}Ok(v)
}
fn key(v:Vector3)->[u32;3]{v.to_array().map(|x|if x==0.0{0}else{x.to_bits()})}
fn edge_key(a:usize,b:usize)->(usize,usize){if a<b{(a,b)}else{(b,a)}}

#[derive(Clone,Debug,PartialEq,Eq)]
pub enum MeshCutError{Invalid,Limit,NonManifold,Precision,UnsupportedFeature(&'static str),Geometry(GeometryError),Attribute(AttributeError)}
impl fmt::Display for MeshCutError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"mesh planar cut: {self:?}")}}
impl std::error::Error for MeshCutError{}
impl From<GeometryError> for MeshCutError{fn from(e:GeometryError)->Self{Self::Geometry(e)}}
impl From<AttributeError> for MeshCutError{fn from(e:AttributeError)->Self{Self::Attribute(e)}}

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct MeshCutPlane{point:P,normal:P}
impl MeshCutPlane{
    /// Positive side points along normal; negative side faces opposite.
    pub fn new(point:Vector3,normal:Vector3)->Result<Self,MeshCutError>{
        if !point.is_finite()||!normal.is_finite(){return Err(MeshCutError::Invalid);}
        Ok(Self{point:p(point),normal:unit(p(normal))?})
    }
    fn distance(self,q:P)->f64{dot(sub(q,self.point),self.normal)}
    fn snap(self,q:P)->P{sub(q,mul(self.normal,self.distance(q)))}
    pub fn signed_distance(self,q:Vector3)->f64{self.distance(p(q))}
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct MeshCutOptions{
    /// Absolute geometric snap tolerance in the input coordinate units.
    pub epsilon:f64,pub source_material:usize,pub cap_material:usize,pub cap_color:Color,
}
impl Default for MeshCutOptions{fn default()->Self{Self{epsilon:1e-6,source_material:0,cap_material:1,cap_color:Color::WHITE}}}
#[derive(Clone,Debug,PartialEq)]
pub struct MeshCutPart{pub geometry:BufferGeometry,pub groups:Vec<GeometryGroup>}
impl MeshCutPart{
    pub fn into_geometry_data(self)->Result<BufferGeometryData,MeshCutError>{
        let mut data=self.geometry.to_typed()?;data.groups=self.groups;data.validate()?;Ok(data)
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct MeshCutResult{pub negative:Option<MeshCutPart>,pub positive:Option<MeshCutPart>}

#[derive(Clone,Copy)]
struct EdgeUse{from:usize,to:usize,first:usize,second:Option<usize>}
fn edge(map:&mut BTreeMap<(usize,usize),EdgeUse>,from:usize,to:usize,face:usize)->Result<(),MeshCutError>{
    if from==to{return Err(MeshCutError::Precision);}
    let key=edge_key(from,to);
    if let Some(e)=map.get_mut(&key){
        if e.second.is_some()||e.from!=to||e.to!=from{return Err(MeshCutError::NonManifold);}
        e.second=Some(face);
    }else{map.insert(key,EdgeUse{from,to,first:face,second:None});}
    Ok(())
}
/// Validate consistently wound shared-edge manifold and connected vertex
/// links. Disconnected shells are allowed. This is not a geometric
/// self-intersection proof; caller supplies an embedded oriented solid.
pub(crate) fn validate_input(faces:&[[usize;3]],positions:&[P])->Result<(),MeshCutError>{
    let mut edges=BTreeMap::new();let mut incident=vec![Vec::new();positions.len()];
    let origin=*positions.get(faces.first().ok_or(MeshCutError::Invalid)?[0]).ok_or(MeshCutError::Invalid)?;let mut signed=0.0f64;
    for(i,&[a,b,c])in faces.iter().enumerate(){
        for x in [a,b,c]{incident[x].push(i);}
        for(x,y)in [(a,b),(b,c),(c,a)]{edge(&mut edges,x,y,i)?;}
        let [a,b,c]=[a,b,c].map(|j|sub(positions[j],origin));
        let d=dot(a,cross(b,c));if !d.is_finite(){return Err(MeshCutError::Precision);}
        signed+=d;
    }
    if !signed.is_finite()||signed<=0.0||edges.values().any(|e|e.second.is_none()){return Err(MeshCutError::NonManifold);}
    for (vertex,adjacent) in incident.iter().enumerate(){
        if adjacent.is_empty(){continue;}
        let mut visited=BTreeSet::new();let mut queue=VecDeque::new();queue.push_back(adjacent[0]);
        while let Some(face)=queue.pop_front(){
            if !visited.insert(face){continue;}
            for &other in &faces[face]{if other!=vertex{
                let e=edges.get(&edge_key(vertex,other)).ok_or(MeshCutError::NonManifold)?;
                let next=if e.first==face{e.second.ok_or(MeshCutError::NonManifold)?}else if e.second==Some(face){e.first}else{return Err(MeshCutError::NonManifold);};
                if !visited.contains(&next){queue.push_back(next);}
            }}
        }
        if visited.len()!=adjacent.len(){return Err(MeshCutError::NonManifold);}
    }
    Ok(())
}
struct Table{
    positions:Vec<P>,stored:Vec<Vector3>,distance:Vec<f64>,
    by_bits:BTreeMap<[u32;3],usize>,crossings:BTreeMap<(usize,usize),usize>,
    plane:MeshCutPlane,
}
impl Table{
    fn snapped(positions:Vec<P>,plane:MeshCutPlane,epsilon:f64)->Result<Self,MeshCutError>{
        let mut table=Self{stored:Vec::with_capacity(positions.len()),distance:Vec::with_capacity(positions.len()),positions:Vec::with_capacity(positions.len()),by_bits:BTreeMap::new(),crossings:BTreeMap::new(),plane};
        for point in positions{
            let distance=plane.distance(point);if !distance.is_finite(){return Err(MeshCutError::Precision);}
            let (q,d)=if distance.abs()<=epsilon{(plane.snap(point),0.0)}else{(point,distance)};
            table.add(q,d)?;
        }Ok(table)
    }
    fn add(&mut self,position:P,d:f64)->Result<usize,MeshCutError>{
        if self.positions.len()>=MAX_POSITIONS{return Err(MeshCutError::Limit);}
        let v=vec3(position)?;let id=self.positions.len();
        if self.by_bits.insert(key(v),id).is_some(){return Err(MeshCutError::Precision);}
        self.positions.push(position);self.stored.push(v);self.distance.push(d);Ok(id)
    }
    fn crossing(&mut self,a:usize,b:usize)->Result<usize,MeshCutError>{
        let da=self.distance[a];let db=self.distance[b];
        if da==0.0{return Ok(a);}if db==0.0{return Ok(b);}
        if (da>0.0)==(db>0.0){return Err(MeshCutError::Invalid);}
        let k=edge_key(a,b);if let Some(&id)=self.crossings.get(&k){return Ok(id);}
        let (a,b)=k;let da=self.distance[a];let db=self.distance[b];
        let t=da/(da-db);if !t.is_finite()||t<=0.0||t>=1.0{return Err(MeshCutError::Precision);}
        let q=add(self.positions[a],mul(sub(self.positions[b],self.positions[a]),t));
        let id=self.add(self.plane.snap(q),0.0)?;self.crossings.insert(k,id);Ok(id)
    }
}
#[derive(Clone,Copy)]
struct Corner{id:usize,normal:Vector3,uv:Vector2,color:Color}
fn crossing(a:Corner,b:Corner,table:&mut Table)->Result<Corner,MeshCutError>{
    let da=table.distance[a.id];let db=table.distance[b.id];
    if da==0.0{return Ok(a);}if db==0.0{return Ok(b);}
    let t=(da/(da-db))as f32;if !(t>0.0&&t<1.0){return Err(MeshCutError::Precision);}
    let one=1.0-t;
    let normal=(a.normal*one+b.normal*t).normalized();
    let uv=a.uv*one+b.uv*t;
    let color=Color::linear(a.color.r*one+b.color.r*t,a.color.g*one+b.color.g*t,a.color.b*one+b.color.b*t);
    if !normal.is_finite()||!uv.is_finite()||!color.is_finite(){return Err(MeshCutError::Precision);}
    Ok(Corner{id:table.crossing(a.id,b.id)?,normal,uv,color})
}
#[derive(Clone)]
struct Face{corners:[Corner;3],material:usize}
#[derive(Default)]
struct Side{faces:Vec<Face>}
impl Side{
    fn add(&mut self,corners:[Corner;3],material:usize,table:&Table,expected:Vector3)->Result<(),MeshCutError>{
        if self.faces.len()>=MAX_OUTPUT_TRIANGLES{return Err(MeshCutError::Limit);}
        let[a,b,c]=corners.map(|q|table.stored[q.id]);
        let normal=(b-a).cross(c-a);
        if !normal.is_finite()||normal==Vector3::ZERO||normal.dot(expected)<=0.0{return Err(MeshCutError::Precision);}
        self.faces.push(Face{corners,material});Ok(())
    }
    fn triangle(&mut self,face:[Corner;3],material:usize,table:&mut Table,positive:bool,expected:Vector3)->Result<(),MeshCutError>{
        let keep=|d:f64|if positive{d>=0.0}else{d<=0.0};
        let mut polygon=Vec::<Corner>::with_capacity(4);let mut previous=face[2];let mut prev=keep(table.distance[previous.id]);
        for current in face{
            let yes=keep(table.distance[current.id]);if yes!=prev{polygon.push(crossing(previous,current,table)?);}
            if yes{polygon.push(current);}
            previous=current;prev=yes;
        }
        polygon.dedup_by_key(|c|c.id);
        if polygon.first().map(|c|c.id)==polygon.last().map(|c|c.id){let _=polygon.pop();}
        if polygon.len()<3{return Ok(());}
        for i in 1..polygon.len()-1{self.add([polygon[0],polygon[i],polygon[i+1]],material,table,expected)?;}
        Ok(())
    }
    fn cap(&mut self,table:&Table,positive:bool,options:MeshCutOptions)->Result<(),MeshCutError>{
        if self.faces.is_empty(){return Ok(());}
        let mut edges=BTreeMap::new();
        for(i,face)in self.faces.iter().enumerate(){let[a,b,c]=face.corners.map(|q|q.id);for(x,y)in [(a,b),(b,c),(c,a)]{edge(&mut edges,x,y,i)?;}}
        let mut next=BTreeMap::<usize,usize>::new();let mut incoming=BTreeSet::new();
        for e in edges.values().filter(|e|e.second.is_none()){
            if table.distance[e.from]!=0.0||table.distance[e.to]!=0.0{return Err(MeshCutError::NonManifold);}
            // Reverse the unmatched surface edge to close with opposite orientation.
            if next.insert(e.to,e.from).is_some()||!incoming.insert(e.from){return Err(MeshCutError::NonManifold);}
            if next.len()>MAX_CAP_VERTICES{return Err(MeshCutError::Limit);}
        }
        if next.is_empty(){return Ok(());}
        if next.len()!=incoming.len()||next.keys().any(|v|!incoming.contains(v)){return Err(MeshCutError::NonManifold);}
        let outward=mul(table.plane.normal,if positive{-1.0}else{1.0});
        let axis=if outward[1].abs()<0.9{[0.0,1.0,0.0]}else{[1.0,0.0,0.0]};
        let u=unit(cross(axis,outward))?;let v=cross(outward,u);
        let mut projected=vec![Vector2::default();table.positions.len()];
        for &id in next.keys(){
            let q=sub(table.positions[id],table.plane.point);
            let x=dot(q,u)as f32;let y=dot(q,v)as f32;
            if !x.is_finite()||!y.is_finite(){return Err(MeshCutError::Precision);}
            projected[id]=Vector2::new(x,y);
        }
        let mut loops=Vec::new();
        while let Some((&first,_))=next.first_key_value(){
            if loops.len()>=MAX_CAP_LOOPS{return Err(MeshCutError::Limit);}
            let mut ring=Vec::new();let mut id=first;
            loop{
                ring.push(id);let to=next.remove(&id).ok_or(MeshCutError::NonManifold)?;
                if to==first{break;}if ring.len()>MAX_CAP_VERTICES{return Err(MeshCutError::Limit);}id=to;
            }
            if ring.len()<3{return Err(MeshCutError::Precision);}loops.push(ring);
        }
        let triangles=crate::mesh_cut_cap::triangulate_cut_loops(&projected,&loops)?;
        let normal=vec3(outward)?.normalized();
        for ids in triangles{
            let corners=ids.map(|id|Corner{id,normal,uv:projected[id],color:options.cap_color});
            self.add(corners,options.cap_material,table,normal)?;
        }
        Ok(())
    }
    fn build(mut self,table:&Table)->Result<Option<MeshCutPart>,MeshCutError>{
        if self.faces.is_empty(){return Ok(None);}
        let ids:Vec<[usize;3]>=self.faces.iter().map(|f|f.corners.map(|c|c.id)).collect();
        validate_input(&ids,&table.positions)?;
        // Material runs use stable sort; triangle order within each material
        // is retained. Duplicated corner vertices keep independent seam data.
        self.faces.sort_by_key(|f|f.material);
        let mut geometry=BufferGeometry::new();let mut groups:Vec<GeometryGroup>=Vec::new();
        for face in self.faces{
            let start=geometry.indices.len();
            for v in face.corners{
                geometry.indices.push(u32::try_from(geometry.positions.len()).map_err(|_|MeshCutError::Limit)?);
                geometry.positions.push(table.stored[v.id]);geometry.normals.push(v.normal);
                geometry.uvs.push(v.uv);geometry.colors.push(v.color);
            }
            if let Some(last)=groups.last_mut(){if last.material_index==face.material{last.count+=3;continue;}}
            if groups.len()>=1024{return Err(MeshCutError::Limit);}
            groups.push(GeometryGroup{start,count:3,material_index:face.material});
        }
        geometry.validate()?;
        if !geometry.topology_report()?.is_closed(){return Err(MeshCutError::NonManifold);}
        Ok(Some(MeshCutPart{geometry,groups}))
    }
}
fn original_part(mesh:&BufferGeometry,materials:&[usize])->Result<MeshCutPart,MeshCutError>{
    // The plane does not divide the solid. Preserve original vertex streams
    // and triangle order; only calculate material runs.
    let mut groups:Vec<GeometryGroup>=Vec::new();
    for(i,&material)in materials.iter().enumerate(){
        if let Some(last)=groups.last_mut(){if last.material_index==material{last.count+=3;continue;}}
        if groups.len()>=1024{return Err(MeshCutError::Limit);}
        groups.push(GeometryGroup{start:i*3,count:3,material_index:material});
    }
    Ok(MeshCutPart{geometry:mesh.clone(),groups})
}
/// Split an embedded closed oriented surface by one plane. Both outputs
/// receive opposite-facing caps with caller material and linear color.
/// Source triangle material ids are optional, exactly one per input face.
/// Original per-corner UV/color/normal streams are retained; crossings use
/// directional interpolation even where geometrically welded UV seams differ.
/// Missing streams use face normals, white vertex colors and zero UVs;
/// cap UVs are plane coordinates. Near-plane points are snapped within epsilon.
/// Rejects topology/precision/degenerate section ambiguity rather than emitting
/// an asserted watertight result. No general self-intersection or exact CSG claim.
pub fn split_closed_mesh(mesh:&BufferGeometry,face_materials:Option<&[usize]>,plane:MeshCutPlane,options:MeshCutOptions)->Result<MeshCutResult,MeshCutError>{
    if !options.epsilon.is_finite()||options.epsilon<=0.0||!options.cap_color.is_finite()||options.source_material>=4096||options.cap_material>=4096{return Err(MeshCutError::Invalid);}
    mesh.validate()?;
    if mesh.indices.len()/3>MAX_INPUT_TRIANGLES||mesh.positions.len()>MAX_POSITIONS{return Err(MeshCutError::Limit);}
    if !mesh.topology_report()?.is_closed(){return Err(MeshCutError::NonManifold);}
    let nfaces=mesh.indices.len()/3;
    let defaults;let materials=if let Some(v)=face_materials{if v.len()!=nfaces||v.iter().any(|&x|x>=4096){return Err(MeshCutError::Invalid);}v}
        else{defaults=vec![options.source_material;nfaces];&defaults[..]};
    let mut by_bits=BTreeMap::<[u32;3],usize>::new();let mut positions=Vec::<P>::new();
    let mut faces=Vec::<[usize;3]>::with_capacity(nfaces);
    for triangle in mesh.indices.chunks_exact(3){
        let mut ids=[0usize;3];
        for (i,&index)in triangle.iter().enumerate(){
            let point=mesh.positions[index as usize];let k=key(point);
            ids[i]=if let Some(&id)=by_bits.get(&k){id}else{let id=positions.len();positions.push(p(point));by_bits.insert(k,id);id};
        }
        if ids[0]==ids[1]||ids[1]==ids[2]||ids[2]==ids[0]||dot(cross(sub(positions[ids[1]],positions[ids[0]]),sub(positions[ids[2]],positions[ids[0]])),cross(sub(positions[ids[1]],positions[ids[0]]),sub(positions[ids[2]],positions[ids[0]])))==0.0{return Err(MeshCutError::NonManifold);}
        faces.push(ids);
    }
    validate_input(&faces,&positions)?;
    let has_positive=positions.iter().any(|&q|plane.distance(q)>options.epsilon);
    let has_negative=positions.iter().any(|&q|plane.distance(q)< -options.epsilon);
    if !has_positive&&!has_negative{return Err(MeshCutError::Precision);}
    if !has_positive{return Ok(MeshCutResult{negative:Some(original_part(mesh,materials)?),positive:None});}
    if !has_negative{return Ok(MeshCutResult{negative:None,positive:Some(original_part(mesh,materials)?)});}
    let mut table=Table::snapped(positions,plane,options.epsilon)?;
    let mut negative=Side::default();let mut positive=Side::default();
    for(i,triangle)in mesh.indices.chunks_exact(3).enumerate(){
        let ids=faces[i];
        let points=[triangle[0],triangle[1],triangle[2]].map(|idx|mesh.positions[idx as usize]);
        let normal=(points[1]-points[0]).cross(points[2]-points[0]).normalized();
        if normal==Vector3::ZERO||!normal.is_finite(){return Err(MeshCutError::Precision);}
        let corners=std::array::from_fn(|k|{
            let j=triangle[k]as usize;
            Corner{id:ids[k],normal:mesh.normals.get(j).copied().unwrap_or(normal),uv:mesh.uvs.get(j).copied().unwrap_or_default(),color:mesh.colors.get(j).copied().unwrap_or(Color::WHITE)}
        });
        if ids.iter().all(|&id|table.distance[id]==0.0){
            // A coplanar outward face belongs only to the half-space on its
            // interior side. Ill-conditioned near-coplanar snaps are rejected.
            let facing=dot(p(normal),plane.normal);
            if facing.abs()<0.999{return Err(MeshCutError::Precision);}
            if facing>0.0{negative.add(corners,materials[i],&table,normal)?;}else{positive.add(corners,materials[i],&table,normal)?;}
        }else{
            negative.triangle(corners,materials[i],&mut table,false,normal)?;
            positive.triangle(corners,materials[i],&mut table,true,normal)?;
        }
    }
    negative.cap(&table,false,options)?;positive.cap(&table,true,options)?;
    Ok(MeshCutResult{negative:negative.build(&table)?,positive:positive.build(&table)?})
}
impl BufferGeometry{
    pub fn cut_by_plane(&self,plane:MeshCutPlane,options:MeshCutOptions)->Result<MeshCutResult,MeshCutError>{split_closed_mesh(self,None,plane,options)}
}
