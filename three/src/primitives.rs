use crate::{BufferGeometry, GeometryError, Vector2, Vector3};
use std::{f32::consts::{PI, TAU}, ops::{Deref, DerefMut}};

// Bound construction work independently of u32 index capacity.
const MAX_VERTICES: usize = 1_000_000;
fn grid(a: usize, b: usize, min_a: usize, min_b: usize) -> Result<(), GeometryError> {
    if a < min_a || b < min_b || a >= MAX_VERTICES || b >= MAX_VERTICES {
        return Err(GeometryError::InvalidParameter);
    }
    if (a + 1).checked_mul(b + 1).is_none_or(|n| n > MAX_VERTICES) {
        return Err(GeometryError::TooManyVertices);
    }
    Ok(())
}
fn positive(values: &[f32]) -> Result<(), GeometryError> {
    if values.iter().all(|v| v.is_finite() && *v > 0.0) { Ok(()) } else { Err(GeometryError::InvalidParameter) }
}
fn vertex(g: &mut BufferGeometry, p: Vector3, n: Vector3, uv: Vector2) -> u32 {
    let i = g.positions.len() as u32;
    g.positions.push(p); g.normals.push(n); g.uvs.push(uv);
    i
}
fn quad(g: &mut BufferGeometry, a: u32, b: u32, c: u32, d: u32) {
    g.indices.extend([a,b,d,b,c,d]);
}
macro_rules! geometry_type {
    ($name:ident) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name(BufferGeometry);
        impl Deref for $name { type Target=BufferGeometry; fn deref(&self)->&BufferGeometry {&self.0} }
        impl DerefMut for $name { fn deref_mut(&mut self)->&mut BufferGeometry {&mut self.0} }
        impl From<$name> for BufferGeometry {fn from(value:$name)->Self {value.0}}
    };
}
geometry_type!(BoxGeometry);
geometry_type!(SphereGeometry);
geometry_type!(PlaneGeometry);
geometry_type!(CircleGeometry);
geometry_type!(CylinderGeometry);
geometry_type!(ConeGeometry);
geometry_type!(TorusGeometry);

impl BoxGeometry {
    /// Six flat faces. This initial version uses one quad per face (no subdivisions).
    /// Panics for invalid dimensions; use `try_new` for externally supplied values.
    pub fn new(width: f32,height: f32,depth: f32)->Self {
        Self::try_new(width,height,depth).expect("positive box dimensions")
    }
    pub fn try_new(width:f32,height:f32,depth:f32)->Result<Self,GeometryError> {
        positive(&[width,height,depth])?;
        let (x,y,z)=(width*0.5,height*0.5,depth*0.5);
        let mut g=BufferGeometry::new();
        let faces=[
            (Vector3::X*x,Vector3::Z*(-z),Vector3::Y*y,Vector3::X),
            (Vector3::X*(-x),Vector3::Z*z,Vector3::Y*y,Vector3::X*(-1.0)),
            (Vector3::Y*y,Vector3::X*x,Vector3::Z*(-z),Vector3::Y),
            (Vector3::Y*(-y),Vector3::X*x,Vector3::Z*z,Vector3::Y*(-1.0)),
            (Vector3::Z*z,Vector3::X*x,Vector3::Y*y,Vector3::Z),
            (Vector3::Z*(-z),Vector3::X*(-x),Vector3::Y*y,Vector3::Z*(-1.0)),
        ];
        for (p,u,v,n) in faces {
            let a=vertex(&mut g,p-u-v,n,Vector2::new(0.0,0.0));
            let b=vertex(&mut g,p+u-v,n,Vector2::new(1.0,0.0));
            let c=vertex(&mut g,p+u+v,n,Vector2::new(1.0,1.0));
            let d=vertex(&mut g,p-u+v,n,Vector2::new(0.0,1.0));
            quad(&mut g,a,b,c,d);
        }
        g.validate()?; Ok(Self(g))
    }
}
impl Default for BoxGeometry {fn default()->Self { Self::new(1.0,1.0,1.0) }}

