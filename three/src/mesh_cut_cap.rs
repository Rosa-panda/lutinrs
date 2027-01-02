//! Cap triangulation for closed-mesh plane cuts.
//! Only projected boundary loop geometry is used; the caller owns 3D positions.
//! The existing validated shape-cap triangulator can simplify collinear points.
//! Here each simplified boundary is expanded back to its original indexed edges,
//! so the cap exactly matches the directed cut boundary and cannot introduce T-junctions.
use crate::{MeshCutError,Path,Shape,Vector2};
use std::{collections::{BTreeMap,BTreeSet},cmp::Ordering};

const MAX_BOUNDARY:usize=4096;
const MAX_RINGS:usize=256;
const MAX_HOLES_PER_COMPONENT:usize=32;
const MAX_TRIANGLES:usize=MAX_BOUNDARY+2*MAX_RINGS;

fn key(p:Vector2)->[u32;2]{
    [if p.x==0.0{0}else{p.x.to_bits()},if p.y==0.0{0}else{p.y.to_bits()}]
}
// Error-free addition, with f64 intermediates. Every product of two finite f32
// coordinates is exactly representable as f64 (including f32 subnormals).
fn two_sum(a:f64,b:f64)->(f64,f64){
    let sum=a+b;
    let bv=sum-a;let av=sum-bv;
    let br=b-bv;let ar=a-av;
    (sum,ar+br)
}
fn expansion_sign(terms:[f64;6])->i8{
    // Grow a nonoverlapping expansion with at most six terms. The sign
    // of its largest nonzero component is the exact sum sign.
    let mut expansion=[0.0;6];let mut len=0usize;
    for term in terms{
        let mut q=term;let mut next=[0.0;6];let mut n=0usize;
        for &e in &expansion[..len]{
            let (sum,err)=two_sum(q,e);q=sum;
            if err!=0.0{next[n]=err;n+=1;}
        }
        if q!=0.0||n==0{next[n]=q;n+=1;}
        expansion=next;len=n;
    }
    let v=expansion[len-1];
    if v>0.0{1}else if v<0.0{-1}else{0}
}
/// Fast f64 determinant where well-separated; exact dyadic determinant
/// fallback for the six products of the input f32 coordinates.
fn orient(a:Vector2,b:Vector2,c:Vector2)->i8{
    let(ax,ay,bx,by,cx,cy)=(a.x as f64,a.y as f64,b.x as f64,b.y as f64,c.x as f64,c.y as f64);
    let left=(bx-ax)*(cy-ay);let right=(by-ay)*(cx-ax);
    let determinant=left-right;
    let error=(left.abs()+right.abs())*(8.0*f64::EPSILON);
    if determinant>error{return 1}
    if determinant< -error{return -1}
    if left==0.0&&right==0.0{return 0}
    expansion_sign([ax*by,bx*cy,cx*ay,-ay*bx,-by*cx,-cy*ax])
}
fn within(a:Vector2,b:Vector2,p:Vector2)->bool{
    a.x.min(b.x)<=p.x&&p.x<=a.x.max(b.x)&&a.y.min(b.y)<=p.y&&p.y<=a.y.max(b.y)
}
fn overlaps_box(a:Vector2,b:Vector2,c:Vector2,d:Vector2)->bool{
    a.x.min(b.x)<=c.x.max(d.x)&&c.x.min(d.x)<=a.x.max(b.x)&&
    a.y.min(b.y)<=c.y.max(d.y)&&c.y.min(d.y)<=a.y.max(b.y)
}
/// Closed segment intersection: crossings, overlap, or touching endpoints.
fn intersects(a:Vector2,b:Vector2,c:Vector2,d:Vector2)->bool{
    if !overlaps_box(a,b,c,d){return false}
    let (ab_c,ab_d,cd_a,cd_b)=(orient(a,b,c),orient(a,b,d),orient(c,d,a),orient(c,d,b));
    (ab_c*ab_d<0&&cd_a*cd_b<0)||
        (ab_c==0&&within(a,b,c))||(ab_d==0&&within(a,b,d))||
        (cd_a==0&&within(c,d,a))||(cd_b==0&&within(c,d,b))
}
fn inside(points:&[Vector2],ring:&[usize],p:Vector2)->Result<bool,MeshCutError>{
    let mut inside=false;
    for i in 0..ring.len(){
        let a=points[ring[i]];let b=points[ring[(i+1)%ring.len()]];
        let side=orient(a,b,p);
        if side==0&&within(a,b,p){return Err(MeshCutError::NonManifold)}
        if (a.y>p.y)!=(b.y>p.y){
            // Compare the ray crossing using determinant sign, not division.
            if (b.y>a.y&&side>0)||(b.y<a.y&&side<0){inside=!inside;}
        }
    }
    Ok(inside)
}
fn ring_winding(points:&[Vector2],ring:&[usize])->Result<i8,MeshCutError>{
    // The lexicographically leftmost/smallest-Y vertex of a simple ring
    // is a convex extreme corner. Its exact orientation gives winding
    // without cancellation in an area sum of far-translated coordinates.
    let mut i=0;
    for j in 1..ring.len(){
        let a=points[ring[i]];let b=points[ring[j]];
        if b.x<a.x||(b.x==a.x&&b.y<a.y){i=j}
    }
    let a=points[ring[(i+ring.len()-1)%ring.len()]];
    let b=points[ring[i]];let c=points[ring[(i+1)%ring.len()]];
    let side=orient(a,b,c);
    if side==0{return Err(MeshCutError::Precision)}Ok(side)
}
#[derive(Clone,Copy)]
struct BoundaryEdge{ring:usize,slot:usize,a:usize,b:usize}
fn make_path(points:&[Vector2],ring:&[usize])->Path{
    let mut path=Path::new();
    let p=points[ring[0]];path.move_to(p.x,p.y);
    for &id in &ring[1..]{let p=points[id];path.line_to(p.x,p.y);}
    // Closing edge is implicit in the shape triangulator. Do not add a
    // duplicate closing point, which would consume the sampling budget.
    path
}
fn positive(points:&[Vector2],t:[usize;3])->Result<(),MeshCutError>{
    if t[0]==t[1]||t[1]==t[2]||t[2]==t[0]||orient(points[t[0]],points[t[1]],points[t[2]])<=0{
        return Err(MeshCutError::Precision)
    }
    Ok(())
}
/// Expand a simplified edge back to its original ordered chain. Near-collinear
/// points rounded in the projection are admitted only if the dominant-axis
/// chain remains strictly monotonic and every replacement triangle has exact
/// positive projected orientation. Final directed-chain validation is mandatory.
fn expand_edge(points:&[Vector2],triangles:&mut Vec<[usize;3]>,chain:&[usize])->Result<(),MeshCutError>{
    if chain.len()<=2{return Ok(())}
    let a=chain[0];let b=chain[chain.len()-1];
    let p=points[a];let q=points[b];
    let x_axis=(q.x as f64-p.x as f64).abs()>=(q.y as f64-p.y as f64).abs();
    let coord=|id:usize|if x_axis{points[id].x}else{points[id].y};
    let order=coord(a).partial_cmp(&coord(b)).ok_or(MeshCutError::Precision)?;
    if order==Ordering::Equal{return Err(MeshCutError::Precision)}
    if chain.windows(2).any(|w|coord(w[0]).partial_cmp(&coord(w[1]))!=Some(order)){
        return Err(MeshCutError::Precision)
    }
    let mut hit=None;
    for (i,t) in triangles.iter().enumerate(){
        for j in 0..3{
            let x=t[j];let y=t[(j+1)%3];
            if x==b&&y==a{return Err(MeshCutError::NonManifold)}
            if x==a&&y==b{
                if hit.is_some(){return Err(MeshCutError::NonManifold)}
                hit=Some((i,t[(j+2)%3]));
            }
        }
    }
    let(i,c)=hit.ok_or(MeshCutError::NonManifold)?;
    let total=triangles.len().checked_add(chain.len()-2).filter(|&n|n<=MAX_TRIANGLES).ok_or(MeshCutError::Limit)?;
    // Replace the triangle with the fan about its opposite vertex. A second
    // boundary edge of the same original triangle can be expanded later.
    for (j,w) in chain.windows(2).enumerate(){
        let t=[w[0],w[1],c];positive(points,t)?;
        if j==0{triangles[i]=t;}else{triangles.push(t);}
    }
    if triangles.len()!=total{return Err(MeshCutError::Precision)}
    Ok(())
}
fn restore_ring(points:&[Vector2],ring:&[usize],surviving:&BTreeSet<usize>,triangles:&mut Vec<[usize;3]>)->Result<(),MeshCutError>{
    let keep:Vec<usize>=ring.iter().enumerate().filter_map(|(i,id)|surviving.contains(id).then_some(i)).collect();
    if keep.len()<3{return Err(MeshCutError::Precision)}
    for j in 0..keep.len(){
        let from=keep[j];let to=keep[(j+1)%keep.len()];
        let mut chain=vec![ring[from]];
        let mut i=(from+1)%ring.len();
        while i!=to{chain.push(ring[i]);i=(i+1)%ring.len();}
        chain.push(ring[to]);
        expand_edge(points,triangles,&chain)?;
    }
    Ok(())
}
fn validate_cap(points:&[Vector2],loops:&[Vec<usize>],triangles:&[[usize;3]],expected_triangles:usize)->Result<(),MeshCutError>{
    if triangles.len()!=expected_triangles{return Err(MeshCutError::NonManifold)}
    let mut boundary=BTreeMap::<(usize,usize),(usize,usize)>::new();
    for ring in loops{
        for i in 0..ring.len(){
            let a=ring[i];let b=ring[(i+1)%ring.len()];let key=(a.min(b),a.max(b));
            if boundary.insert(key,(a,b)).is_some(){return Err(MeshCutError::NonManifold)}
        }
    }
    // Every directed application boundary must appear once, identically
    // oriented; all internal edges appear exactly twice in opposite directions.
    // Together with strictly positive face orientations this specifies the
    // positive triangle 2-chain whose boundary is the given alternating rings.
    // No seam weld, extra point or removed boundary is silently accepted.
    let mut edges=BTreeMap::<(usize,usize),(usize,usize,u8)>::new();
    for &t in triangles{
        positive(points,t)?;
        for j in 0..3{
            let(a,b)=(t[j],t[(j+1)%3]);let key=(a.min(b),a.max(b));
            match edges.entry(key){
                std::collections::btree_map::Entry::Vacant(e)=>{e.insert((a,b,1));}
                std::collections::btree_map::Entry::Occupied(mut e)=>{
                    let (x,y,count)=e.get_mut();
                    if *count!=1||*x!=b||*y!=a{return Err(MeshCutError::NonManifold)}
                    *count=2;
                }
            }
        }
    }
    for (key,(a,b,count)) in edges{
        if count==1{
            if boundary.remove(&key)!=Some((a,b)){return Err(MeshCutError::NonManifold)}
        }else if boundary.contains_key(&key){return Err(MeshCutError::NonManifold)}
    }
    if !boundary.is_empty(){return Err(MeshCutError::NonManifold)}Ok(())
}

