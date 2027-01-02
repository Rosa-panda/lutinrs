//! Local-only ordinary asset exporters (r188 addon names and standard formats).
//! Output is returned as bytes/text; no implicit file, URI or network operation.
use crate::{BufferGeometry,GeometryError,Group,MultiMesh,Node,Scene,ExportError,GltfDocument,MathError,Vector3,ColorManagement,ColorSpace};
use std::{fmt,fmt::Write};

#[derive(Clone,Debug,PartialEq,Eq)]
pub enum AssetExportError{Geometry(GeometryError),Glb(ExportError),Object(crate::ObjectError),Math(MathError),Unsupported(&'static str),Limit,InvalidValue}
impl fmt::Display for AssetExportError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"asset export error: {self:?}")}}
impl std::error::Error for AssetExportError{}
impl From<GeometryError> for AssetExportError{fn from(v:GeometryError)->Self{Self::Geometry(v)}}
impl From<ExportError> for AssetExportError{fn from(v:ExportError)->Self{Self::Glb(v)}}
impl From<crate::ObjectError> for AssetExportError{fn from(v:crate::ObjectError)->Self{Self::Object(v)}}
impl From<MathError> for AssetExportError{fn from(v:MathError)->Self{Self::Math(v)}}

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct GltfExportOptions{
    pub binary:bool,pub only_visible:bool,pub trs:bool,pub buffer_uri:String,
    pub max_texture_size:Option<u32>,
}
impl Default for GltfExportOptions{fn default()->Self{Self{binary:false,only_visible:true,trs:false,buffer_uri:"scene.bin".into(),max_texture_size:None}}}
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum GltfOutput{Binary(Vec<u8>),Json(GltfDocument)}
pub struct GLTFExporter;
impl GLTFExporter{
    pub fn new()->Self{Self}
    /// Synchronous Rust counterpart of addon GLTFExporter.parse for supported
    /// static data. Requested TRS conversion rejects sheared/projective
    /// matrices; texture size limits are checked, not silently resampled.
    pub fn parse(&self,scene:&Scene,options:&GltfExportOptions)->Result<GltfOutput,AssetExportError>{
        self.parse_with_container_options(scene,options,crate::GltfContainerOptions::default())
    }
    pub fn parse_with_container_options(&self,scene:&Scene,options:&GltfExportOptions,container:crate::GltfContainerOptions)->Result<GltfOutput,AssetExportError>{
        // Fast path: the normal visible-only export does not clone geometry
        // when all nodes/instances are visible and no TRS conversion or size
        // preflight was requested.
        let mut needs_copy=options.trs||options.max_texture_size.is_some();
        if options.only_visible{scene.traverse(|n,_|{if !n.object().visible{needs_copy=true;}match n{
            Node::Instanced(m) if m.instances.iter().any(|o|!o.visible)=>needs_copy=true,
            Node::Additional(a) if matches!(a.as_ref(),crate::AdditionalObject::Batched(m) if m.instances.iter().flatten().any(|i|!i.object.visible))=>needs_copy=true,
            _=>{}
        }});}
        if !needs_copy{return if options.binary{Ok(GltfOutput::Binary(crate::export_glb_with_options(scene,container)?))}else{Ok(GltfOutput::Json(crate::export_gltf_json_with_options(scene,&options.buffer_uri,container)?))};}
        let mut copy=scene.clone();let mut count=0usize;
        fn normalize(o:&mut crate::Object3D,trs:bool)->Result<(),AssetExportError>{
            if trs&&!o.matrix_auto_update{let(p,q,s)=o.matrix.decompose()?;o.position=p;o.rotation=crate::Euler::from_quaternion_order(q,crate::EulerOrder::XYZ);o.scale=s;o.matrix_auto_update=true;}Ok(())
        }
        fn textures(m:&crate::MeshStandardMaterial,max:Option<u32>)->Result<(),AssetExportError>{
            let Some(max)=max else{return Ok(());};if max==0{return Err(AssetExportError::InvalidValue);}
            for image in [&m.maps.map,&m.maps.alpha_map,&m.maps.normal_map,&m.maps.light_map,&m.maps.bump_map,&m.maps.displacement_map,&m.maps.ao_map,&m.maps.emissive_map,&m.maps.roughness_map,&m.maps.metalness_map,&m.maps.clearcoat_map,&m.maps.clearcoat_roughness_map,&m.maps.clearcoat_normal_map,&m.maps.transmission_map,&m.maps.thickness_map,&m.maps.sheen_color_map,&m.maps.sheen_roughness_map,&m.maps.diffuse_roughness_map,&m.maps.specular_intensity_map,&m.maps.specular_color_map,&m.maps.iridescence_map,&m.maps.iridescence_thickness_map,&m.maps.anisotropy_map].into_iter().flatten(){
                match &image.source.data{crate::SourceData::Image(img) if img.width<=max&&img.height<=max=>{},_=>return Err(AssetExportError::Unsupported("texture exceeds configured size or is not ordinary 2D image"))}
            }Ok(())
        }
        fn visit(n:&mut Node,opt:&GltfExportOptions,depth:usize,count:&mut usize)->Result<(),AssetExportError>{
            *count=count.checked_add(1).filter(|&n|n<=100_000).ok_or(AssetExportError::Limit)?;
            if depth>=128{return Err(AssetExportError::Limit);}normalize(n.object_mut(),opt.trs)?;
            match n{
                Node::Mesh(m)=>textures(&m.material,opt.max_texture_size)?,
                Node::Instanced(m)=>{textures(&m.material,opt.max_texture_size)?;if opt.only_visible{m.instances.retain(|x|x.visible);}for x in &mut m.instances{normalize(x,opt.trs)?;}}
                Node::Additional(a)=>match a.as_mut(){
                    crate::AdditionalObject::MultiMesh(m)=>for p in &m.primitives{textures(&p.material,opt.max_texture_size)?;},
                    crate::AdditionalObject::TypedMesh(m)=>for p in &m.materials{textures(p,opt.max_texture_size)?;},
                    crate::AdditionalObject::Batched(m)=>{textures(&m.material,opt.max_texture_size)?;for x in &mut m.instances{if let Some(v)=x{if opt.only_visible&&!v.object.visible{*x=None;continue;}normalize(&mut v.object,opt.trs)?;}}}
                    crate::AdditionalObject::Lod(_)=>return Err(AssetExportError::Unsupported("LOD export semantics")),
                    crate::AdditionalObject::Line(l)|crate::AdditionalObject::LineLoop(l)|crate::AdditionalObject::LineSegments(l)=>textures(&l.material,opt.max_texture_size)?,
                    crate::AdditionalObject::Points(p)=>textures(&p.material,opt.max_texture_size)?,
                    crate::AdditionalObject::Sprite(p)=>textures(&p.material,opt.max_texture_size)?,
                    _=>{}
                },_=>{}
            }
            if let Some(children)=n.children_mut(){if opt.only_visible{children.retain(|c|c.object().visible);}for child in children{visit(child,opt,depth+1,count)?;}}
            Ok(())
        }
        if options.only_visible{copy.children.retain(|n|n.object().visible);}
        for node in &mut copy.children{visit(node,options,0,&mut count)?;}
        if options.binary{Ok(GltfOutput::Binary(crate::export_glb_with_options(&copy,container)?))}else{Ok(GltfOutput::Json(crate::export_gltf_json_with_options(&copy,&options.buffer_uri,container)?))}
    }
}
fn safe_name(name:&str)->Result<&str,AssetExportError>{if name.len()>4096||name.chars().any(|c|c.is_control()){Err(AssetExportError::InvalidValue)}else{Ok(name)}}
fn packed(scene:&Scene)->Result<MultiMesh,AssetExportError>{
    let mut group=Group::new();group.children=scene.children.iter().filter(|n|n.object().visible).cloned().collect();
    MultiMesh::pack_group(&group,true).map_err(Into::into)
}
pub struct OBJExporter;
impl OBJExporter{
    pub fn new()->Self{Self}
    /// Polygon text with indexed triangle faces, optional normal and UV
    /// arrays and material names. OBJ has no standardized vertex-color field;
    /// opt in to widely-used rgb extension explicitly.
    pub fn parse_geometry(&self,g:&BufferGeometry,name:&str,include_vertex_colors:bool)->Result<String,AssetExportError>{
        let mut text=String::new();let mut offsets=[0usize;3];obj_geometry(&mut text,g,name,"",include_vertex_colors,&mut offsets)?;Ok(text)
    }
    pub fn parse(&self,scene:&Scene,include_vertex_colors:bool)->Result<String,AssetExportError>{
        let multi=packed(scene)?;let mut text=String::new();let mut offsets=[0usize;3];
        for(i,p)in multi.primitives.iter().enumerate(){obj_geometry(&mut text,&p.geometry,&format!("primitive_{i}"),&p.material.name,include_vertex_colors,&mut offsets)?;}
        Ok(text)
    }
}
fn obj_geometry(out:&mut String,g:&BufferGeometry,name:&str,mat:&str,colors:bool,offset:&mut[usize;3])->Result<(),AssetExportError>{
    g.validate()?;safe_name(name)?;safe_name(mat)?;
    if g.positions.len()>4_000_000||g.indices.len()>12_000_000{return Err(AssetExportError::Limit);}
    writeln!(out,"o {name}").map_err(|_|AssetExportError::Limit)?;
    if !mat.is_empty(){writeln!(out,"usemtl {mat}").map_err(|_|AssetExportError::Limit)?;}
    for(i,p)in g.positions.iter().enumerate(){
        if colors&&!g.colors.is_empty(){let c=ColorManagement::convert(g.colors[i],ColorSpace::LinearSrgb,ColorSpace::Srgb);writeln!(out,"v {} {} {} {} {} {}",p.x,p.y,p.z,c.r,c.g,c.b)}
        else{writeln!(out,"v {} {} {}",p.x,p.y,p.z)}.map_err(|_|AssetExportError::Limit)?;
    }
    for u in &g.uvs{writeln!(out,"vt {} {}",u.x,u.y).map_err(|_|AssetExportError::Limit)?;}
    for n in &g.normals{writeln!(out,"vn {} {} {}",n.x,n.y,n.z).map_err(|_|AssetExportError::Limit)?;}
    for &[a,b,c] in g.indices.as_chunks::<3>().0{
        out.push('f');for i in [a,b,c]{
            let i=i as usize+1;let p=offset[0]+i;let u=offset[1]+i;let n=offset[2]+i;
            match(g.uvs.is_empty(),g.normals.is_empty()){(true,true)=>write!(out," {p}"),(false,true)=>write!(out," {p}/{u}"),(true,false)=>write!(out," {p}//{n}"),(false,false)=>write!(out," {p}/{u}/{n}")}.map_err(|_|AssetExportError::Limit)?;
        }out.push('\n');if out.len()>256*1024*1024{return Err(AssetExportError::Limit);}
    }
    offset[0]+=g.positions.len();offset[1]+=g.uvs.len();offset[2]+=g.normals.len();Ok(())
}
pub struct STLExporter;
impl STLExporter{
    pub fn new()->Self{Self}
    pub fn parse_geometry(&self,g:&BufferGeometry,binary:bool)->Result<Vec<u8>,AssetExportError>{stl(&[g],binary)}
    pub fn parse(&self,scene:&Scene,binary:bool)->Result<Vec<u8>,AssetExportError>{let mesh=packed(scene)?;let geometry:Vec<_>=mesh.primitives.iter().map(|p|&p.geometry).collect();stl(&geometry,binary)}
}
fn stl(geometry:&[&BufferGeometry],binary:bool)->Result<Vec<u8>,AssetExportError>{
    let mut count=0usize;for g in geometry{g.validate()?;count=count.checked_add(g.indices.len()/3).filter(|&n|n<=4_000_000).ok_or(AssetExportError::Limit)?;}
    // STL intentionally does not represent UV/color/material metadata.
    let mut bytes=Vec::new();let mut text=String::new();
    if binary{bytes.resize(80,0);bytes.extend((count as u32).to_le_bytes());}else{text.push_str("solid lutinrs_three\n");}
    for g in geometry{for &[a,b,c] in g.indices.as_chunks::<3>().0{
        let[a,b,c]=[a,b,c].map(|i|g.positions[i as usize]);let n=(b-a).cross(c-a).normalized();if n==Vector3::ZERO{return Err(AssetExportError::InvalidValue);}
        if binary{for v in [n,a,b,c]{for f in v.to_array(){bytes.extend(f.to_le_bytes());}}bytes.extend([0,0]);}
        else{
            writeln!(&mut text,"  facet normal {} {} {}\n    outer loop",n.x,n.y,n.z).map_err(|_|AssetExportError::Limit)?;
            for v in [a,b,c]{writeln!(&mut text,"      vertex {} {} {}",v.x,v.y,v.z).map_err(|_|AssetExportError::Limit)?;}
            text.push_str("    endloop\n  endfacet\n");if text.len()>256*1024*1024{return Err(AssetExportError::Limit);}
        }
    }}
    if binary{Ok(bytes)}else{text.push_str("endsolid lutinrs_three\n");Ok(text.into_bytes())}
}