impl SphereGeometry {
    /// Full sphere in the Three.js axis convention; partial arcs are not implemented.
    /// Panics for invalid arguments. See `try_new` for fallible construction.
    pub fn new(radius:f32,width_segments:usize,height_segments:usize)->Self {
        Self::try_new(radius,width_segments,height_segments).expect("valid sphere parameters")
    }
    pub fn try_new(radius:f32,width_segments:usize,height_segments:usize)->Result<Self,GeometryError> {
        positive(&[radius])?; grid(width_segments,height_segments,3,2)?;
        let mut g=BufferGeometry::new();
        let stride=width_segments+1;
        for j in 0..=height_segments {
            let v=j as f32/height_segments as f32;
            let (sin_theta,cos_theta)=if j==0 {(0.0,1.0)} else if j==height_segments {(0.0,-1.0)} else {(PI*v).sin_cos()};
            for i in 0..=width_segments {
                let u=i as f32/width_segments as f32;
                let (s,c)=if i==width_segments {(0.0,1.0)} else {(TAU*u).sin_cos()};
                let n=Vector3::new(-c*sin_theta,cos_theta,s*sin_theta);
                vertex(&mut g,n*radius,n,Vector2::new(u,1.0-v));
            }
        }
        for j in 0..height_segments {
            for i in 0..width_segments {
                let a=(j*stride+i) as u32; let b=a+stride as u32; let c=b+1; let d=a+1;
                if j>0 {g.indices.extend([a,b,d]);}
                if j+1<height_segments {g.indices.extend([b,c,d]);}
            }
        }
        g.validate()?; Ok(Self(g))
    }
}
impl Default for SphereGeometry { fn default()->Self {Self::new(1.0,32,16)} }

impl PlaneGeometry {
    /// Centered in the XY plane, front normal +Z. One quad.
    pub fn new(width:f32,height:f32)->Self {Self::try_new(width,height).expect("positive plane dimensions")}
    pub fn try_new(width:f32,height:f32)->Result<Self,GeometryError> {
        positive(&[width,height])?;
        let (x,y)=(width*0.5,height*0.5);
        let mut g=BufferGeometry::new();
        for (p,u,v) in [(Vector3::new(-x,-y,0.0),0.0,0.0),(Vector3::new(x,-y,0.0),1.0,0.0),(Vector3::new(x,y,0.0),1.0,1.0),(Vector3::new(-x,y,0.0),0.0,1.0)] {
            vertex(&mut g,p,Vector3::Z,Vector2::new(u,v));
        }
        quad(&mut g,0,1,2,3);g.validate()?;Ok(Self(g))
    }
}
impl Default for PlaneGeometry {fn default()->Self {Self::new(1.0,1.0)}}

impl CircleGeometry {
    /// Full disc in XY, facing +Z.
    pub fn new(radius:f32,segments:usize)->Self {Self::try_new(radius,segments).expect("valid circle parameters")}
    pub fn try_new(radius:f32,segments:usize)->Result<Self,GeometryError> {
        positive(&[radius])?; grid(segments,1,3,1)?;
        let mut g=BufferGeometry::new();
        vertex(&mut g,Vector3::ZERO,Vector3::Z,Vector2::new(0.5,0.5));
        for i in 0..segments {
            let (s,c)=(TAU*i as f32/segments as f32).sin_cos();
            vertex(&mut g,Vector3::new(c*radius,s*radius,0.0),Vector3::Z,Vector2::new(0.5+0.5*c,0.5+0.5*s));
        }
        for i in 0..segments {g.indices.extend([0,1+i as u32,1+((i+1)%segments) as u32]);}
        g.validate()?;Ok(Self(g))
    }
}
impl Default for CircleGeometry {fn default()->Self {Self::new(1.0,32)}}

