//! Additional modeling geometry, using original Rust implementations.
//! Public reference contracts: Three.js r188 (ef8cc6431ec0caea30aa9326dcf5d55d83f77391),
//! src/geometries/{EdgesGeometry,WireframeGeometry,PolyhedronGeometry,ShapeGeometry}.js.
use crate::{BufferGeometry, GeometryError, Shape, Vector2, Vector3};
use std::{collections::BTreeMap, ops::Range};

const MAX_TRIANGLES: usize=333_333;
const MAX_VERTICES: usize=1_000_000;
const MAX_SEGMENTS: usize=1_000_000;

type D3=[f64;3];
fn d(p:Vector3)->D3{[p.x as f64,p.y as f64,p.z as f64]}
fn sub(a:D3,b:D3)->D3{[a[0]-b[0],a[1]-b[1],a[2]-b[2]]}
fn cross(a:D3,b:D3)->D3{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn dot(a:D3,b:D3)->f64{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn unit(a:D3)->Result<D3,GeometryError>{
    let n=dot(a,a).sqrt();
    if !n.is_finite()||n==0.0{return Err(GeometryError::InvalidParameter)}
    Ok([a[0]/n,a[1]/n,a[2]/n])
}
fn f(a:D3)->Vector3{Vector3::new(a[0] as f32,a[1] as f32,a[2] as f32)}
fn normal(a:Vector3,b:Vector3,c:Vector3)->Result<D3,GeometryError>{
    unit(cross(sub(d(b),d(a)),sub(d(c),d(a))))
}

/// Indexed independent line segments. This is intentionally not a triangle BufferGeometry.
#[derive(Clone,Debug,Default,PartialEq)]
pub struct LineGeometry{pub positions:Vec<Vector3>,pub indices:Vec<u32>}
impl LineGeometry{
    pub fn new()->Self{Self::default()}
    pub fn segment_count(&self)->usize{self.indices.len()/2}
    pub fn validate(&self)->Result<(),GeometryError>{
        if self.positions.len()>MAX_VERTICES*2||self.segment_count()>MAX_SEGMENTS{return Err(GeometryError::TooManyVertices)}
        if self.indices.len()%2!=0{return Err(GeometryError::InvalidParameter)}
        if self.positions.iter().any(|p|!p.is_finite()){return Err(GeometryError::NonFinite)}
        for pair in self.indices.chunks_exact(2){
            let a=self.positions.get(pair[0] as usize).ok_or(GeometryError::IndexOutOfRange)?;
            let b=self.positions.get(pair[1] as usize).ok_or(GeometryError::IndexOutOfRange)?;
            if a==b{return Err(GeometryError::InvalidParameter)}
        }
        Ok(())
    }
}
type Key=[u64;3];
fn position_key(p:Vector3,quantized:bool)->Key{
    d(p).map(|x|{let x=if quantized{(x*10_000.0+0.5).floor()}else{x};if x==0.0{0}else{x.to_bits()}})
}
fn validate_triangles(g:&BufferGeometry)->Result<(),GeometryError>{
    if g.positions.len()>MAX_VERTICES||g.indices.len()/3>MAX_TRIANGLES{return Err(GeometryError::TooManyVertices)}
    g.validate()
}
fn append_line(out:&mut LineGeometry,vertices:&mut BTreeMap<Key,u32>,a:(Key,Vector3),b:(Key,Vector3))->Result<(),GeometryError>{
    if a.0==b.0{return Ok(())}
    if out.segment_count()>=MAX_SEGMENTS{return Err(GeometryError::TooManyVertices)}
    for (key,p) in [a,b]{
        let id=*vertices.entry(key).or_insert_with(||{let i=out.positions.len() as u32;out.positions.push(p);i});
        out.indices.push(id);
    }
    Ok(())
}

/// Every unique undirected triangle edge, including internal triangulation diagonals.
/// Welds exact matching positions (signed zero canonicalized); no approximate welding.
#[derive(Clone,Debug,PartialEq)]
pub struct WireframeGeometry(LineGeometry);
impl WireframeGeometry{
    pub fn new(geometry:&BufferGeometry)->Self{Self::try_new(geometry).expect("valid wireframe geometry")}
    pub fn try_new(geometry:&BufferGeometry)->Result<Self,GeometryError>{
        validate_triangles(geometry)?;
        let mut edges=BTreeMap::<(Key,Key),(Vector3,Vector3)>::new();
        for t in geometry.indices.chunks_exact(3){
            let p=[geometry.positions[t[0] as usize],geometry.positions[t[1] as usize],geometry.positions[t[2] as usize]];
            for (a,b) in [(p[0],p[1]),(p[1],p[2]),(p[2],p[0])]{
                let ka=position_key(a,false);let kb=position_key(b,false);
                if ka==kb{continue}
                let (key,ends)=if ka<kb{((ka,kb),(a,b))}else{((kb,ka),(b,a))};
                edges.entry(key).or_insert(ends);
            }
        }
        let mut out=LineGeometry::new();let mut vertices=BTreeMap::new();
        for ((ka,kb),(a,b)) in edges{append_line(&mut out,&mut vertices,(ka,a),(kb,b))?;}
        out.validate()?;Ok(Self(out))
    }
    pub fn as_lines(&self)->&LineGeometry{&self.0}
}
impl From<WireframeGeometry> for LineGeometry{fn from(g:WireframeGeometry)->Self{g.0}}

/// Open boundary edges and creases at or above the requested angle in degrees.
/// Vertex labels are rounded to a 0.0001-unit grid to connect typical UV/normal seams.
/// Nonmanifold or inconsistently oriented shared edges are rejected; collapsed
/// quantized triangles and zero-area triangles have no meaningful crease and are skipped.
#[derive(Clone,Debug,PartialEq)]
pub struct EdgesGeometry(LineGeometry);
impl EdgesGeometry{
    pub fn new(geometry:&BufferGeometry,threshold_degrees:f32)->Self{Self::try_new(geometry,threshold_degrees).expect("valid edge geometry")}
    pub fn try_new(geometry:&BufferGeometry,threshold_degrees:f32)->Result<Self,GeometryError>{
        validate_triangles(geometry)?;
        if !threshold_degrees.is_finite()||!(0.0..=180.0).contains(&threshold_degrees){return Err(GeometryError::InvalidParameter)}
        struct Edge{points:(Vector3,Vector3),first:D3,forward:bool,second:Option<D3>}
        let mut edges=BTreeMap::<(Key,Key),Edge>::new();
        for t in geometry.indices.chunks_exact(3){
            let p=[geometry.positions[t[0] as usize],geometry.positions[t[1] as usize],geometry.positions[t[2] as usize]];
            let keys=p.map(|x|position_key(x,true));
            if keys[0]==keys[1]||keys[1]==keys[2]||keys[2]==keys[0]{continue}
            let Ok(n)=normal(p[0],p[1],p[2]) else{continue};
            for (i,j) in [(0,1),(1,2),(2,0)]{
                let forward=keys[i]<keys[j];
                let (key,points)=if forward{((keys[i],keys[j]),(p[i],p[j]))}else{((keys[j],keys[i]),(p[j],p[i]))};
                match edges.entry(key){
                    std::collections::btree_map::Entry::Vacant(entry)=>{entry.insert(Edge{points,first:n,forward,second:None});}
                    std::collections::btree_map::Entry::Occupied(mut entry)=>{
                        let e=entry.get_mut();
                        if e.second.is_some()||e.forward==forward{return Err(GeometryError::InvalidParameter)}
                        e.second=Some(n);
                    }
                }
            }
        }
        let threshold=(threshold_degrees as f64).to_radians().cos();
        let mut out=LineGeometry::new();let mut vertices=BTreeMap::new();
        for ((ka,kb),e) in edges{
            if e.second.map_or(true,|n|dot(e.first,n).clamp(-1.0,1.0)<=threshold){
                append_line(&mut out,&mut vertices,(ka,e.points.0),(kb,e.points.1))?;
            }
        }
        out.validate()?;Ok(Self(out))
    }
    pub fn as_lines(&self)->&LineGeometry{&self.0}
}
impl From<EdgesGeometry> for LineGeometry{fn from(g:EdgesGeometry)->Self{g.0}}

/// Authored oriented triangular polyhedron projected to a sphere.
/// Base mesh must be closed, consistently outward-oriented, and have no zero
/// vertices/degenerate faces. It is intended for origin-centered convex or
/// star-shaped solids; arbitrary self-intersections are not checked.
/// Each face is split into (detail+1)^2 triangles, detail 0 is flat shaded.
/// Named regular solids share this subdivision, projection, and UV layout.
#[derive(Clone,Debug,PartialEq)]
pub struct PolyhedronGeometry(BufferGeometry);
impl PolyhedronGeometry{
    pub fn new(vertices:&[Vector3],indices:&[u32],radius:f32,detail:usize)->Self{
        Self::try_new(vertices,indices,radius,detail).expect("valid polyhedron")
    }
    pub fn try_new(vertices:&[Vector3],indices:&[u32],radius:f32,detail:usize)->Result<Self,GeometryError>{
        if vertices.len()>MAX_VERTICES||indices.len()/3>MAX_TRIANGLES||detail>31{return Err(GeometryError::TooManyVertices)}
        if vertices.is_empty()||indices.is_empty(){return Err(GeometryError::Empty)}
        if !radius.is_finite()||radius<=0.0{return Err(GeometryError::InvalidParameter)}
        if indices.len()%3!=0{return Err(GeometryError::NonTriangular)}
        if vertices.iter().any(|p|!p.is_finite()){return Err(GeometryError::NonFinite)}
        if vertices.iter().any(|&p|dot(d(p),d(p))==0.0){return Err(GeometryError::InvalidParameter)}
        let n=detail+1;
        let face_count=(indices.len()/3).checked_mul(n*n).ok_or(GeometryError::TooManyVertices)?;
        if face_count>MAX_TRIANGLES{return Err(GeometryError::TooManyVertices)}
        let mut incidence=BTreeMap::<(u32,u32),(u8,bool)>::new();
        for t in indices.chunks_exact(3){
            if t.iter().any(|&i|i as usize>=vertices.len()){return Err(GeometryError::IndexOutOfRange)}
            let a=d(vertices[t[0] as usize]);let b=d(vertices[t[1] as usize]);let c=d(vertices[t[2] as usize]);
            // Radial projection must preserve an outward, non-degenerate orientation.
            if dot(a,cross(b,c))<=0.0{return Err(GeometryError::InvalidParameter)}
            for (i,j) in [(0,1),(1,2),(2,0)]{
                let forward=t[i]<t[j];
                let key=if forward{(t[i],t[j])}else{(t[j],t[i])};
                let e=incidence.entry(key).or_insert((0,forward));
                if e.0>=2||(e.0==1&&e.1==forward){return Err(GeometryError::InvalidParameter)}
                e.0+=1;
            }
        }
        if incidence.values().any(|e|e.0!=2){return Err(GeometryError::InvalidParameter)}
        let mut g=BufferGeometry::new();
        let corners=3*face_count;
        g.positions.try_reserve_exact(corners).map_err(|_|GeometryError::TooManyVertices)?;
        g.normals.try_reserve_exact(corners).map_err(|_|GeometryError::TooManyVertices)?;
        g.uvs.try_reserve_exact(corners).map_err(|_|GeometryError::TooManyVertices)?;
        g.indices.try_reserve_exact(corners).map_err(|_|GeometryError::TooManyVertices)?;
        fn projected(vertices:&[Vector3],ids:[u32;3],i:usize,j:usize,n:usize,radius:f32)->Result<Vector3,GeometryError>{
            // Canonical order of weighted terms makes shared edge samples agree exactly.
            let mut terms=[(ids[0],n-i-j),(ids[1],i),(ids[2],j)];
            terms.sort_unstable_by_key(|t|t.0);
            let mut p=[0.0;3];
            for (id,w) in terms{if w!=0{let v=d(vertices[id as usize]);for k in 0..3{p[k]+=v[k]*w as f64;}}}
            let u=unit(p)?;
            Ok(f(u.map(|x|x*radius as f64)))
        }
        fn triangle(g:&mut BufferGeometry,p:[Vector3;3],smooth:bool)->Result<(),GeometryError>{
            let flat=normal(p[0],p[1],p[2])?;
            if dot(flat,d(p[0]))<=0.0{return Err(GeometryError::InvalidParameter)}
            let center = p[0] + p[1] + p[2];
            let azimuth = (center.z as f64).atan2(-center.x as f64);
            let mut uv = p.map(|v| {
                let [x, y, z] = d(v);
                let mut u = z.atan2(-x) / std::f64::consts::TAU + 0.5;
                if azimuth < 0.0 && u == 1.0 { u = 0.0; }
                if x == 0.0 && z == 0.0 { u = azimuth / std::f64::consts::TAU + 0.5; }
                [u, 0.5 + y.atan2((x*x + z*z).sqrt()) / std::f64::consts::PI]
            });
            // Match the r188 face-local seam correction, including U > 1.
            if uv.iter().any(|v| v[0] > 0.9) && uv.iter().any(|v| v[0] < 0.1) {
                for v in &mut uv { if v[0] < 0.2 { v[0] += 1.0; } }
            }
            for i in 0..3{
                g.indices.push(g.positions.len() as u32);g.positions.push(p[i]);
                g.normals.push(f(if smooth{unit(d(p[i]))?}else{flat}));
                g.uvs.push(Vector2::new(uv[i][0] as f32,uv[i][1] as f32));
            }
            Ok(())
        }
        for t in indices.chunks_exact(3){
            let ids=[t[0],t[1],t[2]];
            // r188 traverses rows from AB to C, alternating the two triangles in each cell.
            let at=|row,col|projected(vertices,ids,col,row,n,radius);
            for i in 0..n{for j in 0..n-i{
                let a=at(i,j)?;let b=at(i,j+1)?;let c=at(i+1,j)?;
                triangle(&mut g,[b,c,a],detail!=0)?;
                if i+j+1<n{triangle(&mut g,[b,at(i+1,j+1)?,c],detail!=0)?;}
            }}
        }
        g.validate()?;Ok(Self(g))
    }
    /// Three.js emits independent corners without an index for polyhedra.
    pub fn to_typed(&self) -> Result<crate::BufferGeometryData, crate::AttributeError> {
        let mut data = self.0.to_typed()?;
        data.set_index(None)?;
        Ok(data)
    }
    pub fn as_geometry(&self)->&BufferGeometry{&self.0}
}
impl From<PolyhedronGeometry> for BufferGeometry{fn from(g:PolyhedronGeometry)->Self{g.0}}

/// A single-sided XY-plane cap with +Z normals. Holes are triangulated by
/// reusing this crate's validated extrusion cap algorithm. The temporary
/// extrusion is not retained or returned. Multiple shapes append independent
/// caps; their index ranges are available for consumer material assignment.
/// Output uses authored XY coordinates as UVs; overlap between separate shapes
/// is not checked.
#[derive(Clone,Debug,PartialEq)]
pub struct ShapeGeometry{geometry:BufferGeometry,ranges:Vec<Range<usize>>}
impl ShapeGeometry{
    pub fn new(shape:&Shape,curve_segments:usize)->Self{Self::try_new(shape,curve_segments).expect("valid shape")}
    pub fn try_new(shape:&Shape,curve_segments:usize)->Result<Self,GeometryError>{
        Self::try_from_shapes(std::slice::from_ref(shape),curve_segments)
    }
    pub fn try_from_shapes(shapes:&[Shape],curve_segments:usize)->Result<Self,GeometryError>{
        if shapes.is_empty(){return Err(GeometryError::Empty)}
        if shapes.len()>256{return Err(GeometryError::TooManyVertices)}
        if !(1..=256).contains(&curve_segments){return Err(GeometryError::InvalidParameter)}
        let mut geometry=BufferGeometry::new(); let mut ranges=Vec::new();
        for shape in shapes{
            let (points,triangles)=crate::shape::triangulate_shape_cap(shape,curve_segments)?;
            let start=geometry.indices.len();
            // Preserve the prior first-use indexing while avoiding construction
            // of the discarded bottom cap, side faces, normals and topology map.
            let mut map=BTreeMap::<usize,u32>::new();
            for t in triangles{
                if geometry.indices.len()/3>=MAX_TRIANGLES{return Err(GeometryError::TooManyVertices)}
                for src in t{
                    let dst=if let Some(&i)=map.get(&src){i}else{
                        if geometry.positions.len()>=MAX_VERTICES{return Err(GeometryError::TooManyVertices)}
                        let p=points[src];let i=geometry.positions.len() as u32;
                        geometry.positions.push(Vector3::new(p.x,p.y,0.0));
                        geometry.normals.push(Vector3::Z);
                        geometry.uvs.push(p);
                        map.insert(src,i);i
                    };
                    geometry.indices.push(dst);
                }
            }
            if geometry.indices.len()==start{return Err(GeometryError::InvalidParameter)}
            ranges.push(start..geometry.indices.len());
        }
        geometry.validate()?;Ok(Self{geometry,ranges})
    }
    pub fn as_geometry(&self)->&BufferGeometry{&self.geometry}
    /// Per-shape ranges refer to index elements, not vertices.
    pub fn shape_ranges(&self)->&[Range<usize>]{&self.ranges}
    /// One material group per authored shape in source order.
    pub fn to_typed_grouped(&self)->Result<crate::BufferGeometryData,crate::AttributeError>{
        let mut data=self.geometry.to_typed()?;
        for(i,range)in self.ranges.iter().enumerate(){data.add_group(range.start,range.len(),i)?;}
        data.validate()?;Ok(data)
    }
    pub fn try_from_shapes_grouped(shapes:&[Shape],curve_segments:usize)->Result<crate::BufferGeometryData,crate::AttributeError>{
        Self::try_from_shapes(shapes,curve_segments)?.to_typed_grouped()
    }

}
impl From<ShapeGeometry> for BufferGeometry{fn from(g:ShapeGeometry)->Self{g.geometry}}
