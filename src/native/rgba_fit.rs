use std::io;

/// Fits an entire RGBA8 frame into a target frame, centering it without cropping.
///
/// Sizes are `(width, height)` in pixels. Both frames must be tightly packed,
/// row-major and premultiplied. The aspect-preserving fit rounds to the nearest
/// pixel (at least one per axis). Any odd extra pixel goes on the right or bottom.
/// Bilinear sampling uses pixel centers and clamps at the source edges. Equal
/// sizes copy directly. Every pixel outside the image is replaced by `matte`
/// (also premultiplied), not composited under transparent source pixels.
///
/// No Android API, permissions or Cargo features are required. Zero dimensions,
/// size overflow or a length other than `width * height * 4` return
/// [`io::ErrorKind::InvalidInput`] without changing `destination`.
#[doc(alias = "resize")]
#[doc(alias = "letterbox")]
pub fn fit_rgba(
    source: &[u8],
    source_size: (u32, u32),
    destination: &mut [u8],
    target_size: (u32, u32),
    matte: [u8; 4],
) -> io::Result<()> {
    let (sw, sh) = frame_size(source_size, source.len())
        .ok_or_else(|| invalid("provide a nonempty packed RGBA8 source matching source_size"))?;
    let (tw, th) = frame_size(target_size, destination.len()).ok_or_else(|| {
        invalid("provide a nonempty packed RGBA8 destination matching target_size")
    })?;
    if source_size == target_size {
        destination.copy_from_slice(source);
        return Ok(());
    }

    // Cross-products of u32 dimensions fit in u64, including the rounding bias.
    let scaled_width = sw as u64 * th as u64;
    let scaled_height = sh as u64 * tw as u64;
    let rounded = |n: u64, d: usize| ((n + d as u64 / 2) / d as u64).max(1) as usize;
    let (width, height) = if scaled_width <= scaled_height {
        (rounded(scaled_width, sh), th)
    } else {
        (tw, rounded(scaled_height, sw))
    };
    let left = (tw - width) / 2;
    let top = (th - height) / 2;
    let step_x = sw as f64 / width as f64;
    let step_y = sh as f64 / height as f64;
    // An odd integral shrink samples the exact center pixel on both axes.
    // Bilinear weights are all zero, so copying that pixel is the same
    // operation without the sample map or the redundant interpolations.
    let center_steps = odd_center_steps(sw, sh, width, height);
    // Horizontal sample coordinates depend only on x. Keep one bounded
    // map for sufficiently tall resizes, but never require extra memory
    // for the original fit operation to succeed.
    let x_map = if center_steps.is_none() && (width, height) != (sw, sh) {
        horizontal_samples(width, height, step_x, sw)
    } else {
        None
    };
    let source = source.as_chunks::<4>().0;
    let destination = destination.as_chunks_mut::<4>().0;
    for (y, row) in destination.chunks_exact_mut(tw).enumerate() {
        if y < top || y >= top + height {
            row.fill(matte);
            continue;
        }
        row[..left].fill(matte);
        row[left + width..].fill(matte);
        let image = &mut row[left..left + width];
        if (width, height) == (sw, sh) {
            image.copy_from_slice(&source[(y - top) * sw..][..sw]);
            continue;
        }
        if let Some((rx, ry)) = center_steps {
            let sy = (y - top) * ry + ry / 2;
            let source_row = &source[sy * sw..][..sw];
            for (pixel, center) in image.iter_mut().zip(source_row[rx / 2..].iter().step_by(rx)) {
                *pixel = *center;
            }
            continue;
        }
        let (y0, y1, fy) = sample(y - top, step_y, sh);
        let upper = &source[y0 * sw..][..sw];
        let lower = &source[y1 * sw..][..sw];
        if let Some(map) = &x_map {
            for (pixel, &(x0, x1, fx)) in image.iter_mut().zip(map) {
                sample_pixel(pixel, upper, lower, x0 as usize, x1 as usize, fx, fy);
            }
        } else {
            for (x, pixel) in image.iter_mut().enumerate() {
                let (x0, x1, fx) = sample(x, step_x, sw);
                for c in 0..4 {
                    let a = lerp(upper[x0][c] as f32, upper[x1][c] as f32, fx);
                    let b = lerp(lower[x0][c] as f32, lower[x1][c] as f32, fx);
                    pixel[c] = lerp(a, b, fy).round() as u8;
                }
            }
        }
    }
    Ok(())
}

