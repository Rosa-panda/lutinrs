//! Synthetic static GLB/glTF resource and scene-selection fixtures.
use lutinrs_three::*;
fn glb(json:&str,chunks:&[([u8;4],&[u8])])->Vec<u8>{
    let mut j=json.as_bytes().to_vec();while !j.len().is_multiple_of(4){j.push(b' ');}
    let mut out=b"glTF".to_vec();out.extend(2u32.to_le_bytes());out.extend(0u32.to_le_bytes());
    out.extend((j.len() as u32).to_le_bytes());out.extend(b"JSON");out.extend(j);
    for (kind,bytes) in chunks{assert!(bytes.len().is_multiple_of(4));out.extend((bytes.len() as u32).to_le_bytes());out.extend(kind);out.extend_from_slice(bytes);}
    let n=out.len() as u32;out[8..12].copy_from_slice(&n.to_le_bytes());out
}
const SCENES:&str=r#"{"asset":{"version":"2.0","minVersion":"2.0","generator":"synthetic"},"nodes":[{"name":"first"},{"name":"second"}],"scenes":[{"name":"same","nodes":[0]},{"name":"same","nodes":[1]}],"scene":1}"#;
#[test]
fn authored_scene_selection_and_metadata(){
    let catalog=gltf_json_scene_catalog(SCENES.as_bytes()).unwrap();
    assert_eq!(catalog.asset.generator.as_deref(),Some("synthetic"));
    assert_eq!(catalog.default_scene,Some(1));assert_eq!(catalog.effective_default(),Some(1));
    assert_eq!(catalog.scenes[0].name.as_deref(),Some("same"));assert_eq!(catalog.scenes[1].root_nodes,vec![1]);
    let bytes=glb(SCENES,&[(*b"TEST",&[1,2,3,4])]);
    assert_eq!(glb_scene_catalog(&bytes).unwrap(),catalog);
    let default=import_glb(&bytes).unwrap();assert_eq!(default.children[0].object().name,"second");
    let select=GltfImportOptions{scene_index:Some(0),..Default::default()};
    let first=import_glb_with_options(&bytes,&[],&[],select).unwrap();
    assert_eq!(first.children[0].object().name,"first");
    assert_eq!(import_gltf_json_with_options(SCENES.as_bytes(),&[],&[],select).unwrap(),first);
    assert_eq!(import_glb_with_options(&bytes,&[],&[],GltfImportOptions{scene_index:Some(2),..select}),Err(ImportError::InvalidReference));
    let implicit=r#"{"asset":{"version":"2.0"},"scenes":[{}]}"#;
    let c=gltf_json_scene_catalog(implicit.as_bytes()).unwrap();assert_eq!(c.default_scene,None);assert_eq!(c.effective_default(),Some(0));
    let empty=r#"{"asset":{"version":"2.0"}}"#;
    assert_eq!(gltf_json_scene_catalog(empty.as_bytes()).unwrap().effective_default(),None);
}
fn triangle_json(first:&str)->String{
    format!(r#"{{"asset":{{"version":"2.0"}},"buffers":[{first},{{"uri":"index.bin","byteLength":6}}],"bufferViews":[{{"buffer":0,"byteLength":36}},{{"buffer":1,"byteLength":6}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}},{{"bufferView":1,"componentType":5123,"count":3,"type":"SCALAR"}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}],"nodes":[{{"name":"triangle","mesh":0}}],"scenes":[{{"nodes":[0]}}]}}"#)
}
#[test]
fn glb_mixed_embedded_and_caller_supplied_buffers(){
    let pos=[0.0f32,0.,0.,1.,0.,0.,0.,1.,0.].into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>();
    let indices=[0u8,0,1,0,2,0];
    let doc=triangle_json(r#"{"byteLength":36}"#);
    let binary=glb(&doc,&[(*b"BIN\0",&pos),(*b"TEST",&[0,0,0,0])]);
    assert!(import_glb(&binary).is_err()); // no implicit sidecar I/O
    let supplied=[None,Some(indices.as_slice())];
    let expected=import_gltf_json(doc.as_bytes(),&[Some(pos.as_slice()),Some(indices.as_slice())]).unwrap();
    assert_eq!(import_glb_with_options(&binary,&supplied,&[],Default::default()).unwrap(),expected);
    assert_eq!(import_glb_with_options(&binary,&[Some(pos.as_slice()),Some(indices.as_slice())],&[],Default::default()),Err(ImportError::InvalidContainer));
    assert_eq!(import_glb_with_options(&binary,&[None,Some(&indices[..4])],&[],Default::default()),Err(ImportError::InvalidContainer));
    let external=triangle_json(r#"{"uri":"positions.bin","byteLength":36}"#);
    let container=glb(&external,&[]);
    assert_eq!(import_glb_with_options(&container,&[Some(pos.as_slice()),Some(indices.as_slice())],&[],Default::default()).unwrap(),expected);
    assert!(import_glb(&container).is_err());
    let data=r#"{"asset":{"version":"2.0"},"buffers":[{"uri":"data:application/octet-stream;base64,AQIDBA==","byteLength":4}],"scenes":[{}]}"#;
    assert!(import_glb(&glb(data,&[])).is_ok());
}
#[test]
fn checked_container_and_catalog_boundaries(){
    let duplicate=glb(SCENES,&[(*b"JSON",b"{}  ")]);
    assert!(glb_scene_catalog(&duplicate).is_err());
    let misplaced=glb(SCENES,&[(*b"TEST",b"abcd"),(*b"BIN\0",b"abcd")]);
    assert!(glb_scene_catalog(&misplaced).is_err());
    let duplicate_bin=glb(SCENES,&[(*b"BIN\0",b"abcd"),(*b"BIN\0",b"abcd")]);
    assert!(glb_scene_catalog(&duplicate_bin).is_err());
    let min_version=r#"{"asset":{"version":"2.0","minVersion":"2.1"},"scenes":[{}]}"#;
    assert!(gltf_json_scene_catalog(min_version.as_bytes()).is_err());
    assert!(import_gltf_json(min_version.as_bytes(),&[]).is_err());
    let invalid_root=r#"{"asset":{"version":"2.0"},"nodes":[{}],"scenes":[{"nodes":[0,0]}]}"#;
    assert_eq!(gltf_json_scene_catalog(invalid_root.as_bytes()),Err(ImportError::InvalidScene));
    let unsupported=r#"{"asset":{"version":"2.0"},"extensionsRequired":["EXAMPLE_custom"],"scenes":[{}]}"#;
    assert!(import_glb(&glb(unsupported,&[(*b"TEST",b"abcd")])).is_err());
}
