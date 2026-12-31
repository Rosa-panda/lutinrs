//! TextView styling; ranges passed to Spannable use UTF-16 code units.
use super::*;
use crate::ui::{FontWeight, Span};
const FACE: &CStr = c"android/graphics/Typeface";
const SPANNABLE: &CStr = c"android/text/SpannableString";
fn family(mono: bool, weight: FontWeight) -> &'static str {
    if mono {
        return "monospace";
    }
    match weight {
        FontWeight::Light => "sans-serif-light",
        FontWeight::Medium => "sans-serif-medium",
        _ => "sans-serif",
    }
}
// Plain trailing runs are still in the complete SpannableString, but
// no setSpan call can refer to their end offset. Stop measuring at the
// last nonempty run with a property instead of scanning that tail.
fn styled_span_prefix(spans: &[Span]) -> &[Span] {
    let end = spans.iter().rposition(|span| !span.text.is_empty()
        && (span.color.is_some() || span.background.is_some() || span.weight.is_some()))
        .map_or(0, |at| at + 1);
    &spans[..end]
}

#[cfg(test)]
#[test]
fn styled_prefix_keeps_all_visible_ranges_and_ignores_only_unused_tail() {
    let build = |mask: usize, at: usize| {
        let text = ["", "a", "中文", "😀"][at % 4];
        let mut span = Span::new(text);
        if mask & 1 != 0 { span = span.color(0); }
        if mask & 2 != 0 { span = span.background(0); }
        if mask & 4 != 0 { span = span.font_weight(FontWeight::Regular); }
        span
    };
    let offsets = |spans: &[Span]| {
        let mut start = 0;
        let mut out = Vec::new();
        for span in spans {
            if span.text.is_empty() { continue; }
            let end = start + crate::ui::utf16::units(&span.text);
            if span.color.is_some() || span.background.is_some() || span.weight.is_some() {
                out.push((start, end, span.clone()));
            }
            start = end;
        }
        out
    };
    for code in 0..4096 {
        let spans: Vec<_> = (0..8).map(|at| build((code >> (at % 4 * 3)) & 7, at + code)).collect();
        let prefix = styled_span_prefix(&spans);
        assert_eq!(offsets(prefix), offsets(&spans));
        assert_eq!(rich_numeric_typeface(prefix, || Ok::<_, ()>(35)), rich_numeric_typeface(&spans, || Ok::<_, ()>(35)));
    }
    let spans = [Span::new("prefix"), Span::new("中😀").color(0), Span::new("长".repeat(200_000)), Span::new("").bold()];
    assert_eq!(styled_span_prefix(&spans).len(), 2);
    assert_eq!(offsets(styled_span_prefix(&spans)), offsets(&spans));
    assert!(styled_span_prefix(&spans[2..]).is_empty());
}

// SDK_INT is stable while Android is booted. Rich text only needs the API
// distinction for nonempty weighted spans; keep the required read before
// applying any spans, and reuse it for every typeface in this content call.
fn rich_numeric_typeface<E>(spans: &[Span], read_sdk: impl FnOnce() -> std::result::Result<i32, E>) -> std::result::Result<bool, E> {
    if spans.iter().any(|span| !span.text.is_empty() && span.weight.is_some()) {
        read_sdk().map(|sdk| sdk >= 28)
    } else {
        Ok(false)
    }
}

// One rich content call uses one normal base family. The numeric weight
// overload creates a derived Typeface; it does not mutate that base.
// Share its local reference across weights, not the span objects.
struct RichFaces<T> {
    base: Option<T>,
    variants: [Option<T>; 3],
}
impl<T> RichFaces<T> {
    fn new() -> Self {
        Self { base: None, variants: [None, None, None] }
    }
    fn numeric<E>(
        &mut self, weight: FontWeight,
        create_base: impl FnOnce() -> std::result::Result<T, E>,
        derive: impl FnOnce(&T, FontWeight) -> std::result::Result<T, E>,
    ) -> std::result::Result<&T, E> {
        if self.base.is_none() {
            self.base = Some(create_base()?);
        }
        let base = self.base.as_ref().expect("successful rich base Typeface creation");
        let index = match weight {
            FontWeight::Regular => return Ok(base),
            FontWeight::Light => 0,
            FontWeight::Medium => 1,
            FontWeight::Bold => 2,
        };
        let slot = &mut self.variants[index];
        if slot.is_none() {
            *slot = Some(derive(base, weight)?);
        }
        Ok(slot.as_ref().expect("successful rich Typeface creation"))
    }
}

