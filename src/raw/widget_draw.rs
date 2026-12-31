//! Native drawable on a plain View. Android supplies the hardware Canvas and
//! retains its display list; no bitmap allocation or draw loop on a timer.
use super::*;
use super::super::super::{LocalFloatScratch,VmGlobalClass,VmWeakInstance};
use crate::ui::{Canvas,Paint,vector::{Drawing,RenderDrawing,Shape,ShapeScratch,retain_line_spare,svg::{Path,Verb}}};
use std::{cell::OnceCell,collections::HashMap};
const DRAW:&CStr=c"android/graphics/drawable/Drawable";
const CANVAS:&CStr=c"android/graphics/Canvas";
const PAINT:&CStr=c"android/graphics/Paint";
const PATH:&CStr=c"android/graphics/Path";
const LINE_ARRAY_LIMIT: usize = 65_536;

// Keep one small array separately from the ordinary array. Charts can
// alternate a full chunk and a small tail or short guide lines without
// repeatedly allocating the large array. Each entry still matches the
// exact draw length. The additional live Java payload is at most 16 KiB.
const SMALL_LINE_ARRAY_LIMIT: usize = 4_096;

struct LineArrays<T> {
    ordinary: Option<(T, usize)>,
    small: Option<(T, usize)>,
}

impl<T> LineArrays<T> {
    fn new() -> Self {
        Self { ordinary: None, small: None }
    }

    fn get<E>(&mut self, len: usize, create: impl FnOnce(usize) -> core::result::Result<T, E>)
        -> core::result::Result<&mut T, E> {
        let slot = if len <= SMALL_LINE_ARRAY_LIMIT { &mut self.small } else { &mut self.ordinary };
        if slot.as_ref().is_none_or(|(_, size)| *size != len) {
            // Retire the previous local before creating its replacement.
            drop(slot.take());
            *slot = Some((create(len)?, len));
        }
        Ok(&mut slot.as_mut().expect("array was inserted").0)
    }
}

// Only the five stable SDK Path verbs can enter this cache. Their class
// local remains live with the method IDs for the duration of one render.
#[derive(Clone, Copy)]
enum PathMethod {
    MoveTo,
    LineTo,
    QuadTo,
    CubicTo,
    Close,
}
impl PathMethod {
    fn descriptor(self) -> (&'static CStr, &'static CStr) {
        match self {
            Self::MoveTo => (c"moveTo", c"(FF)V"),
            Self::LineTo => (c"lineTo", c"(FF)V"),
            Self::QuadTo => (c"quadTo", c"(FFFF)V"),
            Self::CubicTo => (c"cubicTo", c"(FFFFFF)V"),
            Self::Close => (c"close", c"()V"),
        }
    }
}
struct PathMethods<C, M> {
    class: Option<C>,
    methods: [Option<M>; 5],
}
impl<C, M: Copy> PathMethods<C, M> {
    fn new() -> Self {
        Self { class: None, methods: [None; 5] }
    }
    fn resolve<E>(
        &mut self, op: PathMethod, find: impl FnOnce() -> std::result::Result<C, E>,
        lookup: impl FnOnce(&C, &CStr, &CStr) -> std::result::Result<M, E>,
    ) -> std::result::Result<M, E> {
        let slot = &mut self.methods[op as usize];
        if let Some(method) = *slot {
            return Ok(method);
        }
        let class = match &mut self.class {
            Some(class) => class,
            slot @ None => slot.insert(find()?),
        };
        let (name, sig) = op.descriptor();
        let method = lookup(class, name, sig)?;
        *slot = Some(method);
        Ok(method)
    }
}
// Fixed Canvas draw operations are resolved lazily for one render only.
// The Canvas is supplied by Android, and the retained local class keeps
// every cached method ID valid through all draws in that render.
#[derive(Clone, Copy)]
enum CanvasMethod {
    Line,
    Lines,
    RoundRect,
    Circle,
    Text,
    Path,
}
impl CanvasMethod {
    fn descriptor(self) -> (&'static CStr, &'static CStr) {
        match self {
            Self::Line => (c"drawLine", c"(FFFFLandroid/graphics/Paint;)V"),
            Self::Lines => (c"drawLines", c"([FLandroid/graphics/Paint;)V"),
            Self::RoundRect => (c"drawRoundRect", c"(FFFFFFLandroid/graphics/Paint;)V"),
            Self::Circle => (c"drawCircle", c"(FFFLandroid/graphics/Paint;)V"),
            Self::Text => (c"drawText", c"(Ljava/lang/String;FFLandroid/graphics/Paint;)V"),
            Self::Path => (c"drawPath", c"(Landroid/graphics/Path;Landroid/graphics/Paint;)V"),
        }
    }
}
struct CanvasMethods<C, M> {
    class: Option<C>,
    methods: [Option<M>; 6],
}
impl<C, M: Copy> CanvasMethods<C, M> {
    fn new() -> Self {
        Self { class: None, methods: [None; 6] }
    }
    fn resolve<E>(
        &mut self, op: CanvasMethod, find: impl FnOnce() -> std::result::Result<C, E>,
        lookup: impl FnOnce(&C, &CStr, &CStr) -> std::result::Result<M, E>,
    ) -> std::result::Result<M, E> {
        let slot = &mut self.methods[op as usize];
        if let Some(method) = *slot {
            return Ok(method);
        }
        let class = match &mut self.class {
            Some(class) => class,
            slot @ None => slot.insert(find()?),
        };
        let (name, sig) = op.descriptor();
        let method = lookup(class, name, sig)?;
        *slot = Some(method);
        Ok(method)
    }
}
// Android Paint enums are immutable singleton values. Keep at most the
// five used local references in one render, and never cache a failed lookup.
fn render_enum<T, E>(
    slot: &mut Option<T>, load: impl FnOnce() -> core::result::Result<T, E>,
) -> core::result::Result<&T, E> {
    Ok(match slot {
        Some(value) => value,
        slot @ None => slot.insert(load()?),
    })
}
// Numeric and enum properties can alternate for every chart point.
// Resolve their public Paint methods only when first used in this render;
// the class local stays live, and every original write/exception check remains.
#[derive(Clone, Copy)]
enum PaintMethod {
    Color,
    StrokeWidth,
    TextSize,
    Style,
    TextAlign,
}
impl PaintMethod {
    fn descriptor(self) -> (&'static CStr, &'static CStr) {
        match self {
            Self::Color => (c"setColor", c"(I)V"),
            Self::StrokeWidth => (c"setStrokeWidth", c"(F)V"),
            Self::TextSize => (c"setTextSize", c"(F)V"),
            Self::Style => (c"setStyle", c"(Landroid/graphics/Paint$Style;)V"),
            Self::TextAlign => (c"setTextAlign", c"(Landroid/graphics/Paint$Align;)V"),
        }
    }
}
struct PaintMethods<C, M> {
    class: Option<C>,
    methods: [Option<M>; 5],
}
impl<C, M: Copy> PaintMethods<C, M> {
    fn new() -> Self {
        Self { class: None, methods: [None; 5] }
    }
    fn resolve<E>(
        &mut self, op: PaintMethod, find: impl FnOnce() -> std::result::Result<C, E>,
        lookup: impl FnOnce(&C, &CStr, &CStr) -> std::result::Result<M, E>,
    ) -> std::result::Result<M, E> {
        let slot = &mut self.methods[op as usize];
        if let Some(method) = *slot {
            return Ok(method);
        }
        let class = match &mut self.class {
            Some(class) => class,
            slot @ None => slot.insert(find()?),
        };
        let (name, sig) = op.descriptor();
        let method = lookup(class, name, sig)?;
        *slot = Some(method);
        Ok(method)
    }
}

