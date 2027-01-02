//! f64 `Matrix4` / `Quaternion` / `Euler` operations of three.js r188 used by
//! the COLLADA parser and composer (column-major elements as in JS).
use super::ColladaMatrix;

pub(crate) const IDENTITY: ColladaMatrix = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// `MathUtils.degToRad`.
pub(crate) fn deg_to_rad(d: f64) -> f64 {
    d * (std::f64::consts::PI / 180.0)
}
/// `MathUtils.radToDeg`.
pub(crate) fn rad_to_deg(r: f64) -> f64 {
    r * (180.0 / std::f64::consts::PI)
}

/// `Matrix4.fromArray( array, offset )` with `undefined` elements as NaN.
pub(crate) fn from_fn(get: impl Fn(usize) -> f64) -> ColladaMatrix {
    let mut m = [0.0; 16];
    for (i, e) in m.iter_mut().enumerate() {
        *e = get(i);
    }
    m
}
pub(crate) fn from_array(a: &[f64]) -> ColladaMatrix {
    from_fn(|i| a.get(i).copied().unwrap_or(f64::NAN))
}
pub(crate) fn transpose(m: &ColladaMatrix) -> ColladaMatrix {
    let mut t = *m;
    for r in 0..4 {
        for c in 0..4 {
            t[c * 4 + r] = m[r * 4 + c];
        }
    }
    t
}
/// `a.multiply( b )` (`multiplyMatrices( a, b )`).
pub(crate) fn multiply(a: &ColladaMatrix, b: &ColladaMatrix) -> ColladaMatrix {
    let mut t = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            t[c * 4 + r] = a[r] * b[c * 4]
                + a[4 + r] * b[c * 4 + 1]
                + a[8 + r] * b[c * 4 + 2]
                + a[12 + r] * b[c * 4 + 3];
        }
    }
    t
}
/// `makeTranslation( x, y, z )`.
pub(crate) fn make_translation(x: f64, y: f64, z: f64) -> ColladaMatrix {
    let mut m = IDENTITY;
    m[12] = x;
    m[13] = y;
    m[14] = z;
    m
}
/// Row-major `Matrix4.set`.
fn set(r: [f64; 16]) -> ColladaMatrix {
    transpose(&r)
}
/// `makeRotationAxis( axis, angle )` (axis assumed normalized).
pub(crate) fn make_rotation_axis(axis: [f64; 3], angle: f64) -> ColladaMatrix {
    let c = angle.cos();
    let s = angle.sin();
    let t = 1.0 - c;
    let [x, y, z] = axis;
    let tx = t * x;
    let ty = t * y;
    set([
        tx * x + c,
        tx * y - s * z,
        tx * z + s * y,
        0.0,
        tx * y + s * z,
        ty * y + c,
        ty * z - s * x,
        0.0,
        tx * z - s * y,
        ty * z + s * x,
        t * z * z + c,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ])
}
/// `m.scale( v )`.
pub(crate) fn scale(m: &ColladaMatrix, v: [f64; 3]) -> ColladaMatrix {
    let mut t = *m;
    for col in 0..3 {
        for row in 0..4 {
            t[col * 4 + row] *= v[col];
        }
    }
    t
}
pub(crate) fn determinant(te: &ColladaMatrix) -> f64 {
    let (n11, n12, n13, n14) = (te[0], te[4], te[8], te[12]);
    let (n21, n22, n23, n24) = (te[1], te[5], te[9], te[13]);
    let (n31, n32, n33, n34) = (te[2], te[6], te[10], te[14]);
    let (n41, n42, n43, n44) = (te[3], te[7], te[11], te[15]);
    n41 * (n14 * n23 * n32 - n13 * n24 * n32 - n14 * n22 * n33 + n12 * n24 * n33 + n13 * n22 * n34
        - n12 * n23 * n34)
        + n42
            * (n11 * n23 * n34 - n11 * n24 * n33 + n14 * n21 * n33 - n13 * n21 * n34
                + n13 * n24 * n31
                - n14 * n23 * n31)
        + n43
            * (n11 * n24 * n32 - n11 * n22 * n34 - n14 * n21 * n32
                + n12 * n21 * n34
                + n14 * n22 * n31
                - n12 * n24 * n31)
        + n44
            * (-n13 * n22 * n31 - n11 * n23 * n32 + n11 * n22 * n33 + n13 * n21 * n32
                - n12 * n21 * n33
                + n12 * n23 * n31)
}
/// `invert()` (zero matrix when the determinant is 0).
pub(crate) fn invert(te: &ColladaMatrix) -> ColladaMatrix {
    let (n11, n21, n31, n41) = (te[0], te[1], te[2], te[3]);
    let (n12, n22, n32, n42) = (te[4], te[5], te[6], te[7]);
    let (n13, n23, n33, n43) = (te[8], te[9], te[10], te[11]);
    let (n14, n24, n34, n44) = (te[12], te[13], te[14], te[15]);
    let t11 =
        n23 * n34 * n42 - n24 * n33 * n42 + n24 * n32 * n43 - n22 * n34 * n43 - n23 * n32 * n44
            + n22 * n33 * n44;
    let t12 =
        n14 * n33 * n42 - n13 * n34 * n42 - n14 * n32 * n43 + n12 * n34 * n43 + n13 * n32 * n44
            - n12 * n33 * n44;
    let t13 =
        n13 * n24 * n42 - n14 * n23 * n42 + n14 * n22 * n43 - n12 * n24 * n43 - n13 * n22 * n44
            + n12 * n23 * n44;
    let t14 =
        n14 * n23 * n32 - n13 * n24 * n32 - n14 * n22 * n33 + n12 * n24 * n33 + n13 * n22 * n34
            - n12 * n23 * n34;
    let det = n11 * t11 + n21 * t12 + n31 * t13 + n41 * t14;
    if det == 0.0 {
        return [0.0; 16];
    }
    let d = 1.0 / det;
    [
        t11 * d,
        (n24 * n33 * n41 - n23 * n34 * n41 - n24 * n31 * n43 + n21 * n34 * n43 + n23 * n31 * n44
            - n21 * n33 * n44)
            * d,
        (n22 * n34 * n41 - n24 * n32 * n41 + n24 * n31 * n42 - n21 * n34 * n42 - n22 * n31 * n44
            + n21 * n32 * n44)
            * d,
        (n23 * n32 * n41 - n22 * n33 * n41 - n23 * n31 * n42 + n21 * n33 * n42 + n22 * n31 * n43
            - n21 * n32 * n43)
            * d,
        t12 * d,
        (n13 * n34 * n41 - n14 * n33 * n41 + n14 * n31 * n43 - n11 * n34 * n43 - n13 * n31 * n44
            + n11 * n33 * n44)
            * d,
        (n14 * n32 * n41 - n12 * n34 * n41 - n14 * n31 * n42 + n11 * n34 * n42 + n12 * n31 * n44
            - n11 * n32 * n44)
            * d,
        (n12 * n33 * n41 - n13 * n32 * n41 + n13 * n31 * n42 - n11 * n33 * n42 - n12 * n31 * n43
            + n11 * n32 * n43)
            * d,
        t13 * d,
        (n14 * n23 * n41 - n13 * n24 * n41 - n14 * n21 * n43 + n11 * n24 * n43 + n13 * n21 * n44
            - n11 * n23 * n44)
            * d,
        (n12 * n24 * n41 - n14 * n22 * n41 + n14 * n21 * n42 - n11 * n24 * n42 - n12 * n21 * n44
            + n11 * n22 * n44)
            * d,
        (n13 * n22 * n41 - n12 * n23 * n41 - n13 * n21 * n42 + n11 * n23 * n42 + n12 * n21 * n43
            - n11 * n22 * n43)
            * d,
        t14 * d,
        (n13 * n24 * n31 - n14 * n23 * n31 + n14 * n21 * n33 - n11 * n24 * n33 - n13 * n21 * n34
            + n11 * n23 * n34)
            * d,
        (n14 * n22 * n31 - n12 * n24 * n31 - n14 * n21 * n32 + n11 * n24 * n32 + n12 * n21 * n34
            - n11 * n22 * n34)
            * d,
        (n12 * n23 * n31 - n13 * n22 * n31 + n13 * n21 * n32 - n11 * n23 * n32 - n12 * n21 * n33
            + n11 * n22 * n33)
            * d,
    ]
}
/// `Quaternion.setFromRotationMatrix` (upper 3x3 unscaled).
pub(crate) fn quaternion_from_rotation_matrix(te: &ColladaMatrix) -> [f64; 4] {
    let (m11, m12, m13) = (te[0], te[4], te[8]);
    let (m21, m22, m23) = (te[1], te[5], te[9]);
    let (m31, m32, m33) = (te[2], te[6], te[10]);
    let trace = m11 + m22 + m33;
    if trace > 0.0 {
        let s = 0.5 / (trace + 1.0).sqrt();
        [(m32 - m23) * s, (m13 - m31) * s, (m21 - m12) * s, 0.25 / s]
    } else if m11 > m22 && m11 > m33 {
        let s = 2.0 * (1.0 + m11 - m22 - m33).sqrt();
        [0.25 * s, (m12 + m21) / s, (m13 + m31) / s, (m32 - m23) / s]
    } else if m22 > m33 {
        let s = 2.0 * (1.0 + m22 - m11 - m33).sqrt();
        [(m12 + m21) / s, 0.25 * s, (m23 + m32) / s, (m13 - m31) / s]
    } else {
        let s = 2.0 * (1.0 + m33 - m11 - m22).sqrt();
        [(m13 + m31) / s, (m23 + m32) / s, 0.25 * s, (m21 - m12) / s]
    }
}
/// `Matrix4.decompose( position, quaternion, scale )`.
pub(crate) fn decompose(te: &ColladaMatrix) -> ([f64; 3], [f64; 4], [f64; 3]) {
    let len = |a: f64, b: f64, c: f64| (a * a + b * b + c * c).sqrt();
    let mut sx = len(te[0], te[1], te[2]);
    let sy = len(te[4], te[5], te[6]);
    let sz = len(te[8], te[9], te[10]);
    if determinant(te) < 0.0 {
        sx = -sx;
    }
    let position = [te[12], te[13], te[14]];
    let mut m = *te;
    let (ix, iy, iz) = (1.0 / sx, 1.0 / sy, 1.0 / sz);
    for i in 0..3 {
        m[i] *= ix;
        m[4 + i] *= iy;
        m[8 + i] *= iz;
    }
    (position, quaternion_from_rotation_matrix(&m), [sx, sy, sz])
}
/// `Matrix4.compose( position, quaternion, scale )`.
pub(crate) fn compose(p: [f64; 3], q: [f64; 4], s: [f64; 3]) -> ColladaMatrix {
    let [x, y, z, w] = q;
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, xy, xz) = (x * x2, x * y2, x * z2);
    let (yy, yz, zz) = (y * y2, y * z2, z * z2);
    let (wx, wy, wz) = (w * x2, w * y2, w * z2);
    let [sx, sy, sz] = s;
    [
        (1.0 - (yy + zz)) * sx,
        (xy + wz) * sx,
        (xz - wy) * sx,
        0.0,
        (xy - wz) * sy,
        (1.0 - (xx + zz)) * sy,
        (yz + wx) * sy,
        0.0,
        (xz + wy) * sz,
        (yz - wx) * sz,
        (1.0 - (xx + yy)) * sz,
        0.0,
        p[0],
        p[1],
        p[2],
        1.0,
    ]
}
/// `Quaternion.setFromAxisAngle`.
pub(crate) fn quaternion_from_axis_angle(axis: [f64; 3], angle: f64) -> [f64; 4] {
    let half = angle / 2.0;
    let s = half.sin();
    [axis[0] * s, axis[1] * s, axis[2] * s, half.cos()]
}
/// `Quaternion.setFromEuler` (order XYZ).
pub(crate) fn quaternion_from_euler(e: [f64; 3]) -> [f64; 4] {
    let (c1, c2, c3) = ((e[0] / 2.0).cos(), (e[1] / 2.0).cos(), (e[2] / 2.0).cos());
    let (s1, s2, s3) = ((e[0] / 2.0).sin(), (e[1] / 2.0).sin(), (e[2] / 2.0).sin());
    [
        s1 * c2 * c3 + c1 * s2 * s3,
        c1 * s2 * c3 - s1 * c2 * s3,
        c1 * c2 * s3 + s1 * s2 * c3,
        c1 * c2 * c3 - s1 * s2 * s3,
    ]
}
/// `Euler.setFromQuaternion( q, 'XYZ' )` (what `Object3D` runs when its
/// quaternion changes).
pub(crate) fn euler_from_quaternion(q: [f64; 4]) -> [f64; 3] {
    let te = compose([0.0; 3], q, [1.0; 3]);
    let clamp = |v: f64| if v.is_nan() { v } else { v.clamp(-1.0, 1.0) };
    let (m11, m12, m13) = (te[0], te[4], te[8]);
    let (m22, m23) = (te[5], te[9]);
    let (m32, m33) = (te[6], te[10]);
    let y = clamp(m13).asin();
    if m13.abs() < 0.9999999 {
        [(-m23).atan2(m33), y, (-m12).atan2(m11)]
    } else {
        [m32.atan2(m22), y, 0.0]
    }
}
