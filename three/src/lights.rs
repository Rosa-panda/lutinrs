//! Portable light objects, with Three.js r188 constructor order.
//!
//! A directional or spot target is a point in the parent's coordinate space,
//! instead of an independently shared Object3D handle. Light scale does not
//! affect emitted intensity. Scene lights are owned nodes.

use crate::{Color, Node, Object3D, Vector3};
use std::ops::{Deref, DerefMut};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightKind {
    Ambient,
    Hemisphere,
    Directional,
    Point,
    Spot,
    Environment,
}

/// Shared light parameters; fields not applicable to a given kind are ignored.
/// Intensities are linear and non-negative. Point/spot decay defaults to 2,
/// distance 0 means unbounded, and spot angles are radians.
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub object: Object3D,
    pub kind: LightKind,
    pub color: Color,
    pub intensity: f32,
    pub ground_color: Color,
    pub target: Vector3,
    pub distance: f32,
    pub decay: f32,
    pub angle: f32,
    pub penumbra: f32,
    pub cast_shadow: bool,
}

impl Light {
    pub(crate) fn new(kind: LightKind, color: Color, intensity: f32) -> Self {
        let mut object = Object3D::new();
        if matches!(kind, LightKind::Directional | LightKind::Spot | LightKind::Hemisphere) {
            object.position = Vector3::Y;
        }
        Self {
            object,
            kind,
            color,
            intensity,
            ground_color: Color::BLACK,
            target: Vector3::ZERO,
            distance: 0.0,
            decay: 2.0,
            angle: std::f32::consts::FRAC_PI_3,
            penumbra: 0.0,
            cast_shadow: false,
        }
    }
}

impl Deref for Light {
    type Target = Object3D;
    fn deref(&self) -> &Object3D {
        &self.object
    }
}
impl DerefMut for Light {
    fn deref_mut(&mut self) -> &mut Object3D {
        &mut self.object
    }
}

macro_rules! light_type {
    ($name:ident) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name(pub Light);
        impl Deref for $name {
            type Target = Light;
            fn deref(&self) -> &Light {
                &self.0
            }
        }
        impl DerefMut for $name {
            fn deref_mut(&mut self) -> &mut Light {
                &mut self.0
            }
        }
        impl From<$name> for Light {
            fn from(value: $name) -> Light {
                value.0
            }
        }
        impl From<$name> for Node {
            fn from(value: $name) -> Node {
                Node::Light(value.0)
            }
        }
    };
}

light_type!(AmbientLight);
impl AmbientLight {
    pub fn new(color: impl Into<Color>, intensity: f32) -> Self {
        Self(Light::new(LightKind::Ambient, color.into(), intensity))
    }
}

light_type!(HemisphereLight);
impl HemisphereLight {
    pub fn new(sky_color: impl Into<Color>, ground_color: impl Into<Color>, intensity: f32) -> Self {
        let mut light = Light::new(LightKind::Hemisphere, sky_color.into(), intensity);
        light.ground_color = ground_color.into();
        Self(light)
    }
}

light_type!(DirectionalLight);
impl DirectionalLight {
    pub fn new(color: impl Into<Color>, intensity: f32) -> Self {
        Self(Light::new(LightKind::Directional, color.into(), intensity))
    }
}

light_type!(PointLight);
impl PointLight {
    pub fn new(color: impl Into<Color>, intensity: f32, distance: f32, decay: f32) -> Self {
        let mut light = Light::new(LightKind::Point, color.into(), intensity);
        light.distance = distance;
        light.decay = decay;
        Self(light)
    }
}

light_type!(SpotLight);
impl SpotLight {
    pub fn new(
        color: impl Into<Color>,
        intensity: f32,
        distance: f32,
        angle: f32,
        penumbra: f32,
        decay: f32,
    ) -> Self {
        let mut light = Light::new(LightKind::Spot, color.into(), intensity);
        light.distance = distance;
        light.angle = angle;
        light.penumbra = penumbra;
        light.decay = decay;
        Self(light)
    }
}

light_type!(EnvironmentLight);
impl EnvironmentLight {
    /// Procedural hemispheric diffuse and reflected environment; this is a
    /// Rust studio extension, not a Three.js class.
    pub fn new(sky_color: impl Into<Color>, ground_color: impl Into<Color>, intensity: f32) -> Self {
        let mut light = Light::new(LightKind::Environment, sky_color.into(), intensity);
        light.ground_color = ground_color.into();
        Self(light)
    }
}
