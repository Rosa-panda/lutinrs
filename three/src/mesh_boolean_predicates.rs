//! Bounded floating-point geometric predicates for surface arrangements.
//! Independent implementation: adaptive represented-coordinate determinant
//! tests and finite triangle contact; not a general exact arrangement proof.
use crate::mesh_boolean::MeshBooleanError as E;
pub(crate) type P=[f64;3];
pub(crate) type R<T>=Result<T,E>;
pub(crate) fn add(a:P,b:P)->P{[a[0]+b[0],a[1]+b[1],a[2]+b[2]]}
pub(crate) fn sub(a:P,b:P)->P{[a[0]-b[0],a[1]-b[1],a[2]-b[2]]}
pub(crate) fn mul(a:P,t:f64)->P{[a[0]*t,a[1]*t,a[2]*t]}
pub(crate) fn dot(a:P,b:P)->f64{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
pub(crate) fn cross(a:P,b:P)->P{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
pub(crate) fn len(a:P)->f64{a[0].hypot(a[1]).hypot(a[2])}
pub(crate) fn unit(a:P)->R<P>{let n=len(a);if n>0.0&&n.is_finite(){Ok(mul(a,n.recip()))}else{Err(E::Precision)}}
pub(crate) fn distance(a:P,b:P)->f64{len(sub(a,b))}
pub(crate) fn centroid(p:&[P])->P{mul(p.iter().copied().fold([0.0;3],add),1.0/p.len()as f64)}

#[derive(Clone,Copy,Debug)]
pub(crate) struct Tolerance{pub epsilon:f64,pub round:f64}
impl Tolerance{
    pub fn weld(self)->f64{self.round*8.0}
}
pub(crate) struct Work{remaining:usize,initial:usize}
impl Work{
    pub fn new(limit:usize)->Self{Self{remaining:limit,initial:limit}}
    pub fn take(&mut self,n:usize)->R<()>{self.remaining=self.remaining.checked_sub(n).ok_or(E::Limit)?;Ok(())}
    pub fn used(&self)->usize{self.initial-self.remaining}
}
#[derive(Clone,Copy)]
pub(crate) struct Bounds{pub min:P,pub max:P}
impl Bounds{
    pub fn new(points:&[P])->Self{
        let mut out=Self{min:[f64::INFINITY;3],max:[f64::NEG_INFINITY;3]};
        for p in points{for k in 0..3{out.min[k]=out.min[k].min(p[k]);out.max[k]=out.max[k].max(p[k]);}}
        out
    }
    pub fn include(&mut self,b:Self){for k in 0..3{self.min[k]=self.min[k].min(b.min[k]);self.max[k]=self.max[k].max(b.max[k]);}}
    pub fn overlaps(self,b:Self,e:f64)->bool{(0..3).all(|k|self.min[k]<=b.max[k]+e&&b.min[k]<=self.max[k]+e)}
    pub fn contains(self,p:P,e:f64)->bool{(0..3).all(|k|p[k]>=self.min[k]-e&&p[k]<=self.max[k]+e)}
    fn ray_overlaps(self,p:P,direction:P,margin:f64)->bool{
        let mut near=0.0_f64;let mut far=f64::INFINITY;
        for k in 0..3{
            let lo=self.min[k]-margin-p[k];let hi=self.max[k]+margin-p[k];
            if direction[k]==0.0{if lo>0.0||hi<0.0{return false;}continue;}
            let a=lo/direction[k];let b=hi/direction[k];
            near=near.max(a.min(b));far=far.min(a.max(b));
            if near>far{return false;}
        }
        true
    }
}
/// Deterministic, bounded f64 AABB hierarchy for exact-boundary CSG
/// candidate selection. The narrow phase still evaluates original
/// triangle coordinates and conservative relation predicates.
#[derive(Clone,Copy)]
enum IndexKind{Leaf{start:usize,end:usize},Branch{left:usize,right:usize}}
#[derive(Clone,Copy)]
struct IndexNode{bounds:Bounds,kind:IndexKind}
pub(crate) struct TriangleIndex{
    order:Vec<usize>,nodes:Vec<IndexNode>,
}
impl TriangleIndex{
    pub fn new(tris:&[Triangle],work:&mut Work)->R<Self>{
        if tris.is_empty(){return Err(E::InvalidParameter);}
        let mut out=Self{order:(0..tris.len()).collect(),nodes:Vec::new()};
        out.build(tris,0,tris.len(),work)?;Ok(out)
    }
    fn build(&mut self,tris:&[Triangle],start:usize,end:usize,work:&mut Work)->R<usize>{
        let n=end-start;work.take(n)?;
        let mut bounds=tris[self.order[start]].bounds;
        for &id in &self.order[start+1..end]{bounds.include(tris[id].bounds);}
        let id=self.nodes.len();
        self.nodes.push(IndexNode{bounds,kind:IndexKind::Leaf{start,end}});
        if n>8{
            let span=sub(bounds.max,bounds.min);
            let axis=(0..3).max_by(|&i,&j|span[i].total_cmp(&span[j])).ok_or(E::Precision)?;
            let center=|i:usize|{let b=tris[i].bounds;b.min[axis]+(b.max[axis]-b.min[axis])*0.5};
            // Charge an explicit conservative sort proxy in addition to
            // bounds visits; balanced nodes keep recursion logarithmic.
            let levels=(usize::BITS-n.leading_zeros())as usize;
            work.take(n.checked_mul(levels).ok_or(E::Limit)?)?;
            self.order[start..end].sort_unstable_by(|&a,&b|center(a).total_cmp(&center(b)).then(a.cmp(&b)));
            let mid=start+n/2;
            let left=self.build(tris,start,mid,work)?;
            let right=self.build(tris,mid,end,work)?;
            self.nodes[id].kind=IndexKind::Branch{left,right};
        }
        Ok(id)
    }
    pub fn query(&self,tris:&[Triangle],bounds:Bounds,tol:f64,work:&mut Work,out:&mut Vec<usize>)->R<()>{
        out.clear();
        let mut stack=vec![0];
        while let Some(id)=stack.pop(){
            work.take(1)?;
            let node=self.nodes[id];
            if !node.bounds.overlaps(bounds,tol){continue;}
            match node.kind{
                IndexKind::Leaf{start,end}=>{
                    work.take(end-start)?;
                    for &i in &self.order[start..end]{
                        if tris[i].bounds.overlaps(bounds,tol){out.push(i);}
                    }
                }
                IndexKind::Branch{left,right}=>{stack.push(right);stack.push(left);}
            }
        }
        Ok(())
    }
    fn ray_candidates(&self,tris:&[Triangle],p:P,d:P,tol:f64,work:&mut Work,out:&mut Vec<usize>)->R<()>{
        out.clear();
        let mut stack=vec![0];
        while let Some(id)=stack.pop(){
            work.take(1)?;
            let node=self.nodes[id];
            if !node.bounds.ray_overlaps(p,d,tol){continue;}
            match node.kind{
                IndexKind::Leaf{start,end}=>{
                    work.take(end-start)?;
                    for &i in &self.order[start..end]{
                        if tris[i].bounds.ray_overlaps(p,d,tol){out.push(i);}
                    }
                }
                IndexKind::Branch{left,right}=>{stack.push(right);stack.push(left);}
            }
        }
        Ok(())
    }

}
#[derive(Clone,Copy)]
pub(crate) struct Plane{pub point:P,pub normal:P}
impl Plane{
    pub fn distance(self,p:P)->f64{dot(self.normal,sub(p,self.point))}
}
#[derive(Clone,Copy)]
pub(crate) struct Triangle {
    pub ids:[usize;3],pub p:[P;3],pub normal:P,pub plane:Plane,pub bounds:Bounds,
}
impl Triangle{
    pub fn new(ids:[usize;3],p:[P;3],t:Tolerance)->R<Self>{
        let ab=sub(p[1],p[0]);let ac=sub(p[2],p[0]);let normal=cross(ab,ac);
        let longest=len(ab).max(len(ac)).max(distance(p[1],p[2]));
        // Reject near-degenerate geometric features instead of dropping a
        // topological face. epsilon is in local model units.
        if longest<=t.weld()||len(normal)<=t.weld()*longest{return Err(E::Precision);}
        let normal=unit(normal)?;
        Ok(Self{ids,p,normal,plane:Plane{point:p[0],normal},bounds:Bounds::new(&p)})
    }
    pub fn weights(self,p:P)->R<P>{
        let k=(0..3).max_by(|&a,&b|self.normal[a].abs().total_cmp(&self.normal[b].abs())).ok_or(E::Precision)?;
        let (x,y)=((k+1)%3,(k+2)%3);
        let area=|a:P,b:P,c:P|{let u=sub(b,a);let v=sub(c,a);u[x]*v[y]-u[y]*v[x]};
        let [a,b,c]=self.p;let den=area(a,b,c);
        if !den.is_finite()||den==0.0{return Err(E::Precision);}
        Ok([area(p,b,c)/den,area(a,p,c)/den,area(a,b,p)/den])
    }
    fn perimeter(self)->[Plane;3]{
        // Unnormalized edge curtains suffice for a containment sign; all
        // clipping callers require distance scale, so use edge length.
        std::array::from_fn(|i|{
            let p=self.p[i];let q=self.p[(i+1)%3];
            let e=sub(q,p);Plane{point:p,normal:mul(cross(self.normal,e),len(e).recip())}
        })
    }
    pub fn on(self,p:P,t:Tolerance)->bool{
        self.bounds.contains(p,t.weld())&&self.plane.distance(p).abs()<=t.weld()&&
        self.perimeter().into_iter().all(|e|e.distance(p)>=-t.weld())
    }
}
fn push_unique(p:&mut Vec<P>,v:P,round:f64){
    if p.last().is_none_or(|&q|distance(q,v)>round){p.push(v);}
}
fn close_unique(p:&mut Vec<P>,round:f64){if p.len()>1&&distance(p[0],p[p.len()-1])<=round{p.pop();}}
// Adaptive sign for source-triangle sidedness. The fallback operates on
// the actually represented f64 points using error-free sums/products. This
// is not an exact construction of the intersection coordinates.
fn two_sum(a:f64,b:f64)->(f64,f64){
    let s=a+b;let bv=s-a;let av=s-bv;(s,(a-av)+(b-bv))
}
fn two_diff(a:f64,b:f64)->[f64;2]{
    let x=a-b;let bvirt=a-x;let avirt=x+bvirt;[ (a-avirt)+(bvirt-b), x ]
}
fn grow(values:&mut Vec<f64>,value:f64){
    let mut q=value;let mut out=Vec::with_capacity(values.len()+1);
    for &v in values.iter(){let(s,e)=two_sum(q,v);if e!=0.0{out.push(e);}q=s;}
    if q!=0.0||out.is_empty(){out.push(q);}
    *values=out;
}
fn product(a:&[f64],b:&[f64])->R<Vec<f64>>{
    let mut out=Vec::new();
    for &x in a{for &y in b{
        let value=x*y;
        if !value.is_finite(){return Err(E::Precision);}
        let error=x.mul_add(y,-value);
        if error!=0.0{grow(&mut out,error);}if value!=0.0{grow(&mut out,value);}
    }}
    if out.len()>64{return Err(E::Precision);}
    Ok(out)
}
/// Adaptive determinant for the represented 2D projected source points.
/// Used when a finite constraint passes through a numerically thin strip.
pub(crate) fn orient2_value(a:[f64;2],b:[f64;2],c:[f64;2])->f64{
    let x=[b[0]-a[0],b[1]-a[1]];let y=[c[0]-a[0],c[1]-a[1]];
    let p=x[0]*y[1];let q=x[1]*y[0];let det=p-q;
    if det.abs()>(p.abs()+q.abs())*32.0*f64::EPSILON{return det;}
    let x=[two_diff(b[0],a[0]),two_diff(b[1],a[1])];let y=[two_diff(c[0],a[0]),two_diff(c[1],a[1])];
    let (Ok(p),Ok(q))=(product(&x[0],&y[1]),product(&x[1],&y[0]))else{return f64::NAN;};
    let mut expansion=p;for v in q{grow(&mut expansion,-v);}
    let sum=expansion.iter().sum::<f64>();if sum==0.0{expansion.last().copied().unwrap_or(0.0)}else{sum}
}
fn determinant_value(a:P,b:P,c:P,d:P,force_exact:bool)->R<f64>{
    // An exactly constant coordinate gives a zero column, even in the
    // expansion. No epsilon test: near-coplanar faces still need its sign.
    if (0..3).any(|k|a[k]==b[k]&&a[k]==c[k]&&a[k]==d[k]){return Ok(0.0);}
    let x=sub(b,a);let y=sub(c,a);let z=sub(d,a);
    let terms=[x[0]*y[1]*z[2],x[1]*y[2]*z[0],x[2]*y[0]*z[1],
        -x[2]*y[1]*z[0],-x[1]*y[0]*z[2],-x[0]*y[2]*z[1]];
    let det=terms.iter().sum::<f64>();
    let bound=terms.iter().map(|v|v.abs()).sum::<f64>()*64.0*f64::EPSILON;
    if !force_exact&&det.abs()>bound{return Ok(det);}
    // Repeated represented vertices also have exactly zero determinant.
    if d==a||d==b||d==c{return Ok(0.0);}
    let x:[[f64;2];3]=std::array::from_fn(|i|two_diff(b[i],a[i]));
    let y:[[f64;2];3]=std::array::from_fn(|i|two_diff(c[i],a[i]));
    let z:[[f64;2];3]=std::array::from_fn(|i|two_diff(d[i],a[i]));
    let mut expansion=Vec::new();
    for (i,j,k,sign) in [(0,1,2,1.0),(1,2,0,1.0),(2,0,1,1.0),(2,1,0,-1.0),(1,0,2,-1.0),(0,2,1,-1.0)]{
        let xy=product(&x[i],&y[j])?;
        for v in product(&xy,&z[k])?{grow(&mut expansion,sign*v);}
        if expansion.len()>192{return Err(E::Precision);}
    }
    let value=expansion.iter().sum::<f64>();
    if !value.is_finite(){return Err(E::Precision);}
    Ok(if value==0.0{expansion.last().copied().unwrap_or(0.0)}else{value})
}
pub(crate) fn coplanar_triangles(a:Triangle,b:Triangle)->R<bool>{
    for p in b.p{if determinant_value(a.p[0],a.p[1],a.p[2],p,false)?!=0.0{return Ok(false);}}
    Ok(true)
}
fn checked_distances(source:Triangle,opposite:Triangle,t:Tolerance)->R<P>{
    let mut distances=[0.0;3];
    let q=opposite.p;
    let area=len(cross(sub(q[1],q[0]),sub(q[2],q[0])));
    let near_parallel=len(cross(source.normal,opposite.normal))<1e-4;
    if area==0.0||!area.is_finite(){return Err(E::Precision);}
    for(i,&point)in source.p.iter().enumerate(){
        let d=opposite.plane.distance(point);
        if !near_parallel&&d.abs()>t.round{distances[i]=d;continue;}
        // Source coordinates are representable f64 (from f32 vertices).
        // Preserve even a small nonzero adaptive determinant's sign and
        // magnitude; do not turn a real crossing into a coplanar plane
        // solely because its rounded distance is within the model epsilon.
        distances[i]=determinant_value(q[0],q[1],q[2],point,near_parallel)?/area;
    }
    Ok(distances)
}
fn edge_cross(a:P,b:P,da:f64,db:f64)->R<P>{
    if da==0.0{return Ok(a);}if db==0.0{return Ok(b);}
    // Choose the same interpolation direction for both uses of a shared
    // geometric edge, regardless of the source face's corner winding.
    let reverse=a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])).then(a[2].total_cmp(&b[2])).is_gt();
    let (a,b,da,db)=if reverse{(b,a,db,da)}else{(a,b,da,db)};
    let f=da/(da-db);
    if !(0.0..=1.0).contains(&f)||!f.is_finite(){return Err(E::Precision);}
    Ok(add(a,mul(sub(b,a),f)))
}
fn side(d:f64,round:f64)->f64{if d.abs()<=round{0.0}else{d}}
/// Convex clipping on a planar face, preserving all ordered boundary nodes.
pub(crate) fn clip(p:&[P],plane:Plane,positive:bool,t:Tolerance)->R<Vec<P>>{
    if p.is_empty(){return Ok(Vec::new());}
    let d=|v|side(plane.distance(v),t.round);
    let keep=|x:f64|if positive{x>=0.0}else{x<=0.0};
    let mut out=Vec::with_capacity(p.len()+2);
    let mut before=p[p.len()-1];let mut db=d(before);
    for &after in p{
        let da=d(after);
        if keep(db)!=keep(da){push_unique(&mut out,edge_cross(before,after,db,da)?,t.weld());}
        if keep(da){push_unique(&mut out,after,t.weld());}
        before=after;db=da;
    }
    close_unique(&mut out,t.weld());Ok(out)
}
fn plane_slice(tri:Triangle,ds:P,t:Tolerance)->R<Vec<P>>{
    let mut hits=Vec::with_capacity(3);
    for i in 0..3{
        let a=tri.p[i];let b=tri.p[(i+1)%3];
        let da=ds[i];let db=ds[(i+1)%3];
        if da==0.0&&hits.iter().all(|&p|distance(p,a)>t.weld()){hits.push(a);}
        if da!=0.0&&db!=0.0&&(da>0.0)!=(db>0.0){
            let q=edge_cross(a,b,da,db)?;
            if hits.iter().all(|&p|distance(p,q)>t.weld()){hits.push(q);}
        }
    }
    if hits.len()>2{return Err(E::Precision);}
    Ok(hits)
}
pub(crate) enum Relation{
    Disjoint,
    Contact(Vec<P>),
    Coplanar{poly:Vec<P>,area:f64},
}
pub(crate) fn relation(a:Triangle,b:Triangle,t:Tolerance)->R<Relation>{
    if !a.bounds.overlaps(b.bounds,t.epsilon){return Ok(Relation::Disjoint);}
    // Two nondegenerate triangles confined to the same coordinate plane
    // have six exactly zero distances. Still clip their finite polygons.
    let axial=(0..3).any(|k|a.bounds.min[k]==a.bounds.max[k]&&
        a.bounds.min[k]==b.bounds.min[k]&&a.bounds.min[k]==b.bounds.max[k]);
    let (da,db)=if axial{([0.0;3],[0.0;3])}else{(checked_distances(a,b,t)?,checked_distances(b,a,t)?)};
    let separated=|d:P|d.into_iter().all(|x|x>0.0)||d.into_iter().all(|x|x<0.0);
    if da==[0.0;3]&&db==[0.0;3]{
        let mut polygon=b.p.to_vec();
        for p in a.perimeter(){polygon=clip(&polygon,p,true,t)?;if polygon.is_empty(){return Ok(Relation::Disjoint);}}
        let mut area=0.0;
        for i in 1..polygon.len().saturating_sub(1){area+=dot(cross(sub(polygon[i],polygon[0]),sub(polygon[i+1],polygon[0])),a.normal)*0.5;}
        return Ok(Relation::Coplanar{poly:polygon,area:area.abs()});
    }
    if separated(da)||separated(db){return Ok(Relation::Disjoint);}
    let p=plane_slice(a,da,t)?;let q=plane_slice(b,db,t)?;
    if p.is_empty()||q.is_empty(){return Ok(Relation::Disjoint);}
    // The longest actual finite slice provides a stable ordered direction,
    // even for nearly parallel adjacent source faces. Its coordinates are
    // constructed from canonical edge interpolation, not an infinite
    // line's ill-conditioned intersection of normalized supporting planes.
    let span=|p:&[P]|if p.len()==2{sub(p[1],p[0])}else{[0.0;3]};
    let ap=span(&p);let bp=span(&q);
    let d=if len(ap)>=len(bp){ap}else{bp};
    if len(d)<=t.weld(){
        return if distance(p[0],q[0])<=t.weld(){Ok(Relation::Contact(vec![p[0]]))}else{Ok(Relation::Disjoint)};
    }
    let line=cross(a.normal,b.normal);
    let axis=if len(line)>1e-5{unit(line)?}else{unit(d)?};
    let origin=if len(ap)>=len(bp){p[0]}else{q[0]};
    let coord=|v:P|dot(sub(v,origin),axis);
    let bounds=|v:&[P]|{
        let mut lo=v[0];let mut hi=v[0];
        for &p in &v[1..]{if coord(p)<coord(lo){lo=p;}if coord(p)>coord(hi){hi=p;}}
        (lo,hi)
    };
    let(a0,a1)=bounds(&p);let(b0,b1)=bounds(&q);
    let lo=if coord(a0)>coord(b0){a0}else{b0};let hi=if coord(a1)<coord(b1){a1}else{b1};
    let overlap=coord(hi)-coord(lo);
    if overlap< -t.weld(){return Ok(Relation::Disjoint);}
    for &v in p.iter().chain(&q){
        if len(cross(sub(v,origin),axis))>t.weld()*8.0{return Err(E::Precision);}
    }
    if overlap.abs()<=t.weld(){return Ok(Relation::Contact(vec![lo]));}
    Ok(Relation::Contact(vec![lo,hi]))
}
pub(crate) fn on_segment(p:P,a:P,b:P,t:Tolerance)->bool{
    let v=sub(b,a);let den=dot(v,v);if den==0.0{return distance(p,a)<=t.weld();}
    let u=dot(sub(p,a),v)/den;
    (-t.weld()/den.sqrt()..=1.0+t.weld()/den.sqrt()).contains(&u)&&distance(p,add(a,mul(v,u)))<=t.weld()
}
/// Embedded-input and final-output pair check. Coincident neighboring
/// boundary edges/vertices are permitted only when the intersection remains
/// on the actually shared indexed simplex. No hidden repair of self-contact.
pub(crate) fn validate_pairs(tris:&[Triangle],index:&TriangleIndex,positions:&[P],t:Tolerance,work:&mut Work,
    unchanged:Option<&[Option<crate::mesh_boolean::MeshBooleanOperand>]>,
)->R<()>{
    let mut candidates=Vec::new();
    for (i,&a) in tris.iter().enumerate(){
        index.query(tris,a.bounds,t.epsilon,work,&mut candidates)?;
        candidates.sort_unstable();
        for &j in &candidates{
            if j<=i{continue;}
            work.take(1)?;
            // Keep the original broad phase and work charge even for a pair
            // already checked in exactly this order on one input.
            if unchanged.is_some_and(|src|src[i].is_some()&&src[i]==src[j]){continue;}
            let b=tris[j];
            let mut ids=[0;3];let mut count=0;
            for id in a.ids{if b.ids.contains(&id){ids[count]=id;count+=1;}}
            let shared=&ids[..count];
            // Distinct supporting planes sharing an exact indexed edge
            // intersect only along that edge; each convex triangle's
            // restriction to the line is exactly the indexed edge. This
            // is a topological/geometric proof, not tolerance welding.
            if shared.len()==2{
                let opposite=b.p[b.ids.iter().position(|id|!a.ids.contains(id)).ok_or(E::NonManifold)?];
                if determinant_value(a.p[0],a.p[1],a.p[2],opposite,false)?!=0.0{continue;}
            }
            let (points,area)=match relation(a,b,t)?{
                Relation::Disjoint=>continue,Relation::Contact(p)=>(p,0.0),
                Relation::Coplanar{poly,area}=>(poly,area),
            };
            let span=len(sub(a.bounds.max,a.bounds.min)).max(len(sub(b.bounds.max,b.bounds.min)));
            if area>t.weld()*span{return Err(E::SelfIntersection);}
            let valid=match shared{
                [p]=>points.iter().all(|&v|distance(v,positions[*p])<=t.weld()),
                [a,b]=>points.iter().all(|&v|on_segment(v,positions[*a],positions[*b],t)),
                _=>false,
            };
            if !valid{return Err(E::SelfIntersection);}
        }
    }
    Ok(())
}
#[derive(Clone,Copy)]
pub(crate) enum Location{Outside,Inside,Surface(P,usize)}
/// Oriented solid angle classification. Surface ownership is separate, so
/// coincident opposite/same faces can be evaluated on both material sides.
pub(crate) fn locate(tris:&[Triangle],index:&TriangleIndex,bounds:Bounds,p:P,t:Tolerance,work:&mut Work)->R<Location>{
    if !bounds.contains(p,t.epsilon){return Ok(Location::Outside);}
    let mut candidates=Vec::new();index.query(tris,Bounds{min:p,max:p},t.weld(),work,&mut candidates)?;
    candidates.sort_unstable();
    let mut surface:Option<(P,usize)>=None;
    for i in candidates{
        work.take(1)?;let face=&tris[i];
        if face.on(p,t){
            if surface.is_some_and(|(n,_)|dot(n,face.normal)<1.0-1e-8){return Err(E::Precision);}
            surface=Some((face.normal,i));
        }
    }
    if let Some((n,i))=surface{return Ok(Location::Surface(n,i));}
    locate_volume(tris,index,bounds,p,t,work)
}
/// Winding classifier for a point already determined to lie in a face
/// partition's interior. It deliberately does not infer coincident face
/// ownership from mere proximity to a supporting plane.
pub(crate) fn locate_volume(tris:&[Triangle],index:&TriangleIndex,bounds:Bounds,p:P,t:Tolerance,work:&mut Work)->R<Location>{
    if !bounds.contains(p,t.epsilon){return Ok(Location::Outside);}
    // For embedded directed closed surfaces, the oriented sum across
    // a ray to exterior is the winding number (exit +1, enter -1).
    // Require two independent, unambiguous rays to agree. Edge/vertex
    // contact, near parallel arithmetic, and inconsistent counts use
    // the previous full compensated solid-angle classifier instead.
    if let Some(w)=ray_winding(tris,index,p,t,work)?{
        if w==0{return Ok(Location::Outside);}
        if w==1{return Ok(Location::Inside);}
        // Do not turn overlapping/reversed shell sums into booleans.
        // The full-angle fallback retains the original ambiguity check.
    }
    work.take(tris.len())?;
    let(mut sum,mut correction)=(0.0f64,0.0f64);
    for t in tris{
        let[a,b,c]=t.p.map(|q|sub(q,p));
        let la=len(a);let lb=len(b);let lc=len(c);
        if la==0.0||lb==0.0||lc==0.0{return Err(E::Precision);}
        let den=la*lb*lc+dot(a,b)*lc+dot(b,c)*la+dot(c,a)*lb;
        let value=2.0*dot(a,cross(b,c)).atan2(den);
        let q=value-correction;let next=sum+q;correction=(next-sum)-q;sum=next;
    }
    let w=sum/(4.0*std::f64::consts::PI);
    if w.abs()<=1e-6{Ok(Location::Outside)}
    else if(w-1.0).abs()<=1e-6{Ok(Location::Inside)}
    else{Err(E::AmbiguousClassification)}
}

