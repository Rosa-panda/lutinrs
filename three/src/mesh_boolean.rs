//! Finite-segment mesh Boolean for bounded embedded triangle solids.
//! Adaptive predicates, shared source-feature intersection identity, bounded
//! constrained face triangulation and separate geometric/corner data.
//! Output uses f32 geometry, so only genuine manifold-link edge contractions
//! may resolve representationally identical vertices; invalid outputs reject.
//! References: Manifold library architecture, Zhou et al. Mesh Arrangements
//! for Solid Geometry (2016), no algorithm source copied.
use crate::{BufferGeometry,Color,GeometryGroup,MeshCutPart,Vector2,Vector3};
use crate::mesh_boolean_predicates::*;
use std::{collections::{BTreeMap,BTreeSet,VecDeque},error::Error,fmt};
#[path="mesh_boolean_triangulate.rs"]
mod triangulate;

const MAX_INPUT:usize=300_000;
const MAX_CORNERS:usize=3_000_000;
const MAX_NODES:usize=1_000_000;
const MAX_OUTPUT:usize=333_333;
const MAX_FACE_FRAGMENTS:usize=4096;
const MAX_FRAGMENTS:usize=1_000_000;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum MeshBooleanOperation{Union,Intersection,Difference}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct MeshBooleanOptions{
    /// Model-space broad-phase margin and final source-plane agreement limit.
    /// Not a distance-welding radius; numerical predicates use a tighter
    /// scale-dependent roundoff guard.
    pub epsilon:f64,
    /// Upper work budget for all pair checks/partitions/classifications. This
    /// bounded scalar arrangement may reject dense/degenerate meshes.
    pub max_work:usize,
    pub left_material:usize,pub right_material:usize,pub cut_material:usize,
    /// Optional cut-surface color override for Difference's reversed right faces.
    pub cut_color:Option<Color>,
}
impl Default for MeshBooleanOptions{
    fn default()->Self{Self{epsilon:1e-6,max_work:50_000_000,left_material:0,right_material:1,cut_material:1,cut_color:None}}
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct MeshBooleanStats{
    pub intersecting_pairs:usize,pub surface_fragments:usize,pub geometric_vertices:usize,
    pub output_triangles:usize,pub work:usize,
    pub quantized_edge_collapses:usize,
    /// Local rounding sliver contractions, separately from exact-bit collisions.
    pub rounding_near_edge_collapses:usize,
    /// Contradictory, exactly same-bit sliver fragments removed before emission.
    pub discarded_conflicting_slivers:usize,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum MeshBooleanOperand{Left,Right}
/// Origin of one emitted vertex/corner, before material or normal reversal.
/// Barycentric coordinates refer to the three original ordered input indices.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct MeshBooleanCorner{
    pub operand:MeshBooleanOperand,pub face:usize,pub barycentric:[f64;3],
    pub flipped:bool,pub cut:bool,
}
#[derive(Clone,Debug,PartialEq)]
pub struct MeshBooleanResult{
    /// None is an actually empty volumetric result, not a failed Boolean.
    pub mesh:Option<MeshCutPart>,pub stats:MeshBooleanStats,
    /// One provenance record per output vertex. Empty result has no corners.
    pub corners:Vec<MeshBooleanCorner>,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum MeshBooleanError{
    InvalidParameter,Limit,Precision,NonManifold,SelfIntersection,AmbiguousClassification,
    Geometry(crate::GeometryError),Topology(crate::MeshCutError),Attribute(crate::AttributeError),
    UnsupportedAttribute(String),
}
impl fmt::Display for MeshBooleanError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"mesh surface Boolean: {self:?}")}}
impl Error for MeshBooleanError{}
impl From<crate::GeometryError> for MeshBooleanError{fn from(e:crate::GeometryError)->Self{Self::Geometry(e)}}
impl From<crate::MeshCutError> for MeshBooleanError{fn from(e:crate::MeshCutError)->Self{Self::Topology(e)}}
impl From<crate::AttributeError> for MeshBooleanError{fn from(e:crate::AttributeError)->Self{Self::Attribute(e)}}
use MeshBooleanError as E;
fn p(v:Vector3)->P{[f64::from(v.x),f64::from(v.y),f64::from(v.z)]}
fn vec3(p:P)->R<Vector3>{
    let v=Vector3::new(p[0]as f32,p[1]as f32,p[2]as f32);if v.is_finite(){Ok(v)}else{Err(E::Precision)}
}
fn bit_key(v:Vector3)->[u32;3]{v.to_array().map(|x|if x==0.0{0}else{x.to_bits()})}
fn topology(tris:&[Triangle],positions:&[P])->R<()>{
    let ids=tris.iter().map(|t|t.ids).collect::<Vec<_>>();
    crate::mesh_cut::validate_input(&ids,positions)?;
    Ok(())
}
struct Source<'a>{
    mesh:&'a BufferGeometry,triangles:Vec<Triangle>,index:TriangleIndex,
    originals:Vec<[usize;3]>,material:Vec<usize>,bounds:Bounds,
}
impl<'a> Source<'a>{
    fn new(
        mesh:&'a BufferGeometry,origin:P,materials:Option<&[usize]>,default:usize,t:Tolerance,work:&mut Work,
    )->R<Self>{
        mesh.validate()?;
        let count=mesh.indices.len()/3;
        if count==0||count>MAX_INPUT||mesh.positions.len()>MAX_CORNERS{return Err(E::Limit);}
        if materials.is_some_and(|v|v.len()!=count){return Err(E::InvalidParameter);}
        let mut vertices=Vec::new();let mut ids=Vec::with_capacity(mesh.positions.len());
        let mut map=BTreeMap::<[u32;3],usize>::new();
        for &v in &mesh.positions{
            let id=*map.entry(bit_key(v)).or_insert_with(||{let id=vertices.len();vertices.push(sub(p(v),origin));id});
            ids.push(id);
        }
        if vertices.len()>MAX_NODES{return Err(E::Limit);}
        let mut originals=Vec::with_capacity(count);let mut triangles=Vec::with_capacity(count);
        let mut material=Vec::with_capacity(count);
        for(i,&tri)in mesh.indices.as_chunks::<3>().0.iter().enumerate(){
            let tri=tri.map(|v|v as usize);let ids=tri.map(|i|ids[i]);
            if ids[0]==ids[1]||ids[1]==ids[2]||ids[0]==ids[2]{return Err(E::NonManifold);}
            triangles.push(Triangle::new(ids,ids.map(|i|vertices[i]),t)?);
            originals.push(tri);material.push(materials.map_or(default,|v|v[i]));
        }
        topology(&triangles,&vertices)?;
        let index=TriangleIndex::new(&triangles,work)?;
        validate_pairs(&triangles,&index,&vertices,t,work,None)?;
        let mut bounds=triangles[0].bounds;
        for tri in &triangles[1..]{bounds.include(tri.bounds);}
        let result=Self{mesh,triangles,index,originals,material,bounds};
        result.check_shell_orientation(t,work)?;
        Ok(result)
    }
    // A positive global volume alone can hide a reversed disconnected
    // shell. On every connected shell, probe the material on either face
    // side; a correctly oriented nested cavity also passes (negative side
    // lies in material). Features too thin to probe are rejected.
    fn check_shell_orientation(&self,t:Tolerance,work:&mut Work)->R<()>{
        let mut edges=BTreeMap::<(usize,usize),Vec<usize>>::new();
        for (i,face) in self.triangles.iter().enumerate(){
            let[a,b,c]=face.ids;
            for (x,y) in [(a,b),(b,c),(c,a)]{edges.entry((x.min(y),x.max(y))).or_default().push(i);}
        }
        let mut seen=vec![false;self.triangles.len()];
        for start in 0..seen.len(){
            if seen[start]{continue;}
            let mut q=VecDeque::new();q.push_back(start);seen[start]=true;
            while let Some(i)=q.pop_front(){
                let[a,b,c]=self.triangles[i].ids;
                for (x,y) in [(a,b),(b,c),(c,a)]{
                    for &next in edges.get(&(x.min(y),x.max(y))).ok_or(E::NonManifold)?{
                        if !seen[next]{seen[next]=true;q.push_back(next);}
                    }
                }
            }
            let tri=self.triangles[start];
            let center=centroid(&tri.p);
            let step=t.epsilon*4.0;
            let minus=locate(&self.triangles,&self.index,self.bounds,sub(center,mul(tri.normal,step)),t,work)?;
            let plus=locate(&self.triangles,&self.index,self.bounds,add(center,mul(tri.normal,step)),t,work)?;
            if !matches!(minus,Location::Inside)||!matches!(plus,Location::Outside){return Err(E::AmbiguousClassification);}
        }
        Ok(())
    }
    fn corner(&self,face:usize,position:P,flipped:bool,color_override:Option<Color>,t:Tolerance)->R<(Vector3,Vector2,Color,[f64;3])>{
        let tri=self.triangles[face];
        let mut w=if let Some(i)=tri.p.iter().position(|&p|p==position){
            let mut w=[0.0;3];w[i]=1.0;w
        }else{tri.weights(position)?};
        // An accepted geometric snap may move the final stored corner by
        // a small amount; check it remains on its original source triangle.
        if tri.plane.distance(position).abs()>t.epsilon||w.iter().any(|v|!v.is_finite()||*v< -1e-5||*v>1.00001){
            return Err(E::Precision);
        }
        for v in &mut w{*v=v.clamp(0.0,1.0);}
        let total=w.iter().sum::<f64>();if total==0.0{return Err(E::Precision);}
        for v in &mut w{*v/=total;}
        let ids=self.originals[face];
        let mut normal=if self.mesh.normals.is_empty(){tri.normal}else{
            let n=ids.map(|i|p(self.mesh.normals[i]));
            let sum=add(add(mul(n[0],w[0]),mul(n[1],w[1])),mul(n[2],w[2]));
            // Legacy authored zero normals have no direction; use the face
            // normal at that corner rather than emitting a nonunit normal.
            if len(sum)<=1e-12{tri.normal}else{unit(sum)?}
        };
        if flipped{normal=mul(normal,-1.0);}
        let uv=if self.mesh.uvs.is_empty(){Vector2::default()}else{
            let uv=ids.map(|i|self.mesh.uvs[i]);
            Vector2::new((0..3).map(|i|f64::from(uv[i].x)*w[i]).sum::<f64>()as f32,
                (0..3).map(|i|f64::from(uv[i].y)*w[i]).sum::<f64>()as f32)
        };
        let color=if let Some(c)=color_override{c}else if self.mesh.colors.is_empty(){Color::WHITE}else{
            let c=ids.map(|i|self.mesh.colors[i].to_array());
            let v:[f32;3]=std::array::from_fn(|k|(0..3).map(|i|f64::from(c[i][k])*w[i]).sum::<f64>()as f32);
            Color::linear(v[0],v[1],v[2])
        };
        if !uv.is_finite()||!color.is_finite(){return Err(E::Precision);}
        Ok((vec3(normal)?,uv,color,w))
    }
}
#[derive(Clone,Default)]
struct Constraints{
    points:BTreeSet<usize>,segments:BTreeSet<(usize,usize)>,
}
impl Constraints{
    fn point(&mut self,id:usize)->R<()>{
        self.points.insert(id);
        if self.points.len()>MAX_FACE_FRAGMENTS{return Err(E::Limit);}Ok(())
    }
    fn segment(&mut self,a:usize,b:usize)->R<()>{
        self.point(a)?;self.point(b)?;
        if a!=b{self.segments.insert((a.min(b),a.max(b)));}
        if self.segments.len()>MAX_FACE_FRAGMENTS{return Err(E::Limit);}Ok(())
    }
}
/// A point where two finite triangle features meet. Edges use geometric
/// source vertex identity, not corner/UV index or rounded spatial cells.
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
enum Feature{Vertex(usize),Edge(usize,usize),Face(usize)}
fn feature(tri:Triangle,face:usize,q:P,t:Tolerance)->Feature{
    for (i,&v) in tri.p.iter().enumerate(){
        if distance(q,v)<=t.weld(){return Feature::Vertex(tri.ids[i]);}
    }
    for i in 0..3{
        let j=(i+1)%3;
        if on_segment(q,tri.p[i],tri.p[j],t){
            let(a,b)=(tri.ids[i],tri.ids[j]);return Feature::Edge(a.min(b),a.max(b));
        }
    }
    Feature::Face(face)
}
struct Nodes{
    origin:P,t:Tolerance,points:Vec<P>,stored:Vec<Vector3>,
    originals:BTreeMap<(usize,usize),usize>,
    contacts:BTreeMap<(Feature,Feature),usize>,
    edge_points:[BTreeMap<(usize,usize),BTreeSet<usize>>;2],
    bits:BTreeMap<[u32;3],Vec<usize>>,
}
impl Nodes{
    fn new(origin:P,t:Tolerance)->Self{
        Self{origin,t,points:Vec::new(),stored:Vec::new(),originals:BTreeMap::new(),contacts:BTreeMap::new(),
            edge_points:std::array::from_fn(|_|BTreeMap::new()),bits:BTreeMap::new()}
    }
    fn add(&mut self,q:P,stored:Vector3,work:&mut Work)->R<usize>{
        let key=bit_key(stored);
        if let Some(ids)=self.bits.get(&key){
            work.take(ids.len())?;
            // Use the same endpoint separation as plane_slice/relation. A
            // wider test can fuse both ends of a real finite segment on
            // different source edges before the strict link check runs.
            for &id in ids{if distance(self.points[id],q)<=self.t.weld(){return Ok(id);}}
            // Distinct f64 intersections may round to the same public f32
            // position. Keep their topology separate in the arrangement;
            // only an actual contractible output edge can merge them later.
        }
        if self.points.len()>=MAX_NODES{return Err(E::Limit);}
        let id=self.points.len();self.points.push(q);self.stored.push(stored);self.bits.entry(key).or_default().push(id);Ok(id)
    }
    fn init_source(&mut self,source:&Source<'_>,which:usize,work:&mut Work)->R<()>{
        for (i,tri) in source.triangles.iter().enumerate(){
            work.take(3)?;
            for k in 0..3{
                let key=(which,tri.ids[k]);
                if self.originals.contains_key(&key){continue;}
                let point=source.mesh.positions[source.originals[i][k]];
                let id=self.add(tri.p[k],point,work)?;
                self.originals.insert(key,id);
            }
        }
        Ok(())
    }
    fn vertex(&self,which:usize,i:usize)->R<usize>{self.originals.get(&(which,i)).copied().ok_or(E::NonManifold)}
    fn contact(&mut self,a:Triangle,i:usize,b:Triangle,j:usize,q:P,work:&mut Work)->R<usize>{
        work.take(1)?;
        let fa=feature(a,i,q,self.t);let fb=feature(b,j,q,self.t);
        let key=(fa,fb);
        if matches!(fa,Feature::Face(_))&&matches!(fb,Feature::Face(_)){return Err(E::Precision);}
        let left=if let Feature::Vertex(id)=fa{Some(self.vertex(0,id)?)}else{None};
        let right=if let Feature::Vertex(id)=fb{Some(self.vertex(1,id)?)}else{None};
        if left.zip(right).is_some_and(|(x,y)|x!=y){return Err(E::Precision);}
        let id=if let Some(id)=left.or(right){id}
        else if let Some(&id)=self.contacts.get(&key){id}
        else{let stored=vec3(add(q,self.origin))?;self.add(q,stored,work)?};
        if distance(self.points[id],q)>self.t.weld()*8.0{return Err(E::Precision);}
        if self.contacts.insert(key,id).is_some_and(|old|old!=id){return Err(E::Precision);}
        for (which,f) in [(0,fa),(1,fb)]{
            if let Feature::Edge(x,y)=f{self.edge_points[which].entry((x,y)).or_default().insert(id);}
        }
        Ok(id)
    }
    // Two distinct original edges of one operand can meet only at their
    // common source vertex in an embedded input. A constructed node assigned
    // to both, which stores exactly that vertex, has no separately
    // representable position. Resolve its global identity once before any
    // source-face triangulation. Never alias two distinct authored vertices.
    fn resolve_dual_edges(&mut self,source:[&Source;2],constraints:[&mut[Constraints];2],work:&mut Work)->R<()>{
        let originals=self.originals.values().copied().collect::<BTreeSet<_>>();
        let mut aliases=BTreeMap::<usize,usize>::new();
        for which in 0..2{
            let mut memberships=BTreeMap::<usize,Vec<(usize,usize)>>::new();
            for (&edge,ids) in &self.edge_points[which]{work.take(ids.len())?;for &id in ids{memberships.entry(id).or_default().push(edge);}}
            for (id,edges) in memberships{
                if edges.len()<2{continue;}
                let common=[edges[0].0,edges[0].1].into_iter().find(|v|edges.iter().all(|e|e.0==*v||e.1==*v)).ok_or(E::Precision)?;
                let target=self.vertex(which,common)?;
                if id==target{continue;}
                if bit_key(self.stored[id])!=bit_key(self.stored[target])||originals.contains(&id){return Err(E::Precision);}
                if aliases.insert(id,target).is_some_and(|old|old!=target){return Err(E::Precision);}
            }
        }
        if aliases.is_empty(){return Ok(());}
        let map=|id:usize|aliases.get(&id).copied().unwrap_or(id);
        for (which,local) in constraints.into_iter().enumerate(){
            work.take(local.len())?;
            for (face,c) in local.iter_mut().enumerate(){
                work.take(c.points.len())?;
                if !c.points.iter().any(|id|aliases.contains_key(id)){continue;}
                let tri=source[which].triangles[face];
                for &id in &c.points{if aliases.contains_key(&id){let q=self.points[map(id)];let w=tri.weights(q)?;
                    if tri.plane.distance(q).abs()>self.t.epsilon||w.iter().any(|&v|!(-1e-5..=1.00001).contains(&v)){return Err(E::Precision);}
                }}
                c.points=c.points.iter().map(|&id|map(id)).collect();
                c.segments=c.segments.iter().filter_map(|&(a,b)|{let(a,b)=(map(a),map(b));(a!=b).then_some((a.min(b),a.max(b)))}).collect();
            }
        }
        for edges in &mut self.edge_points{for ids in edges.values_mut(){work.take(ids.len())?;*ids=ids.iter().map(|&id|map(id)).collect();}}
        Ok(())
    }
    fn propagate(&self,source:&Source<'_>,which:usize,constraints:&mut[Constraints],work:&mut Work)->R<()>{
        for (i,face) in source.triangles.iter().enumerate(){
            for k in 0..3{
                let(a,b)=(face.ids[k],face.ids[(k+1)%3]);
                if let Some(ids)=self.edge_points[which].get(&(a.min(b),a.max(b))){
                    work.take(ids.len())?;
                    for &id in ids{constraints[i].point(id)?;}
                }
            }
        }
        Ok(())
    }
}
fn intersection_constraints(a:&Source<'_>,b:&Source<'_>,nodes:&mut Nodes,t:Tolerance,work:&mut Work)
    ->R<(Vec<Constraints>,Vec<Constraints>,usize)>{
    let mut ap=vec![Constraints::default();a.triangles.len()];let mut bp=vec![Constraints::default();b.triangles.len()];
    if !a.bounds.overlaps(b.bounds,t.epsilon){return Ok((ap,bp,0));}
    let mut candidates=Vec::new();let mut count=0usize;
    for (i,&x) in a.triangles.iter().enumerate(){
        b.index.query(&b.triangles,x.bounds,t.epsilon,work,&mut candidates)?;
        candidates.sort_unstable();
        for &j in &candidates{
            work.take(1)?;let y=b.triangles[j];
            let (points,closed)=match relation(x,y,t)?{
                Relation::Disjoint=>continue,
                Relation::Contact(points)=>(points,false),
                Relation::Coplanar{poly,..}=>(poly,true),
            };
            let mut ids=Vec::with_capacity(points.len());
            for q in points{
                let id=nodes.contact(x,i,y,j,q,work)?;
                ap[i].point(id)?;bp[j].point(id)?;
                if ids.last()!=Some(&id){ids.push(id);}
            }
            if ids.len()>1&&ids.first()==ids.last(){ids.pop();}
            // Noncoplanar intersection is a finite segment; coplanar
            // overlap contributes its actual polygon perimeter. Never
            // cut beyond the actual contact region.
            for edge in ids.windows(2){ap[i].segment(edge[0],edge[1])?;bp[j].segment(edge[0],edge[1])?;}
            if closed&&ids.len()>2{
                let u=ids[0];let v=ids[ids.len()-1];ap[i].segment(u,v)?;bp[j].segment(u,v)?;
            }
            count+=1;
        }
    }
    nodes.propagate(a,0,&mut ap,work)?;nodes.propagate(b,1,&mut bp,work)?;
    nodes.resolve_dual_edges([a,b],[&mut ap,&mut bp],work)?;
    Ok((ap,bp,count))
}
fn occupancy(op:MeshBooleanOperation,a:bool,b:bool)->bool{
    match op{MeshBooleanOperation::Union=>a||b,MeshBooleanOperation::Intersection=>a&&b,MeshBooleanOperation::Difference=>a&&!b}
}
struct Fragment{ids:[usize;3],source:usize,face:usize,flipped:bool,material:usize,cut:bool,must_contract:bool}
/// Very thin but positive source partitions can have centroids within
/// the numerical proximity of a different supporting plane. Verify
/// classification of multiple interior points rather than pretending the
/// surfaces are coincident or selecting a preferred side.
fn classify_interior(other:&Source<'_>,corners:[P;3],t:Tolerance,work:&mut Work)->R<(Option<(bool,bool,bool)>,Option<(bool,bool,bool)>)>{
    let mut state=None;let mut confirmed=0;
    for weights in [[1.0/3.0;3],[0.6,0.2,0.2],[0.2,0.6,0.2],[0.2,0.2,0.6]]{
        let p=add(add(mul(corners[0],weights[0]),mul(corners[1],weights[1])),mul(corners[2],weights[2]));
        let inside=match locate_volume(&other.triangles,&other.index,other.bounds,p,t,work){
            Ok(Location::Inside)=>true,Ok(Location::Outside)=>false,
            Err(E::Precision)|Err(E::AmbiguousClassification)=>continue,
            Ok(Location::Surface(_, _))=>return Err(E::AmbiguousClassification),Err(e)=>return Err(e),
        };
        if state.is_some_and(|v|v!=inside){return Err(E::AmbiguousClassification);}
        state=Some(inside);confirmed+=1;
    }
    if confirmed<2{return Ok((None,state.map(|inside|(inside,inside,false))));}
    let inside=state.ok_or(E::AmbiguousClassification)?;Ok((Some((inside,inside,false)),None))
}
fn fragments(
    source:&Source<'_>,other:&Source<'_>,which:usize,constraints:&[Constraints],op:MeshBooleanOperation,
    options:MeshBooleanOptions,nodes:&Nodes,t:Tolerance,work:&mut Work,out:&mut Vec<Fragment>,total_fragments:&mut usize,
)->R<()>{
    type State=(bool,bool,bool);
    let mut pieces_all=Vec::<(usize,[usize;3],Option<State>,Option<State>,bool)>::new();
    let mut barriers=BTreeSet::new();
    for (i,tri) in source.triangles.iter().copied().enumerate(){
        let original=[nodes.vertex(which,tri.ids[0])?,nodes.vertex(which,tri.ids[1])?,nodes.vertex(which,tri.ids[2])?];
        let local=&constraints[i];
        let (pieces,protected)=if local.points.is_empty(){(vec![original],BTreeSet::new())}else{
            triangulate::triangulate(tri,which,original,&local.points,&local.segments,nodes,work)?
        };
        barriers.extend(protected);
        *total_fragments=(*total_fragments).checked_add(pieces.len()).filter(|&v|v<=MAX_FRAGMENTS).ok_or(E::Limit)?;
        for ids in pieces{
            let corners=ids.map(|id|nodes.points[id]);let center=centroid(&corners);
            let state=match locate(&other.triangles,&other.index,other.bounds,center,t,work){
                Ok(Location::Outside)=>Ok((Some((false,false,false)),None)),Ok(Location::Inside)=>Ok((Some((true,true,false)),None)),
                Ok(Location::Surface(n,j))=>{
                    let d=dot(tri.normal,n);
                    if d.abs()>=1.0-1e-8&&coplanar_triangles(tri,other.triangles[j])?{Ok((Some((d>0.0,d<0.0,true)),None))}
                    else{classify_interior(other,corners,t,work)}
                }
                Err(E::Precision)|Err(E::AmbiguousClassification)=>classify_interior(other,corners,t,work),
                Err(e)=>return Err(e),
            };
            let (state,weak,must_contract)=match state{
                Ok((state,weak))=>(state,weak,false),
                // A contradictory but same-bit sliver has no public area.
                // It may participate in topology only temporarily; an
                // emitted one must be removed by the strict link contraction.
                Err(E::AmbiguousClassification) if (0..3).any(|k|bit_key(nodes.stored[ids[k]])==bit_key(nodes.stored[ids[(k+1)%3]]))=>{
                    (None,None,true)
                }
                Err(e)=>return Err(e),
            };
            pieces_all.push((i,ids,state,weak,must_contract));
        }
    }
    // Only ambiguous regions need graph inference. A protected contact
    // segment separates occupancy; never infer across it. All available
    // reliable classifications in an uncut connected region must agree.
    if pieces_all.iter().any(|p|p.2.is_none()){
    let mut adjacency=BTreeMap::<(usize,usize),Vec<usize>>::new();
    for (i,(_,ids,_,_,_)) in pieces_all.iter().enumerate(){for k in 0..3{let(a,b)=(ids[k],ids[(k+1)%3]);let e=(a.min(b),a.max(b));if !barriers.contains(&e){adjacency.entry(e).or_default().push(i);}}}
    work.take(pieces_all.len().checked_mul(3).ok_or(E::Limit)?)?;
    let mut done=vec![false;pieces_all.len()];
    for i in 0..pieces_all.len(){
        if done[i]||pieces_all[i].2.is_some(){continue;}
        let mut queue=VecDeque::from([i]);done[i]=true;let mut unknown=vec![];let mut state=None;let mut weak_state=None;
        while let Some(j)=queue.pop_front(){
            work.take(1)?;
            let (_,ids,s,weak,_)=pieces_all[j];
            if let Some(w)=weak{if weak_state.is_some_and(|v|v!=w){return Err(E::AmbiguousClassification);}weak_state=Some(w);}
            if let Some(s)=s{if state.is_some_and(|v|v!=s){return Err(E::AmbiguousClassification);}state=Some(s);}else{unknown.push(j);}
            for k in 0..3{let(a,b)=(ids[k],ids[(k+1)%3]);let e=(a.min(b),a.max(b));if let Some(next)=adjacency.get(&e){if next.len()!=2{return Err(E::NonManifold);}for &n in next{if !done[n]{done[n]=true;queue.push_back(n);}}}}
        }
        let s=state.ok_or(E::AmbiguousClassification)?;
        if weak_state.is_some_and(|w|w!=s){return Err(E::AmbiguousClassification);}
        for j in unknown{pieces_all[j].2=Some(s);}
    }
    }
    for (i,ids,state,_,must_contract) in pieces_all{
        let(other_minus,other_plus,coincident)=state.ok_or(E::AmbiguousClassification)?;
        let (minus,plus)=if which==0{(occupancy(op,true,other_minus),occupancy(op,false,other_plus))}else{(occupancy(op,other_minus,true),occupancy(op,other_plus,false))};
        if minus==plus||which==1&&coincident{continue;}
        let flipped=!minus;
        let cut=op==MeshBooleanOperation::Difference&&which==1&&flipped;
        out.push(Fragment{ids,source:which,face:i,flipped,material:if cut{options.cut_material}else{source.material[i]},cut,must_contract});
        if out.len()>MAX_OUTPUT{return Err(E::Limit);}
    }
    Ok(())
}
/// Resolve f32 coordinate collisions only by genuine local manifold edge
/// contractions. The triangle-link condition prevents merging disconnected
/// shells or pinching a noncontractible edge. Corner provenance stays tied
/// to the precontraction f64 node, not a neighboring face's attributes.
fn quantized_faces(fragments:&[Fragment],nodes:&Nodes,sources:[&Source;2],work:&mut Work)->R<(Vec<Option<[usize;3]>>,usize,usize)>{
    let mut faces=fragments.iter().map(|f|Some(f.ids)).collect::<Vec<_>>();
    work.take(fragments.len().checked_mul(3).ok_or(E::Limit)?)?;
    let used=fragments.iter().flat_map(|f|f.ids).collect::<BTreeSet<_>>();
    let groups=nodes.bits.values().filter(|ids|ids.iter().filter(|id|used.contains(id)).count()>1).collect::<Vec<_>>();
    let originals=nodes.originals.values().copied().collect::<BTreeSet<_>>();
    let near=near_edges(&faces,nodes,&originals,work)?;
    if groups.is_empty()&&near.is_empty(){return Ok((faces,0,0));}
    let raw=fragments.iter().map(|f|if f.flipped{[f.ids[0],f.ids[2],f.ids[1]]}else{f.ids}).collect::<Vec<_>>();
    work.take(raw.len().checked_mul(3).ok_or(E::Limit)?)?;
    crate::mesh_cut::validate_input(&raw,&nodes.points)?;
    let mut collapsed=0usize;
    for ids in groups{
        loop{
            work.take(faces.len().checked_mul(3).ok_or(E::Limit)?)?;
            let members=ids.iter().copied().collect::<BTreeSet<_>>();
            let set=faces.iter().flatten().flat_map(|f|*f).filter(|id|members.contains(id)).collect::<BTreeSet<_>>();
            if set.len()<2{break;}
            let mut neighbors=BTreeMap::<usize,BTreeSet<usize>>::new();
            let mut opposite=BTreeMap::<(usize,usize),Vec<usize>>::new();
            for f in faces.iter().flatten(){
                for k in 0..3{
                    let u=f[k];if !set.contains(&u){continue;}
                    let (v,w)=(f[(k+1)%3],f[(k+2)%3]);
                    neighbors.entry(u).or_default().extend([v,w]);
                    if set.contains(&v){opposite.entry((u.min(v),u.max(v))).or_default().push(w);}
                }
            }
            let chosen=opposite.iter().find_map(|(&(u,v),opps)|{
                if opps.len()!=2||opps[0]==opps[1]{return None;}
                let link=neighbors.get(&u)?.intersection(neighbors.get(&v)?).copied().collect::<BTreeSet<_>>();
                (link==opps.iter().copied().collect()).then_some((u,v))
            });
            let Some((u,v))=chosen else{return Err(E::Precision);};
            work.take(faces.len())?;
            for entry in &mut faces{
                if let Some(f)=entry{
                    for id in f.iter_mut(){if *id==v{*id=u;}}
                    if f[0]==f[1]||f[1]==f[2]||f[2]==f[0]{*entry=None;}
                }
            }
            collapsed+=1;
            if collapsed>MAX_NODES{return Err(E::Limit);}
        }
    }
    let near_collapsed=contract_short_edges(&mut faces,fragments,nodes,sources,&originals,work)?;
    if faces.iter().all(Option::is_none){return Err(E::Precision);}
    Ok((faces,collapsed,near_collapsed))
}
// Public float-coordinate ULP distance, not an absolute weld radius.
fn ulp_key(v:f32)->u32{let b=if v==0.0{0}else{v.to_bits()};if b&0x8000_0000!=0{!b}else{b|0x8000_0000}}
fn near_ulp(a:Vector3,b:Vector3)->bool{
    bit_key(a)!=bit_key(b)&&a.to_array().into_iter().zip(b.to_array()).all(|(a,b)|ulp_key(a).abs_diff(ulp_key(b))<=4)
}
fn near_edges(faces:&[Option<[usize;3]>],nodes:&Nodes,originals:&BTreeSet<usize>,work:&mut Work)->R<BTreeSet<(usize,usize)>>{
    work.take(faces.len().checked_mul(3).ok_or(E::Limit)?)?;
    let mut result=BTreeSet::new();
    for face in faces.iter().flatten(){for k in 0..3{let (a,b)=(face[k],face[(k+1)%3]);
        if !(originals.contains(&a)&&originals.contains(&b))&&near_ulp(nodes.stored[a],nodes.stored[b]){result.insert((a.min(b),a.max(b)));}
    }}Ok(result)
}
fn represented_face_ok(ids:[usize;3],frag:&Fragment,nodes:&Nodes,sources:[&Source;2])->bool{
    let [a,b,c]=ids.map(|id|nodes.stored[id]);if (b-a).cross(c-a)==Vector3::ZERO{return false;}
    let points=ids.map(|id|sub(p(nodes.stored[id]),nodes.origin));
    let source=sources[frag.source].triangles[frag.face];
    if points.iter().any(|&p|source.plane.distance(p).abs()>nodes.t.epsilon){return false;}
    let Ok(tri)=Triangle::new(ids,points,nodes.t)else{return false;};dot(tri.normal,source.normal)>0.0
}
// Only actual adjacent constructed vertices within four public-f32 ULPs,
// with a very short edge relative to at least one incident face, may be contracted.
// No global distance welding or merging authored original-original features.
// Each replacement must preserve every previously valid incident face;
// all output topology, orientation and pair checks still run afterward.
fn contract_short_edges(faces:&mut[Option<[usize;3]>],fragments:&[Fragment],nodes:&Nodes,sources:[&Source;2],originals:&BTreeSet<usize>,work:&mut Work)->R<usize>{
    let mut count=0;let mut clusters=BTreeMap::<usize,([u32;3],[u32;3])>::new();
    loop{
        let edges=near_edges(faces,nodes,originals,work)?;if edges.is_empty(){break;}
        let members=edges.iter().flat_map(|&(a,b)|[a,b]).collect::<BTreeSet<_>>();
        let mut neighbors=BTreeMap::<usize,BTreeSet<usize>>::new();
        let mut incidents=BTreeMap::<usize,Vec<usize>>::new();let mut opposite=BTreeMap::<(usize,usize),Vec<usize>>::new();
        work.take(faces.len().checked_mul(3).ok_or(E::Limit)?)?;
        for (i,entry) in faces.iter().enumerate(){if let Some(f)=entry{for k in 0..3{
            let u=f[k];if !members.contains(&u){continue;}
            let(v,w)=(f[(k+1)%3],f[(k+2)%3]);neighbors.entry(u).or_default().extend([v,w]);incidents.entry(u).or_default().push(i);
            let edge=(u.min(v),u.max(v));if edges.contains(&edge){opposite.entry(edge).or_default().push(w);}
        }}}
        let mut chosen=None;
        for (&(u,v),opps) in &opposite{
            work.take(1)?;
            if opps.len()!=2||opps[0]==opps[1]{continue;}
            let link=neighbors.get(&u).ok_or(E::NonManifold)?.intersection(neighbors.get(&v).ok_or(E::NonManifold)?).copied().collect::<BTreeSet<_>>();
            if link!=opps.iter().copied().collect(){continue;}
            let length=distance(p(nodes.stored[u]),p(nodes.stored[v]));
            if opps.iter().all(|&w|length>distance(p(nodes.stored[u]),p(nodes.stored[w])).max(distance(p(nodes.stored[v]),p(nodes.stored[w])))*1e-5){continue;}
            let directions=if originals.contains(&v){[(v,u),(u,v)]}else{[(u,v),(v,u)]};
            for (keep,drop) in directions{
                if originals.contains(&drop){continue;}
                let keys=|id:usize|nodes.stored[id].to_array().map(ulp_key);
                let k=keys(keep);let d=keys(drop);
                let (kl,kh)=clusters.get(&keep).copied().unwrap_or((k,k));let (dl,dh)=clusters.get(&drop).copied().unwrap_or((d,d));
                let lo=std::array::from_fn(|i|kl[i].min(dl[i]));let hi=std::array::from_fn(|i|kh[i].max(dh[i]));
                if (0..3).any(|i|hi[i]-lo[i]>8){continue;}
                let affected=incidents.get(&drop).ok_or(E::NonManifold)?;work.take(affected.len())?;
                let mut admissible=true;
                for &i in affected{let f=faces[i].ok_or(E::NonManifold)?;
                    if f.contains(&keep){continue;}
                    let next=f.map(|id|if id==drop{keep}else{id});
                    if represented_face_ok(f,&fragments[i],nodes,sources)&&!represented_face_ok(next,&fragments[i],nodes,sources){admissible=false;break;}
                }
                if admissible{chosen=Some((keep,drop,lo,hi));break;}
            }
            if chosen.is_some(){break;}
        }
        let Some((keep,drop,lo,hi))=chosen else{break;};
        clusters.insert(keep,(lo,hi));clusters.remove(&drop);
        let affected=incidents.get(&drop).ok_or(E::NonManifold)?;work.take(affected.len())?;
        for &i in affected{if let Some(f)=&mut faces[i]{for id in f.iter_mut(){if *id==drop{*id=keep;}}if f[0]==f[1]||f[1]==f[2]||f[2]==f[0]{faces[i]=None;}}}
        count+=1;if count>MAX_NODES{return Err(E::Limit);}
    }
    Ok(count)
}
struct Output{
    mesh:BufferGeometry,groups:Vec<GeometryGroup>,tris:Vec<Triangle>,corners:Vec<MeshBooleanCorner>,
    normals:bool,uvs:bool,colors:bool,
}
impl Output{
    fn add(&mut self,ids:[usize;3],raw_ids:[usize;3],node:&Nodes,source:&Source<'_>,fragment:&Fragment,options:MeshBooleanOptions)->R<()>{
        if self.tris.len()>=MAX_OUTPUT{return Err(E::Limit);}
        let ids=if fragment.flipped{[ids[0],ids[2],ids[1]]}else{ids};
        let raw_ids=if fragment.flipped{[raw_ids[0],raw_ids[2],raw_ids[1]]}else{raw_ids};
        let points=ids.map(|id|sub(p(node.stored[id]),node.origin));
        let tri=Triangle::new(ids,points,node.t)?;
        let expected=source.triangles[fragment.face].normal;
        if dot(tri.normal,expected)*(if fragment.flipped{-1.0}else{1.0})<=0.0{return Err(E::Precision);}
        let group_start=self.mesh.indices.len();
        for (id,raw_id) in ids.into_iter().zip(raw_ids){
            let pos=node.stored[id];let local=sub(p(pos),node.origin);
            if source.triangles[fragment.face].plane.distance(local).abs()>node.t.epsilon{return Err(E::Precision);}
            let(n,uv,c,w)=source.corner(fragment.face,node.points[raw_id],fragment.flipped,if fragment.cut{options.cut_color}else{None},node.t)?;
            let vertex=self.mesh.positions.len()as u32;
            self.mesh.positions.push(pos);self.mesh.indices.push(vertex);
            self.corners.push(MeshBooleanCorner{
                operand:if fragment.source==0{MeshBooleanOperand::Left}else{MeshBooleanOperand::Right},
                face:fragment.face,barycentric:w,flipped:fragment.flipped,cut:fragment.cut,
            });
            if self.normals{self.mesh.normals.push(n);}
            if self.uvs{self.mesh.uvs.push(uv);}
            if self.colors{self.mesh.colors.push(c);}
        }
        if let Some(last)=self.groups.last_mut().filter(|g|g.material_index==fragment.material){last.count+=3;}
        else{self.groups.push(GeometryGroup{start:group_start,count:3,material_index:fragment.material});}
        self.tris.push(tri);Ok(())
    }
}

