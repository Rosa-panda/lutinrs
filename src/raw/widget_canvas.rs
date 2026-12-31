//! Size-dependent vector drawings. A fresh closure means new data on every
//! `view()` unless `.revision(...)` identifies *all* its inputs (including
//! theme). Size changes always redraw. No permissions; draw on the UI thread,
//! capture owned data, never read files or block in the closure.
//!
//! One update per second:
//! ```
//! use lutin_android_bridge::ui::*;
//! #[derive(Default)] struct Clock(u32);
//! impl App for Clock {
//!     fn view(&self) -> Node {
//!         let second = self.0;
//!         Node::canvas(move |c| {
//!             let (w,h)=c.size();
//!             c.rect((0.,0.,w*(second%60) as f32/60.,h),0xff257dd2);
//!         }).height(12).revision(second)
//!     }
//!     fn tick_ms(&self)->u32 { 1000 }
//!     fn tick(&mut self,_:&Ui)->Update { self.0+=1; Update::Rebuild }
//!     fn click(&mut self,_:i32,_:&Ui)->Update {Update::None}
//! }
//! ```
//! Static SVG icon (path data, not an XML document):
//! ```
//! use lutin_android_bridge::ui::{Node,Path,Paint};
//! let check = Path::svg("M4 12 l5 5 L20 6")?;
//! let button = Node::icon(check,24.,Paint::Stroke{color:0xff257dd2,width:2.})
//!     .id(3).description("Accept");
//! # Ok::<(),String>(())
//! ```
#![cfg_attr(not(target_os="android"),allow(dead_code))]
use super::{Align, Kind, Node};
use std::rc::Rc;
#[path="widget_svg.rs"] pub(crate) mod svg;
pub use svg::Path;
#[derive(Clone,Copy,Debug,PartialEq)]
pub enum Paint { Fill(u32), Stroke { color:u32, width:f32 } }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum PointerPhase { Down, Move, Up, Cancel }
/// Coordinates are local dp. An outside drag may give negative coordinates.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Pointer { pub phase:PointerPhase, pub x:f32,pub y:f32,pub width:f32,pub height:f32 }
#[derive(Clone,Debug,PartialEq)]
pub(crate) enum Shape {
    Lines(Vec<f32>,u32,f32),
    Rect((f32,f32,f32,f32),f32,u32),
    Circle((f32,f32),f32,u32),
    Text((f32,f32),String,f32,u32,Align),
    Path(Path,Paint),
}
/// A cloneable, comparable display list. Coordinates are dp; rectangles are
/// `(left,top,width,height)`, text origins are on the baseline.
pub struct Canvas {
    pub(crate) width:f32,
    pub(crate) height:f32,
    pub(crate) shapes:Vec<Shape>,
    pub(crate) line_spare:Vec<f32>,
}
impl Clone for Canvas {
    fn clone(&self) -> Self {
        Self { width:self.width, height:self.height, shapes:self.shapes.clone(), line_spare:Vec::new() }
    }
}
impl std::fmt::Debug for Canvas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Canvas").field("width", &self.width).field("height", &self.height)
            .field("shapes", &self.shapes).finish()
    }
}
impl PartialEq for Canvas {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width && self.height == other.height && self.shapes == other.shapes
    }
}
const MIN_SPARE_FLOATS: usize = 1024;
const MAX_SPARE_FLOATS: usize = 256 * 1024 / std::mem::size_of::<f32>();
// One empty allocation per drawing, not per shape. No live coordinate
// elements or shared Java array survive; retain bounded capacity only.
pub(crate) fn retain_line_spare(spare: &mut Vec<f32>, mut line: Vec<f32>) {
    let cap = line.capacity();
    if (MIN_SPARE_FLOATS..=MAX_SPARE_FLOATS).contains(&cap) && cap > spare.capacity() {
        line.clear();
        *spare = line;
    }
}
// Keep only empty allocations, never the strings, paths, or visible
// coordinates owned by the previous draw. Bounded scratch per screen.
// The slot is empty while the app callback and JNI run, so nested draws
// can use their own storage without borrowing across either boundary.
#[derive(Default)]
struct ScratchStorage {
    shapes: Vec<Shape>,
    line_spare: Vec<f32>,
}
#[derive(Default)]
pub(crate) struct ShapeScratch(std::cell::RefCell<ScratchStorage>);

impl ShapeScratch {
    const MAX_BYTES: usize = 64 * 1024;

    pub(crate) fn begin(&self, width: f32, height: f32) -> Canvas {
        let ScratchStorage { shapes, line_spare } = std::mem::take(&mut *self.0.borrow_mut());
        Canvas { width, height, shapes, line_spare }
    }