fn odd_center_steps(sw: usize, sh: usize, width: usize, height: usize) -> Option<(usize, usize)> {
    if !sw.is_multiple_of(width) || !sh.is_multiple_of(height) {
        return None;
    }
    let (rx, ry) = (sw / width, sh / height);
    (rx & 1 == 1 && ry & 1 == 1 && (rx, ry) != (1, 1)).then_some((rx, ry))
}

// A u32 source dimension makes both indices representable in u32.
// The map retains at most 48 KiB (4096 entries, twelve bytes each).
type HorizontalSample = (u32, u32, f32);

fn horizontal_samples(
    width: usize, height: usize, step: f64, source_width: usize,
) -> Option<Vec<HorizontalSample>> {
    if !(16..=4096).contains(&width) || height < 8 {
        return None;
    }
    let mut map = Vec::new();
    map.try_reserve_exact(width).ok()?;
    for x in 0..width {
        let (x0, x1, fx) = sample(x, step, source_width);
        map.push((x0 as u32, x1 as u32, fx));
    }
    Some(map)
}

#[inline]
fn sample_pixel(
    pixel: &mut [u8; 4], upper: &[[u8; 4]], lower: &[[u8; 4]],
    x0: usize, x1: usize, fx: f32, fy: f32,
) {
    for c in 0..4 {
        let a = lerp(upper[x0][c] as f32, upper[x1][c] as f32, fx);
        let b = lerp(lower[x0][c] as f32, lower[x1][c] as f32, fx);
        pixel[c] = lerp(a, b, fy).round() as u8;
    }
}