fn ray_winding(tris:&[Triangle],index:&TriangleIndex,p:P,t:Tolerance,work:&mut Work)->R<Option<i64>>{
    let mut first=None;let mut candidates=Vec::new();
    // Deliberately non-axis-aligned and nonparallel rational directions
    // in the represented local f64 coordinate system.
    for d in [[1.0,0.371,0.193],[-0.283,1.0,0.461],[0.529,-0.347,1.0]]{
        let d=unit(d)?;
        index.ray_candidates(tris,p,d,t.epsilon,work,&mut candidates)?;
        let mut total=0i64;let mut ambiguous=false;
        for &i in &candidates{
            work.take(1)?;let face=tris[i];
            let denom=dot(face.normal,d);
            // Bound the geometric uncertainty of projection along a
            // near-parallel ray. A candidate that cannot be decided
            // with room inside the model tolerance vetoes this ray.
            if denom.abs()<=1e-12{ambiguous=true;break;}
            let uncertainty=t.weld()*(1.0+1.0/denom.abs());
            if !uncertainty.is_finite()||uncertainty>=t.epsilon*0.25{ambiguous=true;break;}
            let r=-face.plane.distance(p)/denom;
            if !r.is_finite(){return Err(E::Precision);}
            if r< -t.epsilon{continue;}
            let q=add(p,mul(d,r));
            if q.iter().any(|x|!x.is_finite()){return Err(E::Precision);}
            let edges=face.perimeter().map(|e|e.distance(q));
            if edges.into_iter().any(|v|v< -t.epsilon){continue;}
            if r<=t.epsilon||edges.into_iter().any(|v|v<=t.epsilon){ambiguous=true;break;}
            total+=if denom>0.0{1}else{-1};
        }
        if ambiguous{continue;}
        if let Some(previous)=first{
            if previous==total{return Ok(Some(total));}
            return Ok(None);
        }
        first=Some(total);
    }
    Ok(None)
}