// API 26/27 use TypefaceSpan(String). Family names are immutable; keep
// at most three exact names in this content call. Mono/family selection
// is fixed per Node. Bold still gets its own StyleSpan.
struct RichFamilies<T> {
    mono: bool,
    slots: [Option<T>; 3],
}
impl<T> RichFamilies<T> {
    fn new(mono: bool) -> Self { Self { mono, slots: [None, None, None] } }
    fn get<E>(&mut self, weight: FontWeight, create: impl FnOnce(&str) -> std::result::Result<T, E>)
        -> std::result::Result<&T, E> {
        let index = if self.mono { 0 } else {
            match weight {
                FontWeight::Light => 0,
                FontWeight::Medium => 1,
                FontWeight::Regular | FontWeight::Bold => 2,
            }
        };
        let slot = &mut self.slots[index];
        if slot.is_none() { *slot = Some(create(family(self.mono, weight))?); }
        Ok(slot.as_ref().expect("successful family name creation"))
    }
}

// Keep the exact SpannableString class and successful setSpan method ID
// together for one content build; all local references die in that frame.
// Each individual span object and actual call remain independent.
struct RichSpanSetter<C, M> {
    resolved: Option<(C, M)>,
}
impl<C, M: Copy> RichSpanSetter<C, M> {
    fn new() -> Self {
        Self { resolved: None }
    }
    fn resolve<E>(
        &mut self,
        find: impl FnOnce() -> std::result::Result<C, E>,
        lookup: impl FnOnce(&C, &CStr, &CStr) -> std::result::Result<M, E>,
    ) -> std::result::Result<M, E> {
        if let Some((_, method)) = &self.resolved {
            return Ok(*method);
        }
        let class = find()?;
        let method = lookup(&class, c"setSpan", c"(Ljava/lang/Object;III)V")?;
        self.resolved = Some((class, method));
        Ok(method)
    }
}

// Each span still gets a distinct object. Only the JNI class local
// and its resolved constructor are reused, for this one content build.
// The two TypefaceSpan signatures occupy separate slots.
#[derive(Clone, Copy)]
enum RichCtor {
    Foreground,
    Background,
    TypefaceObject,
    TypefaceFamily,
    Style,
}
impl RichCtor {
    fn descriptor(self) -> (&'static CStr, &'static CStr) {
        match self {
            Self::Foreground => (c"android/text/style/ForegroundColorSpan", c"(I)V"),
            Self::Background => (c"android/text/style/BackgroundColorSpan", c"(I)V"),
            Self::TypefaceObject => (c"android/text/style/TypefaceSpan", c"(Landroid/graphics/Typeface;)V"),
            Self::TypefaceFamily => (c"android/text/style/TypefaceSpan", c"(Ljava/lang/String;)V"),
            Self::Style => (c"android/text/style/StyleSpan", c"(I)V"),
        }
    }
}
struct RichConstructors<C, M> {
    slots: [Option<(C, M)>; 5],
}
impl<C, M: Copy> RichConstructors<C, M> {
    fn new() -> Self {
        Self { slots: [None, None, None, None, None] }
    }

    fn resolve<E>(
        &mut self, kind: RichCtor,
        find: impl FnOnce(&CStr) -> std::result::Result<C, E>,
        lookup: impl FnOnce(&C, &CStr) -> std::result::Result<M, E>,
    ) -> std::result::Result<(&C, M), E> {
        let slot = &mut self.slots[kind as usize];
        if slot.is_none() {
            let (name, sig) = kind.descriptor();
            let class = find(name)?;
            let ctor = lookup(&class, sig)?;
            *slot = Some((class, ctor));
        }
        let (class, ctor) = slot.as_ref().expect("resolved rich span constructor");
        Ok((class, *ctor))
    }
}

// A desired baseline step is specified in sp, independent of the
// current text size. Android 14+ may scale it nonlinearly, so convert
// that exact value before subtracting the reset native line height.
fn line_height_extra<E>(
    height_sp: f32,
    convert: impl FnOnce(f32) -> std::result::Result<f32, E>,
    native_line_height: impl FnOnce() -> std::result::Result<i32, E>,
) -> std::result::Result<f32, E> {
    Ok(convert(height_sp)?.round() - native_line_height()? as f32)
}

