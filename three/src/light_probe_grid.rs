//! Authored CPU light-probe coefficient grid, based on the static dimensions,
//! cell-center coordinates and traversal order of Three.js r188
//! examples/jsm/lighting/LightProbeGrid.js and LightProbeGridNode.js.
//! Baking, sampling the GPU atlas, normal bias, overlap priority and renderer
//! integration are not implemented here.
use crate::{Box3,MathError,SphericalHarmonics3,Vector3};

const MAX_PROBES:usize=131_072;

/// Caller-authored order-2 SH volume. Coefficients are ordinary radiance SH,
/// not preconvolved irradiance. Position is the world-space grid center.
/// The native vector of coefficients is X-fastest, then Z, then Y (r188
/// inclusive ranged bake order), independent of any texture layout.
#[derive(Clone,Debug,PartialEq)]
pub struct LightProbeGrid{
    position:Vector3,
    size:Vector3,
    resolution:[usize;3],
    bounds:Box3,
    probes:Vec<SphericalHarmonics3>,
}
fn valid_sh(sh:&SphericalHarmonics3)->bool{
    sh.coefficients.iter().all(|v|v.is_finite())
}
fn vec3(a:[f64;3])->Result<Vector3,MathError>{
    let v=Vector3::new(a[0] as f32,a[1] as f32,a[2] as f32);
    if !v.is_finite(){return Err(MathError::NonFinite);}
    Ok(v)
}
fn bounding_box(position:Vector3,size:Vector3)->Result<Box3,MathError>{
    if !position.is_finite()||!size.is_finite(){return Err(MathError::NonFinite);}
    let p=position.to_array().map(f64::from);
    let s=size.to_array().map(f64::from);
    if s.iter().any(|&v|v<=0.0){return Err(MathError::InvalidParameter);}
    let min=vec3(std::array::from_fn(|i|p[i]-s[i]*0.5))?;
    let max=vec3(std::array::from_fn(|i|p[i]+s[i]*0.5))?;
    if (0..3).any(|i|min.to_array()[i]>=max.to_array()[i]){return Err(MathError::InvalidParameter);}
    Ok(Box3::new(min,max))
}
fn checked_count(res:[usize;3])->Result<usize,MathError>{
    if res.contains(&0){return Err(MathError::InvalidParameter);}
    res.into_iter().try_fold(1usize,|n,v|n.checked_mul(v).filter(|&x|x<=MAX_PROBES))
        .ok_or(MathError::InvalidParameter)
}
impl LightProbeGrid{
    /// r188 omitted probe resolution is max(1, round(size)) along each axis.
    /// Use explicit resolution if authoring a different density.
    pub fn new(size:Vector3,resolution:Option<[usize;3]>)->Result<Self,MathError>{
        let position=Vector3::ZERO;
        let bounds=bounding_box(position,size)?;
        let res=match resolution{
            Some(res)=>res,
            None=>{
                let rounded=size.to_array().map(|v|v.round().max(1.0));
                if rounded.iter().any(|&v|v>MAX_PROBES as f32){return Err(MathError::InvalidParameter);}
                rounded.map(|v|v as usize)
            }
        };
        let count=checked_count(res)?;
        let mut probes=Vec::new();
        probes.try_reserve_exact(count).map_err(|_|MathError::InvalidParameter)?;
        probes.resize(count,SphericalHarmonics3::default());
        Ok(Self{position,size,resolution:res,bounds,probes})
    }
    pub fn position(&self)->Vector3{self.position}
    pub fn size(&self)->Vector3{self.size}
    pub fn resolution(&self)->[usize;3]{self.resolution}
    pub fn bounding_box(&self)->Box3{self.bounds}
    pub fn probes(&self)->&[SphericalHarmonics3]{&self.probes}
    /// Bounds update is transactional and does not alter authored values.
    pub fn set_position(&mut self,position:Vector3)->Result<&mut Self,MathError>{
        let bounds=bounding_box(position,self.size)?;
        self.position=position;self.bounds=bounds;Ok(self)
    }
    pub fn set_size(&mut self,size:Vector3)->Result<&mut Self,MathError>{
        let bounds=bounding_box(self.position,size)?;
        self.size=size;self.bounds=bounds;Ok(self)
    }
    /// Cell-center positions: center - half extent + (index+0.5)*spacing.
    #[doc(alias="getProbePosition")]
    pub fn get_probe_position(&self,x:usize,y:usize,z:usize)->Result<Vector3,MathError>{
        let coord=[x,y,z];self.index_of(coord)?;
        let s=self.size.to_array().map(f64::from);
        let p=self.position.to_array().map(f64::from);
        vec3(std::array::from_fn(|i|p[i]-s[i]*0.5+(coord[i] as f64+0.5)*s[i]/self.resolution[i] as f64))
    }
    pub fn index_of(&self,coord:[usize;3])->Result<usize,MathError>{
        let [x,y,z]=coord;let [nx,ny,nz]=self.resolution;
        if x>=nx||y>=ny||z>=nz{return Err(MathError::InvalidParameter);}
        // Product already bounded at construction, so index arithmetic fits.
        Ok((y*nz+z)*nx+x)
    }
    pub fn coordinates_of(&self,index:usize)->Result<[usize;3],MathError>{
        if index>=self.probes.len(){return Err(MathError::InvalidParameter);}
        let [nx,_,nz]=self.resolution;
        Ok([index%nx,index/(nx*nz),(index/nx)%nz])
    }
    pub fn get_probe(&self,coord:[usize;3])->Result<&SphericalHarmonics3,MathError>{
        Ok(&self.probes[self.index_of(coord)?])
    }
    pub fn set_probe(&mut self,coord:[usize;3],value:SphericalHarmonics3)->Result<&mut Self,MathError>{
        let index=self.index_of(coord)?;
        self.set_probe_range(index,std::slice::from_ref(&value))
    }
    /// Replace a contiguous range in the documented native order.
    /// Validation occurs before any write (including all 27 components).
    pub fn set_probe_range(&mut self,start:usize,values:&[SphericalHarmonics3])->Result<&mut Self,MathError>{
        let end=start.checked_add(values.len()).filter(|&n|n<=self.probes.len()).ok_or(MathError::InvalidParameter)?;
        if values.iter().any(|sh|!valid_sh(sh)){return Err(MathError::NonFinite);}
        self.probes[start..end].copy_from_slice(values);Ok(self)
    }
    /// Trilinear interpolation of authored radiance SH at world position.
    /// Coordinates are clamped to the centers of edge cells, analogous to
    /// cell-center texture sampling. No renderer normal bias or lighting.
    pub fn sample_clamped(&self,position:Vector3)->Result<SphericalHarmonics3,MathError>{
        if !position.is_finite(){return Err(MathError::NonFinite);}
        let p=position.to_array().map(f64::from);
        let c=self.position.to_array().map(f64::from);
        let s=self.size.to_array().map(f64::from);
        let q: [f64;3]=std::array::from_fn(|i|
            ((p[i]-(c[i]-s[i]*0.5))/s[i]*self.resolution[i] as f64-0.5)
                .clamp(0.0,(self.resolution[i]-1) as f64));
        let lo=q.map(|v|v.floor() as usize);
        let hi:[usize;3]=std::array::from_fn(|i|(lo[i]+1).min(self.resolution[i]-1));
        let t:[f64;3]=std::array::from_fn(|i|q[i]-lo[i] as f64);
        let mut sum=[[0.0f64;3];9];
        for iz in 0..2{
            for iy in 0..2{
                for ix in 0..2{
                    let select=[ix,iy,iz];
                    let coord=std::array::from_fn(|i|if select[i]==0{lo[i]}else{hi[i]});
                    let weight=(0..3).map(|i|if select[i]==0{1.0-t[i]}else{t[i]}).product::<f64>();
                    if weight==0.0{continue;}
                    let sh=self.get_probe(coord)?;
                    for (out,coeff) in sum.iter_mut().zip(sh.coefficients){
                        for (dst,input) in out.iter_mut().zip(coeff.to_array()){*dst+=weight*f64::from(input);}
                    }
                }
            }
        }
        let mut coefficients=[Vector3::ZERO;9];
        for (out,v) in coefficients.iter_mut().zip(sum){*out=vec3(v)?;}
        Ok(SphericalHarmonics3{coefficients})
    }
    /// Strict volume query: outside the current world bounds gives None.
    pub fn sample(&self,position:Vector3)->Result<Option<SphericalHarmonics3>,MathError>{
        if !position.is_finite(){return Err(MathError::NonFinite);}
        if !self.bounds.contains_point(position){return Ok(None);}
        self.sample_clamped(position).map(Some)
    }
}
