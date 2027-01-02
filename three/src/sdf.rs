//! Constructive implicit modeling, meshed by consistent marching tetrahedra.
//! Results approximate the fields at the requested grid resolution, not a
//! general exact triangle-mesh boolean engine.
use crate::{Bounds, BufferGeometry, Color, GeometryError, Vector3};
use std::{collections::HashMap, error::Error, fmt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SdfError {
    InvalidParameter,
    TooLarge,
    NotEnclosed,
    Empty,
    DegenerateSurface,
    Geometry(GeometryError),
}
impl From<GeometryError> for SdfError {
    fn from(e: GeometryError) -> Self {
        Self::Geometry(e)
    }
}
impl fmt::Display for SdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "implicit modeling failed: {self:?}")
    }
}
impl Error for SdfError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldSample {
    pub distance: f32,
    pub color: Color,
}
#[derive(Clone, Debug)]
enum Shape {
    Sphere(Vector3, f32, Color),
    Capsule(Vector3, Vector3, f32, Color),
    Ellipsoid(Vector3, Vector3, Color),
    Box(Vector3, Vector3, Color),
    ClosedMesh(std::sync::Arc<[[Vector3;3]]>, Color),
    Union(Box<Sdf>, Box<Sdf>),
    Intersect(Box<Sdf>, Box<Sdf>),
    Subtract(Box<Sdf>, Box<Sdf>, Color),
    Smooth(Box<Sdf>, Box<Sdf>, f32),
}
/// An owned bounded tree of signed fields (negative inside). Boolean operations
/// are field operations, and `mesh` creates a grid-resolution approximation.
#[derive(Clone, Debug)]
pub struct Sdf {
    shape: Shape,
    depth: u8,
    nodes: usize,
}
fn checked_color(c: Color) -> bool {
    c.to_array().into_iter().all(|v| (0.0..=1.0).contains(&v))
}
fn positive(v: f32) -> bool {
    v.is_finite() && v > 0.0
}
fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::linear(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
    )
}
impl Sdf {
    fn leaf(shape: Shape, valid: bool) -> Result<Self, SdfError> {
        if !valid {
            return Err(SdfError::InvalidParameter);
        }
        Ok(Self {
            shape,
            depth: 1,
            nodes: 1,
        })
    }
    pub fn sphere(center: Vector3, radius: f32, color: Color) -> Result<Self, SdfError> {
        Self::leaf(
            Shape::Sphere(center, radius, color),
            center.is_finite() && positive(radius) && checked_color(color),
        )
    }
    pub fn capsule(a: Vector3, b: Vector3, radius: f32, color: Color) -> Result<Self, SdfError> {
        let delta = b - a;
        let len = delta.dot(delta);
        Self::leaf(
            Shape::Capsule(a, b, radius, color),
            a.is_finite()
                && b.is_finite()
                && positive(len)
                && positive(radius)
                && checked_color(color),
        )
    }
    /// Conservative radial field with an exact ellipsoid zero set, not an exact
    /// Euclidean distance to the surface. Smooth joins are approximate.
    pub fn ellipsoid(center: Vector3, radii: Vector3, color: Color) -> Result<Self, SdfError> {
        Self::leaf(
            Shape::Ellipsoid(center, radii, color),
            center.is_finite()
                && radii.to_array().into_iter().all(positive)
                && checked_color(color),
        )
    }
    /// Axis-aligned cuboid specified by center and positive half-extents.
    pub fn cuboid(center: Vector3, half_extents: Vector3, color: Color) -> Result<Self, SdfError> {
        Self::leaf(
            Shape::Box(center, half_extents, color),
            center.is_finite()
                && half_extents.to_array().into_iter().all(positive)
                && checked_color(color),
        )
    }
    /// Approximate signed field from an explicitly closed, consistently
    /// oriented triangulated surface. Input topology is verified (exact
    /// position welding); the caller must also ensure no self-intersections,
    /// duplicate/nested shells with ambiguous orientation or overlapping faces.
    /// Sign follows generalized winding number; distance is closest triangle.
    /// This is a mesh-to-field approximation pipeline, never exact mesh CSG.
    pub fn closed_mesh(mesh:&BufferGeometry,color:Color)->Result<Self,SdfError>{
        mesh.validate()?;
        if !checked_color(color)||!mesh.topology_report()?.is_closed(){return Err(SdfError::InvalidParameter);}
        if mesh.indices.len()/3>100_000{return Err(SdfError::TooLarge);}
        let triangles:Vec<_>=mesh.indices.as_chunks::<3>().0.iter().map(|&idx|idx.map(|i|mesh.positions[i as usize])).collect();
        if triangles.is_empty(){return Err(SdfError::Empty);}
        // Require nonzero finite signed volume; only winding consistency,
        // not triangle-intersection validity, is established here.
        let origin=triangles[0][0];
        let volume=triangles.iter().map(|t|{let a=dsub(t[0],origin);let b=dsub(t[1],origin);let c=dsub(t[2],origin);ddot(a,dcross(b,c))/6.0}).sum::<f64>();
        if !volume.is_finite()||volume==0.0{return Err(SdfError::InvalidParameter);}
        Self::leaf(Shape::ClosedMesh(triangles.into(),color),true)
    }
    fn sample_cost(&self)->usize{
        match &self.shape{
            Shape::ClosedMesh(t,_)=>t.len().max(1),
            Shape::Union(a,b)|Shape::Intersect(a,b)|Shape::Subtract(a,b,_)|Shape::Smooth(a,b,_)=>a.sample_cost().saturating_add(b.sample_cost()).saturating_add(1),
            _=>1,
        }
    }
    fn combine(
        self,
        other: Self,
        build: impl FnOnce(Box<Self>, Box<Self>) -> Shape,
    ) -> Result<Self, SdfError> {
        let depth = 1 + self.depth.max(other.depth);
        let nodes = 1 + self.nodes + other.nodes;
        if depth > 32 || nodes > 256 {
            return Err(SdfError::TooLarge);
        }
        Ok(Self {
            shape: build(Box::new(self), Box::new(other)),
            depth,
            nodes,
        })
    }
    pub fn union(self, other: Self) -> Result<Self, SdfError> {
        self.combine(other, Shape::Union)
    }
    pub fn intersection(self, other: Self) -> Result<Self, SdfError> {
        self.combine(other, Shape::Intersect)
    }
    /// Difference with a color for the newly exposed cut surface.
    pub fn difference(self, other: Self, cut_color: Color) -> Result<Self, SdfError> {
        if !checked_color(cut_color) {
            return Err(SdfError::InvalidParameter);
        }
        self.combine(other, |a, b| Shape::Subtract(a, b, cut_color))
    }
    /// Smooth polynomial minimum over a positive blend width, including a
    /// linear color transition. Increases the field envelope slightly.
    pub fn smooth_union(self, other: Self, width: f32) -> Result<Self, SdfError> {
        if !positive(width) {
            return Err(SdfError::InvalidParameter);
        }
        self.combine(other, |a, b| Shape::Smooth(a, b, width))
    }
    pub fn sample(&self, p: Vector3) -> FieldSample {
        let sample = |distance, color| FieldSample { distance, color };
        match &self.shape {
            Shape::Sphere(c, r, col) => sample((p - *c).length() - r, *col),
            Shape::Capsule(a, b, r, col) => {
                let v = *b - *a;
                let q = p - *a;
                let t = (q.dot(v) / v.dot(v)).clamp(0.0, 1.0);
                sample((q - v * t).length() - r, *col)
            }
            Shape::Ellipsoid(c, r, col) => {
                let p = p - *c;
                let d = Vector3::new(p.x / r.x, p.y / r.y, p.z / r.z).length() - 1.0;
                sample(d * r.x.min(r.y).min(r.z), *col)
            }
            Shape::Box(c, h, col) => {
                let p = p - *c;
                let q = Vector3::new(p.x.abs() - h.x, p.y.abs() - h.y, p.z.abs() - h.z);
                sample(
                    Vector3::new(q.x.max(0.0), q.y.max(0.0), q.z.max(0.0)).length()
                        + q.x.max(q.y).max(q.z).min(0.0),
                    *col,
                )
            }
            Shape::ClosedMesh(triangles,color)=>sample(mesh_distance(triangles,p),*color),
            Shape::Union(a, b) => {
                let a = a.sample(p);
                let b = b.sample(p);
                if a.distance <= b.distance {
                    a
                } else {
                    b
                }
            }
            Shape::Intersect(a, b) => {
                let a = a.sample(p);
                let b = b.sample(p);
                if a.distance >= b.distance {
                    a
                } else {
                    b
                }
            }
            Shape::Subtract(a, b, col) => {
                let a = a.sample(p);
                let b = -b.sample(p).distance;
                if a.distance >= b {
                    a
                } else {
                    sample(b, *col)
                }
            }
            Shape::Smooth(a, b, width) => {
                let a = a.sample(p);
                let b = b.sample(p);
                let h = (0.5 + 0.5 * (b.distance - a.distance) / width).clamp(0.0, 1.0);
                sample(
                    b.distance + (a.distance - b.distance) * h - width * h * (1.0 - h),
                    mix(b.color, a.color, h),
                )
            }
        }
    }
    /// Sample a uniform grid and construct a closed, oriented indexed surface.
    /// Caller chooses bounds and cell counts. Every boundary sample must be
    /// strictly outside; closure is verified before returning. Features smaller
    /// than a cell may be missed. Exact arbitrary-mesh booleans are not implied.
    pub fn mesh(&self, bounds: Bounds, cells: [usize; 3]) -> Result<BufferGeometry, SdfError> {
        mesh_field(self, bounds, cells)
    }
}
type D3=[f64;3];
fn dsub(a:Vector3,b:Vector3)->D3{[f64::from(a.x)-f64::from(b.x),f64::from(a.y)-f64::from(b.y),f64::from(a.z)-f64::from(b.z)]}
fn dminus(a:D3,b:D3)->D3{std::array::from_fn(|i|a[i]-b[i])}
fn dscale(a:D3,s:f64)->D3{a.map(|v|v*s)}
fn ddot(a:D3,b:D3)->f64{a.into_iter().zip(b).map(|(x,y)|x*y).sum()}
fn dcross(a:D3,b:D3)->D3{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn dlength(a:D3)->f64{ddot(a,a).sqrt()}
fn segment_distance2(a:D3,b:D3)->f64{
    let dir=dminus(b,a);let len=ddot(dir,dir);
    if len==0.0{return ddot(a,a);}
    let t=(-ddot(a,dir)/len).clamp(0.0,1.0);
    let p=dminus(a,dscale(dir,-t));ddot(p,p)
}
fn triangle_distance2(a:D3,b:D3,c:D3)->f64{
    // Project origin onto the triangle plane, then test barycentric signs.
    // If projection lies outside, the closest point belongs to an edge.
    let u=dminus(b,a);let v=dminus(c,a);let n=dcross(u,v);let nn=ddot(n,n);
    if nn>0.0{
        let dot=ddot(n,a);let projected=dscale(n,dot/nn);let q=dminus(projected,a);
        let uu=ddot(u,u);let vv=ddot(v,v);let uv=ddot(u,v);
        let qu=ddot(q,u);let qv=ddot(q,v);
        let det=uu*vv-uv*uv;
        if det>0.0{
            let x=(qu*vv-qv*uv)/det;let y=(qv*uu-qu*uv)/det;
            if x>=0.0&&y>=0.0&&x+y<=1.0{return dot*dot/nn;}
        }
    }
    segment_distance2(a,b).min(segment_distance2(b,c)).min(segment_distance2(c,a))
}
fn mesh_distance(triangles:&[[Vector3;3]],point:Vector3)->f32{
    let mut nearest=f64::INFINITY;let mut winding=0.0;
    for &[a,b,c] in triangles{
        let (a,b,c)=(dsub(a,point),dsub(b,point),dsub(c,point));
        nearest=nearest.min(triangle_distance2(a,b,c));
        if nearest==0.0{return 0.0;}
        // Solid angle of a triangle seen from the query point. atan2 keeps the
        // full signed angle, including points close to a face. Sum is 4π times
        // the oriented winding number on valid closed surfaces.
        let (la,lb,lc)=(dlength(a),dlength(b),dlength(c));
        let numerator=ddot(a,dcross(b,c));
        let denominator=la*lb*lc+ddot(a,b)*lc+ddot(b,c)*la+ddot(c,a)*lb;
        winding+=2.0*numerator.atan2(denominator);
    }
    let sign=if winding.abs()>2.0*std::f64::consts::PI{-1.0}else{1.0};
    (nearest.sqrt()*sign) as f32
}
struct Mesher<'a> {
    field: &'a Sdf,
    samples: Vec<(Vector3, f32)>,
    edges: HashMap<(usize, usize), u32>,
    geometry: BufferGeometry,
}
impl Mesher<'_> {
    fn edge(&mut self, a: usize, b: usize) -> Result<u32, SdfError> {
        let key = if a < b { (a, b) } else { (b, a) };
        if let Some(&i) = self.edges.get(&key) {
            return Ok(i);
        }
        let (p, dp) = self.samples[key.0];
        let (q, dq) = self.samples[key.1];
        // f64 interpolation preserves precision around very small distances.
        let t = (f64::from(dp) / (f64::from(dp) - f64::from(dq))) as f32;
        let point = p + (q - p) * t;
        let c = self.field.sample(point).color;
        if !point.is_finite() || !checked_color(c) {
            return Err(SdfError::InvalidParameter);
        }
        if self.geometry.positions.len() >= 1_000_000 {
            return Err(SdfError::TooLarge);
        }
        let i = self.geometry.positions.len() as u32;
        self.geometry.positions.push(point);
        self.geometry.colors.push(c);
        self.edges.insert(key, i);
        Ok(i)
    }
    fn triangle(&mut self, mut tri: [u32; 3], outward: Vector3) -> Result<(), SdfError> {
        let [a, b, c] = tri.map(|i| self.geometry.positions[i as usize]);
        let face = (b - a).cross(c - a);
        let sign = face.dot(outward);
        if sign == 0.0 || !sign.is_finite() {
            return Err(SdfError::DegenerateSurface);
        }
        if sign < 0.0 {
            tri.swap(1, 2);
        }
        if self.geometry.indices.len() >= 3_000_000 {
            return Err(SdfError::TooLarge);
        }
        self.geometry.indices.extend(tri);
        Ok(())
    }
    fn tetra(&mut self, ids: [usize; 4]) -> Result<(), SdfError> {
        let mut inside = [0usize; 4];
        let mut outside = [0usize; 4];
        let (mut ni, mut no) = (0usize, 0usize);
        let (mut pi, mut po) = (Vector3::ZERO, Vector3::ZERO);
        for i in ids {
            let (p, d) = self.samples[i];
            if d < 0.0 {
                inside[ni] = i;
                ni += 1;
                pi = pi + p;
            } else {
                outside[no] = i;
                no += 1;
                po = po + p;
            }
        }
        if ni == 0 || no == 0 {
            return Ok(());
        }
        let normal = po * (1.0 / no as f32) - pi * (1.0 / ni as f32);
        if ni == 1 {
            let mut tri = [0; 3];
            for (v, &b) in tri.iter_mut().zip(&outside[..3]) {
                *v = self.edge(inside[0], b)?;
            }
            self.triangle(tri, normal)?;
        } else if no == 1 {
            let mut tri = [0; 3];
            for (v, &a) in tri.iter_mut().zip(&inside[..3]) {
                *v = self.edge(a, outside[0])?;
            }
            self.triangle(tri, normal)?;
        } else {
            let a = self.edge(inside[0], outside[0])?;
            let b = self.edge(inside[0], outside[1])?;
            let c = self.edge(inside[1], outside[1])?;
            let d = self.edge(inside[1], outside[0])?;
            self.triangle([a, b, c], normal)?;
            self.triangle([a, c, d], normal)?;
        }
        Ok(())
    }
}
fn mesh_field(field: &Sdf, bounds: Bounds, cells: [usize; 3]) -> Result<BufferGeometry, SdfError> {
    let [nx, ny, nz] = cells;
    if cells.into_iter().any(|n| !(2..=192).contains(&n))
        || !bounds.min.is_finite()
        || !bounds.max.is_finite()
    {
        return Err(SdfError::InvalidParameter);
    }
    let size = bounds.size();
    if !size.to_array().into_iter().all(positive) {
        return Err(SdfError::InvalidParameter);
    }
    let count = (nx + 1) * (ny + 1) * (nz + 1);
    if count > 1_000_000
        || count
            .checked_mul(field.sample_cost())
            .is_none_or(|n| n > 30_000_000)
    {
        return Err(SdfError::TooLarge);
    }
    let step = Vector3::new(size.x / nx as f32, size.y / ny as f32, size.z / nz as f32);
    let epsilon = step.x.min(step.y).min(step.z) * 0.0001;
    if !positive(epsilon) {
        return Err(SdfError::InvalidParameter);
    }
    let mut samples = Vec::with_capacity(count);
    for z in 0..=nz {
        for y in 0..=ny {
            for x in 0..=nx {
                let p = bounds.min
                    + Vector3::new(step.x * x as f32, step.y * y as f32, step.z * z as f32);
                let mut d = field.sample(p).distance;
                if !p.is_finite() || !d.is_finite() {
                    return Err(SdfError::InvalidParameter);
                }
                if (x == 0 || x == nx || y == 0 || y == ny || z == 0 || z == nz) && d <= 0.0 {
                    return Err(SdfError::NotEnclosed);
                }
                // Prevent lattice-vertex coincidence and zero-area faces from exact
                // zeros; the perturbation is much smaller than grid resolution.
                if d.abs() < epsilon {
                    d = if d < 0.0 { -epsilon } else { epsilon };
                }
                samples.push((p, d));
            }
        }
    }
    let mut mesh = Mesher {
        field,
        samples,
        edges: HashMap::new(),
        geometry: BufferGeometry::new(),
    };
    let index = |x, y, z| (z * (ny + 1) + y) * (nx + 1) + x;
    // The same body diagonal and face diagonals are used in every translated
    // cell so neighboring cells share the same piecewise-linear boundary.
    const TETS: [[usize; 4]; 6] = [
        [0, 1, 3, 7],
        [0, 3, 2, 7],
        [0, 2, 6, 7],
        [0, 6, 4, 7],
        [0, 4, 5, 7],
        [0, 5, 1, 7],
    ];
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let corner = [
                    index(x, y, z),
                    index(x + 1, y, z),
                    index(x, y + 1, z),
                    index(x + 1, y + 1, z),
                    index(x, y, z + 1),
                    index(x + 1, y, z + 1),
                    index(x, y + 1, z + 1),
                    index(x + 1, y + 1, z + 1),
                ];
                for tet in TETS {
                    mesh.tetra(tet.map(|i| corner[i]))?;
                }
            }
        }
    }
    if mesh.geometry.indices.is_empty() {
        return Err(SdfError::Empty);
    }
    mesh.geometry.compute_vertex_normals()?;
    let report = mesh.geometry.topology_report()?;
    if !report.is_closed() || mesh.geometry.normals.contains(&Vector3::ZERO) {
        return Err(SdfError::DegenerateSurface);
    }
    Ok(mesh.geometry)
}