impl<'a, 't> Jni<'a, 't> {
    fn face(&self, mono: bool, weight: FontWeight) -> Result<OwnedRef<'a, 't>> {
        let numeric = self.0.android_api_level()? >= 28;
        self.face_with_numeric(mono, weight, numeric)
    }
    fn face_with_numeric(&self, mono: bool, weight: FontWeight, numeric: bool) -> Result<OwnedRef<'a, 't>> {
        let family = new_key(
            self.0,
            family(mono, if numeric { FontWeight::Regular } else { weight }),
        )?;
        let base = self.static_object(
            FACE,
            c"create",
            c"(Ljava/lang/String;I)Landroid/graphics/Typeface;",
            &[
                obj(family.ptr),
                int((!numeric && weight == FontWeight::Bold) as i32),
            ],
        )?;
        if numeric && weight != FontWeight::Regular {
            self.static_object(
                FACE,
                c"create",
                c"(Landroid/graphics/Typeface;IZ)Landroid/graphics/Typeface;",
                &[obj(base.ptr), int(weight as i32), flag(false)],
            )
        } else {
            Ok(base)
        }
    }
    pub(super) fn typeface(&self, p: Obj, n: &Node) -> Result<()> {
        let face = self.face(n.mono, n.font_weight)?;
        self.void(
            p,
            TEXT,
            c"setTypeface",
            c"(Landroid/graphics/Typeface;)V",
            &[obj(face.ptr)],
        )
    }
    pub(super) fn typography(&self, p: Obj, old: Option<&Node>, n: &Node) -> Result<()> {
        let face_changed = old.is_none_or(|a| {
            a.font_weight != n.font_weight || a.mono != n.mono || a.multiline != n.multiline
        });
        if face_changed {
            self.typeface(p, n)?;
        }
        if n.tabular != old.is_some_and(|a| a.tabular) {
            let digits = new_key(self.0, "'tnum' 1")?;
            self.void(
                p,
                TEXT,
                c"setFontFeatureSettings",
                c"(Ljava/lang/String;)V",
                &[if n.tabular { obj(digits.ptr) } else { null() }],
            )?;
        }
        if (n.line_height.is_some() || old.is_some_and(|a| a.line_height.is_some()))
            && (face_changed
                || old.is_none_or(|a| a.size != n.size || a.line_height != n.line_height))
        {
            self.void(
                p,
                TEXT,
                c"setLineSpacing",
                c"(FF)V",
                &[float(0.), float(1.)],
            )?;
            if let Some(height) = n.line_height {
                let context = self.object(p, VIEW, c"getContext", c"()Landroid/content/Context;")?;
                let extra = line_height_extra(
                    height,
                    // SAFETY: getContext returned this live, frame-local Context.
                    |sp| unsafe { self.0.app_sp_to_px(context.ptr, sp) },
                    || self.integer(p, TEXT, c"getLineHeight"),
                )?;
                self.void(
                    p,
                    TEXT,
                    c"setLineSpacing",
                    c"(FF)V",
                    &[float(extra), float(1.)],
                )?;
            }
        }
        Ok(())
    }
    fn construct_rich_span(
        &self, cache: &mut RichConstructors<LocalClass<'a, 't>, Obj>,
        kind: RichCtor, args: &[JValue],
    ) -> Result<OwnedRef<'a, 't>> {
        let (class, ctor) = cache.resolve(kind, |name| self.0.find_class(name),
            |class, sig| method_id(self.0, class, c"<init>", sig, "UI constructor"))?;
        self.construct_resolved(class, ctor, args)
    }
    pub(super) fn content(&self, p: Obj, n: &Node) -> Result<()> {
        self.content_written(p, n).map(drop)
    }
    /// Like `content`, and reports whether the view's text was replaced
    /// (`false` when an editor already shows exactly this text).
    pub(super) fn content_written(&self, p: Obj, n: &Node) -> Result<bool> {
        let s = new_key(self.0, &n.text)?;
        if n.spans.is_empty() {
            if n.on_edit && matches!(n.kind, Kind::Edit) {
                // An edited() callback often echoes the live draft in view().
                // Replacing the same Editable would reset selection and composition.
                let live = self.object(p, TEXT, c"getText", c"()Ljava/lang/CharSequence;")?;
                if self.bool_arg(
                    s.ptr,
                    c"java/lang/String",
                    c"contentEquals",
                    c"(Ljava/lang/CharSequence;)Z",
                    obj(live.ptr),
                )? {
                    return Ok(false);
                }
            }
            return self.void(p, TEXT, c"setText", c"(Ljava/lang/CharSequence;)V", &[obj(s.ptr)]).map(|()| true);
        }
        let rich = self.construct(SPANNABLE, c"(Ljava/lang/CharSequence;)V", &[obj(s.ptr)])?;
        let mut start = 0;
        let spans = styled_span_prefix(&n.spans);
        let numeric = rich_numeric_typeface(spans, || self.0.android_api_level())?;
        let mut faces = RichFaces::new();
        let mut families = RichFamilies::new(n.mono);
        let mut setter = RichSpanSetter::new();
        let mut constructors = RichConstructors::new();
        for span in spans {
            if span.text.is_empty() {
                continue;
            }
            let end = start + crate::ui::utf16::units(&span.text) as i32;
            let mut apply = |v: OwnedRef<'_, '_>| {
                let method = setter.resolve(
                    || self.0.find_class(SPANNABLE),
                    |class, name, signature| method_id(self.0, class, name, signature, "UI method"),
                )?;
                self.call_resolved_void(
                    rich.ptr,
                    method,
                    &[obj(v.ptr), int(start), int(end), int(33)],
                )
            };
            for (kind, color) in [
                (RichCtor::Foreground, span.color),
                (RichCtor::Background, span.background),
            ] {
                if let Some(argb) = color {
                    apply(self.construct_rich_span(&mut constructors, kind, &[int(argb as i32)])?)?;
                }
            }
            if let Some(weight) = span.weight {
                if numeric {
                    let face = faces.numeric(
                        weight,
                        || self.face_with_numeric(n.mono, FontWeight::Regular, true),
                        |base, weight| self.static_object(
                            FACE, c"create", c"(Landroid/graphics/Typeface;IZ)Landroid/graphics/Typeface;",
                            &[obj(base.ptr), int(weight as i32), flag(false)],
                        ),
                    )?;
                    apply(self.construct_rich_span(
                        &mut constructors, RichCtor::TypefaceObject, &[obj(face.ptr)],
                    )?)?;
                } else {
                    let name = families.get(weight, |name| new_key(self.0, name))?;
                    apply(self.construct_rich_span(&mut constructors, RichCtor::TypefaceFamily, &[obj(name.ptr)])?)?;
                    if weight == FontWeight::Bold {
                        apply(self.construct_rich_span(
                            &mut constructors, RichCtor::Style, &[int(1)],
                        )?)?;
                    }
                }
            }
            start = end;
        }
        self.void(
            p,
            TEXT,
            c"setText",
            c"(Ljava/lang/CharSequence;)V",
            &[obj(rich.ptr)],
        )
        .map(|()| true)
    }
}

