//! Oriented box and swept sphere spatial queries, with f64 intermediate math.
//! Source-level comparison: Three.js r188 OBB and Capsule addons.
use crate::{Box3,MathError,Matrix3,Matrix4,Plane,Ray,Sphere,Vector3};

type V=[f64;3];
fn v(p:Vector3)->V{p.to_array().map(f64::from)}
fn vec(a:V)->Result<Vector3,MathError>{
    let p=Vector3::new(a[0] as f32,a[1] as f32,a[2] as f32);
    if p.is_finite(){Ok(p)}else{Err(MathError::NonFinite)}
}
fn dot(a:V,b:V)->f64{a.into_iter().zip(b).map(|(x,y)|x*y).sum()}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn add(a:V,b:V)->V{std::array::from_fn(|i|a[i]+b[i])}
fn mul(a:V,k:f64)->V{a.map(|x|x*k)}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn norm(a:V)->f64{dot(a,a).sqrt()}
fn axes(r:Matrix3)->[V;3]{std::array::from_fn(|i|std::array::from_fn(|j|f64::from(r.elements[i*3+j])))}
fn valid_box(b:Box3)->bool{!b.is_empty()&&b.min.is_finite()&&b.max.is_finite()}
fn dist_box_sq(p:V,lo:V,hi:V)->f64{(0..3).map(|i|{let d=p[i]-p[i].clamp(lo[i],hi[i]);d*d}).sum()}
fn closest_segment(p:V,a:V,b:V)->V{let d=sub(b,a);let q=dot(d,d);if q==0.0{a}else{add(a,mul(d,(dot(sub(p,a),d)/q).clamp(0.0,1.0)))}}

