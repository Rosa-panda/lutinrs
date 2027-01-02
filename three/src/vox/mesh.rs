//! Ordinary opaque model-local VOX surface conversion. Source reference:
//! pinned r188 VOXLoader.js buildMesh (greedy coplanar rectangles and
//! centered X,Z,-Y output); this uses an independent axis-mask algorithm.
//! No scene graph, transparent materials, Boolean operations or renderer.
use super::{volume,VoxDocument,VoxError,VoxModel,VoxPalette};
use crate::{BufferGeometry,Color,Mesh,MeshStandardMaterial,Vector3};

const MAX_QUADS:usize=250_000;
const MAX_MASK_WORK:usize=256*1024*1024;

fn cell(p:[usize;3],dims:[usize;3])->usize{p[0]+dims[0]*(p[1]+dims[1]*p[2])}
fn to_model(p:[usize;3],dims:[usize;3])->Vector3{
    Vector3::new(
        p[0]as f32-dims[0]as f32*0.5,
        p[2]as f32-dims[2]as f32*0.5,
        dims[1]as f32*0.5-p[1]as f32,
    )
}
fn model_normal(axis:usize,positive:bool)->Vector3{
    let s=if positive{1.0}else{-1.0};
    match axis{
        0=>Vector3::new(s,0.0,0.0),
        1=>Vector3::new(0.0,0.0,-s),
        _=>Vector3::new(0.0,s,0.0),
    }
}
fn charge(work:&mut usize,n:usize)->Result<(),VoxError>{
    *work=work.checked_add(n).filter(|&v|v<=MAX_MASK_WORK).ok_or(VoxError::Limit)?;
    Ok(())
}

fn append_rectangle(
    geometry:&mut BufferGeometry,dims:[usize;3],axis:usize,slice:usize,
    x:usize,y:usize,width:usize,height:usize,face:i16,palette:&VoxPalette,
)->Result<(),VoxError>{
    if geometry.positions.len()/4>=MAX_QUADS{return Err(VoxError::Limit);}
    let u=(axis+1)%3;let v=(axis+2)%3;
    let mut a=[0usize;3];a[axis]=slice;a[u]=x;a[v]=y;
    let mut b=a;b[u]+=width;
    let mut c=b;c[v]+=height;
    let mut d=a;d[v]+=height;
    let positive=face>0;
    let corners=if positive{[a,b,c,d]}else{[a,d,c,b]};
    let normal=model_normal(axis,positive);
    let color_index=face.unsigned_abs()as usize;
    let [r,g,b,_]=palette.colors[color_index];
    let color=Color::hex((u32::from(r)<<16)|(u32::from(g)<<8)|u32::from(b));
    let base=u32::try_from(geometry.positions.len()).map_err(|_|VoxError::Limit)?;
    geometry.positions.try_reserve(4).map_err(|_|VoxError::Limit)?;
    geometry.normals.try_reserve(4).map_err(|_|VoxError::Limit)?;
    geometry.colors.try_reserve(4).map_err(|_|VoxError::Limit)?;
    geometry.indices.try_reserve(6).map_err(|_|VoxError::Limit)?;
    for p in corners{
        geometry.positions.push(to_model(p,dims));geometry.normals.push(normal);geometry.colors.push(color);
    }
    geometry.indices.extend_from_slice(&[base,base+1,base+2,base,base+2,base+3]);
    Ok(())
}

impl VoxModel{
    /// Emit an indexed, colored, normal-bearing mesh of occupied cell
    /// exterior faces. Coplanar adjacent faces merge only when their signed
    /// palette index matches. Coordinates are centered, right-handed +Y up;
    /// raw Data3DTexture occupancy remains in the original voxel frame.
    /// Empty native mesh, nonopaque palette and excessive output reject.
    pub fn build_mesh_geometry(&self,palette:&VoxPalette)->Result<BufferGeometry,VoxError>{
        self.validate()?;
        if self.voxels.is_empty(){return Err(VoxError::Unsupported("empty native voxel mesh"));}
        let dims=self.size.map(|v|v as usize);
        let mut occupied=vec![0u8;volume(self.size)?];
        for &voxel in &self.voxels{
            if palette.colors[voxel.color_index as usize][3]!=255{
                return Err(VoxError::Unsupported("nonopaque voxel mesh palette"));
            }
            occupied[self.index(voxel)?]=voxel.color_index;
        }
        let mut out=BufferGeometry::new();let mut work=0usize;
        // For each boundary plane, mark only the occupied-to-empty transition.
        // Positive key faces +axis, negative key faces -axis. Equal signed
        // keys are the only eligible rectangle partners.
        for axis in 0..3{
            let u=(axis+1)%3;let v=(axis+2)%3;
            let(width,height)=(dims[u],dims[v]);
            let area=width.checked_mul(height).ok_or(VoxError::Limit)?;
            let mut mask=vec![0i16;area];
            for slice in 0..=dims[axis]{
                charge(&mut work,area)?;
                for y in 0..height{for x in 0..width{
                    let mut p=[0usize;3];p[u]=x;p[v]=y;
                    let before=if slice==0{0}else{p[axis]=slice-1;occupied[cell(p,dims)]};
                    let after=if slice==dims[axis]{0}else{p[axis]=slice;occupied[cell(p,dims)]};
                    mask[y*width+x]=match(before,after){
                        (0,a) if a!=0=>-i16::from(a),
                        (b,0) if b!=0=>i16::from(b),
                        _=>0,
                    };
                }}
                // Row-major greedy rectangles: choose maximal same-key run,
                // extend it until the next row fails, consume that area once.
                for y in 0..height{
                    let mut x=0usize;
                    while x<width{
                        charge(&mut work,1)?;
                        let key=mask[y*width+x];
                        if key==0{x+=1;continue;}
                        let mut w=1usize;
                        while x+w<width{
                            charge(&mut work,1)?;
                            if mask[y*width+x+w]!=key{break;}
                            w+=1;
                        }
                        let mut h=1usize;
                        while y+h<height{
                            let start=(y+h)*width+x;
                            charge(&mut work,w)?;
                            if !mask[start..start+w].iter().all(|&k|k==key){break;}
                            h+=1;
                        }
                        charge(&mut work,w*h)?;
                        append_rectangle(&mut out,dims,axis,slice,x,y,w,h,key,palette)?;
                        for row in y..y+h{mask[row*width+x..row*width+x+w].fill(0);}
                        x+=w;
                    }
                }
            }
        }
        out.validate().map_err(|_|VoxError::Invalid)?;
        Ok(out)
    }

    /// Native counterpart of r188 buildMesh using ordinary Standard material
    /// with linear vertex colors. Even an all-black authored palette is
    /// retained as vertex colors, avoiding a silently white mesh.
    pub fn build_mesh(&self,palette:&VoxPalette)->Result<Mesh,VoxError>{
        let geometry=self.build_mesh_geometry(palette)?;
        let material=MeshStandardMaterial{vertex_colors:true,..Default::default()};
        Ok(Mesh::new(geometry,material))
    }
}
impl VoxDocument{
    /// Build a selected model-local mesh with the document's authored palette.
    /// The omitted scene graph extensions do not affect this local result.
    pub fn build_mesh(&self,index:usize)->Result<Mesh,VoxError>{
        self.models.get(index).ok_or(VoxError::Invalid)?.build_mesh(&self.palette)
    }
}
