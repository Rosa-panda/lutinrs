//! Foundation math following the r188 column-major matrix and +Y conventions.
//! Operations use f32 storage, f64 pivoting for inverses, and checked singular cases.

use crate::{Color, Euler, Quaternion, Vector2, Vector3};
use std::{error::Error, fmt, ops::{Add, Mul, Sub}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathError { NonFinite, Singular, InvalidParameter, UnsupportedFeature(&'static str) }
impl fmt::Display for MathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "math error: {self:?}") }
}
impl Error for MathError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vector4 { pub x:f32, pub y:f32, pub z:f32, pub w:f32 }
impl Default for Vector4 { fn default()->Self { Self::new(0.0,0.0,0.0,1.0) } }
impl Vector4 {
    pub const fn new(x:f32,y:f32,z:f32,w:f32)->Self { Self{x,y,z,w} }
    pub fn set(&mut self,x:f32,y:f32,z:f32,w:f32)->&mut Self { *self=Self::new(x,y,z,w);self }
    pub fn to_array(self)->[f32;4] { [self.x,self.y,self.z,self.w] }
    pub fn dot(self,v:Self)->f32 { self.x*v.x+self.y*v.y+self.z*v.z+self.w*v.w }
    pub fn length(self)->f32 { self.x.hypot(self.y).hypot(self.z).hypot(self.w) }
    pub fn normalized(self)->Self { let n=self.length();if n>0.0&&n.is_finite(){self*(1.0/n)}else{Self::new(0.0,0.0,0.0,0.0)} }
    pub fn lerp(self,v:Self,t:f32)->Self { self+(v-self)*t }
    #[doc(alias="applyMatrix4")]
    pub fn apply_matrix4(self,m:Matrix4)->Self { m.transform_vector4(self) }
}
impl Add for Vector4 { type Output=Self;fn add(self,v:Self)->Self { Self::new(self.x+v.x,self.y+v.y,self.z+v.z,self.w+v.w) } }
impl Sub for Vector4 { type Output=Self;fn sub(self,v:Self)->Self { Self::new(self.x-v.x,self.y-v.y,self.z-v.z,self.w-v.w) } }
impl Mul<f32> for Vector4 { type Output=Self;fn mul(self,v:f32)->Self { Self::new(self.x*v,self.y*v,self.z*v,self.w*v) } }

