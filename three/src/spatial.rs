//! Portable triangle BVH for modeling queries, CPU shadow rays and visibility.
//! Median split and finite affine geometry. No external dependencies.
use crate::{Box3,MathError,Ray,Triangle,Vector3};

#[derive(Clone,Copy,Debug,PartialEq)]
struct Node{bounds:Box3,start:usize,count:usize,children:Option<[usize;2]>}
#[derive(Clone,Debug,Default,PartialEq)]
pub struct TriangleBvh{triangles:Vec<Triangle>,order:Vec<usize>,nodes:Vec<Node>}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct SpatialHit{pub triangle_index:usize,pub distance:f32,pub point:Vector3}
impl TriangleBvh{
    pub fn new(triangles:Vec<Triangle>)->Result<Self,MathError>{
        if triangles.len()>1_000_000{return Err(MathError::InvalidParameter);}
        for tri in &triangles{
            if !tri.a.is_finite()||!tri.b.is_finite()||!tri.c.is_finite()||tri.normal()==Vector3::ZERO{return Err(MathError::InvalidParameter);}
        }
        let order=(0..triangles.len()).collect();let mut out=Self{triangles,order,nodes:Vec::new()};
        if !out.triangles.is_empty(){out.build(0,out.triangles.len());}
        Ok(out)
    }
    pub fn len(&self)->usize{self.triangles.len()}
    pub fn is_empty(&self)->bool{self.triangles.is_empty()}
    fn build(&mut self,start:usize,end:usize)->usize{
        let mut bounds=Box3::default();let mut centroids=Box3::default();
        for &i in &self.order[start..end]{let t=self.triangles[i];for v in [t.a,t.b,t.c]{bounds.expand_by_point(v);}centroids.expand_by_point(t.a*(1.0/3.0)+t.b*(1.0/3.0)+t.c*(1.0/3.0));}
        let node=self.nodes.len();self.nodes.push(Node{bounds,start,count:end-start,children:None});
        if end-start<=8{return node;}
        let span=centroids.max-centroids.min;let axis=if span.x>=span.y&&span.x>=span.z{0}else if span.y>=span.z{1}else{2};
        let tris=&self.triangles;
        let mid=start+(end-start)/2;
        self.order[start..end].select_nth_unstable_by(mid-start,|&a,&b|{
            let center=|i:usize|{let t=tris[i];let v=t.a*(1.0/3.0)+t.b*(1.0/3.0)+t.c*(1.0/3.0);v.to_array()[axis]};
            center(a).total_cmp(&center(b)).then(a.cmp(&b))
        });
        let left=self.build(start,mid);let right=self.build(mid,end);
        self.nodes[node].children=Some([left,right]);node
    }
    fn slab(bounds:Box3,ray:Ray,min:f32,max:f32)->Option<f32>{
        let mut lo=min;let mut hi=max;let a=bounds.min.to_array();let b=bounds.max.to_array();let o=ray.origin.to_array();let d=ray.direction.to_array();
        for i in 0..3{
            if d[i]==0.0{if o[i]<a[i]||o[i]>b[i]{return None;}}
            else{let t0=(a[i]-o[i])/d[i];let t1=(b[i]-o[i])/d[i];lo=lo.max(t0.min(t1));hi=hi.min(t0.max(t1));if hi<lo{return None;}}
        }Some(lo)
    }
    /// Nearest ray/triangle hit within a view-independent positive range.
    /// work_limit bounds node/triangle intersection work, not wall time.
    pub fn intersect(&self,ray:Ray,min_distance:f32,max_distance:f32,work_limit:usize)->Result<Option<SpatialHit>,MathError>{Ok(self.query(ray,min_distance,max_distance,work_limit,false)?.0)}
    pub fn occluded(&self,ray:Ray,min_distance:f32,max_distance:f32,work_limit:usize)->Result<bool,MathError>{Ok(self.query(ray,min_distance,max_distance,work_limit,true)?.0.is_some())}
    pub(crate) fn occluded_with_work(&self,ray:Ray,min_distance:f32,max_distance:f32,work_limit:usize)->Result<(bool,usize),MathError>{let(hit,work)=self.query(ray,min_distance,max_distance,work_limit,true)?;Ok((hit.is_some(),work))}
    fn query(&self,ray:Ray,min_distance:f32,max_distance:f32,work_limit:usize,first:bool)->Result<(Option<SpatialHit>,usize),MathError>{
        if !ray.origin.is_finite()||!ray.direction.is_finite()||(ray.direction.length()-1.0).abs()>0.001||!min_distance.is_finite()||min_distance<0.0||max_distance.is_nan()||max_distance<min_distance||work_limit==0{return Err(MathError::InvalidParameter);}
        if self.nodes.is_empty(){return Ok((None,0));}
        let mut stack=[0usize;64];let mut n=1usize;let mut work=0usize;let mut closest=max_distance;let mut result=None;
        while n>0{
            n-=1;let index=stack[n];work+=1;if work>work_limit{return Err(MathError::InvalidParameter);}
            let node=self.nodes[index];if Self::slab(node.bounds,ray,min_distance,closest).is_none(){continue;}
            if let Some([a,b])=node.children{
                let left=Self::slab(self.nodes[a].bounds,ray,min_distance,closest);
                let right=Self::slab(self.nodes[b].bounds,ray,min_distance,closest);
                match(left,right){(Some(l),Some(r))=>{if n+2>stack.len(){return Err(MathError::InvalidParameter);}let(first,second)=if l<=r{(a,b)}else{(b,a)};stack[n]=second;stack[n+1]=first;n+=2;},(Some(_),None)=>{stack[n]=a;n+=1;},(None,Some(_))=>{stack[n]=b;n+=1;},_=>{}}
            }else{
                for &i in &self.order[node.start..node.start+node.count]{
                    work+=1;if work>work_limit{return Err(MathError::InvalidParameter);}
                    if let Some(point)=ray.intersect_triangle(self.triangles[i],false){
                        let distance=(point-ray.origin).dot(ray.direction);if distance>=min_distance&&distance<=closest{
                            let hit=SpatialHit{triangle_index:i,distance,point};if first{return Ok((Some(hit),work));}closest=distance;result=Some(hit);
                        }
                    }
                }
            }
        }
        Ok((result,work))
    }
}

