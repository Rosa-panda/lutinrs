//! Surface-fragment Boolean for two bounded embedded triangle solids.
//! This is independent of SDF and convex B-rep. Floating-point local face
//! partitions, geometric node/corner separation and strict output checks
//! form a conservative first mesh arrangement implementation. Near-coincident
//! and resource-exhausted cases fail explicitly rather than returning cracks.
//! References: Manifold library architecture, Zhou et al. Mesh Arrangements
//! for Solid Geometry (2016), no algorithm source copied.
use crate::{BufferGeometry,Color,GeometryGroup,MeshCutPart,Vector2,Vector3};
use crate::mesh_boolean_predicates::*;
use std::{collections::{BTreeMap,BTreeSet,VecDeque},error::Error,fmt};

const MAX_INPUT:usize=50_000;
const MAX_NODES:usize=300_000;
const MAX_OUTPUT:usize=333_333;
const MAX_FACE_FRAGMENTS:usize=4096;
const MAX_FRAGMENTS:usize=200_000;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum MeshBooleanOperation{Union,Intersection,Difference}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct MeshBooleanOptions{
    /// Absolute minimum reliably separable feature size in model coordinates.
    pub epsilon:f64,
    /// Upper work budget for all pair checks/partitions/classifications. This
    /// first scalar arrangement is not suitable for huge production meshes.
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
        if count==0||count>MAX_INPUT||mesh.positions.len()>MAX_NODES{return Err(E::Limit);}
        if materials.is_some_and(|v|v.len()!=count){return Err(E::InvalidParameter);}
        let mut vertices=Vec::new();let mut ids=Vec::with_capacity(mesh.positions.len());
        let mut map=BTreeMap::<[u32;3],usize>::new();
        for &v in &mesh.positions{
            let id=*map.entry(bit_key(v)).or_insert_with(||{let id=vertices.len();vertices.push(sub(p(v),origin));id});
            ids.push(id);
        }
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
        validate_pairs(&triangles,&index,&vertices,t,work)?;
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
struct Constraints { planes:Vec<Plane>, anchors:Vec<P> }
impl Constraints {
    fn anchor(&mut self,p:P,t:Tolerance,work:&mut Work)->R<()>{
        work.take(self.anchors.len())?;
        if self.anchors.iter().any(|&q|distance(p,q)<=t.weld()){return Ok(());}
        if self.anchors.len()>=MAX_FACE_FRAGMENTS{return Err(E::Limit);}
        self.anchors.push(p);Ok(())
    }
}
fn add_plane(planes:&mut Vec<Plane>,p:Plane,t:Tolerance,work:&mut Work)->R<()>{
    work.take(planes.len())?;
    if planes.iter().any(|&q|len(cross(p.normal,q.normal))<=1e-12&&q.distance(p.point).abs()<=t.round){return Ok(());}
    if planes.len()>=MAX_FACE_FRAGMENTS{return Err(E::Limit);}
    planes.push(p);Ok(())
}
fn intersection_constraints(a:&Source<'_>,b:&Source<'_>,t:Tolerance,work:&mut Work)
    ->R<(Vec<Constraints>,Vec<Constraints>,usize)>{
    let mut ap=vec![Constraints::default();a.triangles.len()];let mut bp=vec![Constraints::default();b.triangles.len()];
    if !a.bounds.overlaps(b.bounds,t.epsilon){return Ok((ap,bp,0));}
    let mut order=(0..b.triangles.len()).collect::<Vec<_>>();
    order.sort_unstable_by(|&i,&j|b.triangles[i].bounds.min[0].total_cmp(&b.triangles[j].bounds.min[0]));
    let mut rank=vec![0;order.len()];for (r,&i) in order.iter().enumerate(){rank[i]=r;}
    let mut candidates=Vec::new();let mut n=0usize;
    for (i,&x) in a.triangles.iter().enumerate(){
        b.index.query(&b.triangles,x.bounds,t.epsilon,work,&mut candidates)?;
        // Maintain the same prior sweep order for narrow-phase anchor
        // registration and plane clipping, independent of tree traversal.
        candidates.sort_unstable_by_key(|&i|rank[i]);
        for &j in &candidates{
            work.take(1)?;let y=b.triangles[j];
            match relation(x,y,t)?{
                Relation::Disjoint=>{},
                Relation::Contact(points)=>{
                    if points.len()==2{
                        add_plane(&mut ap[i].planes,y.plane,t,work)?;add_plane(&mut bp[j].planes,x.plane,t,work)?;
                    }
                    for p in points{ap[i].anchor(p,t,work)?;bp[j].anchor(p,t,work)?;}
                    n+=1;
                }
                Relation::Coplanar{poly,area}=>{
                    if poly.len()>=2||area>0.0{
                        // Coplanar coverage changes at the opposite triangle
                        // perimeter, not at its (coincident) supporting plane.
                        for k in 0..3{
                            add_plane(&mut ap[i].planes,Plane::curtain(y.p[k],y.p[(k+1)%3],x.normal)?,t,work)?;
                            add_plane(&mut bp[j].planes,Plane::curtain(x.p[k],x.p[(k+1)%3],y.normal)?,t,work)?;
                        }
                    }
                    for p in poly{ap[i].anchor(p,t,work)?;bp[j].anchor(p,t,work)?;}
                    n+=1;
                }
            }
        }
    }
    Ok((ap,bp,n))
}
fn occupancy(op:MeshBooleanOperation,a:bool,b:bool)->bool{
    match op{MeshBooleanOperation::Union=>a||b,MeshBooleanOperation::Intersection=>a&&b,MeshBooleanOperation::Difference=>a&&!b}
}
struct Fragment{points:Vec<P>,source:usize,face:usize,flipped:bool,material:usize,cut:bool}
fn fragments(
    source:&Source<'_>,other:&Source<'_>,which:usize,planes:&[Constraints],op:MeshBooleanOperation,
    options:MeshBooleanOptions,t:Tolerance,work:&mut Work,out:&mut Vec<Fragment>,total_fragments:&mut usize,
)->R<()>{
    for (i,tri) in source.triangles.iter().copied().enumerate(){
        let mut polygons=vec![tri.p.to_vec()];
        for &plane in &planes[i].planes{
            let mut next=Vec::new();
            for poly in polygons{
                work.take(poly.len())?;
                let mut positive=false;let mut negative=false;
                for &p in &poly{
                    let d=plane.distance(p);positive|=d>t.round;negative|=d< -t.round;
                }
                if positive&&negative{
                    let a=clip(&poly,plane,true,t)?;let b=clip(&poly,plane,false,t)?;
                    if a.len()<3||b.len()<3{return Err(E::Precision);}
                    next.push(a);next.push(b);
                }else{next.push(poly);}
                if next.len()>MAX_FACE_FRAGMENTS{return Err(E::Limit);}
            }
            polygons=next;
        }
        *total_fragments=(*total_fragments).checked_add(polygons.len()).filter(|&v|v<=MAX_FRAGMENTS).ok_or(E::Limit)?;
        for points in polygons{
            let center=centroid(&points);
            let (other_minus,other_plus,coincident)=match locate(&other.triangles,&other.index,other.bounds,center,t,work)?{
                Location::Outside=>(false,false,false),Location::Inside=>(true,true,false),
                Location::Surface(n)=>{
                    let d=dot(tri.normal,n);
                    if d.abs()<1.0-1e-8{return Err(E::AmbiguousClassification);}
                    (d>0.0,d<0.0,true)
                }
            };
            let (minus,plus)=if which==0{
                (occupancy(op,true,other_minus),occupancy(op,false,other_plus))
            }else{
                (occupancy(op,other_minus,true),occupancy(op,other_plus,false))
            };
            if minus==plus||which==1&&coincident{continue;}
            let flipped=!minus;
            let cut=op==MeshBooleanOperation::Difference&&which==1&&flipped;
            out.push(Fragment{points,source:which,face:i,flipped,material:if cut{options.cut_material}else{source.material[i]},cut});
            if out.len()>MAX_FRAGMENTS{return Err(E::Limit);}
        }
    }
    Ok(())
}
struct Nodes{
    origin:P,t:Tolerance,points:Vec<P>,stored:Vec<Vector3>,
    cells:BTreeMap<[i64;3],Vec<usize>>,bits:BTreeMap<[u32;3],usize>,
}
impl Nodes{
    fn new(origin:P,t:Tolerance)->Self{Self{origin,t,points:Vec::new(),stored:Vec::new(),cells:BTreeMap::new(),bits:BTreeMap::new()}}
    fn register(&mut self,q:P,work:&mut Work)->R<usize>{
        let grid=q.map(|x|(x/self.t.epsilon).floor());
        if grid.iter().any(|x|!x.is_finite()||x.abs()>9e15){return Err(E::Precision);}
        let grid=grid.map(|x|x as i64);
        let mut canonical=None;
        for x in -1..=1{for y in -1..=1{for z in -1..=1{
            if let Some(ids)=self.cells.get(&[grid[0]+x,grid[1]+y,grid[2]+z]){
                for &id in ids{
                    work.take(1)?;
                    let d=distance(self.points[id],q);
                    if d<=self.t.weld(){
                        if canonical.is_some_and(|v|v!=id){return Err(E::Precision);}
                        canonical=Some(id);
                    }else if d<=self.t.epsilon {
                        // A near-but-not-equal feature is not merged.
                        return Err(E::Precision);
                    }
                }
            }
        }}}
        if let Some(id)=canonical{return Ok(id);}
        if self.points.len()>=MAX_NODES{return Err(E::Limit);}
        let stored=vec3(add(q,self.origin))?;
        let key=bit_key(stored);
        if self.bits.contains_key(&key){return Err(E::Precision);}
        let id=self.points.len();self.points.push(q);self.stored.push(stored);
        self.cells.entry(grid).or_default().push(id);self.bits.insert(key,id);
        Ok(id)
    }
}
/// Insert all retained geometric vertices along each polygon edge before
/// triangulation. Extra line cuts can extend beyond the finite triangle
/// intersection; this conforms adjacent faces without losing source UV seams.
fn repair_ring(ids:&[usize],nodes:&Nodes,sorted:&[Vec<usize>;3],work:&mut Work)->R<Vec<usize>>{
    let mut out=Vec::new();
    for (i,&a) in ids.iter().enumerate(){
        let b=ids[(i+1)%ids.len()];
        if a==b{return Err(E::Precision);}
        let p=nodes.points[a];let q=nodes.points[b];let d=sub(q,p);
        let axis=(0..3).max_by(|&i,&j|d[i].abs().total_cmp(&d[j].abs())).ok_or(E::Precision)?;
        let den=dot(d,d);
        if den<=nodes.t.epsilon*nodes.t.epsilon{return Err(E::Precision);}
        let lo=p[axis].min(q[axis])-nodes.t.epsilon;
        let hi=p[axis].max(q[axis])+nodes.t.epsilon;
        let order=&sorted[axis];
        let start=order.partition_point(|&k|nodes.points[k][axis]<lo);
        let end=order.partition_point(|&k|nodes.points[k][axis]<=hi);
        let mut inserts=Vec::new();
        work.take(end-start)?;
        for &k in &order[start..end]{
            if k==a||k==b{continue;}
            let v=nodes.points[k];
            let u=dot(sub(v,p),d)/den;
            if u<=0.0||u>=1.0{continue;}
            let dist=distance(v,add(p,mul(d,u)));
            if dist<=nodes.t.weld(){inserts.push((u,k));}
            else if dist<=nodes.t.epsilon{return Err(E::Precision);}
        }
        inserts.sort_unstable_by(|a,b|a.0.total_cmp(&b.0));
        if inserts.windows(2).any(|w|distance(nodes.points[w[0].1],nodes.points[w[1].1])<=nodes.t.epsilon){return Err(E::Precision);}
        out.push(a);out.extend(inserts.into_iter().map(|(_,k)|k));
        if out.len()>MAX_FACE_FRAGMENTS{return Err(E::Limit);}
    }
    let unique=out.iter().copied().collect::<BTreeSet<_>>();
    if unique.len()!=out.len()||out.len()<3{return Err(E::Precision);}
    Ok(out)
}
/// Deterministic constrained ear triangulation of a retained convex face
/// partition, preserving every conformed boundary edge and avoiding a new
/// center vertex when the represented geometry has reliable positive ears.
/// An ambiguous thin/near-collinear fan falls back to the existing strictly
/// validated center construction; budget exhaustion is not swallowed.
fn triangulate_retained_ring(ring:&[usize],nodes:&Nodes,normal:P,work:&mut Work)->R<Option<Vec<[usize;3]>>>{
    if ring.len()==3{return Ok(Some(vec![[ring[0],ring[1],ring[2]]]));}
    let point=|id:usize|sub(p(nodes.stored[id]),nodes.origin);
    let mut ids=ring.to_vec();let mut result=Vec::with_capacity(ring.len()-2);
    while ids.len()>3{
        let mut selected=None;
        for i in 0..ids.len(){
            work.take(1)?;
            let n=ids.len();let ear=[ids[(i+n-1)%n],ids[i],ids[(i+1)%n]];
            let tri=ear.map(point);
            let face=match Triangle::new(ear,tri,nodes.t){Ok(v)=>v,Err(E::Precision)=>continue,Err(e)=>return Err(e)};
            if dot(face.normal,normal)<=0.0{continue;}
            // Use edge-normal distances to reject a potential ear whose
            // diagonal would contain another retained corner, or whose
            // interior includes a corner due to numeric nonconvexity.
            let mut blocked=false;
            for &id in &ids{
                if ear.contains(&id){continue;}
                work.take(1)?;
                let q=point(id);
                let inside=(0..3).all(|k|{
                    let a=tri[k];let b=tri[(k+1)%3];let edge=sub(b,a);
                    dot(normal,cross(edge,sub(q,a)))>= -nodes.t.weld()*len(edge)
                });
                if inside{blocked=true;break;}
            }
            if !blocked{selected=Some((i,ear));break;}
        }
        let Some((i,ear))=selected else{return Ok(None);};
        result.push(ear);ids.remove(i);
    }
    let final_ids=[ids[0],ids[1],ids[2]];
    match Triangle::new(final_ids,final_ids.map(point),nodes.t){
        Ok(face)if dot(face.normal,normal)>0.0=>result.push(final_ids),
        Ok(_)|Err(E::Precision)=>return Ok(None),
        Err(e)=>return Err(e),
    }
    Ok(Some(result))
}
struct Output{
    mesh:BufferGeometry,groups:Vec<GeometryGroup>,tris:Vec<Triangle>,corners:Vec<MeshBooleanCorner>,
    normals:bool,uvs:bool,colors:bool,
}
impl Output{
    fn add(&mut self,ids:[usize;3],node:&Nodes,source:&Source<'_>,fragment:&Fragment,options:MeshBooleanOptions)->R<()>{
        if self.tris.len()>=MAX_OUTPUT{return Err(E::Limit);}
        let ids=if fragment.flipped{[ids[0],ids[2],ids[1]]}else{ids};
        let points=ids.map(|id|sub(p(node.stored[id]),node.origin));
        let tri=Triangle::new(ids,points,node.t)?;
        let expected=source.triangles[fragment.face].normal;
        if dot(tri.normal,expected)*(if fragment.flipped{-1.0}else{1.0})<=0.0{return Err(E::Precision);}
        let group_start=self.mesh.indices.len();
        for id in ids{
            let pos=node.stored[id];let local=sub(p(pos),node.origin);
            let(n,uv,c,w)=source.corner(fragment.face,local,fragment.flipped,if fragment.cut{options.cut_color}else{None},node.t)?;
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
/// numeric/work restrictions. Coplanar polygons are partitioned per opposite
/// edge and coincident ownership is deterministic. Output may be empty, or is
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
    let (ap,bp,pairs)=intersection_constraints(&lhs,&rhs,t,&mut work)?;
    let mut fragments_out=Vec::new();let mut count=0;
    fragments(&lhs,&rhs,0,&ap,operation,options,t,&mut work,&mut fragments_out,&mut count)?;
    fragments(&rhs,&lhs,1,&bp,operation,options,t,&mut work,&mut fragments_out,&mut count)?;
    if fragments_out.is_empty(){
        return Ok(MeshBooleanResult{mesh:None,corners:Vec::new(),stats:MeshBooleanStats{intersecting_pairs:pairs,surface_fragments:count,work:work.used(),..Default::default()}});
    }
    let mut nodes=Nodes::new(origin,t);
    // Pairwise intersections produced a single set of anchor coordinates
    // handed to both source faces. Register retained boundary anchors before
    // independently clipped polygon corners, then conform all boundary edges.
    for frag in &fragments_out{
        let anchors=if frag.source==0{&ap[frag.face].anchors}else{&bp[frag.face].anchors};
        for &q in anchors{
            work.take(frag.points.len())?;
            if frag.points.iter().enumerate().any(|(i,&p)|on_segment(q,p,frag.points[(i+1)%frag.points.len()],t)){
                nodes.register(q,&mut work)?;
            }
        }
    }
    let mut rings=Vec::with_capacity(fragments_out.len());
    for frag in &fragments_out{
        let mut ring=Vec::with_capacity(frag.points.len());
        for &q in &frag.points{
            let id=nodes.register(q,&mut work)?;
            if ring.last()!=Some(&id){ring.push(id);}
        }
        if ring.len()>1&&ring.first()==ring.last(){ring.pop();}
        if ring.len()<3{return Err(E::Precision);}
        rings.push(ring);
    }
    let sorted:[Vec<usize>;3]=std::array::from_fn(|axis|{
        let mut ids=(0..nodes.points.len()).collect::<Vec<_>>();
        ids.sort_unstable_by(|&a,&b|nodes.points[a][axis].total_cmp(&nodes.points[b][axis]));ids
    });
    let mut repaired=Vec::with_capacity(rings.len());
    for ids in &rings{repaired.push(repair_ring(ids,&nodes,&sorted,&mut work)?);}
    let mut output=Output{mesh:BufferGeometry::new(),groups:Vec::new(),tris:Vec::new(),corners:Vec::new(),normals:true,
        uvs:!left.uvs.is_empty()||!right.uvs.is_empty(),
        colors:!left.colors.is_empty()||!right.colors.is_empty()||options.cut_color.is_some()};
    for (frag,ring) in fragments_out.iter().zip(&repaired){
        let source=if frag.source==0{&lhs}else{&rhs};
        work.take(ring.len())?;
        if ring.len()==3{
            output.add([ring[0],ring[1],ring[2]],&nodes,source,frag,options)?;
        }else if let Some(triangles)=triangulate_retained_ring(ring,&nodes,source.triangles[frag.face].normal,&mut work)?{
            for ids in triangles{output.add(ids,&nodes,source,frag,options)?;}
        }else{
            // A conservative fallback for ambiguous clipped corner layouts.
            // A convex cell remains convex when conforming boundary points
            // are inserted. The center fan preserves all boundary edges.
            let center=mul(ring.iter().map(|&id|nodes.points[id]).fold([0.0;3],add),1.0/ring.len()as f64);
            let before=nodes.points.len();let mid=nodes.register(center,&mut work)?;
            if mid!=before{return Err(E::Precision);}
            for j in 0..ring.len(){output.add([ring[j],ring[(j+1)%ring.len()],mid],&nodes,source,frag,options)?;}
        }
    }
    output.mesh.validate()?;
    if !output.mesh.topology_report()?.is_closed(){return Err(E::NonManifold);}
    let geometry_positions=nodes.stored.iter().copied().map(|v|sub(p(v),origin)).collect::<Vec<_>>();
    topology(&output.tris,&geometry_positions)?;
    let output_index=TriangleIndex::new(&output.tris,&mut work)?;
    validate_pairs(&output.tris,&output_index,&geometry_positions,t,&mut work)?;
    let stats=MeshBooleanStats{intersecting_pairs:pairs,surface_fragments:count,geometric_vertices:nodes.points.len(),
        output_triangles:output.tris.len(),work:work.used()};
    Ok(MeshBooleanResult{mesh:Some(MeshCutPart{geometry:output.mesh,groups:output.groups}),stats,corners:output.corners})
}
impl BufferGeometry{
    pub fn boolean_with(&self,other:&BufferGeometry,operation:MeshBooleanOperation,options:MeshBooleanOptions)->R<MeshBooleanResult>{
        boolean_closed_mesh(self,None,other,None,operation,options)
    }
}
