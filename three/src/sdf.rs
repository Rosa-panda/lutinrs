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
    /// Distance and unnormalized gradient of the *same* signed field.
    /// Gradients are f64 so very differently scaled primitive leaves may be
    /// combined before the final normalization. A sharp tie/singular point
    /// or mesh-distance leaf has no reliable single differential.
    fn differential(&self,p:Vector3)->(FieldSample,Option<[f64;3]>){
        match &self.shape{
            Shape::Sphere(c,_,_)=>{
                let d=dsub(p,*c);(self.sample(p),unit_gradient(d))
            }
            Shape::Capsule(a,b,_,_)=>{
                let v=dsub(*b,*a);let q=dsub(p,*a);
                let t=(ddot(q,v)/ddot(v,v)).clamp(0.0,1.0);
                (self.sample(p),unit_gradient(dminus(q,dscale(v,t))))
            }
            Shape::Ellipsoid(c,r,_)=>{
                let q=dsub(p,*c);let radii=r.to_array().map(f64::from);
                let scaled=std::array::from_fn(|i|q[i]/radii[i]);
                let factor=radii.into_iter().fold(f64::INFINITY,f64::min);
                let gradient=unit_gradient(scaled).map(|n|std::array::from_fn(|i|n[i]*factor/radii[i]));
                (self.sample(p),gradient)
            }
            Shape::Box(c,h,_)=>{
                let delta=dsub(p,*c);let hs=h.to_array().map(f64::from);
                let q: [f64;3]=std::array::from_fn(|i|delta[i].abs()-hs[i]);
                let positive=q.map(|v|v.max(0.0));
                let grad=if let Some(n)=unit_gradient(positive){
                    Some(std::array::from_fn(|i|n[i]*delta[i].signum()))
                }else{
                    let peak=q.into_iter().fold(f64::NEG_INFINITY,f64::max);
                    let axis=q.iter().position(|&v|v==peak).unwrap_or(0);
                    if delta[axis]==0.0||q.iter().filter(|&&v|v==peak).count()!=1{None}
                    else{Some(std::array::from_fn(|i|if i==axis{delta[i].signum()}else{0.0}))}
                };
                (self.sample(p),grad)
            }
            Shape::ClosedMesh(_,_) => (self.sample(p),None),
            Shape::Union(a,b)|Shape::Intersect(a,b)=>{
                let (sa,ga)=a.differential(p);let (sb,gb)=b.differential(p);
                let take_a=if matches!(&self.shape,Shape::Union(_, _)){sa.distance<=sb.distance}else{sa.distance>=sb.distance};
                let sample=if take_a{sa}else{sb};
                (sample,if sa.distance==sb.distance{None}else if take_a{ga}else{gb})
            }
            Shape::Subtract(a,b,color)=>{
                let (sa,ga)=a.differential(p);let (sb,gb)=b.differential(p);
                let cutter=-sb.distance;
                let sample=if sa.distance>=cutter{sa}else{FieldSample{distance:cutter,color:*color}};
                (sample,if sa.distance==cutter{None}else if sa.distance>cutter{ga}else{gb.map(|v|dscale(v,-1.0))})
            }
            Shape::Smooth(a,b,width)=>{
                let (sa,ga)=a.differential(p);let (sb,gb)=b.differential(p);
                let h=(0.5+0.5*(sb.distance-sa.distance)/width).clamp(0.0,1.0);
                let sample=FieldSample{distance:sb.distance+(sa.distance-sb.distance)*h-width*h*(1.0-h),
                    color:mix(sb.color,sa.color,h)};
                // Differentiate the polynomial smooth minimum. All dh
                // terms cancel in its transition interval, leaving
                // h*grad(a) + (1-h)*grad(b); do not normalize each leaf.
                let gradient=if h<=0.0{gb}else if h>=1.0{ga}else{
                    ga.zip(gb).map(|(a,b)|std::array::from_fn(|i|f64::from(h)*a[i]+(1.0-f64::from(h))*b[i]))
                };
                (sample,gradient)
            }
        }
    }
    /// Sample a uniform grid and construct a closed, oriented indexed surface.
    /// Caller chooses bounds and cell counts. Every boundary sample must be
    /// strictly outside; closure is verified before returning. Features smaller
    /// than a cell may be missed. Exact arbitrary-mesh booleans are not implied.
    pub fn mesh(&self, bounds: Bounds, cells: [usize; 3]) -> Result<BufferGeometry, SdfError> {
        mesh_field(self, bounds, cells,0)
    }
    /// Same regular-grid topology as `mesh`, with a bounded bracketed
    /// refinement of each shared edge root. A tighter surface placement
    /// does not add triangles or recover features missed by the grid.
    /// Iterations must be 1..=12. The source budget counts edge evaluations
    /// in addition to lattice samples. Undefined/degenerate results reject.
    pub fn mesh_refined(&self,bounds:Bounds,cells:[usize;3],iterations:u8)->Result<BufferGeometry,SdfError>{
        if !(1..=12).contains(&iterations){return Err(SdfError::InvalidParameter);}
        mesh_field(self,bounds,cells,iterations)
    }
}
type D3=[f64;3];
fn dsub(a:Vector3,b:Vector3)->D3{[f64::from(a.x)-f64::from(b.x),f64::from(a.y)-f64::from(b.y),f64::from(a.z)-f64::from(b.z)]}
fn dminus(a:D3,b:D3)->D3{std::array::from_fn(|i|a[i]-b[i])}
fn dscale(a:D3,s:f64)->D3{a.map(|v|v*s)}
fn ddot(a:D3,b:D3)->f64{a.into_iter().zip(b).map(|(x,y)|x*y).sum()}
fn dcross(a:D3,b:D3)->D3{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn dlength(a:D3)->f64{ddot(a,a).sqrt()}
fn unit_gradient(a:D3)->Option<D3>{
    let len=dlength(a);
    if !len.is_finite()||len<=0.0{return None;}
    Some(dscale(a,1.0/len))
}
fn gradient_normal(a:Option<D3>)->Option<Vector3>{
    let [x,y,z]=unit_gradient(a?)?;let n=Vector3::new(x as f32,y as f32,z as f32);
    if !n.is_finite()||n==Vector3::ZERO{None}else{Some(n.normalized())}
}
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
    gradients:Vec<Option<Vector3>>,
    refinement:u8,
    sample_cost:usize,
    sample_work:usize,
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
        let linear_t = (f64::from(dp) / (f64::from(dp) - f64::from(dq))) as f32;
        let mut t=linear_t;
        if self.refinement>0{
            // Keep the old lattice-zero perturbation and avoid introducing
            // coincident nodes by solving extremely close to a grid
            // endpoint. Real roots on other shared edges are found only
            // once, in canonical edge orientation.
            let delta=q-p;let low=1e-4_f32;let high=1.0-low;
            let iterations=self.refinement;
            let mut sample_at=|r:f32|->Result<f64,SdfError>{
                self.sample_work=self.sample_work.checked_add(self.sample_cost).ok_or(SdfError::TooLarge)?;
                if self.sample_work>120_000_000{return Err(SdfError::TooLarge);}
                let d=f64::from(self.field.sample(p+delta*r).distance);
                if !d.is_finite(){return Err(SdfError::InvalidParameter);}Ok(d)
            };
            if linear_t>low&&linear_t<high{
                let (mut lo,mut hi)=(low,high);let (mut dlo,mut dhi)=(sample_at(lo)?,sample_at(hi)?);
                if dlo!=0.0&&dhi!=0.0&&dlo.is_sign_negative()!=dhi.is_sign_negative(){
                    let mut best=t;let mut residual=sample_at(t)?.abs();
                    // Safeguarded secant: use a midpoint if the secant
                    // would shrink the enclosing interval insufficiently.
                    // Never move outside the shared edge's bracket.
                    for _ in 0..iterations{
                        if residual==0.0{break;}
                        let span=hi-lo;
                        if span<=2.0*f32::EPSILON{break;}
                        let frac=(dlo/(dlo-dhi)) as f32;
                        let candidate=if (0.125..=0.875).contains(&frac){lo+span*frac}else{lo+span*0.5};
                        let d=sample_at(candidate)?;
                        if d.abs()<residual{best=candidate;residual=d.abs();}
                        if d==0.0{break;}
                        if d.is_sign_negative()==dlo.is_sign_negative(){lo=candidate;dlo=d;}else{hi=candidate;dhi=d;}
                    }
                    t=best;
                }
            }
        }
        self.sample_work=self.sample_work.checked_add(self.sample_cost).ok_or(SdfError::TooLarge)?;
        if self.refinement>0&&self.sample_work>120_000_000{return Err(SdfError::TooLarge);}
        let point = p + (q - p) * t;
        let (sample,gradient)=self.field.differential(point);
        let c=sample.color;
        if !point.is_finite() || !checked_color(c) {
            return Err(SdfError::InvalidParameter);
        }
        if self.geometry.positions.len() >= 1_000_000 {
            return Err(SdfError::TooLarge);
        }
        let i = self.geometry.positions.len() as u32;
        self.geometry.positions.push(point);
        self.geometry.colors.push(c);
        self.gradients.push(gradient_normal(gradient));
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
fn mesh_field(field: &Sdf, bounds: Bounds, cells: [usize; 3],refinement:u8) -> Result<BufferGeometry, SdfError> {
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
    let sample_cost=field.sample_cost();
    if count > 1_000_000
        || count
            .checked_mul(sample_cost)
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
        gradients:Vec::new(),
        refinement,sample_cost,sample_work:count*sample_cost,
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
    // Same indexed topology and positions: use the smooth implicit field
    // differential as the shading normal only when it agrees with the
    // oriented triangle fan. Sharp/tied/singular or unsupported branches
    // retain the geometric fallback. Grid-resolution silhouettes remain.
    for (normal,gradient) in mesh.geometry.normals.iter_mut().zip(mesh.gradients){
        if let Some(g)=gradient{if normal.dot(g)>0.0{*normal=g;}}
    }
    let report = mesh.geometry.topology_report()?;
    if !report.is_closed() || mesh.geometry.normals.contains(&Vector3::ZERO) {
        return Err(SdfError::DegenerateSurface);
    }
    Ok(mesh.geometry)
}
