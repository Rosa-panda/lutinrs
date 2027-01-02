//! Static space-filling curve point lists, in Three.js r188 GeometryUtils
//! order. Source reference: examples/jsm/utils/GeometryUtils.js,
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391 (MIT).
//! No scene mutation, geometry stitching, animation, or renderer dependency.
//!
//! Copyright © 2010-2026 three.js authors.
//! Permission is hereby granted, free of charge, to any person obtaining a
//! copy of this software and associated documentation files (the "Software"),
//! to deal in the Software without restriction, including without limitation
//! the rights to use, copy, modify, merge, publish, distribute, sublicense,
//! and/or sell copies of the Software, and to permit persons to whom the
//! Software is furnished to do so, subject to the following conditions:
//! The above copyright notice and this permission notice shall be included in
//! all copies or substantial portions of the Software.
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL
//! THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
//! FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
//! DEALINGS IN THE SOFTWARE.
use crate::{MathError,Vector3};

const MAX_POINTS:usize=1_048_576;
type Point=[f64;3];
fn valid_order<const N:usize>(order:[usize;N])->bool{
    let mut seen=[false;N];
    for i in order{
        if i>=N||seen[i]{return false;}
        seen[i]=true;
    }
    true
}
fn point_count<const N:usize>(iterations:u32)->Result<usize,MathError>{
    N.checked_pow(iterations.checked_add(1).ok_or(MathError::InvalidParameter)?)
        .filter(|&n|n<=MAX_POINTS).ok_or(MathError::InvalidParameter)
}
fn point(p:Point)->Result<Vector3,MathError>{
    let v=Vector3::new(p[0] as f32,p[1] as f32,p[2] as f32);
    if !v.is_finite(){return Err(MathError::NonFinite);}
    Ok(v)
}
fn hilbert<const N:usize>(center:Point,size:f64,iterations:u32,order:[usize;N],
    corners:[[i8;3];N],turns:[[usize;N];N],out:&mut Vec<Vector3>)->Result<(),MathError>{
    let half=size*0.5;
    let base=corners.map(|d|[
        center[0]+f64::from(d[0])*half,
        center[1]+f64::from(d[1])*half,
        center[2]+f64::from(d[2])*half,
    ]);
    for (i,index) in order.into_iter().enumerate(){
        if iterations==0{
            out.push(point(base[index])?);
        }else{
            let rotated=turns[i].map(|slot|order[slot]);
            hilbert(base[index],half,iterations-1,rotated,corners,turns,out)?;
        }
    }
    Ok(())
}
fn hilbert_points<const N:usize>(center:Vector3,size:f32,iterations:u32,order:[usize;N],
    corners:[[i8;3];N],turns:[[usize;N];N])->Result<Vec<Vector3>,MathError>{
    if !center.is_finite()||!size.is_finite(){return Err(MathError::NonFinite);}
    if size<0.0||!valid_order(order){return Err(MathError::InvalidParameter);}
    let count=point_count::<N>(iterations)?;
    let mut out=Vec::new();
    out.try_reserve_exact(count).map_err(|_|MathError::InvalidParameter)?;
    hilbert(center.to_array().map(f64::from),f64::from(size),iterations,order,corners,turns,&mut out)?;
    Ok(out)
}

/// Native point-list equivalent of the ordinary r188 GeometryUtils addon.
/// Iterations count recursive subdivisions: zero emits the base corners.
pub struct GeometryUtils;
impl GeometryUtils{
    #[doc(alias="hilbert2D")]
    pub fn hilbert_2d(center:Vector3,size:f32,iterations:u32)->Result<Vec<Vector3>,MathError>{
        Self::hilbert_2d_with_order(center,size,iterations,[0,1,2,3])
    }
    /// XZ-plane path at center.y. Order must be a permutation of 0..4.
    pub fn hilbert_2d_with_order(center:Vector3,size:f32,iterations:u32,order:[usize;4])->Result<Vec<Vector3>,MathError>{
        const CORNERS:[[i8;3];4]=[[-1,0,-1],[-1,0,1],[1,0,1],[1,0,-1]];
        const TURNS:[[usize;4];4]=[[0,3,2,1],[0,1,2,3],[0,1,2,3],[2,1,0,3]];
        hilbert_points(center,size,iterations,order,CORNERS,TURNS)
    }
    #[doc(alias="hilbert3D")]
    pub fn hilbert_3d(center:Vector3,size:f32,iterations:u32)->Result<Vec<Vector3>,MathError>{
        Self::hilbert_3d_with_order(center,size,iterations,[0,1,2,3,4,5,6,7])
    }
    /// 3D path using the r188 cube corner numbering and recursive orientations.
    pub fn hilbert_3d_with_order(center:Vector3,size:f32,iterations:u32,order:[usize;8])->Result<Vec<Vector3>,MathError>{
        const CORNERS:[[i8;3];8]=[[-1,1,-1],[-1,1,1],[-1,-1,1],[-1,-1,-1],[1,-1,-1],[1,-1,1],[1,1,1],[1,1,-1]];
        const TURNS:[[usize;8];8]=[
            [0,3,4,7,6,5,2,1],[0,7,6,1,2,5,4,3],[0,7,6,1,2,5,4,3],
            [2,3,0,1,6,7,4,5],[2,3,0,1,6,7,4,5],[4,3,2,5,6,1,0,7],
            [4,3,2,5,6,1,0,7],[6,5,2,1,0,3,4,7],
        ];
        hilbert_points(center,size,iterations,order,CORNERS,TURNS)
    }
    /// Four L-system iterations as in r188 gosper(); native Vec<Vector3>
    /// instead of a flat array of triples. '+' turns toward negative Y.
    pub fn gosper(size:f32)->Result<Vec<Vector3>,MathError>{
        if !size.is_finite(){return Err(MathError::NonFinite);}
        let mut symbols=vec![b'A'];
        for _ in 0..4{
            let mut next=Vec::with_capacity(symbols.len()*20);
            for symbol in symbols{
                match symbol{
                    b'A'=>next.extend_from_slice(b"A+BF++BF-FA--FAFA-BF+"),
                    b'B'=>next.extend_from_slice(b"-FA+BFBF++BF+FA--FA-B"),
                    _=>next.push(symbol),
                }
            }
            symbols=next;
        }
        let mut out=Vec::with_capacity(symbols.iter().filter(|&&s|s==b'F').count()+1);
        let (mut x,mut y,mut angle)=(0.0f64,0.0f64,0.0f64);
        let size=f64::from(size);
        out.push(Vector3::ZERO);
        for s in symbols{
            match s{
                b'+'=>angle+=std::f64::consts::PI/3.0,
                b'-'=>angle-=std::f64::consts::PI/3.0,
                b'F'=>{
                    x+=size*angle.cos();
                    y-=size*angle.sin();
                    out.push(point([x,y,0.0])?);
                }
                _=>{}
            }
        }
        Ok(out)
    }
}
