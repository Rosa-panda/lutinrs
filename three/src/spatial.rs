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
    pub(crate) fn root_bounds(&self)->Option<Box3>{self.nodes.first().map(|n|n.bounds)}
    /// Conservative miss certificate for a family of rays whose points stay
    /// within expansion of a central segment. f64 slabs with outward numeric
    /// margin; non-finite bounds never produce a false miss.
    pub(crate) fn bundle_misses_root(&self,origin:Vector3,direction:Vector3,max:f32,expansion:f32)->bool{
        let Some(bounds)=self.root_bounds()else{return true;};
        if !origin.is_finite()||!direction.is_finite()||!expansion.is_finite()||expansion<0.0||max.is_nan()||max<0.0{return false;}
        let p=origin.to_array();let d=direction.to_array();let lo=bounds.min.to_array();let hi=bounds.max.to_array();
        let scale=p.into_iter().chain(lo).chain(hi).map(|x|f64::from(x).abs()).fold(1.0,f64::max);
        let pad=f64::from(expansion)+scale*32.0*f64::from(f32::EPSILON);
        let(mut entry,mut exit)=(0.0f64,f64::from(max)+pad);
        for i in 0..3{
            let p=f64::from(p[i]);let d=f64::from(d[i]);
            let a=f64::from(lo[i])-pad;let b=f64::from(hi[i])+pad;
            if d==0.0{if p<a||p>b{return true;}}else{
                let u=(a-p)/d;let v=(b-p)/d;
                entry=entry.max(u.min(v));exit=exit.min(u.max(v));
                if exit<entry{return true;}
            }
        }
        false
    }
    pub(crate) fn ball_misses_root(&self,point:Vector3,radius:f32)->bool{
        let Some(bounds)=self.root_bounds()else{return true;};
        if !point.is_finite()||!radius.is_finite()||radius<0.0{return false;}
        let p=point.to_array();let lo=bounds.min.to_array();let hi=bounds.max.to_array();
        let scale=p.into_iter().chain(lo).chain(hi).map(|x|f64::from(x).abs()).fold(1.0,f64::max);
        let r=f64::from(radius)+scale*32.0*f64::from(f32::EPSILON);
        let distance=(0..3).map(|i|{let v=f64::from(p[i]);let d=v-v.clamp(f64::from(lo[i]),f64::from(hi[i]));d*d}).sum::<f64>();
        distance>r*r
    }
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
            let node=self.nodes[index];
            // Any-hit returns before closest changes. Its non-root children
            // were already slab-tested when queued. Nearest-hit must retest
            // after another branch changes closest; retain that path intact.
            if (!first||index==0)&&Self::slab(node.bounds,ray,min_distance,closest).is_none(){continue;}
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

