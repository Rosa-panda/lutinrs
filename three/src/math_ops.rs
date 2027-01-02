//! Additional value-oriented math methods. Three.js r188 source names mapped
//! to Rust operations; invalid domains use Option/Result, not undefined values.
use crate::{Euler,EulerOrder,Box2,Box3,Color,ColorManagement,ColorSpace,Cylindrical,Line3,MathError,MathUtils,Matrix2,Matrix3,Matrix4,Plane,Quaternion,Ray,Sphere,Spherical,SphericalHarmonics3,Triangle,Vector2,Vector3};

impl Box2{
    pub fn from_points(points:&[Vector2])->Self{let mut b=Self::default();for &p in points{b.expand_by_point(p);}b}
    pub fn set(&mut self,min:Vector2,max:Vector2)->&mut Self{*self=Self::new(min,max);self}
    pub fn make_empty(&mut self)->&mut Self{*self=Self::default();self}
    pub fn size(self)->Vector2{if self.is_empty(){Vector2::default()}else{Vector2::new(self.max.x-self.min.x,self.max.y-self.min.y)}}
    pub fn set_from_center_and_size(&mut self,center:Vector2,size:Vector2)->&mut Self{let(x,y)=(size.x*0.5,size.y*0.5);self.set(Vector2::new(center.x-x,center.y-y),Vector2::new(center.x+x,center.y+y))}
    pub fn expand_by_vector(&mut self,v:Vector2)->&mut Self{self.min.x-=v.x;self.min.y-=v.y;self.max.x+=v.x;self.max.y+=v.y;self}
    pub fn expand_by_scalar(&mut self,s:f32)->&mut Self{self.expand_by_vector(Vector2::new(s,s))}
    pub fn contains_box(self,b:Self)->bool{!b.is_empty()&&self.contains_point(b.min)&&self.contains_point(b.max)}
    pub fn get_parameter(self,p:Vector2)->Option<Vector2>{let s=self.size();if s.x==0.0||s.y==0.0||self.is_empty(){None}else{Some(Vector2::new((p.x-self.min.x)/s.x,(p.y-self.min.y)/s.y))}}
    pub fn clamp_point(self,p:Vector2)->Option<Vector2>{if self.is_empty()||!self.min.is_finite()||!self.max.is_finite(){None}else{Some(Vector2::new(p.x.clamp(self.min.x,self.max.x),p.y.clamp(self.min.y,self.max.y)))}}
    pub fn distance_to_point(self,p:Vector2)->Option<f32>{self.clamp_point(p).map(|q|q.distance_to(p))}
    pub fn intersect(&mut self,b:Self)->&mut Self{
        self.min.x=self.min.x.max(b.min.x);self.min.y=self.min.y.max(b.min.y);self.max.x=self.max.x.min(b.max.x);self.max.y=self.max.y.min(b.max.y);
        if self.is_empty(){self.make_empty();}self
    }
    pub fn union(&mut self,b:Self)->&mut Self{if !b.is_empty(){self.expand_by_point(b.min);self.expand_by_point(b.max);}self}
    pub fn translate(&mut self,v:Vector2)->&mut Self{self.min.x+=v.x;self.min.y+=v.y;self.max.x+=v.x;self.max.y+=v.y;self}
}
impl Box3{
    pub fn set(&mut self,min:Vector3,max:Vector3)->&mut Self{*self=Self::new(min,max);self}
    pub fn make_empty(&mut self)->&mut Self{*self=Self::default();self}
    pub fn set_from_center_and_size(&mut self,center:Vector3,size:Vector3)->&mut Self{self.set(center-size*0.5,center+size*0.5)}
    pub fn set_from_points(&mut self,points:&[Vector3])->&mut Self{*self=Self::from_points(points);self}
    pub fn expand_by_vector(&mut self,v:Vector3)->&mut Self{self.min=self.min-v;self.max=self.max+v;self}
    pub fn expand_by_scalar(&mut self,s:f32)->&mut Self{self.expand_by_vector(Vector3::ONE*s)}
    pub fn get_parameter(self,p:Vector3)->Option<Vector3>{let s=self.size();if self.is_empty()||s.x==0.0||s.y==0.0||s.z==0.0{None}else{let q=p-self.min;Some(Vector3::new(q.x/s.x,q.y/s.y,q.z/s.z))}}
    pub fn intersects_plane(self,p:Plane)->bool{
        if self.is_empty(){return false;}let center=self.center();let half=self.size()*0.5;let n=p.normal;
        let radius=half.x*n.x.abs()+half.y*n.y.abs()+half.z*n.z.abs();p.distance_to_point(center).abs()<=radius
    }
    /// Triangle/AABB SAT: three box axes, triangle face normal, and nine
    /// edge×box axes. Contact on a boundary counts as intersection.
    pub fn intersects_triangle(self,t:Triangle)->bool{
        if self.is_empty(){return false;}let center=self.center();let half=self.size()*0.5;let v=[t.a-center,t.b-center,t.c-center];
        let edges=[v[1]-v[0],v[2]-v[1],v[0]-v[2]];
        let separates=|axis:Vector3|{
            if axis==Vector3::ZERO{return false;}let [a,b,c]=v.map(|p|p.dot(axis));
            let r=half.x*axis.x.abs()+half.y*axis.y.abs()+half.z*axis.z.abs();a.min(b).min(c)>r||a.max(b).max(c)< -r
        };
        if [Vector3::X,Vector3::Y,Vector3::Z,edges[0].cross(edges[1])].into_iter().any(separates){return false;}
        !edges.into_iter().any(|e|[Vector3::X,Vector3::Y,Vector3::Z].into_iter().any(|axis|separates(e.cross(axis))))
    }
    pub fn distance_to_point(self,p:Vector3)->Option<f32>{self.clamp_point(p).map(|q|q.distance_to(p))}
    pub fn bounding_sphere(self)->Sphere{if self.is_empty(){Sphere::default()}else{Sphere::new(self.center(),self.size().length()*0.5)}}
    pub fn intersect(&mut self,b:Self)->&mut Self{
        self.min=Vector3::new(self.min.x.max(b.min.x),self.min.y.max(b.min.y),self.min.z.max(b.min.z));
        self.max=Vector3::new(self.max.x.min(b.max.x),self.max.y.min(b.max.y),self.max.z.min(b.max.z));
        if self.is_empty(){self.make_empty();}self
    }
    pub fn apply_matrix4(&mut self,m:Matrix4)->Result<&mut Self,MathError>{*self=self.transformed(m)?;Ok(self)}
    pub fn translate(&mut self,v:Vector3)->&mut Self{self.min=self.min+v;self.max=self.max+v;self}
}
impl Sphere{
    pub fn set(&mut self,center:Vector3,radius:f32)->&mut Self{*self=Self::new(center,radius);self}
    pub fn make_empty(&mut self)->&mut Self{*self=Self::default();self}
    pub fn set_from_points(&mut self,points:&[Vector3],center:Option<Vector3>)->&mut Self{
        *self=if let Some(c)=center{if points.is_empty(){Self::default()}else{Self::new(c,points.iter().map(|p|c.distance_to(*p)).fold(0.0,f32::max))}}else{Self::from_points(points)};self
    }
    pub fn distance_to_point(self,p:Vector3)->f32{self.center.distance_to(p)-self.radius}
    pub fn intersects_box(self,b:Box3)->bool{b.intersects_sphere(self)}
    pub fn intersects_plane(self,p:Plane)->bool{!self.is_empty()&&p.distance_to_point(self.center).abs()<=self.radius*p.normal.length()}
    pub fn clamp_point(self,p:Vector3)->Option<Vector3>{
        if self.is_empty(){return None;}let d=p-self.center;let len=d.length();Some(if len>self.radius{self.center+d*(self.radius/len)}else{p})
    }
    pub fn translate(&mut self,v:Vector3)->&mut Self{self.center=self.center+v;self}
    pub fn expand_by_point(&mut self,p:Vector3)->&mut Self{
        if self.is_empty(){self.center=p;self.radius=0.0;return self;}
        let delta=p-self.center;let d=delta.length();if d>self.radius&&d>0.0{let radius=(self.radius+d)*0.5;self.center=self.center+delta*((radius-self.radius)/d);self.radius=radius;}self
    }
    pub fn union(&mut self,b:Self)->&mut Self{
        if b.is_empty(){return self;}if self.is_empty(){*self=b;return self;}
        let delta=b.center-self.center;let d=delta.length();
        if d+b.radius<=self.radius{return self;}if d+self.radius<=b.radius{*self=b;return self;}
        let radius=(d+self.radius+b.radius)*0.5;if d>0.0{self.center=self.center+delta*((radius-self.radius)/d);}self.radius=radius;self
    }
    /// Conservative sphere transformed by an affine matrix. For shear use
    /// a spectral upper bound instead of underestimating from basis lengths.
    pub fn apply_matrix4(&mut self,m:Matrix4)->Result<&mut Self,MathError>{
        let e=m.elements;if e[3].abs()>1e-6||e[7].abs()>1e-6||e[11].abs()>1e-6||(e[15]-1.0).abs()>1e-6{return Err(MathError::InvalidParameter);}
        if self.is_empty(){return Ok(self);}
        let cols=[Vector3::new(e[0],e[1],e[2]),Vector3::new(e[4],e[5],e[6]),Vector3::new(e[8],e[9],e[10])];
        // Gershgorin bound on the symmetric Gram matrix.
        let scale=cols.iter().map(|&c|cols.iter().map(|&d|c.dot(d).abs()).sum::<f32>()).fold(0.0,f32::max).sqrt();
        let center=m.transform_point(self.center)?;let radius=self.radius*scale;
        if !radius.is_finite(){return Err(MathError::InvalidParameter);}self.center=center;self.radius=radius;Ok(self)
    }
}
impl Line3{
    pub fn set(&mut self,start:Vector3,end:Vector3)->&mut Self{*self=Self::new(start,end);self}
    pub fn center(self)->Vector3{self.start*0.5+self.end*0.5}
    pub fn distance_sq(self)->f32{let d=self.delta();d.dot(d)}
    pub fn closest_point_to_point_parameter(self,p:Vector3,clamp:bool)->f32{let d=self.delta();let n=d.dot(d);if n<=0.0{return 0.0;}let t=(p-self.start).dot(d)/n;if clamp{t.clamp(0.0,1.0)}else{t}}
    pub fn apply_matrix4(&mut self,m:Matrix4)->Result<&mut Self,MathError>{let a=m.transform_point(self.start)?;let b=m.transform_point(self.end)?;self.set(a,b);Ok(self)}
}
impl Plane{
    pub fn set(&mut self,normal:Vector3,constant:f32)->&mut Self{*self=Self::new(normal,constant);self}
    pub fn from_normal_and_coplanar_point(normal:Vector3,point:Vector3)->Self{Self::new(normal,-normal.dot(point))}
    pub fn normalize(&mut self)->Result<&mut Self,MathError>{*self=self.normalized()?;Ok(self)}
    pub fn negate(&mut self)->&mut Self{self.normal=self.normal*(-1.0);self.constant= -self.constant;self}
    pub fn distance_to_sphere(self,s:Sphere)->f32{self.distance_to_point(s.center)-s.radius*self.normal.length()}
    pub fn coplanar_point(self)->Option<Vector3>{let d=self.normal.dot(self.normal);if d>0.0&&d.is_finite(){Some(self.normal*(-self.constant/d))}else{None}}
    pub fn intersects_line(self,line:Line3)->bool{let a=self.distance_to_point(line.start);let b=self.distance_to_point(line.end);a==0.0||b==0.0||(a>0.0)!=(b>0.0)}
    pub fn intersects_box(self,b:Box3)->bool{b.intersects_plane(self)}
    pub fn intersects_sphere(self,s:Sphere)->bool{s.intersects_plane(self)}
    pub fn translate(&mut self,v:Vector3)->&mut Self{self.constant-=v.dot(self.normal);self}
    pub fn apply_matrix4(&mut self,m:Matrix4)->Result<&mut Self,MathError>{
        let point=m.transform_point(self.coplanar_point().ok_or(MathError::InvalidParameter)?)?;
        let normal=Matrix3::normal_matrix(m)?.transform_vector(self.normal).normalized();
        if normal==Vector3::ZERO{return Err(MathError::InvalidParameter);}
        *self=Self::from_normal_and_coplanar_point(normal,point);Ok(self)
    }
}
impl Ray{
    pub fn set(&mut self,origin:Vector3,direction:Vector3)->&mut Self{*self=Self::new(origin,direction);self}
    pub fn look_at(&mut self,target:Vector3)->&mut Self{self.direction=(target-self.origin).normalized();self}
    pub fn recast(&mut self,t:f32)->&mut Self{self.origin=self.at(t);self}
    pub fn distance_sq_to_point(self,p:Vector3)->f32{let q=p-self.closest_point(p);q.dot(q)}
    /// Closest points between a ray [0,∞) and finite segment [0,1].
    pub fn distance_sq_to_segment(self,a:Vector3,b:Vector3)->(f32,Vector3,Vector3){
        let v=b-a;let w=self.origin-a;let c=v.dot(v);if c<=0.0{let p=self.closest_point(a);let delta=p-a;return(delta.dot(delta),p,a);}
        let bv=self.direction.dot(v);let d=self.direction.dot(w);let e=v.dot(w);let den=c-bv*bv;
        let mut candidates=[0.0,1.0,(e/c).clamp(0.0,1.0),0.0];if den>1e-12{candidates[3]=((e-bv*d)/den).clamp(0.0,1.0);}
        let mut best=(f32::INFINITY,self.origin,a);
        for u in candidates{let q=a+v*u;let p=self.closest_point(q);let delta=p-q;let d=delta.dot(delta);if d<best.0{best=(d,p,q);}}best
    }
    pub fn distance_to_plane(self,p:Plane)->Option<f32>{let d=p.normal.dot(self.direction);let distance=p.distance_to_point(self.origin);if d==0.0{return (distance==0.0).then_some(0.0);}let t= -distance/d;(t>=0.0&&t.is_finite()).then_some(t)}
    pub fn intersects_plane(self,p:Plane)->bool{self.distance_to_plane(p).is_some()}
    pub fn intersects_sphere(self,s:Sphere)->bool{!s.is_empty()&&self.distance_to_point(s.center)<=s.radius}
    pub fn intersects_box(self,b:Box3)->bool{self.intersect_box(b).is_some()}
    pub fn apply_matrix4(&mut self,m:Matrix4)->Result<&mut Self,MathError>{let p=m.transform_point(self.origin)?;let d=m.transform_direction(self.direction).normalized();if d==Vector3::ZERO{return Err(MathError::InvalidParameter);}self.set(p,d);Ok(self)}
}
impl Triangle{
    pub fn set(&mut self,a:Vector3,b:Vector3,c:Vector3)->&mut Self{*self=Self::new(a,b,c);self}
    pub fn from_points_and_indices(points:&[Vector3],a:usize,b:usize,c:usize)->Option<Self>{Some(Self::new(*points.get(a)?,*points.get(b)?,*points.get(c)?))}
    pub fn plane(self)->Result<Plane,MathError>{Plane::from_points(self.a,self.b,self.c)}
    pub fn contains_point(self,p:Vector3)->bool{self.barycentric(p).is_some_and(|b|b.x>=0.0&&b.y>=0.0&&b.z>=0.0)}
    pub fn intersects_box(self,b:Box3)->bool{b.intersects_triangle(self)}
    pub fn is_front_facing(self,direction:Vector3)->bool{self.normal().dot(direction)<0.0}
    pub fn interpolate_vector2(self,p:Vector3,a:Vector2,b:Vector2,c:Vector2)->Option<Vector2>{let w=self.barycentric(p)?;Some(Vector2::new(w.x*a.x+w.y*b.x+w.z*c.x,w.x*a.y+w.y*b.y+w.z*c.y))}
    pub fn closest_point(self,p:Vector3)->Vector3{
        if let Ok(plane)=self.plane(){if let Ok(q)=plane.project_point(p){if self.contains_point(q){return q;}}}
        let candidates=[Line3::new(self.a,self.b),Line3::new(self.b,self.c),Line3::new(self.c,self.a)].map(|l|l.closest_point(p,true));
        candidates.into_iter().min_by(|a,b|a.distance_to(p).total_cmp(&b.distance_to(p))).unwrap_or(self.a)
    }
}
impl Spherical{
    pub fn new(radius:f32,phi:f32,theta:f32)->Self{Self{radius,phi,theta}}
    pub fn set(&mut self,radius:f32,phi:f32,theta:f32)->&mut Self{*self=Self::new(radius,phi,theta);self}
    pub fn make_safe(&mut self)->&mut Self{self.phi=self.phi.clamp(1e-6,std::f32::consts::PI-1e-6);self}
    pub fn set_from_vector3(&mut self,v:Vector3)->&mut Self{*self=Self::from_vector3(v);self}
}
impl Cylindrical{
    pub fn new(radius:f32,theta:f32,y:f32)->Self{Self{radius,theta,y}}
    pub fn set(&mut self,radius:f32,theta:f32,y:f32)->&mut Self{*self=Self::new(radius,theta,y);self}
    pub fn set_from_vector3(&mut self,v:Vector3)->&mut Self{*self=Self::from_vector3(v);self}
}
impl SphericalHarmonics3{
    pub fn new()->Self{Self::default()}
    pub fn set(&mut self,coefficients:[Vector3;9])->&mut Self{self.coefficients=coefficients;self}
    pub fn zero(&mut self)->&mut Self{self.coefficients=[Vector3::ZERO;9];self}
    pub fn add(&mut self,b:Self)->&mut Self{self.add_scaled(b,1.0)}
    pub fn add_scaled(&mut self,b:Self,s:f32)->&mut Self{for(a,b)in self.coefficients.iter_mut().zip(b.coefficients){*a=*a+b*s;}self}
    pub fn scale(&mut self,s:f32)->&mut Self{for a in &mut self.coefficients{*a=*a*s;}self}
    pub fn lerp(&mut self,b:Self,t:f32)->&mut Self{for(a,b)in self.coefficients.iter_mut().zip(b.coefficients){*a=a.lerp(b,t);}self}
    pub fn irradiance_at(self,normal:Vector3)->Vector3{
        let mut out=self;for(i,c)in out.coefficients.iter_mut().enumerate(){*c=*c*if i==0{std::f32::consts::PI}else if i<4{2.0*std::f32::consts::PI/3.0}else{std::f32::consts::PI/4.0};}out.get_at(normal)
    }
}
impl Quaternion{
    pub fn set(&mut self,x:f32,y:f32,z:f32,w:f32)->&mut Self{*self=Self::new(x,y,z,w);self}
    pub fn identity(&mut self)->&mut Self{*self=Self::default();self}
    pub fn length_sq(self)->f32{self.dot(self)}
    pub fn length(self)->f32{self.length_sq().sqrt()}
    pub fn normalize(&mut self)->&mut Self{*self=self.normalized();self}
    pub fn conjugate(&mut self)->&mut Self{*self=self.conjugated();self}
    pub fn invert(&mut self)->Result<&mut Self,MathError>{*self=self.inverted()?;Ok(self)}
}
impl Color{
    pub fn from_rgb(r:f32,g:f32,b:f32,space:ColorSpace)->Self{ColorManagement::convert(Self::linear(r,g,b),space,ColorSpace::LinearSrgb)}
    pub fn set_rgb(&mut self,r:f32,g:f32,b:f32,space:ColorSpace)->&mut Self{*self=Self::from_rgb(r,g,b,space);self}
    pub fn set_hex(&mut self,hex:u32)->&mut Self{*self=Self::hex(hex);self}
    pub fn to_hex(self)->u32{
        let c=ColorManagement::convert(self,ColorSpace::LinearSrgb,ColorSpace::Srgb);
        let [r,g,b]=c.to_array().map(|v|(v.clamp(0.0,1.0)*255.0).round()as u32);r<<16|g<<8|b
    }
    pub fn to_hex_string(self)->String{format!("{:06x}",self.to_hex())}
    pub fn from_hsl(h:f32,s:f32,l:f32,space:ColorSpace)->Result<Self,MathError>{
        if !h.is_finite()||!s.is_finite()||!l.is_finite(){return Err(MathError::InvalidParameter);}
        let h=h.rem_euclid(1.0);let s=s.clamp(0.0,1.0);let l=l.clamp(0.0,1.0);let chroma=(1.0-(2.0*l-1.0).abs())*s;
        let h6=h*6.0;let x=chroma*(1.0-(h6.rem_euclid(2.0)-1.0).abs());
        let [r,g,b]=match h6 as u32{0=>[chroma,x,0.0],1=>[x,chroma,0.0],2=>[0.0,chroma,x],3=>[0.0,x,chroma],4=>[x,0.0,chroma],_=>[chroma,0.0,x]};
        let m=l-chroma*0.5;Ok(Self::from_rgb(r+m,g+m,b+m,space))
    }
    pub fn to_hsl(self,space:ColorSpace)->Result<[f32;3],MathError>{
        let [r,g,b]=ColorManagement::convert(self,ColorSpace::LinearSrgb,space).to_array();
        if [r,g,b].into_iter().any(|v|!(0.0..=1.0).contains(&v)){return Err(MathError::InvalidParameter);}
        let max=r.max(g).max(b);let min=r.min(g).min(b);let d=max-min;let l=(max+min)*0.5;
        if d==0.0{return Ok([0.0,0.0,l]);}let s=d/(1.0-(2.0*l-1.0).abs());let h=if max==r{(g-b)/d}else if max==g{(b-r)/d+2.0}else{(r-g)/d+4.0};Ok([(h/6.0).rem_euclid(1.0),s,l])
    }
    pub fn offset_hsl(&mut self,h:f32,s:f32,l:f32,space:ColorSpace)->Result<&mut Self,MathError>{let [a,b,c]=self.to_hsl(space)?;*self=Self::from_hsl(a+h,b+s,c+l,space)?;Ok(self)}
    pub fn add(&mut self,c:Self)->&mut Self{self.r+=c.r;self.g+=c.g;self.b+=c.b;self}
    pub fn add_scalar(&mut self,s:f32)->&mut Self{self.add(Self::linear(s,s,s))}
    pub fn sub(&mut self,c:Self)->&mut Self{self.r=(self.r-c.r).max(0.0);self.g=(self.g-c.g).max(0.0);self.b=(self.b-c.b).max(0.0);self}
    pub fn multiply(&mut self,c:Self)->&mut Self{self.r*=c.r;self.g*=c.g;self.b*=c.b;self}
    pub fn multiply_scalar(&mut self,s:f32)->&mut Self{self.multiply(Self::linear(s,s,s))}
    pub fn lerp(&mut self,c:Self,t:f32)->&mut Self{self.r=MathUtils::lerp(self.r,c.r,t);self.g=MathUtils::lerp(self.g,c.g,t);self.b=MathUtils::lerp(self.b,c.b,t);self}
}
impl MathUtils{
    pub fn map_linear(x:f32,a1:f32,a2:f32,b1:f32,b2:f32)->Option<f32>{(a1!=a2).then(||b1+(x-a1)*(b2-b1)/(a2-a1))}
    pub fn ping_pong(x:f32,len:f32)->Option<f32>{if !x.is_finite()||!len.is_finite()||len<=0.0{return None;}Some(len-(x.rem_euclid(len*2.0)-len).abs())}
    pub fn floor_power_of_two(x:u32)->Option<u32>{if x==0{None}else{Some(1u32<<(31-x.leading_zeros()))}}
}