/// Compute original-mesh boundary fragments, not a sampled/voxel isosurface.
/// Supports nonconvex oriented embedded triangle inputs within explicit
/// numeric/work restrictions. Actual finite intersection segments and
/// coplanar overlap perimeters constrain each original face. Output may be empty, or is
/// checked for reversed edge pairing, connected vertex links, positive total
/// volume and bounded triangle self-intersection checks. Ambiguities reject.
/// This is not a proof of exact arithmetic or arbitrary-size robust CSG.
pub fn boolean_closed_mesh(
    left:&BufferGeometry,left_materials:Option<&[usize]>,
    right:&BufferGeometry,right_materials:Option<&[usize]>,
    operation:MeshBooleanOperation,options:MeshBooleanOptions,
)->R<MeshBooleanResult>{
    if !options.epsilon.is_finite()||options.epsilon<=0.0||options.max_work==0||options.max_work>500_000_000||
        options.cut_color.is_some_and(|c|c.to_array().into_iter().any(|v|!v.is_finite()||!(0.0..=1.0).contains(&v))){
        return Err(E::InvalidParameter);
    }
    left.validate()?;right.validate()?;
    let a=left.compute_bounding_box().ok_or(E::InvalidParameter)?;
    let b=right.compute_bounding_box().ok_or(E::InvalidParameter)?;
    let lo=[p(a.min),p(b.min)];let hi=[p(a.max),p(b.max)];
    let min=std::array::from_fn(|i|lo[0][i].min(lo[1][i]));
    let max=std::array::from_fn(|i|hi[0][i].max(hi[1][i]));
    let origin=add(min,mul(sub(max,min),0.5));
    let scale=len(sub(max,min));
    let round=(scale*1e-12).max(options.epsilon*1e-6);
    if !round.is_finite()||round*64.0>=options.epsilon{return Err(E::Precision);}
    let t=Tolerance{epsilon:options.epsilon,round};let mut work=Work::new(options.max_work);
    let lhs=Source::new(left,origin,left_materials,options.left_material,t,&mut work)?;
    let rhs=Source::new(right,origin,right_materials,options.right_material,t,&mut work)?;
    let mut nodes=Nodes::new(origin,t);
    nodes.init_source(&lhs,0,&mut work)?;nodes.init_source(&rhs,1,&mut work)?;
    let (ap,bp,pairs)=intersection_constraints(&lhs,&rhs,&mut nodes,t,&mut work)?;
    let mut fragments_out=Vec::new();let mut count=0;
    fragments(&lhs,&rhs,0,&ap,operation,options,&nodes,t,&mut work,&mut fragments_out,&mut count)?;
    fragments(&rhs,&lhs,1,&bp,operation,options,&nodes,t,&mut work,&mut fragments_out,&mut count)?;
    if fragments_out.is_empty(){
        return Ok(MeshBooleanResult{mesh:None,corners:Vec::new(),stats:MeshBooleanStats{intersecting_pairs:pairs,surface_fragments:count,work:work.used(),..Default::default()}});
    }
    let mut output=Output{mesh:BufferGeometry::new(),groups:Vec::new(),tris:Vec::new(),corners:Vec::new(),normals:true,
        uvs:!left.uvs.is_empty()||!right.uvs.is_empty(),
        colors:!left.colors.is_empty()||!right.colors.is_empty()||options.cut_color.is_some()};
    let (mapped,quantized_edge_collapses,rounding_near_edge_collapses)=quantized_faces(&fragments_out,&nodes,[&lhs,&rhs],&mut work)?;
    let discarded_conflicting_slivers=fragments_out.iter().filter(|f|f.must_contract).count();
    let mut unchanged=Vec::with_capacity(fragments_out.len());
    for (frag,ids) in fragments_out.iter().zip(mapped){
        let Some(ids)=ids else{continue;};
        if frag.must_contract{return Err(E::Precision);}
        let (source,local,operand)=if frag.source==0{(&lhs,&ap[frag.face],MeshBooleanOperand::Left)}
            else{(&rhs,&bp[frag.face],MeshBooleanOperand::Right)};
        work.take(3)?;
        output.add(ids,frag.ids,&nodes,source,frag,options)?;
        // With no constraints, fragments emits just the original node triple
        // in source face order. init_source maps distinct same-operand vertex
        // keys injectively. Require no reversal or remap and bit-identical
        // final local coordinates, so shared simplices and predicates agree.
        let intact=local.points.is_empty()&&!frag.flipped&&ids==frag.ids&&output.tris.last().is_some_and(|tri|{
            let original=&source.triangles[frag.face];
            (0..3).all(|k|tri.p[k].map(f64::to_bits)==original.p[k].map(f64::to_bits))
        });
        unchanged.push(intact.then_some(operand));
    }
    output.mesh.validate()?;
    if !output.mesh.topology_report()?.is_closed(){return Err(E::NonManifold);}
    let geometry_positions=nodes.stored.iter().copied().map(|v|sub(p(v),origin)).collect::<Vec<_>>();
    topology(&output.tris,&geometry_positions)?;
    let output_index=TriangleIndex::new(&output.tris,&mut work)?;
    validate_pairs(&output.tris,&output_index,&geometry_positions,t,&mut work,Some(&unchanged))?;
    let unique=output.tris.iter().flat_map(|t|t.ids).collect::<BTreeSet<_>>().len();
    let stats=MeshBooleanStats{intersecting_pairs:pairs,surface_fragments:count,geometric_vertices:unique,
        output_triangles:output.tris.len(),work:work.used(),quantized_edge_collapses,rounding_near_edge_collapses,discarded_conflicting_slivers};
    Ok(MeshBooleanResult{mesh:Some(MeshCutPart{geometry:output.mesh,groups:output.groups}),stats,corners:output.corners})
}
impl BufferGeometry{
    pub fn boolean_with(&self,other:&BufferGeometry,operation:MeshBooleanOperation,options:MeshBooleanOptions)->R<MeshBooleanResult>{
        boolean_closed_mesh(self,None,other,None,operation,options)
    }
}