#[cfg(test)]
#[test]
fn rich_span_setter_retains_class_and_resolves_once_per_content() {
    use std::cell::Cell;
    struct Class<'a>(&'a Cell<usize>);
    impl Drop for Class<'_> {
        fn drop(&mut self) { self.0.set(self.0.get() + 1); }
    }
    let (finds, lookups, drops) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let find = || {
        finds.set(finds.get() + 1);
        Ok::<_, ()>(Class(&drops))
    };
    let lookup = |_: &Class<'_>, name: &CStr, signature: &CStr| {
        assert_eq!(name, c"setSpan");
        assert_eq!(signature, c"(Ljava/lang/Object;III)V");
        lookups.set(lookups.get() + 1);
        Ok::<_, ()>(42)
    };

    let mut cache = RichSpanSetter::new();
    assert_eq!((finds.get(), lookups.get(), drops.get()), (0, 0, 0));
    assert_eq!(cache.resolve(find, |_, _, _| Err(())), Err(()));
    assert_eq!((finds.get(), lookups.get(), drops.get()), (1, 0, 1));
    for _ in 0..1000 {
        assert_eq!(cache.resolve(find, lookup), Ok(42));
        assert_eq!(drops.get(), 1);
    }
    assert_eq!((finds.get(), lookups.get()), (2, 1));
    drop(cache);
    assert_eq!(drops.get(), 2);
    let mut next = RichSpanSetter::new();
    assert_eq!(next.resolve(find, lookup), Ok(42));
    assert_eq!((finds.get(), lookups.get()), (3, 2));
    drop(next);
    assert_eq!(drops.get(), 3);
}