impl CylinderGeometry {
    /// Capped or open full cylinder/frustum, with Y as its height axis.
    /// Unlike Three.js, this initial version does not accept angular slices.
    pub fn new(radius_top:f32,radius_bottom:f32,height:f32,radial_segments:usize,height_segments:usize,open_ended:bool)->Self {
        Self::try_new(radius_top,radius_bottom,height,radial_segments,height_segments,open_ended).expect("valid cylinder parameters")
    }
    pub fn try_new(radius_top:f32,radius_bottom:f32,height:f32,radial_segments:usize,height_segments:usize,open_ended:bool)->Result<Self,GeometryError> {
        positive(&[height])?;grid(radial_segments,height_segments,3,1)?;
        if !radius_top.is_finite() || !radius_bottom.is_finite() || radius_top<0.0 || radius_bottom<0.0 || (radius_top==0.0 && radius_bottom==0.0) {return Err(GeometryError::InvalidParameter);}
        let mut g=BufferGeometry::new();
        let stride=radial_segments+1;
        let caps=usize::from(radius_top>0.0)+usize::from(radius_bottom>0.0);
        if !open_ended && stride*(height_segments+1)+caps*(radial_segments+1)>MAX_VERTICES {return Err(GeometryError::TooManyVertices);}
        let slope=(radius_bottom-radius_top)/height;
        if !slope.is_finite(){return Err(GeometryError::NonFinite);}
        for j in 0..=height_segments {
            let v=j as f32/height_segments as f32;
            let r=if j==height_segments {radius_bottom} else {radius_top+(radius_bottom-radius_top)*v};
            let y=height*0.5-height*v;
            for i in 0..=radial_segments {
                let u=i as f32/radial_segments as f32;
                let (s,c)=if i==radial_segments {(0.0,1.0)}else{(TAU*u).sin_cos()};
                vertex(&mut g,Vector3::new(r*s,y,r*c),Vector3::new(s,slope,c).normalized(),Vector2::new(u,1.0-v));
            }
        }
        for j in 0..height_segments {
            for i in 0..radial_segments {
                let a=(j*stride+i) as u32;let b=a+stride as u32;let c=b+1;let d=a+1;
                if j!=0 || radius_top!=0.0 {g.indices.extend([a,b,d]);}
                if j+1!=height_segments || radius_bottom!=0.0 {g.indices.extend([b,c,d]);}
            }
        }
        if !open_ended {
            for (r,y,sign) in [(radius_top,height*0.5,1.0),(radius_bottom,-height*0.5,-1.0)] {
                if r==0.0 {continue;}
                let normal=Vector3::Y*sign;
                let center=vertex(&mut g,Vector3::new(0.0,y,0.0),normal,Vector2::new(0.5,0.5));
                for i in 0..radial_segments {
                    // Match the exact side-ring angle arithmetic so cap and side positions meet.
                    let (s,c)=(TAU*(i as f32/radial_segments as f32)).sin_cos();
                    vertex(&mut g,Vector3::new(r*s,y,r*c),normal,Vector2::new(0.5+0.5*s,0.5+0.5*c));
                }
                for i in 0..radial_segments {
                    let a=center+1+i as u32;let b=center+1+((i+1)%radial_segments) as u32;
                    g.indices.extend(if sign>0.0 {[center,a,b]} else {[center,b,a]});
                }
            }
        }
        g.validate()?;Ok(Self(g))
    }
}
impl Default for CylinderGeometry {fn default()->Self{Self::new(1.0,1.0,1.0,32,1,false)}}

impl ConeGeometry {
    pub fn new(radius:f32,height:f32,radial_segments:usize,height_segments:usize,open_ended:bool)->Self {
        Self::try_new(radius,height,radial_segments,height_segments,open_ended).expect("valid cone parameters")
    }
    pub fn try_new(radius:f32,height:f32,radial_segments:usize,height_segments:usize,open_ended:bool)->Result<Self,GeometryError> {
        positive(&[radius])?;
        Ok(Self(CylinderGeometry::try_new(0.0,radius,height,radial_segments,height_segments,open_ended)?.0))
    }
}
impl Default for ConeGeometry{fn default()->Self{Self::new(1.0,1.0,32,1,false)}}

