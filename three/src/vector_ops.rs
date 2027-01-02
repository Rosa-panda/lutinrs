//! Extra CPU vector operations. Public reference contracts: Three.js r188
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391, src/math/{Vector2,Vector3,Vector4}.js.
//! Existing value-returning dot/cross/length/normalized/lerp/matrix operations
//! remain unchanged. In-place updates use explicit *_mut names where a value
//! method exists; there is no reference aliasing between vector instances.
use crate::math::{Euler,Quaternion,Vector2,Vector3};
use crate::math_extended::{Cylindrical,MathError,Matrix2,Matrix3,Matrix4,Spherical,Vector4};
use crate::SeededRandom;
use std::ops::{Add,AddAssign,Sub,SubAssign,Mul,MulAssign,Div,DivAssign,Neg};

fn nan_min(a:f32,b:f32)->f32{if a.is_nan()||b.is_nan(){f32::NAN}else{a.min(b)}}
fn nan_max(a:f32,b:f32)->f32{if a.is_nan()||b.is_nan(){f32::NAN}else{a.max(b)}}
/// Clamp without panic; reversed bounds select the lower bound parameter.
fn clamp_component(x:f32,lower:f32,upper:f32)->f32{nan_max(lower,nan_min(x,upper))}
fn round_up_tie(x:f32)->f32{
    if !x.is_finite()||x.abs()>=8_388_608.0{return x}
    let down=x.floor();
    let rounded=if x-down>=0.5{down+1.0}else{down};
    if rounded==0.0{0.0f32.copysign(x)}else{rounded}
}
fn angle<const N:usize>(a:[f32;N],b:[f32;N])->f32{
    let (mut aa,mut bb,mut ab)=(0.0f64,0.0f64,0.0f64);
    for i in 0..N{let x=a[i] as f64;let y=b[i] as f64;aa+=x*x;bb+=y*y;ab+=x*y;}
    if aa==0.0||bb==0.0{return std::f32::consts::FRAC_PI_2}
    (ab/(aa*bb).sqrt()).clamp(-1.0,1.0).acos() as f32
}
fn projection<const N:usize>(a:[f32;N],b:[f32;N])->[f32;N]{
    let (mut ab,mut bb)=(0.0f64,0.0f64);
    for i in 0..N{let x=a[i] as f64;let y=b[i] as f64;ab+=x*y;bb+=y*y;}
    if bb==0.0{return [0.0;N]}
    let factor=ab/bb;
    b.map(|v|(v as f64*factor) as f32)
}
macro_rules! common {
    ($t:ident,$n:literal,$($field:ident:$index:literal),+) => {
        impl $t {
            pub const fn from_array(a:[f32;$n])->Self{Self{$($field:a[$index]),+}}
            pub const fn splat(x:f32)->Self{Self::from_array([x;$n])}
            pub fn set_scalar(&mut self,x:f32)->&mut Self{*self=Self::splat(x);self}
            /// Fallible component access rather than JS's throwing index access.
            pub fn get_component(self,i:usize)->Option<f32>{match i{$($index=>Some(self.$field),)+_=>None}}
            pub fn set_component(&mut self,i:usize,x:f32)->Result<&mut Self,MathError>{match i{$($index=>self.$field=x,)+_=>return Err(MathError::InvalidParameter)}Ok(self)}
            pub fn copy_from(&mut self,v:Self)->&mut Self{*self=v;self}
            pub fn from_slice_at(slice:&[f32],offset:usize)->Option<Self>{
                let end=offset.checked_add($n)?;
                let a:[f32;$n]=slice.get(offset..end)?.try_into().ok()?;
                Some(Self::from_array(a))
            }
            /// Fails without partially writing if the destination is too short.
            pub fn write_slice_at(self,slice:&mut[f32],offset:usize)->Result<(),MathError>{
                let end=offset.checked_add($n).ok_or(MathError::InvalidParameter)?;
                let out=slice.get_mut(offset..end).ok_or(MathError::InvalidParameter)?;
                out.copy_from_slice(&self.to_array());Ok(())
            }
            /// Exact component equality, with ordinary IEEE NaN semantics.
            pub fn equals(self,v:Self)->bool{self==v}
            pub fn add_scalar(&mut self,x:f32)->&mut Self{$(self.$field+=x;)+ self}
            pub fn sub_scalar(&mut self,x:f32)->&mut Self{$(self.$field-=x;)+ self}
            pub fn add_mut(&mut self,v:Self)->&mut Self{$(self.$field+=v.$field;)+self}
            pub fn sub_mut(&mut self,v:Self)->&mut Self{$(self.$field-=v.$field;)+self}
            pub fn add_vectors(&mut self,a:Self,b:Self)->&mut Self{*self=a+b;self}
            pub fn sub_vectors(&mut self,a:Self,b:Self)->&mut Self{*self=a-b;self}
            pub fn add_scaled_vector(&mut self,v:Self,s:f32)->&mut Self{$(self.$field+=v.$field*s;)+self}
            pub fn multiply(&mut self,v:Self)->&mut Self{$(self.$field*=v.$field;)+self}
            pub fn multiply_vectors(&mut self,a:Self,b:Self)->&mut Self{*self=a*b;self}
            pub fn multiply_scalar(&mut self,s:f32)->&mut Self{$(self.$field*=s;)+self}
            /// IEEE division, matching the vector arithmetic's floating point semantics.
            pub fn divide(&mut self,v:Self)->&mut Self{$(self.$field/=v.$field;)+self}
            pub fn divide_scalar(&mut self,s:f32)->&mut Self{$(self.$field/=s;)+self}
            pub fn component_div(self,v:Self)->Self{Self{$($field:self.$field/v.$field),+}}
            pub fn min(self,v:Self)->Self{Self{$($field:nan_min(self.$field,v.$field)),+}}
            pub fn max(self,v:Self)->Self{Self{$($field:nan_max(self.$field,v.$field)),+}}
            pub fn min_mut(&mut self,v:Self)->&mut Self{*self=self.min(v);self}
            pub fn max_mut(&mut self,v:Self)->&mut Self{*self=self.max(v);self}
            pub fn clamp(self,min:Self,max:Self)->Self{Self{$($field:clamp_component(self.$field,min.$field,max.$field)),+}}
            pub fn clamp_scalar(self,min:f32,max:f32)->Self{self.clamp(Self::splat(min),Self::splat(max))}
            pub fn clamp_mut(&mut self,min:Self,max:Self)->&mut Self{*self=self.clamp(min,max);self}
            pub fn clamp_scalar_mut(&mut self,min:f32,max:f32)->&mut Self{*self=self.clamp_scalar(min,max);self}
            pub fn floor(self)->Self{Self{$($field:self.$field.floor()),+}}
            pub fn ceil(self)->Self{Self{$($field:self.$field.ceil()),+}}
            /// Nearest integer, halfway toward positive infinity (Math.round semantics).
            pub fn round(self)->Self{Self{$($field:round_up_tie(self.$field)),+}}
            pub fn round_to_zero(self)->Self{Self{$($field:self.$field.trunc()),+}}
            pub fn floor_mut(&mut self)->&mut Self{*self=self.floor();self}
            pub fn ceil_mut(&mut self)->&mut Self{*self=self.ceil();self}
            pub fn round_mut(&mut self)->&mut Self{*self=self.round();self}
            pub fn round_to_zero_mut(&mut self)->&mut Self{*self=self.round_to_zero();self}
            pub fn negate(&mut self)->&mut Self{*self= -(*self);self}
            pub fn length_squared(self)->f32{self.dot(self)}
            pub fn length_sq(self)->f32{self.length_squared()}
            pub fn manhattan_length(self)->f32{0.0$(+self.$field.abs())+}
            pub fn distance_to_squared(self,v:Self)->f32{(self-v).length_squared()}
            pub fn manhattan_distance_to(self,v:Self)->f32{(self-v).manhattan_length()}
            /// Uses the existing crate normalization policy: zero and non-finite
            /// magnitudes normalize to zero.
            pub fn normalize(&mut self)->&mut Self{*self=self.normalized();self}
            pub fn with_length(self,length:f32)->Self{self.normalized()*length}
            pub fn set_length(&mut self,length:f32)->&mut Self{*self=self.with_length(length);self}
            pub fn clamp_length(self,min:f32,max:f32)->Self{
                let len=self.length();
                self.with_length(clamp_component(len,min,max))
            }
            pub fn clamp_length_mut(&mut self,min:f32,max:f32)->&mut Self{*self=self.clamp_length(min,max);self}
            pub fn lerp_mut(&mut self,v:Self,t:f32)->&mut Self{*self=self.lerp(v,t);self}
            pub fn lerp_vectors(&mut self,a:Self,b:Self,t:f32)->&mut Self{*self=a.lerp(b,t);self}
            pub fn angle_to(self,v:Self)->f32{angle(self.to_array(),v.to_array())}
            pub fn project_on_vector(self,v:Self)->Self{Self::from_array(projection(self.to_array(),v.to_array()))}
            pub fn project_on_plane(self,normal:Self)->Self{self-self.project_on_vector(normal)}
            /// Explicit deterministic random source; each component is in [0,1).
            pub fn random(&mut self,rng:&mut SeededRandom)->&mut Self{$(self.$field=rng.next_f32();)+self}
        }
        impl From<[f32;$n]> for $t{fn from(a:[f32;$n])->Self{Self::from_array(a)}}
        impl From<$t> for [f32;$n]{fn from(v:$t)->Self{v.to_array()}}
        impl Neg for $t{type Output=Self;fn neg(self)->Self{Self{$($field:-self.$field),+}}}
        impl Mul<$t> for $t{type Output=Self;fn mul(self,v:$t)->Self{Self{$($field:self.$field*v.$field),+}}}
        impl Div<$t> for $t{type Output=Self;fn div(self,v:$t)->Self{self.component_div(v)}}
        impl Div<f32> for $t{type Output=Self;fn div(self,s:f32)->Self{Self{$($field:self.$field/s),+}}}
        impl AddAssign for $t{fn add_assign(&mut self,v:Self){self.add_mut(v);}}
        impl SubAssign for $t{fn sub_assign(&mut self,v:Self){self.sub_mut(v);}}
        impl MulAssign<$t> for $t{fn mul_assign(&mut self,v:Self){self.multiply(v);}}
        impl MulAssign<f32> for $t{fn mul_assign(&mut self,s:f32){self.multiply_scalar(s);}}
        impl DivAssign<$t> for $t{fn div_assign(&mut self,v:Self){self.divide(v);}}
        impl DivAssign<f32> for $t{fn div_assign(&mut self,s:f32){self.divide_scalar(s);}}
    };
}
common!(Vector2,2,x:0,y:1);
common!(Vector3,3,x:0,y:1,z:2);
common!(Vector4,4,x:0,y:1,z:2,w:3);