impl Matrix2{pub fn transform_vector(self,v:Vector2)->Vector2{let e=self.elements;Vector2::new(e[0]*v.x+e[2]*v.y,e[1]*v.x+e[3]*v.y)}}
impl Matrix3{
    pub fn extract_basis(self)->[Vector3;3]{let e=self.elements;[Vector3::new(e[0],e[1],e[2]),Vector3::new(e[3],e[4],e[5]),Vector3::new(e[6],e[7],e[8])]}
    pub fn transpose_into_array(self)->[f32;9]{self.transposed().to_array()}
    pub fn make_translation(x:f32,y:f32)->Self{Self::from_rows([[1.0,0.0,x],[0.0,1.0,y],[0.0,0.0,1.0]])}
    pub fn make_rotation(theta:f32)->Self{let(s,c)=theta.sin_cos();Self::from_rows([[c,-s,0.0],[s,c,0.0],[0.0,0.0,1.0]])}
    pub fn make_scale(x:f32,y:f32)->Self{Self::from_rows([[x,0.0,0.0],[0.0,y,0.0],[0.0,0.0,1.0]])}
    pub fn translate(&mut self,x:f32,y:f32)->&mut Self{self.premultiply(Self::make_translation(x,y))}
    pub fn rotate(&mut self,theta:f32)->&mut Self{self.premultiply(Self::make_rotation(theta))}
    pub fn scale(&mut self,x:f32,y:f32)->&mut Self{self.premultiply(Self::make_scale(x,y))}
    pub fn set_uv_transform(&mut self,offset:Vector2,repeat:Vector2,rotation:f32,center:Vector2)->&mut Self{
        let(s,c)=rotation.sin_cos();*self=Self::from_rows([
            [repeat.x*c,repeat.x*s,offset.x+center.x-repeat.x*(c*center.x+s*center.y)],
            [-repeat.y*s,repeat.y*c,offset.y+center.y-repeat.y*(-s*center.x+c*center.y)],
            [0.0,0.0,1.0],
        ]);self
    }
}
impl Matrix4{
    pub fn copy_position(&mut self,m:Self)->&mut Self{self.elements[12..15].copy_from_slice(&m.elements[12..15]);self}
    pub fn set_position(&mut self,p:Vector3)->&mut Self{self.elements[12..15].copy_from_slice(&p.to_array());self}
    pub fn set_from_matrix3(&mut self,m:Matrix3)->&mut Self{let e=m.elements;*self=Self::from_array([e[0],e[1],e[2],0.0,e[3],e[4],e[5],0.0,e[6],e[7],e[8],0.0,0.0,0.0,0.0,1.0]);self}
    pub fn extract_basis(self)->[Vector3;3]{let e=self.elements;[Vector3::new(e[0],e[1],e[2]),Vector3::new(e[4],e[5],e[6]),Vector3::new(e[8],e[9],e[10])]}
    pub fn make_basis(x:Vector3,y:Vector3,z:Vector3)->Self{Self::from_array([x.x,x.y,x.z,0.0,y.x,y.y,y.z,0.0,z.x,z.y,z.z,0.0,0.0,0.0,0.0,1.0])}
    pub fn extract_rotation(self)->Result<Self,MathError>{let(_,q,_)=self.decompose()?;Ok(Self::rotation(q))}
    pub fn get_max_scale_on_axis(self)->f32{self.extract_basis().into_iter().map(Vector3::length).fold(0.0,f32::max)}
    pub fn determinant_affine(self)->Result<f32,MathError>{let e=self.elements;if e[3]!=0.0||e[7]!=0.0||e[11]!=0.0||e[15]!=1.0{return Err(MathError::InvalidParameter);}let [a,b,c]=self.extract_basis();Ok(a.dot(b.cross(c)))}
    pub fn make_rotation_x(theta:f32)->Self{let(s,c)=theta.sin_cos();Self::from_rows([[1.0,0.0,0.0,0.0],[0.0,c,-s,0.0],[0.0,s,c,0.0],[0.0,0.0,0.0,1.0]])}
    pub fn make_rotation_y(theta:f32)->Self{let(s,c)=theta.sin_cos();Self::from_rows([[c,0.0,s,0.0],[0.0,1.0,0.0,0.0],[-s,0.0,c,0.0],[0.0,0.0,0.0,1.0]])}
    pub fn make_rotation_z(theta:f32)->Self{let(s,c)=theta.sin_cos();Self::from_rows([[c,-s,0.0,0.0],[s,c,0.0,0.0],[0.0,0.0,1.0,0.0],[0.0,0.0,0.0,1.0]])}
    pub fn make_rotation_axis(axis:Vector3,theta:f32)->Result<Self,MathError>{Ok(Self::rotation(Quaternion::from_axis_angle(axis,theta)?))}
    pub fn make_rotation_from_euler(e:Euler,order:EulerOrder)->Result<Self,MathError>{Ok(Self::rotation(Quaternion::from_euler_order(e,order)?))}
    pub fn make_shear(xy:f32,xz:f32,yx:f32,yz:f32,zx:f32,zy:f32)->Self{Self::from_rows([[1.0,yx,zx,0.0],[xy,1.0,zy,0.0],[xz,yz,1.0,0.0],[0.0,0.0,0.0,1.0]])}
    pub fn apply_scale(&mut self,s:Vector3)->&mut Self{for(c,v)in [s.x,s.y,s.z].into_iter().enumerate(){for row in 0..4{self.elements[c*4+row]*=v;}}self}
}
/// Stores non-XYZ Euler order explicitly, preserving the existing three-field
/// Euler API for consumers that use struct literals or scene default rotations.
#[derive(Clone,Copy,Debug,Default,PartialEq)]
pub struct OrderedEuler{pub angles:Euler,pub order:EulerOrder}
impl OrderedEuler{
    pub fn new(x:f32,y:f32,z:f32,order:EulerOrder)->Self{Self{angles:Euler::new(x,y,z),order}}
    pub fn from_quaternion(q:Quaternion,order:EulerOrder)->Self{Self{angles:Euler::from_quaternion_order(q,order),order}}
    pub fn quaternion(self)->Result<Quaternion,MathError>{Quaternion::from_euler_order(self.angles,self.order)}
    /// Reordering preserves orientation but not revolution counts.
    pub fn reorder(&mut self,order:EulerOrder)->Result<&mut Self,MathError>{*self=Self::from_quaternion(self.quaternion()?,order);Ok(self)}
    pub fn set_from_rotation_matrix(&mut self,m:Matrix4,order:EulerOrder)->Result<&mut Self,MathError>{let (_,q,_)=m.decompose()?;*self=Self::from_quaternion(q,order);Ok(self)}
}

