//! EGL compositor damage uses a bottom-left coordinate origin.
use super::PixelRect;

pub(crate) const MAX_RECTS: usize = 8;

pub(crate) fn to_egl_rectangles(
    size: (i32, i32),
    damage: &[PixelRect],
) -> Option<[[i32; 4]; MAX_RECTS]> {
    let (width, height) = size;
    if width <= 0 || height <= 0 || damage.len() > MAX_RECTS {
        return None;
    }
    let mut rectangles = [[0; 4]; MAX_RECTS];
    for (target, source) in rectangles.iter_mut().zip(damage.iter().copied()) {
        *target = to_egl_rectangle(size, source)?;
    }
    Some(rectangles)
}

pub(crate) fn to_egl_rectangle(size: (i32, i32), source: PixelRect) -> Option<[i32; 4]> {
    let (width, height) = size;
    if width <= 0 || height <= 0 || !source.fits_in(width as usize, height as usize) {
        return None;
    }
    let x = source.x();
    let y = source.y();
    Some([
        x.start as i32,
        height - y.end as i32,
        x.len() as i32,
        y.len() as i32,
    ])
}

#[cfg(test)]
#[test]
fn swap_damage_flips_y_and_preserves_edge_exclusive_dimensions() {
    let a = PixelRect::new(2, 1, 6, 3).unwrap();
    let b = PixelRect::new(0, 5, 8, 6).unwrap();
    let out = to_egl_rectangles((8, 6), &[a, b]).unwrap();
    assert_eq!(out[..2], [[2, 3, 4, 2], [0, 0, 8, 1]]);
    assert_eq!(out[2..], [[0; 4]; MAX_RECTS - 2]);
    assert!(to_egl_rectangles((8, 5), &[b]).is_none());
    assert!(to_egl_rectangles((0, 6), &[]).is_none());
    assert!(to_egl_rectangles((8, 6), &[a; MAX_RECTS + 1]).is_none());
}