impl Add for Vector2{type Output=Self;fn add(self,v:Self)->Self{Self::new(self.x+v.x,self.y+v.y)}}
impl Sub for Vector2{type Output=Self;fn sub(self,v:Self)->Self{Self::new(self.x-v.x,self.y-v.y)}}
impl Mul<f32> for Vector2{type Output=Self;fn mul(self,s:f32)->Self{Self::new(self.x*s,self.y*s)}}
impl Vector2{
    pub const ZERO:Self=Self::new(0.0,0.0);
    pub const ONE:Self=Self::new(1.0,1.0);
    pub const X:Self=Self::new(1.0,0.0);
    pub const Y:Self=Self::new(0.0,1.0);
    pub fn to_array(self)->[f32;2]{[self.x,self.y]}
    pub fn width(self)->f32{self.x}
    pub fn height(self)->f32{self.y}
    pub fn set_x(&mut self,x:f32)->&mut Self{self.x=x;self}
    pub fn set_y(&mut self,y:f32)->&mut Self{self.y=y;self}
    pub fn set_width(&mut self,w:f32)->&mut Self{self.x=w;self}
    pub fn set_height(&mut self,h:f32)->&mut Self{self.y=h;self}
    pub fn component_mul(self,v:Self)->Self{self*v}
    /// Signed scalar Z component of the 2D cross product.
    pub fn cross(self,v:Self)->f32{self.x*v.y-self.y*v.x}
    /// Direction measured counter-clockwise from +X in [0,2pi).
    pub fn angle(self)->f32{
        if self.x==0.0&&self.y==0.0{return 0.0}
        let a=self.y.atan2(self.x).rem_euclid(std::f32::consts::TAU);
        if a==std::f32::consts::TAU{0.0}else{a}
    }
    /// Reflect using a unit normal; the supplied normal is not normalized again.
    pub fn reflect(self,normal:Self)->Self{self-normal*(2.0*self.dot(normal))}
    pub fn rotated_around(self,center:Self,angle:f32)->Self{
        let p=self-center;let(s,c)=angle.sin_cos();
        center+Self::new(c*p.x-s*p.y,s*p.x+c*p.y)
    }
    pub fn rotate_around(&mut self,center:Self,angle:f32)->&mut Self{*self=self.rotated_around(center,angle);self}
    pub fn apply_matrix2(self,m:Matrix2)->Self{
        let e=m.elements;Self::new(e[0]*self.x+e[2]*self.y,e[1]*self.x+e[3]*self.y)
    }
    /// Homogeneous affine 2D transform (matrix's last row not used).
    pub fn apply_matrix3(self,m:Matrix3)->Self{
        let e=m.elements;Self::new(e[0]*self.x+e[3]*self.y+e[6],e[1]*self.x+e[4]*self.y+e[7])
    }
    pub fn random_direction(&mut self,rng:&mut SeededRandom)->&mut Self{
        let(s,c)=(std::f32::consts::TAU*rng.next_f32()).sin_cos();self.set(c,s)
    }
}
impl Vector3{
    pub fn set_x(&mut self,x:f32)->&mut Self{self.x=x;self}
    pub fn set_y(&mut self,y:f32)->&mut Self{self.y=y;self}
    pub fn set_z(&mut self,z:f32)->&mut Self{self.z=z;self}
    pub fn cross_vectors(&mut self,a:Self,b:Self)->&mut Self{*self=a.cross(b);self}
    pub fn cross_mut(&mut self,v:Self)->&mut Self{*self=self.cross(v);self}
    /// Quaternion must be a normalized rotation.
    pub fn apply_quaternion(self,q:Quaternion)->Self{q.rotate(self)}
    pub fn apply_euler(self,e:Euler)->Self{Quaternion::from_euler(e).rotate(self)}
    pub fn apply_axis_angle(self,axis:Self,angle:f32)->Result<Self,MathError>{Ok(Quaternion::from_axis_angle(axis,angle)?.rotate(self))}
    pub fn apply_normal_matrix(self,m:Matrix3)->Self{m.transform_vector(self).normalized()}
    pub fn transform_direction(self,m:Matrix4)->Self{m.transform_direction(self)}
    /// Project via caller-supplied view and projection matrices. This is a
    /// checked homogeneous transform, not a camera object or viewport mapping.
    pub fn project(self,view:Matrix4,projection:Matrix4)->Result<Self,MathError>{
        projection.multiplied(view).transform_point(self)
    }
    pub fn unproject(self,view:Matrix4,projection:Matrix4)->Result<Self,MathError>{
        projection.multiplied(view).inverted()?.transform_point(self)
    }
    pub fn from_spherical(s:Spherical)->Self{s.to_vector3()}
    pub fn from_spherical_coords(radius:f32,phi:f32,theta:f32)->Self{Spherical{radius,phi,theta}.to_vector3()}
    pub fn set_from_spherical(&mut self,s:Spherical)->&mut Self{*self=Self::from_spherical(s);self}
    pub fn set_from_spherical_coords(&mut self,radius:f32,phi:f32,theta:f32)->&mut Self{*self=Self::from_spherical_coords(radius,phi,theta);self}
    pub fn from_cylindrical(c:Cylindrical)->Self{c.to_vector3()}
    pub fn from_cylindrical_coords(radius:f32,theta:f32,y:f32)->Self{Cylindrical{radius,theta,y}.to_vector3()}
    pub fn set_from_cylindrical(&mut self,c:Cylindrical)->&mut Self{*self=Self::from_cylindrical(c);self}
    pub fn set_from_cylindrical_coords(&mut self,radius:f32,theta:f32,y:f32)->&mut Self{*self=Self::from_cylindrical_coords(radius,theta,y);self}
    pub fn from_matrix_position(m:Matrix4)->Self{Self::new(m.elements[12],m.elements[13],m.elements[14])}
    /// Returns nonnegative magnitudes of the matrix columns; does not recover
    /// mirrored scale signs or separate shears (use matrix decomposition instead).
    pub fn from_matrix_scale(m:Matrix4)->Self{
        let e=m.elements;Self::new(e[0].hypot(e[1]).hypot(e[2]),e[4].hypot(e[5]).hypot(e[6]),e[8].hypot(e[9]).hypot(e[10]))
    }
    pub fn from_matrix_column(m:Matrix4,index:usize)->Result<Self,MathError>{
        if index>=4{return Err(MathError::InvalidParameter)}
        let i=index*4;Ok(Self::new(m.elements[i],m.elements[i+1],m.elements[i+2]))
    }
    pub fn from_matrix3_column(m:Matrix3,index:usize)->Result<Self,MathError>{
        if index>=3{return Err(MathError::InvalidParameter)}
        let i=index*3;Ok(Self::new(m.elements[i],m.elements[i+1],m.elements[i+2]))
    }
    pub fn set_from_matrix_position(&mut self,m:Matrix4)->&mut Self{*self=Self::from_matrix_position(m);self}
    pub fn set_from_matrix_scale(&mut self,m:Matrix4)->&mut Self{*self=Self::from_matrix_scale(m);self}
    pub fn set_from_matrix_column(&mut self,m:Matrix4,index:usize)->Result<&mut Self,MathError>{*self=Self::from_matrix_column(m,index)?;Ok(self)}
    pub fn set_from_matrix3_column(&mut self,m:Matrix3,index:usize)->Result<&mut Self,MathError>{*self=Self::from_matrix3_column(m,index)?;Ok(self)}
    /// Sample a sphere direction with an explicit deterministic random sequence.
    pub fn random_direction(&mut self,rng:&mut SeededRandom)->&mut Self{
        let y=2.0*rng.next_f32()-1.0;
        let r=(1.0-y*y).max(0.0).sqrt();
        let(s,c)=(std::f32::consts::TAU*rng.next_f32()).sin_cos();
        self.set(r*c,y,r*s)
    }
}
impl Vector4{
    pub const ZERO:Self=Self::new(0.0,0.0,0.0,0.0);
    pub const ONE:Self=Self::new(1.0,1.0,1.0,1.0);
    pub const X:Self=Self::new(1.0,0.0,0.0,0.0);
    pub const Y:Self=Self::new(0.0,1.0,0.0,0.0);
    pub const Z:Self=Self::new(0.0,0.0,1.0,0.0);
    pub const W:Self=Self::new(0.0,0.0,0.0,1.0);
    pub fn width(self)->f32{self.z}
    pub fn height(self)->f32{self.w}
    pub fn set_x(&mut self,x:f32)->&mut Self{self.x=x;self}
    pub fn set_y(&mut self,y:f32)->&mut Self{self.y=y;self}
    pub fn set_z(&mut self,z:f32)->&mut Self{self.z=z;self}
    pub fn set_w(&mut self,w:f32)->&mut Self{self.w=w;self}
    pub fn set_width(&mut self,w:f32)->&mut Self{self.z=w;self}
    pub fn set_height(&mut self,h:f32)->&mut Self{self.w=h;self}
    pub fn is_finite(self)->bool{self.x.is_finite()&&self.y.is_finite()&&self.z.is_finite()&&self.w.is_finite()}
    pub fn component_mul(self,v:Self)->Self{self*v}
    pub fn distance_to(self,v:Self)->f32{(self-v).length()}
    pub fn reflect(self,normal:Self)->Self{self-normal*(2.0*self.dot(normal))}
    pub fn from_vector3(v:Vector3,w:f32)->Self{Self::new(v.x,v.y,v.z,w)}
    pub fn xyz(self)->Vector3{Vector3::new(self.x,self.y,self.z)}
    /// Extract rotation axis in xyz and angle in w. Finite nonzero quaternions
    /// are normalized before conversion; an identity rotation uses +X as axis.
    pub fn from_axis_angle_quaternion(q:Quaternion)->Result<Self,MathError>{
        let a=[q.x as f64,q.y as f64,q.z as f64,q.w as f64];
        if a.iter().any(|x|!x.is_finite()){return Err(MathError::NonFinite)}
        let norm=a.iter().map(|x|x*x).sum::<f64>().sqrt();
        if norm==0.0{return Err(MathError::InvalidParameter)}
        let(w,x,y,z)=(a[3]/norm,a[0]/norm,a[1]/norm,a[2]/norm);
        let s=(x*x+y*y+z*z).sqrt();
        let angle=2.0*s.atan2(w);
        if s==0.0{Ok(Self::new(1.0,0.0,0.0,angle as f32))}
        else{Ok(Self::new((x/s) as f32,(y/s) as f32,(z/s) as f32,angle as f32))}
    }
    pub fn set_axis_angle_from_quaternion(&mut self,q:Quaternion)->Result<&mut Self,MathError>{*self=Self::from_axis_angle_quaternion(q)?;Ok(self)}
    /// Upper-left 3x3 must be a pure rotation (without reflection, scale or shear).
    pub fn from_axis_angle_rotation_matrix(m:Matrix4)->Result<Self,MathError>{
        let mut m3=Matrix3::new();m3.set_from_matrix4(m);
        if m3.elements.iter().any(|x|!x.is_finite()){return Err(MathError::NonFinite)}
        let e=m3.elements;
        let a=Vector3::new(e[0],e[1],e[2]);let b=Vector3::new(e[3],e[4],e[5]);let c=Vector3::new(e[6],e[7],e[8]);
        let tol=1e-4;
        if (a.length()-1.0).abs()>tol||(b.length()-1.0).abs()>tol||(c.length()-1.0).abs()>tol||
           a.dot(b).abs()>tol||a.dot(c).abs()>tol||b.dot(c).abs()>tol||(a.cross(b).dot(c)-1.0).abs()>tol{return Err(MathError::InvalidParameter)}
        Self::from_axis_angle_quaternion(Quaternion::from_rotation_matrix(m3)?)
    }
    pub fn set_axis_angle_from_rotation_matrix(&mut self,m:Matrix4)->Result<&mut Self,MathError>{*self=Self::from_axis_angle_rotation_matrix(m)?;Ok(self)}
}
