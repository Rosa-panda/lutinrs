//! Native drawable on a plain View. Android supplies the hardware Canvas and
//! retains its display list; no bitmap allocation or draw loop on a timer.
use super::*;
use super::super::super::{VmGlobalClass,VmWeakInstance};
use crate::ui::{Canvas,Paint,vector::{Drawing,Shape,svg::Verb}};
use std::{cell::OnceCell,collections::HashMap};
const DRAW:&CStr=c"android/graphics/drawable/Drawable";
const CANVAS:&CStr=c"android/graphics/Canvas";
const PAINT:&CStr=c"android/graphics/Paint";
const PATH:&CStr=c"android/graphics/Path";
struct Bound {
    receiver:VmWeakInstance<'static,'static>,
    drawing:Drawing,
    density:f32,
    font:f32,
}
#[derive(Default)]
pub(super) struct Drawings {
    class:OnceCell<VmGlobalClass<'static,'static>>,
    next:Cell<i32>,
    items:RefCell<HashMap<i32,Bound>>,
}
impl Drawings {
    pub(super) fn reset(&self){self.items.borrow_mut().clear();}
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
                item.drawing = drawing.clone();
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
        items.insert(key,Bound{receiver:vm.keep_weak_instance(&receiver)?,drawing:drawing.clone(),density,font:unsafe{env.app_configuration(frame.activity)}?.font_scale});
        drop(items);
        j.void(view,VIEW,c"setForeground",c"(Landroid/graphics/drawable/Drawable;)V",&[obj(receiver.0.ptr)])
    }
}
impl Jni<'_, '_>{
    pub(super) fn bool_arg(&self,p:Obj,class:&CStr,name:&CStr,sig:&CStr,arg:JValue)->Result<bool>{
        let env=self.0;let ty=env.find_class(class)?;let mid=method_id(env,&ty,name,sig,"UI bool method")?;
        let table=env.ready_table()?;
        // SAFETY: fixed SDK signatures and exactly one registered argument.
        let ok=unsafe {addr_of!((*table).call_boolean_method_a).read().ok_or(Error::MissingFunction("CallBooleanMethodA"))?(env.ptr.as_ptr(),p.as_ptr(),mid.as_ptr(),&arg)};
        if env.exception_pending()? {return Err(Error::PendingException);}Ok(ok!=0)
    }
    fn paint_style(&self,p:Obj,stroke:bool)->Result<()>{
        let name=new_key(self.0,if stroke{"STROKE"}else{"FILL"})?;
        let style=self.static_object(c"android/graphics/Paint$Style",c"valueOf",c"(Ljava/lang/String;)Landroid/graphics/Paint$Style;",&[obj(name.ptr)])?;
        self.void(p,PAINT,c"setStyle",c"(Landroid/graphics/Paint$Style;)V",&[obj(style.ptr)])
    }
    fn paint_align(&self, p: Obj, align: Align) -> Result<()> {
        let name = new_key(self.0, match align {
            Align::Left => "LEFT",
            Align::Center => "CENTER",
            Align::Right => "RIGHT",
        })?;
        let value = self.static_object(
            c"android/graphics/Paint$Align",
            c"valueOf",
            c"(Ljava/lang/String;)Landroid/graphics/Paint$Align;",
            &[obj(name.ptr)],
        )?;
        self.void(p, PAINT, c"setTextAlign", c"(Landroid/graphics/Paint$Align;)V", &[obj(value.ptr)])
    }
    fn render_shapes(&self,canvas:Obj,list:Canvas,font:f32)->Result<()>{
        let paint=self.construct(PAINT,c"(I)V",&[int(1)])?;
        let p=paint.ptr;
        // Icon ends and polyline corners are round. Butt caps leave notches.
        for (name,class,sig) in [(c"setStrokeCap",c"android/graphics/Paint$Cap",c"(Landroid/graphics/Paint$Cap;)V"),(c"setStrokeJoin",c"android/graphics/Paint$Join",c"(Landroid/graphics/Paint$Join;)V")] {
            let round=new_key(self.0,"ROUND")?;
            let sig_of=if name==c"setStrokeCap"{c"(Ljava/lang/String;)Landroid/graphics/Paint$Cap;"}else{c"(Ljava/lang/String;)Landroid/graphics/Paint$Join;"};
            let style=self.static_object(class,c"valueOf",sig_of,&[obj(round.ptr)])?;
            self.void(p,PAINT,name,sig,&[obj(style.ptr)])?;
        }
        let mut color=None; let mut width=0.;let mut stroke=false;
        let mut text_align = Align::Left; // Android's default for a new Paint.
        let mut text_size = None; // One new Paint per render; no cross-frame state.
        for shape in list.shapes {
            let (c,w)=match &shape {
                Shape::Lines(_,c,w)|Shape::Path(_,Paint::Stroke{color:c,width:w})=>(*c,Some(*w)),
                Shape::Path(_,Paint::Fill(c))|Shape::Text(_,_,_,c,_)|Shape::Circle(_,_,c)|Shape::Rect(_,_,c)=>(*c,None),
            };
            if color!=Some(c){self.void(p,PAINT,c"setColor",c"(I)V",&[int(c as i32)])?;color=Some(c);}
            if let Some(w)=w {if w!=width {self.void(p,PAINT,c"setStrokeWidth",c"(F)V",&[float(w)])?;width=w;}}
            if stroke!=w.is_some(){stroke=w.is_some();self.paint_style(p,stroke)?;}
            match shape {
                Shape::Lines(v,..) if v.len()==4=>self.void(canvas,CANVAS,c"drawLine",c"(FFFFLandroid/graphics/Paint;)V",&[float(v[0]),float(v[1]),float(v[2]),float(v[3]),obj(p)])?,
                Shape::Lines(v,..)=>{
                    for part in v.chunks(65536){
                        let buf=self.static_object(c"java/nio/FloatBuffer",c"allocate",c"(I)Ljava/nio/FloatBuffer;",&[int(part.len() as i32)])?;
                        let array=self.object(buf.ptr,c"java/nio/FloatBuffer",c"array",c"()[F")?;
                        unsafe {self.0.float_array_region_from(array.ptr,0,part)?;}
                        self.void(canvas,CANVAS,c"drawLines",c"([FLandroid/graphics/Paint;)V",&[obj(array.ptr),obj(p)])?;
                    }
                }
                Shape::Rect((x,y,w,h),r,_)=>self.void(canvas,CANVAS,c"drawRoundRect",c"(FFFFFFLandroid/graphics/Paint;)V",&[float(x),float(y),float(x+w),float(y+h),float(r),float(r),obj(p)])?,
                Shape::Circle((x,y),r,_)=>self.void(canvas,CANVAS,c"drawCircle",c"(FFFLandroid/graphics/Paint;)V",&[float(x),float(y),float(r),obj(p)])?,
                Shape::Text((x, y), s, size, _, align) => {
                    if text_align != align {
                        self.paint_align(p, align)?;
                        text_align = align;
                    }
                    let t=new_key(self.0,&s)?;
                    let scaled = size * font;
                    if text_size_needs_update(&mut text_size, scaled) {
                        self.void(p,PAINT,c"setTextSize",c"(F)V",&[float(scaled)])?;
                    }
                    self.void(canvas,CANVAS,c"drawText",c"(Ljava/lang/String;FFLandroid/graphics/Paint;)V",&[obj(t.ptr),float(x),float(y),obj(p)])?;
                }
                Shape::Path(path,_)=>{
                    let native=self.construct(PATH,c"()V",&[])?;
                    let v=native.ptr;
                    for verb in path.0.iter(){match *verb {
                        Verb::Move((x,y))=>self.void(v,PATH,c"moveTo",c"(FF)V",&[float(x),float(y)])?,
                        Verb::Line((x,y))=>self.void(v,PATH,c"lineTo",c"(FF)V",&[float(x),float(y)])?,
                        Verb::Quad((a,b),(x,y))=>self.void(v,PATH,c"quadTo",c"(FFFF)V",&[float(a),float(b),float(x),float(y)])?,
                        Verb::Cubic((a,b),(c,d),(x,y))=>self.void(v,PATH,c"cubicTo",c"(FFFFFF)V",&[float(a),float(b),float(c),float(d),float(x),float(y)])?,
                        Verb::Close=>self.void(v,PATH,c"close",c"()V",&[])?,
                    }}
                    self.void(canvas,CANVAS,c"drawPath",c"(Landroid/graphics/Path;Landroid/graphics/Paint;)V",&[obj(v),obj(p)])?;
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
            if let Some(r)=item.receiver.local(j.0)? {if unsafe{j.0.is_same_object(r.0.ptr,receiver)}? {return Ok(Some((item.drawing.clone(),item.density,item.font)));}}
        }
        Ok(None)
    })?;
    let Some((drawing,density,font))=item else{return Ok(())};
    let bounds=j.object(receiver,DRAW,c"getBounds",c"()Landroid/graphics/Rect;")?;
    let dim=|name:&CStr|j.integer(bounds.ptr,c"android/graphics/Rect",name).map(|n|n as f32);
    let (w,h)=(dim(c"width")?,dim(c"height")?);
    if w<=0.||h<=0.{return Ok(());}
    let mut c=Canvas{width:w/density,height:h/density,shapes:Vec::new()};
    let (x,y,scale)=match drawing {
        Drawing::Dynamic(f,_)=>{f(&mut c);(0.,0.,density)},
        Drawing::Icon(path,size,paint)=>{let side=w.min(h).min(24.*density);c.path(&path,paint);((w-side)/2.,(h-side)/2.,side/size)}
    };
    let save=j.integer(canvas,CANVAS,c"save")?;
    let result=(||{
        if x!=0.||y!=0.{j.void(canvas,CANVAS,c"translate",c"(FF)V",&[float(x),float(y)])?;}
        j.void(canvas,CANVAS,c"scale",c"(FF)V",&[float(scale),float(scale)])?;
        j.render_shapes(canvas,c,font)
    })();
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
