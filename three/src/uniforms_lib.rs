//! Static r188 UniformsLib defaults, from
//! src/renderers/shaders/UniformsLib.js (ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
//! No shader execution, renderer bindings, actual light/texture population,
//! GL state or GPU layout. Unbound sampler and empty array values remain
//! explicit instead of silently substituting a native texture or numeric zero.
use crate::{Color,Matrix3,UniformValue,Vector2};
use std::collections::BTreeMap;

#[derive(Clone,Debug,PartialEq)]
pub enum UniformPresetValue{
    Value(UniformValue),
    UnboundTexture,
    EmptyArray,
}
/// The source's struct-array `properties` map contains empty property
/// descriptors (None) or explicit defaults (Some), distinct from an actual
/// runtime light-array value. Ordinary uniforms have no property descriptors.
#[derive(Clone,Debug,PartialEq)]
pub struct UniformPreset{
    pub value:UniformPresetValue,
    pub properties:BTreeMap<String,Option<UniformValue>>,
}
impl UniformPreset{
    fn plain(value:UniformPresetValue)->Self{Self{value,properties:BTreeMap::new()}}
}
fn value(v:UniformValue)->UniformPreset{UniformPreset::plain(UniformPresetValue::Value(v))}
fn float(v:f32)->UniformPreset{value(UniformValue::Float(v))}
fn white()->UniformPreset{value(UniformValue::Color(Color::WHITE))}
fn vec2(x:f32,y:f32)->UniformPreset{value(UniformValue::Vector2(Vector2::new(x,y)))}
fn mat3()->UniformPreset{value(UniformValue::Matrix3(Matrix3::new()))}
fn texture()->UniformPreset{UniformPreset::plain(UniformPresetValue::UnboundTexture)}
fn empty()->UniformPreset{UniformPreset::plain(UniformPresetValue::EmptyArray)}
fn struct_array(fields:&[&str],shadow_intensity:bool)->UniformPreset{
    let mut properties=fields.iter().map(|&name|(name.to_owned(),None)).collect::<BTreeMap<_,_>>();
    if shadow_intensity{properties.insert("shadowIntensity".into(),Some(UniformValue::Float(1.0)));}
    UniformPreset{value:UniformPresetValue::EmptyArray,properties}
}
pub type UniformPresetSet=BTreeMap<String,UniformPreset>;

