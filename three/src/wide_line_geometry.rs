//! Static endpoint geometry for r188 addons/lines/LineSegmentsGeometry.js,
//! LineGeometry.js, WireframeGeometry2.js, and LineSegments2.computeLineDistances.
//! The native ordinary LineGeometry remains unchanged. No width expansion,
//! material shader, raycast or actual rendering.
//!
//! Template arrays reproduce the fixed upstream r188 shape (MIT,
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
use crate::{AttributeError,Box3,BufferAttribute,BufferGeometry,BufferGeometryData,Color,EdgesGeometry,InstancedInterleavedBuffer,InterleavedBuffer,InterleavedBufferAttribute,Line,LineGeometry,LineSegments,Matrix4,Sphere,Vector2,Vector3,WireframeGeometry};

const MAX_SEGMENTS:usize=1_000_000;
/// A single instance allocation and two attribute layout descriptors.
/// Endpoint/color pairs use item_size 3, offsets 0 and 3, stride 6;
/// cumulative distance pairs use item_size 1, offsets 0 and 1, stride 2.
#[derive(Clone,Debug,PartialEq)]
pub struct WideLinePairBuffer{
    pub data:InstancedInterleavedBuffer<f32>,
    pub start:InterleavedBufferAttribute,
    pub end:InterleavedBufferAttribute,
}
impl WideLinePairBuffer{
    fn new(values:Vec<f32>,width:usize)->Result<Self,AttributeError>{
        let buffer=InterleavedBuffer::new(values,width*2)?;
        let start=buffer.attribute(width,0,false)?;
        let end=buffer.attribute(width,width,false)?;
        Ok(Self{data:InstancedInterleavedBuffer::new(buffer,1)?,start,end})
    }
}
/// Original 8-vertex/18-index template plus ordinary per-segment attributes.
/// Names are instanceStart/End, instanceColorStart/End and
/// instanceDistanceStart/End respectively; base geometry does not own them.
#[derive(Clone,Debug,PartialEq)]
pub struct WideLineBuffers{
    pub template:BufferGeometryData,
    pub instance_count:usize,
    pub positions:WideLinePairBuffer,
    pub colors:Option<WideLinePairBuffer>,
    pub distances:Option<WideLinePairBuffer>,
}
#[derive(Clone,Debug,Default,PartialEq)]
pub struct WideLineSegmentsGeometry{
    segments:Vec<[Vector3;2]>,
    colors:Option<Vec<[Color;2]>>,
}
fn finite_segments(segments:&[[Vector3;2]])->Result<(),AttributeError>{
    if segments.len()>MAX_SEGMENTS{return Err(AttributeError::Limit);}
    if segments.iter().flatten().any(|v|!v.is_finite()){return Err(AttributeError::InvalidValue);}
    Ok(())
}
fn alloc<T>(count:usize)->Result<Vec<T>,AttributeError>{
    let mut out=Vec::new();out.try_reserve_exact(count).map_err(|_|AttributeError::Limit)?;Ok(out)
}
fn distance(a:Vector3,b:Vector3)->f64{
    let [x,y,z]=std::array::from_fn(|i|f64::from(a.to_array()[i])-f64::from(b.to_array()[i]));
    x.hypot(y).hypot(z)
}
impl WideLineSegmentsGeometry{
    pub fn new()->Self{Self::default()}
    pub fn segments(&self)->&[[Vector3;2]]{&self.segments}
    pub fn colors(&self)->Option<&[[Color;2]]>{self.colors.as_deref()}
    pub fn instance_count(&self)->usize{self.segments.len()}
    pub fn set_segments(&mut self,segments:Vec<[Vector3;2]>)->Result<&mut Self,AttributeError>{
        finite_segments(&segments)?;
        if self.colors.as_ref().is_some_and(|c|c.len()!=segments.len()){self.colors=None;}
        self.segments=segments;Ok(self)
    }
    /// r188 flat xyz xyz pairs, including finite coincident endpoints.
    pub fn set_positions(&mut self,positions:&[f32])->Result<&mut Self,AttributeError>{
        if !positions.len().is_multiple_of(6){return Err(AttributeError::InvalidLayout);}
        let count=positions.len()/6;
        if count>MAX_SEGMENTS{return Err(AttributeError::Limit);}
        let mut segments=alloc(count)?;
        for v in positions.chunks_exact(6){
            segments.push([Vector3::new(v[0],v[1],v[2]),Vector3::new(v[3],v[4],v[5])]);
        }
        self.set_segments(segments)
    }
    /// Flat linear RGB pairs. Empty restores the uniform-color case.
    pub fn set_colors(&mut self,colors:&[f32])->Result<&mut Self,AttributeError>{
        if colors.is_empty(){self.colors=None;return Ok(self);}
        if colors.len()!=self.segments.len()*6{return Err(AttributeError::CountMismatch);}
        let mut out=alloc(self.segments.len())?;
        for c in colors.chunks_exact(6){out.push([Color::linear(c[0],c[1],c[2]),Color::linear(c[3],c[4],c[5])]);}
        self.set_color_pairs(out)
    }
    pub fn set_color_pairs(&mut self,colors:Vec<[Color;2]>)->Result<&mut Self,AttributeError>{
        if colors.len()!=self.segments.len(){return Err(AttributeError::CountMismatch);}
        if colors.iter().flatten().any(|v|!v.is_finite()){return Err(AttributeError::InvalidValue);}
        self.colors=Some(colors);Ok(self)
    }
    /// Copy explicit ordinary native line indices, maintaining segment order.
    pub fn from_lines(lines:&LineGeometry)->Result<Self,AttributeError>{
        lines.validate()?;
        let count=lines.segment_count();
        if count>MAX_SEGMENTS{return Err(AttributeError::Limit);}
        let mut segments=alloc(count)?;
        for pair in lines.indices.chunks_exact(2){
            segments.push([lines.positions[pair[0] as usize],lines.positions[pair[1] as usize]]);
        }
        Ok(Self{segments,colors:None})
    }
    pub fn from_line_segments(lines:&LineSegments)->Result<Self,AttributeError>{Self::from_lines(&lines.geometry)}
    pub fn from_wireframe_geometry(lines:&WireframeGeometry)->Result<Self,AttributeError>{Self::from_lines(lines.as_lines())}
    pub fn from_edges_geometry(lines:&EdgesGeometry)->Result<Self,AttributeError>{Self::from_lines(lines.as_lines())}
    pub fn from_mesh_geometry(mesh:&BufferGeometry)->Result<Self,AttributeError>{
        Self::from_wireframe_geometry(&WireframeGeometry::try_new(mesh)?)
    }
    /// Transactional endpoint-only native transform; colors untouched.
    pub fn apply_matrix4(&mut self,matrix:Matrix4)->Result<&mut Self,AttributeError>{
        let mut next=alloc(self.segments.len())?;
        for &[a,b] in &self.segments{
            next.push([matrix.transform_point(a).map_err(|_|AttributeError::InvalidValue)?,
                matrix.transform_point(b).map_err(|_|AttributeError::InvalidValue)?]);
        }
        finite_segments(&next)?;self.segments=next;Ok(self)
    }
    /// Endpoint bounds only, not the expanded shader stroke.
    pub fn compute_bounding_box(&self)->Box3{
        let mut bounds=Box3::default();
        for &p in self.segments.iter().flatten(){bounds.expand_by_point(p);}
        bounds
    }
    pub fn compute_bounding_sphere(&self)->Result<Sphere,AttributeError>{
        if self.segments.is_empty(){return Ok(Sphere::default());}
        let bounds=self.compute_bounding_box();
        let center=std::array::from_fn::<_,3,_>(|i|((f64::from(bounds.min.to_array()[i])+f64::from(bounds.max.to_array()[i]))*0.5) as f32);
        let center=Vector3::new(center[0],center[1],center[2]);
        let radius=self.segments.iter().flatten().map(|&p|distance(center,p)).fold(0.0f64,f64::max) as f32;
        if !radius.is_finite(){return Err(AttributeError::InvalidValue);}
        Ok(Sphere::new(center,radius))
    }
    /// r188 LineSegments2 cumulative distance continuation, even across
    /// disconnected segments. Store rounding to f32 after each endpoint.
    pub fn compute_line_distances(&self)->Result<Vec<[f32;2]>,AttributeError>{
        let mut out=alloc(self.segments.len())?;
        let mut start=0.0f32;
        for &[a,b] in &self.segments{
            let end=(f64::from(start)+distance(a,b)) as f32;
            if !end.is_finite(){return Err(AttributeError::InvalidValue);}
            out.push([start,end]);start=end;
        }
        Ok(out)
    }
    pub fn template()->Result<BufferGeometryData,AttributeError>{
        let mut template=BufferGeometryData::new();
        template.set_attribute("position",BufferAttribute::new(
            vec![-1.0f32,2.0,0.0,1.0,2.0,0.0,-1.0,1.0,0.0,1.0,1.0,0.0,-1.0,0.0,0.0,1.0,0.0,0.0,-1.0,-1.0,0.0,1.0,-1.0,0.0],3,false)?)?;
        template.set_attribute("uv",BufferAttribute::new(
            vec![-1.0f32,2.0,1.0,2.0,-1.0,1.0,1.0,1.0,-1.0,-1.0,1.0,-1.0,-1.0,-2.0,1.0,-2.0],2,false)?)?;
        template.set_index(Some(vec![0,2,1,2,3,1,2,4,3,4,5,3,4,6,5,6,7,5]))?;
        template.validate()?;Ok(template)
    }
    /// Build independent CPU layout buffers for a future wide-line shader.
    /// No GPU upload occurs; position/color/distance owners are distinct.
    pub fn instance_buffers(&self,include_distances:bool)->Result<WideLineBuffers,AttributeError>{
        let mut positions=alloc(self.segments.len()*6)?;
        for &[a,b] in &self.segments{positions.extend(a.to_array());positions.extend(b.to_array());}
        let colors=if let Some(c)=&self.colors{
            let mut values=alloc(c.len()*6)?;
            for &[a,b] in c{values.extend(a.to_array());values.extend(b.to_array());}
            Some(WideLinePairBuffer::new(values,3)?)
        }else{None};
        let distances=if include_distances{
            let mut values=alloc(self.segments.len()*2)?;
            for pair in self.compute_line_distances()?{values.extend(pair);}
            Some(WideLinePairBuffer::new(values,1)?)
        }else{None};
        Ok(WideLineBuffers{template:Self::template()?,instance_count:self.segments.len(),positions:WideLinePairBuffer::new(positions,3)?,colors,distances})
    }
}
/// r188 addon LineGeometry (wide polyline, distinct from ordinary native
/// indexed LineGeometry). Adjacent input points are expanded to pairs.
#[derive(Clone,Debug,Default,PartialEq)]
pub struct WideLineGeometry{pub segments:WideLineSegmentsGeometry}
impl WideLineGeometry{
    pub fn new()->Self{Self::default()}
    pub fn set_from_points(&mut self,points:&[Vector3])->Result<&mut Self,AttributeError>{
        let count=points.len().saturating_sub(1);
        if count>MAX_SEGMENTS{return Err(AttributeError::Limit);}
        if points.iter().any(|p|!p.is_finite()){return Err(AttributeError::InvalidValue);}
        let mut pairs=alloc(count)?;
        for p in points.windows(2){pairs.push([p[0],p[1]]);}
        self.segments.set_segments(pairs)?;Ok(self)
    }
    pub fn set_from_points_2d(&mut self,points:&[Vector2])->Result<&mut Self,AttributeError>{
        let count=points.len().saturating_sub(1);
        if count>MAX_SEGMENTS{return Err(AttributeError::Limit);}
        if points.iter().any(|p|!p.is_finite()){return Err(AttributeError::InvalidValue);}
        let mut pairs=alloc(count)?;
        for p in points.windows(2){pairs.push([Vector3::new(p[0].x,p[0].y,0.0),Vector3::new(p[1].x,p[1].y,0.0)]);}
        self.segments.set_segments(pairs)?;Ok(self)
    }
    pub fn set_positions(&mut self,positions:&[f32])->Result<&mut Self,AttributeError>{
        if !positions.len().is_multiple_of(3){return Err(AttributeError::InvalidLayout);}
        if (positions.len()/3).saturating_sub(1)>MAX_SEGMENTS{return Err(AttributeError::Limit);}
        let mut points=alloc(positions.len()/3)?;
        for p in positions.chunks_exact(3){points.push(Vector3::new(p[0],p[1],p[2]));}
        self.set_from_points(&points)
    }
    /// Per-polyline-vertex linear RGB triples, expanded to endpoint colors.
    pub fn set_colors(&mut self,colors:&[f32])->Result<&mut Self,AttributeError>{
        if colors.is_empty(){self.segments.colors=None;return Ok(self);}
        if colors.len()!=(self.segments.instance_count()+1)*3{return Err(AttributeError::CountMismatch);}
        if colors.iter().any(|v|!v.is_finite()){return Err(AttributeError::InvalidValue);}
        let mut pairs=alloc(self.segments.instance_count())?;
        for i in 0..self.segments.instance_count(){
            let c=&colors[i*3..i*3+6];
            pairs.push([Color::linear(c[0],c[1],c[2]),Color::linear(c[3],c[4],c[5])]);
        }
        self.segments.set_color_pairs(pairs)?;Ok(self)
    }
    /// As upstream fromLine assumes a non-indexed authored chain; ordinary
    /// native Line construction already stores its authored points in order.
    pub fn from_line(line:&Line)->Result<Self,AttributeError>{
        let mut out=Self::new();out.set_from_points(&line.geometry.positions)?;Ok(out)
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct WireframeGeometry2(pub WideLineSegmentsGeometry);
impl WireframeGeometry2{
    pub fn new(mesh:&BufferGeometry)->Result<Self,AttributeError>{
        Ok(Self(WideLineSegmentsGeometry::from_mesh_geometry(mesh)?))
    }
}
