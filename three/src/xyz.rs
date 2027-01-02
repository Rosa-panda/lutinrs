//! Bounded local XYZ point-cloud loader. Reference: Three.js r188
//! examples/jsm/loaders/XYZLoader.js (de9097d3), ordinary XYZ and XYZRGB
//! text, sRGB 0..255 sample values. No file/URL or runtime rendering access.
use crate::{
    BufferAttribute,BufferGeometryData,Color,ColorManagement,ColorSpace,
    Loader,LoaderError,LoaderUtils,Points,PointsGeometry,PointsMaterial,UtilsError,Vector3,
};

const MAX_BYTES:usize=64*1024*1024;
const MAX_LINE:usize=64*1024;
const MAX_POINTS:usize=1_000_000;

#[derive(Clone,Copy,Debug,Default)]
pub struct XYZLoader;
impl XYZLoader{
    pub fn new()->Self{Self}

    pub fn parse(&self,bytes:&[u8])->Result<PointsGeometry,LoaderError>{
        let text=LoaderUtils::decode_text(bytes).map_err(|e|match e{
            UtilsError::Limit=>LoaderError::Limit,UtilsError::InvalidUtf8=>LoaderError::InvalidUtf8,
            _=>LoaderError::Malformed{line:0},
        })?;
        self.parse_text(text)
    }

    /// Accept finite XYZ or XYZRGB rows, with blank lines and initial
    /// # comment lines. All rows must use the same channel layout; the
    /// source JS parser can otherwise create a mismatched color attribute.
    /// RGB samples may be fractional in [0,255] and become linear Color.
    pub fn parse_text(&self,text:&str)->Result<PointsGeometry,LoaderError>{
        if text.len()>MAX_BYTES{return Err(LoaderError::Limit);}
        let mut positions=Vec::new();let mut colors=Vec::new();
        let mut colored=None;
        for(i,line)in text.lines().enumerate(){
            let number=i+1;
            if line.len()>MAX_LINE{return Err(LoaderError::Limit);}
            let line=line.trim();
            if line.is_empty()||line.starts_with('#'){continue;}
            if positions.len()>=MAX_POINTS{return Err(LoaderError::Limit);}
            let mut values=[0.0f32;6];let mut count=0usize;
            for item in line.split_whitespace(){
                if count==values.len(){return Err(LoaderError::Malformed{line:number});}
                let value=item.parse::<f64>().map_err(|_|LoaderError::Malformed{line:number})?;
                let narrowed=value as f32;
                if !value.is_finite()||!narrowed.is_finite(){return Err(LoaderError::NonFinite{line:number});}
                if count>=3&&!(0.0..=255.0).contains(&value){return Err(LoaderError::Malformed{line:number});}
                values[count]=narrowed;count+=1;
            }
            if !matches!(count,3|6){return Err(LoaderError::Malformed{line:number});}
            let has_color=count==6;
            if colored.is_some_and(|previous|previous!=has_color){return Err(LoaderError::Malformed{line:number});}
            colored=Some(has_color);
            positions.push(Vector3::new(values[0],values[1],values[2]));
            if has_color{
                let encoded=Color::linear(values[3]/255.0,values[4]/255.0,values[5]/255.0);
                let linear=ColorManagement::convert(encoded,ColorSpace::Srgb,ColorSpace::LinearSrgb);
                if !linear.is_finite(){return Err(LoaderError::NonFinite{line:number});}
                colors.push(linear);
            }
        }
        if positions.is_empty(){return Err(LoaderError::Malformed{line:0});}
        let geometry=PointsGeometry{positions,colors};
        geometry.validate().map_err(|_|LoaderError::Malformed{line:0})?;
        Ok(geometry)
    }

    /// Native ordinary vertex-rate BufferGeometryData counterpart of the
    /// source BufferGeometry result; no artificial triangle indices.
    pub fn parse_typed(&self,bytes:&[u8])->Result<BufferGeometryData,LoaderError>{
        let points=self.parse(bytes)?;
        let mut geometry=BufferGeometryData::new();
        let positions=points.positions.into_iter().flat_map(|p|p.to_array()).collect::<Vec<_>>();
        geometry.set_attribute("position",BufferAttribute::new(positions,3,false).map_err(|_|LoaderError::Malformed{line:0})?)
            .map_err(|_|LoaderError::Malformed{line:0})?;
        if !points.colors.is_empty(){
            let colors=points.colors.into_iter().flat_map(|c|c.to_array()).collect::<Vec<_>>();
            geometry.set_attribute("color",BufferAttribute::new(colors,3,false).map_err(|_|LoaderError::Malformed{line:0})?)
                .map_err(|_|LoaderError::Malformed{line:0})?;
        }
        geometry.validate().map_err(|_|LoaderError::Malformed{line:0})?;
        Ok(geometry)
    }
    /// Convenience native Points object; enable vertex colors exactly when
    /// the authored point cloud includes a complete RGB channel.
    pub fn parse_points(&self,bytes:&[u8])->Result<Points,LoaderError>{
        let geometry=self.parse(bytes)?;
        let mut material=PointsMaterial::default();material.base.vertex_colors=!geometry.colors.is_empty();
        Points::new(geometry,material).map_err(|_|LoaderError::Malformed{line:0})
    }
}
impl Loader for XYZLoader{
    type Output=PointsGeometry;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{XYZLoader::parse(self,bytes)}
}