#[derive(Debug,Clone,Copy,PartialEq)]
pub struct OBB{center:Vector3,half_size:Vector3,rotation:Matrix3}
impl Default for OBB{fn default()->Self{Self{center:Vector3::ZERO,half_size:Vector3::ZERO,rotation:Matrix3::default()}}}
impl OBB{
    /// Finite nonnegative half-extents and approximately orthonormal column basis.
    /// Removes small storage roundoff by orthogonalizing the basis, not by
    /// approximating a sheared box.
    pub fn new(center:Vector3,half_size:Vector3,rotation:Matrix3)->Result<Self,MathError>{
        if !center.is_finite()||!half_size.is_finite()||rotation.elements.iter().any(|x|!x.is_finite()){return Err(MathError::NonFinite);}
        if half_size.to_array().iter().any(|&x|x<0.0){return Err(MathError::InvalidParameter);}
        let [a,b,c]=axes(rotation);
        let tol=2e-6;
        if [a,b,c].iter().any(|&x|(norm(x)-1.0).abs()>tol)||dot(a,b).abs()>tol||dot(a,c).abs()>tol||dot(b,c).abs()>tol{return Err(MathError::UnsupportedFeature("nonorthogonal OBB basis"));}
        let a=mul(a,1.0/norm(a));let b=sub(b,mul(a,dot(a,b)));let b=mul(b,1.0/norm(b));
        // A reflected axis gives the same symmetric volume. Canonicalize to
        // a right-handed basis and keep all half-extents positive.
        let c=cross(a,b);let rotation=Matrix3::from_array(std::array::from_fn(|i|[a,b,c][i/3][i%3] as f32));
        Ok(Self{center,half_size,rotation})
    }
    pub fn set(&mut self,center:Vector3,half_size:Vector3,rotation:Matrix3)->Result<&mut Self,MathError>{*self=Self::new(center,half_size,rotation)?;Ok(self)}
    pub fn copy(&mut self,other:Self)->&mut Self{*self=other;self}
    pub fn center(self)->Vector3{self.center}
    pub fn half_size(self)->Vector3{self.half_size}
    pub fn rotation(self)->Matrix3{self.rotation}
    pub fn get_size(self)->Result<Vector3,MathError>{vec(mul(v(self.half_size),2.0))}
    pub fn equals(self,b:Self)->bool{self==b}
    pub fn from_box3(b:Box3)->Result<Self,MathError>{
        if !valid_box(b){return Err(MathError::InvalidParameter);}
        let lo=v(b.min);let hi=v(b.max);Self::new(vec(mul(add(lo,hi),0.5))?,vec(mul(sub(hi,lo),0.5))?,Matrix3::default())
    }
    fn basis(self)->[V;3]{
        // Reconstruct an orthonormal frame in f64 from (rounded) stored f32 columns.
        let [a,b,_]=axes(self.rotation);let a=mul(a,1.0/norm(a));let b=sub(b,mul(a,dot(a,b)));let b=mul(b,1.0/norm(b));[a,b,cross(a,b)]
    }
    pub(crate) fn local(self,p:[f64;3])->[f64;3]{let d=sub(p,v(self.center));self.basis().map(|a|dot(d,a))}
    fn project_radius(self,axis:V)->f64{let h=v(self.half_size);self.basis().into_iter().zip(h).map(|(a,h)|h*dot(a,axis).abs()).sum()}
    fn to_world(self,p:V)->V{let mut q=v(self.center);for (a,t) in self.basis().into_iter().zip(p){q=add(q,mul(a,t));}q}
    pub fn clamp_point(self,p:Vector3)->Result<Vector3,MathError>{
        if !p.is_finite(){return Err(MathError::NonFinite);}
        let q=self.local(v(p));let h=v(self.half_size);vec(self.to_world(std::array::from_fn(|i|q[i].clamp(-h[i],h[i]))))
    }
    pub fn contains_point(self,p:Vector3)->bool{
        if !p.is_finite(){return false;}let q=self.local(v(p));let h=v(self.half_size);(0..3).all(|i|q[i].abs()<=h[i])
    }
    pub fn intersects_sphere(self,s:Sphere)->bool{
        if s.is_empty()||!s.center.is_finite()||!s.radius.is_finite(){return false;}
        let h=v(self.half_size);dist_box_sq(self.local(v(s.center)),mul(h,-1.0),h)<=f64::from(s.radius).powi(2)
    }
    pub fn intersects_plane(self,p:Plane)->bool{
        if !p.normal.is_finite()||!p.constant.is_finite()||p.normal==Vector3::ZERO{return false;}
        let n=v(p.normal);(dot(n,v(self.center))+f64::from(p.constant)).abs()<=self.project_radius(n)
    }
    /// Full 15-axis separating-axis test. Epsilon is a world-distance tolerance,
    /// not an inflation applied separately to every basis dot product.
    pub fn intersects_obb(self,b:Self,epsilon:f32)->Result<bool,MathError>{
        if !epsilon.is_finite()||epsilon<0.0{return Err(MathError::InvalidParameter);}
        Ok(sat(self.basis(),v(self.half_size),b.basis(),v(b.half_size),sub(v(b.center),v(self.center)),f64::from(epsilon)))
    }
    pub fn intersects_box3(self,b:Box3)->bool{
        if !valid_box(b){return false;}let lo=v(b.min);let hi=v(b.max);
        sat(self.basis(),v(self.half_size),[[1.0,0.0,0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]],mul(sub(hi,lo),0.5),sub(mul(add(lo,hi),0.5),v(self.center)),0.0)
    }
    /// Ray origins within the box return the exit, including tangent contact.
    pub fn intersect_ray(self,ray:Ray)->Result<Option<Vector3>,MathError>{
        if !ray.origin.is_finite()||!ray.direction.is_finite()||ray.direction==Vector3::ZERO{return Err(MathError::InvalidParameter);}
        let p=self.local(v(ray.origin));let d=self.basis().map(|a|dot(a,v(ray.direction)));let h=v(self.half_size);
        let mut lo=f64::NEG_INFINITY;let mut hi=f64::INFINITY;
        for i in 0..3{if d[i]==0.0{if p[i].abs()>h[i]{return Ok(None);}}else{let a=(-h[i]-p[i])/d[i];let b=(h[i]-p[i])/d[i];lo=lo.max(a.min(b));hi=hi.min(a.max(b));if hi<lo{return Ok(None);}}}
        if hi<0.0{return Ok(None);}
        let t=if lo>=0.0{lo}else{hi};Ok(Some(vec(add(v(ray.origin),mul(v(ray.direction),t)))?))
    }
    pub fn intersects_ray(self,ray:Ray)->Result<bool,MathError>{Ok(self.intersect_ray(ray)?.is_some())}
    /// Exact OBB representation for affine maps whose action on this basis
    /// preserves orthogonality. Rejects projective transforms, shear and
    /// singular maps; does not silently enlarge to an approximate AABB.
    pub fn apply_matrix4(&mut self,m:Matrix4)->Result<&mut Self,MathError>{
        let e=m.elements;if e.iter().any(|x|!x.is_finite()){return Err(MathError::NonFinite);}
        if e[3]!=0.0||e[7]!=0.0||e[11]!=0.0||e[15]!=1.0{return Err(MathError::UnsupportedFeature("projective OBB transform"));}
        let linear=|p:V|std::array::from_fn(|r|(0..3).map(|i|p[i]*f64::from(e[i*4+r])).sum());
        let a=self.basis().map(linear);let scale=a.map(norm);if scale.iter().any(|&x|x==0.0){return Err(MathError::Singular);}
        let n:[V;3]=std::array::from_fn(|i|mul(a[i],1.0/scale[i]));
        let r=Matrix3::from_array(std::array::from_fn(|i|n[i/3][i%3] as f32));
        let h=v(self.half_size);let h=vec(std::array::from_fn(|i|h[i]*scale[i]))?;
        let center=vec(add(linear(v(self.center)),[f64::from(e[12]),f64::from(e[13]),f64::from(e[14])]))?;
        *self=Self::new(center,h,r)?;Ok(self)
    }
}