// A native Path is read, not modified, by Canvas.drawPath. Reuse only
// the last immutable Rust geometry within this render, e.g. fill + stroke.
// This cache owns at most one local reference and never leaves the render.
fn native_path<N, E>(
    last: &mut Option<(Path, N)>,
    path: Path,
    build: impl FnOnce(&Path) -> std::result::Result<N, E>,
) -> std::result::Result<&N, E> {
    if last.as_ref().is_some_and(|(old, _)| old.shares_verbs(&path)) {
        return Ok(&last.as_ref().expect("matching path is cached").1);
    }
    *last = None;
    let native = build(&path)?;
    Ok(&last.insert((path, native)).1)
}
// Java strings are immutable. Keep one small label local to this render,
// avoiding repeated NewString for the same chart/grid label. Large input
// remains transient; neither its Rust string nor JNI ref stays cached.
fn with_canvas_label<N, E, R>(
    recent: &mut Option<(String, N)>,
    text: String,
    make: impl FnOnce(&str) -> std::result::Result<N, E>,
    draw: impl FnOnce(&N) -> std::result::Result<R, E>,
) -> std::result::Result<R, E> {
    if text.len() > 256 || text.capacity() > 1024 {
        *recent = None;
        let native = make(&text)?;
        return draw(&native);
    }
    if !recent.as_ref().is_some_and(|(last, _)| *last == text) {
        *recent = None;
        let native = make(&text)?;
        *recent = Some((text, native));
    }
    draw(&recent.as_ref().expect("label is cached").1)
}

