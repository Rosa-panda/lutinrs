//! Native mixed static OBJ Scene export. Reference: Three.js r188
//! examples/jsm/exporters/OBJExporter.js (abcdb394), parseMesh/parseLine/
//! parsePoints. Transforms use existing native affine geometry operations;
//! this does not add mesh algorithms, renderer state, MTL files or animation.
use crate::{
    AdditionalObject,AssetExportError,BufferGeometry,Color,ColorManagement,ColorSpace,
    LineObject,Matrix4,Node,OBJExporter,Points,Scene,Vector2,Vector3,
};
use std::fmt::Write;

const MAX_BYTES:usize=256*1024*1024;
const MAX_VERTICES:usize=1_000_000;
const MAX_ELEMENTS:usize=6_000_000;
const MAX_NODES:usize=100_000;
const MAX_PARTS:usize=100_000;
// Bound one OBJ statement length even for long connected line/point sets.
const MAX_STATEMENT_VERTICES:usize=2048;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct ObjSceneExportOptions{
    pub include_vertex_colors:bool,
    pub include_material_names:bool,
    pub only_visible:bool,
}
impl Default for ObjSceneExportOptions{
    fn default()->Self{Self{include_vertex_colors:false,include_material_names:true,only_visible:false}}
}
fn valid_name(name:&str)->Result<(),AssetExportError>{
    if name.len()>4096||name.chars().any(|c|c.is_control()||c=='#'||c=='\\'){
        Err(AssetExportError::InvalidValue)
    }else{Ok(())}
}
fn affine(world:Matrix4)->Result<(),AssetExportError>{
    let e=world.elements;
    if !e.iter().all(|x|x.is_finite())||e[3]!=0.0||e[7]!=0.0||e[11]!=0.0||e[15]!=1.0{
        return Err(AssetExportError::InvalidValue);
    }
    Ok(())
}
struct Writer{
    out:String,
    offsets:[usize;3],
    nodes:usize,
    parts:usize,
    elements:usize,
    named_material_seen:bool,
    options:ObjSceneExportOptions,
}
impl Writer{
    fn finish_size(&self)->Result<(),AssetExportError>{
        if self.out.len()>MAX_BYTES{Err(AssetExportError::Limit)}else{Ok(())}
    }
    fn begin(&mut self,name:&str,vertices:usize,elements:usize)->Result<String,AssetExportError>{
        valid_name(name)?;
        if self.offsets[0].checked_add(vertices).filter(|&n|n<=MAX_VERTICES).is_none(){return Err(AssetExportError::Limit);}
        self.elements=self.elements.checked_add(elements).filter(|&n|n<=MAX_ELEMENTS).ok_or(AssetExportError::Limit)?;
        self.parts=self.parts.checked_add(1).filter(|&n|n<=MAX_PARTS).ok_or(AssetExportError::Limit)?;
        Ok(if name.is_empty(){format!("object_{}",self.parts)}else{name.to_owned()})
    }
    fn material<'m>(&mut self,name:&'m str)->Result<&'m str,AssetExportError>{
        if !self.options.include_material_names{return Ok("");}
        valid_name(name)?;
        if name.is_empty()&&self.named_material_seen{
            // There is no universally interoperable OBJ command restoring an
            // unnamed material slot. Let callers explicitly omit labels.
            return Err(AssetExportError::Unsupported("resetting OBJ default material after named material"));
        }
        if !name.is_empty(){self.named_material_seen=true;}
        Ok(name)
    }
    fn header(&mut self,name:&str,material:&str)->Result<(),AssetExportError>{
        writeln!(&mut self.out,"o {name}").map_err(|_|AssetExportError::Limit)?;
        if !material.is_empty(){writeln!(&mut self.out,"usemtl {material}").map_err(|_|AssetExportError::Limit)?;}
        Ok(())
    }
    fn mesh(&mut self,geometry:&BufferGeometry,name:&str,material:&str,world:Matrix4)->Result<(),AssetExportError>{
        let name=self.begin(name,geometry.positions.len(),geometry.indices.len())?;
        let material=self.material(material)?;
        let mut g=geometry.clone();
        g.apply_matrix4(world)?;
        crate::exporters::obj_geometry(&mut self.out,&g,&name,material,self.options.include_vertex_colors,&mut self.offsets)?;
        self.finish_size()
    }
    fn vertices(&mut self,positions:&[Vector3],colors:&[Color],uvs:&[Vector2],world:Matrix4)->Result<(),AssetExportError>{
        if (!colors.is_empty()&&colors.len()!=positions.len())||(!uvs.is_empty()&&uvs.len()!=positions.len()){
            return Err(AssetExportError::InvalidValue);
        }
        for(i,&p)in positions.iter().enumerate(){
            let p=world.transform_point(p)?;
            if self.options.include_vertex_colors&&!colors.is_empty(){
                let c=ColorManagement::convert(colors[i],ColorSpace::LinearSrgb,ColorSpace::Srgb);
                if !c.is_finite(){return Err(AssetExportError::InvalidValue);}
                writeln!(&mut self.out,"v {} {} {} {} {} {}",p.x,p.y,p.z,c.r,c.g,c.b).map_err(|_|AssetExportError::Limit)?;
            }else{
                writeln!(&mut self.out,"v {} {} {}",p.x,p.y,p.z).map_err(|_|AssetExportError::Limit)?;
            }
            self.finish_size()?;
        }
        for uv in uvs{
            if !uv.is_finite(){return Err(AssetExportError::InvalidValue);}
            writeln!(&mut self.out,"vt {} {}",uv.x,uv.y).map_err(|_|AssetExportError::Limit)?;
            self.finish_size()?;
        }
        Ok(())
    }
    fn line_ref(&mut self,index:u32,uv:bool)->Result<(),AssetExportError>{
        let index=index as usize+1;let p=self.offsets[0]+index;
        let result=if uv{let t=self.offsets[1]+index;write!(&mut self.out," {p}/{t}")}
            else{write!(&mut self.out," {p}")};
        result.map_err(|_|AssetExportError::Limit)
    }
    fn line(&mut self,line:&LineObject,world:Matrix4,continuous:bool)->Result<(),AssetExportError>{
        line.geometry.validate()?;line.validate_colors()?;line.validate_uvs()?;
        if line.vertex_alpha.iter().any(|&a|a!=1.0){return Err(AssetExportError::Unsupported("nonopaque OBJ line vertex alpha"));}
        let name=self.begin(&line.object.name,line.geometry.positions.len(),line.geometry.indices.len())?;
        let material=self.material(&line.material.name)?;
        self.header(&name,material)?;
        self.vertices(&line.geometry.positions,&line.colors,&line.uvs,world)?;
        let uv=!line.uvs.is_empty();
        let mut last=None;let mut length=0usize;
        // Retain connected chains when their authored segment pairs connect,
        // otherwise emit separate finite l statements. Closed loops retain
        // their final edge, including the repeated start index.
        for pair in line.geometry.indices.chunks_exact(2){
            let a=pair[0];let b=pair[1];
            if !continuous||last!=Some(a)||length>=MAX_STATEMENT_VERTICES{
                if last.is_some(){self.out.push('\n');}
                self.out.push('l');self.line_ref(a,uv)?;self.line_ref(b,uv)?;length=2;
            }else{self.line_ref(b,uv)?;length+=1;}
            last=Some(b);self.finish_size()?;
        }
        if last.is_some(){self.out.push('\n');}
        self.offsets[0]+=line.geometry.positions.len();self.offsets[1]+=line.uvs.len();
        self.finish_size()
    }
    fn points(&mut self,points:&Points,world:Matrix4)->Result<(),AssetExportError>{
        points.geometry.validate()?;points.validate_vertex_alpha()?;points.validate_uvs()?;
        if !points.uvs.is_empty(){return Err(AssetExportError::Unsupported("OBJ p statement cannot represent point UVs"));}
        if points.vertex_alpha.iter().any(|&a|a!=1.0){return Err(AssetExportError::Unsupported("nonopaque OBJ point vertex alpha"));}
        let count=points.geometry.positions.len();
        let name=self.begin(&points.object.name,count,count)?;
        let material=self.material(&points.material.name)?;
        self.header(&name,material)?;
        self.vertices(&points.geometry.positions,&points.geometry.colors,&[],world)?;
        let base=self.offsets[0];
        for start in (0..count).step_by(MAX_STATEMENT_VERTICES){
            self.out.push('p');
            for i in start..(start+MAX_STATEMENT_VERTICES).min(count){
                write!(&mut self.out," {}",base+i+1).map_err(|_|AssetExportError::Limit)?;
            }
            self.out.push('\n');self.finish_size()?;
        }
        self.offsets[0]+=count;
        Ok(())
    }
    fn visit(&mut self,node:&Node,parent:Matrix4,depth:usize)->Result<(),AssetExportError>{
        if depth>=128{return Err(AssetExportError::Limit);}
        self.nodes=self.nodes.checked_add(1).filter(|&n|n<=MAX_NODES).ok_or(AssetExportError::Limit)?;
        let object=node.object();
        if self.options.only_visible&&!object.visible{return Ok(());}
        let world=parent.multiplied(object.local_matrix()?);affine(world)?;
        match node{
            Node::Mesh(m)=>self.mesh(&m.geometry,&object.name,&m.material.name,world)?,
            Node::Group(g)=>for child in &g.children{self.visit(child,world,depth+1)?;},
            Node::Instanced(m)=>{
                if !m.instance_colors.is_empty(){return Err(AssetExportError::Unsupported("colored OBJ scene instancing"));}
                for instance in &m.instances{
                    if self.options.only_visible&&!instance.visible{continue;}
                    let matrix=world.multiplied(instance.local_matrix()?);affine(matrix)?;
                    let name=if instance.name.is_empty(){&object.name}else{&instance.name};
                    self.mesh(&m.geometry,name,&m.material.name,matrix)?;
                }
            }
            Node::Additional(a)=>match a.as_ref(){
                AdditionalObject::MultiMesh(m)=>for p in &m.primitives{self.mesh(&p.geometry,&object.name,&p.material.name,world)?;},
                AdditionalObject::Line(line)|AdditionalObject::LineLoop(line)=>self.line(line,world,true)?,
                AdditionalObject::LineSegments(line)=>self.line(line,world,false)?,
                AdditionalObject::Points(points)=>self.points(points,world)?,
                AdditionalObject::Sprite(_)=>{}, // no native OBJ topology
                _=>return Err(AssetExportError::Unsupported("mixed OBJ scene object family")),
            },
            Node::Light(_)|Node::Camera(_)=>{},
        }
        Ok(())
    }
}

impl OBJExporter{
    /// Export a real native mixed Scene in authored traversal order as
    /// world-space f/l/p OBJ data. Supports ordinary mesh/group/multi-mesh,
    /// uncolored legacy instances, line segments/loop and points. Typed
    /// meshes, LOD, clipping, batched or runtime-only geometry fail visibly.
    /// The older mesh-only parser and mixed authored OBJ document exporter
    /// remain untouched.
    pub fn parse_scene_mixed(&self,scene:&Scene,options:ObjSceneExportOptions)->Result<String,AssetExportError>{
        let mut writer=Writer{out:String::new(),offsets:[0;3],nodes:0,parts:0,elements:0,named_material_seen:false,options};
        for node in &scene.children{writer.visit(node,Matrix4::new(),0)?;}
        writer.finish_size()?;Ok(writer.out)
    }
}