    pub(crate) fn recycle(&self, mut canvas: Canvas) {
        // An interrupted render may leave undrawn shapes. Recycle only
        // their bounded allocations, never their coordinates or other data.
        for shape in canvas.shapes.drain(..) {
            if let Shape::Lines(line, ..) = shape {
                retain_line_spare(&mut canvas.line_spare, line);
            }
        }
        let capacity = canvas.shapes.capacity();
        let keep_shapes = capacity != 0 && capacity <= Self::MAX_BYTES / std::mem::size_of::<Shape>();
        if !keep_shapes && canvas.line_spare.capacity() == 0 { return; }
        let mut available = self.0.borrow_mut();
        retain_line_spare(&mut available.line_spare, canvas.line_spare);
        // A nested draw may already have returned useful storage.
        if keep_shapes && capacity > available.shapes.capacity() {
            available.shapes = canvas.shapes;
        }
    }

    pub(crate) fn reset(&self) {
        *self.0.borrow_mut() = ScratchStorage::default();
    }
}

impl Canvas {
    pub fn size(&self)->(f32,f32){(self.width,self.height)}
    /// Consecutive segments with the same paint share one native draw call.
    pub fn line(&mut self,a:(f32,f32),b:(f32,f32),color:u32,width:f32){
        let coords=[a.0,a.1,b.0,b.1];
        if let Some(Shape::Lines(v,c,w))=self.shapes.last_mut(){if *c==color && *w==width {v.extend(coords);return;}}
        self.shapes.push(Shape::Lines(coords.to_vec(),color,width));
    }
    pub fn polyline(&mut self, points: &[(f32, f32)], color: u32, width: f32) {
        // Keep the single-line path and the original per-segment treatment
        // of NaN width, which deliberately does not compare equal to itself.
        if points.len() < 3 || width.is_nan() {
            for pair in points.windows(2) {
                self.line(pair[0], pair[1], color, width);
            }
            return;
        }
        let additional = (points.len() - 1) * 4;
        let append = |coords: &mut Vec<f32>| {
            coords.extend(points.windows(2).flat_map(|pair| {
                [pair[0].0, pair[0].1, pair[1].0, pair[1].1]
            }));
        };
        if let Some(Shape::Lines(coords, paint_color, paint_width)) = self.shapes.last_mut() {
            if *paint_color == color && *paint_width == width {
                coords.reserve(additional);
                append(coords);
                return;
            }
        }
        let mut coords = if (MIN_SPARE_FLOATS..=MAX_SPARE_FLOATS).contains(&additional)
            && self.line_spare.capacity() >= additional {
            std::mem::take(&mut self.line_spare)
        } else {
            Vec::with_capacity(additional)
        };
        append(&mut coords);
        self.shapes.push(Shape::Lines(coords, color, width));
    }
    pub fn polygon(&mut self,points:&[(f32,f32)],color:u32){if let Some(path)=Path::polygon(points){self.path(&path,Paint::Fill(color));}}
    pub fn rect(&mut self,bounds:(f32,f32,f32,f32),color:u32){self.round_rect(bounds,0.,color);}
    pub fn round_rect(&mut self,bounds:(f32,f32,f32,f32),radius:f32,color:u32){ self.shapes.push(Shape::Rect(bounds,radius,color)); }
    pub fn circle(&mut self,center:(f32,f32),radius:f32,color:u32){self.shapes.push(Shape::Circle(center,radius,color));}
    /// Draw left-aligned text at the given baseline origin. See [`Self::text_aligned`].
    pub fn text(&mut self, origin: (f32, f32), text: impl Into<String>, sp: f32, color: u32) {
        self.text_aligned(origin, text, sp, color, Align::Left);
    }
    /// Draw one line of text at `(x, y)` in dp, with size in sp and an ARGB color.
    /// Android uses the rendered text width to anchor its left edge, center or
    /// right edge at `x` according to [`Align`]. The baseline is always at `y`.
    pub fn text_aligned(
        &mut self,
        origin: (f32, f32),
        text: impl Into<String>,
        sp: f32,
        color: u32,
        align: Align,
    ) {
        self.shapes.push(Shape::Text(origin, text.into(), sp, color, align));
    }
    pub fn path(&mut self,path:&Path,paint:Paint){self.shapes.push(Shape::Path(path.clone(),paint));}
}
#[derive(Clone)]
pub(crate) enum Drawing {
    Dynamic(Rc<dyn Fn(&mut Canvas)>,Option<String>),
    Icon(Path,f32,Paint),
}
// Revision strings describe declarative equality, not drawing. A bound
// drawable only needs the execution payload. Keep that distinction so
// cloning a mounted callback does not allocate/copy its revision per frame.
#[derive(Clone)]
pub(crate) enum RenderDrawing {
    Dynamic(Rc<dyn Fn(&mut Canvas)>),
    Icon(Path, f32, Paint),
}
impl From<&Drawing> for RenderDrawing {
    fn from(drawing: &Drawing) -> Self {
        match drawing {
            Drawing::Dynamic(draw, _) => Self::Dynamic(Rc::clone(draw)),
            Drawing::Icon(path, size, paint) => Self::Icon(path.clone(), *size, *paint),
        }
    }
}
impl std::fmt::Debug for Drawing {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {f.write_str("Drawing")}
}
impl PartialEq for Drawing {
    fn eq(&self,other:&Self)->bool {match (self,other){
        (Self::Icon(p,v,c),Self::Icon(q,w,d))=> v==w && c==d && p==q,
        (Self::Dynamic(a,None),Self::Dynamic(b,None))=>Rc::ptr_eq(a,b),
        (Self::Dynamic(_,Some(a)),Self::Dynamic(_,Some(b)))=>a==b,
        _=>false,
    }}
}
impl Node {
    /// Set a finite height. Without `revision`, a new closure redraws on every rebuild.
    /// Give the canvas an ID to redraw it without rebuilding via [`crate::ui::Ui::set_canvas`].
    pub fn canvas(draw:impl Fn(&mut Canvas)+'static)->Self {Self::new(Kind::Canvas(Drawing::Dynamic(Rc::new(draw),None)))}
    /// Include every drawing input in the revision, including colors and row identity.
    pub fn revision(mut self,key:impl ToString)->Self {if let Kind::Canvas(Drawing::Dynamic(_,ref mut version))=self.kind{*version=Some(key.to_string());} self}
    /// Render a path in a square view box, preserving aspect ratio. Default size 24dp.
    pub fn icon(path:Path,view_box:f32,paint:Paint)->Self { Self::new(Kind::Canvas(Drawing::Icon(path,view_box.max(0.001),paint))).width(24).height(24) }
    /// Forward one-finger gestures. Vertical drags yield to a parent scroller;
    /// list row canvases remain passive and use App::row_click instead.
    pub fn pointer(mut self,id:impl Into<i32>)->Self { self.pointer=true; self.id(id) }
}

#[cfg(test)]
mod polyline_tests {
    use super::*;