fn sat(a_axes:[V;3],ah:V,b_axes:[V;3],bh:V,d:V,epsilon:f64)->bool{
    let radius=|axes:[V;3],h:V,n:V|axes.into_iter().zip(h).map(|(axis,h)|h*dot(axis,n).abs()).sum::<f64>();
    let separated=|axis:V|{let length=norm(axis);length>0.0&&dot(d,axis).abs()>radius(a_axes,ah,axis)+radius(b_axes,bh,axis)+epsilon*length};
    if a_axes.into_iter().chain(b_axes).any(separated){return false;}
    for a in a_axes{for b in b_axes{if separated(cross(a,b)){return false;}}}true
}

/// A finite swept sphere on a closed line segment.
#[derive(Debug,Clone,Copy,PartialEq)]
pub struct Capsule{start:Vector3,end:Vector3,radius:f32}
impl Default for Capsule{fn default()->Self{Self{start:Vector3::ZERO,end:Vector3::Y,radius:1.0}}}
impl Capsule{
    pub fn new(start:Vector3,end:Vector3,radius:f32)->Result<Self,MathError>{
        if !start.is_finite()||!end.is_finite()||!radius.is_finite(){return Err(MathError::NonFinite);}
        if radius<0.0{return Err(MathError::InvalidParameter);}Ok(Self{start,end,radius})
    }
    pub fn set(&mut self,start:Vector3,end:Vector3,radius:f32)->Result<&mut Self,MathError>{*self=Self::new(start,end,radius)?;Ok(self)}
    pub fn copy(&mut self,b:Self)->&mut Self{*self=b;self}
    pub fn start(self)->Vector3{self.start}
    pub fn end(self)->Vector3{self.end}
    pub fn radius(self)->f32{self.radius}
    pub fn get_center(self)->Vector3{self.start*0.5+self.end*0.5}
    pub fn translate(&mut self,d:Vector3)->Result<&mut Self,MathError>{*self=Self::new(self.start+d,self.end+d,self.radius)?;Ok(self)}
    pub fn closest_axis_point(self,p:Vector3)->Result<Vector3,MathError>{if !p.is_finite(){return Err(MathError::NonFinite);}vec(closest_segment(v(p),v(self.start),v(self.end)))}
    pub fn contains_point(self,p:Vector3)->bool{
        if !p.is_finite(){return false;}let p=v(p);let d=sub(p,closest_segment(p,v(self.start),v(self.end)));dot(d,d)<=f64::from(self.radius).powi(2)
    }
    pub fn intersects_sphere(self,s:Sphere)->bool{
        if s.is_empty()||!s.radius.is_finite()||!s.center.is_finite(){return false;}
        let p=v(s.center);let d=sub(p,closest_segment(p,v(self.start),v(self.end)));dot(d,d)<=(f64::from(self.radius)+f64::from(s.radius)).powi(2)
    }
    pub fn intersects_box(self,b:Box3)->bool{
        if !valid_box(b){return false;}segment_box_sq(v(self.start),v(self.end),v(b.min),v(b.max))<=f64::from(self.radius).powi(2)
    }
    pub fn intersects_obb(self,b:OBB)->bool{
        let h=v(b.half_size);segment_box_sq(b.local(v(self.start)),b.local(v(self.end)),mul(h,-1.0),h)<=f64::from(self.radius).powi(2)
    }
}
// Squared distance between a segment and a closed box. On each parameter
// interval between face crossings, point/box distance is a quadratic.
// Minimize that piece exactly (up to f64 roundoff) with at most seven intervals.
fn segment_box_sq(a:V,b:V,lo:V,hi:V)->f64{
    let d=sub(b,a);let mut cuts=[0.0f64;8];cuts[1]=1.0;let mut n=2;
    for i in 0..3{if d[i]!=0.0{for x in [lo[i],hi[i]]{let t=(x-a[i])/d[i];if t>0.0&&t<1.0{cuts[n]=t;n+=1;}}}}
    cuts[..n].sort_by(f64::total_cmp);let mut best=dist_box_sq(a,lo,hi).min(dist_box_sq(b,lo,hi));
    for w in cuts[..n].windows(2){let l=w[0];let r=w[1];let mid=(l+r)*0.5;let p=add(a,mul(d,mid));let mut qa=0.0;let mut qb=0.0;
        for i in 0..3{let boundary=if p[i]<lo[i]{lo[i]}else if p[i]>hi[i]{hi[i]}else{continue};qa+=d[i]*d[i];qb+=d[i]*(a[i]-boundary);}
        let t=if qa==0.0{mid}else{(-qb/qa).clamp(l,r)};
        for t in [l,t,r]{best=best.min(dist_box_sq(add(a,mul(d,t)),lo,hi));}
    }best
}