/// Ordinary scene octree build options. A triangle fitting wholly in one
/// octant is assigned there; spanning triangles are kept at its parent.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct OctreeOptions{pub triangles_per_leaf:usize,pub max_level:u8}
impl Default for OctreeOptions{fn default()->Self{Self{triangles_per_leaf:8,max_level:16}}}
#[derive(Clone,Debug,PartialEq)]
struct Octant{bounds:Box3,items:Vec<usize>,children:[Option<usize>;8]}
#[derive(Clone,Debug,PartialEq)]
pub struct Octree{
    triangles:Vec<Triangle>,nodes:Vec<Octant>,
    bounds:Option<Box3>,configured_box:Option<Box3>,built:bool,
    pub layers:crate::Layers,options:OctreeOptions,
}
impl Default for Octree{fn default()->Self{Self{triangles:Vec::new(),nodes:Vec::new(),bounds:None,configured_box:None,built:false,layers:crate::Layers::default(),options:OctreeOptions::default()}}}
impl Octree{
    pub fn new(bounds:Option<Box3>)->Result<Self,MathError>{Self::with_options(bounds,OctreeOptions::default())}
    pub fn with_options(bounds:Option<Box3>,options:OctreeOptions)->Result<Self,MathError>{
        if bounds.is_some_and(|b|!valid_box(b))||options.triangles_per_leaf==0||options.triangles_per_leaf>1_000_000||options.max_level>20{return Err(MathError::InvalidParameter);}
        Ok(Self{configured_box:bounds,options,..Self::default()})
    }
    pub fn bounds(&self)->Option<Box3>{self.bounds}
    pub fn root_box(&self)->Option<Box3>{self.configured_box.or(self.bounds)}
    pub fn options(&self)->OctreeOptions{self.options}
    pub fn triangle_count(&self)->usize{self.triangles.len()}
    pub fn node_count(&self)->usize{self.nodes.len()}
    /// Read-only authored build-order child octant boxes (excluding root).
    /// The debug helper can inspect a built tree without exposing triangle
    /// ownership or mutating the subdivision.
    pub fn subtree_boxes(&self)->Result<impl Iterator<Item=Box3>+'_,MathError>{
        if !self.built{return Err(MathError::InvalidParameter);}
        Ok(self.nodes.iter().skip(1).map(|node|node.bounds))
    }
    pub fn triangle(&self,index:usize)->Option<Triangle>{self.triangles.get(index).copied()}
    pub fn add_triangle(&mut self,t:Triangle)->Result<&mut Self,MathError>{
        if self.triangles.len()>=1_000_000||[t.a,t.b,t.c].iter().any(|p|!p.is_finite()){return Err(MathError::InvalidParameter);}
        if self.configured_box.is_some_and(|b|[t.a,t.b,t.c].iter().any(|&p|!b.contains_point(p))){return Err(MathError::InvalidParameter);}
        let mut b=self.bounds.unwrap_or_default();for p in [t.a,t.b,t.c]{b.expand_by_point(p);}
        self.bounds=Some(b);self.triangles.push(t);
        // An edited octree must explicitly rebuild before further queries.
        if self.built{self.nodes.clear();self.built=false;}Ok(self)
    }
    pub fn calc_box(&self)->Option<Box3>{self.root_box()}
    pub fn clear(&mut self){self.triangles.clear();self.nodes.clear();self.bounds=None;self.configured_box=None;self.built=false;}
    pub fn build(&mut self)->Result<&mut Self,MathError>{
        let mut nodes=Vec::new();
        if !self.triangles.is_empty(){
            let b=self.root_box().ok_or(MathError::InvalidParameter)?;
            let tri_bounds:Vec<_>=self.triangles.iter().map(|t|Box3::from_points(&[t.a,t.b,t.c])).collect();
            let items=(0..self.triangles.len()).collect();Self::split(&mut nodes,&tri_bounds,b,items,0,self.options)?;
        }
        self.nodes=nodes;self.built=true;Ok(self)
    }
    fn split(nodes:&mut Vec<Octant>,tri_bounds:&[Box3],b:Box3,items:Vec<usize>,depth:u8,options:OctreeOptions)->Result<usize,MathError>{
        if nodes.len()>=1_000_000{return Err(MathError::InvalidParameter);}
        let index=nodes.len();nodes.push(Octant{bounds:b,items:Vec::new(),children:[None;8]});
        if depth>=options.max_level||items.len()<=options.triangles_per_leaf{
            nodes[index].items=items;return Ok(index);
        }
        let lo=b.min.to_array();let hi=b.max.to_array();let mid:[f32;3]=std::array::from_fn(|i|(f64::from(lo[i])*0.5+f64::from(hi[i])*0.5)as f32);
        // A numerically unsplittable box is a leaf, rather than looping on
        // the same rounded bounds. Degenerate axes use the low half.
        let split_axes:[bool;3]=std::array::from_fn(|i|mid[i]>lo[i]&&mid[i]<hi[i]);
        if !split_axes.contains(&true){nodes[index].items=items;return Ok(index);}
        let mut children:[Vec<usize>;8]=std::array::from_fn(|_|Vec::new());
        for i in items{
            let a=tri_bounds[i].min.to_array();let z=tri_bounds[i].max.to_array();let mut slot=0;let mut fits=true;
            for k in 0..3{if split_axes[k]{
                if z[k]<=mid[k]{}else if a[k]>=mid[k]{slot|=1<<k;}else{fits=false;break;}
            }}
            if fits{children[slot].push(i);}else{nodes[index].items.push(i);}
        }
        for (slot,items) in children.into_iter().enumerate(){
            if items.is_empty(){continue;}
            let a:[f32;3]=std::array::from_fn(|k|if split_axes[k]&&slot&(1<<k)!=0{mid[k]}else{lo[k]});
            let z:[f32;3]=std::array::from_fn(|k|if split_axes[k]&&slot&(1<<k)==0{mid[k]}else{hi[k]});
            let b=Box3::new(Vector3::new(a[0],a[1],a[2]),Vector3::new(z[0],z[1],z[2]));
            let child=Self::split(nodes,tri_bounds,b,items,depth+1,options)?;nodes[index].children[slot]=Some(child);
        }Ok(index)
    }
    fn query(&self,mut bounds_test:impl FnMut(Box3)->bool,mut triangle_test:impl FnMut(usize,Triangle)->bool,work_limit:usize,result_limit:usize)->Result<Vec<usize>,MathError>{
        if !self.built||work_limit==0||result_limit>1_000_000{return Err(MathError::InvalidParameter);}
        let mut result=Vec::new();if self.nodes.is_empty(){return Ok(result);}
        let mut stack=vec![0usize];let mut work=0;
        while let Some(i)=stack.pop(){
            work+=1;if work>work_limit{return Err(MathError::InvalidParameter);}
            let node=&self.nodes[i];if !bounds_test(node.bounds){continue;}
            for &i in &node.items{work+=1;if work>work_limit{return Err(MathError::InvalidParameter);}
                if triangle_test(i,self.triangles[i]){if result.len()>=result_limit{return Err(MathError::InvalidParameter);}result.push(i);}
            }
            stack.extend(node.children.iter().rev().flatten().copied());
        }
        result.sort_unstable();Ok(result)
    }
    fn valid_ray(ray:Ray)->bool{ray.origin.is_finite()&&ray.direction.is_finite()&&(ray.direction.length()-1.0).abs()<=0.001}
    /// Conservative candidate triangles, unlike the exact overlap methods.
    /// Source IDs are unique even for triangles spanning many octants.
    pub fn get_ray_triangles(&self,ray:Ray,work:usize,limit:usize)->Result<Vec<usize>,MathError>{
        if !Self::valid_ray(ray){return Err(MathError::InvalidParameter);}
        self.query(|b|TriangleBvh::slab(b,ray,0.0,f32::INFINITY).is_some(),|_,_|true,work,limit)
    }
    pub fn get_box_triangles(&self,b:Box3,work:usize,limit:usize)->Result<Vec<usize>,MathError>{
        if !valid_box(b){return Err(MathError::InvalidParameter);}self.query(|a|overlap_box(a,b),|_,_|true,work,limit)
    }
    pub fn get_sphere_triangles(&self,s:crate::Sphere,work:usize,limit:usize)->Result<Vec<usize>,MathError>{
        if !s.center.is_finite()||!s.radius.is_finite()||s.radius<0.0{return Err(MathError::InvalidParameter);}
        let p=d(s.center);let rr=f64::from(s.radius).powi(2);
        self.query(|b|point_box_sq(p,b)<=rr,|_,_|true,work,limit)
    }
    pub fn get_capsule_triangles(&self,c:crate::Capsule,work:usize,limit:usize)->Result<Vec<usize>,MathError>{
        self.query(|b|c.intersects_box(b),|_,_|true,work,limit)
    }
    pub fn overlap_box(&self,b:Box3,work:usize,limit:usize)->Result<Vec<usize>,MathError>{
        if !valid_box(b){return Err(MathError::InvalidParameter);}self.query(|a|overlap_box(a,b),|_,t|triangle_box(triangle_points(t),b),work,limit)
    }
    pub fn overlap_sphere(&self,s:crate::Sphere,work:usize,limit:usize)->Result<Vec<usize>,MathError>{
        if !s.center.is_finite()||!s.radius.is_finite()||s.radius<0.0{return Err(MathError::InvalidParameter);}
        let p=d(s.center);let rr=f64::from(s.radius).powi(2);
        self.query(|b|point_box_sq(p,b)<=rr,|_,t|dist_sq(p,closest_triangle(p,triangle_points(t)))<=rr,work,limit)
    }
    pub fn overlap_capsule(&self,c:crate::Capsule,work:usize,limit:usize)->Result<Vec<usize>,MathError>{
        let a=d(c.start());let b=d(c.end());let rr=f64::from(c.radius()).powi(2);
        self.query(|bounds|c.intersects_box(bounds),|_,t|segment_triangle_sq(a,b,triangle_points(t))<=rr,work,limit)
    }
    /// Nearest ray intersection with explicit winding/backface policy.
    pub fn ray_intersect(&self,ray:Ray,backface_culling:bool,work_limit:usize)->Result<Option<SpatialHit>,MathError>{
        if !Self::valid_ray(ray){return Err(MathError::InvalidParameter);}
        let mut hit:Option<SpatialHit>=None;
        self.query(|b|TriangleBvh::slab(b,ray,0.0,f32::INFINITY).is_some(),|i,t|{
            if let Some(point)=ray.intersect_triangle(t,backface_culling){
                let distance=(point-ray.origin).dot(ray.direction);
                if distance.is_finite()&&distance>=0.0&&hit.is_none_or(|h|distance<h.distance||distance==h.distance&&i<h.triangle_index){hit=Some(SpatialHit{triangle_index:i,distance,point});}
            }false
        },work_limit,0)?;
        Ok(hit)
    }
    /// Build from authored static triangle data under a node. Layers affect
    /// geometry inclusion, not subtree traversal. Geometry transforms are
    /// affine; LOD branches and active renderer/animation deformation are
    /// intentionally outside this static geometry query.
    pub fn from_graph_node(&mut self,node:&crate::Node)->Result<&mut Self,MathError>{
        let mut next=Self::with_options(self.configured_box,self.options)?;next.layers=self.layers;
        let mut visited=0;collect_octree(node,crate::Matrix4::new(),0,&mut next,&mut visited)?;next.build()?;*self=next;Ok(self)
    }
}
fn collect_octree(node:&crate::Node,parent:crate::Matrix4,depth:usize,tree:&mut Octree,visited:&mut usize)->Result<(),MathError>{
    use crate::{Node,AdditionalObject,BufferGeometry,Matrix4};
    *visited=visited.checked_add(1).filter(|&n|n<=1_000_000).ok_or(MathError::InvalidParameter)?;
    if depth>=128{return Err(MathError::InvalidParameter);}
    let world=parent.multiplied(node.object().local_matrix()?);
    let e=world.elements;if e[3]!=0.0||e[7]!=0.0||e[11]!=0.0||e[15]!=1.0||e.iter().any(|v|!v.is_finite()){return Err(MathError::UnsupportedFeature("non-affine octree node transform"));}
    fn append(tree:&mut Octree,g:&BufferGeometry,m:Matrix4)->Result<(),MathError>{
        let e=m.elements;if e[3]!=0.0||e[7]!=0.0||e[11]!=0.0||e[15]!=1.0||e.iter().any(|v|!v.is_finite()){return Err(MathError::UnsupportedFeature("non-affine octree instance transform"));}
        g.validate().map_err(|_|MathError::InvalidParameter)?;
        if tree.triangle_count().checked_add(g.indices.len()/3).is_none_or(|n|n>1_000_000){return Err(MathError::InvalidParameter);}
        for &[a,b,c] in g.indices.as_chunks::<3>().0{
            tree.add_triangle(Triangle::new(m.transform_point(g.positions[a as usize])?,m.transform_point(g.positions[b as usize])?,m.transform_point(g.positions[c as usize])?))?;
        }Ok(())
    }
    if tree.layers.test(node.object().layers){
        match node{
            Node::Mesh(m)=>append(tree,&m.geometry,world)?,
            Node::Instanced(m)=>for instance in &m.instances{append(tree,&m.geometry,world.multiplied(instance.local_matrix()?))?;},
            Node::Additional(a)=>match a.as_ref(){
                AdditionalObject::MultiMesh(m)=>for p in &m.primitives{append(tree,&p.geometry,world)?;},
                AdditionalObject::TypedInstanced(m)=>{
                    if m.instances.len()>100_000{return Err(MathError::InvalidParameter);}
                    let g=&m.geometry;g.validate().map_err(|_|MathError::InvalidParameter)?;
                    let p=g.get_attribute("position").ok_or(MathError::InvalidParameter)?;
                    let count=g.index.as_ref().map_or(p.count(),Vec::len);
                    if p.count()>1_000_000||count%3!=0||(count/3).checked_mul(m.instances.len()).and_then(|n|n.checked_add(tree.triangle_count())).is_none_or(|n|n>1_000_000){return Err(MathError::InvalidParameter);}
                    // Static authored base positions match other Octree paths.
                    let mut positions=Vec::with_capacity(p.count());
                    for i in 0..p.count(){let v=Vector3::new(p.get_component(i,0).map_err(|_|MathError::InvalidParameter)?as f32,p.get_component(i,1).map_err(|_|MathError::InvalidParameter)?as f32,p.get_component(i,2).map_err(|_|MathError::InvalidParameter)?as f32);if !v.is_finite(){return Err(MathError::NonFinite);}positions.push(v);}
                    for instance in &m.instances{
                        let transform=world.multiplied(instance.local_matrix()?);
                        let point=|i:usize|->Result<Vector3,MathError>{let i=g.index.as_ref().map_or(i,|v|v[i]as usize);transform.transform_point(*positions.get(i).ok_or(MathError::InvalidParameter)?)};
                        for i in (0..count).step_by(3){tree.add_triangle(Triangle::new(point(i)?,point(i+1)?,point(i+2)?))?;}
                    }
                },
                AdditionalObject::TypedMesh(m)=>{
                    let g=&m.geometry;g.validate().map_err(|_|MathError::InvalidParameter)?;
                    // Match source: static authored base positions rather than
                    // renderer or morph/skin-deformed positions.
                    let p=g.get_attribute("position").ok_or(MathError::InvalidParameter)?;
                    let count=g.index.as_ref().map_or(p.count(),Vec::len);
                    if count%3!=0||tree.triangle_count().checked_add(count/3).is_none_or(|n|n>1_000_000){return Err(MathError::InvalidParameter);}
                    let point=|i:usize|->Result<Vector3,MathError>{
                        let i=g.index.as_ref().map_or(i,|v|v[i]as usize);
                        let v=Vector3::new(p.get_component(i,0).map_err(|_|MathError::InvalidParameter)?as f32,p.get_component(i,1).map_err(|_|MathError::InvalidParameter)?as f32,p.get_component(i,2).map_err(|_|MathError::InvalidParameter)?as f32);
                        world.transform_point(v)
                    };
                    for i in (0..count).step_by(3){tree.add_triangle(Triangle::new(point(i)?,point(i+1)?,point(i+2)?))?;}
                },
                AdditionalObject::Batched(b)=>for instance in b.instances.iter().flatten(){
                    let g=b.geometries.get(instance.geometry_id).and_then(Option::as_ref).ok_or(MathError::InvalidParameter)?;
                    append(tree,g,world.multiplied(instance.object.local_matrix()?))?;
                },
                AdditionalObject::Lod(_)=>return Err(MathError::UnsupportedFeature("octree LOD selection")),
                _=>{}
            },_=>{}
        }
    }
    if matches!(node,Node::Additional(a) if matches!(a.as_ref(),AdditionalObject::Lod(_))){return Err(MathError::UnsupportedFeature("octree LOD selection"));}
    for child in node.children(){collect_octree(child,world,depth+1,tree,visited)?;}
    Ok(())
}
