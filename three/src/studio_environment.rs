//! CPU split-sum radiance prefilter. As in r188 PMREMGenerator, V = N:
//! sharp lobes use GGX importance sampling with a source mip per footprint;
//! broad lobes integrate a whole 16px cube. The CPU preview caps resolution,
//! not radiance. Only levels touched by the render are convolved.
use super::StudioError;
use crate::{SourceData, Texture, TextureFilter, TextureMapping, Vector2, Vector3};
use std::{
    f32::consts::{PI, TAU},
    sync::OnceLock,
};

const MAX_LOD: usize = 5;
const INTEGRATION: usize = 16;
const MAX_FACE: usize = 128;
const SAMPLES: u32 = 64;

// Native Texture::sample_cube face order and orientation, including +/-Y.
fn direction(face: usize, u: f32, v: f32) -> Vector3 {
    match face {
        0 => Vector3::new(1., -v, -u),
        1 => Vector3::new(-1., -v, u),
        2 => Vector3::new(u, 1., v),
        3 => Vector3::new(u, -1., -v),
        4 => Vector3::new(u, -v, 1.),
        _ => Vector3::new(-u, -v, -1.),
    }
}
fn project(Vector3 { x, y, z }: Vector3) -> (usize, f32, f32) {
    let (face, u, v, d) = if x.abs() >= y.abs() && x.abs() >= z.abs() {
        if x > 0. {
            (0, -z, -y, x)
        } else {
            (1, z, -y, -x)
        }
    } else if y.abs() >= z.abs() {
        if y > 0. {
            (2, x, z, y)
        } else {
            (3, x, -z, -y)
        }
    } else if z > 0. {
        (4, x, -y, z)
    } else {
        (5, -x, -y, -z)
    };
    (face, u / d, v / d)
}
fn center(i: usize, n: usize) -> f32 {
    (2 * i + 1) as f32 / n as f32 - 1.
}
fn bin(t: f32, n: usize) -> usize {
    (((t + 1.) * 0.5 * n as f32) as usize).min(n - 1)
}
fn mix(a: Vector3, b: Vector3, t: f32) -> Vector3 {
    a * (1. - t) + b * t
}
fn rgb([r, g, b, _]: [f32; 4]) -> Vector3 {
    Vector3::new(r, g, b)
}

#[derive(Clone, Copy, Default)]
struct Sum {
    r: f64,
    g: f64,
    b: f64,
    weight: f64,
}
impl Sum {
    fn add(&mut self, color: Vector3, weight: f32) {
        let w = f64::from(weight);
        self.r += f64::from(color.x) * w;
        self.g += f64::from(color.y) * w;
        self.b += f64::from(color.z) * w;
        self.weight += w;
    }
    fn mean(self) -> Vector3 {
        Vector3::new(
            (self.r / self.weight) as f32,
            (self.g / self.weight) as f32,
            (self.b / self.weight) as f32,
        )
    }
}

struct Cube {
    n: usize,
    data: Vec<Vector3>,
}
impl Cube {
    fn build(
        n: usize,
        mut at: impl FnMut(usize, usize, usize) -> Result<Vector3, StudioError>,
    ) -> Result<Self, StudioError> {
        let mut data = Vec::with_capacity(6 * n * n);
        for f in 0..6 {
            for y in 0..n {
                for x in 0..n {
                    let v = at(f, x, y)?;
                    if !v.is_finite() {
                        return Err(StudioError::InvalidScene);
                    }
                    data.push(v);
                }
            }
        }
        Ok(Self { n, data })
    }
    fn get(&self, f: usize, x: usize, y: usize) -> Vector3 {
        self.data[(f * self.n + y) * self.n + x]
    }
    // A bilinear tap across an edge belongs to the adjacent face, not the
    // clamped last row. At a cube vertex share the fourth tap three ways.
    fn tap(&self, f: usize, x: i32, y: i32) -> Vector3 {
        let n = self.n as i32;
        let (cx, cy) = (x.clamp(0, n - 1), y.clamp(0, n - 1));
        if x == cx && y == cy {
            return self.get(f, x as usize, y as usize);
        }
        let adjacent = |x, y| {
            let coord = |i: i32| (2 * i + 1) as f32 / n as f32 - 1.;
            let (face, u, v) = project(direction(f, coord(x), coord(y)));
            self.get(face, bin(u, self.n), bin(v, self.n))
        };
        if x != cx && y != cy {
            (self.get(f, cx as usize, cy as usize) + adjacent(x, cy) + adjacent(cx, y)) * (1. / 3.)
        } else {
            adjacent(x, y)
        }
    }
    fn sample(&self, (f, u, v): (usize, f32, f32)) -> Vector3 {
        let axis = |a: f32| {
            let p = (a + 1.) * (0.5 * self.n as f32) - 0.5;
            (p.floor() as i32, p - p.floor())
        };
        let ((x, tx), (y, ty)) = (axis(u), axis(v));
        mix(
            mix(self.tap(f, x, y), self.tap(f, x + 1, y), tx),
            mix(self.tap(f, x, y + 1), self.tap(f, x + 1, y + 1), tx),
            ty,
        )
    }
    fn reduce(
        n: usize,
        size: usize,
        mut read: impl FnMut(usize, usize, usize) -> Result<Vector3, StudioError>,
    ) -> Result<Self, StudioError> {
        Self::build(n, |f, x, y| {
            let mut sum = Sum::default();
            for j in y * size / n..(y + 1) * size / n {
                for i in x * size / n..(x + 1) * size / n {
                    let r = direction(f, center(i, size), center(j, size)).length();
                    sum.add(read(f, i, j)?, 1. / (r * r * r)); // cube solid-angle Jacobian
                }
            }
            Ok(sum.mean())
        })
    }
}