/// Nearest point on a triangle, including its source triangle index. Distance
/// is evaluated in f64 before the finite Vector3 result is rounded.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct SpatialClosestPoint{pub triangle_index:usize,pub distance:f64,pub point:Vector3}
type D=[f64;3];
fn d(v:Vector3)->D{v.to_array().map(f64::from)}
fn sub(a:D,b:D)->D{std::array::from_fn(|i|a[i]-b[i])}
fn add(a:D,b:D)->D{std::array::from_fn(|i|a[i]+b[i])}
fn mul(a:D,k:f64)->D{a.map(|x|x*k)}
fn dot(a:D,b:D)->f64{a.into_iter().zip(b).map(|(a,b)|a*b).sum()}
fn cross(a:D,b:D)->D{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn dist_sq(a:D,b:D)->f64{let v=sub(a,b);dot(v,v)}
fn point_box_sq(p:D,b:Box3)->f64{
    let lo=d(b.min);let hi=d(b.max);
    (0..3).map(|i|{let q=p[i]-p[i].clamp(lo[i],hi[i]);q*q}).sum()
}
fn closest_segment(p:D,a:D,b:D)->D{
    let v=sub(b,a);let q=dot(v,v);if q==0.0{a}else{add(a,mul(v,(dot(sub(p,a),v)/q).clamp(0.0,1.0)))}
}
fn closest_triangle(p:D,t:[D;3])->D{
    let [a,b,c]=t;let n=cross(sub(b,a),sub(c,a));let nn=dot(n,n);
    if nn>0.0{
        let projected=sub(p,mul(n,dot(sub(p,a),n)/nn));
        if [(a,b),(b,c),(c,a)].into_iter().all(|(u,v)|dot(cross(sub(v,u),sub(projected,u)),n)>=0.0){return projected;}
    }
    [(a,b),(b,c),(c,a)].map(|(a,b)|closest_segment(p,a,b)).into_iter().min_by(|&a,&b|dist_sq(a,p).total_cmp(&dist_sq(b,p))).expect("triangle edges")
}
fn triangle_points(t:Triangle)->[D;3]{[d(t.a),d(t.b),d(t.c)]}
fn valid_box(b:Box3)->bool{!b.is_empty()&&b.min.is_finite()&&b.max.is_finite()}
fn overlap_box(a:Box3,b:Box3)->bool{
    let (a0,a1,b0,b1)=(d(a.min),d(a.max),d(b.min),d(b.max));
    (0..3).all(|i|a0[i]<=b1[i]&&b0[i]<=a1[i])
}
fn triangle_box(t:[D;3],b:Box3)->bool{
    let lo=d(b.min);let hi=d(b.max);let c=mul(add(lo,hi),0.5);let h=mul(sub(hi,lo),0.5);
    triangle_centered_box(t.map(|v|sub(v,c)),h)
}
fn triangle_centered_box(p:[D;3],h:D)->bool{
    let edges=[sub(p[1],p[0]),sub(p[2],p[1]),sub(p[0],p[2])];
    let axis_sep=|axis:D|{
        let r=(0..3).map(|i|h[i]*axis[i].abs()).sum::<f64>();
        let a=p.map(|x|dot(axis,x));let min=a.into_iter().fold(f64::INFINITY,f64::min);let max=a.into_iter().fold(f64::NEG_INFINITY,f64::max);
        min>r||max< -r
    };
    let basis=[[1.0,0.0,0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]];
    if basis.into_iter().any(axis_sep)||axis_sep(cross(edges[0],edges[1])){return false;}
    for e in edges{for a in basis{if axis_sep(cross(e,a)){return false;}}}true
}
impl TriangleBvh{
    /// Bounded branch-and-bound nearest surface point search with deterministic
    /// tie-break by original triangle index. Infinite distance permits an
    /// unrestricted search; work limit counts visited nodes/leaf triangles.
    pub fn closest_point(&self,point:Vector3,max_distance:f64,work_limit:usize)->Result<Option<SpatialClosestPoint>,MathError>{
        if !point.is_finite()||max_distance.is_nan()||max_distance<0.0||work_limit==0{return Err(MathError::InvalidParameter);}
        if self.nodes.is_empty(){return Ok(None);}
        let p=d(point);let mut best=max_distance*max_distance;let mut result:Option<SpatialClosestPoint>=None;
        let mut stack=[0usize;64];let mut n=1usize;let mut work=0usize;
        while n>0{
            n-=1;let index=stack[n];let node=self.nodes[index];work+=1;if work>work_limit{return Err(MathError::InvalidParameter);}
            if point_box_sq(p,node.bounds)>best{continue;}
            if let Some([a,b])=node.children{
                let da=point_box_sq(p,self.nodes[a].bounds);let db=point_box_sq(p,self.nodes[b].bounds);
                let (near,nd,far,fd)=if da<=db{(a,da,b,db)}else{(b,db,a,da)};
                if fd<=best{if n>=stack.len(){return Err(MathError::InvalidParameter);}stack[n]=far;n+=1;}
                if nd<=best{if n>=stack.len(){return Err(MathError::InvalidParameter);}stack[n]=near;n+=1;}
            }else{
                for &i in &self.order[node.start..node.start+node.count]{
                    work+=1;if work>work_limit{return Err(MathError::InvalidParameter);}
                    let q=closest_triangle(p,triangle_points(self.triangles[i]));let dd=dist_sq(p,q);
                    if dd<best||dd==best&&result.is_none_or(|r|i<r.triangle_index){
                        best=dd;let point=Vector3::new(q[0]as f32,q[1]as f32,q[2]as f32);
                        if !point.is_finite(){return Err(MathError::NonFinite);}
                        result=Some(SpatialClosestPoint{triangle_index:i,distance:dd.sqrt(),point});
                    }
                }
            }
        }Ok(result)
    }
    fn volume_query(&self,mut bounds_test:impl FnMut(Box3)->bool,mut tri_test:impl FnMut(Triangle)->bool,work_limit:usize,result_limit:usize)->Result<Vec<usize>,MathError>{
        if work_limit==0||result_limit>1_000_000{return Err(MathError::InvalidParameter);}
        let mut result=Vec::new();if self.nodes.is_empty(){return Ok(result);}
        let mut stack=[0;64];let mut n=1;let mut work=0;
        while n>0{
            n-=1;let node=self.nodes[stack[n]];work+=1;if work>work_limit{return Err(MathError::InvalidParameter);}
            if !bounds_test(node.bounds){continue;}
            if let Some([a,b])=node.children{
                if n+2>stack.len(){return Err(MathError::InvalidParameter);}stack[n]=b;stack[n+1]=a;n+=2;
            }else{for &i in &self.order[node.start..node.start+node.count]{
                work+=1;if work>work_limit{return Err(MathError::InvalidParameter);}
                if tri_test(self.triangles[i]){if result.len()>=result_limit{return Err(MathError::InvalidParameter);}result.push(i);}
            }}
        }result.sort_unstable();Ok(result)
    }
    /// Exact triangle/AABB separating-axis overlap (including touching),
    /// not merely broad-phase leaf membership. Sorted source indices.
    pub fn intersect_box(&self,bounds:Box3,work_limit:usize,result_limit:usize)->Result<Vec<usize>,MathError>{
        if !valid_box(bounds){return Err(MathError::InvalidParameter);}
        self.volume_query(|b|overlap_box(b,bounds),|t|triangle_box(triangle_points(t),bounds),work_limit,result_limit)
    }
    /// Exact sphere/surface triangle overlap via closest-point distance.
    pub fn intersect_sphere(&self,sphere:crate::Sphere,work_limit:usize,result_limit:usize)->Result<Vec<usize>,MathError>{
        if !sphere.center.is_finite()||!sphere.radius.is_finite()||sphere.radius<0.0{return Err(MathError::InvalidParameter);}
        let p=d(sphere.center);let rr=f64::from(sphere.radius).powi(2);
        self.volume_query(|b|point_box_sq(p,b)<=rr,|t|dist_sq(p,closest_triangle(p,triangle_points(t)))<=rr,work_limit,result_limit)
    }
}

// Exact (within floating precision) segment/segment minimum: unconstrained
// interior stationary point, plus all four boundary minima.
fn segment_segment_sq(a:D,b:D,c:D,d:D)->f64{
    let u=sub(b,a);let v=sub(d,c);let w=sub(a,c);
    let mut best=dist_sq(a,closest_segment(a,c,d)).min(dist_sq(b,closest_segment(b,c,d))).min(dist_sq(c,closest_segment(c,a,b))).min(dist_sq(d,closest_segment(d,a,b)));
    let uv=cross(u,v);let det=dot(uv,uv);
    if det>0.0{
        // Stable cross-product expression for the unconstrained parameters
        // avoids subtracting two nearly equal squared dot products.
        let s=dot(cross(v,w),uv)/det;let t=dot(cross(u,w),uv)/det;
        if (0.0..=1.0).contains(&s)&&(0.0..=1.0).contains(&t){
            best=best.min(dist_sq(add(a,mul(u,s)),add(c,mul(v,t))));
        }
    }best
}
fn segment_triangle_sq(a:D,b:D,t:[D;3])->f64{
    let [x,y,z]=t;let n=cross(sub(y,x),sub(z,x));let d=sub(b,a);let denominator=dot(n,d);
    if denominator!=0.0{
        let f=dot(n,sub(x,a))/denominator;
        if (0.0..=1.0).contains(&f){
            let p=add(a,mul(d,f));
            if [(x,y),(y,z),(z,x)].into_iter().all(|(a,b)|dot(cross(sub(b,a),sub(p,a)),n)>=0.0){return 0.0;}
        }
    }
    let mut best=dist_sq(a,closest_triangle(a,t)).min(dist_sq(b,closest_triangle(b,t)));
    for (u,v) in [(x,y),(y,z),(z,x)]{best=best.min(segment_segment_sq(a,b,u,v));}best
}
impl TriangleBvh{
    pub fn triangle(&self,index:usize)->Option<Triangle>{self.triangles.get(index).copied()}
    /// Swept-sphere/triangle overlap using exact finite segment-to-triangle
    /// distance (including face intersection and closest edge pairs). Does not
    /// compute a penetration response or mutate the input capsule.
    pub fn intersect_capsule(&self,capsule:crate::Capsule,work_limit:usize,result_limit:usize)->Result<Vec<usize>,MathError>{
        let a=d(capsule.start());let b=d(capsule.end());let rr=f64::from(capsule.radius()).powi(2);
        self.volume_query(|bounds|capsule.intersects_box(bounds),|t|segment_triangle_sq(a,b,triangle_points(t))<=rr,work_limit,result_limit)
    }
    /// Oriented box overlap: OBB/AABB broad phase followed by triangle SAT in
    /// the box-local coordinate frame, no intermediate f32 projection.
    pub fn intersect_obb(&self,obb:crate::OBB,work_limit:usize,result_limit:usize)->Result<Vec<usize>,MathError>{
        let h=d(obb.half_size());
        self.volume_query(|bounds|obb.intersects_box3(bounds),|t|triangle_centered_box(triangle_points(t).map(|p|obb.local(p)),h),work_limit,result_limit)
    }
}
