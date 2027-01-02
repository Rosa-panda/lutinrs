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
        let scene=prepare_gltf_scene(scene,options)?;
        if options.binary{Ok(GltfOutput::Binary(crate::export_glb_with_options(scene.as_ref(),container)?))}
        else{Ok(GltfOutput::Json(crate::export_gltf_json_with_options(scene.as_ref(),&options.buffer_uri,container)?))}
    }

    /// Class-level multi-scene counterpart of r188 processInputAsync.
    /// Preserve actual single-scene options and one shared resource writer.
    pub fn parse_scenes(
        &self,scenes:&[crate::GltfSceneInput<'_>],default_scene:Option<usize>,options:&GltfExportOptions,
    )->Result<GltfOutput,AssetExportError>{
        self.parse_scenes_with_container_options(scenes,default_scene,options,crate::GltfContainerOptions::default())
    }
    pub fn parse_scenes_with_container_options<'a>(
        &self,scenes:&[crate::GltfSceneInput<'a>],default_scene:Option<usize>,options:&GltfExportOptions,
        container:crate::GltfContainerOptions,
    )->Result<GltfOutput,AssetExportError>{
        let prepare=|scene:&'a Scene|prepare_gltf_scene(scene,options);
        if options.binary{
            Ok(GltfOutput::Binary(crate::glb::export_glb_scenes_prepared(scenes,default_scene,container,prepare)?))
        }else{
            Ok(GltfOutput::Json(crate::glb::export_gltf_json_scenes_prepared(scenes,default_scene,&options.buffer_uri,container,prepare)?))
        }
    }
}
fn prepare_gltf_scene<'a>(scene:&'a Scene,options:&GltfExportOptions)->Result<std::borrow::Cow<'a,Scene>,AssetExportError>{
        // Fast path: the normal visible-only export does not clone geometry
        // when all nodes/instances are visible and no TRS conversion or size
        // preflight was requested.
        let mut needs_copy=options.trs||options.max_texture_size.is_some();
        if options.only_visible{scene.traverse(|n,_|{if !n.object().visible{needs_copy=true;}match n{
            Node::Instanced(m) if m.instances.iter().any(|o|!o.visible)=>needs_copy=true,
            Node::Additional(a) if matches!(a.as_ref(),crate::AdditionalObject::Batched(m) if m.instances.iter().flatten().any(|i|!i.object.visible))=>needs_copy=true,
            Node::Additional(a) if matches!(a.as_ref(),crate::AdditionalObject::TypedInstanced(m) if m.instances.iter().any(|i|!i.visible))=>needs_copy=true,
            _=>{}
        }});}
        if !needs_copy{return Ok(std::borrow::Cow::Borrowed(scene));}
        let mut copy=scene.clone();let mut count=0usize;
        fn normalize(o:&mut crate::Object3D,trs:bool)->Result<(),AssetExportError>{
            if trs&&!o.matrix_auto_update{let(p,q,s)=o.matrix.decompose()?;o.position=o.authored_position_from_matrix(o.matrix,p)?;o.rotation=crate::Euler::from_quaternion_order(q,crate::EulerOrder::XYZ);o.scale=s;o.matrix_auto_update=true;}Ok(())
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
                    crate::AdditionalObject::TypedInstanced(m)=>{
                        for p in &m.materials{textures(p,opt.max_texture_size)?;}
                        if opt.only_visible{
                            let mut colors=std::mem::take(&mut m.instance_colors);let mut weights=std::mem::take(&mut m.morph_weights);
                            for (old,instance) in std::mem::take(&mut m.instances).into_iter().enumerate(){if instance.visible{
                                let id=m.instances.len();m.instances.push(instance);
                                if let Some(c)=colors.remove(&old){m.instance_colors.insert(id,c);}if let Some(w)=weights.remove(&old){m.morph_weights.insert(id,w);}
                            }}
                        }
                        for instance in &mut m.instances{normalize(instance,opt.trs)?;}
                    },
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
        Ok(std::borrow::Cow::Owned(copy))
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
pub(crate) fn obj_geometry(out:&mut String,g:&BufferGeometry,name:&str,mat:&str,colors:bool,offset:&mut[usize;3])->Result<(),AssetExportError>{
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

/// Native mixed OBJ document export preserving ordered authored object/group/
/// material/smoothing runs and typed line/point parts. External material
/// references are returned as text only; no file is fetched or written.
impl OBJExporter{
    pub fn parse_mixed_document(&self,doc:&crate::ObjMixedDocument,include_vertex_colors:bool)->Result<String,AssetExportError>{
        use crate::{ObjAuxPrimitive,ObjRecordRef,Color};
        let mut out=String::new();
        let name=|value:&str|->Result<(),AssetExportError>{
            // OBJ token-level escaping is not standardized across readers.
            // Reject control/comment/continuation characters rather than
            // writing something that the paired parser interprets differently.
            if value.len()>4096||value.chars().any(|c|c.is_control()||c=='#'||c=='\\'){return Err(AssetExportError::InvalidValue);}Ok(())
        };
        if doc.material_libraries.len()>256||doc.material_names.len()>1024{return Err(AssetExportError::Limit);}
        for lib in &doc.material_libraries{
            name(lib)?;if lib.is_empty()||lib.chars().any(char::is_whitespace){return Err(AssetExportError::InvalidValue);}
            writeln!(out,"mtllib {lib}").map_err(|_|AssetExportError::Limit)?;
        }
        let mut offsets=[0usize;3];
        let mut last_object=None::<usize>;let mut last_name=String::new();let mut last_group=Vec::<String>::new();let mut last_material=0usize;let mut last_smoothing=None::<u32>;
        let mut seen_surface=vec![false;doc.surfaces.as_ref().map_or(0,|d|d.parts.len())];let mut seen_aux=vec![false;doc.auxiliary.len()];
        if doc.sequence.len()!=seen_surface.len()+seen_aux.len()||doc.sequence.len()>1024||doc.material_names.first()!=Some(&None){return Err(AssetExportError::InvalidValue);}
        if let Some(s)=&doc.surfaces{
            s.geometry.validate()?;
            if s.geometry.positions.len()>4_000_000||s.geometry.indices.len()>12_000_000{return Err(AssetExportError::Limit);}
            if s.material_names!=doc.material_names||s.material_libraries!=doc.material_libraries{return Err(AssetExportError::InvalidValue);}
            let mut at=0;for p in &s.parts{
                if p.start!=at||p.count==0||p.count%3!=0{return Err(AssetExportError::InvalidValue);}
                at=at.checked_add(p.count).ok_or(AssetExportError::Limit)?;
            }
            if at!=s.geometry.indices.len(){return Err(AssetExportError::InvalidValue);}
        }
        for record in &doc.sequence{
            let (id,object,groups,material,smoothing)=match *record{
                ObjRecordRef::Surface(i)=>{
                    let p=doc.surfaces.as_ref().and_then(|s|s.parts.get(i)).ok_or(AssetExportError::InvalidValue)?;
                    if *seen_surface.get(i).ok_or(AssetExportError::InvalidValue)?{return Err(AssetExportError::InvalidValue);}seen_surface[i]=true;
                    (p.object_index,&p.object_name,&p.group_names,p.material_index,p.smoothing_group)
                },
                ObjRecordRef::Auxiliary(i)=>{
                    let p=doc.auxiliary.get(i).ok_or(AssetExportError::InvalidValue)?;
                    if seen_aux[i]{return Err(AssetExportError::InvalidValue);}seen_aux[i]=true;
                    (p.object_index,&p.object_name,&p.group_names,p.material_index,None)
                },
            };
            if last_object.is_some_and(|last|id<last){return Err(AssetExportError::InvalidValue);}
            if last_object!=Some(id){
                name(object)?;writeln!(out,"o {object}").map_err(|_|AssetExportError::Limit)?;
                last_object=Some(id);last_name.clone_from(object);
            }else if &last_name!=object{return Err(AssetExportError::InvalidValue);}
            if groups.len()>64{return Err(AssetExportError::Limit);}
            if &last_group!=groups{
                out.push('g');for g in groups{name(g)?;if g.is_empty()||g.chars().any(char::is_whitespace){return Err(AssetExportError::InvalidValue);}write!(out," {g}").map_err(|_|AssetExportError::Limit)?;}out.push('\n');last_group.clone_from(groups);
            }
            let material_name=doc.material_names.get(material).ok_or(AssetExportError::InvalidValue)?;
            if material!=last_material{
                let mat=material_name.as_ref().ok_or(AssetExportError::Unsupported("resetting OBJ default material after named material"))?;
                name(mat)?;if mat.is_empty(){return Err(AssetExportError::InvalidValue);}
                writeln!(out,"usemtl {mat}").map_err(|_|AssetExportError::Limit)?;last_material=material;
            }
            if matches!(record,ObjRecordRef::Surface(_))&&smoothing!=last_smoothing{
                if let Some(s)=smoothing{if s==0{return Err(AssetExportError::InvalidValue);}writeln!(out,"s {s}").map_err(|_|AssetExportError::Limit)?;}
                else{out.push_str("s off\n");}last_smoothing=smoothing;
            }
            match *record{
                ObjRecordRef::Surface(i)=>{
                    let s=doc.surfaces.as_ref().expect("validated");let p=&s.parts[i];let g=&s.geometry;
                    let end=p.start+p.count;if offsets[0].checked_add(p.count).is_none_or(|n|n>4_000_000){return Err(AssetExportError::Limit);}
                    // Every authored face corner receives its own vertex; no
                    // lossy re-weld of normal or UV seams.
                    for &j in &g.indices[p.start..end]{
                        let j=j as usize;let v=g.positions[j];write!(out,"v {} {} {}",v.x,v.y,v.z).map_err(|_|AssetExportError::Limit)?;
                        if include_vertex_colors&&!g.colors.is_empty(){
                            let c=obj_color(g.colors[j])?;write!(out," {} {} {}",c.r,c.g,c.b).map_err(|_|AssetExportError::Limit)?;
                        }out.push('\n');if out.len()>256*1024*1024{return Err(AssetExportError::Limit);}
                    }
                    if !g.uvs.is_empty(){for &j in &g.indices[p.start..end]{let v=g.uvs[j as usize];writeln!(out,"vt {} {}",v.x,v.y).map_err(|_|AssetExportError::Limit)?;if out.len()>256*1024*1024{return Err(AssetExportError::Limit);}}}
                    if !g.normals.is_empty(){for &j in &g.indices[p.start..end]{let v=g.normals[j as usize];writeln!(out,"vn {} {} {}",v.x,v.y,v.z).map_err(|_|AssetExportError::Limit)?;if out.len()>256*1024*1024{return Err(AssetExportError::Limit);}}}
                    for j in (0..p.count).step_by(3){out.push('f');for k in 1..=3{
                        let v=offsets[0]+j+k;let uv=offsets[1]+j+k;let n=offsets[2]+j+k;
                        match(g.uvs.is_empty(),g.normals.is_empty()){
                            (true,true)=>write!(out," {v}"),(false,true)=>write!(out," {v}/{uv}"),(true,false)=>write!(out," {v}//{n}"),(false,false)=>write!(out," {v}/{uv}/{n}"),
                        }.map_err(|_|AssetExportError::Limit)?;
                    }out.push('\n');if out.len()>256*1024*1024{return Err(AssetExportError::Limit);}}
                    offsets[0]+=p.count;if !g.uvs.is_empty(){offsets[1]+=p.count;}if !g.normals.is_empty(){offsets[2]+=p.count;}
                },
                ObjRecordRef::Auxiliary(i)=>{
                    let aux=&doc.auxiliary[i];let g=&aux.geometry;g.validate().map_err(|_|AssetExportError::InvalidValue)?;
                    if !g.groups.is_empty()||!g.morph_attributes.is_empty()||g.attributes.keys().any(|k|!matches!(k.as_str(),"position"|"uv"|"color")){return Err(AssetExportError::Unsupported("OBJ auxiliary attributes"));}
                    let pos=g.get_attribute("position").ok_or(AssetExportError::InvalidValue)?;let uv=g.get_attribute("uv");
                    let color=g.get_attribute("color");let count=g.index.as_ref().map_or(pos.count(),Vec::len);
                    if count==0||count>4_000_000||offsets[0].checked_add(pos.count()).is_none_or(|n|n>4_000_000){return Err(AssetExportError::Limit);}
                    if g.draw_range.start!=0||g.draw_range.count.is_some_and(|n|n!=count)||uv.is_some_and(|u|u.item_size()!=2)||color.is_some_and(|c|!matches!(c.item_size(),3|4)){return Err(AssetExportError::InvalidValue);}
                    let read=|a:&crate::AttributeData,i,j|a.get_component(i,j).map_err(|_|AssetExportError::InvalidValue);
                    for j in 0..pos.count(){
                        write!(out,"v {} {} {}",read(pos,j,0)?,read(pos,j,1)?,read(pos,j,2)?).map_err(|_|AssetExportError::Limit)?;
                        if include_vertex_colors{if let Some(c)=color{
                            if c.item_size()==4&&read(c,j,3)?!=1.0{return Err(AssetExportError::Unsupported("OBJ per-vertex alpha"));}
                            let c=obj_color(Color::linear(read(c,j,0)?as f32,read(c,j,1)?as f32,read(c,j,2)?as f32))?;
                            write!(out," {} {} {}",c.r,c.g,c.b).map_err(|_|AssetExportError::Limit)?;
                        }}out.push('\n');if out.len()>256*1024*1024{return Err(AssetExportError::Limit);}
                    }
                    if let Some(uv)=uv{for j in 0..pos.count(){writeln!(out,"vt {} {}",read(uv,j,0)?,read(uv,j,1)?).map_err(|_|AssetExportError::Limit)?;if out.len()>256*1024*1024{return Err(AssetExportError::Limit);}}}
                    let vertex=|i:usize|g.index.as_ref().map_or(i,|v|v[i]as usize);
                    match aux.primitive{
                        ObjAuxPrimitive::Points=>{
                            if uv.is_some(){return Err(AssetExportError::Unsupported("OBJ points cannot retain texture coordinates"));}
                            // Use bounded record lengths instead of one giant list.
                            for start in (0..count).step_by(128){out.push('p');for i in start..(start+128).min(count){write!(out," {}",offsets[0]+vertex(i)+1).map_err(|_|AssetExportError::Limit)?;}out.push('\n');if out.len()>256*1024*1024{return Err(AssetExportError::Limit);}}
                        },
                        ObjAuxPrimitive::LineSegments=>{
                            if count%2!=0||count==0{return Err(AssetExportError::InvalidValue);}
                            for i in (0..count).step_by(2){out.push('l');for j in [vertex(i),vertex(i+1)]{
                                let p=offsets[0]+j+1;let t=offsets[1]+j+1;
                                if uv.is_some(){write!(out," {p}/{t}")}else{write!(out," {p}")}.map_err(|_|AssetExportError::Limit)?;
                            }out.push('\n');if out.len()>256*1024*1024{return Err(AssetExportError::Limit);}}
                        }
                    }
                    offsets[0]+=pos.count();if uv.is_some(){offsets[1]+=pos.count();}
                }
            }
            if offsets[0]>4_000_000||out.len()>256*1024*1024{return Err(AssetExportError::Limit);}
        }
        if seen_surface.contains(&false)||seen_aux.contains(&false){return Err(AssetExportError::InvalidValue);}
        Ok(out)
    }
}
fn obj_color(c:crate::Color)->Result<crate::Color,AssetExportError>{
    if c.to_array().iter().any(|x|!(0.0..=1.0).contains(x)){return Err(AssetExportError::InvalidValue);}
    Ok(ColorManagement::convert(c,ColorSpace::LinearSrgb,ColorSpace::Srgb))
}