impl TorusGeometry {
    /// Full ring in the XY plane; this subset requires a tube smaller than the
    /// major radius (no self-intersecting horn/spindle torus).
    pub fn new(radius:f32,tube:f32,radial_segments:usize,tubular_segments:usize)->Self {
        Self::try_new(radius,tube,radial_segments,tubular_segments).expect("valid torus parameters")
    }
    pub fn try_new(radius:f32,tube:f32,radial_segments:usize,tubular_segments:usize)->Result<Self,GeometryError> {
        positive(&[radius,tube])?;grid(tubular_segments,radial_segments,3,3)?;
        if tube>=radius{return Err(GeometryError::InvalidParameter);}
        let mut g=BufferGeometry::new();let stride=radial_segments+1;
        for i in 0..=tubular_segments {
            let u=i as f32/tubular_segments as f32;
            let (su,cu)=if i==tubular_segments {(0.0,1.0)}else{(TAU*u).sin_cos()};
            for j in 0..=radial_segments {
                let v=j as f32/radial_segments as f32;
                let (sv,cv)=if j==radial_segments {(0.0,1.0)}else{(TAU*v).sin_cos()};
                let normal=Vector3::new(cu*cv,su*cv,sv);
                let p=Vector3::new(cu*(radius+tube*cv),su*(radius+tube*cv),tube*sv);
                vertex(&mut g,p,normal,Vector2::new(u,v));
            }
        }
        for i in 0..tubular_segments {
            for j in 0..radial_segments {
                let a=(i*stride+j) as u32;let b=a+stride as u32;quad(&mut g,a,b,b+1,a+1);
            }
        }
        g.validate()?;Ok(Self(g))
    }
}
impl Default for TorusGeometry{fn default()->Self{Self::new(1.0,0.4,12,48)}}


geometry_type!(RingGeometry);
impl RingGeometry {
    /// Full annulus in XY. Inner radius must be positive; use CircleGeometry for a disc.
    pub fn new(inner_radius:f32,outer_radius:f32,theta_segments:usize,phi_segments:usize)->Self{
        Self::try_new(inner_radius,outer_radius,theta_segments,phi_segments).expect("valid ring parameters")
    }
    pub fn try_new(inner_radius:f32,outer_radius:f32,theta_segments:usize,phi_segments:usize)->Result<Self,GeometryError>{
        positive(&[inner_radius,outer_radius])?;grid(theta_segments,phi_segments,3,1)?;
        if inner_radius>=outer_radius{return Err(GeometryError::InvalidParameter);}
        let mut g=BufferGeometry::new();let stride=theta_segments+1;
        for j in 0..=phi_segments{
            let r=inner_radius+(outer_radius-inner_radius)*(j as f32/phi_segments as f32);
            for i in 0..=theta_segments{
                let u=i as f32/theta_segments as f32;
                let (s,c)=if i==theta_segments{(0.0,1.0)}else{(TAU*u).sin_cos()};
                let p=Vector3::new(r*c,r*s,0.0);
                vertex(&mut g,p,Vector3::Z,Vector2::new(0.5+0.5*p.x/outer_radius,0.5+0.5*p.y/outer_radius));
            }
        }
        for j in 0..phi_segments{for i in 0..theta_segments{
            let a=(j*stride+i)as u32;let b=a+stride as u32;quad(&mut g,a,b,b+1,a+1);
        }}
        g.validate()?;Ok(Self(g))
    }
}
impl Default for RingGeometry{fn default()->Self{Self::new(0.5,1.0,32,1)}}

geometry_type!(CapsuleGeometry);
impl CapsuleGeometry{
    /// Capsule along +Y, length excludes the two hemispherical caps; zero
    /// length produces a sphere. One straight section between the equators.
    pub fn new(radius:f32,length:f32,cap_segments:usize,radial_segments:usize)->Self{
        Self::try_new(radius,length,cap_segments,radial_segments).expect("valid capsule parameters")
    }
    pub fn try_new(radius:f32,length:f32,cap_segments:usize,radial_segments:usize)->Result<Self,GeometryError>{
        positive(&[radius])?;
        if !length.is_finite()||length<0.0||cap_segments==0{return Err(GeometryError::InvalidParameter);}
        let rows=cap_segments.checked_mul(2).and_then(|n|n.checked_add(1)).ok_or(GeometryError::TooManyVertices)?;
        grid(radial_segments,rows,3,3)?;
        if length==0.0{return Ok(Self(SphereGeometry::try_new(radius,radial_segments,rows-1)?.0));}
        let mut g=BufferGeometry::new();let stride=radial_segments+1;
        for j in 0..=rows{
            let top=j<=cap_segments;
            let k=if top{j}else{j-cap_segments-1};
            let t=k as f32/cap_segments as f32;
            let (st,ct)=if top{
                if k==0{(0.0,1.0)}else if k==cap_segments{(1.0,0.0)}else{(PI*0.5*t).sin_cos()}
            }else if k==0{(1.0,0.0)}else if k==cap_segments{(0.0,-1.0)}else{(PI*0.5*(1.0+t)).sin_cos()};
            let center=if top{length*0.5}else{-length*0.5};
            for i in 0..=radial_segments{
                let u=i as f32/radial_segments as f32;
                let (s,c)=if i==radial_segments{(0.0,1.0)}else{(TAU*u).sin_cos()};
                let n=Vector3::new(-c*st,ct,s*st);
                vertex(&mut g,n*radius+Vector3::Y*center,n,Vector2::new(u,1.0-j as f32/rows as f32));
            }
        }
        for j in 0..rows{for i in 0..radial_segments{
            let a=(j*stride+i)as u32;let b=a+stride as u32;
            if j>0{g.indices.extend([a,b,a+1]);}
            if j+1<rows{g.indices.extend([b,b+1,a+1]);}
        }}
        g.validate()?;Ok(Self(g))
    }
}
impl Default for CapsuleGeometry{fn default()->Self{Self::new(1.0,1.0,4,8)}}

