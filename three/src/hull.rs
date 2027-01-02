//! Bounded incremental 3D convex hull, independent implementation.
//! Public API comparison: pinned Three.js r188 ConvexHull/ConvexGeometry.
//! This is not the upstream Quickhull implementation or exact mesh CSG.
use crate::{AdditionalObject,BufferGeometry,ConvexError,ConvexFaceStyle,ConvexSolid,Matrix4,Node,Ray,Scene,Vector3};
use std::{collections::{BTreeMap,BTreeSet},ops::Deref};
type P=[f64;3];
const MAX_POINTS:usize=16_384;
const MAX_FACES:usize=4096;
const MAX_WORK:usize=25_000_000;
fn p(v:Vector3)->P{[v.x as f64,v.y as f64,v.z as f64]}
fn sub(a:P,b:P)->P{std::array::from_fn(|i|a[i]-b[i])}
fn add(a:P,b:P)->P{std::array::from_fn(|i|a[i]+b[i])}
fn mul(a:P,k:f64)->P{a.map(|v|v*k)}
fn dot(a:P,b:P)->f64{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn cross(a:P,b:P)->P{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn len(a:P)->f64{dot(a,a).sqrt()}
fn unit(a:P)->Result<P,ConvexError>{let n=len(a);if !n.is_finite()||n==0.0{return Err(ConvexError::Degenerate);}Ok(mul(a,1.0/n))}
fn vec3(v:P)->Result<Vector3,ConvexError>{let out=Vector3::new(v[0]as f32,v[1]as f32,v[2]as f32);if !out.is_finite(){return Err(ConvexError::Precision);}Ok(out)}
#[derive(Clone,Debug,PartialEq)]
pub struct HullFace{pub indices:[usize;3],pub normal:Vector3}
#[derive(Clone,Debug,PartialEq)]
struct Face{ids:[usize;3],normal:P}
impl Face{
    fn new(points:&[P],ids:[usize;3],inside:P,epsilon:f64,orient:bool)->Result<Self,ConvexError>{
        let mut ids=ids;let a=points[ids[0]];let b=points[ids[1]];let c=points[ids[2]];
        let x=sub(b,a);let y=sub(c,a);let z=cross(x,y);
        let max_edge=len(x).max(len(y)).max(len(sub(c,b)));
        if len(z)<=epsilon*max_edge||max_edge<=epsilon{return Err(ConvexError::Degenerate);}
        let mut normal=unit(z)?;let d=dot(normal,sub(inside,a));
        if orient&&d>0.0{ids.swap(1,2);normal=mul(normal,-1.0);}
        if dot(normal,sub(inside,a))>= -epsilon{return Err(ConvexError::Precision);}
        Ok(Self{ids,normal})
    }
    fn distance(&self,points:&[P],v:P)->f64{dot(self.normal,sub(v,points[self.ids[0]]))}
}
/// Empty hull until a successful construction. Rebuild is transactional.
/// The tolerance has world-distance units; all accepted input points are
/// checked against every output supporting face before replacing this hull.
#[derive(Clone,Debug,Default,PartialEq)]
pub struct ConvexHull{vertices:Vec<Vector3>,triangles:Vec<HullFace>,planes:Vec<(P,P)>,epsilon:f64}
impl ConvexHull{
    pub fn new()->Self{Self::default()}
    pub fn is_empty(&self)->bool{self.vertices.is_empty()}
    pub fn tolerance(&self)->f64{self.epsilon}
    pub fn vertices(&self)->&[Vector3]{&self.vertices}
    pub fn faces(&self)->&[HullFace]{&self.triangles}
    #[doc(alias="makeEmpty")]
    pub fn make_empty(&mut self){*self=Self::new();}
    pub fn from_points(input:&[Vector3])->Result<Self,ConvexError>{
        if input.len()<4||input.len()>MAX_POINTS||input.iter().any(|v|!v.is_finite()){return Err(ConvexError::InvalidParameter);}
        let mut min=p(input[0]);let mut max=min;for &v in input{let q=p(v);for i in 0..3{min[i]=min[i].min(q[i]);max[i]=max[i].max(q[i]);}}
        let extent=sub(max,min).into_iter().fold(0.0f64,f64::max);
        Self::with_tolerance(input,extent*1e-7)
    }
    pub fn with_tolerance(input:&[Vector3],epsilon:f64)->Result<Self,ConvexError>{
        if input.len()<4||input.len()>MAX_POINTS||!epsilon.is_finite()||epsilon<=0.0||!input.iter().all(|v|v.is_finite()){return Err(ConvexError::InvalidParameter);}
        let mut seen=BTreeSet::new();let points:Vec<_>=input.iter().copied().filter(|v|seen.insert(p(*v).map(|x|if x==0.0{0}else{x.to_bits()}))).map(p).collect();
        if points.len()<4{return Err(ConvexError::Degenerate);}
        // Select a wide, nondegenerate initial tetrahedron: extreme axis,
        // furthest line distance, then furthest supporting-plane distance.
        let mut axis=0;let mut extremes=[(0usize,0usize);3];
        for i in 0..3{
            for j in 1..points.len(){
                if points[j][i]<points[extremes[i].0][i]{extremes[i].0=j;}
                if points[j][i]>points[extremes[i].1][i]{extremes[i].1=j;}
            }
            if points[extremes[i].1][i]-points[extremes[i].0][i]>points[extremes[axis].1][axis]-points[extremes[axis].0][axis]{axis=i;}
        }
        let (a,b)=extremes[axis];let direction=sub(points[b],points[a]);let ab=len(direction);
        if ab<=epsilon{return Err(ConvexError::Degenerate);}
        let mut c=a;let mut widest=0.0;for (i,&q) in points.iter().enumerate(){let d=len(cross(sub(q,points[a]),direction))/ab;if d>widest{widest=d;c=i;}}
        if widest<=epsilon{return Err(ConvexError::Degenerate);}
        let normal=unit(cross(direction,sub(points[c],points[a])))?;
        let mut d=a;let mut thick=0.0;for (i,&q) in points.iter().enumerate(){let t=dot(normal,sub(q,points[a])).abs();if t>thick{thick=t;d=i;}}
        if thick<=epsilon{return Err(ConvexError::Degenerate);}
        let inside=mul(add(add(points[a],points[b]),add(points[c],points[d])),0.25);
        let mut faces=Vec::with_capacity(4);for ids in [[a,b,c],[a,d,b],[b,d,c],[c,d,a]]{faces.push(Face::new(&points,ids,inside,epsilon,true)?);}
        let mut work=MAX_WORK;
        for (i,&q) in points.iter().enumerate(){
            if [a,b,c,d].contains(&i){continue;}
            work=work.checked_sub(faces.len()).ok_or(ConvexError::Limit)?;
            let visible:Vec<_>=faces.iter().map(|face|face.distance(&points,q)>epsilon).collect();
            if !visible.iter().any(|&v|v){continue;}
            // Cancel opposite directed internal edges of the removed patch.
            let mut horizon=BTreeMap::<(usize,usize),(usize,usize)>::new();
            for (f,&remove) in faces.iter().zip(&visible){if remove{
                for k in 0..3{
                    let u=f.ids[k];let v=f.ids[(k+1)%3];let key=(u.min(v),u.max(v));
                    if let Some(old)=horizon.remove(&key){if old!=(v,u){return Err(ConvexError::NonManifold);}}
                    else{horizon.insert(key,(u,v));}
                }
            }}
            if horizon.len()<3{return Err(ConvexError::NonManifold);}
            let mut successors=BTreeMap::new();let mut incoming=BTreeSet::new();
            for &(u,v) in horizon.values(){if successors.insert(u,v).is_some()||!incoming.insert(v){return Err(ConvexError::Precision);}}
            let start=*successors.keys().next().ok_or(ConvexError::NonManifold)?;
            let mut cursor=start;let mut cycle=Vec::with_capacity(horizon.len());
            loop{
                let v=successors.remove(&cursor).ok_or(ConvexError::NonManifold)?;
                cycle.push((cursor,v));cursor=v;if cursor==start{break;}
            }
            if !successors.is_empty()||cycle.len()!=horizon.len(){return Err(ConvexError::Precision);}
            let remain=visible.iter().filter(|&&v|!v).count();
            let next_count=remain.checked_add(cycle.len()).filter(|&n|n<=MAX_FACES).ok_or(ConvexError::Limit)?;
            let mut next=Vec::with_capacity(next_count);
            for (f,remove) in faces.into_iter().zip(visible){if !remove{next.push(f);}}
            for (u,v) in cycle{next.push(Face::new(&points,[u,v,i],inside,epsilon,false)?);}
            faces=next;
        }
        // Verify all original unique points, including tolerated skipped points,
        // are enclosed by the final face set. No silently shrunken hull.
        work.checked_sub(faces.len().checked_mul(points.len()).ok_or(ConvexError::Limit)?).ok_or(ConvexError::Limit)?;
        if faces.iter().any(|f|points.iter().any(|&q|f.distance(&points,q)>epsilon)){return Err(ConvexError::Precision);}
        let mut used=BTreeMap::<usize,usize>::new();let mut vertices=Vec::new();let mut triangles=Vec::with_capacity(faces.len());let mut planes=Vec::with_capacity(faces.len());
        for f in faces{
            let mut ids=[0;3];for (out,old) in ids.iter_mut().zip(f.ids){
                *out=if let Some(&v)=used.get(&old){v}else{let v=vertices.len();if v>=2048{return Err(ConvexError::Limit);}vertices.push(vec3(points[old])?);used.insert(old,v);v};
            }
            triangles.push(HullFace{indices:ids,normal:vec3(f.normal)?});planes.push((points[f.ids[0]],f.normal));
        }
        let hull=Self{vertices,triangles,planes,epsilon};
        // Reuse the independent convex-solid topology/supporting-face validator
        // before exposing result. It checks oriented edge incidence and links.
        let geometry=hull.to_geometry()?;ConvexSolid::from_geometry(&geometry,ConvexFaceStyle::default(),epsilon)?;
        Ok(hull)
    }
    #[doc(alias="setFromPoints")]
    pub fn set_from_points(&mut self,input:&[Vector3])->Result<&mut Self,ConvexError>{*self=Self::from_points(input)?;Ok(self)}
    pub fn contains_point(&self,point:Vector3)->bool{
        !self.is_empty()&&point.is_finite()&&self.planes.iter().all(|&(q,n)|dot(n,sub(p(point),q))<=self.epsilon)
    }
    pub fn intersect_ray(&self,ray:Ray)->Result<Option<Vector3>,ConvexError>{
        if self.is_empty(){return Ok(None);}
        if !ray.origin.is_finite()||!ray.direction.is_finite()||ray.direction==Vector3::ZERO{return Err(ConvexError::InvalidParameter);}
        let origin=p(ray.origin);let direction=p(ray.direction);let mut lower=f64::NEG_INFINITY;let mut upper=f64::INFINITY;
        for &(q,n) in &self.planes{
            let d=dot(n,sub(origin,q));let denom=dot(n,direction);
            if denom==0.0{if d>self.epsilon{return Ok(None);}continue;}
            let t= -d/denom;if denom<0.0{lower=lower.max(t);}else{upper=upper.min(t);}
            if lower>upper||upper<0.0{return Ok(None);}
        }
        let t=if lower>=0.0{lower}else{upper};if !t.is_finite(){return Ok(None);}Ok(Some(vec3(add(origin,mul(direction,t)))?))
    }
    pub fn intersects_ray(&self,ray:Ray)->Result<bool,ConvexError>{Ok(self.intersect_ray(ray)?.is_some())}
    pub fn to_geometry(&self)->Result<BufferGeometry,ConvexError>{
        if self.is_empty(){return Err(ConvexError::Degenerate);}
        let mut g=BufferGeometry::new();for face in &self.triangles{
            for i in face.indices{g.indices.push(g.positions.len()as u32);g.positions.push(self.vertices[i]);g.normals.push(face.normal);}
        }g.validate()?;Ok(g)
    }
    pub fn to_solid(&self,style:ConvexFaceStyle)->Result<ConvexSolid,ConvexError>{ConvexSolid::from_geometry(&self.to_geometry()?,style,self.epsilon)}
    /// All authored base geometry points, including invisible nodes, as in the
    /// source traversal contract. Camera-facing sprites have no fixed geometry.
    pub fn set_from_object(&mut self,object:&Node)->Result<&mut Self,ConvexError>{
        let mut points=Vec::new();collect(object,Matrix4::new(),0,&mut points)?;self.set_from_points(&points)
    }
    pub fn set_from_scene(&mut self,scene:&Scene)->Result<&mut Self,ConvexError>{
        let mut points=Vec::new();for node in &scene.children{collect(node,Matrix4::new(),0,&mut points)?;}self.set_from_points(&points)
    }
}
fn collect(node:&Node,parent:Matrix4,depth:usize,out:&mut Vec<Vector3>)->Result<(),ConvexError>{
    if depth>=128{return Err(ConvexError::Limit);}
    let world=parent.multiplied(node.object().local_matrix().map_err(|_|ConvexError::Precision)?);
    fn append(points:&[Vector3],world:Matrix4,out:&mut Vec<Vector3>)->Result<(),ConvexError>{
        if out.len().checked_add(points.len()).filter(|&n|n<=MAX_POINTS).is_none(){return Err(ConvexError::Limit);}
        for &v in points{out.push(world.transform_point(v).map_err(|_|ConvexError::Precision)?);}Ok(())
    }
    match node{
        Node::Mesh(m)=>append(&m.geometry.positions,world,out)?,
        Node::Group(g)=>for child in &g.children{collect(child,world,depth+1,out)?;},
        Node::Instanced(m)=>for instance in &m.instances{
            append(&m.geometry.positions,world.multiplied(instance.local_matrix().map_err(|_|ConvexError::Precision)?),out)?;
        },
        Node::Additional(a)=>match &**a{
            AdditionalObject::TypedInstanced(m)=>{
                if m.instances.len()>100_000{return Err(ConvexError::Limit);}
                m.geometry.validate()?;let attr=m.geometry.get_attribute("position").ok_or(ConvexError::InvalidParameter)?;
                if attr.count().checked_mul(m.instances.len()).and_then(|n|n.checked_add(out.len())).is_none_or(|n|n>MAX_POINTS){return Err(ConvexError::Limit);}
                let mut positions=Vec::with_capacity(attr.count());
                for i in 0..attr.count(){positions.push(vec3([attr.get_component(i,0)?,attr.get_component(i,1)?,attr.get_component(i,2)?])?);}
                for instance in &m.instances{append(&positions,world.multiplied(instance.local_matrix().map_err(|_|ConvexError::Precision)?),out)?;}
            },
            AdditionalObject::TypedMesh(m)=>{
                m.geometry.validate()?;let attr=m.geometry.get_attribute("position").ok_or(ConvexError::InvalidParameter)?;
                if out.len().checked_add(attr.count()).filter(|&n|n<=MAX_POINTS).is_none(){return Err(ConvexError::Limit);}
                for i in 0..attr.count(){let v=vec3([attr.get_component(i,0)?,attr.get_component(i,1)?,attr.get_component(i,2)?])?;out.push(world.transform_point(v).map_err(|_|ConvexError::Precision)?);}
            }
            AdditionalObject::MultiMesh(m)=>for p in &m.primitives{append(&p.geometry.positions,world,out)?;},
            AdditionalObject::Line(l)|AdditionalObject::LineSegments(l)|AdditionalObject::LineLoop(l)=>append(&l.geometry.positions,world,out)?,
            AdditionalObject::Points(p)=>append(&p.geometry.positions,world,out)?,
            AdditionalObject::Lod(l)=>for child in &l.children{collect(child,world,depth+1,out)?;},
            AdditionalObject::Clipping(g)=>for child in &g.children{collect(child,world,depth+1,out)?;},
            AdditionalObject::Batched(b)=>for instance in b.instances.iter().flatten(){
                let g=b.geometries.get(instance.geometry_id).and_then(Option::as_ref).ok_or(ConvexError::InvalidParameter)?;
                append(&g.positions,world.multiplied(instance.object.local_matrix().map_err(|_|ConvexError::Precision)?),out)?;
            },
            AdditionalObject::Sprite(_)=>return Err(ConvexError::InvalidParameter),
        },
        Node::Camera(_)|Node::Light(_)=>{}
    }Ok(())
}
/// Flat-shaded authoring geometry from a checked convex hull.
#[derive(Clone,Debug,PartialEq)]
pub struct ConvexGeometry(BufferGeometry);
impl ConvexGeometry{
    pub fn new(points:&[Vector3])->Result<Self,ConvexError>{Self::try_new(points)}
    pub fn try_new(points:&[Vector3])->Result<Self,ConvexError>{Ok(Self(ConvexHull::from_points(points)?.to_geometry()?))}
    pub fn with_tolerance(points:&[Vector3],epsilon:f64)->Result<Self,ConvexError>{Ok(Self(ConvexHull::with_tolerance(points,epsilon)?.to_geometry()?))}
    pub fn into_geometry(self)->BufferGeometry{self.0}
}
impl Deref for ConvexGeometry{type Target=BufferGeometry;fn deref(&self)->&Self::Target{&self.0}}
impl From<ConvexGeometry> for BufferGeometry{fn from(v:ConvexGeometry)->Self{v.0}}