struct Bound {
    receiver:VmWeakInstance<'static,'static>,
    drawing:RenderDrawing,
    density:f32,
}
#[derive(Default)]
pub(super) struct Drawings {
    class:OnceCell<VmGlobalClass<'static,'static>>,
    next:Cell<i32>,
    items:RefCell<HashMap<i32,Bound>>,
    shapes:ShapeScratch,
}
impl Drawings {
    pub(super) fn reset(&self){self.items.borrow_mut().clear();self.shapes.reset();}
    pub(super) fn bind(&self,frame:&Frame<'_, '_>,view:Obj,drawing:&Drawing,density:f32,initial:bool)->Result<()> {
        let j=&frame.j;let env=j.0;
        if !initial {
            let native=j.object(view,VIEW,c"getForeground",c"()Landroid/graphics/drawable/Drawable;")?;
            let key=j.integer(native.ptr,DRAW,c"getLevel")?;
            let mut items = self.items.borrow_mut();
            if let Some(item) = items.get_mut(&key) {
                // A drawable level is only a lookup token, not proof of ownership.
                let receiver = item.receiver.local(env)?.ok_or(Error::UnexpectedJavaType("Canvas drawable"))?;
                if !unsafe { env.is_same_object(receiver.0.ptr, native.ptr) }? {
                    return Err(Error::UnexpectedJavaType("Canvas drawable"));
                }
                item.drawing = RenderDrawing::from(drawing);
                drop(items);
                return j.void(view, VIEW, c"invalidate", c"()V", &[]);
            }
        }
        let vm=VM.get().ok_or(Error::NullVm)?;
        if self.class.get().is_none(){
            // ColorDrawable supplies the Drawable lifecycle and constructor. We
            // only override draw(Canvas); the level is a private lookup token.
            let dex=crate::dex::registered_subclass("Ldev/lutinrs/ui/Vector;","Landroid/graphics/drawable/ColorDrawable;",&[crate::Method{name:"draw",params:&["Landroid/graphics/Canvas;"],ret:"V"}]);
            unsafe {
                let loader=env.activity_class_loader(frame.activity)?;
                let class=env.load_embedded_dex_class(Some(loader.as_raw()),&dex,c"dev.lutinrs.ui.Vector")?;
                class.register_natives(&[NativeMethod::new(c"draw",c"(Landroid/graphics/Canvas;)V",NonNull::new(draw as *mut c_void).unwrap()).ok_or(Error::InvalidClassName)?])?;
                let _=self.class.set(vm.keep_class(&class)?);
            }
        }
        let class=self.class.get().ok_or(Error::InvalidClassName)?.local(env)?;
        let receiver=unsafe{class.construct_no_args()}?;
        let key=self.next.get().wrapping_add(1);
        self.next.set(key);
        j.bool_arg(receiver.0.ptr,DRAW,c"setLevel",c"(I)Z",int(key))?;
        let mut items=self.items.borrow_mut();
        if key%32==0 {items.retain(|_,v| !matches!(v.receiver.local(env),Ok(None)));}
        items.insert(key,Bound{receiver:vm.keep_weak_instance(&receiver)?,drawing:RenderDrawing::from(drawing),density});
        drop(items);
        j.void(view,VIEW,c"setForeground",c"(Landroid/graphics/drawable/Drawable;)V",&[obj(receiver.0.ptr)])
    }
}
impl<'a, 't> Jni<'a, 't>{
    pub(super) fn bool_arg(&self,p:Obj,class:&CStr,name:&CStr,sig:&CStr,arg:JValue)->Result<bool>{
        let env=self.0;let ty=env.find_class(class)?;let mid=method_id(env,&ty,name,sig,"UI bool method")?;
        let table=env.ready_table()?;
        // SAFETY: fixed SDK signatures and exactly one registered argument.
        let ok=unsafe {addr_of!((*table).call_boolean_method_a).read().ok_or(Error::MissingFunction("CallBooleanMethodA"))?(env.ptr.as_ptr(),p.as_ptr(),mid.as_ptr(),&arg)};
        if env.exception_pending()? {return Err(Error::PendingException);}Ok(ok!=0)
    }
    fn paint_style(&self, p: Obj, stroke: bool, styles: &mut [Option<OwnedRef<'a, 't>>; 2], methods: &mut PaintMethods<LocalClass<'a, 't>, Obj>) -> Result<()> {
        let style = render_enum(&mut styles[usize::from(stroke)], || {
            let name = new_key(self.0, if stroke { "STROKE" } else { "FILL" })?;
            self.static_object(c"android/graphics/Paint$Style", c"valueOf",
                c"(Ljava/lang/String;)Landroid/graphics/Paint$Style;", &[obj(name.ptr)])
        })?;
        self.paint_property(methods, p, PaintMethod::Style, obj(style.ptr))
    }
    fn paint_align(&self, p: Obj, align: Align, aligns: &mut [Option<OwnedRef<'a, 't>>; 3], methods: &mut PaintMethods<LocalClass<'a, 't>, Obj>) -> Result<()> {
        let (slot, name) = match align {
            Align::Left => (0, "LEFT"),
            Align::Center => (1, "CENTER"),
            Align::Right => (2, "RIGHT"),
        };
        let value = render_enum(&mut aligns[slot], || {
            let name = new_key(self.0, name)?;
            self.static_object(
                c"android/graphics/Paint$Align",
                c"valueOf",
                c"(Ljava/lang/String;)Landroid/graphics/Paint$Align;",
                &[obj(name.ptr)],
            )
        })?;
        self.paint_property(methods, p, PaintMethod::TextAlign, obj(value.ptr))
    }
    fn path_verb(
        &self, cache: &mut PathMethods<LocalClass<'a, 't>, Obj>, path: Obj,
        op: PathMethod, args: &[JValue],
    ) -> Result<()> {
        let method = cache.resolve(op, || self.0.find_class(PATH),
            |class, name, sig| method_id(self.0, class, name, sig, "UI method"))?;
        self.call_resolved_void(path, method, args)
    }
    fn canvas_shape(
        &self, cache: &mut CanvasMethods<LocalClass<'a, 't>, Obj>, canvas: Obj,
        op: CanvasMethod, args: &[JValue],
    ) -> Result<()> {
        let method = cache.resolve(op, || self.0.find_class(CANVAS),
            |class, name, sig| method_id(self.0, class, name, sig, "UI method"))?;
        self.call_resolved_void(canvas, method, args)
    }
    fn paint_property(
        &self, cache: &mut PaintMethods<LocalClass<'a, 't>, Obj>, paint: Obj,
        op: PaintMethod, arg: JValue,
    ) -> Result<()> {
        let method = cache.resolve(op, || self.0.find_class(PAINT),
            |class, name, sig| method_id(self.0, class, name, sig, "UI method"))?;
        self.call_resolved_void(paint, method, &[arg])
    }
    fn render_shapes(&self,canvas:Obj,list:&mut Canvas,density:f32,activity:&Global)->Result<()>{
        let paint=self.construct(PAINT,c"(I)V",&[int(1)])?;
        let p=paint.ptr;
        // Icon ends and polyline corners are round. Butt caps leave notches.
        for (name,class,sig) in [(c"setStrokeCap",c"android/graphics/Paint$Cap",c"(Landroid/graphics/Paint$Cap;)V"),(c"setStrokeJoin",c"android/graphics/Paint$Join",c"(Landroid/graphics/Paint$Join;)V")] {
            let round=new_key(self.0,"ROUND")?;
            let sig_of=if name==c"setStrokeCap"{c"(Ljava/lang/String;)Landroid/graphics/Paint$Cap;"}else{c"(Ljava/lang/String;)Landroid/graphics/Paint$Join;"};
            let style=self.static_object(class,c"valueOf",sig_of,&[obj(round.ptr)])?;
            self.void(p,PAINT,name,sig,&[obj(style.ptr)])?;
        }
        let mut styles = [None, None];
        let mut aligns = [None, None, None];
        let mut paint_methods = PaintMethods::new();
        let mut color=None; let mut width=0.;let mut stroke=false;
        let mut text_align = Align::Left; // Android's default for a new Paint.
        let mut text_size = None; // One new Paint per render; no cross-frame state.
        let mut text_context = None; // Only promote the Activity when text is drawn.
        let mut line_arrays = LineArrays::<LocalFloatScratch<'_, '_>>::new();
        let mut path_methods = PathMethods::new();
        let mut canvas_methods = CanvasMethods::new();
        let mut recent_path = None;
        let mut recent_label = None;
        let line_spare = &mut list.line_spare;
        for shape in list.shapes.drain(..) {
            let (c,w)=match &shape {
                Shape::Lines(_,c,w)|Shape::Path(_,Paint::Stroke{color:c,width:w})=>(*c,Some(*w)),
                Shape::Path(_,Paint::Fill(c))|Shape::Text(_,_,_,c,_)|Shape::Circle(_,_,c)|Shape::Rect(_,_,c)=>(*c,None),
            };
            if color!=Some(c){self.paint_property(&mut paint_methods,p,PaintMethod::Color,int(c as i32))?;color=Some(c);}
            if let Some(w)=w {if w!=width {self.paint_property(&mut paint_methods,p,PaintMethod::StrokeWidth,float(w))?;width=w;}}
            if stroke!=w.is_some(){stroke=w.is_some();self.paint_style(p,stroke,&mut styles,&mut paint_methods)?;}
            match shape {
                Shape::Lines(v,..) if v.len()==4=>self.canvas_shape(&mut canvas_methods,canvas,CanvasMethod::Line,&[float(v[0]),float(v[1]),float(v[2]),float(v[3]),obj(p)])?,
                Shape::Lines(v,..)=>{
                    for part in v.chunks(LINE_ARRAY_LIMIT){
                        let array = line_arrays.get(part.len(), |size| self.0.new_float_array(size))?;
                        // NewFloatArray returned this live
                        // local float[] of the exact chunk length, fully
                        // overwritten here. Canvas uses/copies the values
                        // during the call, not the array after it returns.
                        array.write_exact(part)?;
                        self.canvas_shape(&mut canvas_methods,canvas,CanvasMethod::Lines,&[obj(array.array.ptr),obj(p)])?;
                    }
                    retain_line_spare(line_spare, v);
                }
                Shape::Rect((x,y,w,h),r,_)=>self.canvas_shape(&mut canvas_methods,canvas,CanvasMethod::RoundRect,&[float(x),float(y),float(x+w),float(y+h),float(r),float(r),obj(p)])?,
                Shape::Circle((x,y),r,_)=>self.canvas_shape(&mut canvas_methods,canvas,CanvasMethod::Circle,&[float(x),float(y),float(r),obj(p)])?,
                Shape::Text((x, y), s, size, _, align) => {
                    if text_align != align {
                        self.paint_align(p, align, &mut aligns, &mut paint_methods)?;
                        text_align = align;
                    }
                    with_canvas_label(&mut recent_label, s, |text| new_key(self.0, text), |t| {
                        if let Some(scaled) = canvas_text_size(&mut text_size, size, density, |sp| {
                            let context = match &mut text_context {
                                Some(context) => context,
                                slot @ None => slot.insert(activity.local(self.0)?),
                            };
                            // SAFETY: a live frame-local Activity Context, retained by its screen.
                            unsafe { self.0.app_sp_to_px(context.0.ptr, sp) }
                        })? {
                            self.paint_property(&mut paint_methods,p,PaintMethod::TextSize,float(scaled))?;
                        }
                        self.canvas_shape(&mut canvas_methods,canvas,CanvasMethod::Text,&[obj(t.ptr),float(x),float(y),obj(p)])
                    })?;
                }
                Shape::Path(path,_)=>{
                    let native = native_path(&mut recent_path, path, |path| {
                        let native=self.construct(PATH,c"()V",&[])?;
                        let v=native.ptr;
                        for verb in path.verbs().iter(){match *verb {
                            Verb::Move((x,y))=>self.path_verb(&mut path_methods,v,PathMethod::MoveTo,&[float(x),float(y)])?,
                            Verb::Line((x,y))=>self.path_verb(&mut path_methods,v,PathMethod::LineTo,&[float(x),float(y)])?,
                            Verb::Quad((a,b),(x,y))=>self.path_verb(&mut path_methods,v,PathMethod::QuadTo,&[float(a),float(b),float(x),float(y)])?,
                            Verb::Cubic((a,b),(c,d),(x,y))=>self.path_verb(&mut path_methods,v,PathMethod::CubicTo,&[float(a),float(b),float(c),float(d),float(x),float(y)])?,
                            Verb::Close=>self.path_verb(&mut path_methods,v,PathMethod::Close,&[])?,
                        }}
                        Ok::<_, Error>(native)
                    })?;
                    self.canvas_shape(&mut canvas_methods,canvas,CanvasMethod::Path,&[obj(native.ptr),obj(p)])?;
                }
            }
        }
        Ok(())
    }
}
extern "system" fn draw(raw:*mut c_void,receiver:*mut c_void,canvas:*mut c_void){
    let _=std::panic::catch_unwind(||{
        let (Ok(env),Some(receiver),Some(canvas))=(unsafe{Env::from_raw(raw)},NonNull::new(receiver),NonNull::new(canvas))else{return};
        if let Err(e)=render(&Jni(&env),receiver,canvas){report(&env,&e);}
    });
}
fn render(j:&Jni<'_, '_>,receiver:Obj,canvas:Obj)->Result<()> {
    let key=j.integer(receiver,DRAW,c"getLevel")?;
    let item=SCREENS.with(|screens|->Result<_>{
        for screen in screens.borrow().iter().filter_map(Weak::upgrade){
            let items=screen.drawings.items.borrow();
            let Some(item)=items.get(&key)else{continue};
            if let Some(r)=item.receiver.local(j.0)? {if unsafe{j.0.is_same_object(r.0.ptr,receiver)}? {return Ok(Some((item.drawing.clone(),item.density,screen.clone())));}}
        }
        Ok(None)
    })?;
    let Some((drawing,density,screen))=item else{return Ok(())};
    let bounds=j.object(receiver,DRAW,c"getBounds",c"()Landroid/graphics/Rect;")?;
    let dim=|name:&CStr|j.integer(bounds.ptr,c"android/graphics/Rect",name).map(|n|n as f32);
    let (w,h)=(dim(c"width")?,dim(c"height")?);
    if w<=0.||h<=0.{return Ok(());}
    let mut c=screen.drawings.shapes.begin(w/density,h/density);
    let (x,y,scale)=match drawing {
        RenderDrawing::Dynamic(f)=>{f(&mut c);(0.,0.,density)},
        RenderDrawing::Icon(path,size,paint)=>{let side=w.min(h).min(24.*density);c.path(&path,paint);((w-side)/2.,(h-side)/2.,side/size)}
    };
    let save=j.integer(canvas,CANVAS,c"save")?;
    let result=(||{
        if x!=0.||y!=0.{j.void(canvas,CANVAS,c"translate",c"(FF)V",&[float(x),float(y)])?;}
        j.void(canvas,CANVAS,c"scale",c"(FF)V",&[float(scale),float(scale)])?;
        j.render_shapes(canvas,&mut c,density,&screen.activity)
    })();
    screen.drawings.shapes.recycle(c);
    if let Err(e)=result {report(j.0,&e);}
    j.void(canvas,CANVAS,c"restoreToCount",c"(I)V",&[int(save)])
}