// Convex hull of a tiny fixed regular-solid vertex set. Group coplanar triples
// by their vertex mask, then cyclically order each convex face.
fn regular_solid(points:&[Vector3],radius:f32,detail:usize)->Result<BufferGeometry,GeometryError>{
    use std::collections::BTreeMap;
    positive(&[radius])?;
    if detail>5{return Err(GeometryError::TooManyVertices);}
    let mut faces=BTreeMap::<u32,Vector3>::new();
    for a in 0..points.len(){for b in a+1..points.len(){for c in b+1..points.len(){
        let mut n=(points[b]-points[a]).cross(points[c]-points[a]).normalized();
        if n==Vector3::ZERO{continue;}
        if n.dot(points[a])<0.0{n=n * -1.0;}
        let d=n.dot(points[a]);
        if d<0.01{continue;}
        let mut mask=0u32;let mut outside=false;
        for (i,&p) in points.iter().enumerate(){
            let delta=n.dot(p)-d;
            if delta>0.0001{outside=true;break;}
            if delta.abs()<0.0001{mask|=1<<i;}
        }
        if !outside{faces.entry(mask).or_insert(n);}
    }}}
    fn emit(g:&mut BufferGeometry,a:Vector3,b:Vector3,c:Vector3,detail:usize,radius:f32,smooth:bool){
        if detail>0{
            let ab=(a+b).normalized();let bc=(b+c).normalized();let ca=(c+a).normalized();
            for [a,b,c] in [[a,ab,ca],[ab,b,bc],[ca,bc,c],[ab,bc,ca]]{emit(g,a,b,c,detail-1,radius,smooth);}
            return;
        }
        let n=(b-a).cross(c-a).normalized();
        let idx=[a,b,c].map(|p|{
            let uv=Vector2::new(0.5+p.z.atan2(p.x)/TAU,0.5+p.y.clamp(-1.0,1.0).asin()/PI);
            vertex(g,p*radius,if smooth{p}else{n},uv)
        });
        g.indices.extend(idx);
    }
    let mut g=BufferGeometry::new();
    for (mask,n) in faces{
        let mut face:Vec<Vector3>=points.iter().enumerate().filter(|(i,_)|mask&(1<<i)!=0).map(|(_,p)|p.normalized()).collect();
        let center=face.iter().copied().fold(Vector3::ZERO,|a,b|a+b)*(1.0/face.len()as f32);
        let u=(face[0]-center).normalized();let v=n.cross(u);
        face.sort_by(|a,b|{
            let a=*a-center;let b=*b-center;
            a.dot(v).atan2(a.dot(u)).total_cmp(&b.dot(v).atan2(b.dot(u)))
        });
        for i in 1..face.len()-1{emit(&mut g,face[0],face[i],face[i+1],detail,radius,detail>0);}
    }
    g.validate()?;Ok(g)
}
macro_rules! regular_type {
    ($name:ident,$points:expr)=>{
        geometry_type!($name);
        impl $name{
            /// Regular convex solid projected onto the requested radius.
            /// Detail recursively splits triangles in four (0–5), unlike Three.js's
            /// linear subdivision count. Detail 0 is flat shaded; higher levels smooth.
            /// Spherical UVs may cross a seam on a face.
            pub fn new(radius:f32,detail:usize)->Self{Self::try_new(radius,detail).expect("valid polyhedron")}
            pub fn try_new(radius:f32,detail:usize)->Result<Self,GeometryError>{Ok(Self(regular_solid(&$points,radius,detail)?))}
        }
        impl Default for $name{fn default()->Self{Self::new(1.0,0)}}
    };
}
fn tetra_points()->Vec<Vector3>{vec![Vector3::new(1.0,1.0,1.0),Vector3::new(-1.0,-1.0,1.0),Vector3::new(-1.0,1.0,-1.0),Vector3::new(1.0,-1.0,-1.0)]}
fn octa_points()->Vec<Vector3>{vec![Vector3::X,Vector3::Y,Vector3::Z,Vector3::X*(-1.0),Vector3::Y*(-1.0),Vector3::Z*(-1.0)]}
fn icosa_points()->Vec<Vector3>{
    let phi=(1.0+5.0f32.sqrt())*0.5;
    let mut out=Vec::new();
    for sx in [-1.0,1.0]{for sy in [-1.0,1.0]{
        out.extend([Vector3::new(0.0,sx,sy*phi),Vector3::new(sx,sy*phi,0.0),Vector3::new(sy*phi,0.0,sx)]);
    }}out
}
fn dodeca_points()->Vec<Vector3>{
    let phi=(1.0+5.0f32.sqrt())*0.5;
    let mut out=Vec::new();
    for x in [-1.0,1.0]{for y in [-1.0,1.0]{for z in [-1.0,1.0]{out.push(Vector3::new(x,y,z));}}}
    for sx in [-1.0,1.0]{for sy in [-1.0,1.0]{
        out.extend([Vector3::new(0.0,sx/phi,sy*phi),Vector3::new(sx/phi,sy*phi,0.0),Vector3::new(sy*phi,0.0,sx/phi)]);
    }}out
}
regular_type!(TetrahedronGeometry,tetra_points());
regular_type!(OctahedronGeometry,octa_points());
regular_type!(IcosahedronGeometry,icosa_points());
regular_type!(DodecahedronGeometry,dodeca_points());