    fn blank() -> Canvas {
        Canvas { width: 100., height: 100., shapes: Vec::new(), line_spare: Vec::new() }
    }

    fn line_batches(canvas: &Canvas) -> Vec<(Vec<u32>, u32, u32)> {
        canvas.shapes.iter().map(|shape| {
            let Shape::Lines(coords, color, width) = shape else { panic!("not a line batch") };
            (coords.iter().map(|value| value.to_bits()).collect(), *color, width.to_bits())
        }).collect()
    }

    #[test]
    fn polyline_preserves_per_segment_stream_and_paint_boundaries() {
        let points = [(0., -0.), (1., 2.), (f32::INFINITY, f32::NAN), (3., 4.)];
        for count in 0..=points.len() {
            for width in [-0., 2., f32::NAN] {
                for previous in [None, Some((1, 0.)), Some((2, 2.)), Some((1, 2.))] {
                    let mut expected = blank();
                    if let Some((color, old_width)) = previous {
                        expected.line((7., 8.), (9., 10.), color, old_width);
                    }
                    let mut actual = expected.clone();
                    for pair in points[..count].windows(2) {
                        expected.line(pair[0], pair[1], 1, width);
                    }
                    actual.polyline(&points[..count], 1, width);
                    assert_eq!(line_batches(&actual), line_batches(&expected));
                }
            }
        }
    }
}

#[cfg(test)]
mod shape_scratch_tests {
    use super::*;