// Track only valid positive finite sizes for one Paint. Keep invalid
// or nonfinite input on the existing path and forget any cached value:
// Android remains responsible for accepting or rejecting such requests.
fn text_size_needs_update(last: &mut Option<f32>, size: f32) -> bool {
    let next = (size.is_finite() && size > 0.0).then_some(size);
    let changed = next.is_none() || next != *last;
    *last = next;
    changed
}

// Dynamic Canvas coordinates are dp and the native Canvas is already
// scaled by density. Convert the requested sp through Android (which can
// be nonlinear), then undo that density factor before setting Paint.
// Only repeated valid requests within this render can skip conversion;
// a failed or invalid conversion never becomes a cached size.
fn canvas_text_size<E>(
    last: &mut Option<f32>,
    size_sp: f32,
    density: f32,
    convert: impl FnOnce(f32) -> std::result::Result<f32, E>,
) -> std::result::Result<Option<f32>, E> {
    let mut next = *last;
    if !text_size_needs_update(&mut next, size_sp) {
        return Ok(None);
    }
    let local = convert(size_sp)? / density;
    *last = if local.is_finite() && local > 0.0 { next } else { None };
    Ok(Some(local))
}

#[cfg(test)]
#[test]
fn canvas_draw_methods_are_lazy_retained_and_reused_per_render() {
    struct Class<'a>(&'a Cell<usize>);
    impl Drop for Class<'_> {
        fn drop(&mut self) { self.0.set(self.0.get() + 1); }
    }
    let (finds, lookups, drops) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let find = || {
        finds.set(finds.get() + 1);
        Ok::<_, ()>(Class(&drops))
    };
    let mut cache = CanvasMethods::new();
    assert_eq!((finds.get(), lookups.get()), (0, 0));
    assert_eq!(cache.resolve(CanvasMethod::Text, find, |_, _, _| Err(())), Err(()));
    assert_eq!((finds.get(), drops.get()), (1, 0));
    for _ in 0..1000 {
        for (op, name, sig) in [
            (CanvasMethod::Line,c"drawLine",c"(FFFFLandroid/graphics/Paint;)V"),
            (CanvasMethod::Lines,c"drawLines",c"([FLandroid/graphics/Paint;)V"),
            (CanvasMethod::RoundRect,c"drawRoundRect",c"(FFFFFFLandroid/graphics/Paint;)V"),
            (CanvasMethod::Circle,c"drawCircle",c"(FFFLandroid/graphics/Paint;)V"),
            (CanvasMethod::Text,c"drawText",c"(Ljava/lang/String;FFLandroid/graphics/Paint;)V"),
            (CanvasMethod::Path,c"drawPath",c"(Landroid/graphics/Path;Landroid/graphics/Paint;)V"),
        ] {
            assert_eq!(cache.resolve(op, find, |_, got_name, got_sig| {
                assert_eq!((got_name, got_sig), (name, sig));
                lookups.set(lookups.get() + 1);
                Ok::<_, ()>(op as usize)
            }), Ok(op as usize));
        }
        assert_eq!(drops.get(), 0);
    }
    assert_eq!((finds.get(), lookups.get(), drops.get()), (1, 6, 0));
    drop(cache);
    assert_eq!(drops.get(), 1);
    let mut next = CanvasMethods::new();
    assert_eq!(next.resolve(CanvasMethod::Circle,find, |_, _, _| Ok::<_, ()>(3)), Ok(3));
    assert_eq!(finds.get(), 2);
    drop(next);
    assert_eq!(drops.get(), 2);
}

