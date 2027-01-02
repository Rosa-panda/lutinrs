//! Bounded, tolerance-based convex polygon B-rep clipping. Not arbitrary
//! triangle-mesh CSG, exact arithmetic, an SDF, or a fused Boolean difference.
//! Design references (not translated code):
//! https://vtk.org/doc/nightly/html/classvtkClipClosedSurface.html
//! https://github.com/elalish/manifold/wiki/Manifold-Library
use crate::{AttributeError,BufferAttribute,BufferGeometry,BufferGeometryData,Color,GeometryError,GeometryGroup,Vector3};
use std::{collections::{BTreeMap,BTreeSet},fmt};

const MAX_VERTICES:usize=2048;
const MAX_FACES:usize=4096;
const MAX_CORNERS:usize=16384;
const MAX_INPUT_POSITIONS:usize=16384;
const MAX_PLANES:usize=128;
const MAX_PIECES:usize=64;
const WORK_LIMIT:usize=25_000_000;

type P=[f64;3];
fn from_vec(v:Vector3)->P{[v.x as f64,v.y as f64,v.z as f64]}
fn plus(a:P,b:P)->P{[a[0]+b[0],a[1]+b[1],a[2]+b[2]]}
fn sub(a:P,b:P)->P{[a[0]-b[0],a[1]-b[1],a[2]-b[2]]}
fn scale(a:P,s:f64)->P{[a[0]*s,a[1]*s,a[2]*s]}
fn dot(a:P,b:P)->f64{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn cross(a:P,b:P)->P{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn length(a:P)->f64{dot(a,a).sqrt()}
fn finite(p:P)->bool{p.iter().all(|x|x.is_finite())}
fn unit(p:P)->Result<P,ConvexError>{
    let n=length(p);
    if !n.is_finite()||n==0.0{return Err(ConvexError::Degenerate)}
    Ok(scale(p,1.0/n))
}
fn key(p:P)->[u64;3]{p.map(|v|if v==0.0{0}else{v.to_bits()})}
fn to_vec(p:P)->Result<Vector3,ConvexError>{
    let v=Vector3::new(p[0] as f32,p[1] as f32,p[2] as f32);
    if !v.is_finite(){return Err(ConvexError::Precision)}Ok(v)
}
fn average(points:impl Iterator<Item=P>,n:usize)->P{
    points.fold([0.0;3],plus).map(|x|x/n as f64)
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub enum ConvexError{
    InvalidParameter,Limit,Degenerate,NonManifold,NotConvex,Precision,
    Geometry(GeometryError),Attribute(AttributeError),
}
impl fmt::Display for ConvexError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"convex solid error: {self:?}")}}
impl std::error::Error for ConvexError{}
impl From<GeometryError> for ConvexError{fn from(e:GeometryError)->Self{Self::Geometry(e)}}
impl From<AttributeError> for ConvexError{fn from(e:AttributeError)->Self{Self::Attribute(e)}}

struct Work(usize);
impl Work{
    fn new()->Self{Self(WORK_LIMIT)}
    fn take(&mut self,n:usize)->Result<(),ConvexError>{
        self.0=self.0.checked_sub(n).ok_or(ConvexError::Limit)?;Ok(())
    }
    fn product(&mut self,a:usize,b:usize)->Result<(),ConvexError>{
        self.take(a.checked_mul(b).ok_or(ConvexError::Limit)?)
    }
}

/// Unit normal points out of the retained half-space. Plane passes through
/// the supplied point; signed distances <= 0 are inside. f64 coefficients are
/// private so callers cannot construct invalid normalized planes.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct ConvexClipPlane{point:P,normal:P}
impl ConvexClipPlane{
    pub fn new(point:Vector3,normal:Vector3)->Result<Self,ConvexError>{
        if !point.is_finite()||!normal.is_finite(){return Err(ConvexError::InvalidParameter)}
        Ok(Self{point:from_vec(point),normal:unit(from_vec(normal))?})
    }
    fn distance(self,p:P)->f64{dot(self.normal,sub(p,self.point))}
    pub fn signed_distance(self,p:Vector3)->f64{self.distance(from_vec(p))}
    pub fn flipped(self)->Self{Self{point:self.point,normal:scale(self.normal,-1.0)}}
    fn snap(self,p:P)->P{sub(p,scale(self.normal,self.distance(p)))}
}