/// Native independently-owned static preset groups. This is data only,
/// intentionally distinct from UniformsUtils operations on actual values.
pub struct UniformsLib;
impl UniformsLib{
    pub const GROUPS:[&'static str;16]=[
        "common","specularmap","envmap","aomap","lightmap","bumpmap",
        "normalmap","displacementmap","emissivemap","metalnessmap",
        "roughnessmap","gradientmap","fog","lights","points","sprite",
    ];
    /// Each invocation returns an owned map. Unknown group is explicitly None.
    pub fn group(name:&str)->Option<UniformPresetSet>{
        let values=match name{
            "common"=>vec![
                ("diffuse",white()),("opacity",float(1.0)),("map",texture()),("mapTransform",mat3()),
                ("alphaMap",texture()),("alphaMapTransform",mat3()),("alphaTest",float(0.0)),
            ],
            "specularmap"=>vec![("specularMap",texture()),("specularMapTransform",mat3())],
            "envmap"=>vec![
                ("envMap",texture()),("envMapRotation",mat3()),("reflectivity",float(1.0)),
                ("ior",float(1.5)),("refractionRatio",float(0.98)),("dfgLUT",texture()),
            ],
            "aomap"=>vec![("aoMap",texture()),("aoMapIntensity",float(1.0)),("aoMapTransform",mat3())],
            "lightmap"=>vec![("lightMap",texture()),("lightMapIntensity",float(1.0)),("lightMapTransform",mat3())],
            "bumpmap"=>vec![("bumpMap",texture()),("bumpMapTransform",mat3()),("bumpScale",float(1.0))],
            "normalmap"=>vec![("normalMap",texture()),("normalMapTransform",mat3()),("normalScale",vec2(1.0,1.0))],
            "displacementmap"=>vec![
                ("displacementMap",texture()),("displacementMapTransform",mat3()),("displacementScale",float(1.0)),("displacementBias",float(0.0)),
            ],
            "emissivemap"=>vec![("emissiveMap",texture()),("emissiveMapTransform",mat3())],
            "metalnessmap"=>vec![("metalnessMap",texture()),("metalnessMapTransform",mat3())],
            "roughnessmap"=>vec![("roughnessMap",texture()),("roughnessMapTransform",mat3())],
            "gradientmap"=>vec![("gradientMap",texture())],
            "fog"=>vec![("fogDensity",float(0.00025)),("fogNear",float(1.0)),("fogFar",float(2000.0)),("fogColor",white())],
            "lights"=>{
                const DIRECTION_COLOR:&[&str]=&["direction","color"];
                const SHADOW:&[&str]=&["shadowBias","shadowNormalBias","shadowRadius","shadowMapSize"];
                const POINT_SHADOW:&[&str]=&["shadowBias","shadowNormalBias","shadowRadius","shadowMapSize","shadowCameraNear","shadowCameraFar"];
                vec![
                    ("ambientLightColor",empty()),
                    ("sunLights",struct_array(DIRECTION_COLOR,false)),
                    ("sunLightShadows",struct_array(SHADOW,true)),
                    ("sunShadowMatrix",empty()),("sunShadowCascade",empty()),
                    ("directionalLights",struct_array(DIRECTION_COLOR,false)),
                    ("directionalLightShadows",struct_array(SHADOW,true)),
                    ("directionalShadowMatrix",empty()),
                    ("spotLights",struct_array(&["color","position","direction","distance","coneCos","penumbraCos","decay"],false)),
                    ("spotLightShadows",struct_array(SHADOW,true)),
                    ("spotLightMap",empty()),("spotLightMatrix",empty()),
                    ("pointLights",struct_array(&["color","position","decay","distance"],false)),
                    ("pointLightShadows",struct_array(POINT_SHADOW,true)),
                    ("pointShadowMatrix",empty()),
                    ("hemisphereLights",struct_array(&["direction","skyColor","groundColor"],false)),
                    ("rectAreaLights",struct_array(&["color","position","width","height"],false)),
                    ("ltc_1",texture()),("ltc_2",texture()),
                    ("probesSH",empty()),("probesMin",empty()),("probesMax",empty()),
                    ("probesResolution",empty()),("probesIntensity",empty()),
                ]
            }
            "points"=>vec![
                ("diffuse",white()),("opacity",float(1.0)),("size",float(1.0)),("scale",float(1.0)),
                ("map",texture()),("alphaMap",texture()),("alphaMapTransform",mat3()),("alphaTest",float(0.0)),
                ("uvTransform",mat3()),
            ],
            "sprite"=>vec![
                ("diffuse",white()),("opacity",float(1.0)),("center",vec2(0.5,0.5)),("rotation",float(0.0)),
                ("map",texture()),("mapTransform",mat3()),("alphaMap",texture()),("alphaMapTransform",mat3()),
                ("alphaTest",float(0.0)),
            ],
            _=>return None,
        };
        Some(values.into_iter().map(|(key,v)|(key.to_owned(),v)).collect())
    }
    /// Merge named static groups in caller order; later group fields replace
    /// earlier fields. Unknown group or excessive input returns None.
    /// Does not discard unbound/default metadata or turn it into a real
    /// material uniform state.
    pub fn merge_groups(names:&[&str])->Option<UniformPresetSet>{
        if names.len()>256{return None;}
        let mut out=UniformPresetSet::new();
        for name in names{out.extend(Self::group(name)?);}
        Some(out)
    }
}
