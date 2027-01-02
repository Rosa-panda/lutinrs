//! Caller-owned scalar volume data, adapting the index and identity-axis slice
//! contracts in r188 examples/jsm/misc/Volume.js and VolumeSlice.js.
//! No file loader, external I/O, arbitrary RAS transforms, DOM or renderer.
use crate::MathError;

const MAX_VOXELS:usize=16_777_216;
mod sealed{
    pub trait Sealed{}
    impl Sealed for u8{} impl Sealed for i8{}
    impl Sealed for u16{} impl Sealed for i16{}
    impl Sealed for u32{} impl Sealed for i32{}
    impl Sealed for f32{} impl Sealed for f64{}
}
/// The ordinary r188 typed-array scalar families represented as native types.
/// Floating values may contain NaN/infinity, which remain authored data.
pub trait VolumeScalar:sealed::Sealed+Copy+PartialOrd{}
impl VolumeScalar for u8{} impl VolumeScalar for i8{}
impl VolumeScalar for u16{} impl VolumeScalar for i16{}
impl VolumeScalar for u32{} impl VolumeScalar for i32{}
impl VolumeScalar for f32{} impl VolumeScalar for f64{}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum VolumeAxis{X,Y,Z}
#[derive(Clone,Debug,PartialEq)]
pub struct Volume<T:VolumeScalar>{
    dimensions:[usize;3],
    data:Vec<T>,
    spacing:[f64;3],
}
fn count(dimensions:[usize;3])->Result<usize,MathError>{
    if dimensions.contains(&0){return Err(MathError::InvalidParameter);}
    dimensions.into_iter().try_fold(1usize,|n,v|n.checked_mul(v).filter(|&x|x<=MAX_VOXELS))
        .ok_or(MathError::InvalidParameter)
}
impl<T:VolumeScalar> Volume<T>{
    /// X-fastest IJK layout: k * xLength * yLength + j * xLength + i.
    /// Length is exact; the caller supplies already decoded scalar storage.
    pub fn new(dimensions:[usize;3],data:Vec<T>)->Result<Self,MathError>{
        if data.len()!=count(dimensions)?{return Err(MathError::InvalidParameter);}
        Ok(Self{dimensions,data,spacing:[1.0;3]})
    }
    pub fn dimensions(&self)->[usize;3]{self.dimensions}
    pub fn data(&self)->&[T]{&self.data}
    pub fn data_mut(&mut self)->&mut[T]{&mut self.data}
    pub fn into_data(self)->Vec<T>{self.data}
    pub fn spacing(&self)->[f64;3]{self.spacing}
    /// Physical native-axis extent, in caller-selected units.
    pub fn set_spacing(&mut self,spacing:[f64;3])->Result<&mut Self,MathError>{
        for (axis,v) in spacing.into_iter().enumerate(){
            if !v.is_finite()||v<=0.0||!(v*self.dimensions[axis] as f64).is_finite(){
                return Err(MathError::InvalidParameter);
            }
        }
        self.spacing=spacing;Ok(self)
    }
    pub fn access(&self,i:usize,j:usize,k:usize)->Option<usize>{
        let [nx,ny,nz]=self.dimensions;
        if i>=nx||j>=ny||k>=nz{return None;}
        Some((k*ny+j)*nx+i)
    }
    #[doc(alias="reverseAccess")]
    pub fn reverse_access(&self,index:usize)->Option<[usize;3]>{
        if index>=self.data.len(){return None;}
        let [nx,ny,_]=self.dimensions;
        Some([index%nx,(index/nx)%ny,index/(nx*ny)])
    }
    #[doc(alias="getData")]
    pub fn get_data(&self,i:usize,j:usize,k:usize)->Option<T>{
        self.access(i,j,k).map(|index|self.data[index])
    }
    pub fn set_data(&mut self,i:usize,j:usize,k:usize,value:T)->Result<&mut Self,MathError>{
        let index=self.access(i,j,k).ok_or(MathError::InvalidParameter)?;
        self.data[index]=value;Ok(self)
    }
    /// Sequential in-place native mapping. As in r188, the slice supplied to
    /// the callback reflects earlier replacements in this invocation. The
    /// callback owns conversion into T, not an implicit JS typed-array cast.
    pub fn map(&mut self,mut f:impl FnMut(T,usize,&[T])->T)->&mut Self{
        for i in 0..self.data.len(){
            let next=f(self.data[i],i,&self.data);
            self.data[i]=next;
        }
        self
    }
    /// Skip floating NaNs as r188 does; retain infinities. All-NaN volumes
    /// have no ordered min/max pair (None, rather than +/-Infinity sentinels).
    #[doc(alias="computeMinMax")]
    pub fn compute_min_max(&self)->Option<(T,T)>{
        let mut values=self.data.iter().copied().filter(|v|v.partial_cmp(v).is_some());
        let first=values.next()?;
        let mut min=first;let mut max=first;
        for v in values{
            if v<min{min=v;}
            if v>max{max=v;}
        }
        Some((min,max))
    }
    /// Native-axis subset of extractPerpendicularPlane for identity IJK
    /// orientation. No arbitrary RAS/oblique resampling is performed.
    /// Pixel order matches r188 identity matrix directions:
    /// X: -Z/-Y, Y: +X/+Z, Z: +X/-Y.
    #[doc(alias="extractSlice")]
    pub fn extract_slice(&self,axis:VolumeAxis,index:usize)->Result<VolumeSlice<'_,T>,MathError>{
        let [width,height,normal]=match axis{
            VolumeAxis::X=>[2,1,0],VolumeAxis::Y=>[0,2,1],VolumeAxis::Z=>[0,1,2],
        };
        if index>=self.dimensions[normal]{return Err(MathError::InvalidParameter);}
        Ok(VolumeSlice{volume:self,axis,index,width:self.dimensions[width],height:self.dimensions[height],
            spacing:[self.spacing[width],self.spacing[height]]})
    }
}
/// Borrowed 2D native-axis slice; no texture allocation or stale cached pixels.
#[derive(Clone,Copy,Debug)]
pub struct VolumeSlice<'a,T:VolumeScalar>{
    volume:&'a Volume<T>,
    axis:VolumeAxis,
    index:usize,
    width:usize,
    height:usize,
    spacing:[f64;2],
}
impl<T:VolumeScalar> VolumeSlice<'_,T>{
    pub fn axis(&self)->VolumeAxis{self.axis}
    pub fn index(&self)->usize{self.index}
    pub fn dimensions(&self)->[usize;2]{[self.width,self.height]}
    pub fn spacing(&self)->[f64;2]{self.spacing}
    pub fn extent(&self)->[f64;2]{[self.spacing[0]*self.width as f64,self.spacing[1]*self.height as f64]}
    /// r188 identity-axis sliceAccess orientation, with checked coordinates.
    pub fn data_index(&self,u:usize,v:usize)->Option<usize>{
        if u>=self.width||v>=self.height{return None;}
        let [_,ny,nz]=self.volume.dimensions;
        let [i,j,k]=match self.axis{
            VolumeAxis::X=>[self.index,ny-1-v,nz-1-u],
            VolumeAxis::Y=>[u,self.index,v],
            VolumeAxis::Z=>[u,ny-1-v,self.index],
        };
        self.volume.access(i,j,k)
    }
    pub fn get_data(&self,u:usize,v:usize)->Option<T>{
        self.data_index(u,v).map(|index|self.volume.data[index])
    }
    /// Copy only this slice in display row-major order; callers may instead
    /// use get_data/data_index without allocating.
    pub fn to_vec(&self)->Result<Vec<T>,MathError>{
        let mut out=Vec::new();
        out.try_reserve_exact(self.width*self.height).map_err(|_|MathError::InvalidParameter)?;
        for v in 0..self.height{
            for u in 0..self.width{
                out.push(self.get_data(u,v).ok_or(MathError::InvalidParameter)?);
            }
        }
        Ok(out)
    }
}