/// Triangulate cut loops in an already projected outward +Z coordinate
/// frame. The rings are implicitly closed; do not repeat their first vertex.
/// Outers must be CCW; holes CW; nested islands CCW, alternating by exact
/// containment depth. More than one outer/component is supported. Shared
/// IDs and exact projected point positions may not repeat across rings:
/// touching/crossing rings, self-crossing, backtracking and collapsed cut
/// positions fail explicitly. Only IDs referenced by the loops are read;
/// unused projected points can be placeholders.
///
/// Boundary vertices simplified by the shape helper are restored in their
/// exact original edge order, including near-collinear projection only when
/// monotonic restoration and exact positive orientation pass the final chain
/// validation. The shape triangulator supports at most
/// 32 immediate holes per component. Total bounds are 256 rings/4096
/// boundary references, with no generated new point IDs.
pub(crate) fn triangulate_cut_loops(points:&[Vector2],loops:&[Vec<usize>])->Result<Vec<[usize;3]>,MeshCutError>{
    if loops.len()>MAX_RINGS{return Err(MeshCutError::Limit)}
    if loops.is_empty(){return Ok(Vec::new())}
    let mut total=0usize;
    let mut ids=BTreeSet::new();let mut projected=BTreeMap::<[u32;2],usize>::new();
    let mut boundary_edges=Vec::new();
    for (r,ring) in loops.iter().enumerate(){
        if ring.len()<3{return Err(MeshCutError::Invalid)}
        total=total.checked_add(ring.len()).filter(|&n|n<=MAX_BOUNDARY).ok_or(MeshCutError::Limit)?;
        for (i,&id) in ring.iter().enumerate(){
            let p=*points.get(id).ok_or(MeshCutError::Invalid)?;
            if !p.is_finite(){return Err(MeshCutError::Precision)}
            if !ids.insert(id){return Err(MeshCutError::NonManifold)}
            if projected.insert(key(p),id).is_some(){return Err(MeshCutError::Precision)}
            boundary_edges.push(BoundaryEdge{ring:r,slot:i,a:id,b:ring[(i+1)%ring.len()]});
        }
    }
    // First reject adjacent backtracking, then every pair of nonadjacent
    // edges (including edges from separate rings). This is a bounded
    // quadratic sweep over <=4096 original boundary edges.
    for ring in loops{
        for i in 0..ring.len(){
            let a=points[ring[(i+ring.len()-1)%ring.len()]];
            let b=points[ring[i]];
            let c=points[ring[(i+1)%ring.len()]];
            if orient(a,b,c)==0&&(within(a,b,c)||within(b,c,a)){return Err(MeshCutError::NonManifold)}
        }
    }
    for (i,a) in boundary_edges.iter().enumerate(){
        for b in boundary_edges.iter().skip(i+1){
            if a.ring==b.ring{
                let n=loops[a.ring].len();
                if (a.slot+1)%n==b.slot||(b.slot+1)%n==a.slot{continue}
            }
            if intersects(points[a.a],points[a.b],points[b.a],points[b.b]){return Err(MeshCutError::NonManifold)}
        }
    }
    // With pairwise disjoint simple ring boundaries, testing a ring's
    // first vertex against another ring determines their nesting relation.
    let n=loops.len();let mut contains=vec![vec![false;n];n];
    for (i,outer) in loops.iter().enumerate(){
        for (j,inner) in loops.iter().enumerate(){
            if i!=j{contains[i][j]=inside(points,outer,points[inner[0]])?;}
        }
    }
    let mut parents=vec![None;n];
    for i in 0..n{
        let candidates:Vec<_>=(0..n).filter(|&j|contains[j][i]).collect();
        if !candidates.is_empty(){
            // The immediate parent is the innermost container. Avoid
            // selecting by approximate area, which can suffer cancellation.
            let mut direct=None;
            for &j in &candidates{
                if candidates.iter().all(|&k|k==j||contains[k][j]){
                    if direct.is_some(){return Err(MeshCutError::NonManifold)}
                    direct=Some(j);
                }
            }
            parents[i]=Some(direct.ok_or(MeshCutError::NonManifold)?);
        }
    }
    let mut depths=vec![0usize;n];
    for i in 0..n{
        let mut p=parents[i];let mut depth=0usize;
        while let Some(j)=p{depth+=1;if depth>=n{return Err(MeshCutError::NonManifold)}p=parents[j];}
        depths[i]=depth;
        let expected=if depth%2==0{1}else{-1};
        if ring_winding(points,&loops[i])?!=expected{return Err(MeshCutError::NonManifold)}
    }
    let mut all=Vec::<[usize;3]>::new();
    let mut expected_total=0usize;
    for outer in 0..n{
        if depths[outer]%2!=0{continue}
        let holes:Vec<_>=(0..n).filter(|&i|parents[i]==Some(outer)).collect();
        if holes.len()>MAX_HOLES_PER_COMPONENT{return Err(MeshCutError::UnsupportedFeature("more than 32 cap holes in one component"))}
        let mut shape=Shape::new();
        shape.contour=make_path(points,&loops[outer]);
        for &i in &holes{shape.holes.push(make_path(points,&loops[i]));}
        let(simplified,cap)=crate::shape::triangulate_shape_cap(&shape,1).map_err(MeshCutError::Geometry)?;
        let component_rings=std::iter::once(outer).chain(holes.iter().copied()).collect::<Vec<_>>();
        let component_ids:BTreeSet<_>=component_rings.iter().flat_map(|&i|loops[i].iter().copied()).collect();
        let mut mapped=Vec::<usize>::new();let mut surviving=BTreeSet::new();
        for p in simplified{
            let id=*projected.get(&key(p)).ok_or(MeshCutError::Precision)?;
            if !component_ids.contains(&id)||!surviving.insert(id){return Err(MeshCutError::Precision)}
            mapped.push(id);
        }
        let mut triangles=Vec::with_capacity(cap.len());
        for t in cap{
            let triangle=[
                *mapped.get(t[0]).ok_or(MeshCutError::Precision)?,
                *mapped.get(t[1]).ok_or(MeshCutError::Precision)?,
                *mapped.get(t[2]).ok_or(MeshCutError::Precision)?,
            ];
            positive(points,triangle)?;triangles.push(triangle);
        }
        for &i in &component_rings{restore_ring(points,&loops[i],&surviving,&mut triangles)?;}
        let expected=component_ids.len().checked_add(2*holes.len()).and_then(|n|n.checked_sub(2)).ok_or(MeshCutError::Limit)?;
        if triangles.len()!=expected{return Err(MeshCutError::NonManifold)}
        expected_total=expected_total.checked_add(expected).filter(|&n|n<=MAX_TRIANGLES).ok_or(MeshCutError::Limit)?;
        all.extend(triangles);
    }
    validate_cap(points,loops,&all,expected_total)?;Ok(all)
}