fn source(texture: &Texture) -> Result<Cube, StudioError> {
    let invalid = |_| StudioError::UnsupportedFeature("environment sampling");
    let [w, h, depth] = texture.source.get_size().map_err(invalid)?;
    let (w, h) = (w as usize, h as usize);
    if depth != 1 {
        return Err(StudioError::InvalidScene);
    }
    match (&texture.source.data, texture.mapping) {
        (
            SourceData::Cube(faces),
            TextureMapping::CubeReflection | TextureMapping::CubeRefraction,
        ) => {
            let read = |f: usize, x: usize, y: usize| {
                let c = faces[f].texel(x as u32, y as u32, 0).map_err(invalid)?;
                Ok(rgb(crate::environment_sh::linear_rgba(texture, c)))
            };
            if w > MAX_FACE {
                return Cube::reduce(MAX_FACE, w, read);
            }
            let base = Cube::build(w, read)?;
            let n = w.next_power_of_two().max(32);
            if n == w {
                return Ok(base);
            }
            Cube::build(n, |f, x, y| {
                Ok(base.sample((f, center(x, n), center(y, n))))
            })
        }
        (
            SourceData::Image(image),
            TextureMapping::EquirectangularReflection | TextureMapping::EquirectangularRefraction,
        ) => {
            let n = (w / 4).clamp(32, MAX_FACE).next_power_of_two();
            let identity = texture.uv_matrix().map_err(invalid)? == crate::Matrix3::new();
            let mut sampler = texture.clone();
            if identity {
                sampler.wrap_s = crate::Wrapping::Repeat;
            }
            // Never decimate a high-resolution HDR image by point sampling:
            // one sun texel may contain most of the light. Bin every source
            // center into a cube cell, weighted by its latitude strip area.
            let mut sums = Vec::new();
            if w > 3 * n || h > 2 * n {
                sums.resize(6 * n * n, Sum::default());
                let longitudes: Vec<_> = (0..w.min(16384))
                    .map(|x| (center(x, w) * PI).sin_cos())
                    .collect();
                for y in 0..h {
                    let (s, c) = (center(y, h) * (0.5 * PI)).sin_cos();
                    for x in 0..w {
                        let (sin, cos) = longitudes
                            .get(x)
                            .copied()
                            .unwrap_or_else(|| (center(x, w) * PI).sin_cos());
                        let (f, u, v) = project(Vector3::new(c * cos, s, c * sin));
                        let value = if identity {
                            let row = if texture.flip_y { h - 1 - y } else { y };
                            crate::environment_sh::linear_rgba(
                                texture,
                                image.texel(x as u32, row as u32, 0).map_err(invalid)?,
                            )
                        } else {
                            let uv = Vector2::new(
                                (x as f32 + 0.5) / w as f32,
                                (y as f32 + 0.5) / h as f32,
                            );
                            sampler
                                .sample(uv, TextureFilter::Nearest)
                                .map_err(invalid)?
                        };
                        sums[(f * n + bin(v, n)) * n + bin(u, n)].add(rgb(value), c);
                    }
                }
            }
            Cube::build(n, |f, x, y| {
                if let Some(sum) = sums.get((f * n + y) * n + x).filter(|s| s.weight > 0.) {
                    return Ok(sum.mean());
                }
                let d = direction(f, center(x, n), center(y, n));
                Ok(rgb(sampler
                    .sample_direction(d, TextureFilter::Linear)
                    .map_err(invalid)?))
            })
        }
        _ => Err(StudioError::UnsupportedFeature("environment mapping")),
    }
}

