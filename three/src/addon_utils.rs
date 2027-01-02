//! Ordinary static r188 addons: SortUtils.js, math/Halton.js and
//! geometries/BoxLineGeometry.js. No GPU or renderer dependency.
use crate::{GeometryError,LineGeometry,MathError,Vector3};

const MAX_SORT:usize=4_000_000;
pub struct SortUtils;
impl SortUtils{
    /// Stable unsigned 32-bit radix order, using four byte-wise LSD passes
    /// rather than r188's recursive hybrid MSD implementation. Equal keys
    /// keep original order both ascending and descending. Result maps new
    /// indices to old. All scratch is local and reentrant.
    #[doc(alias="radixSort")]
    pub fn radix_order(keys:&[u32],reversed:bool)->Result<Vec<usize>,MathError>{
        if keys.len()>MAX_SORT{return Err(MathError::InvalidParameter);}
        let n=keys.len();let mut order:Vec<usize>=(0..n).collect();
        let key=|i:usize|if reversed{!keys[i]}else{keys[i]};
        if n<=32{order.sort_by_key(|&i|key(i));return Ok(order);}
        let mut scratch=vec![0usize;n];
        for shift in [0,8,16,24]{
            let digit=|i:usize|((key(i)>>shift)&255)as usize;
            let mut offsets=[0usize;256];for &i in &order{offsets[digit(i)]+=1;}
            let(mut total,mut active)=(0usize,0usize);
            for count in &mut offsets{let size=*count;active+=usize::from(size!=0);*count=total;total+=size;}
            if active<=1{continue;}
            for &i in &order{let d=digit(i);scratch[offsets[d]]=i;offsets[d]+=1;}
            std::mem::swap(&mut order,&mut scratch);
        }
        Ok(order)
    }
    /// Apply a stable keyed sort to arbitrary owned elements, without cloning
    /// the elements or using raw pointers. Each key is computed once.
    pub fn radix_sort_by_key<T>(values:&mut[T],reversed:bool,mut key:impl FnMut(&T)->u32)->Result<(),MathError>{
        if values.len()>MAX_SORT{return Err(MathError::InvalidParameter);}
        let keys:Vec<u32>=values.iter().map(&mut key).collect();
        let order=Self::radix_order(&keys,reversed)?;
        let mut destination=vec![0usize;order.len()];
        for(new,old)in order.into_iter().enumerate(){destination[old]=new;}
        for i in 0..destination.len(){
            while destination[i]!=i{
                let j=destination[i];values.swap(i,j);destination.swap(i,j);
            }
        }Ok(())
    }
    pub fn radix_sort(values:&mut[u32],reversed:bool)->Result<(),MathError>{
        Self::radix_sort_by_key(values,reversed,|v|*v)
    }
}

/// Radical inverse of an unsigned index in an integer base >= 2. For a
/// low-discrepancy Halton sequence use distinct prime bases. Index zero is
/// available as the origin; halton_sequence starts at index one as in r188.
pub fn halton(mut index:u64,base:u32)->Result<f64,MathError>{
    if base<2{return Err(MathError::InvalidParameter);}
    let b=u64::from(base);let mut fraction=1.0;let mut result=0.0;
    while index>0{
        fraction/=f64::from(base);result+=fraction*(index%b)as f64;index/=b;
    }
    Ok(result.min(1.0_f64.next_down()))
}
#[doc(alias="haltonSequence")]
pub fn halton_sequence(base_x:u32,base_y:u32,length:usize)->Result<Vec<[f64;2]>,MathError>{
    if base_x<2||base_y<2||length>1_000_000{return Err(MathError::InvalidParameter);}
    (1..=length).map(|i|Ok([halton(i as u64,base_x)?,halton(i as u64,base_y)?])).collect()
}

/// Segmented box cage, with r188's independent edge-pair ordering. The
/// legacy LineGeometry requires explicit sequential line indices; there is
/// no vertex deduplication or triangle generation.
#[derive(Clone,Debug,PartialEq)]
pub struct BoxLineGeometry{pub geometry:LineGeometry}
impl BoxLineGeometry{
    pub fn new(width:f32,height:f32,depth:f32,width_segments:u32,height_segments:u32,depth_segments:u32)->Result<Self,GeometryError>{
        if [width,height,depth].into_iter().any(|v|!v.is_finite()||v<=0.0)||
            [width_segments,height_segments,depth_segments].contains(&0){return Err(GeometryError::InvalidParameter);}
        let loops=u64::from(width_segments)+u64::from(height_segments)+u64::from(depth_segments)+3;
        let count=loops.checked_mul(8).filter(|&n|n<=2_000_000).ok_or(GeometryError::TooManyVertices)?as usize;
        let (hw,hh,hd)=(f64::from(width)/2.0,f64::from(height)/2.0,f64::from(depth)/2.0);
        let mut positions=Vec::with_capacity(count);
        let mut rectangle=|corners:[[f64;3];4]|{
            for i in 0..4{
                for corner in [corners[i],corners[(i+1)%4]]{
                    positions.push(Vector3::new(corner[0]as f32,corner[1]as f32,corner[2]as f32));
                }
            }
        };
        let mut x=-hw;let dx=f64::from(width)/f64::from(width_segments);
        for _ in 0..=width_segments{rectangle([[x,-hh,-hd],[x,hh,-hd],[x,hh,hd],[x,-hh,hd]]);x+=dx;}
        let mut y=-hh;let dy=f64::from(height)/f64::from(height_segments);
        for _ in 0..=height_segments{rectangle([[-hw,y,-hd],[hw,y,-hd],[hw,y,hd],[-hw,y,hd]]);y+=dy;}
        let mut z=-hd;let dz=f64::from(depth)/f64::from(depth_segments);
        for _ in 0..=depth_segments{rectangle([[-hw,-hh,z],[-hw,hh,z],[hw,hh,z],[hw,-hh,z]]);z+=dz;}
        let geometry=LineGeometry{positions,indices:(0..count as u32).collect()};geometry.validate()?;
        Ok(Self{geometry})
    }
    pub fn into_geometry(self)->LineGeometry{self.geometry}
}
impl Default for BoxLineGeometry{
    fn default()->Self{Self::new(1.0,1.0,1.0,1,1,1).expect("valid unit cage")}
}
