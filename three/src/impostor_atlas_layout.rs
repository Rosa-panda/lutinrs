//! Static view/atlas layout corresponding to the ordinary data preparation
//! in Three.js r188 examples/jsm/utils/ImpostorAtlas.js
//! (ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
//! No scene cloning, camera matrices, baking, textures or rendering.
use crate::{MathError,Vector3};

const MAX_POINTS:usize=2_000_000;
const MAX_VIEWS:usize=4096;
const MAX_ATLAS_DIMENSION:u32=16_384;

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct ImpostorAtlasOptions{
    pub azimuths:u32,
    pub elevations:u32,
    pub max_elevation:f64,
    pub tile_width:u32,
}
impl Default for ImpostorAtlasOptions{
    fn default()->Self{Self{azimuths:8,elevations:3,max_elevation:0.8,tile_width:128}}
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct ImpostorView{
    pub column:u32,
    pub row:u32,
    pub azimuth:f64,
    pub elevation:f64,
    /// Unit object-local direction from the fitted center toward the camera.
    pub direction:[f64;3],
    pub camera_position:[f64;3],
    pub camera_target:[f64;3],
    /// Orthographic left, right, top, bottom extents.
    pub camera_extents:[f64;4],
    pub camera_near_far:[f64;2],
    /// x, y, width, height in atlas pixels, with r188 row ordering.
    pub viewport:[u32;4],
}
#[derive(Clone,Debug,PartialEq)]
pub struct ImpostorAtlasLayout{
    pub options:ImpostorAtlasOptions,
    pub center:[f64;3],
    pub half_y:f64,
    pub radius:f64,
    pub half_width:f64,
    pub half_heights:Vec<f64>,
    pub elevations:Vec<f64>,
    pub row_anchors:Vec<f64>,
    pub tile_size:[u32;2],
    pub atlas_size:[u32;2],
    pub camera_distance:f64,
    pub bounding_sphere_radius:f64,
    /// Row-major views: elevation outer, azimuth inner.
    pub views:Vec<ImpostorView>,
}
impl ImpostorAtlasLayout{
    /// Accept already-transformed ordinary object-local positions. The two
    /// passes compute exact authored bounds and max distance to the local
    /// Y axis through the bounds center, rather than overestimating from box.
    pub fn from_points(points:&[Vector3],options:ImpostorAtlasOptions)->Result<Self,MathError>{
        if points.is_empty()||points.len()>MAX_POINTS{return Err(MathError::InvalidParameter);}
        let views_count=(options.azimuths as usize).checked_mul(options.elevations as usize)
            .filter(|&n|n>0&&n<=MAX_VIEWS).ok_or(MathError::InvalidParameter)?;
        if options.tile_width==0||options.tile_width>MAX_ATLAS_DIMENSION
            ||!options.max_elevation.is_finite()||!(0.0..=std::f64::consts::FRAC_PI_2).contains(&options.max_elevation)
        {return Err(MathError::InvalidParameter);}
        let mut min=[f64::INFINITY;3];let mut max=[f64::NEG_INFINITY;3];
        for &p in points{
            if !p.is_finite(){return Err(MathError::NonFinite);}
            for (i,value) in p.to_array().into_iter().enumerate(){let value=f64::from(value);min[i]=min[i].min(value);max[i]=max[i].max(value);}
        }
        let center:[f64;3]=std::array::from_fn(|i|(min[i]+max[i])*0.5);
        let half_y=(max[1]-min[1])*0.5;
        let radius=points.iter().map(|p|(f64::from(p.x)-center[0]).hypot(f64::from(p.z)-center[2])).fold(0.0f64,f64::max);
        let half_width=radius*1.02+1e-4;
        let rows=options.elevations;
        let elevations:Vec<_>=(0..rows).map(|i|if rows>1{f64::from(i)/f64::from(rows-1)*options.max_elevation}else{0.0}).collect();
        let half_heights:Vec<_>=elevations.iter().map(|&e|(half_y*e.cos()+radius*e.sin())*1.02+1e-4).collect();
        let row_anchors:Vec<_>=elevations.iter().map(|&e|center[1]*e.cos()).collect();
        let max_height=half_heights.iter().copied().fold(0.0f64,f64::max);
        let tile_height=(f64::from(options.tile_width)*max_height/half_width).round().max(4.0);
        if !tile_height.is_finite()||tile_height>f64::from(MAX_ATLAS_DIMENSION){return Err(MathError::InvalidParameter);}
        let tile=[options.tile_width,tile_height as u32];
        let width=options.azimuths.checked_mul(tile[0]).filter(|&v|v<=MAX_ATLAS_DIMENSION).ok_or(MathError::InvalidParameter)?;
        let height=rows.checked_mul(tile[1]).filter(|&v|v<=MAX_ATLAS_DIMENSION).ok_or(MathError::InvalidParameter)?;
        let distance=half_width.hypot(half_y)*2.0+1.0;
        let mut views=Vec::new();
        views.try_reserve_exact(views_count).map_err(|_|MathError::InvalidParameter)?;
        for row in 0..rows{
            let elevation=elevations[row as usize];
            let h=half_heights[row as usize];
            for column in 0..options.azimuths{
                let azimuth=f64::from(column)/f64::from(options.azimuths)*std::f64::consts::PI*2.0;
                let direction=[azimuth.sin()*elevation.cos(),elevation.sin(),azimuth.cos()*elevation.cos()];
                let camera_position=std::array::from_fn(|i|center[i]+direction[i]*distance);
                views.push(ImpostorView{column,row,azimuth,elevation,direction,camera_position,camera_target:center,
                    camera_extents:[-half_width,half_width,h,-h],
                    camera_near_far:[distance*0.25,distance*2.0],
                    viewport:[column*tile[0],row*tile[1],tile[0],tile[1]]});
            }
        }
        Ok(Self{options,center,half_y,radius,half_width,half_heights,elevations,row_anchors,
            tile_size:tile,atlas_size:[width,height],camera_distance:distance,bounding_sphere_radius:half_width.hypot(max_height),views})
    }
    pub fn view(&self,column:u32,row:u32)->Option<&ImpostorView>{
        if column>=self.options.azimuths||row>=self.options.elevations{return None;}
        let index=(row as usize).checked_mul(self.options.azimuths as usize)?.checked_add(column as usize)?;
        self.views.get(index).filter(|v|v.column==column&&v.row==row)
    }
}