#[cfg(test)]
#[test]
fn paint_enum_refs_are_lazy_bounded_and_retired_after_each_render() {
    struct Ref<'a>(usize, &'a Cell<usize>);
    impl Drop for Ref<'_> {
        fn drop(&mut self) { self.1.set(self.1.get() + 1); }
    }
    let lookups = Cell::new(0);
    let drops = Cell::new(0);
    let mut refs = [None, None, None, None, None];
    assert!(render_enum(&mut refs[0], || Err::<Ref<'_>, _>("lookup failed")).is_err());
    assert!(refs[0].is_none());
    for _ in 0..2000 {
        for (index, slot) in refs.iter_mut().enumerate() {
            let value = render_enum(slot, || {
                lookups.set(lookups.get() + 1);
                Ok::<_, ()>(Ref(index, &drops))
            }).unwrap();
            assert_eq!(value.0, index);
        }
    }
    assert_eq!(lookups.get(), 5);
    assert_eq!(drops.get(), 0);
    drop(refs);
    assert_eq!(drops.get(), 5);
    let mut next = None;
    assert_eq!(render_enum(&mut next, || {
        lookups.set(lookups.get() + 1);
        Ok::<_, ()>(Ref(0, &drops))
    }).unwrap().0, 0);
    assert_eq!(lookups.get(), 6);
    drop(next);
    assert_eq!(drops.get(), 6);
}

#[cfg(test)]
#[test]
fn repeated_canvas_label_sizes_need_one_paint_update_per_run() {
    let mut last = None;
    assert_eq!((0..1000).filter(|_| text_size_needs_update(&mut last, 12.0)).count(), 1);
    assert!(text_size_needs_update(&mut last, 18.0));
    assert!(!text_size_needs_update(&mut last, 18.0));
    assert!(text_size_needs_update(&mut last, 12.0));
    for invalid in [0.0, -0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(text_size_needs_update(&mut last, invalid));
        assert!(text_size_needs_update(&mut last, invalid));
        assert!(text_size_needs_update(&mut last, 12.0));
        assert!(!text_size_needs_update(&mut last, 12.0));
    }
    // Same scale as the original operation; don't round or compare raw sp.
    let mut last = None;
    assert!(text_size_needs_update(&mut last, 8.0 * 1.5));
    assert!(!text_size_needs_update(&mut last, 12.0));
    assert!(text_size_needs_update(&mut last, 12.0 * 1.2));
}

#[cfg(test)]
#[test]
fn line_array_scratch_reuses_only_equal_lengths_and_preserves_every_coordinate() {
    fn simulate(lengths: &[usize]) -> (usize, usize, usize, usize) {
        let mut scratch = LineArrays::new();
        let mut old_len = 0;
        let (mut old_arrays, mut new_arrays, mut old_floats, mut new_floats) = (0, 0, 0, 0);
        let mut seed = 0x1234_5678_u32;
        for &len in lengths {
            let points: Vec<f32> = (0..len).map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                f32::from_bits(seed)
            }).collect();
            if points.len() == 4 { continue; }
            for part in points.chunks(LINE_ARRAY_LIMIT) {
                if old_len != part.len() {
                    old_len = part.len();
                    old_arrays += 1;
                    old_floats += old_len;
                }
                let array = scratch.get(part.len(), |size| {
                    new_arrays += 1;
                    new_floats += size;
                    Ok::<_, ()>(vec![f32::NAN; size])
                }).unwrap();
                assert_eq!(array.len(), part.len());
                array.copy_from_slice(part);
                assert!(array.iter().zip(part).all(|(&a, &b)| a.to_bits() == b.to_bits()));
                assert_eq!(part.len() % 4, 0);
            }
        }
        (old_arrays, new_arrays, old_floats, new_floats)
    }
    let full = LINE_ARRAY_LIMIT;
    let small = SMALL_LINE_ARRAY_LIMIT;
    assert_eq!(simulate(&[0, 4]), (0, 0, 0, 0));
    assert_eq!(simulate(&[8, 12, 8, 16, 12]), (5, 5, 56, 56));
    assert_eq!(simulate(&[8, 8, 12, 12, 8]), (3, 3, 28, 28));
    assert_eq!(simulate(&[full * 4 + 8]), (2, 2, full + 8, full + 8));
    assert_eq!(simulate(&[full * 4 + 8, 4, 8, 80, full]), (4, 3, full * 2 + 88, full + 88));
    assert_eq!(simulate(&[full, full / 2, full / 4, 8, full]),
        (5, 5, full * 2 + full / 2 + full / 4 + 8, full * 2 + full / 2 + full / 4 + 8));
    assert_eq!(simulate(&[full + small; 20]), (40, 2, 20 * (full + small), full + small));
    assert_eq!(simulate(&[full + small + 4; 20]), (40, 40, 20 * (full + small + 4), 20 * (full + small + 4)));
}