    #[test]
    fn retains_one_bounded_line_allocation_without_affecting_canvas_value() {
        let scratch = ShapeScratch::default();
        let points: Vec<_> = (0..4000).map(|i| (i as f32, -(i as f32))).collect();
        let mut first = scratch.begin(80., 60.);
        first.polyline(&points, 0xff000000, 1.);
        let expected = first.clone();
        let Shape::Lines(line, ..) = first.shapes.pop().unwrap() else { panic!("line") };
        let pointer = line.as_ptr();
        let capacity = line.capacity();
        // This is the renderer's successful owned-batch path.
        retain_line_spare(&mut first.line_spare, line);
        scratch.recycle(first);

        let mut next = scratch.begin(80., 60.);
        assert_eq!(next.line_spare.capacity(), capacity);
        assert!(next.line_spare.is_empty());
        let clone = next.clone();
        assert_eq!(next, clone);
        assert_eq!(format!("{next:?}"), format!("{clone:?}"));
        assert_eq!(clone.line_spare.capacity(), 0);
        // While next owns its scratch, a nested draw has no alias.
        let mut nested = scratch.begin(1., 1.);
        assert!(nested.line_spare.is_empty());
        nested.polyline(&points[..1000], 1, 1.);
        scratch.recycle(nested);
        next.polyline(&points, 0xff000000, 1.);
        assert_eq!(next, expected);
        let Shape::Lines(line, ..) = &next.shapes[0] else { panic!("line") };
        assert_eq!(line.as_ptr(), pointer);
        // Interrupted-before-render path also returns the empty allocation.
        scratch.recycle(next);
        let mut next = scratch.begin(80., 60.);
        assert_eq!(next.line_spare.as_ptr(), pointer);
        assert!(next.line_spare.is_empty());
        next.polyline(&[(1., 2.), (3., 4.)], 1, 1.);
        assert_eq!(next.line_spare.as_ptr(), pointer);
        // An oversized batch never replaces the bounded spare.
        let mut large = Vec::with_capacity(MAX_SPARE_FLOATS + 1);
        large.push(1.);
        retain_line_spare(&mut next.line_spare, large);
        assert_eq!(next.line_spare.as_ptr(), pointer);
        scratch.recycle(next);
        scratch.reset();
        assert_eq!(scratch.begin(1., 1.).line_spare.capacity(), 0);
    }

    #[test]
    fn reuses_only_empty_bounded_storage_and_allows_nested_draws() {
        let scratch = ShapeScratch::default();
        let mut outer = scratch.begin(20., 30.);
        let path = Path::svg("M 0 0 L 1 2").unwrap();
        for _ in 0..100 {
            outer.circle((1., 2.), 3., 4);
        }
        outer.text((1., 2.), "a prior frame", 12., 4);
        outer.path(&path, Paint::Fill(4));
        let cap = outer.shapes.capacity();
        let pointer = outer.shapes.as_ptr();
        let mut nested = scratch.begin(2., 3.);
        assert_eq!(nested.size(), (2., 3.));
        assert!(nested.shapes.is_empty());
        nested.rect((1., 2., 3., 4.), 5);
        scratch.recycle(nested);
        // Simulate a failed renderer after it has consumed one shape.
        let first = outer.shapes.drain(..).next();
        assert!(matches!(first, Some(Shape::Circle(..))));
        scratch.recycle(outer);
        let mut next = scratch.begin(200., 300.);
        assert_eq!(next.size(), (200., 300.));
        assert!(next.shapes.is_empty());
        assert_eq!(next.shapes.capacity(), cap);
        assert_eq!(next.shapes.as_ptr(), pointer);
        next.text((1., 2.), "discard before drawing", 13., 4);
        scratch.recycle(next);
        let mut huge = scratch.begin(1., 1.);
        huge.shapes.reserve(ShapeScratch::MAX_BYTES / std::mem::size_of::<Shape>() + 1);
        scratch.recycle(huge);
        assert_eq!(scratch.begin(1., 1.).shapes.capacity(), 0);
        let mut reusable = scratch.begin(1., 1.);
        reusable.circle((0., 0.), 1., 2);
        scratch.recycle(reusable);
        scratch.reset();
        assert_eq!(scratch.begin(1., 1.).shapes.capacity(), 0);
    }
}


#[cfg(test)]
#[test]
fn bound_render_payload_preserves_execution_without_declaration_revision() {
    let mut canvas = Canvas { width: 10., height: 20., shapes: Vec::new() };
    let draw: Rc<dyn Fn(&mut Canvas)> = Rc::new(|c| c.circle((1., 2.), 3., 4));
    let declarative = Drawing::Dynamic(Rc::clone(&draw), Some("long revision".repeat(100)));
    let payload = RenderDrawing::from(&declarative);
    assert_eq!(Rc::strong_count(&draw), 3);
    let RenderDrawing::Dynamic(bound) = payload.clone() else { panic!() };
    assert!(Rc::ptr_eq(&bound, &draw));
    bound(&mut canvas);
    assert_eq!(canvas.shapes, vec![Shape::Circle((1., 2.), 3., 4)]);
    drop(declarative);
    bound(&mut canvas);
    assert_eq!(canvas.shapes.len(), 2);
    let path = Path::svg("M 0 0 L 1 2").unwrap();
    let payload = RenderDrawing::from(&Drawing::Icon(path.clone(), 24., Paint::Fill(3)));
    let RenderDrawing::Icon(retained, size, paint) = payload.clone() else { panic!() };
    assert!(retained.shares_verbs(&path));
    assert_eq!((size, paint), (24., Paint::Fill(3)));
}
