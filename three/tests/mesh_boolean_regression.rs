//! Focused finite-mesh Boolean regressions from synthetic geometry only.
use lutinrs_three::*;
fn volume(g:&BufferGeometry)->f64{
    g.indices.chunks_exact(3).map(|t|{let [a,b,c]=[g.positions[t[0]as usize],g.positions[t[1]as usize],g.positions[t[2]as usize]].map(|p|[p.x as f64,p.y as f64,p.z as f64]);
        (a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]))/6.0}).sum()
}
fn closed_volume(a:&BufferGeometry,b:&BufferGeometry,op:MeshBooleanOperation)->f64{
    let result=a.boolean_with(b,op,MeshBooleanOptions::default()).expect("finite Boolean");
    result.mesh.map_or(0.0,|m|{assert!(m.geometry.topology_report().unwrap().is_closed());volume(&m.geometry)})
}
fn volume_identities(a:&BufferGeometry,b:&BufferGeometry){
    let union=closed_volume(a,b,MeshBooleanOperation::Union);
    let intersection=closed_volume(a,b,MeshBooleanOperation::Intersection);
    let difference=closed_volume(a,b,MeshBooleanOperation::Difference);
    let tol=1e-5*(volume(a)+volume(b)).max(f64::MIN_POSITIVE);
    assert!((union+intersection-volume(a)-volume(b)).abs()<tol);
    assert!((difference+intersection-volume(a)).abs()<tol);
}
#[test]
fn rotated_box_finite_intersection(){
    let mut a:BufferGeometry=BoxGeometry::new(1.,1.,1.).into();a.rotate_x(0.4).unwrap().rotate_y(0.4).unwrap();
    let mut b:BufferGeometry=BoxGeometry::new(1.,1.,1.).into();b.translate(0.5,0.45,0.4).unwrap();
    volume_identities(&a,&b);
}
#[test]
fn closed_sphere_cut_preserves_cut_material_and_source_corners(){
    let a:BufferGeometry=BoxGeometry::new(2.,2.,2.).into();let mut b:BufferGeometry=SphereGeometry::new(0.75,24,12).into();b.translate(0.75,0.18,0.1).unwrap();
    let color=Color::hex(0x3478b8);let options=MeshBooleanOptions{cut_material:7,cut_color:Some(color),..Default::default()};
    let r=a.boolean_with(&b,MeshBooleanOperation::Difference,options).unwrap();let m=r.mesh.unwrap();
    assert!(m.geometry.topology_report().unwrap().is_closed());assert!(volume(&m.geometry)<volume(&a));assert!(m.groups.iter().any(|g|g.material_index==7));
    assert_eq!(m.geometry.positions.len(),r.corners.len());let mut cuts=0;
    for (i,c) in r.corners.iter().enumerate(){assert!((c.barycentric.iter().sum::<f64>()-1.0).abs()<1e-10);assert!(c.barycentric.iter().all(|&v|(0.0..=1.0).contains(&v)));
        if c.cut{cuts+=1;assert_eq!(c.operand,MeshBooleanOperand::Right);assert!(c.flipped);assert_eq!(m.geometry.colors[i],color);}}
    assert!(cuts>0);
    let typed=boolean_closed_typed_mesh(&a.to_typed().unwrap(),&b.to_typed().unwrap(),MeshBooleanOperation::Difference,options).unwrap();let t=typed.geometry.unwrap();t.validate().unwrap();assert!(t.groups.iter().any(|g|g.material_index==7));assert_eq!(typed.corners.len(),r.corners.len());
}
#[test]
fn common_overlap_coincidence_and_containment(){
    let a:BufferGeometry=BoxGeometry::new(1.,1.,1.).into();
    for (offset,size) in [([0.,0.,0.],1.),([1.8,0.,0.],1.),([1.,0.,0.],1.),([0.45,0.3,0.],1.),([0.1,0.,0.],0.5)]{
        let mut b:BufferGeometry=BoxGeometry::new(size,size,size).into();b.translate(offset[0],offset[1],offset[2]).unwrap();volume_identities(&a,&b);
    }
}
#[test]
fn isolated_point_tangent_does_not_return_pinch(){
    let a:BufferGeometry=BoxGeometry::new(2.,2.,2.).into();let mut b:BufferGeometry=SphereGeometry::new(0.75,24,12).into();b.translate(0.75,0.25,0.1).unwrap();
    assert!(a.boolean_with(&b,MeshBooleanOperation::Difference,MeshBooleanOptions::default()).is_err());
}

#[test]
fn ground_equator_and_coplanar_holes(){
    let ground:BufferGeometry=BoxGeometry::new(4.,1.,4.).into();
    for (r,x,z) in [(0.4,0.,0.),(0.4,0.7,-0.5),(0.35,1.25,0.4)]{
        for y in [0.5,0.53]{
            let mut b:BufferGeometry=SphereGeometry::new(r,16,8).into();b.translate(x,y,z).unwrap();
            let v=closed_volume(&ground,&b,MeshBooleanOperation::Difference);assert!(v<volume(&ground));
        }
    }
    let a:BufferGeometry=BoxGeometry::new(1.,1.,1.).into();
    for n in 3..=64{
        let b:BufferGeometry=CylinderGeometry::new(0.3,0.3,1.,n,1,false).into();
        let v=closed_volume(&a,&b,MeshBooleanOperation::Difference);assert!((v-(volume(&a)-volume(&b))).abs()<1e-5,"sides {n}");
    }
}
#[test]
fn tiny_axis_aligned_box_rounding(){
    let a:BufferGeometry=BoxGeometry::new(0.005,0.005,0.005).into();let mut b=a.clone();b.translate(0.002,0.001,0.001).unwrap();
    volume_identities(&a,&b);
}