/// Composite a tightly packed premultiplied RGBA8 overlay over a packed frame.
///
/// `origin` is the signed top-left corner in destination pixels. Portions outside
/// the destination are clipped. Both inputs must use the same color space. A fully
/// clipped overlay is a no-op. Invalid sizes or lengths are rejected before writing.
/// No Android APIs, permissions or features are required.
#[doc(alias = "source over")]
#[doc(alias = "watermark")]
pub fn overlay_rgba(
    source: &[u8],
    source_size: (u32, u32),
    destination: &mut [u8],
    target_size: (u32, u32),
    origin: (i32, i32),
) -> io::Result<()> {
    let (sw, sh) = frame_size(source_size, source.len())
        .ok_or_else(|| invalid("provide a complete RGBA8 overlay"))?;
    let (tw, th) = frame_size(target_size, destination.len())
        .ok_or_else(|| invalid("provide a complete RGBA8 destination"))?;
    let axis = |pos: i32, src: usize, dst: usize| {
        let from = pos.min(0).unsigned_abs() as usize;
        let to = pos.max(0) as usize;
        (
            from,
            to,
            src.saturating_sub(from).min(dst.saturating_sub(to)),
        )
    };
    let (sx, dx, width) = axis(origin.0, sw, tw);
    let (sy, dy, height) = axis(origin.1, sh, th);
    if width == 0 || height == 0 {
        return Ok(());
    }
    let input = source.as_chunks::<4>().0;
    let output = destination.as_chunks_mut::<4>().0;
    for y in 0..height {
        let row = &input[(sy + y) * sw + sx..][..width];
        let out = &mut output[(dy + y) * tw + dx..][..width];
        for (src, dst) in row.iter().zip(out) {
            match src[3] {
                0 => continue,
                255 => *dst = *src,
                alpha => {
                    let inverse = u16::from(255 - alpha);
                    for (value, &top) in dst.iter_mut().zip(src) {
                        let bottom = (u16::from(*value) * inverse + 127) / 255;
                        *value = top.saturating_add(bottom as u8);
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn overlays_clip_signed_origins_before_blending_premultiplied_pixels() {
    let mut dest = [0, 0, 90, 180, 10, 20, 30, 40];
    let src = [7, 8, 9, 255, 100, 0, 12, 128, 0, 0, 0, 0];
    overlay_rgba(&src, (3, 1), &mut dest, (2, 1), (-1, 0)).unwrap();
    assert_eq!(dest, [100, 0, 57, 218, 10, 20, 30, 40]);
    let before = dest;
    overlay_rgba(&src, (3, 1), &mut dest, (2, 1), (i32::MIN, i32::MAX)).unwrap();
    assert!(overlay_rgba(&src, (1, 2), &mut dest, (2, 1), (0, 0)).is_err());
    assert_eq!(dest, before);
}

fn frame_size((width, height): (u32, u32), bytes: usize) -> Option<(usize, usize)> {
    let (w, h) = (width as usize, height as usize);
    (bytes != 0 && w.checked_mul(h)?.checked_mul(4)? == bytes).then_some((w, h))
}

fn sample(index: usize, step: f64, length: usize) -> (usize, usize, f32) {
    let position = ((index as f64 + 0.5) * step - 0.5).clamp(0.0, (length - 1) as f64);
    let first = position as usize;
    let fraction = (position - first as f64) as f32;
    (first, (first + 1).min(length - 1), fraction)
}

/// Crossfades two tightly packed premultiplied RGBA8 frames in place.
///
/// Linearly interpolates every byte, including alpha, rounding to the nearest
/// integer. `amount` is the weight of `next`: `0.0` keeps `destination` and
/// `1.0` replaces it. Use the same dimensions and color space for both frames.
///
/// No Android API, permissions or Cargo features are required. Empty, unequal
/// or partial-pixel lengths and amounts outside `0.0..=1.0` (including NaN)
/// return [`io::ErrorKind::InvalidInput`] without changing `destination`.
#[doc(alias = "crossfade")]
#[doc(alias = "dissolve")]
pub fn blend_rgba(destination: &mut [u8], next: &[u8], amount: f32) -> io::Result<()> {
    if destination.is_empty() || destination.len() != next.len() || !next.len().is_multiple_of(4) {
        return Err(invalid("provide two nonempty RGBA8 frames of equal length"));
    }
    if !(0.0..=1.0).contains(&amount) {
        return Err(invalid("use a finite blend amount between 0 and 1"));
    }
    if amount == 1.0 {
        destination.copy_from_slice(next);
    } else if amount != 0.0 {
        for (out, &value) in destination.iter_mut().zip(next) {
            *out = lerp(*out as f32, value as f32, amount).round() as u8;
        }
    }
    Ok(())
}

fn lerp(a: f32, b: f32, amount: f32) -> f32 {
    a + (b - a) * amount
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_both_orientations_and_replaces_old_bars() {
        let matte = [1, 2, 3, 255];
        let source = [[0; 4], [200, 100, 20, 240]];
        let mut out = [[99; 4]; 16];
        let line = [source[0], [50, 25, 5, 60], [150, 75, 15, 180], source[1]];
        let source = source.as_flattened();
        for size in [(2, 1), (1, 2)] {
            fit_rgba(source, size, out.as_flattened_mut(), (4, 4), matte).unwrap();
            for y in 0..4 {
                for (x, &pixel) in line.iter().enumerate() {
                    let index = if size.0 == 2 { y * 4 + x } else { x * 4 + y };
                    assert_eq!(out[index], if y == 0 || y == 3 { matte } else { pixel });
                }
            }
        }
    }

    #[test]
    fn copies_exactly_or_samples_all_four_neighbors_before_rounding() {
        let source = [[0; 4], [1, 0, 0, 1], [0, 64, 0, 64], [0, 0, 128, 255]];
        let source = source.as_flattened();
        let mut out = [0; 16];
        fit_rgba(source, (2, 2), &mut out, (2, 2), [255; 4]).unwrap();
        assert_eq!(out, source);
        fit_rgba(source, (2, 2), &mut out[..4], (1, 1), [255; 4]).unwrap();
        assert_eq!(&out[..4], &[0, 16, 32, 80]);
    }

    #[test]
    fn crossfade_includes_alpha_and_has_exact_endpoints() {
        let mut out = [0, 80, 0, 128];
        let next = [255, 0, 1, 255];
        blend_rgba(&mut out, &next, 0.0).unwrap();
        assert_eq!(out, [0, 80, 0, 128]);
        blend_rgba(&mut out, &next, 0.5).unwrap();
        assert_eq!(out, [128, 40, 1, 192]);
        blend_rgba(&mut out, &next, 1.0).unwrap();
        assert_eq!(out, next);
    }

    #[test]
    fn rejects_invalid_inputs_before_writing() {
        let mut out = [9; 4];
        let one = (1, 1);
        for size in [(0, 1), (1, 2), (u32::MAX, u32::MAX)] {
            assert!(fit_rgba(&[0; 4], size, &mut out, one, [0; 4]).is_err());
            assert!(fit_rgba(&[0; 4], one, &mut out, size, [0; 4]).is_err());
        }
        assert!(fit_rgba(&[0; 5], one, &mut out, one, [0; 4]).is_err());
        assert!(blend_rgba(&mut out, &[0; 8], 1.0).is_err());
        assert!(blend_rgba(&mut out[..3], &[0; 3], 0.5).is_err());
        for amount in [-0.1, 1.1, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(blend_rgba(&mut out, &[0; 4], amount).is_err());
        }
        assert_eq!(out, [9; 4]);
    }
}

#[cfg(test)]
#[test]
fn odd_integral_fits_copy_exact_centers_and_preserve_matte() {
    for (sw, sh, tw, th, rx, ry) in [
        (9usize, 6usize, 3usize, 2usize, 3usize, 3usize),
        (15, 10, 3, 2, 5, 5),
        (9, 3, 3, 4, 3, 3),
        (3, 9, 4, 3, 3, 3),
    ] {
        let source: Vec<_> = (0..sw * sh).flat_map(|i| {
            [i as u8, (i * 17) as u8, (i * 31) as u8, (i * 47) as u8]
        }).collect();
        let matte = [19, 23, 29, 31];
        let mut dest = vec![0; tw * th * 4];
        fit_rgba(&source, (sw as u32, sh as u32), &mut dest, (tw as u32, th as u32), matte).unwrap();
        let (width, height) = (sw / rx, sh / ry);
        let (left, top) = ((tw - width) / 2, (th - height) / 2);
        for (y, row) in dest.as_chunks::<4>().0.chunks_exact(tw).enumerate() {
            for (x, pixel) in row.iter().enumerate() {
                let expected = if (left..left + width).contains(&x) && (top..top + height).contains(&y) {
                    let sx = (x - left) * rx + rx / 2;
                    let sy = (y - top) * ry + ry / 2;
                    source.as_chunks::<4>().0[sy * sw + sx]
                } else {
                    matte
                };
                assert_eq!(*pixel, expected);
            }
        }
    }
    assert_eq!(odd_center_steps(3840,2160,1280,720), Some((3,3)));
    assert_eq!(odd_center_steps(1920,1080,640,360), Some((3,3)));
    assert_eq!(odd_center_steps(1920,1080,960,540), None);
    assert_eq!(odd_center_steps(1920,1080,641,360), None);
    assert_eq!(odd_center_steps(1920,1080,3840,2160), None);
}

#[cfg(test)]
#[test]
fn horizontal_samples_preserve_exact_coordinates_and_bounded_admission() {
    assert_eq!(core::mem::size_of::<HorizontalSample>(), 12);
    assert!(horizontal_samples(15, 64, 1.0, 15).is_none());
    assert!(horizontal_samples(16, 7, 1.0, 16).is_none());
    assert!(horizontal_samples(4097, 16, 1.0, 4097).is_none());
    for width in [16, 17, 31, 64, 1920, 4096] {
        for source_width in [1, 2, 13, 16, 31, 641, 1920, 4096] {
            let step = source_width as f64 / width as f64;
            let map = horizontal_samples(width, 8, step, source_width).unwrap();
            assert_eq!(map.len(), width);
            for (x, &(a, b, f)) in map.iter().enumerate() {
                let (x0, x1, fx) = sample(x, step, source_width);
                assert_eq!((a as usize, b as usize, f.to_bits()), (x0, x1, fx.to_bits()));
            }
        }
    }
}

#[cfg(test)]
#[test]
fn mapped_and_scalar_rows_keep_every_channel_and_alpha_byte() {
    let mut seed = 0x1234_5678_u32;
    let mut bytes = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    };
    for source_width in [1, 2, 5, 17, 31, 641] {
        let upper: Vec<[u8; 4]> = (0..source_width).map(|_| core::array::from_fn(|_| bytes())).collect();
        let lower: Vec<[u8; 4]> = (0..source_width).map(|_| core::array::from_fn(|_| bytes())).collect();
        for width in [16, 17, 31, 63, 128, 1920, 4096] {
            let step = source_width as f64 / width as f64;
            let map = horizontal_samples(width, 8, step, source_width).unwrap();
            for fy in [0.0_f32, 0.125, 0.5, 0.75, 1.0] {
                for (x, &(x0, x1, fx)) in map.iter().enumerate() {
                    let (a, b, gx) = sample(x, step, source_width);
                    let mut mapped = [0; 4];
                    sample_pixel(&mut mapped, &upper, &lower, x0 as usize, x1 as usize, fx, fy);
                    let expected = core::array::from_fn(|c| {
                        let u = lerp(upper[a][c] as f32, upper[b][c] as f32, gx);
                        let l = lerp(lower[a][c] as f32, lower[b][c] as f32, gx);
                        lerp(u, l, fy).round() as u8
                    });
                    assert_eq!(mapped, expected);
                }
            }
        }
    }
}
