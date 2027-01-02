//! Extended local ASCII mesh authoring import. No MTL/resource resolution,
//! external file access, renderer, or scripts. Original implementation.
//! Reference: Wavefront Advanced Visualizer Object Files appendix B1
//! https://paulbourke.net/dataformats/obj/obj_spec.pdf
//! Library of Congress ASCII STL description:
//! https://www.loc.gov/preservation/digital/formats/fdd/fdd000506.shtml
//! Three.js r188 ef8cc6431ec0caea30aa9326dcf5d55d83f77391
//! examples/jsm/loaders/{OBJLoader,STLLoader}.js public format behavior.
use crate::{AttributeError,BufferAttribute,BufferGeometry,BufferGeometryData,Color,ColorManagement,ColorSpace,GeometryGroup,LoaderError,MeshCutError,OBJLoader,STLLoader,Vector2,Vector3};
use std::{borrow::Cow,collections::{BTreeMap,BTreeSet},iter::Enumerate,str::Lines};

const MAX_BYTES:usize=256*1024*1024;
const MAX_VERTICES:usize=1_000_000;
const MAX_LINE:usize=64*1024;
const MAX_NAME:usize=4096;
const MAX_PARTS:usize=1024;
const MAX_FACE:usize=256;
const MAX_POLYGON_WORK:usize=64_000_000;
const MAX_LIBRARIES:usize=256;
const MAX_GROUP_NAMES:usize=64;

