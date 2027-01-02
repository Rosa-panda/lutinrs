//! `potpack`, source-level port of `examples/jsm/libs/potpack.module.js` as
//! vendored in Three.js r188 (commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
//! potpack by Vladimir Agafonkin (Mapbox), ISC License, Copyright (c) 2018,
//! Mapbox. Packs 2D rectangles into a near-square container.
//!
//! Ported exactly: total area and maximum width, stable sort by height
//! descending (`b.h - a.h`, ES2019 stable sort; NaN comparisons count as
//! equal), start width `max(ceil(sqrt(area / 0.95)), maxWidth)`, one empty
//! space unbounded at the bottom, backwards space search, the four
//! exact-fit / height-fit / width-fit / split cases (the exact-fit removal
//! is `pop` + move-last-into-slot, i.e. `swap_remove`), and the
//! `{ w, h, fill }` result with `fill = (area / (w * h)) || 0`.
//!
//! Deviation: the JS sorts the caller's array in place and writes `x` / `y`
//! on its objects; here boxes implement [`PotpackItem`] and the slice is
//! sorted in place the same way. A box the JS never places keeps
//! `x`/`y` `undefined`; here `set_position` is simply not called.

/// A box that [`potpack`] can place (`{ w, h }` in, `x`, `y` out).
pub trait PotpackItem {
    fn w(&self) -> f64;
    fn h(&self) -> f64;
    fn set_position(&mut self, x: f64, y: f64);
}

/// Plain `{ w, h, x, y }` box. `x`/`y` start as NaN (JS `undefined`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PotpackBox {
    pub w: f64,
    pub h: f64,
    pub x: f64,
    pub y: f64,
}
impl PotpackBox {
    pub fn new(w: f64, h: f64) -> Self {
        Self {
            w,
            h,
            x: f64::NAN,
            y: f64::NAN,
        }
    }
}
impl PotpackItem for PotpackBox {
    fn w(&self) -> f64 {
        self.w
    }
    fn h(&self) -> f64 {
        self.h
    }
    fn set_position(&mut self, x: f64, y: f64) {
        self.x = x;
        self.y = y;
    }
}

/// `{ w, h, fill }` returned by `potpack`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PotpackResult {
    /// Container width.
    pub w: f64,
    /// Container height.
    pub h: f64,
    /// Space utilization.
    pub fill: f64,
}

#[derive(Clone, Copy, Debug)]
struct Space {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// JS `Math.max` (NaN propagates).
fn jmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `potpack(boxes)`: sorts `boxes` by height (descending, stable) and sets
/// each box's position.
pub fn potpack<T: PotpackItem>(boxes: &mut [T]) -> PotpackResult {
    // calculate total box area and maximum box width
    let mut area = 0.0;
    let mut max_width = 0.0;
    for b in boxes.iter() {
        area += b.w() * b.h();
        max_width = jmax(max_width, b.w());
    }

    // sort the boxes for insertion by height, descending
    boxes.sort_by(|a, b| {
        let d = b.h() - a.h();
        if d > 0.0 {
            std::cmp::Ordering::Greater
        } else if d < 0.0 {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Equal
        }
    });

    // aim for a squarish resulting container,
    // slightly adjusted for sub-100% space utilization
    let start_width = jmax((area / 0.95).sqrt().ceil(), max_width);

    // start with a single empty space, unbounded at the bottom
    let mut spaces = vec![Space {
        x: 0.0,
        y: 0.0,
        w: start_width,
        h: f64::INFINITY,
    }];

    let mut width = 0.0;
    let mut height = 0.0;

    for b in boxes.iter_mut() {
        let (bw, bh) = (b.w(), b.h());
        // look through spaces backwards so that we check smaller spaces first
        for i in (0..spaces.len()).rev() {
            let space = spaces[i];
            // look for empty spaces that can accommodate the current box
            if bw > space.w || bh > space.h {
                continue;
            }
            // found the space; add the box to its top-left corner
            b.set_position(space.x, space.y);
            height = jmax(height, space.y + bh);
            width = jmax(width, space.x + bw);

            if bw == space.w && bh == space.h {
                // space matches the box exactly; remove it
                spaces.swap_remove(i);
            } else if bh == space.h {
                // space matches the box height; update it accordingly
                spaces[i].x += bw;
                spaces[i].w -= bw;
            } else if bw == space.w {
                // space matches the box width; update it accordingly
                spaces[i].y += bh;
                spaces[i].h -= bh;
            } else {
                // otherwise the box splits the space into two spaces
                spaces.push(Space {
                    x: space.x + bw,
                    y: space.y,
                    w: space.w - bw,
                    h: bh,
                });
                spaces[i].y += bh;
                spaces[i].h -= bh;
            }
            break;
        }
    }

    let fill = area / (width * height);
    PotpackResult {
        w: width,
        h: height,
        fill: if fill == 0.0 || fill.is_nan() {
            0.0
        } else {
            fill
        },
    }
}