pub(super) struct Prefilter {
    source: Vec<Cube>,
    levels: [OnceLock<Result<Cube, StudioError>>; MAX_LOD],
}
impl Prefilter {
    pub(super) fn new(
        texture: &Texture,
        budget: &std::sync::atomic::AtomicUsize,
    ) -> Result<Self, StudioError> {
        use std::sync::atomic::Ordering::Relaxed;
        // Bound both input reads (including a full 4096px cube) and live
        // working cubes. The logical five filtered levels cost <= one more
        // base cube, including the 32px minimum used by small textures.
        let [w, h, _] = texture
            .source
            .get_size()
            .map_err(|_| StudioError::InvalidScene)?;
        let cube = matches!(&texture.source.data, SourceData::Cube(_));
        let n = (if cube { w } else { w / 4 } as usize)
            .clamp(32, MAX_FACE)
            .next_power_of_two();
        let pixels = w as usize * h as usize * if cube { 6 } else { 1 };
        let cost = (6 * n * n).max(pixels / 64);
        budget
            .try_update(Relaxed, Relaxed, |v| {
                v.checked_add(cost).filter(|&n| n <= 2_097_152)
            })
            .map_err(|_| StudioError::TooLarge)?;
        let mut source = vec![source(texture)?];
        while let Some(prev) = source.last().filter(|p| p.n > 1) {
            let smaller = Cube::reduce(prev.n / 2, prev.n, |f, x, y| Ok(prev.get(f, x, y)))?;
            source.push(smaller);
        }
        Ok(Self {
            source,
            levels: std::array::from_fn(|_| OnceLock::new()),
        })
    }
    fn convolve(&self, lod: usize) -> Result<Cube, StudioError> {
        let roughness = 1. - (1. - lod as f32 / MAX_LOD as f32).sqrt();
        let alpha = roughness * roughness;
        let a2 = alpha * alpha;
        let size = self.source[0].n;
        if lod <= 2 {
            // For V=N the GGX distribution and sample footprint depend only
            // on the stratum. Precompute the Hammersley lobe once per level.
            let bias = (size as f32).log2() + 0.5 * (6. / (SAMPLES as f32 * a2)).log2() + 0.5;
            let mut kernel = Vec::new();
            for i in 0..SAMPLES {
                let t = (i as f32 + 0.5) / SAMPLES as f32;
                let q = 1. / (1. - t + a2 * t);
                let nl = (1. - t - a2 * t) * q;
                if nl <= 0. {
                    continue;
                }
                let (s, c) = (TAU * i.reverse_bits() as f32 / 4294967296.).sin_cos();
                let radius = 2. * alpha * (t * (1. - t)).sqrt() * q;
                let mip = ((a2 * q).log2() + bias).clamp(0., (self.source.len() - 1) as f32);
                kernel.push((
                    nl,
                    c * radius,
                    s * radius,
                    mip.floor() as usize,
                    mip.fract(),
                ));
            }
            let n = (size >> lod).max(INTEGRATION);
            return Cube::build(n, |f, x, y| {
                let normal = direction(f, center(x, n), center(y, n)).normalized();
                let up = if normal.z.abs() < 0.999 {
                    Vector3::Z
                } else {
                    Vector3::X
                };
                let tangent = up.cross(normal).normalized();
                let bitangent = normal.cross(tangent);
                let mut sum = Sum::default();
                for &(nl, u, v, lo, t) in &kernel {
                    let p = project(normal * nl + tangent * u + bitangent * v);
                    let value = self.source[lo].sample(p);
                    sum.add(
                        if t > 0. {
                            mix(value, self.source[lo + 1].sample(p), t)
                        } else {
                            value
                        },
                        nl,
                    );
                }
                Ok(sum.mean())
            });
        }
        // The broad levels integrate all directions, pairing antipodes. At
        // roughness one the GGX denominator is constant (cosine convolution).
        let src = &self.source[(size / INTEGRATION).ilog2() as usize];
        let mut pairs = Vec::with_capacity(3 * src.n * src.n);
        for face in [0, 2, 4] {
            for y in 0..src.n {
                for x in 0..src.n {
                    let d = direction(face, center(x, src.n), center(y, src.n));
                    let inv = 1. / d.length();
                    let (f, u, v) = project(d * -1.);
                    pairs.push((
                        d * inv,
                        inv * inv * inv,
                        src.get(face, x, y),
                        src.get(f, bin(u, src.n), bin(v, src.n)),
                    ));
                }
            }
        }
        let n = [16, 12, 8][lod - 3];
        Cube::build(n, |f, x, y| {
            let normal = direction(f, center(x, n), center(y, n)).normalized();
            let mut sum = Sum::default();
            for &(l, omega, a, b) in &pairs {
                let dot = normal.dot(l);
                let nl = dot.abs().min(1.);
                let d = 1. + a2 + (a2 - 1.) * nl;
                sum.add(if dot >= 0. { a } else { b }, nl * omega / (d * d));
            }
            Ok(sum.mean())
        })
    }
    pub(super) fn sample(
        &self,
        direction: Vector3,
        roughness: f32,
    ) -> Result<[f32; 3], StudioError> {
        if !direction.is_finite() || direction == Vector3::ZERO || !roughness.is_finite() {
            return Err(StudioError::InvalidScene);
        }
        let p = project(direction);
        let at = |i: usize| {
            if i == 0 {
                return Ok(self.source[0].sample(p));
            }
            self.levels[i - 1]
                .get_or_init(|| self.convolve(i))
                .as_ref()
                .map(|c| c.sample(p))
                .map_err(|e| *e)
        };
        let r = roughness.clamp(0., 1.);
        let lod = (MAX_LOD as f32 * r * (2. - r)).min(MAX_LOD as f32);
        let lo = lod as usize;
        let a = at(lo)?;
        let value = if lod.fract() == 0. {
            a
        } else {
            mix(a, at(lo + 1)?, lod.fract())
        };
        Ok(value.to_array())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CubeTexture, PixelFormat, Source, TexelData, TextureImage};