type P=[f64;3];
fn d(v:Vector3)->P{[v.x as f64,v.y as f64,v.z as f64]}
fn add(a:P,b:P)->P{[a[0]+b[0],a[1]+b[1],a[2]+b[2]]}
fn sub(a:P,b:P)->P{[a[0]-b[0],a[1]-b[1],a[2]-b[2]]}
fn dot(a:P,b:P)->f64{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn cross(a:P,b:P)->P{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn unit(a:P,line:usize)->Result<Vector3,LoaderError>{
    let n=dot(a,a).sqrt();
    if n==0.0||!n.is_finite(){return Err(LoaderError::Malformed{line})}
    Ok(Vector3::new((a[0]/n) as f32,(a[1]/n) as f32,(a[2]/n) as f32))
}
fn normal(a:Vector3,b:Vector3,c:Vector3,line:usize)->Result<Vector3,LoaderError>{unit(cross(sub(d(b),d(a)),sub(d(c),d(a))),line)}
fn num(value:Option<&str>,line:usize)->Result<f32,LoaderError>{
    let token=value.ok_or(LoaderError::Malformed{line})?;
    if token.len()>128{return Err(LoaderError::Limit)}
    let n=token.parse::<f32>().map_err(|_|LoaderError::Malformed{line})?;
    if !n.is_finite(){return Err(LoaderError::NonFinite{line})}Ok(n)
}
fn vector3<'a>(w:&mut impl Iterator<Item=&'a str>,line:usize)->Result<Vector3,LoaderError>{
    Ok(Vector3::new(num(w.next(),line)?,num(w.next(),line)?,num(w.next(),line)?))
}
fn text(bytes:&[u8])->Result<&str,LoaderError>{
    if bytes.len()>MAX_BYTES{return Err(LoaderError::Limit)}
    let s=std::str::from_utf8(bytes).map_err(|_|LoaderError::InvalidUtf8)?;
    Ok(s.strip_prefix('\u{feff}').unwrap_or(s))
}
fn name(s:&str,line:usize)->Result<String,LoaderError>{
    if s.len()>MAX_NAME{return Err(LoaderError::Limit)}
    if s.chars().any(|c|c.is_control()){return Err(LoaderError::Malformed{line})}
    Ok(s.to_owned())
}
fn attrerr(e:AttributeError)->LoaderError{
    match e{AttributeError::Limit=>LoaderError::Limit,AttributeError::Geometry(e)=>LoaderError::Geometry(e),_=>LoaderError::Malformed{line:0}}
}
fn typed(g:BufferGeometry,groups:Vec<GeometryGroup>)->Result<BufferGeometryData,LoaderError>{
    g.validate()?;
    let BufferGeometry{positions,normals,uvs,colors,indices}=g;
    let mut data=BufferGeometryData::new();
    data.set_attribute("position",BufferAttribute::new(positions.into_iter().flat_map(|p|[p.x,p.y,p.z]).collect(),3,false).map_err(attrerr)?).map_err(attrerr)?;
    if !normals.is_empty(){data.set_attribute("normal",BufferAttribute::new(normals.into_iter().flat_map(|p|[p.x,p.y,p.z]).collect(),3,false).map_err(attrerr)?).map_err(attrerr)?;}
    if !uvs.is_empty(){data.set_attribute("uv",BufferAttribute::new(uvs.into_iter().flat_map(|p|[p.x,p.y]).collect(),2,false).map_err(attrerr)?).map_err(attrerr)?;}
    if !colors.is_empty(){data.set_attribute("color",BufferAttribute::new(colors.into_iter().flat_map(|p|p.to_array()).collect(),3,false).map_err(attrerr)?).map_err(attrerr)?;}
    data.set_index(Some(indices)).map_err(attrerr)?;
    data.groups=groups;data.validate().map_err(attrerr)?;Ok(data)
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct StlSolidRange{
    pub name:String,pub start:usize,pub count:usize,
}
#[derive(Clone,Debug,PartialEq)]
pub struct StlAsciiDocument{pub geometry:BufferGeometry,pub solids:Vec<StlSolidRange>}
impl StlAsciiDocument{
    /// Material slot i corresponds to solid i; ranges count index elements.
    pub fn into_geometry_data(self)->Result<BufferGeometryData,LoaderError>{
        let groups=self.solids.into_iter().enumerate().map(|(material_index,s)|GeometryGroup{start:s.start,count:s.count,material_index}).collect();
        typed(self.geometry,groups)
    }
    /// One native mesh per original ASCII solid, preserving the authored name.
    pub fn into_named_group(self,materials:&[crate::MeshStandardMaterial])->Result<crate::Group,LoaderError>{
        if self.solids.is_empty()||self.solids.len()>MAX_PARTS||self.solids.len()!=materials.len(){return Err(LoaderError::Malformed{line:0});}
        let mut end=0usize;for p in &self.solids{
            if p.start!=end||p.count==0||p.count%3!=0||p.name.len()>MAX_NAME{return Err(LoaderError::Malformed{line:0});}
            end=end.checked_add(p.count).ok_or(LoaderError::Limit)?;
        }
        if end!=self.geometry.indices.len(){return Err(LoaderError::Malformed{line:0});}
        let groups=self.solids.iter().enumerate().map(|(material_index,p)|GeometryGroup{start:p.start,count:p.count,material_index}).collect();
        let data=typed(self.geometry,groups)?;let mut result=data.to_material_group(materials).map_err(attrerr)?;
        if result.children.len()!=self.solids.len(){return Err(LoaderError::Malformed{line:0});}
        for (node,solid) in result.children.iter_mut().zip(self.solids){node.object_mut().name=solid.name;}
        Ok(result)
    }
}
fn stl_line<'a>(lines:&mut Enumerate<Lines<'a>>)->Result<Option<(usize,&'a str)>,LoaderError>{
    for (i,line) in lines.by_ref(){
        if line.len()>MAX_LINE{return Err(LoaderError::Limit)}
        let value=line.trim();
        if !value.is_empty(){return Ok(Some((i+1,value)))}
    }
    Ok(None)
}
fn stl_required<'a>(lines:&mut Enumerate<Lines<'a>>)->Result<(usize,&'a str),LoaderError>{
    stl_line(lines)?.ok_or(LoaderError::Malformed{line:0})
}
fn stl_words(lines:&mut Enumerate<Lines<'_>>,expected:&[&str])->Result<(),LoaderError>{
    let(line,row)=stl_required(lines)?;
    if !row.split_whitespace().eq(expected.iter().copied()){return Err(LoaderError::Malformed{line})}
    Ok(())
}
fn stl_vector(lines:&mut Enumerate<Lines<'_>>,tag:&str)->Result<Vector3,LoaderError>{
    let(line,row)=stl_required(lines)?;
    let mut w=row.split_whitespace();
    if w.next()!=Some(tag){return Err(LoaderError::Malformed{line})}
    let p=vector3(&mut w,line)?;
    if w.next().is_some(){return Err(LoaderError::Malformed{line})}
    Ok(p)
}
impl STLLoader{
    /// Strict line-record ASCII STL, with multiple named solids and exactly
    /// three vertices per facet. Stored facet normals are checked for finite
    /// values; actual flat normals are computed from winding, as in binary STL.
    /// No topology/manufacturability check or color/extension records.
    pub fn parse_ascii_grouped(&self,bytes:&[u8])->Result<StlAsciiDocument,LoaderError>{
        self.parse_ascii_grouped_with_normals(bytes,crate::StlNormalPolicy::Geometric)
    }
    pub(crate) fn parse_ascii_grouped_with_normals(&self,bytes:&[u8],policy:crate::StlNormalPolicy)->Result<StlAsciiDocument,LoaderError>{
        let src=text(bytes)?;let mut lines=src.lines().enumerate();
        let mut geometry=BufferGeometry::new();let mut solids=Vec::new();
        while let Some((line,row))=stl_line(&mut lines)?{
            if solids.len()>=MAX_PARTS{return Err(LoaderError::Limit)}
            let split=row.find(char::is_whitespace).unwrap_or(row.len());
            if &row[..split]!="solid"{return Err(LoaderError::Malformed{line})}
            let label=name(row[split..].trim(),line)?;
            let start=geometry.indices.len();
            loop{
                let(row_line,row)=stl_required(&mut lines)?;
                let split=row.find(char::is_whitespace).unwrap_or(row.len());
                match &row[..split]{
                    "endsolid"=>{
                        let end=row[split..].trim();
                        if !end.is_empty()&&end!=label{return Err(LoaderError::Malformed{line:row_line})}
                        if geometry.indices.len()==start{return Err(LoaderError::Malformed{line:row_line})}
                        solids.push(StlSolidRange{name:label,start,count:geometry.indices.len()-start});
                        break
                    }
                    "facet"=>{
                        let mut w=row.split_whitespace();w.next();
                        if w.next()!=Some("normal"){return Err(LoaderError::Malformed{line:row_line})}
                        let authored=vector3(&mut w,row_line)?;
                        if w.next().is_some(){return Err(LoaderError::Malformed{line:row_line})}
                        stl_words(&mut lines,&["outer","loop"])?;
                        let p=[stl_vector(&mut lines,"vertex")?,stl_vector(&mut lines,"vertex")?,stl_vector(&mut lines,"vertex")?];
                        stl_words(&mut lines,&["endloop"])?;
                        stl_words(&mut lines,&["endfacet"])?;
                        if geometry.positions.len()>MAX_VERTICES-3{return Err(LoaderError::Limit)}
                        let n=match policy{crate::StlNormalPolicy::Geometric=>normal(p[0],p[1],p[2],row_line)?,crate::StlNormalPolicy::PreserveAuthored=>authored};
                        for p in p{geometry.indices.push(geometry.positions.len() as u32);geometry.positions.push(p);geometry.normals.push(n);}
                    }
                    _=>return Err(LoaderError::Malformed{line:row_line}),
                }
            }
        }
        geometry.validate()?;Ok(StlAsciiDocument{geometry,solids})
    }
    pub fn parse_ascii(&self,bytes:&[u8])->Result<BufferGeometry,LoaderError>{Ok(self.parse_ascii_grouped(bytes)?.geometry)}
    /// Recognize binary STL by exact byte count first (a binary header can
    /// itself start with "solid"), otherwise recognize a plain text solid
    /// declaration. Calls the unchanged existing binary parse path.
    pub fn parse_auto(&self,bytes:&[u8])->Result<BufferGeometry,LoaderError>{
        if bytes.len()>MAX_BYTES{return Err(LoaderError::Limit)}
        if let Some(field)=bytes.get(80..84){
            let a:[u8;4]=field.try_into().map_err(|_|LoaderError::Malformed{line:0})?;
            let n=u32::from_le_bytes(a) as usize;
            if n.checked_mul(50).and_then(|n|n.checked_add(84))==Some(bytes.len()){return self.parse(bytes)}
        }
        if let Ok(s)=text(bytes){
            if s.split_whitespace().next()==Some("solid"){return self.parse_ascii(bytes)}
        }
        self.parse(bytes)
    }
}