#[cfg(test)]
#[test]
fn line_array_failure_drops_only_the_replaced_slot() {
    struct Buffer<'a>(usize, &'a Cell<usize>);
    impl Drop for Buffer<'_> {
        fn drop(&mut self) { self.1.set(self.1.get() + 1); }
    }
    let drops = Cell::new(0);
    let mut cache = LineArrays::new();
    assert_eq!(cache.get(LINE_ARRAY_LIMIT, |size| Ok::<_, ()>(Buffer(size, &drops))).unwrap().0, LINE_ARRAY_LIMIT);
    assert_eq!(cache.get(8, |size| Ok::<_, ()>(Buffer(size, &drops))).unwrap().0, 8);
    assert!(cache.get(12, |_| Err::<Buffer<'_>, _>(())).is_err());
    assert_eq!(drops.get(), 1);
    assert_eq!(cache.get::<()>(LINE_ARRAY_LIMIT, |_| panic!("large slot lost")).unwrap().0, LINE_ARRAY_LIMIT);
    assert_eq!(cache.get(8, |size| Ok::<_, ()>(Buffer(size, &drops))).unwrap().0, 8);
    drop(cache);
    assert_eq!(drops.get(), 3);
}

#[cfg(test)]
#[test]
fn path_method_cache_keeps_class_and_reuses_only_successful_exact_descriptors() {
    use std::{cell::Cell, rc::Rc};
    struct Class(Rc<Cell<usize>>);
    impl Drop for Class {
        fn drop(&mut self) { self.0.set(self.0.get() + 1); }
    }
    let finds = Cell::new(0);
    let lookups = Cell::new(0);
    let drops = Rc::new(Cell::new(0));
    let mut cache = PathMethods::new();
    let find = || {
        finds.set(finds.get() + 1);
        Ok::<_, ()>(Class(drops.clone()))
    };
    let lookup = |_: &Class, name: &CStr, sig: &CStr| {
        lookups.set(lookups.get() + 1);
        match (name, sig) {
            (n, s) if n == c"moveTo" && s == c"(FF)V" => Ok(70),
            (n, s) if n == c"lineTo" && s == c"(FF)V" => Ok(10),
            (n, s) if n == c"quadTo" && s == c"(FFFF)V" => Ok(90),
            (n, s) if n == c"cubicTo" && s == c"(FFFFFF)V" => Ok(40),
            (n, s) if n == c"close" && s == c"()V" => Ok(50),
            _ => Err(()),
        }
    };
    assert_eq!(cache.resolve(PathMethod::Close, || Err(()), lookup), Err(()));
    assert_eq!(cache.resolve(PathMethod::Close, find, |_,_,_| Err(())), Err(()));
    assert_eq!(finds.get(), 1);
    for _ in 0..200 {
        for (op, expected) in [
            (PathMethod::LineTo, 10), (PathMethod::MoveTo, 70),
            (PathMethod::LineTo, 10), (PathMethod::QuadTo, 90),
            (PathMethod::CubicTo, 40), (PathMethod::Close, 50),
        ] {
            assert_eq!(cache.resolve(op, find, lookup), Ok(expected));
            assert_eq!(drops.get(), 0);
        }
    }
    assert_eq!((finds.get(), lookups.get()), (1, 5));
    drop(cache);
    assert_eq!(drops.get(), 1);
    let mut fresh = PathMethods::new();
    assert_eq!(fresh.resolve(PathMethod::MoveTo, find, lookup), Ok(70));
    assert_eq!((finds.get(), lookups.get()), (2, 6));
}

#[cfg(test)]
#[test]
fn canvas_sp_uses_nonlinear_platform_pixels_and_keeps_per_render_cache() {
    use core::cell::Cell;
    let calls=Cell::new(0);
    let convert=|sp:f32| {
        calls.set(calls.get()+1);
        Ok::<_,()>(if sp==12.0 {20.0} else if sp==24.0 {32.0} else {sp})
    };
    let mut last=None;
    assert_eq!(canvas_text_size(&mut last,12.0,2.0,convert),Ok(Some(10.0)));
    for _ in 0..1000 {
        assert_eq!(canvas_text_size(&mut last,12.0,2.0,convert),Ok(None));
    }
    assert_eq!(calls.get(),1);
    assert_eq!(canvas_text_size(&mut last,24.0,2.0,convert),Ok(Some(16.0)));
    assert_eq!(calls.get(),2);
    // In local dp, the actual platform 32px is 16. The old linear
    // ratio inferred from 12sp would have drawn 40px, not 32px.
    assert_eq!(16.0*2.0,32.0);
    assert_ne!(24.0*(20.0/12.0),32.0);
    assert_eq!(canvas_text_size(&mut last,18.0,2.75,|_|Ok::<_,()>(33.0)),Ok(Some(12.0)));
    assert_eq!(canvas_text_size(&mut last,19.0,2.0,|_|Err("convert")),Err("convert"));
    assert_eq!(last,Some(18.0));
    for _ in 0..2 {
        assert_eq!(canvas_text_size(&mut last,19.0,2.0,|_|Ok::<_,()>(0.0)),Ok(Some(0.0)));
        assert_eq!(last,None);
    }
    for invalid in [0.0,-0.0,-1.0,f32::INFINITY,f32::NEG_INFINITY,f32::NAN] {
        for _ in 0..2 {
            assert!(canvas_text_size(&mut last,invalid,2.0,|sp|Ok::<_,()>(sp)).unwrap().is_some());
            assert_eq!(last,None);
        }
    }
}

#[cfg(test)]
#[test]
fn paint_methods_resolve_once_per_render_without_caching_failures() {
    use std::cell::Cell;
    use std::rc::Rc;
    struct Class(Rc<Cell<usize>>);
    impl Drop for Class {
        fn drop(&mut self) { self.0.set(self.0.get()+1); }
    }
    let finds=Cell::new(0);
    let lookups=Cell::new(0);
    let drops=Rc::new(Cell::new(0));
    let find=|| {
        finds.set(finds.get()+1);
        Ok::<_, ()>(Class(drops.clone()))
    };
    let lookup=|_: &Class, name: &CStr, sig: &CStr| {
        lookups.set(lookups.get()+1);
        Ok::<_, ()>(match (name.to_bytes(),sig.to_bytes()) {
            (b"setColor",b"(I)V")=>1,
            (b"setStrokeWidth",b"(F)V")=>2,
            (b"setTextSize",b"(F)V")=>3,
            (b"setStyle",b"(Landroid/graphics/Paint$Style;)V")=>4,
            (b"setTextAlign",b"(Landroid/graphics/Paint$Align;)V")=>5,
            _=>panic!("unexpected Paint descriptor"),
        })
    };
    let mut methods=PaintMethods::new();
    assert_eq!(methods.resolve(PaintMethod::Color, || Err::<Class, _>(()), lookup),Err(()));
    assert_eq!(methods.resolve(PaintMethod::Color, find, |_,_,_|Err::<i32,_>(())),Err(()));
    assert_eq!(methods.resolve(PaintMethod::Style, find, |_,_,_|Err::<i32,_>(())),Err(()));
    assert_eq!(methods.resolve(PaintMethod::TextAlign, find, |_,_,_|Err::<i32,_>(())),Err(()));
    for _ in 0..1000 {
        for (op,id) in [(PaintMethod::Color,1),(PaintMethod::StrokeWidth,2),(PaintMethod::TextSize,3),(PaintMethod::Style,4),(PaintMethod::TextAlign,5)] {
            assert_eq!(methods.resolve(op,find,lookup),Ok(id));
        }
    }
    assert_eq!((finds.get(),lookups.get(),drops.get()),(1,5,0));
    drop(methods);
    assert_eq!(drops.get(),1);
    let mut second=PaintMethods::new();
    assert_eq!(second.resolve(PaintMethod::Color,find,lookup),Ok(1));
    assert_eq!((finds.get(),lookups.get()),(2,6));
    drop(second);
    assert_eq!(drops.get(),2);
}

#[cfg(test)]
#[test]
fn native_path_cache_replays_only_new_storage_and_drops_before_replacement() {
    use std::{cell::Cell, rc::Rc};
    struct Native(usize, Rc<Cell<usize>>);
    impl Drop for Native {
        fn drop(&mut self) { self.1.set(self.1.get() + 1); }
    }
    let a = Path::svg("M 0 0 L 1 2 Q 3 4 5 6 C 7 8 9 10 11 12 Z").unwrap();
    let equal = Path::svg("M 0 0 L 1 2 Q 3 4 5 6 C 7 8 9 10 11 12 Z").unwrap();
    assert_eq!(a, equal);
    assert!(!a.shares_verbs(&equal));
    let builds = Cell::new(0);
    let verbs = Cell::new(0);
    let drops = Rc::new(Cell::new(0));
    let mut cache = None;
    let build = |path: &Path| {
        builds.set(builds.get() + 1);
        verbs.set(verbs.get() + path.verbs().len());
        Ok::<_, ()>(Native(builds.get(), drops.clone()))
    };
    for _ in 0..1000 {
        assert_eq!(native_path(&mut cache, a.clone(), build).unwrap().0, 1);
    }
    assert_eq!((builds.get(), verbs.get(), drops.get()), (1, a.verbs().len(), 0));
    assert_eq!(native_path(&mut cache, equal.clone(), build).unwrap().0, 2);
    assert_eq!(drops.get(), 1);
    assert!(native_path(&mut cache, a.clone(), |_| Err(())).is_err());
    assert!(cache.is_none());
    assert_eq!(drops.get(), 2);
    assert_eq!(native_path(&mut cache, a.clone(), build).unwrap().0, 3);
    drop(cache);
    assert_eq!(drops.get(), 3);
    let mut next_render = None;
    assert_eq!(native_path(&mut next_render, a, build).unwrap().0, 4);
}

#[cfg(test)]
#[test]
fn label_cache_scoped_exact_bounded_and_failure_safe() {
    use std::cell::Cell;
    struct Native<'a> { text: String, drops: &'a Cell<usize> }
    impl Drop for Native<'_> {
        fn drop(&mut self) { self.drops.set(self.drops.get() + 1); }
    }
    let made = Cell::new(0);
    let drops = Cell::new(0);
    let mut last = None;
    let make = |s: &str| {
        made.set(made.get() + 1);
        Ok::<_, ()>(Native { text: s.into(), drops: &drops })
    };
    let mut drawn = Vec::new();
    for s in ["same", "same", "same", "中文🐼", "中文🐼", "same", "Same", "Same", "\0", "\0"] {
        with_canvas_label(&mut last, s.into(), make, |native| {
            assert_eq!(native.text, s);
            drawn.push(native.text.clone());
            Ok(())
        }).unwrap();
    }
    assert_eq!(made.get(), 5);
    assert_eq!(drops.get(), 4);
    assert_eq!(drawn.len(), 10);

    let long = "a".repeat(257);
    with_canvas_label(&mut last, long.clone(), make, |n| {
        assert_eq!(n.text, long);
        Ok(())
    }).unwrap();
    assert!(last.is_none());
    let mut over = String::with_capacity(2048);
    over.push_str("short");
    with_canvas_label(&mut last, over, make, |n| {
        assert_eq!(n.text, "short");
        Ok(())
    }).unwrap();
    assert!(last.is_none());
    with_canvas_label(&mut last, "old".into(), make, |_| Ok(())).unwrap();
    let result: std::result::Result<(), ()> = with_canvas_label(
        &mut last, "new".into(), |_| Err::<Native<'_>, ()>(()), |_| panic!("failed creation must not draw"),
    );
    assert_eq!(result, Err(()));
    assert!(last.is_none());
}