#[cfg(test)]
#[test]
fn rich_weight_api_read_is_only_needed_once_for_visible_weighted_spans() {
    use core::cell::Cell;
    let calls=Cell::new(0);
    let colors:Vec<_>=(0..100).map(|_|Span::new("字").color(0xff000000)).collect();
    let empty_weights=[Span::new("").bold(),Span::new("literal").background(0xffffffff)];
    for spans in [&[][..], colors.as_slice(), &empty_weights[..]] {
        let numeric=rich_numeric_typeface(spans,|| {
            calls.set(calls.get()+1);
            Err::<i32,_>("unneeded SDK lookup")
        });
        assert_eq!(numeric,Ok(false));
    }
    assert_eq!(calls.get(),0);
    let weights=[FontWeight::Light,FontWeight::Regular,FontWeight::Medium,FontWeight::Bold];
    let weighted:Vec<_>=(0..100).map(|i|Span::new("A").font_weight(weights[i%4])).collect();
    for sdk in [26,27,28,35] {
        calls.set(0);
        assert_eq!(rich_numeric_typeface(&weighted,|| {
            calls.set(calls.get()+1);
            Ok::<_,()>(sdk)
        }),Ok(sdk>=28));
        assert_eq!(calls.get(),1);
        for mono in [false,true] {
            for weight in weights {
                let old_family=if mono {"monospace"} else {
                    match if sdk>=28 {FontWeight::Regular} else {weight} {
                        FontWeight::Light=>"sans-serif-light",
                        FontWeight::Medium=>"sans-serif-medium",
                        _=>"sans-serif",
                    }
                };
                assert_eq!(family(mono,if sdk>=28 {FontWeight::Regular}else{weight}),old_family);
            }
        }
    }
    calls.set(0);
    assert_eq!(rich_numeric_typeface(&weighted,||{
        calls.set(calls.get()+1);
        Err::<i32,_>("required SDK lookup")
    }),Err("required SDK lookup"));
    assert_eq!(calls.get(),1);
}

#[cfg(test)]
#[test]
fn rich_faces_share_one_base_and_only_successful_numeric_derivations() {
    use core::cell::Cell;
    let base_calls = Cell::new(0);
    let derived_calls = Cell::new(0);
    let weights = [FontWeight::Bold, FontWeight::Light, FontWeight::Regular, FontWeight::Medium];
    let mut faces = RichFaces::new();
    for weight in weights.into_iter().cycle().take(1000) {
        let value = faces.numeric(weight, || {
            base_calls.set(base_calls.get() + 1);
            Ok::<_, ()>(FontWeight::Regular as i32)
        }, |base, weight| {
            assert_eq!(*base, FontWeight::Regular as i32);
            derived_calls.set(derived_calls.get() + 1);
            Ok(weight as i32)
        }).unwrap();
        assert_eq!(*value, weight as i32);
    }
    assert_eq!((base_calls.get(), derived_calls.get()), (1, 3));

    let mut fresh = RichFaces::new();
    assert_eq!(fresh.numeric(FontWeight::Bold, || Err::<i32,_>("base unavailable"),
        |_,_| panic!("must not derive without a base")), Err("base unavailable"));
    assert_eq!(fresh.numeric(FontWeight::Bold, || Ok(400), |_,_| Err("weight unavailable")), Err("weight unavailable"));
    assert_eq!(fresh.numeric(FontWeight::Regular, || panic!("base cached"), |_,_| Err("regular must not derive")), Ok(&400));
    assert_eq!(fresh.numeric(FontWeight::Bold, || panic!("base cached"), |base,weight| {
        assert_eq!(*base,400);
        Ok::<_, ()>(weight as i32)
    }), Ok(&700));
}