geometry_type!(TorusKnotGeometry);
impl TorusKnotGeometry{
    /// Closed full torus-knot tube. p and q must be positive and coprime;
    /// self-intersection is not checked. No partial arc option.
    pub fn new(radius:f32,tube:f32,tubular_segments:usize,radial_segments:usize,p:usize,q:usize)->Self{
        Self::try_new(radius,tube,tubular_segments,radial_segments,p,q).expect("valid torus knot")
    }
    pub fn try_new(radius:f32,tube:f32,tubular_segments:usize,radial_segments:usize,p:usize,q:usize)->Result<Self,GeometryError>{
        positive(&[radius,tube])?;grid(tubular_segments,radial_segments,3,3)?;
        if p==0||q==0||p>64||q>64||tube>=radius{return Err(GeometryError::InvalidParameter);}
        let (mut a,mut b)=(p,q);while b!=0{(a,b)=(b,a%b);}if a!=1{return Err(GeometryError::InvalidParameter);}
        let mut g=BufferGeometry::new();let stride=radial_segments+1;
        for i in 0..=tubular_segments{
            let u=i as f32/tubular_segments as f32;
            let (s,c,st,ct)=if i==tubular_segments{(0.0,1.0,0.0,1.0)}else{
                let (s,c)=(TAU*p as f32*u).sin_cos();let (st,ct)=(TAU*q as f32*u).sin_cos();(s,c,st,ct)
            };
            let r=radius*(1.0+0.5*ct);
            let center=Vector3::new(r*c,r*s,0.5*radius*st);
            let dr= -0.5*radius*q as f32*st;
            let tangent=Vector3::new(dr*c-r*p as f32*s,dr*s+r*p as f32*c,0.5*radius*q as f32*ct).normalized();
            let radial=Vector3::new(c,s,0.0);
            let normal=(radial-tangent*radial.dot(tangent)).normalized();
            let binormal=tangent.cross(normal).normalized();
            for j in 0..=radial_segments{
                let v=j as f32/radial_segments as f32;
                let (sv,cv)=if j==radial_segments{(0.0,1.0)}else{(TAU*v).sin_cos()};
                let n=normal*cv+binormal*sv;
                vertex(&mut g,center+n*tube,n,Vector2::new(u,v));
            }
        }
        for i in 0..tubular_segments{for j in 0..radial_segments{
            let a=(i*stride+j)as u32;let b=a+stride as u32;quad(&mut g,a,a+1,b+1,b);
        }}
        g.validate()?;Ok(Self(g))
    }
}
impl Default for TorusKnotGeometry{fn default()->Self{Self::new(1.0,0.4,64,8,2,3)}}