impl Box3{
    pub fn set_from_array(&mut self,values:&[f32])->Result<&mut Self,MathError>{
        if !values.len().is_multiple_of(3)||values.iter().any(|x|!x.is_finite()){return Err(MathError::InvalidParameter);}
        let mut out=Self::default();for &[x,y,z] in values.as_chunks::<3>().0{out.expand_by_point(Vector3::new(x,y,z));}*self=out;Ok(self)
    }
    pub fn set_from_buffer_attribute(&mut self,a:&crate::AttributeData)->Result<&mut Self,MathError>{
        if a.item_size()!=3||a.count()>8_000_000{return Err(MathError::InvalidParameter);}
        let mut out=Self::default();
        for i in 0..a.count(){let get=|c|a.get_component(i,c).map(|x|x as f32).map_err(|_|MathError::InvalidParameter);let p=Vector3::new(get(0)?,get(1)?,get(2)?);if !p.is_finite(){return Err(MathError::InvalidParameter);}out.expand_by_point(p);}*self=out;Ok(self)
    }
    pub fn set_from_scene(&mut self,scene:&crate::Scene,precise:bool)->Result<&mut Self,MathError>{*self=scene.bounding_box(precise,false)?;Ok(self)}
    pub fn expand_by_object(&mut self,scene:&crate::Scene,path:&crate::NodePath,precise:bool)->Result<&mut Self,MathError>{let b=scene.bounding_box_at(path,precise,false)?;self.union(b);Ok(self)}
}
impl Line3{
    /// Closest segment/segment pair. Covers endpoints and parallel lines
    /// without dividing by a near-zero denominator.
    pub fn distance_sq_to_line3(self,b:Self)->(f32,Vector3,Vector3){
        let u=self.delta();let v=b.delta();let w=self.start-b.start;
        let aa=u.dot(u);let bb=u.dot(v);let cc=v.dot(v);let dd=u.dot(w);let ee=v.dot(w);let den=aa*cc-bb*bb;
        let mut pairs=[(0.0,0.0);5];
        pairs[0]=(0.0,if cc>0.0{(ee/cc).clamp(0.0,1.0)}else{0.0});pairs[1]=(1.0,if cc>0.0{((ee+bb)/cc).clamp(0.0,1.0)}else{0.0});
        pairs[2]=(if aa>0.0{(-dd/aa).clamp(0.0,1.0)}else{0.0},0.0);pairs[3]=(if aa>0.0{((bb-dd)/aa).clamp(0.0,1.0)}else{0.0},1.0);
        if den>1e-12{let x=(bb*ee-cc*dd)/den;let y=(aa*ee-bb*dd)/den;if (0.0..=1.0).contains(&x)&&(0.0..=1.0).contains(&y){pairs[4]=(x,y);}}
        let mut best=(f32::INFINITY,self.start,b.start);for (x,y) in pairs{let a=self.at(x);let b=b.at(y);let delta=a-b;let d=delta.dot(delta);if d<best.0{best=(d,a,b);}}best
    }
}
impl Plane{
    pub fn set_components(&mut self,x:f32,y:f32,z:f32,w:f32)->&mut Self{self.set(Vector3::new(x,y,z),w)}
    pub fn set_from_normal_and_coplanar_point(&mut self,normal:Vector3,point:Vector3)->&mut Self{*self=Self::from_normal_and_coplanar_point(normal,point);self}
    pub fn set_from_coplanar_points(&mut self,a:Vector3,b:Vector3,c:Vector3)->Result<&mut Self,MathError>{*self=Self::from_points(a,b,c)?;Ok(self)}
}
impl Quaternion{
    pub fn multiply_quaternions(&mut self,a:Self,b:Self)->&mut Self{*self=a.multiplied(b);self}
    pub fn slerp_quaternions(&mut self,a:Self,b:Self,t:f32)->&mut Self{*self=a.slerp(b,t);self}
    pub fn from_array(a:[f32;4])->Self{Self::new(a[0],a[1],a[2],a[3])}
    pub fn random_with(random:&mut crate::SeededRandom)->Self{
        // Uniform unit sphere S³ via three independent uniform values.
        let u=random.next_f32();let a=std::f32::consts::TAU*random.next_f32();let b=std::f32::consts::TAU*random.next_f32();
        let (sa,ca)=a.sin_cos();let(sb,cb)=b.sin_cos();let x=(1.0-u).sqrt();let y=u.sqrt();Self::new(x*sa,x*ca,y*sb,y*cb)
    }
}
impl SphericalHarmonics3{
    pub fn basis_at(n:Vector3)->[f32;9]{let[x,y,z]=n.to_array();[0.282095,0.488603*y,0.488603*z,0.488603*x,1.092548*x*y,1.092548*y*z,0.315392*(3.0*z*z-1.0),1.092548*x*z,0.546274*(x*x-y*y)]}
    pub fn to_array(self)->[f32;27]{std::array::from_fn(|i|self.coefficients[i/3].to_array()[i%3])}
    pub fn from_array(a:[f32;27])->Self{Self{coefficients:std::array::from_fn(|i|Vector3::new(a[i*3],a[i*3+1],a[i*3+2]))}}
}