/// Per-face rendering information. Original UVs, supplied normals and
/// preexisting per-vertex colors are not inherited by this solid subset.
/// Color is linear sRGB in [0,1]; material index identifies an external material table.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct ConvexFaceStyle{pub material_index:usize,pub color:Color}
impl Default for ConvexFaceStyle{fn default()->Self{Self{material_index:0,color:Color::WHITE}}}
impl ConvexFaceStyle{
    fn validate(self)->Result<(),ConvexError>{
        if self.color.to_array().iter().any(|&v|!v.is_finite()||!(0.0..=1.0).contains(&v)){
            return Err(ConvexError::InvalidParameter)
        }Ok(())
    }
}
#[derive(Clone,Debug,PartialEq)]
struct Face{vertices:Vec<usize>,style:ConvexFaceStyle}
#[derive(Clone,Debug,PartialEq)]
pub struct ConvexSolid{vertices:Vec<P>,faces:Vec<Face>,epsilon:f64}

#[derive(Clone,Copy)]
struct EdgeUse{from:usize,to:usize,first:usize,second:Option<usize>}
fn edges(faces:&[Face],work:&mut Work)->Result<BTreeMap<(usize,usize),EdgeUse>,ConvexError>{
    let mut result=BTreeMap::<(usize,usize),EdgeUse>::new();
    let mut corners=0usize;
    for(fi,face)in faces.iter().enumerate(){
        let n=face.vertices.len();
        corners=corners.checked_add(n).filter(|&n|n<=MAX_CORNERS).ok_or(ConvexError::Limit)?;
        work.take(n)?;
        for i in 0..n{
            let a=face.vertices[i];let b=face.vertices[(i+1)%n];
            if a==b{return Err(ConvexError::Degenerate)}
            let edge=(a.min(b),a.max(b));
            match result.entry(edge){
                std::collections::btree_map::Entry::Vacant(e)=>{e.insert(EdgeUse{from:a,to:b,first:fi,second:None});}
                std::collections::btree_map::Entry::Occupied(mut e)=>{
                    let x=e.get_mut();
                    if x.second.is_some()||x.from!=b||x.to!=a||x.first==fi{return Err(ConvexError::NonManifold)}
                    x.second=Some(fi);
                }
            }
        }
    }
    Ok(result)
}
fn plane_for(vertices:&[P],face:&Face,epsilon:f64)->Result<ConvexClipPlane,ConvexError>{
    let origin=vertices[face.vertices[0]];
    let sum=face.vertices[1..].windows(2).fold([0.0;3],|s,w|{
        plus(s,cross(sub(vertices[w[0]],origin),sub(vertices[w[1]],origin)))
    });
    if length(sum)<=epsilon*epsilon{return Err(ConvexError::Degenerate)}
    Ok(ConvexClipPlane{point:origin,normal:unit(sum)?})
}
fn compact(vertices:Vec<P>,mut faces:Vec<Face>,epsilon:f64)->Result<ConvexSolid,ConvexError>{
    let mut map=vec![None;vertices.len()];let mut out=Vec::new();
    for face in &mut faces{
        for index in &mut face.vertices{
            let mapped=match map[*index]{
                Some(i)=>i,
                None=>{
                    if out.len()>=MAX_VERTICES{return Err(ConvexError::Limit)}
                    let i=out.len();out.push(vertices[*index]);map[*index]=Some(i);i
                }
            };
            *index=mapped;
        }
    }
    Ok(ConvexSolid{vertices:out,faces,epsilon})
}
impl ConvexSolid{
    /// Build a solid from finite, outward-oriented indexed triangles. Exactly
    /// matching referenced positions are welded (signed zero canonicalized).
    /// Requires one closed, connected, vertex-manifold, convex-support boundary with
    /// positive thickness. Collinear/degenerate faces, concavity, reversed
    /// orientation and nonmanifold topology fail. No repair or convex hull.
    ///
    /// Epsilon is an absolute model-unit distance for coplanarity, short
    /// edges and classification. Choose it for the geometry's scale. This is
    /// floating-point geometry, not an exact-predicate self-intersection solver.
    pub fn from_geometry(g:&BufferGeometry,style:ConvexFaceStyle,epsilon:f64)->Result<Self,ConvexError>{
        if !epsilon.is_finite()||epsilon<=0.0||!(epsilon*epsilon).is_finite()||epsilon*epsilon==0.0{return Err(ConvexError::InvalidParameter)}
        style.validate()?;
        if g.positions.len()>MAX_INPUT_POSITIONS||g.indices.len()/3>MAX_FACES{return Err(ConvexError::Limit)}
        g.validate()?;
        let mut vertices=Vec::new();let mut faces=Vec::new();let mut map=BTreeMap::<[u64;3],usize>::new();
        for t in g.indices.chunks_exact(3){
            let mut indices=Vec::with_capacity(3);
            for &source in t{
                let p=from_vec(g.positions[source as usize]);let k=key(p);
                let i=if let Some(&i)=map.get(&k){i}else{
                    if vertices.len()>=MAX_VERTICES{return Err(ConvexError::Limit)}
                    let i=vertices.len();vertices.push(p);map.insert(k,i);i
                };
                indices.push(i);
            }
            faces.push(Face{vertices:indices,style});
        }
        let solid=Self{vertices,faces,epsilon};
        solid.validate_inner(&mut Work::new())?;Ok(solid)
    }
    pub fn vertex_count(&self)->usize{self.vertices.len()}
    pub fn face_count(&self)->usize{self.faces.len()}
    pub fn epsilon(&self)->f64{self.epsilon}
    pub fn validate(&self)->Result<(),ConvexError>{self.validate_inner(&mut Work::new())}
    fn validate_inner(&self,work:&mut Work)->Result<(),ConvexError>{
        if self.vertices.len()<4||self.faces.len()<4{return Err(ConvexError::Degenerate)}
        if self.vertices.len()>MAX_VERTICES||self.faces.len()>MAX_FACES{return Err(ConvexError::Limit)}
        let e=self.epsilon;
        let mut unique=BTreeSet::new();
        for &p in &self.vertices{
            if !finite(p)||!unique.insert(key(p)){return Err(ConvexError::Precision)}
        }
        let center=average(self.vertices.iter().copied(),self.vertices.len());
        work.product(self.faces.len(),self.vertices.len())?;
        let mut incident=vec![0usize;self.vertices.len()];
        let mut corners=0usize;
        for face in &self.faces{
            face.style.validate()?;
            let n=face.vertices.len();
            corners=corners.checked_add(n).filter(|&n|n<=MAX_CORNERS).ok_or(ConvexError::Limit)?;
            if n<3{return Err(ConvexError::Degenerate)}
            let mut ids=BTreeSet::new();
            for &i in &face.vertices{
                if i>=self.vertices.len()||!ids.insert(i){return Err(ConvexError::Degenerate)}
                incident[i]+=1;
            }
            let p=plane_for(&self.vertices,face,e)?;
            if p.distance(center)>= -e{return Err(ConvexError::Degenerate)}
            // Every face must support the entire solid, not just adjacent triangles.
            if self.vertices.iter().any(|&v|p.distance(v)>e){return Err(ConvexError::NotConvex)}
            if face.vertices.iter().any(|&i|p.distance(self.vertices[i]).abs()>e){return Err(ConvexError::Precision)}
            work.product(n,n)?;
            // Convex polygon edge half-space checks. Coplanar intermediate
            // vertices are retained so clipping cannot create T-junctions.
            for j in 0..n{
                let a=self.vertices[face.vertices[j]];
                let b=self.vertices[face.vertices[(j+1)%n]];
                let ab=sub(b,a);let len=length(ab);
                if len<=e{return Err(ConvexError::Degenerate)}
                let inward=scale(cross(p.normal,ab),1.0/len);
                if face.vertices.iter().any(|&i|dot(inward,sub(self.vertices[i],a))< -e){
                    return Err(ConvexError::NotConvex)
                }
                // Oppositely directed collinear adjacent edges are backtracking.
                let c=self.vertices[face.vertices[(j+2)%n]];
                if length(cross(ab,sub(c,b)))<=e*len&&dot(ab,sub(c,b))<0.0{return Err(ConvexError::Degenerate)}
            }
        }
        let map=edges(&self.faces,work)?;
        let mut adjacency=vec![Vec::<usize>::new();self.faces.len()];
        let mut vertex_links=vec![Vec::<(usize,usize)>::new();self.vertices.len()];
        for edge in map.values(){
            let a=edge.first;let b=edge.second.ok_or(ConvexError::NonManifold)?;
            adjacency[a].push(b);adjacency[b].push(a);
            vertex_links[edge.from].push((a,b));vertex_links[edge.to].push((a,b));
        }
        let mut visited=vec![false;self.faces.len()];let mut stack=vec![0];visited[0]=true;
        while let Some(i)=stack.pop(){for &j in &adjacency[i]{if !visited[j]{visited[j]=true;stack.push(j);}}}
        if visited.iter().any(|v|!*v){return Err(ConvexError::NonManifold)}
        // A vertex link must be a single cycle. Edge manifoldness by itself
        // does not prevent two disconnected fans touching at one vertex.
        for (v,links) in vertex_links.iter().enumerate(){
            if incident[v]<2||links.len()!=incident[v]{return Err(ConvexError::NonManifold)}
            work.take(links.len())?;
            let mut graph=BTreeMap::<usize,Vec<usize>>::new();
            for &(a,b) in links{graph.entry(a).or_default().push(b);graph.entry(b).or_default().push(a);}
            if graph.len()!=incident[v]||graph.values().any(|n|n.len()!=2){return Err(ConvexError::NonManifold)}
            let start=*graph.keys().next().ok_or(ConvexError::NonManifold)?;
            let mut seen=BTreeSet::from([start]);let mut pending=vec![start];
            while let Some(i)=pending.pop(){for &j in graph.get(&i).ok_or(ConvexError::NonManifold)?{if seen.insert(j){pending.push(j);}}}
            if seen.len()!=graph.len(){return Err(ConvexError::NonManifold)}
        }
        Ok(())
    }
    /// Intersect with one plane's closed negative half-space. A tangent or
    /// epsilon-thickness discarded fragment returns None. If no vertex lies
    /// outside tolerance, returns the unchanged solid. Only actual cuts snap
    /// near-plane vertices by at most epsilon, and revalidate the resulting B-rep.
    pub fn clip(&self,plane:ConvexClipPlane,cut:ConvexFaceStyle)->Result<Option<Self>,ConvexError>{
        cut.validate()?;
        self.clip_inner(plane,cut,&mut Work::new())
    }
    fn clip_inner(&self,plane:ConvexClipPlane,cut:ConvexFaceStyle,work:&mut Work)->Result<Option<Self>,ConvexError>{
        work.take(self.vertices.len())?;
        let distances:Vec<_>=self.vertices.iter().map(|&p|plane.distance(p)).collect();
        if distances.iter().any(|d|!d.is_finite()){return Err(ConvexError::Precision)}
        let e=self.epsilon;
        let signs:Vec<i8>=distances.iter().map(|&d|if d>e{1}else if d< -e{-1}else{0}).collect();
        if !signs.contains(&1){return Ok(Some(self.clone()))}
        if !signs.contains(&-1){return Ok(None)}
        let mut vertices=self.vertices.clone();
        for(i,p)in vertices.iter_mut().enumerate(){if signs[i]==0{*p=plane.snap(*p);}}
        let mut intersections=BTreeMap::<(usize,usize),usize>::new();
        let mut faces=Vec::new();let mut count=0usize;
        for face in &self.faces{
            let mut polygon=Vec::new();let n=face.vertices.len();work.take(n)?;
            for j in 0..n{
                let a=face.vertices[j];let b=face.vertices[(j+1)%n];
                if signs[a]<=0&&polygon.last()!=Some(&a){polygon.push(a);}
                if signs[a]*signs[b]<0{
                    let key=(a.min(b),a.max(b));
                    let id=if let Some(&id)=intersections.get(&key){id}else{
                        if vertices.len()>=2*MAX_VERTICES{return Err(ConvexError::Limit)}
                        let (i,j)=key;
                        let t=distances[i]/(distances[i]-distances[j]);
                        if !t.is_finite()||t<=0.0||t>=1.0{return Err(ConvexError::Precision)}
                        let p=plane.snap(plus(vertices[i],scale(sub(vertices[j],vertices[i]),t)));
                        if !finite(p){return Err(ConvexError::Precision)}
                        let id=vertices.len();vertices.push(p);intersections.insert(key,id);id
                    };
                    if polygon.last()!=Some(&id){polygon.push(id);}
                }
            }
            if polygon.len()>1&&polygon.first()==polygon.last(){polygon.pop();}
            if polygon.len()<3{continue}
            if polygon.iter().all(|&i|i>=signs.len()||signs[i]==0){return Err(ConvexError::Precision)}
            count=count.checked_add(polygon.len()).filter(|&n|n<=MAX_CORNERS).ok_or(ConvexError::Limit)?;
            faces.push(Face{vertices:polygon,style:face.style});
        }
        // The unmatched oriented side-face edges are the exact indexed
        // section boundary. Reverse each to give the cap outward winding.
        let map=edges(&faces,work)?;
        let mut next=BTreeMap::<usize,usize>::new();let mut incoming=BTreeSet::new();
        for edge in map.values().filter(|edge|edge.second.is_none()){
            for i in [edge.from,edge.to]{
                if plane.distance(vertices[i]).abs()>e{return Err(ConvexError::Precision)}
            }
            if next.insert(edge.to,edge.from).is_some()||!incoming.insert(edge.from){return Err(ConvexError::NonManifold)}
        }
        if next.len()<3||next.keys().any(|i|!incoming.contains(i)){return Err(ConvexError::NonManifold)}
        let start=*next.keys().next().ok_or(ConvexError::NonManifold)?;
        let mut ring=Vec::with_capacity(next.len());let mut i=start;
        loop{
            if ring.len()>=next.len(){return Err(ConvexError::NonManifold)}
            ring.push(i);i=*next.get(&i).ok_or(ConvexError::NonManifold)?;
            if i==start{break}
        }
        if ring.len()!=next.len(){return Err(ConvexError::NonManifold)}
        if faces.len()>=MAX_FACES||count.checked_add(ring.len()).filter(|&n|n<=MAX_CORNERS).is_none(){return Err(ConvexError::Limit)}
        let cap=Face{vertices:ring,style:cut};
        if dot(plane_for(&vertices,&cap,e)?.normal,plane.normal)<=0.0{return Err(ConvexError::Precision)}
        faces.push(cap);
        let result=compact(vertices,faces,e)?;
        result.validate_inner(work)?;
        Ok(Some(result))
    }
    fn clip_planes(&self)->Result<Vec<ConvexClipPlane>,ConvexError>{
        // Only bit/exact-equal normalized planes are deduplicated. Near
        // parallel planes are not merged merely because of their tolerance.
        let mut result=Vec::<ConvexClipPlane>::new();
        for face in &self.faces{
            let p=plane_for(&self.vertices,face,self.epsilon)?;
            if result.iter().any(|q|q.normal==p.normal&&q.distance(p.point)==0.0){continue}
            if result.len()>=MAX_PLANES{return Err(ConvexError::Limit)}
            result.push(p);
        }
        Ok(result)
    }
    /// Convex intersection, by clipping self against outward supporting planes
    /// of the other solid. Both solids must have the same absolute epsilon.
    /// The supplied style is used on all newly cut faces.
    pub fn intersection(&self,other:&Self,cut:ConvexFaceStyle)->Result<Option<Self>,ConvexError>{
        if self.epsilon!=other.epsilon{return Err(ConvexError::InvalidParameter)}
        cut.validate()?;
        let mut work=Work::new();let mut current=self.clone();
        for p in other.clip_planes()?{
            let Some(next)=current.clip_inner(p,cut,&mut work)? else{return Ok(None)};
            current=next;
        }
        Ok(Some(current))
    }
    /// A minus B, as separate convex pieces partitioned by supporting planes.
    /// Intended interiors are disjoint; the floating-point tolerance can
    /// perturb boundaries, so no exact zero-overlap guarantee is claimed.
    /// Successively split the remaining part by B's supporting half-spaces,
    /// keep each outside portion, then discard the final inside remainder.
    /// Not a welded surface union: decomposition interfaces remain separate
    /// faces and may coincide. Do not interpret all pieces as one manifold mesh.
    /// Epsilon policy and cut styling match intersection.
    pub fn difference_pieces(&self,other:&Self,cut:ConvexFaceStyle)->Result<Vec<Self>,ConvexError>{
        if self.epsilon!=other.epsilon{return Err(ConvexError::InvalidParameter)}
        cut.validate()?;
        let mut output=Vec::new();let mut work=Work::new();
        let mut remaining=Some(self.clone());
        for p in other.clip_planes()?{
            let Some(current)=remaining.take()else{break};
            if let Some(outside)=current.clip_inner(p.flipped(),cut,&mut work)?{
                if output.len()>=MAX_PIECES{return Err(ConvexError::Limit)}
                output.push(outside);
            }
            remaining=current.clip_inner(p,cut,&mut work)?;
        }
        Ok(output)
    }
    /// Export one closed triangle geometry with geometric flat face normals,
    /// linear vertex colors, and material groups in index-element units.
    /// Polygon faces with >3 vertices receive an interior center fan to retain
    /// every shared boundary edge, including collinear cap vertices.
    /// Every shared B-rep vertex is converted to f32 once; seams have exact
    /// equal positions. Rounding collapses/degeneracy/winding errors are rejected.
    pub fn to_mesh(&self)->Result<ConvexMesh,ConvexError>{
        let mut g=BufferGeometry::new();let mut groups=Vec::<GeometryGroup>::new();
        let mut actual=Vec::new();let mut unique=BTreeSet::new();
        for &p in &self.vertices{
            let v=to_vec(p)?;
            if !unique.insert(key(from_vec(v))){return Err(ConvexError::Precision)}
            actual.push(v);
        }
        for face in &self.faces{
            let start=g.indices.len();
            let n=plane_for(&self.vertices,face,self.epsilon)?.normal;
            let normal=to_vec(n)?;
            let base=g.positions.len() as u32;
            for &i in &face.vertices{
                g.positions.push(actual[i]);g.normals.push(normal);g.colors.push(face.style.color);
            }
            if face.vertices.len()==3{g.indices.extend([base,base+1,base+2]);}
            else{
                let center=to_vec(average(face.vertices.iter().map(|&i|self.vertices[i]),face.vertices.len()))?;
                let center_id=g.positions.len() as u32;
                g.positions.push(center);g.normals.push(normal);g.colors.push(face.style.color);
                for i in 0..face.vertices.len(){
                    g.indices.extend([center_id,base+i as u32,base+((i+1)%face.vertices.len()) as u32]);
                }
            }
            for t in g.indices[start..].chunks_exact(3){
                let a=from_vec(g.positions[t[0] as usize]);let b=from_vec(g.positions[t[1] as usize]);let c=from_vec(g.positions[t[2] as usize]);
                if dot(n,cross(sub(b,a),sub(c,a)))<=0.0{return Err(ConvexError::Precision)}
            }
            let count=g.indices.len()-start;
            if let Some(previous)=groups.last_mut(){
                if previous.material_index==face.style.material_index{previous.count+=count;continue}
            }
            groups.push(GeometryGroup{start,count,material_index:face.style.material_index});
        }
        g.validate()?;
        if !g.topology_report()?.is_closed(){return Err(ConvexError::Precision)}
        Ok(ConvexMesh{geometry:g,groups})
    }
}

