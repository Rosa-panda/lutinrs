//! Checked adapters between native value math and typed geometry attributes.
//! Reference: Three.js r188 src/math/{Vector2,Vector3,Vector4,Quaternion,Color,Triangle,Euler}.js.
use crate::{AttributeData,Color,ColorManagement,ColorSpace,Euler,EulerOrder,MathError,MathUtils,Matrix4,OrderedEuler,Quaternion,Triangle,Vector2,Vector3,Vector4};
fn tuple<const N:usize>(attribute:&AttributeData,index:usize)->Result<[f32;N],MathError>{
    if attribute.item_size()<N{return Err(MathError::InvalidParameter);}
    let mut values=[0.0;N];
    for(c,value)in values.iter_mut().enumerate(){
        *value=attribute.get_component(index,c).map_err(|_|MathError::InvalidParameter)? as f32;
        if !value.is_finite(){return Err(MathError::NonFinite);}
    }
    Ok(values)
}
macro_rules! attribute_conversion{
    ($ty:ty,$size:literal)=>{
        impl $ty{
            pub fn from_buffer_attribute(attribute:&AttributeData,row:usize)->Result<Self,MathError>{
                Ok(Self::from_array(tuple::<$size>(attribute,row)?))
            }
            pub fn set_from_buffer_attribute(&mut self,attribute:&AttributeData,row:usize)->Result<&mut Self,MathError>{
                *self=Self::from_buffer_attribute(attribute,row)?;Ok(self)
            }
        }
    }
}
attribute_conversion!(Vector2,2);attribute_conversion!(Vector3,3);attribute_conversion!(Vector4,4);
attribute_conversion!(Quaternion,4);attribute_conversion!(Color,3);
impl Vector3{
    pub fn set_from_euler(&mut self,e:Euler)->&mut Self{*self=Self::new(e.x,e.y,e.z);self}
    pub fn set_from_color(&mut self,c:Color)->&mut Self{*self=Self::new(c.r,c.g,c.b);self}
}
impl Color{
    pub const fn from_array(rgb:[f32;3])->Self{Self::linear(rgb[0],rgb[1],rgb[2])}
    pub fn get_rgb(self,space:ColorSpace)->[f32;3]{ColorManagement::convert(self,ColorSpace::LinearSrgb,space).to_array()}
    pub fn copy_srgb_to_linear(&mut self,c:Color)->&mut Self{*self=ColorManagement::convert(c,ColorSpace::Srgb,ColorSpace::LinearSrgb);self}
    pub fn copy_linear_to_srgb(&mut self,c:Color)->&mut Self{*self=ColorManagement::convert(c,ColorSpace::LinearSrgb,ColorSpace::Srgb);self}
    pub fn convert_srgb_to_linear(&mut self)->&mut Self{self.copy_srgb_to_linear(*self)}
    pub fn convert_linear_to_srgb(&mut self)->&mut Self{self.copy_linear_to_srgb(*self)}
    pub fn add_colors(&mut self,a:Color,b:Color)->&mut Self{*self=Self::linear(a.r+b.r,a.g+b.g,a.b+b.b);self}
    pub fn lerp_colors(&mut self,a:Color,b:Color,t:f32)->&mut Self{*self=a;self.lerp(b,t)}
    /// r188 uses the other hue for achromatic endpoints, then linearly
    /// interpolates hue; this is deliberately not a shortest-hue-arc blend.
    pub fn lerp_hsl(&mut self,b:Color,t:f32,space:ColorSpace)->Result<&mut Self,MathError>{
        if !t.is_finite(){return Err(MathError::NonFinite);}
        let [mut h1,s1,l1]=self.to_hsl(space)?;let [mut h2,s2,l2]=b.to_hsl(space)?;
        if s1==0.0{h1=h2;}if s2==0.0{h2=h1;}
        *self=Self::from_hsl(MathUtils::lerp(h1,h2,t),MathUtils::lerp(s1,s2,t),MathUtils::lerp(l1,l2,t),space)?;Ok(self)
    }
}
impl Euler{
    pub const fn from_array(a:[f32;3])->Self{Self::new(a[0],a[1],a[2])}
    pub const fn to_array(self)->[f32;3]{[self.x,self.y,self.z]}
    pub fn set_from_vector3(&mut self,v:Vector3)->&mut Self{*self=Self::new(v.x,v.y,v.z);self}
    pub fn set_from_rotation_matrix(&mut self,m:Matrix4)->Result<&mut Self,MathError>{
        let(_,q,_)=m.decompose()?;*self=Self::from_quaternion_order(q,EulerOrder::XYZ);Ok(self)
    }
}
impl OrderedEuler{
    pub fn set_from_vector3(&mut self,v:Vector3,order:EulerOrder)->&mut Self{*self=Self::new(v.x,v.y,v.z,order);self}
    pub fn from_array(a:[f32;3],order:EulerOrder)->Self{Self::new(a[0],a[1],a[2],order)}
    pub fn to_array(self)->([f32;3],EulerOrder){(self.angles.to_array(),self.order)}
}
fn read_quat(a:&[f32],offset:usize)->Result<Quaternion,MathError>{
    let end=offset.checked_add(4).ok_or(MathError::InvalidParameter)?;
    let values=a.get(offset..end).ok_or(MathError::InvalidParameter)?;
    let q=Quaternion::new(values[0],values[1],values[2],values[3]);
    if !q.to_array().iter().all(|v|v.is_finite()){return Err(MathError::NonFinite);}
    Ok(q)
}
fn write_quat(dst:&mut[f32],offset:usize,q:Quaternion)->Result<(),MathError>{
    if !q.to_array().iter().all(|v|v.is_finite()){return Err(MathError::NonFinite);}
    let end=offset.checked_add(4).ok_or(MathError::InvalidParameter)?;
    dst.get_mut(offset..end).ok_or(MathError::InvalidParameter)?.copy_from_slice(&q.to_array());Ok(())
}
impl Quaternion{
    pub fn multiply_quaternions_flat(dst:&mut[f32],dst_offset:usize,a:&[f32],a_offset:usize,b:&[f32],b_offset:usize)->Result<(),MathError>{
        write_quat(dst,dst_offset,read_quat(a,a_offset)?.multiplied(read_quat(b,b_offset)?))
    }
    pub fn slerp_flat(dst:&mut[f32],dst_offset:usize,a:&[f32],a_offset:usize,b:&[f32],b_offset:usize,t:f32)->Result<(),MathError>{
        if !t.is_finite(){return Err(MathError::NonFinite);}
        write_quat(dst,dst_offset,read_quat(a,a_offset)?.slerp(read_quat(b,b_offset)?,t))
    }
}
impl Triangle{
    pub fn interpolate_vector3(self,p:Vector3,a:Vector3,b:Vector3,c:Vector3)->Option<Vector3>{let w=self.barycentric(p)?;Some(a*w.x+b*w.y+c*w.z)}
    pub fn interpolate_vector4(self,p:Vector3,a:Vector4,b:Vector4,c:Vector4)->Option<Vector4>{let w=self.barycentric(p)?;Some(a*w.x+b*w.y+c*w.z)}
    /// Returns one to four interpolated components, preserving typed normalized
    /// attribute interpretation and rejecting invalid index/degenerate face.
    pub fn interpolate_attribute<const N:usize>(self,p:Vector3,attribute:&AttributeData,indices:[usize;3])->Result<[f32;N],MathError>{
        if !(1..=4).contains(&N){return Err(MathError::InvalidParameter);}
        let w=self.barycentric(p).ok_or(MathError::InvalidParameter)?;
        let a=tuple::<N>(attribute,indices[0])?;let b=tuple::<N>(attribute,indices[1])?;let c=tuple::<N>(attribute,indices[2])?;
        let result=std::array::from_fn(|i|a[i]*w.x+b[i]*w.y+c[i]*w.z);
        if result.iter().any(|x|!x.is_finite()){return Err(MathError::NonFinite);}Ok(result)
    }
}
