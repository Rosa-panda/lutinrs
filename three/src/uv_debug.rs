//! Native static presentation records for Three.js r188 UVsDebug addon.
//! Source reference: ef8cc6431ec0caea30aa9326dcf5d55d83f77391,
//! examples/jsm/utils/UVsDebug.js. No DOM, canvas, fonts or rasterization.
use crate::{AttributeError,BufferGeometryData,Vector2};

const MAX_FACES:usize=250_000;
const MAX_SIZE:u32=16_384;

/// Text content is structured so callers can draw using their own font system.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum UvDebugLabelKind{
    Face{index:usize},
    Corner{corner:u8,vertex:u32},
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct UvDebugLabel{
    pub kind:UvDebugLabelKind,
    /// Pixel-space anchor, top-left origin, corresponding to r188 fillText.
    pub anchor:Vector2,
    /// Additional horizontal wrapped label when source u > 0.95.
    /// Contour edges themselves are not wrapped, matching UVsDebug.
    pub wrapped_anchor:Option<Vector2>,
}
impl UvDebugLabel{
    /// r188 marks the corner ordinal with 'a', 'b' or 'c'.
    pub fn text(self)->String{
        match self.kind{
            UvDebugLabelKind::Face{index}=>index.to_string(),
            UvDebugLabelKind::Corner{corner,vertex}=>{
                let prefix=match corner{0=>'a',1=>'b',2=>'c',_=>'?'};format!("{prefix}{vertex}")
            }
        }
    }
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct UvDebugFace{
    pub vertices:[u32;3],
    /// Closed triangle contour, pixel coordinates (draw 0->1->2->0).
    pub contour:[Vector2;3],
    /// Face index followed by a/b/c vertex labels.
    pub labels:[UvDebugLabel;4],
}
#[derive(Clone,Debug,PartialEq)]
pub struct UvDebugLayout{
    pub size:u32,
    pub faces:Vec<UvDebugFace>,
}
pub struct UVsDebug;
fn vector(x:f64,y:f64)->Result<Vector2,AttributeError>{
    let v=Vector2::new(x as f32,y as f32);
    if !v.is_finite(){return Err(AttributeError::InvalidValue);}
    Ok(v)
}
fn label(kind:UvDebugLabelKind,uv:[f64;2],size:f64)->Result<UvDebugLabel,AttributeError>{
    let [u,v]=uv;
    let y=(1.0-v)*size;
    let anchor=vector(u*size,y)?;
    let wrapped_anchor=if u>0.95{Some(vector((u%1.0)*size,y)?)}else{None};
    Ok(UvDebugLabel{kind,anchor,wrapped_anchor})
}
impl UVsDebug{
    /// Convert every triangle in index order (or consecutive UV triples)
    /// to debug contours and text anchors. As in r188, this inspects the
    /// complete UV stream, independent of groups, draw range and positions.
    /// The result does not clip coordinates outside the canvas; the caller
    /// chooses the presentation viewport. Invalid UV rows/indices fail.
    pub fn layout(geometry:&BufferGeometryData,size:u32)->Result<UvDebugLayout,AttributeError>{
        if !(2..=MAX_SIZE).contains(&size){return Err(AttributeError::InvalidLayout);}
        let uv=geometry.get_attribute("uv").ok_or(AttributeError::InvalidLayout)?;
        if uv.item_size()<2{return Err(AttributeError::InvalidLayout);}
        let index=geometry.get_index();
        let count=index.map_or(uv.count(),<[u32]>::len);
        if !count.is_multiple_of(3){return Err(AttributeError::CountMismatch);}
        if count/3>MAX_FACES{return Err(AttributeError::Limit);}
        let mut faces=Vec::new();
        faces.try_reserve_exact(count/3).map_err(|_|AttributeError::Limit)?;
        let size_f=f64::from(size);
        for face in 0..count/3{
            let first=face*3;
            let vertices=if let Some(index)=index{
                [index[first],index[first+1],index[first+2]]
            }else{
                [first as u32,(first+1) as u32,(first+2) as u32]
            };
            let mut points=[[0.0;2];3];
            let mut contour=[Vector2::default();3];
            let mut center=[0.0;2];
            for i in 0..3{
                let vertex=usize::try_from(vertices[i]).map_err(|_|AttributeError::OutOfBounds)?;
                let u=uv.get_component(vertex,0)?;
                let v=uv.get_component(vertex,1)?;
                if !u.is_finite()||!v.is_finite(){return Err(AttributeError::InvalidValue);}
                points[i]=[u,v];center[0]+=u;center[1]+=v;
                contour[i]=vector(u*(size_f-2.0)+0.5,(1.0-v)*(size_f-2.0)+0.5)?;
            }
            let center=center.map(|v|v/3.0);
            let face_label=label(UvDebugLabelKind::Face{index:face},center,size_f)?;
            let mut labels=[face_label;4];
            for i in 0..3{
                let corner=points[i];
                let anchor=[(center[0]+corner[0])*0.5,(center[1]+corner[1])*0.5];
                labels[i+1]=label(UvDebugLabelKind::Corner{corner:i as u8,vertex:vertices[i]},anchor,size_f)?;
            }
            faces.push(UvDebugFace{vertices,contour,labels});
        }
        Ok(UvDebugLayout{size,faces})
    }
}