/// One solid's closed mesh and its face-material runs. No UVs. Vertex colors
/// are present; consumers should enable vertex color use in the chosen materials.
#[derive(Clone,Debug,PartialEq)]
pub struct ConvexMesh{pub geometry:BufferGeometry,pub groups:Vec<GeometryGroup>}
impl ConvexMesh{
    /// Preserve flat face normals, colors and grouped indices for the existing
    /// typed material grouping path. This does not weld multiple difference pieces.
    pub fn into_geometry_data(self)->Result<BufferGeometryData,ConvexError>{
        self.geometry.validate()?;
        let BufferGeometry{positions,normals,uvs,colors,indices}=self.geometry;
        let mut data=BufferGeometryData::new();
        data.set_attribute("position",BufferAttribute::new(positions.into_iter().flat_map(|v|[v.x,v.y,v.z]).collect(),3,false)?)?;
        if !normals.is_empty(){data.set_attribute("normal",BufferAttribute::new(normals.into_iter().flat_map(|v|[v.x,v.y,v.z]).collect(),3,false)?)?;}
        if !uvs.is_empty(){data.set_attribute("uv",BufferAttribute::new(uvs.into_iter().flat_map(|v|[v.x,v.y]).collect(),2,false)?)?;}
        if !colors.is_empty(){data.set_attribute("color",BufferAttribute::new(colors.into_iter().flat_map(|v|v.to_array()).collect(),3,false)?)?;}
        data.set_index(Some(indices))?;
        for group in self.groups{data.add_group(group.start,group.count,group.material_index)?;}
        data.validate()?;Ok(data)
    }
}