// Logical OBJ records support the Wavefront backslash line continuation.
// Most physical lines borrow the input; only continued lines allocate.
struct LogicalLines<'a>{lines:Enumerate<Lines<'a>>}
impl<'a> LogicalLines<'a>{
    fn new(s:&'a str)->Self{Self{lines:s.lines().enumerate()}}
    fn physical(&mut self)->Result<Option<(usize,&'a str)>,LoaderError>{
        let Some((i,line))=self.lines.next()else{return Ok(None)};
        if line.len()>MAX_LINE{return Err(LoaderError::Limit)}
        Ok(Some((i+1,line.split('#').next().unwrap_or("").trim())))
    }
    fn next(&mut self)->Result<Option<(usize,Cow<'a,str>)>,LoaderError>{
        let Some((line,first))=self.physical()?else{return Ok(None)};
        if !first.ends_with('\\'){return Ok(Some((line,Cow::Borrowed(first))))}
        let mut buffer=String::new();let mut part=first;
        loop{
            if let Some(prefix)=part.strip_suffix('\\'){
                let n=buffer.len().checked_add(prefix.len()).and_then(|x|x.checked_add(1)).filter(|&x|x<=MAX_LINE).ok_or(LoaderError::Limit)?;
                buffer.try_reserve(n-buffer.len()).map_err(|_|LoaderError::Limit)?;
                buffer.push_str(prefix);buffer.push(' ');
                part=self.physical()?.ok_or(LoaderError::Malformed{line})?.1;
            }else{
                if buffer.len().checked_add(part.len()).filter(|&x|x<=MAX_LINE).is_none(){return Err(LoaderError::Limit)}
                buffer.push_str(part);return Ok(Some((line,Cow::Owned(buffer))))
            }
        }
    }
}
#[derive(Clone,Copy)]
struct Corner{p:usize,uv:Option<usize>,n:Option<usize>}
fn index(s:&str,len:usize,line:usize)->Result<usize,LoaderError>{
    let i=s.parse::<i64>().map_err(|_|LoaderError::Malformed{line})?;
    let i=if i>0{i-1}else if i<0{(len as i64).checked_add(i).ok_or(LoaderError::Malformed{line})?}else{return Err(LoaderError::Malformed{line})};
    if i<0||i>=len as i64{return Err(LoaderError::Malformed{line})}Ok(i as usize)
}
fn corner(s:&str,counts:[usize;3],line:usize)->Result<Corner,LoaderError>{
    let mut parts=s.split('/');
    let p=index(parts.next().ok_or(LoaderError::Malformed{line})?,counts[0],line)?;
    let u=parts.next();let n=parts.next();
    if parts.next().is_some()||u==Some("")&&n.is_none()||n==Some(""){
        return Err(LoaderError::Malformed{line})
    }
    let uv=match u{Some(x) if !x.is_empty()=>Some(index(x,counts[1],line)?),_=>None};
    let n=match n{Some(x)=>Some(index(x,counts[2],line)?),None=>None};
    Ok(Corner{p,uv,n})
}
/// Non-overlapping consecutive index runs. Group names may contain several
/// Wavefront group identifiers. Material slot 0 is the default/no-material
/// slot; named material slots are assigned in order of first usemtl declaration.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct ObjPart{
    pub object_index:usize,pub object_name:String,pub group_names:Vec<String>,pub material_index:usize,
    pub smoothing_group:Option<u32>,pub start:usize,pub count:usize,
}
#[derive(Clone,Debug,PartialEq)]
pub struct ObjDocument{
    pub geometry:BufferGeometry,pub parts:Vec<ObjPart>,pub material_names:Vec<Option<String>>,
    /// Opaque mtllib references only. They are not opened, resolved or loaded.
    pub material_libraries:Vec<String>,
}
impl ObjDocument{
    /// Flatten named parts into typed material groups. Retain parts and
    /// material_names separately if the caller needs the original labels.
    pub fn into_geometry_data(self)->Result<BufferGeometryData,LoaderError>{
        let groups=self.parts.into_iter().map(|p|GeometryGroup{start:p.start,count:p.count,material_index:p.material_index}).collect();
        typed(self.geometry,groups)
    }
    /// Materialize the authored object/part structure as an owned native
    /// group, using explicit materials in material_names slot order.
    /// One child mesh per authored part; object/group/smoothing labels are
    /// retained as names/metadata and no per-face topology is invented.
    pub fn into_named_group(self,materials:&[crate::MeshStandardMaterial])->Result<crate::Group,LoaderError>{
        if self.parts.len()>MAX_PARTS||self.material_names.len()!=materials.len()||self.parts.is_empty(){return Err(LoaderError::Malformed{line:0});}
        let mut end=0usize;let mut last=0usize;
        for (i,p) in self.parts.iter().enumerate(){
            if p.start!=end||p.count==0||p.count%3!=0||p.material_index>=materials.len()||(i>0&&p.object_index<last)||p.object_name.len()>MAX_NAME||p.group_names.len()>MAX_GROUP_NAMES||p.group_names.iter().any(|v|v.len()>MAX_NAME){return Err(LoaderError::Malformed{line:0});}
            end=end.checked_add(p.count).ok_or(LoaderError::Limit)?;last=p.object_index;
        }
        if end!=self.geometry.indices.len(){return Err(LoaderError::Malformed{line:0});}
        let groups=self.parts.iter().map(|p|GeometryGroup{start:p.start,count:p.count,material_index:p.material_index}).collect();
        let data=typed(self.geometry,groups)?;
        let meshes=data.to_material_group(materials).map_err(attrerr)?.children;
        if meshes.len()!=self.parts.len(){return Err(LoaderError::Malformed{line:0});}
        let mut root=crate::Group::new();let mut current=None::<(usize,crate::Group)>;
        for (p,mut mesh) in self.parts.into_iter().zip(meshes){
            if current.as_ref().is_none_or(|(n,_)|*n!=p.object_index){
                if let Some((_,g))=current.take(){root.add(g);}
                let mut g=crate::Group::new();g.name=p.object_name.clone();g.user_data.insert("obj.object_index".to_owned(),p.object_index.to_string());current=Some((p.object_index,g));
            }
            let (_,g)=current.as_mut().ok_or(LoaderError::Malformed{line:0})?;
            if g.name!=p.object_name{return Err(LoaderError::Malformed{line:0});}
            let object=mesh.object_mut();
            object.name=p.group_names.first().cloned().unwrap_or(p.object_name);
            for (i,name) in p.group_names.into_iter().enumerate(){object.user_data.insert(format!("obj.group.{i}"),name);}
            object.user_data.insert("obj.material_index".to_owned(),p.material_index.to_string());
            if let Some(s)=p.smoothing_group{object.user_data.insert("obj.smoothing_group".to_owned(),s.to_string());}
            g.add(mesh);
        }
        if let Some((_,g))=current.take(){root.add(g);}Ok(root)
    }
}
#[derive(Clone,Copy)]
struct PendingTriangle{corners:[Corner;3],flat:Vector3,smooth:Option<u32>,object_id:usize}
fn polygon(positions:&[Vector3],corners:&[Corner],line:usize,work:&mut usize)->Result<(P,Vector3,Vec<[usize;3]>),LoaderError>{
    if corners.len()<3{return Err(LoaderError::Malformed{line})}
    if corners.len()>MAX_FACE{return Err(LoaderError::Limit)}
    let n=corners.len();
    if n>3{
        let cost=n.checked_mul(n).and_then(|v|v.checked_mul(n)).ok_or(LoaderError::Limit)?;
        *work=work.checked_sub(cost).ok_or(LoaderError::Limit)?;
    }
    let mut used=BTreeSet::new();
    for c in corners{
        if !used.insert(c.p){return Err(LoaderError::Malformed{line})}
    }
    let origin=d(positions[corners[0].p]);
    let mut extent=0.0f64;let mut area=[0.0;3];
    for j in 0..n{
        let a=sub(d(positions[corners[j].p]),origin);
        let b=sub(d(positions[corners[(j+1)%n].p]),origin);
        area=add(area,cross(a,b));extent=extent.max(dot(a,a).sqrt());
    }
    let flat=unit(area,line)?;
    if extent==0.0{return Err(LoaderError::Malformed{line})}
    // Face normal derived from the complete authored ring; verify planarity
    // in f64 relative to face extent (f32 coordinates may have rounding).
    let area_len=dot(area,area).sqrt();
    let unit64=[area[0]/area_len,area[1]/area_len,area[2]/area_len];
    if corners.iter().any(|c|dot(unit64,sub(d(positions[c.p]),origin)).abs()>extent*1e-6){
        return Err(LoaderError::Unsupported{line})
    }
    if n==3{return Ok((area,flat,vec![[0,1,2]]))}
    // Drop the dominant axis, cyclic ordering gives the corresponding
    // positive axis; swap coordinates for a negative normal. Because the
    // projected coordinates are selected f32 components, vertices do not
    // gain conversion/rotation errors before the shared cap triangulator.
    let axis=(0..3).max_by(|&a,&b|unit64[a].abs().total_cmp(&unit64[b].abs())).ok_or(LoaderError::Malformed{line})?;
    let projected:Vec<_>=corners.iter().map(|c|{
        let p=positions[c.p];let components=[p.x,p.y,p.z];
        let(a,b)=(components[(axis+1)%3],components[(axis+2)%3]);
        if unit64[axis]>0.0{Vector2::new(a,b)}else{Vector2::new(b,a)}
    }).collect();
    let ring=(0..n).collect::<Vec<_>>();
    let triangles=crate::mesh_cut_cap::triangulate_cut_loops(&projected,&[ring]).map_err(|e|match e{
        MeshCutError::Limit=>LoaderError::Limit,
        MeshCutError::UnsupportedFeature(_)=>LoaderError::Unsupported{line},
        _=>LoaderError::Malformed{line},
    })?;
    for t in &triangles{
        let p=t.map(|i|positions[corners[i].p]);
        if dot(unit64,cross(sub(d(p[1]),d(p[0])),sub(d(p[2]),d(p[0]))))<=0.0{return Err(LoaderError::Malformed{line})}
    }
    Ok((area,flat,triangles))
}
impl OBJLoader{
    /// Geometry authoring subset: v/vt/vn, positive and relative negative
    /// references, simple planar triangle/quad/concave n-gon faces; object,
    /// group and usemtl runs; common normalized RGB extension on vertices.
    /// s off/0 gives flat generated normals and positive numeric s/on groups
    /// generate area-weighted normals for omitted vn, scoped by object.
    /// Explicit normals are normalized and take precedence.
    ///
    /// All referenced corners must consistently contain or omit UVs (mixed
    /// UV presence is unsupported). Missing vertex colors become white when
    /// any referenced vertex uses color. No line/point/freeform geometry,
    /// forward references, nonplanar faces, rational positions other than w=1,
    /// or external MTL loading. Default smoothing is off, per OBJ convention.
    pub fn parse_authoring(&self,bytes:&[u8])->Result<ObjDocument,LoaderError>{
        self.parse_mixed_impl(bytes,false)?.surfaces.ok_or(LoaderError::Geometry(crate::GeometryError::Empty))
    }
    /// Explicit native mesh/line/point loader. Legacy triangle authoring
    /// remains strict; mixed geometry is retained in typed separate parts.
    pub fn parse_mixed(&self,bytes:&[u8])->Result<ObjMixedDocument,LoaderError>{self.parse_mixed_impl(bytes,true)}
    fn parse_mixed_impl(&self,bytes:&[u8],allow_mixed:bool)->Result<ObjMixedDocument,LoaderError>{
        let src=text(bytes)?;let mut lines=LogicalLines::new(src);
        let mut positions=Vec::<Vector3>::new();let mut colors=Vec::<Option<Color>>::new();
        let mut uvs=Vec::<Vector2>::new();let mut normals=Vec::<Vector3>::new();
        let mut triangles=Vec::<PendingTriangle>::new();let mut parts=Vec::<ObjPart>::new();
        let mut auxiliary=Vec::<ObjAuxPart>::new();let mut aux_vertices=0usize;let mut sequence=Vec::<ObjRecordRef>::new();
        let mut material_names=vec![None];let mut material_slots=BTreeMap::<String,usize>::new();
        let mut libraries=Vec::<String>::new();
        let mut object_name=String::new();let mut object_id=0usize;let mut group_names=Vec::<String>::new();
        let mut material_index=0usize;let mut smoothing=None::<u32>;
        let mut accumulated=BTreeMap::<(usize,u32,usize),P>::new();
        let mut with_uv=None::<bool>;let mut any_color=false;let mut work=MAX_POLYGON_WORK;let mut label_bytes=0usize;
        while let Some((line,row))=lines.next()?{
            let row=row.trim();let split=row.find(char::is_whitespace).unwrap_or(row.len());
            let tag=&row[..split];let tail=row[split..].trim();let mut w=tail.split_whitespace();
            match tag{
                ""=>{},
                "v"=>{
                    if positions.len()>=MAX_VERTICES{return Err(LoaderError::Limit)}
                    let p=vector3(&mut w,line)?;
                    let mut extra=[0.0;3];let mut count=0usize;
                    for value in w{
                        if count>=3{return Err(LoaderError::Unsupported{line})}
                        extra[count]=num(Some(value),line)?;count+=1;
                    }
                    let color=match count{
                        0=>None,1 if extra[0]==1.0=>None,
                        3=>{
                            if extra.iter().any(|&x|!(0.0..=1.0).contains(&x)){return Err(LoaderError::Malformed{line})}
                            Some(ColorManagement::convert(Color::linear(extra[0],extra[1],extra[2]),ColorSpace::Srgb,ColorSpace::LinearSrgb))
                        }
                        _=>return Err(LoaderError::Unsupported{line}),
                    };
                    positions.push(p);colors.push(color);
                }
                "vt"=>{
                    if uvs.len()>=MAX_VERTICES{return Err(LoaderError::Limit)}
                    let u=num(w.next(),line)?;
                    let v=w.next().map(|s|num(Some(s),line)).transpose()?.unwrap_or(0.0);
                    if let Some(z)=w.next(){if num(Some(z),line)?!=0.0{return Err(LoaderError::Unsupported{line})}}
                    if w.next().is_some(){return Err(LoaderError::Unsupported{line})}
                    uvs.push(Vector2::new(u,v));
                }
                "vn"=>{
                    if normals.len()>=MAX_VERTICES{return Err(LoaderError::Limit)}
                    let p=vector3(&mut w,line)?;
                    if w.next().is_some(){return Err(LoaderError::Malformed{line})}
                    normals.push(unit(d(p),line)?);
                }
                "f"=>{
                    let mut corners=Vec::new();
                    for token in w{
                        if corners.len()>=MAX_FACE{return Err(LoaderError::Limit)}
                        let c=corner(token,[positions.len(),uvs.len(),normals.len()],line)?;
                        let has_uv=c.uv.is_some();
                        if with_uv.is_some_and(|old|old!=has_uv){return Err(LoaderError::Unsupported{line})}
                        with_uv=Some(has_uv);any_color|=colors[c.p].is_some();
                        corners.push(c);
                    }
                    let(area,flat,faces)=polygon(&positions,&corners,line,&mut work)?;
                    let start=triangles.len()*3;
                    let count=faces.len().checked_mul(3).ok_or(LoaderError::Limit)?;
                    if start.checked_add(count).filter(|&n|n<=MAX_VERTICES).is_none(){return Err(LoaderError::Limit)}
                    if let Some(s)=smoothing{
                        for c in &corners{
                            let sum=accumulated.entry((object_id,s,c.p)).or_insert([0.0;3]);
                            *sum=add(*sum,area);
                        }
                    }
                    let same=parts.last().is_some_and(|p|p.object_index==object_id&&p.object_name==object_name&&p.group_names==group_names&&p.material_index==material_index&&p.smoothing_group==smoothing)&&(!allow_mixed||matches!(sequence.last(),Some(ObjRecordRef::Surface(_))));
                    if same{parts.last_mut().ok_or(LoaderError::Malformed{line})?.count+=count;}
                    else{
                        if parts.len()+auxiliary.len()>=MAX_PARTS{return Err(LoaderError::Limit)}
                        let names=group_names.iter().try_fold(object_name.len(),|n,v|n.checked_add(v.len())).ok_or(LoaderError::Limit)?;
                        label_bytes=label_bytes.checked_add(names).filter(|&n|n<=4*1024*1024).ok_or(LoaderError::Limit)?;
                        if allow_mixed{sequence.push(ObjRecordRef::Surface(parts.len()));}
                        parts.push(ObjPart{object_index:object_id,object_name:object_name.clone(),group_names:group_names.clone(),material_index,smoothing_group:smoothing,start,count});
                    }
                    for t in faces{triangles.push(PendingTriangle{corners:t.map(|i|corners[i]),flat,smooth:smoothing,object_id});}
                }
                "l"|"p" if allow_mixed=>{
                    if auxiliary.len()+parts.len()>=MAX_PARTS{return Err(LoaderError::Limit);}
                    let primitive=if tag=="l"{ObjAuxPrimitive::LineSegments}else{ObjAuxPrimitive::Points};
                    let mut refs=Vec::new();
                    for token in w{
                        if refs.len()>=MAX_VERTICES{return Err(LoaderError::Limit);}
                        let c=corner(token,[positions.len(),uvs.len(),normals.len()],line)?;
                        if c.n.is_some()||primitive==ObjAuxPrimitive::Points&&c.uv.is_some(){return Err(LoaderError::Unsupported{line});}
                        refs.push(c);
                    }
                    if refs.is_empty()||primitive==ObjAuxPrimitive::LineSegments&&refs.len()<2{return Err(LoaderError::Malformed{line});}
                    aux_vertices=aux_vertices.checked_add(refs.len()).filter(|&n|n<=MAX_VERTICES).ok_or(LoaderError::Limit)?;
                    if aux_vertices.checked_add(triangles.len()*3).is_none_or(|n|n>MAX_VERTICES){return Err(LoaderError::Limit);}
                    let names=group_names.iter().try_fold(object_name.len(),|n,v|n.checked_add(v.len())).ok_or(LoaderError::Limit)?;
                    label_bytes=label_bytes.checked_add(names).filter(|&n|n<=4*1024*1024).ok_or(LoaderError::Limit)?;
                    let geometry=aux_geometry(&refs,primitive,&positions,&uvs,&colors,line)?;
                    sequence.push(ObjRecordRef::Auxiliary(auxiliary.len()));
                    auxiliary.push(ObjAuxPart{object_index:object_id,object_name:object_name.clone(),group_names:group_names.clone(),material_index,primitive,geometry});
                }
                "o"=>{
                    object_name=name(tail,line)?;
                    object_id=object_id.checked_add(1).filter(|&n|n<=MAX_PARTS).ok_or(LoaderError::Limit)?;
                }
                "g"=>{
                    group_names.clear();
                    for value in w{
                        if group_names.len()>=MAX_GROUP_NAMES{return Err(LoaderError::Limit)}
                        let value=name(value,line)?;
                        if group_names.contains(&value){return Err(LoaderError::Malformed{line})}
                        group_names.push(value);
                    }
                }
                "usemtl"=>{
                    if tail.is_empty(){return Err(LoaderError::Malformed{line})}
                    let value=name(tail,line)?;
                    material_index=if let Some(&i)=material_slots.get(&value){i}else{
                        if material_names.len()>=MAX_PARTS{return Err(LoaderError::Limit)}
                        let i=material_names.len();material_slots.insert(value.clone(),i);material_names.push(Some(value));i
                    };
                }
                "mtllib"=>{
                    let start=libraries.len();
                    for value in w{
                        if libraries.len()>=MAX_LIBRARIES{return Err(LoaderError::Limit)}
                        libraries.push(name(value,line)?);
                    }
                    if libraries.len()==start{return Err(LoaderError::Malformed{line})}
                }
                "s"=>{
                    smoothing=match w.next(){
                        Some("off"|"0")=>None,Some("on")=>Some(1),
                        Some(v)=>{let n=v.parse::<u32>().map_err(|_|LoaderError::Malformed{line})?;if n==0{None}else{Some(n)}},
                        None=>return Err(LoaderError::Malformed{line}),
                    };
                    if w.next().is_some(){return Err(LoaderError::Malformed{line})}
                }
                _=>return Err(LoaderError::Unsupported{line}),
            }
        }
        let mut geometry=BufferGeometry::new();
        let output=triangles.len().checked_mul(3).filter(|&n|n.checked_add(aux_vertices).is_some_and(|n|n<=MAX_VERTICES)).ok_or(LoaderError::Limit)?;
        geometry.positions.try_reserve_exact(output).map_err(|_|LoaderError::Limit)?;
        geometry.normals.try_reserve_exact(output).map_err(|_|LoaderError::Limit)?;
        geometry.indices.try_reserve_exact(output).map_err(|_|LoaderError::Limit)?;
        if with_uv==Some(true){geometry.uvs.try_reserve_exact(output).map_err(|_|LoaderError::Limit)?;}
        if any_color{geometry.colors.try_reserve_exact(output).map_err(|_|LoaderError::Limit)?;}
        for t in triangles{
            for c in t.corners{
                let n=if let Some(i)=c.n{normals[i]}else if let Some(s)=t.smooth{
                    unit(*accumulated.get(&(t.object_id,s,c.p)).ok_or(LoaderError::Malformed{line:0})?,0)?
                }else{t.flat};
                geometry.indices.push(geometry.positions.len() as u32);
                geometry.positions.push(positions[c.p]);geometry.normals.push(n);
                if let Some(i)=c.uv{geometry.uvs.push(uvs[i]);}
                if any_color{geometry.colors.push(colors[c.p].unwrap_or(Color::WHITE));}
            }
        }
        let surfaces=if geometry.positions.is_empty(){None}else{
            geometry.validate()?;
            let names=if allow_mixed{material_names.clone()}else{std::mem::take(&mut material_names)};
            let libs=if allow_mixed{libraries.clone()}else{std::mem::take(&mut libraries)};
            Some(ObjDocument{geometry,parts,material_names:names,material_libraries:libs})
        };
        // Like r188, a vertex-only OBJ can be used as a point cloud.
        if allow_mixed&&surfaces.is_none()&&auxiliary.is_empty()&&!positions.is_empty(){
            let refs:Vec<_>=(0..positions.len()).map(|p|Corner{p,uv:None,n:None}).collect();
            let geometry=aux_geometry(&refs,ObjAuxPrimitive::Points,&positions,&uvs,&colors,0)?;
            sequence.push(ObjRecordRef::Auxiliary(auxiliary.len()));
            auxiliary.push(ObjAuxPart{object_index:object_id,object_name,group_names,material_index,primitive:ObjAuxPrimitive::Points,geometry});
        }
        if surfaces.is_none()&&auxiliary.is_empty(){return Err(LoaderError::Geometry(crate::GeometryError::Empty));}
        Ok(ObjMixedDocument{surfaces,auxiliary,sequence,material_names,material_libraries:libraries})
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ObjAuxPrimitive{LineSegments,Points}
#[derive(Clone,Debug,PartialEq)]
pub struct ObjAuxPart{
    pub object_index:usize,pub object_name:String,pub group_names:Vec<String>,
    pub material_index:usize,pub primitive:ObjAuxPrimitive,pub geometry:BufferGeometryData,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ObjRecordRef{Surface(usize),Auxiliary(usize)}
#[derive(Clone,Debug,PartialEq)]
pub struct ObjMixedDocument{
    pub surfaces:Option<ObjDocument>,pub auxiliary:Vec<ObjAuxPart>,pub sequence:Vec<ObjRecordRef>,
    pub material_names:Vec<Option<String>>,pub material_libraries:Vec<String>,
}
// One owned record with its original labels and sequence position. The
// output group follows OBJ record order, even when triangle parts and
// line/point parts alternate within one authored object.
struct OwnedObjRecord{
    object_index:usize,object_name:String,group_names:Vec<String>,material_index:usize,
    smoothing_group:Option<u32>,kind:&'static str,node:crate::Node,
}
fn obj_aux_material(source:&crate::MeshStandardMaterial,primitive:ObjAuxPrimitive,named:bool,colors:bool)->crate::MeshStandardMaterial{
    use crate::{MaterialModel,MeshStandardMaterial,MaterialTextures};
    let already_correct=match primitive{
        ObjAuxPrimitive::LineSegments=>matches!(&source.model,MaterialModel::LineBasic{..}|MaterialModel::LineDashed{..}),
        ObjAuxPrimitive::Points=>matches!(&source.model,MaterialModel::Points{..}),
    };
    if already_correct{
        let mut out=source.clone();out.vertex_colors=colors;return out;
    }
    // r188 OBJLoader adapts mesh materials to primitive-specific shading;
    // generic rendering options/color/opacity survive, not mesh-only maps.
    // Point conversion retains the source diffuse sprite map. The unnamed
    // default point material has size 1, a converted named one has size 10.
    let (model,maps)=match primitive{
        ObjAuxPrimitive::LineSegments=>(MaterialModel::LineBasic{linewidth:1.0},MaterialTextures::default()),
        ObjAuxPrimitive::Points=>(MaterialModel::Points{size:if named{10.0}else{1.0},size_attenuation:false},MaterialTextures{map:source.maps.map.clone(),..Default::default()}),
    };
    MeshStandardMaterial{
        name:source.name.clone(),color:source.color,opacity:source.opacity,transparent:source.transparent,
        double_sided:source.double_sided,vertex_colors:colors,options:source.options.clone(),model,maps,..Default::default()
    }
}
impl ObjMixedDocument{
    /// Instantiate the complete static OBJ (triangles, segments and points)
    /// with caller-provided materials indexed by material_names. Retain
    /// authored object/part order and group/smoothing metadata; index/UV/color
    /// data is handled through the existing native typed-geometry adapters.
    /// No material-library filename or texture resource is opened here.
    pub fn into_named_group(self,materials:&[crate::MeshStandardMaterial])->Result<crate::Group,LoaderError>{
        let Self{surfaces,auxiliary,sequence,material_names,material_libraries}=self;
        let surface_count=surfaces.as_ref().map_or(0,|s|s.parts.len());
        let count=surface_count.checked_add(auxiliary.len()).ok_or(LoaderError::Limit)?;
        if count>MAX_PARTS||material_names.len()>MAX_PARTS||material_libraries.len()>MAX_LIBRARIES{return Err(LoaderError::Limit);}
        if count==0||sequence.len()!=count||materials.len()!=material_names.len()||material_names.first()!=Some(&None){return Err(LoaderError::Malformed{line:0});}
        let mut vertices=surfaces.as_ref().map_or(0,|s|s.geometry.positions.len());
        for p in &auxiliary{
            vertices=vertices.checked_add(p.geometry.vertex_count().map_err(attrerr)?).filter(|&v|v<=MAX_VERTICES).ok_or(LoaderError::Limit)?;
        }
        if vertices>MAX_VERTICES{return Err(LoaderError::Limit);}
        let mut surface_records=Vec::<Option<OwnedObjRecord>>::with_capacity(surface_count);
        if let Some(s)=surfaces{
            if s.parts.is_empty()||s.material_names!=material_names||s.material_libraries!=material_libraries{return Err(LoaderError::Malformed{line:0});}
            let mut end=0usize;let mut groups=Vec::with_capacity(s.parts.len());
            for p in &s.parts{
                if p.start!=end||p.count==0||p.count%3!=0||p.material_index>=materials.len(){return Err(LoaderError::Malformed{line:0});}
                end=end.checked_add(p.count).ok_or(LoaderError::Limit)?;
                groups.push(GeometryGroup{start:p.start,count:p.count,material_index:p.material_index});
            }
            if end!=s.geometry.indices.len(){return Err(LoaderError::Malformed{line:0});}
            let colors=!s.geometry.colors.is_empty();
            let mut material_slots=materials.to_vec();for material in &mut material_slots{material.vertex_colors=colors;}
            let data=typed(s.geometry,groups)?;
            let nodes=data.to_material_group(&material_slots).map_err(attrerr)?.children;
            if nodes.len()!=s.parts.len(){return Err(LoaderError::Malformed{line:0});}
            for (p,node) in s.parts.into_iter().zip(nodes){
                surface_records.push(Some(OwnedObjRecord{object_index:p.object_index,object_name:p.object_name,group_names:p.group_names,
                    material_index:p.material_index,smoothing_group:p.smoothing_group,kind:"triangles",node}));
            }
        }
        let mut aux_records=Vec::<Option<OwnedObjRecord>>::with_capacity(auxiliary.len());
        for p in auxiliary{
            let material=materials.get(p.material_index).ok_or(LoaderError::Malformed{line:0})?;
            let color=p.geometry.get_attribute("color").is_some();
            let material=obj_aux_material(material,p.primitive,material_names[p.material_index].is_some(),color);
            let (node,kind)=match p.primitive{
                ObjAuxPrimitive::LineSegments=>{
                    let line=crate::TypedLine::new(p.geometry,material,crate::LineTopology::Segments).map_err(|_|LoaderError::Malformed{line:0})?;
                    (line.to_node().map_err(|_|LoaderError::Malformed{line:0})?,"lines")
                }
                ObjAuxPrimitive::Points=>{
                    let points=crate::TypedPoints::new(p.geometry,material).map_err(|_|LoaderError::Malformed{line:0})?;
                    (points.to_points().map_err(|_|LoaderError::Malformed{line:0})?.into(),"points")
                }
            };
            aux_records.push(Some(OwnedObjRecord{object_index:p.object_index,object_name:p.object_name,group_names:p.group_names,
                material_index:p.material_index,smoothing_group:None,kind,node}));
        }
        let mut root=crate::Group::new();let mut current=None::<(usize,crate::Group)>;let mut label_bytes=0usize;
        for record in sequence{
            let mut record=match record{
                ObjRecordRef::Surface(i)=>surface_records.get_mut(i),
                ObjRecordRef::Auxiliary(i)=>aux_records.get_mut(i),
            }.and_then(Option::take).ok_or(LoaderError::Malformed{line:0})?;
            if record.object_name.len()>MAX_NAME||record.group_names.len()>MAX_GROUP_NAMES||record.group_names.iter().any(|n|n.len()>MAX_NAME)||
                record.material_index>=materials.len()||record.smoothing_group==Some(0){return Err(LoaderError::Malformed{line:0});}
            let names=record.group_names.iter().try_fold(record.object_name.len(),|n,v|n.checked_add(v.len())).ok_or(LoaderError::Limit)?;
            label_bytes=label_bytes.checked_add(names).filter(|&n|n<=4*1024*1024).ok_or(LoaderError::Limit)?;
            if current.as_ref().is_some_and(|(i,_)|record.object_index<*i){return Err(LoaderError::Malformed{line:0});}
            if current.as_ref().is_none_or(|(i,_)|*i!=record.object_index){
                if let Some((_,group))=current.take(){root.add(group);}
                let mut group=crate::Group::new();group.name=record.object_name.clone();group.user_data.insert("obj.object_index".to_owned(),record.object_index.to_string());
                current=Some((record.object_index,group));
            }
            let (_,group)=current.as_mut().ok_or(LoaderError::Malformed{line:0})?;
            if group.name!=record.object_name{return Err(LoaderError::Malformed{line:0});}
            let object=record.node.object_mut();object.name=record.group_names.first().cloned().unwrap_or(record.object_name);
            for (i,name) in record.group_names.into_iter().enumerate(){object.user_data.insert(format!("obj.group.{i}"),name);}
            object.user_data.insert("obj.material_index".to_owned(),record.material_index.to_string());
            object.user_data.insert("obj.primitive".to_owned(),record.kind.to_owned());
            if let Some(s)=record.smoothing_group{object.user_data.insert("obj.smoothing_group".to_owned(),s.to_string());}
            group.add(record.node);
        }
        if surface_records.iter().any(Option::is_some)||aux_records.iter().any(Option::is_some){return Err(LoaderError::Malformed{line:0});}
        if let Some((_,group))=current.take(){root.add(group);}Ok(root)
    }
}
fn aux_geometry(refs:&[Corner],primitive:ObjAuxPrimitive,positions:&[Vector3],uvs:&[Vector2],colors:&[Option<Color>],line:usize)->Result<BufferGeometryData,LoaderError>{
    let any_uv=refs.iter().any(|c|c.uv.is_some());
    if any_uv&&refs.iter().any(|c|c.uv.is_none()){return Err(LoaderError::Unsupported{line});}
    let any_color=refs.iter().any(|c|colors[c.p].is_some());
    let mut geometry=BufferGeometryData::new();
    geometry.set_attribute("position",BufferAttribute::new(refs.iter().flat_map(|c|positions[c.p].to_array()).collect(),3,false).map_err(attrerr)?).map_err(attrerr)?;
    if any_uv{geometry.set_attribute("uv",BufferAttribute::new(refs.iter().flat_map(|c|{let p=uvs[c.uv.expect("complete UV")];[p.x,p.y]}).collect(),2,false).map_err(attrerr)?).map_err(attrerr)?;}
    if any_color{geometry.set_attribute("color",BufferAttribute::new(refs.iter().flat_map(|c|colors[c.p].unwrap_or(Color::WHITE).to_array()).collect(),3,false).map_err(attrerr)?).map_err(attrerr)?;}
    if primitive==ObjAuxPrimitive::LineSegments{
        let mut indices=Vec::with_capacity(refs.len().saturating_sub(1)*2);
        for i in 1..refs.len(){indices.extend([(i-1)as u32,i as u32]);}geometry.set_index(Some(indices)).map_err(attrerr)?;
    }
    geometry.validate().map_err(attrerr)?;Ok(geometry)
}

