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