geometry_type!(RoundedBoxGeometry);
impl RoundedBoxGeometry{
    /// Rounded cuboid using a face grid concentrated around each curved edge.
    /// Radius must be smaller than the shortest half extent. Segments denotes
    /// intervals within each rounded edge, not total face subdivisions.
    pub fn new(width:f32,height:f32,depth:f32,segments:usize,radius:f32)->Self{
        Self::try_new(width,height,depth,segments,radius).expect("valid rounded box")
    }
    pub fn try_new(width:f32,height:f32,depth:f32,segments:usize,radius:f32)->Result<Self,GeometryError>{
        positive(&[width,height,depth])?;
        if !radius.is_finite()||radius<0.0||segments==0{return Err(GeometryError::InvalidParameter);}
        if radius==0.0{return Ok(Self(BoxGeometry::try_new(width,height,depth)?.0));}
        let half=Vector3::new(width*0.5,height*0.5,depth*0.5);
        if radius>=half.x.min(half.y).min(half.z){return Err(GeometryError::InvalidParameter);}
        let core=half-Vector3::ONE*radius;
        let rows=segments.checked_mul(2).and_then(|n|n.checked_add(1)).ok_or(GeometryError::TooManyVertices)?;
        grid(rows,rows,3,3)?;
        if (rows+1)*(rows+1)>MAX_VERTICES/6{return Err(GeometryError::TooManyVertices);}
        let faces=[
            (Vector3::X*half.x,Vector3::Z*(-half.z),Vector3::Y*half.y),
            (Vector3::X*(-half.x),Vector3::Z*half.z,Vector3::Y*half.y),
            (Vector3::Y*half.y,Vector3::X*half.x,Vector3::Z*(-half.z)),
            (Vector3::Y*(-half.y),Vector3::X*half.x,Vector3::Z*half.z),
            (Vector3::Z*half.z,Vector3::X*half.x,Vector3::Y*half.y),
            (Vector3::Z*(-half.z),Vector3::X*(-half.x),Vector3::Y*half.y),
        ];
        let sample=|axis:Vector3,i:usize|{
            // Use the same positive magnitude then sign-flip on both ends;
            // adjacent faces therefore have bit-identical welded edge positions.
            let h=axis.length();
            let near=if i<=segments{i}else{rows-i};
            let d=if near==segments{h-radius}else{h-radius*(near as f32/segments as f32)};
            axis*(d/h*if i<=segments{-1.0}else{1.0})
        };
        let mut g=BufferGeometry::new();
        for (center,u,v) in faces{
            let base=g.positions.len()as u32;let stride=(rows+1)as u32;
            for j in 0..=rows{for i in 0..=rows{
                let p=center+sample(u,i)+sample(v,j);
                let q=Vector3::new(p.x.clamp(-core.x,core.x),p.y.clamp(-core.y,core.y),p.z.clamp(-core.z,core.z));
                let n=(p-q).normalized();
                vertex(&mut g,q+n*radius,n,Vector2::new(i as f32/rows as f32,j as f32/rows as f32));
            }}
            for j in 0..rows{for i in 0..rows{
                let a=base+j as u32*stride+i as u32;let b=a+stride;quad(&mut g,a,a+1,b+1,b);
            }}
        }
        g.validate()?;Ok(Self(g))
    }
}
impl Default for RoundedBoxGeometry{fn default()->Self{Self::new(1.0,1.0,1.0,2,0.1)}}