#[cfg(test)]
#[test]
fn rich_legacy_families_share_immutable_names_without_merging_span_styles() {
    use core::cell::Cell;
    let weights = [FontWeight::Regular,FontWeight::Bold,FontWeight::Medium,FontWeight::Light];
    for mono in [false,true] {
        let calls = Cell::new(0);
        let mut cache = RichFamilies::new(mono);
        for weight in weights.into_iter().cycle().take(1000) {
            let name = cache.get(weight,|value| {
                calls.set(calls.get()+1);
                Ok::<_, ()>(value.to_owned())
            }).unwrap();
            assert_eq!(name,family(mono,weight));
        }
        assert_eq!(calls.get(),if mono {1}else{3});
    }
    let mut cache = RichFamilies::new(false);
    assert_eq!(cache.get(FontWeight::Bold,|_|Err::<String,_>("new string failed")),Err("new string failed"));
    assert_eq!(cache.get(FontWeight::Regular,|name|Ok::<_,()>(name.to_owned())).unwrap(),"sans-serif");
    assert_eq!(cache.get(FontWeight::Bold,|_| -> std::result::Result<String,()> {panic!("same family cached")}).unwrap(),"sans-serif");
}

#[cfg(test)]
#[test]
fn line_height_converts_the_requested_sp_not_the_text_size_ratio() {
    use core::cell::Cell;
    let requested=Cell::new(None);
    // Synthetic nonlinear mapping: the smaller 12sp text is 20px,
    // while the desired 24sp baseline step is 32px, not 40px.
    let height=24.0_f32;
    let extra=line_height_extra(height, |sp| {
        requested.set(Some(sp));
        Ok::<_,()>(32.0)
    },||Ok(18)).unwrap();
    assert_eq!(requested.get(),Some(height));
    assert_eq!(extra,14.0);
    assert_ne!(extra,(height*20.0/12.0).round()-18.0);
    assert_eq!(line_height_extra(12.25, |sp|Ok::<_,()>(2.0*sp),||Ok(19)),Ok(6.0));
    assert_eq!(line_height_extra(8.0, Ok::<_,()>,||Ok(20)),Ok(-12.0));
    let measured=Cell::new(false);
    assert_eq!(line_height_extra(18.0, |_|Err("convert"),||{
        measured.set(true);Ok(12)
    }),Err("convert"));
    assert!(!measured.get());
    assert_eq!(line_height_extra(18.0,Ok,||Err("measure")),Err("measure"));
}


#[cfg(test)]
#[test]
fn rich_span_constructor_cache_retains_exact_classes_and_signatures_per_content() {
    use std::cell::Cell;
    struct Class<'a> { name: &'a CStr, drops: &'a Cell<usize> }
    impl Drop for Class<'_> {
        fn drop(&mut self) { self.drops.set(self.drops.get() + 1); }
    }
    let (finds, lookups, drops) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let mut cache = RichConstructors::new();
    for (kind, expected_name, expected_sig) in [
        (RichCtor::Foreground, c"android/text/style/ForegroundColorSpan", c"(I)V"),
        (RichCtor::Background, c"android/text/style/BackgroundColorSpan", c"(I)V"),
        (RichCtor::TypefaceObject, c"android/text/style/TypefaceSpan", c"(Landroid/graphics/Typeface;)V"),
        (RichCtor::TypefaceFamily, c"android/text/style/TypefaceSpan", c"(Ljava/lang/String;)V"),
        (RichCtor::Style, c"android/text/style/StyleSpan", c"(I)V"),
    ] {
        assert_eq!(kind.descriptor(), (expected_name, expected_sig));
        let find = |name: &CStr| {
            assert_eq!(name, expected_name);
            finds.set(finds.get() + 1);
            Ok::<_, ()>(Class { name: expected_name, drops: &drops })
        };
        // Failure is not a successful cache entry.
        assert!(cache.resolve(kind, find, |_, _| Err(())).is_err());
        let lookup = |class: &Class<'_>, sig: &CStr| {
            assert_eq!((class.name, sig), (expected_name, expected_sig));
            lookups.set(lookups.get() + 1);
            Ok::<_, ()>(kind as usize)
        };
        for _ in 0..1000 {
            let (class, ctor) = cache.resolve(kind, find, lookup).unwrap();
            assert_eq!((class.name, ctor), (expected_name, kind as usize));
        }
    }
    assert_eq!((finds.get(), lookups.get(), drops.get()), (10, 5, 5));
    drop(cache);
    assert_eq!(drops.get(), 10);
}