fn pivot_inverse(input:&[f32],n:usize)->Result<([f32;16],f32),MathError> {
    if input.iter().any(|x|!x.is_finite()) { return Err(MathError::NonFinite); }
    let mut work=[[0.0f64;8];4];
    for row in 0..n { for col in 0..n { work[row][col]=f64::from(input[col*n+row]); } work[row][n+row]=1.0; }
    let mut determinant=1.0;
    for i in 0..n {
        let pivot=(i..n).max_by(|&a,&b|work[a][i].abs().total_cmp(&work[b][i].abs())).ok_or(MathError::Singular)?;
        if work[pivot][i]==0.0 { return Err(MathError::Singular); }
        if pivot!=i {work.swap(i,pivot);determinant= -determinant;}
        let d=work[i][i];determinant*=d;
        for j in 0..2*n {work[i][j]/=d;}
        let pivot_row=work[i];
        for (row,values) in work.iter_mut().enumerate().take(n) {
            if row==i{continue;} let factor=values[i];
            for j in 0..2*n {values[j]-=factor*pivot_row[j];}
        }
    }
    let mut output=[0.0;16];
    for row in 0..n {for col in 0..n {output[col*n+row]=work[row][n+col] as f32;}}
    if output[..n*n].iter().any(|x|!x.is_finite()) {return Err(MathError::NonFinite);}
    Ok((output,determinant as f32))
}
macro_rules! matrix {
    ($name:ident,$n:literal,$len:literal)=>{
        #[derive(Clone,Copy,Debug,PartialEq)]
        pub struct $name { pub elements:[f32;$len] }
        impl Default for $name {fn default()->Self{Self::new()}}
        impl $name {
            pub fn new()->Self {let mut e=[0.0;$len];for i in 0..$n {e[i*$n+i]=1.0;}Self{elements:e}}
            pub const fn from_array(elements:[f32;$len])->Self{Self{elements}}
            pub fn from_rows(rows:[[f32;$n];$n])->Self{
                Self{elements:std::array::from_fn(|i|rows[i%$n][i/$n])}
            }
            pub fn to_array(self)->[f32;$len]{self.elements}
            pub fn identity(&mut self)->&mut Self{*self=Self::new();self}
            pub fn multiplied(self,b:Self)->Self{
                Self::from_array(std::array::from_fn(|i|{
                    let row=i%$n;let col=i/$n;
                    (0..$n).map(|k|self.elements[k*$n+row]*b.elements[col*$n+k]).sum()
                }))
            }
            pub fn multiply(&mut self,b:Self)->&mut Self{*self=self.multiplied(b);self}
            pub fn premultiply(&mut self,a:Self)->&mut Self{*self=a.multiplied(*self);self}
            #[doc(alias="multiplyMatrices")]
            pub fn multiply_matrices(&mut self,a:Self,b:Self)->&mut Self{*self=a.multiplied(b);self}
            pub fn multiply_scalar(&mut self,v:f32)->&mut Self{for x in &mut self.elements{*x*=v;}self}
            pub fn transposed(self)->Self{Self::from_array(std::array::from_fn(|i|self.elements[(i%$n)*$n+i/$n]))}
            pub fn transpose(&mut self)->&mut Self{*self=self.transposed();self}
            pub fn determinant(self)->f32{
                // Eliminate without converting the inverse to f32; determinant
                // is meaningful even when an inverse would overflow storage.
                let mut a=[[0.0f64;4];4];
                for row in 0..$n{for col in 0..$n{a[row][col]=f64::from(self.elements[col*$n+row]);}}
                let mut d=1.0;
                for i in 0..$n{
                    let p=(i..$n).max_by(|&a1,&b1|a[a1][i].abs().total_cmp(&a[b1][i].abs())).expect("nonempty pivot");
                    if a[p][i]==0.0{return 0.0;}
                    if p!=i{a.swap(p,i);d= -d;}
                    let pivot=a[i][i];d*=pivot;
                    let row=a[i];
                    for values in a.iter_mut().take($n).skip(i+1){let t=values[i]/pivot;for j in i+1..$n{values[j]-=t*row[j];}}
                }
                d as f32
            }
            pub fn inverted(self)->Result<Self,MathError>{
                let (v,_)=pivot_inverse(&self.elements,$n)?;
                Ok(Self::from_array(std::array::from_fn(|i|v[i])))
            }
            /// Unlike Three.js's zero matrix on singular input, returns an
            /// error and leaves the original matrix unchanged.
            pub fn invert(&mut self)->Result<&mut Self,MathError>{*self=self.inverted()?;Ok(self)}
        }
    };
}
matrix!(Matrix2,2,4);
matrix!(Matrix3,3,9);
matrix!(Matrix4,4,16);
impl Matrix2 {
    pub fn set(&mut self,n11:f32,n12:f32,n21:f32,n22:f32)->&mut Self{*self=Self::from_rows([[n11,n12],[n21,n22]]);self}
}
impl Matrix3 {
    pub fn set_from_matrix4(&mut self,m:Matrix4)->&mut Self{
        let e=m.elements;*self=Self::from_array([e[0],e[1],e[2],e[4],e[5],e[6],e[8],e[9],e[10]]);self
    }
    pub fn normal_matrix(m:Matrix4)->Result<Self,MathError>{let mut n=Self::new();n.set_from_matrix4(m);Ok(n.inverted()?.transposed())}
    pub fn transform_vector(self,v:Vector3)->Vector3{let e=self.elements;Vector3::new(e[0]*v.x+e[3]*v.y+e[6]*v.z,e[1]*v.x+e[4]*v.y+e[7]*v.z,e[2]*v.x+e[5]*v.y+e[8]*v.z)}
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ClipSpace { OpenGl, ZeroToOne }
impl Matrix4 {
    pub fn transform_vector4(self,v:Vector4)->Vector4{
        let e=self.elements;let q=v.to_array();
        let a:[f32;4]=std::array::from_fn(|r|(0..4).map(|c|e[c*4+r]*q[c]).sum());
        Vector4::new(a[0],a[1],a[2],a[3])
    }
    pub fn transform_point(self,v:Vector3)->Result<Vector3,MathError>{
        let q=self.transform_vector4(Vector4::new(v.x,v.y,v.z,1.0));
        if q.w==0.0||!q.w.is_finite(){return Err(MathError::Singular);}
        let v=Vector3::new(q.x/q.w,q.y/q.w,q.z/q.w);
        if v.is_finite(){Ok(v)}else{Err(MathError::NonFinite)}
    }
    pub fn transform_direction(self,v:Vector3)->Vector3 {
        let q=self.transform_vector4(Vector4::new(v.x,v.y,v.z,0.0));Vector3::new(q.x,q.y,q.z)
    }
    pub fn from_trs(position:Vector3,rotation:Quaternion,scale:Vector3)->Self{
        let a=rotation.rotate(Vector3::X)*scale.x;
        let b=rotation.rotate(Vector3::Y)*scale.y;
        let c=rotation.rotate(Vector3::Z)*scale.z;
        Self::from_array([a.x,a.y,a.z,0.0,b.x,b.y,b.z,0.0,c.x,c.y,c.z,0.0,position.x,position.y,position.z,1.0])
    }
    pub fn compose(&mut self,p:Vector3,q:Quaternion,s:Vector3)->&mut Self{*self=Self::from_trs(p,q,s);self}
    pub fn translation(p:Vector3)->Self{Self::from_trs(p,Quaternion::default(),Vector3::ONE)}
    pub fn scale(s:Vector3)->Self{Self::from_trs(Vector3::ZERO,Quaternion::default(),s)}
    pub fn rotation(q:Quaternion)->Self{Self::from_trs(Vector3::ZERO,q,Vector3::ONE)}
    /// Three.js lookAt orientation: local -Z points at the target, without translation.
    #[doc(alias = "lookAt")]
    pub fn look_at(eye: Vector3, target: Vector3, up: Vector3) -> Result<Self, MathError> {
        if !eye.is_finite() || !target.is_finite() || !up.is_finite() {
            return Err(MathError::NonFinite);
        }
        let mut z = if eye == target { Vector3::Z } else { (eye - target).normalized() };
        if z == Vector3::ZERO || up == Vector3::ZERO {
            return Err(MathError::InvalidParameter);
        }
        let mut x = up.cross(z);
        if x == Vector3::ZERO {
            // r188 perturbs the back axis when looking along the up vector.
            if up.z.abs() == 1.0 { z.x += 0.0001; } else { z.z += 0.0001; }
            z = z.normalized();
            x = up.cross(z);
        }
        x = x.normalized();
        if x == Vector3::ZERO { return Err(MathError::InvalidParameter); }
        Ok(Self::make_basis(x, z.cross(x), z))
    }
    /// Right-handed world-to-camera transform, including translation by the eye position.
    pub fn look_at_view(eye: Vector3, target: Vector3, up: Vector3) -> Result<Self, MathError> {
        let [x, y, z] = Self::look_at(eye, target, up)?.extract_basis();
        Ok(Self::from_rows([
            [x.x, x.y, x.z, -x.dot(eye)],
            [y.x, y.y, y.z, -y.dot(eye)],
            [z.x, z.y, z.z, -z.dot(eye)],
            [0.0, 0.0, 0.0, 1.0],
        ]))
    }
    #[allow(clippy::too_many_arguments)]
    pub fn perspective(left:f32,right:f32,top:f32,bottom:f32,near:f32,far:f32,clip:ClipSpace,reversed:bool)->Result<Self,MathError>{
        if ![left,right,top,bottom,near,far].into_iter().all(f32::is_finite)||left>=right||bottom>=top||near<=0.0||far<=near{return Err(MathError::InvalidParameter);}
        let (mut zn,mut zf)=match clip{ClipSpace::OpenGl=>(-1.0,1.0),ClipSpace::ZeroToOne=>(0.0,1.0)};
        if reversed{std::mem::swap(&mut zn,&mut zf);}
        let a=(near*zn-far*zf)/(far-near);let b=near*far*(zn-zf)/(far-near);
        Ok(Self::from_rows([[2.0*near/(right-left),0.0,(right+left)/(right-left),0.0],[0.0,2.0*near/(top-bottom),(top+bottom)/(top-bottom),0.0],[0.0,0.0,a,b],[0.0,0.0,-1.0,0.0]]))
    }
    #[allow(clippy::too_many_arguments)]
    pub fn orthographic(left:f32,right:f32,top:f32,bottom:f32,near:f32,far:f32,clip:ClipSpace,reversed:bool)->Result<Self,MathError>{
        if ![left,right,top,bottom,near,far].into_iter().all(f32::is_finite)||left>=right||bottom>=top||near<0.0||far<=near{return Err(MathError::InvalidParameter);}
        let (mut zn,mut zf)=match clip{ClipSpace::OpenGl=>(-1.0,1.0),ClipSpace::ZeroToOne=>(0.0,1.0)};
        if reversed{std::mem::swap(&mut zn,&mut zf);}
        let a=(zn-zf)/(far-near);let b=zn+a*near;
        Ok(Self::from_rows([[2.0/(right-left),0.0,0.0,-(right+left)/(right-left)],[0.0,2.0/(top-bottom),0.0,-(top+bottom)/(top-bottom)],[0.0,0.0,a,b],[0.0,0.0,0.0,1.0]]))
    }
}

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum EulerOrder { #[default] XYZ, XZY, YXZ, YZX, ZXY, ZYX }
impl Quaternion {
    pub const fn new(x:f32,y:f32,z:f32,w:f32)->Self{Self{x,y,z,w}}
    pub fn dot(self,q:Self)->f32{self.x*q.x+self.y*q.y+self.z*q.z+self.w*q.w}
    pub fn normalized(self)->Self{let d=self.dot(self).sqrt();if d>0.0&&d.is_finite(){Self::new(self.x/d,self.y/d,self.z/d,self.w/d)}else{Self::default()}}
    pub fn conjugated(self)->Self{Self::new(-self.x,-self.y,-self.z,self.w)}
    pub fn inverted(self)->Result<Self,MathError>{let d=self.dot(self);if d<=0.0||!d.is_finite(){return Err(MathError::Singular);}let q=self.conjugated();Ok(Self::new(q.x/d,q.y/d,q.z/d,q.w/d))}
    pub fn multiplied(self,b:Self)->Self{
        let a=self;
        Self::new(a.w*b.x+a.x*b.w+a.y*b.z-a.z*b.y,a.w*b.y-a.x*b.z+a.y*b.w+a.z*b.x,a.w*b.z+a.x*b.y-a.y*b.x+a.z*b.w,a.w*b.w-a.x*b.x-a.y*b.y-a.z*b.z)
    }
    pub fn multiply(&mut self,b:Self)->&mut Self{*self=self.multiplied(b);self}
    pub fn premultiply(&mut self,a:Self)->&mut Self{*self=a.multiplied(*self);self}
    pub fn from_axis_angle(axis:Vector3,angle:f32)->Result<Self,MathError>{let axis=axis.normalized();if axis==Vector3::ZERO||!angle.is_finite(){return Err(MathError::InvalidParameter);}let(s,c)=(angle*0.5).sin_cos();Ok(Self::new(axis.x*s,axis.y*s,axis.z*s,c))}
    /// Intrinsic Euler order, without changing the legacy XYZ Euler storage.
    pub fn from_euler_order(e:Euler,order:EulerOrder)->Result<Self,MathError>{
        let x=Self::from_axis_angle(Vector3::X,e.x)?;let y=Self::from_axis_angle(Vector3::Y,e.y)?;let z=Self::from_axis_angle(Vector3::Z,e.z)?;
        let [a,b,c]=match order{EulerOrder::XYZ=>[x,y,z],EulerOrder::XZY=>[x,z,y],EulerOrder::YXZ=>[y,x,z],EulerOrder::YZX=>[y,z,x],EulerOrder::ZXY=>[z,x,y],EulerOrder::ZYX=>[z,y,x]};
        Ok(a.multiplied(b).multiplied(c).normalized())
    }
    pub fn slerp(self,b:Self,t:f32)->Self{
        let a=self.normalized();let mut b=b.normalized();let mut d=a.dot(b).clamp(-1.0,1.0);
        if d<0.0{b=Self::new(-b.x,-b.y,-b.z,-b.w);d= -d;}
        let (u,v)=if d>0.9995{(1.0-t,t)}else{let angle=d.acos();(((1.0-t)*angle).sin()/angle.sin(),(t*angle).sin()/angle.sin())};
        Self::new(a.x*u+b.x*v,a.y*u+b.y*v,a.z*u+b.z*v,a.w*u+b.w*v).normalized()
    }
}
impl Vector2 {
    pub fn dot(self,v:Self)->f32{self.x*v.x+self.y*v.y}
    pub fn length(self)->f32{self.x.hypot(self.y)}
    pub fn normalized(self)->Self{let n=self.length();if n>0.0&&n.is_finite(){Self::new(self.x/n,self.y/n)}else{Self::default()}}
    pub fn distance_to(self,v:Self)->f32{(self.x-v.x).hypot(self.y-v.y)}
    pub fn lerp(self,v:Self,t:f32)->Self{Self::new(self.x+(v.x-self.x)*t,self.y+(v.y-self.y)*t)}
}
impl Vector3 {
    pub fn distance_to(self,v:Self)->f32{(self-v).length()}
    pub fn lerp(self,v:Self,t:f32)->Self{self+(v-self)*t}
    pub fn reflect(self,normal:Self)->Self{self-normal*(2.0*self.dot(normal))}
    pub fn apply_matrix4(self,m:Matrix4)->Result<Self,MathError>{m.transform_point(self)}
    pub fn apply_matrix3(self,m:Matrix3)->Self{m.transform_vector(self)}
}

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Box2 {pub min:Vector2,pub max:Vector2}
impl Default for Box2 {fn default()->Self{Self::new(Vector2::new(f32::INFINITY,f32::INFINITY),Vector2::new(f32::NEG_INFINITY,f32::NEG_INFINITY))}}
impl Box2 {
    pub const fn new(min:Vector2,max:Vector2)->Self{Self{min,max}}
    pub fn is_empty(self)->bool{self.min.x>self.max.x||self.min.y>self.max.y}
    pub fn expand_by_point(&mut self,p:Vector2)->&mut Self{self.min=Vector2::new(self.min.x.min(p.x),self.min.y.min(p.y));self.max=Vector2::new(self.max.x.max(p.x),self.max.y.max(p.y));self}
    pub fn contains_point(self,p:Vector2)->bool{p.x>=self.min.x&&p.x<=self.max.x&&p.y>=self.min.y&&p.y<=self.max.y}
    pub fn intersects_box(self,b:Self)->bool{!self.is_empty()&&!b.is_empty()&&self.min.x<=b.max.x&&self.max.x>=b.min.x&&self.min.y<=b.max.y&&self.max.y>=b.min.y}
    pub fn center(self)->Vector2{if self.is_empty(){Vector2::default()}else{self.min.lerp(self.max,0.5)}}
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Box3 {pub min:Vector3,pub max:Vector3}
impl Default for Box3 {fn default()->Self{Self::new(Vector3::new(f32::INFINITY,f32::INFINITY,f32::INFINITY),Vector3::new(f32::NEG_INFINITY,f32::NEG_INFINITY,f32::NEG_INFINITY))}}
impl Box3 {
    pub const fn new(min:Vector3,max:Vector3)->Self{Self{min,max}}
    pub fn from_points(points:&[Vector3])->Self{let mut b=Self::default();for &p in points{b.expand_by_point(p);}b}
    pub fn is_empty(self)->bool{self.min.x>self.max.x||self.min.y>self.max.y||self.min.z>self.max.z}
    pub fn expand_by_point(&mut self,p:Vector3)->&mut Self{
        self.min=Vector3::new(self.min.x.min(p.x),self.min.y.min(p.y),self.min.z.min(p.z));self.max=Vector3::new(self.max.x.max(p.x),self.max.y.max(p.y),self.max.z.max(p.z));self
    }
    pub fn contains_point(self,p:Vector3)->bool{p.x>=self.min.x&&p.x<=self.max.x&&p.y>=self.min.y&&p.y<=self.max.y&&p.z>=self.min.z&&p.z<=self.max.z}
    pub fn contains_box(self,b:Self)->bool{!b.is_empty()&&self.contains_point(b.min)&&self.contains_point(b.max)}
    pub fn intersects_box(self,b:Self)->bool{!self.is_empty()&&!b.is_empty()&&self.min.x<=b.max.x&&self.max.x>=b.min.x&&self.min.y<=b.max.y&&self.max.y>=b.min.y&&self.min.z<=b.max.z&&self.max.z>=b.min.z}
    pub fn center(self)->Vector3{if self.is_empty(){Vector3::ZERO}else{self.min*0.5+self.max*0.5}}
    pub fn size(self)->Vector3{if self.is_empty(){Vector3::ZERO}else{self.max-self.min}}
    pub fn clamp_point(self,p:Vector3)->Option<Vector3>{if self.is_empty()||!self.min.is_finite()||!self.max.is_finite(){None}else{Some(Vector3::new(p.x.clamp(self.min.x,self.max.x),p.y.clamp(self.min.y,self.max.y),p.z.clamp(self.min.z,self.max.z)))}}
    pub fn intersects_sphere(self,s:Sphere)->bool{self.clamp_point(s.center).is_some_and(|p|s.radius>=0.0&&p.distance_to(s.center)<=s.radius)}
    pub fn union(&mut self,b:Self)->&mut Self{if !b.is_empty(){self.expand_by_point(b.min);self.expand_by_point(b.max);}self}
    pub fn transformed(self,m:Matrix4)->Result<Self,MathError>{
        if self.is_empty(){return Ok(self);}let mut out=Self::default();
        for x in [self.min.x,self.max.x]{for y in [self.min.y,self.max.y]{for z in [self.min.z,self.max.z]{out.expand_by_point(m.transform_point(Vector3::new(x,y,z))?);}}}Ok(out)
    }
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Sphere {pub center:Vector3,pub radius:f32}
impl Default for Sphere {fn default()->Self{Self::new(Vector3::ZERO,-1.0)}}
impl Sphere {
    pub const fn new(center:Vector3,radius:f32)->Self{Self{center,radius}}
    pub fn from_points(points:&[Vector3])->Self{if points.is_empty(){return Self::default();}let center=Box3::from_points(points).center();let radius=points.iter().map(|p|center.distance_to(*p)).fold(0.0,f32::max);Self::new(center,radius)}
    pub fn is_empty(self)->bool{self.radius<0.0}
    pub fn contains_point(self,p:Vector3)->bool{!self.is_empty()&&self.center.distance_to(p)<=self.radius}
    pub fn intersects_sphere(self,b:Self)->bool{!self.is_empty()&&!b.is_empty()&&self.center.distance_to(b.center)<=self.radius+b.radius}
    pub fn bounding_box(self)->Box3{if self.is_empty(){Box3::default()}else{Box3::new(self.center-Vector3::ONE*self.radius,self.center+Vector3::ONE*self.radius)}}
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Line3{pub start:Vector3,pub end:Vector3}
impl Line3{
    pub const fn new(start:Vector3,end:Vector3)->Self{Self{start,end}}
    pub fn delta(self)->Vector3{self.end-self.start}
    pub fn at(self,t:f32)->Vector3{self.start+self.delta()*t}
    pub fn distance(self)->f32{self.delta().length()}
    pub fn closest_point(self,p:Vector3,clamp:bool)->Vector3{let d=self.delta();let n=d.dot(d);if n<=0.0{return self.start;}let t=(p-self.start).dot(d)/n;self.at(if clamp{t.clamp(0.0,1.0)}else{t})}
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Plane{pub normal:Vector3,pub constant:f32}
impl Default for Plane{fn default()->Self{Self::new(Vector3::X,0.0)}}
impl Plane{
    pub const fn new(normal:Vector3,constant:f32)->Self{Self{normal,constant}}
    pub fn from_points(a:Vector3,b:Vector3,c:Vector3)->Result<Self,MathError>{let n=(b-a).cross(c-a).normalized();if n==Vector3::ZERO{return Err(MathError::InvalidParameter);}Ok(Self::new(n,-n.dot(a)))}
    pub fn normalized(self)->Result<Self,MathError>{let n=self.normal.length();if n<=0.0||!n.is_finite()||!self.constant.is_finite(){return Err(MathError::InvalidParameter);}Ok(Self::new(self.normal*(1.0/n),self.constant/n))}
    pub fn distance_to_point(self,p:Vector3)->f32{self.normal.dot(p)+self.constant}
    pub fn project_point(self,p:Vector3)->Result<Vector3,MathError>{let d=self.normal.dot(self.normal);if d<=0.0||!d.is_finite(){return Err(MathError::InvalidParameter);}Ok(p-self.normal*(self.distance_to_point(p)/d))}
    pub fn intersect_line(self,line:Line3)->Option<Vector3>{let n=self.normal.dot(line.delta());if n==0.0{return None;}let t= -self.distance_to_point(line.start)/n;if (0.0..=1.0).contains(&t){Some(line.at(t))}else{None}}
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Triangle{pub a:Vector3,pub b:Vector3,pub c:Vector3}
impl Triangle{
    pub const fn new(a:Vector3,b:Vector3,c:Vector3)->Self{Self{a,b,c}}
    pub fn area(self)->f32{(self.b-self.a).cross(self.c-self.a).length()*0.5}
    pub fn normal(self)->Vector3{(self.b-self.a).cross(self.c-self.a).normalized()}
    pub fn midpoint(self)->Vector3{(self.a+self.b+self.c)*(1.0/3.0)}
    pub fn barycentric(self,p:Vector3)->Option<Vector3>{let u=self.b-self.a;let v=self.c-self.a;let w=p-self.a;let a=u.dot(u);let b=u.dot(v);let c=v.dot(v);let d=w.dot(u);let e=w.dot(v);let denom=a*c-b*b;if denom<=0.0||!denom.is_finite(){return None;}let y=(c*d-b*e)/denom;let z=(a*e-b*d)/denom;Some(Vector3::new(1.0-y-z,y,z))}
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Ray{pub origin:Vector3,pub direction:Vector3}
impl Default for Ray{fn default()->Self{Self::new(Vector3::ZERO,Vector3::Z*(-1.0))}}
impl Ray{
    pub fn new(origin:Vector3,direction:Vector3)->Self{Self{origin,direction:direction.normalized()}}
    pub fn at(self,t:f32)->Vector3{self.origin+self.direction*t}
    pub fn closest_point(self,p:Vector3)->Vector3{self.at((p-self.origin).dot(self.direction).max(0.0))}
    pub fn distance_to_point(self,p:Vector3)->f32{self.closest_point(p).distance_to(p)}
    pub fn intersect_plane(self,plane:Plane)->Option<Vector3>{let d=plane.normal.dot(self.direction);if d==0.0{return None;}let t= -plane.distance_to_point(self.origin)/d;if t>=0.0&&t.is_finite(){Some(self.at(t))}else{None}}
    pub fn intersect_sphere(self,s:Sphere)->Option<Vector3>{if s.is_empty()||self.direction==Vector3::ZERO{return None;}let p=self.origin-s.center;let b=p.dot(self.direction);let c=p.dot(p)-s.radius*s.radius;let d=b*b-c;if d<0.0||!d.is_finite(){return None;}let a= -b-d.sqrt();let b= -b+d.sqrt();let t=if a>=0.0{a}else{b};if t>=0.0{Some(self.at(t))}else{None}}
    pub fn intersect_box(self,b:Box3)->Option<Vector3>{
        if b.is_empty()||self.direction==Vector3::ZERO{return None;}let mut lo=f32::NEG_INFINITY;let mut hi=f32::INFINITY;
        for ((o,d),(min,max)) in self.origin.to_array().into_iter().zip(self.direction.to_array()).zip(b.min.to_array().into_iter().zip(b.max.to_array())){
            if d==0.0{if o<min||o>max{return None;}continue;}let a=(min-o)/d;let b=(max-o)/d;lo=lo.max(a.min(b));hi=hi.min(a.max(b));if hi<lo{return None;}
        }
        let t=if lo>=0.0{lo}else{hi};if t>=0.0&&t.is_finite(){Some(self.at(t))}else{None}
    }
    pub fn intersect_triangle(self,triangle:Triangle,backface_culling:bool)->Option<Vector3>{
        let e1=triangle.b-triangle.a;let e2=triangle.c-triangle.a;let p=self.direction.cross(e2);let det=e1.dot(p);
        if det==0.0||!det.is_finite()||backface_culling&&det<0.0{return None;}let inv=1.0/det;let tvec=self.origin-triangle.a;let u=tvec.dot(p)*inv;if !(0.0..=1.0).contains(&u){return None;}let q=tvec.cross(e1);let v=self.direction.dot(q)*inv;if v<0.0||u+v>1.0{return None;}let t=e2.dot(q)*inv;if t>=0.0&&t.is_finite(){Some(self.at(t))}else{None}
    }
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Frustum{pub planes:[Plane;6]}
impl Frustum{
    pub fn from_projection_matrix(m:Matrix4,clip:ClipSpace)->Result<Self,MathError>{
        let e=m.elements;let row=|r|Vector4::new(e[r],e[4+r],e[8+r],e[12+r]);let a=row(0);let b=row(1);let c=row(2);let d=row(3);
        let as_plane=|v:Vector4|Plane::new(Vector3::new(v.x,v.y,v.z),v.w).normalized();
        Ok(Self{planes:[as_plane(d+a)?,as_plane(d-a)?,as_plane(d+b)?,as_plane(d-b)?,as_plane(if clip==ClipSpace::OpenGl{d+c}else{c})?,as_plane(d-c)?]})
    }
    pub fn contains_point(self,p:Vector3)->bool{self.planes.iter().all(|plane|plane.distance_to_point(p)>=0.0)}
    pub fn intersects_sphere(self,s:Sphere)->bool{!s.is_empty()&&self.planes.iter().all(|p|p.distance_to_point(s.center)>= -s.radius)}
    pub fn intersects_box(self,b:Box3)->bool{!b.is_empty()&&self.planes.iter().all(|p|{let n=p.normal;let v=Vector3::new(if n.x>=0.0{b.max.x}else{b.min.x},if n.y>=0.0{b.max.y}else{b.min.y},if n.z>=0.0{b.max.z}else{b.min.z});p.distance_to_point(v)>=0.0})}
}
#[derive(Clone,Debug,Default,PartialEq)]
pub struct FrustumArray{pub frustums:Vec<Frustum>}
impl FrustumArray{pub fn contains_point(&self,p:Vector3)->bool{self.frustums.iter().any(|f|f.contains_point(p))}pub fn intersects_box(&self,b:Box3)->bool{self.frustums.iter().any(|f|f.intersects_box(b))}}

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Spherical{pub radius:f32,pub phi:f32,pub theta:f32}
impl Default for Spherical{fn default()->Self{Self{radius:1.0,phi:0.0,theta:0.0}}}
impl Spherical{
    pub fn from_vector3(v:Vector3)->Self{let r=v.length();if r==0.0{Self{radius:0.0,phi:0.0,theta:0.0}}else{Self{radius:r,phi:(v.y/r).clamp(-1.0,1.0).acos(),theta:v.x.atan2(v.z)}}}
    pub fn to_vector3(self)->Vector3{let s=self.radius*self.phi.sin();Vector3::new(s*self.theta.sin(),self.radius*self.phi.cos(),s*self.theta.cos())}
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Cylindrical{pub radius:f32,pub theta:f32,pub y:f32}
impl Default for Cylindrical{fn default()->Self{Self{radius:1.0,theta:0.0,y:0.0}}}
impl Cylindrical{pub fn from_vector3(v:Vector3)->Self{Self{radius:v.x.hypot(v.z),theta:v.x.atan2(v.z),y:v.y}}pub fn to_vector3(self)->Vector3{Vector3::new(self.radius*self.theta.sin(),self.y,self.radius*self.theta.cos())}}
#[derive(Clone,Copy,Debug,Default,PartialEq)]
pub struct SphericalHarmonics3{pub coefficients:[Vector3;9]}
impl SphericalHarmonics3{
    pub fn get_at(self,n:Vector3)->Vector3{
        let [x,y,z]=n.to_array();let basis=[0.282095,0.488603*y,0.488603*z,0.488603*x,1.092548*x*y,1.092548*y*z,0.315392*(3.0*z*z-1.0),1.092548*x*z,0.546274*(x*x-y*y)];
        self.coefficients.into_iter().zip(basis).fold(Vector3::ZERO,|a,(c,b)|a+c*b)
    }
}
pub struct MathUtils;
impl MathUtils{
    pub fn clamp(x:f32,min:f32,max:f32)->f32{x.max(min).min(max)}
    pub fn lerp(a:f32,b:f32,t:f32)->f32{a+(b-a)*t}
    pub fn inverse_lerp(a:f32,b:f32,x:f32)->f32{if a==b{0.0}else{(x-a)/(b-a)}}
    pub fn smoothstep(x:f32,min:f32,max:f32)->f32{let t=Self::inverse_lerp(min,max,x).clamp(0.0,1.0);t*t*(3.0-2.0*t)}
    pub fn smootherstep(x:f32,min:f32,max:f32)->f32{let t=Self::inverse_lerp(min,max,x).clamp(0.0,1.0);t*t*t*(t*(t*6.0-15.0)+10.0)}
    pub fn damp(a:f32,b:f32,lambda:f32,dt:f32)->f32{Self::lerp(a,b,1.0-(-lambda*dt).exp())}
    pub fn deg_to_rad(x:f32)->f32{x.to_radians()}
    pub fn rad_to_deg(x:f32)->f32{x.to_degrees()}
    pub fn euclidean_modulo(n:f32,m:f32)->f32{n.rem_euclid(m)}
    pub fn is_power_of_two(n:u32)->bool{n.is_power_of_two()}
    pub fn ceil_power_of_two(n:u32)->Option<u32>{n.checked_next_power_of_two()}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ColorSpace{NoColorSpace,LinearSrgb,Srgb,LinearDisplayP3,DisplayP3}
pub struct ColorManagement;
impl ColorManagement{
    fn decode(x:f32)->f32{if x<=0.04045{x/12.92}else{((x+0.055)/1.055).powf(2.4)}}
    fn encode(x:f32)->f32{if x<=0.0031308{x*12.92}else{1.055*x.powf(1.0/2.4)-0.055}}
    /// D65 linear sRGB / Display-P3 conversion, with no gamut clipping.
    pub fn convert(color:Color,source:ColorSpace,target:ColorSpace)->Color{
        if source==target||source==ColorSpace::NoColorSpace||target==ColorSpace::NoColorSpace{return color;}let mut v=color.to_array();
        if matches!(source,ColorSpace::Srgb|ColorSpace::DisplayP3){v=v.map(Self::decode);}
        let from_p3=matches!(source,ColorSpace::LinearDisplayP3|ColorSpace::DisplayP3);
        let to_p3=matches!(target,ColorSpace::LinearDisplayP3|ColorSpace::DisplayP3);
        if from_p3!=to_p3{
            let m=if from_p3{Matrix3::from_rows([[1.22494,-0.22494,0.0],[-0.04206,1.04206,0.0],[-0.01964,-0.07864,1.09828]])}else{Matrix3::from_rows([[0.82259,0.17753,0.0],[0.03320,0.96678,0.0],[0.01708,0.07240,0.91052]])};
            v=m.transform_vector(Vector3::new(v[0],v[1],v[2])).to_array();
        }
        if matches!(target,ColorSpace::Srgb|ColorSpace::DisplayP3){v=v.map(Self::encode);}
        Color::linear(v[0],v[1],v[2])
    }
}

impl Matrix3 {
    #[allow(clippy::too_many_arguments)]
    pub fn set(&mut self,n11:f32,n12:f32,n13:f32,n21:f32,n22:f32,n23:f32,n31:f32,n32:f32,n33:f32)->&mut Self{
        *self=Self::from_rows([[n11,n12,n13],[n21,n22,n23],[n31,n32,n33]]);self
    }
}
impl Matrix4 {
    #[allow(clippy::too_many_arguments)]
    pub fn set(&mut self,n11:f32,n12:f32,n13:f32,n14:f32,n21:f32,n22:f32,n23:f32,n24:f32,n31:f32,n32:f32,n33:f32,n34:f32,n41:f32,n42:f32,n43:f32,n44:f32)->&mut Self{
        *self=Self::from_rows([[n11,n12,n13,n14],[n21,n22,n23,n24],[n31,n32,n33,n34],[n41,n42,n43,n44]]);self
    }
    pub fn decompose(self)->Result<(Vector3,Quaternion,Vector3),MathError>{
        let e=self.elements;
        if !e.into_iter().all(f32::is_finite){return Err(MathError::NonFinite);}
        if e[3].abs()>1e-6||e[7].abs()>1e-6||e[11].abs()>1e-6||(e[15]-1.0).abs()>1e-6{return Err(MathError::UnsupportedFeature("projective decomposition"));}
        let a=Vector3::new(e[0],e[1],e[2]);let b=Vector3::new(e[4],e[5],e[6]);let c=Vector3::new(e[8],e[9],e[10]);
        let mut scale=Vector3::new(a.length(),b.length(),c.length());
        if a.dot(b.cross(c))<0.0{scale.x = -scale.x;}
        if scale.to_array().into_iter().any(|x|x==0.0||!x.is_finite()){return Err(MathError::Singular);}
        let a=a*(1.0/scale.x);let b=b*(1.0/scale.y);let c=c*(1.0/scale.z);
        if a.dot(b).abs()>1e-4||b.dot(c).abs()>1e-4||c.dot(a).abs()>1e-4{return Err(MathError::UnsupportedFeature("shear decomposition"));}
        let rotation=Quaternion::from_rotation_matrix(Matrix3::from_array([a.x,a.y,a.z,b.x,b.y,b.z,c.x,c.y,c.z]))?;
        Ok((Vector3::new(e[12],e[13],e[14]),rotation,scale))
    }
}
impl Quaternion {
    pub fn from_rotation_matrix(m:Matrix3)->Result<Self,MathError>{
        let e=m.elements;if e.iter().any(|x|!x.is_finite()){return Err(MathError::NonFinite);}
        let (a,b,c,d,f,g,h,i,j)=(e[0],e[3],e[6],e[1],e[4],e[7],e[2],e[5],e[8]);
        let trace=a+f+j;
        let q=if trace>0.0 {let s=(trace+1.0).sqrt()*2.0;Self::new((i-g)/s,(c-h)/s,(d-b)/s,s*0.25)}
            else if a>f&&a>j {let s=(1.0+a-f-j).sqrt()*2.0;Self::new(s*0.25,(b+d)/s,(c+h)/s,(i-g)/s)}
            else if f>j {let s=(1.0+f-a-j).sqrt()*2.0;Self::new((b+d)/s,s*0.25,(g+i)/s,(c-h)/s)}
            else {let s=(1.0+j-a-f).sqrt()*2.0;Self::new((c+h)/s,(g+i)/s,s*0.25,(d-b)/s)};
        if !q.to_array().into_iter().all(f32::is_finite){return Err(MathError::InvalidParameter);}Ok(q.normalized())
    }
    pub fn from_unit_vectors(a:Vector3,b:Vector3)->Result<Self,MathError>{
        let a=a.normalized();let b=b.normalized();if a==Vector3::ZERO||b==Vector3::ZERO{return Err(MathError::InvalidParameter);}
        let d=a.dot(b).clamp(-1.0,1.0);
        if d< -0.999999 {let axis=if a.x.abs()<a.z.abs(){a.cross(Vector3::X)}else{a.cross(Vector3::Z)};return Self::from_axis_angle(axis,std::f32::consts::PI);}
        let v=a.cross(b);Ok(Self::new(v.x,v.y,v.z,1.0+d).normalized())
    }
    pub fn angle_to(self,b:Self)->f32{2.0*self.normalized().dot(b.normalized()).abs().clamp(0.0,1.0).acos()}
    pub fn rotate_towards(self,b:Self,step:f32)->Self{let angle=self.angle_to(b);if angle==0.0{b}else{self.slerp(b,(step/angle).clamp(0.0,1.0))}}
}
impl Euler {
    /// Extract intrinsic angles of the requested order; callers retain the
    /// order alongside the returned angles when using the legacy Euler type.
    pub fn from_quaternion_order(q:Quaternion,order:EulerOrder)->Self{
        let m=Matrix4::rotation(q.normalized()).elements;
        let (m11,m12,m13,m21,m22,m23,m31,m32,m33)=(m[0],m[4],m[8],m[1],m[5],m[9],m[2],m[6],m[10]);
        let asin=|x:f32|x.clamp(-1.0,1.0).asin();
        let regular=|x:f32|x.abs()<0.9999999;
        let (x,y,z)=match order{
            EulerOrder::XYZ=>{let y=asin(m13);if regular(m13){((-m23).atan2(m33),y,(-m12).atan2(m11))}else{(m32.atan2(m22),y,0.0)}},
            EulerOrder::YXZ=>{let x=asin(-m23);if regular(m23){(x,m13.atan2(m33),m21.atan2(m22))}else{(x,(-m31).atan2(m11),0.0)}},
            EulerOrder::ZXY=>{let x=asin(m32);if regular(m32){(x,(-m31).atan2(m33),(-m12).atan2(m22))}else{(x,0.0,m21.atan2(m11))}},
            EulerOrder::ZYX=>{let y=asin(-m31);if regular(m31){(m32.atan2(m33),y,m21.atan2(m11))}else{(0.0,y,(-m12).atan2(m22))}},
            EulerOrder::YZX=>{let z=asin(m21);if regular(m21){((-m23).atan2(m22),(-m31).atan2(m11),z)}else{(0.0,m13.atan2(m33),z)}},
            EulerOrder::XZY=>{let z=asin(-m12);if regular(m12){(m32.atan2(m22),m13.atan2(m11),z)}else{((-m23).atan2(m33),0.0,z)}},
        };
        Self::new(x,y,z)
    }
}