    #[test]
    fn hdr_sun_survives_minification_and_spreads_without_a_mirror_spike() {
        let (w, h) = (1024, 512);
        let mut pixels = vec![0.; w * h];
        pixels[w * (h / 2)] = 100_000.; // one bright texel next to the longitude seam
        let image = TextureImage::new(
            w as u32,
            h as u32,
            1,
            PixelFormat::Red,
            TexelData::F32(pixels),
        )
        .unwrap();
        let mut texture = Texture::new(Source::new(SourceData::Image(image)));
        texture.mapping = TextureMapping::EquirectangularReflection;
        let map = Prefilter::new(&texture, &Default::default()).unwrap();
        let sample = |r, z| map.sample(Vector3::new(-1., 0., z), r).unwrap()[0];
        let mirror = sample(0., 0.);
        let glossy = sample(0.25, 0.);
        let rough = sample(0.6, 0.);
        let diffuse = sample(1., 0.);
        assert!(
            mirror > glossy && glossy > rough && rough > diffuse && diffuse > 0.5,
            "mirror={mirror}, glossy={glossy}, rough={rough}, diffuse={diffuse}"
        );
        assert!(sample(0.6, 0.25) > rough * 0.5);
        assert!((sample(0.6, 0.0001) - sample(0.6, -0.0001)).abs() < rough * 0.001);
        assert!(map.levels[0].get().is_none()); // no unrelated sharp-level bake
    }

    #[test]
    fn cube_edges_and_corners_share_linear_hdr_taps() {
        let faces = std::array::from_fn(|i| {
            TextureImage::new(
                1,
                1,
                1,
                PixelFormat::Rgb,
                TexelData::F32(vec![i as f32, 7., 0.]),
            )
            .unwrap()
        });
        let texture = CubeTexture::new(faces).unwrap();
        let map = Prefilter::new(&texture, &Default::default()).unwrap();
        for r in [0., 0.4, 1.] {
            for z in [0., 1.] {
                let a = map.sample(Vector3::new(1.00001, 1., z), r).unwrap();
                let b = map.sample(Vector3::new(1., 1.00001, z), r).unwrap();
                assert!((a[0] - b[0]).abs() < 0.001 && (a[1] - 7.).abs() < 0.0001);
            }
        }
    }
}
