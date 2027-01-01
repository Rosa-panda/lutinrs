//! Private main-thread adapter for the Rust UI descriptions. No JNI handle
//! escapes into application state; native callbacks are matched by identity.
use super::super::{
    Env, Error, JValue, LocalClass, LocalInstance, NativeMethod, OwnedRef, Vm, VmGlobalInstance,
};
use super::{
    calls::{copy_string, method_id, object_no_args},
    intent::new_key,
    AppBackRegistration, RetainedMainHandler, ToastLength,
};
use crate::{
    native::{ActivityEvent, NativeActivity, NativeActivityError, NativeActivityHandler},
    ui::{Align, App, Kind, Node, Platform, Ui, UiError, Update},
};
use core::{
    ffi::{c_char, c_void, CStr},
    marker::PhantomData,
    ptr::{self, addr_of, NonNull},
};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::OnceLock,
    time::Duration,
};

type Obj = NonNull<c_void>;
type Global = VmGlobalInstance<'static, 'static>;
type Result<T> = std::result::Result<T, Error>;
const VIEW: &CStr = c"android/view/View";
const TEXT: &CStr = c"android/widget/TextView";
const ACTIVITY: &CStr = c"android/app/Activity";
const WINDOW: &CStr = c"android/view/Window";
const LINEAR: &CStr = c"android/widget/LinearLayout";
const FRAME: &CStr = c"android/widget/FrameLayout";
const DRAWABLE: &CStr = c"android/graphics/drawable/GradientDrawable";
fn int(int: i32) -> JValue {
    JValue { int }
}
fn obj(p: Obj) -> JValue {
    JValue { object: p.as_ptr() }
}
fn null() -> JValue {
    JValue {
        object: ptr::null_mut(),
    }
}
fn flag(v: bool) -> JValue {
    JValue {
        boolean: u8::from(v),
    }
}
fn float(float: f32) -> JValue {
    JValue { float }
}

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: i32, tag: *const c_char, text: *const c_char) -> i32;
}
fn report(env: &Env<'_>, error: &dyn core::fmt::Debug) {
    let _ = env.log_pending_exception();
    if let Ok(message) = std::ffi::CString::new(format!("UI: {error:?}")) {
        unsafe {
            __android_log_write(6, c"LutinRS".as_ptr(), message.as_ptr());
        }
    }
}

// Only fixed descriptors and corresponding argument arrays from this module
// are passed to these private JNI call sites. Each returned local is scoped.
struct Jni<'a, 't>(&'a Env<'t>);
impl<'a, 't> Jni<'a, 't> {
    fn construct(&self, name: &CStr, sig: &CStr, args: &[JValue]) -> Result<OwnedRef<'a, 't>> {
        let env = self.0;
        let class = env.find_class(name)?;
        let ctor = method_id(env, &class, c"<init>", sig, "UI constructor")?;
        self.construct_resolved(&class, ctor, args)
    }
    // The caller retains the matching class and fixed constructor descriptor.
    fn construct_resolved(&self, class: &LocalClass<'a, 't>, ctor: Obj, args: &[JValue]) -> Result<OwnedRef<'a, 't>> {
        let env = self.0;
        let table = env.ready_table()?;
        // SAFETY: exact constructor resolved on this local class, packed JNI args.
        unsafe {
            let call = addr_of!((*table).new_object_a)
                .read()
                .ok_or(Error::MissingFunction("NewObjectA"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let p = call(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                ctor.as_ptr(),
                args.as_ptr(),
            );
            env.owned_ref(p, delete, "UI constructor")
        }
    }
    fn void(&self, p: Obj, class: &CStr, name: &CStr, sig: &CStr, args: &[JValue]) -> Result<()> {
        let env = self.0;
        let class = env.find_class(class)?;
        let method = method_id(env, &class, name, sig, "UI method")?;
        self.call_resolved_void(p, method, args)
    }
    // Only used with live class references and fixed SDK method signatures.
    // The caller supplies a matching receiver and argument array.
    fn call_resolved_void(&self, p: Obj, method: Obj, args: &[JValue]) -> Result<()> {
        let env = self.0;
        let table = env.ready_table()?;
        // SAFETY: all receivers are live instances of the named framework type.
        unsafe {
            let call = addr_of!((*table).call_void_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
            call(env.ptr.as_ptr(), p.as_ptr(), method.as_ptr(), args.as_ptr());
        }
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(())
    }
    fn object(&self, p: Obj, class: &CStr, name: &CStr, sig: &CStr) -> Result<OwnedRef<'a, 't>> {
        let ty = self.0.find_class(class)?;
        unsafe { object_no_args(self.0, p, &ty, name, sig, "UI object getter") }
    }
    fn string(&self, p: Obj, name: &CStr, text: &str) -> Result<()> {
        let value = new_key(self.0, text)?;
        self.void(
            p,
            TEXT,
            name,
            c"(Ljava/lang/CharSequence;)V",
            &[obj(value.ptr)],
        )
    }
    fn lookup(&self, activity: Obj, id: i32) -> Result<OwnedRef<'a, 't>> {
        self.activity_object(activity, c"findViewById", c"(I)Landroid/view/View;", int(id))
    }
    fn activity_object(&self, activity: Obj, name: &CStr, sig: &CStr, arg: JValue) -> Result<OwnedRef<'a, 't>> {
        let env = self.0;
        let ty = env.find_class(ACTIVITY)?;
        let method = method_id(env, &ty, name, sig, "Activity object getter")?;
        let table = env.ready_table()?;
        let args = [arg];
        // SAFETY: the Activity and single argument match the fixed descriptor.
        unsafe {
            let call = addr_of!((*table).call_object_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallObjectMethodA"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let p = call(
                env.ptr.as_ptr(),
                activity.as_ptr(),
                method.as_ptr(),
                args.as_ptr(),
            );
            env.owned_ref(p, delete, "Activity object getter")
        }
    }
    fn text_class(&self, view: Obj) -> Result<LocalClass<'a, 't>> {
        let class = self.0.find_class(TEXT)?;
        // SAFETY: view is a live local reference from findViewById.
        if !unsafe { class.is_instance(view) }? {
            return Err(Error::UnexpectedJavaType("TextView"));
        }
        Ok(class)
    }
    fn text_view(&self, activity: Obj, id: i32) -> Result<OwnedRef<'a, 't>> {
        let view = self.lookup(activity, id)?;
        self.text_class(view.ptr)?;
        Ok(view)
    }
    // The caller holds the same live view and its checked TextView class.
    fn read_text_contents(&self, view: Obj, class: &LocalClass<'a, 't>) -> Result<String> {
        // SAFETY: class was checked against this view, and getText has the
        // fixed zero-argument TextView descriptor.
        let chars = unsafe {
            object_no_args(self.0, view, class, c"getText", c"()Ljava/lang/CharSequence;", "UI object getter")
        }?;
        copy_string(self.object(chars.ptr, c"java/lang/Object", c"toString", c"()Ljava/lang/String;")?)
    }
    fn listener(
        &self,
        activity: Obj,
        binary: &CStr,
        interface: &str,
        method: crate::Method<'_>,
        native: NativeMethod<'_>,
    ) -> Result<LocalClass<'a, 't>> {
        let descriptor = format!("L{};", binary.to_string_lossy().replace('.', "/"));
        let dex = crate::interface(&descriptor, interface, &[method])
            .map_err(|_| Error::InvalidClassName)?;
        // SAFETY: Rust generates the exact stateless class and matching native
        // ABI. Each registration is on its own in-memory child loader.
        unsafe {
            let parent = self.0.activity_class_loader(activity)?;
            let class = self
                .0
                .load_embedded_dex_class(Some(parent.as_raw()), &dex, binary)?;
            class.register_natives(&[native])?;
            Ok(class)
        }
    }
}

struct Frame<'a, 't> {
    j: Jni<'a, 't>,
    activity: Obj,
    screen: &'a Screen,
}
impl Platform for Frame<'_, '_> {
    fn shared_storage(&self) -> Option<PathBuf> {
        self.storage_root().unwrap_or_else(|e| {
            report(self.j.0, &e);
            None
        })
    }
    fn request_shared_storage(&self) -> std::result::Result<(), UiError> {
        self.storage_settings().map_err(|e| {
            UiError::starting(self.j.0, e, "android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION")
        })
    }
    fn open_shared_file(&self, path: &Path) -> std::result::Result<(), UiError> {
        self.open_file(path)
    }
    fn pick_images(&self, media: crate::ui::VisualMediaType) -> std::result::Result<(), UiError> {
        self.try_start_request(Request::PickImages(media), "", "")
    }
    fn pick_multiple_images(&self, media: crate::ui::VisualMediaType, max_items: u32) -> std::result::Result<(), UiError> {
        self.try_start_request(Request::PickMultiple(media, max_items), "", "")
    }
    fn open_document(&self, mime: &str) -> std::result::Result<(), UiError> {
        self.try_start_request(Request::Open, mime, "")
    }
    fn create_document_from_file(
        &self, source: &Path, mime: &str, name: &str,
    ) -> std::result::Result<(), UiError> {
        // Below files_dir() symlinks are not followed; any other regular file
        // the app can read (cache, external files, shared storage) is opened
        // as is. Neither path opens a FIFO or device, which could block here.
        let private = source.starts_with(self.files_dir());
        let file = if private {
            crate::native::open_regular_beneath(self.files_dir(), source)
        } else {
            crate::native::open_regular(source)
        };
        let file = file.map_err(|e| UiError::DocumentSource { kind: e.kind() })?;
        self.try_start_request(Request::Export(file, !private), mime, name)
    }
    fn edit_text_in(&self, package: &str, label: &str, text: &str) -> std::result::Result<(), UiError> {
        self.try_start_request(Request::Text(text.into()), package, label)
    }
    fn incoming_text(&self) -> Option<crate::ui::IncomingText> {
        self.received_text().unwrap_or_else(|e| {
            report(self.j.0, &e);
            None
        })
    }
    fn return_text(&self, text: &str) -> std::result::Result<(), UiError> {
        self.answer_text(text).map_err(|e| UiError::from_android(self.j.0, e))
    }
    fn open_settings(&self, action: &str) -> std::result::Result<(), UiError> {
        self.settings_screen(action).map_err(|e| UiError::starting(self.j.0, e, action))
    }
    fn notifier(&self) -> crate::ui::NotificationManager {
        self.poster().map_err(|e| report(self.j.0, &e)).unwrap_or_default()
    }
    #[cfg(feature = "network")]
    fn network_current(&self) -> crate::network::Result<Option<crate::network::NetworkInfo>> {
        self.read_network()
    }
    #[cfg(feature = "network")]
    fn network_watch(&self) -> crate::network::Result<crate::network::NetworkWatch> {
        self.watch_network()
    }
    #[cfg(feature = "network")]
    fn network_shared(&self) -> crate::network::Result<Vec<String>> {
        self.shared_interfaces()
    }
    fn request_vpn(&self) -> std::result::Result<(), UiError> {
        self.request_consent()
    }
    fn start_vpn(&self, options: crate::ui::VpnOptions, worker: crate::ui::vpn::Worker) -> std::result::Result<(), UiError> {
        self.launch_vpn(options, worker)
    }
    fn stop_vpn(&self) {
        vpn::stop_current();
    }
    fn installed_apps(&self) -> Vec<crate::ui::ApplicationInfo> {
        self.visible_apps().unwrap_or_else(|e| {
            report(self.j.0, &e);
            Vec::new()
        })
    }
    fn app_icon(&self, package: &str) -> Option<crate::ui::Bitmap> {
        self.icon(package).map_err(|e| report(self.j.0, &e)).ok()
    }
    fn waker(&self) -> crate::task::Waker {
        self.screen.wake.waker.clone()
    }
    fn permission_granted(&self, name: &str) -> bool {
        self.granted(name)
    }
    fn request_permissions(&self, names: &[&str]) -> std::result::Result<(), UiError> {
        let names = names.iter().map(|&name| name.to_owned()).collect();
        self.try_start_request(Request::Permission(names, false), "", "")
    }
    fn start_foreground(
        &self,
        kind: crate::ui::ServiceType,
        note: crate::ui::ForegroundNotification,
        worker: crate::ui::foreground::Worker,
    ) -> std::result::Result<(), UiError> {
        self.launch_worker(kind, note, worker)
    }
    fn stop_foreground(&self) {
        vpn::stop_worker();
    }

    fn files_dir(&self) -> &Path {
        &self.screen.files
    }
    fn toast(&self, text: &str) {
        remote::toasted(text);
        let env = self.j.0;
        if let Ok(Some(main)) = env.android_main_thread() {
            if let Err(e) = unsafe { main.show_toast(self.activity, text, ToastLength::Short) } {
                report(env, &e)
            }
        }
    }
    fn set_primary_clip(&self, text: &str) -> std::result::Result<(), UiError> {
        let env = self.j.0;
        let main = match env.android_main_thread() {
            Ok(Some(main)) => main,
            Ok(None) => return Err(UiError::WrongThread),
            Err(e) => {
                let _ = env.discard_pending_exception();
                return Err(UiError::Jni(e));
            }
        };
        // SAFETY: this frame holds the live Activity on the verified main thread.
        unsafe { main.copy_plain_text(self.activity, "文本", text) }.map_err(|e| {
            // Log and clear the exception before the app shows an error. The
            // error never carries the clip or a Java exception message.
            report(env, &e);
            UiError::Jni(e)
        })
    }
    fn finish(&self) {
        if let Err(e) = self.j.void(self.activity, ACTIVITY, c"finish", c"()V", &[]) {
            report(self.j.0, &e)
        }
    }
    fn list_changed(&self, id: i32, count: u32) {
        self.change_list(id, count)
    }
    fn list_scroll_to(&self, id: i32, index: u32) {
        self.scroll_list(id, index)
    }
    fn list_at_end(&self, id: i32) -> bool {
        self.at_end(id)
    }
    fn list_first(&self, id: i32) -> u32 {
        self.first_visible(id)
    }
    fn width_dp(&self) -> u32 {
        // From Android 15 the configuration counts the area under a cutout
        // or side navigation bar, where the page is not placed.
        let window = || -> Result<Option<u32>> {
            let Some(main) = self.j.0.android_main_thread()? else {
                return Ok(None);
            };
            let Some(layout) = (unsafe { main.app_current_window_layout(self.activity) })? else {
                return Ok(None);
            };
            let i = layout.stable_system_insets;
            let px = layout.bounds.width_pixels() as i32 - i.left - i.right;
            let density = unsafe { self.j.0.app_resource_metrics(self.activity) }?.density;
            Ok(Some((px as f32 / density) as u32))
        };
        if let Ok(Some(dp)) = window() {
            return dp.max(1);
        }
        let _ = self.j.0.discard_pending_exception();
        unsafe { self.j.0.app_configuration(self.activity) }
            .map(|c| c.screen_width_dp.max(1) as u32)
            .unwrap_or_else(|e| { report(self.j.0, &e); 360 })
    }
    fn dark_mode(&self) -> bool {
        unsafe { self.j.0.app_configuration(self.activity) }
            .map(|c| c.night_mode == super::NightMode::Dark)
            .unwrap_or_else(|e| { report(self.j.0, &e); false })
    }
    fn read(&self, id: i32) -> Option<String> {
        let result = (|| {
            let v = self.j.lookup(self.activity, id)?;
            let class = self.j.text_class(v.ptr)?;
            self.j.read_text_contents(v.ptr, &class)
        })();
        result.map_err(|e| report(self.j.0, &e)).ok()
    }
    fn forget_page(&self, key: &str) {
        self.screen.layout.forget(key)
    }
    fn report(&self, problem: &dyn core::fmt::Debug) {
        report(self.j.0, &problem)
    }
    fn android(&self) -> Option<(&Env<'_>, Obj)> {
        Some((self.j.0, self.activity))
    }
    fn hide_keyboard(&self) {
        if let Err(e) = self.dismiss_ime() {
            report(self.j.0, &e);
        }
    }
    fn set_text(&self, id: i32, text: &str) {
        if let Err(e) = self
            .j
            .text_view(self.activity, id)
            .and_then(|v| self.j.string(v.ptr, c"setText", text))
        {
            report(self.j.0, &e)
        } else {
            self.screen.layout.text_written(id, text);
            self.screen.actions.overwritten(id);
        }
    }
    fn set_image(&self, id: i32, picture: crate::ui::Bitmap) {
        if let Err(e) = self.replace_image(id, picture) {
            report(self.j.0, &e);
        }
    }
    fn set_canvas(&self, id: i32, drawing: crate::ui::vector::Drawing) {
        let Some(density) = self.screen.layout.canvas_density(id) else { return };
        if let Err(e) = self.j.lookup(self.activity, id).and_then(|v| {
            self.screen.drawings.bind(self, v.ptr, &drawing, density, false)
        }) {
            report(self.j.0, &e);
        } else {
            self.screen.layout.canvas_written(id, &drawing);
        }
    }
}

#[path = "actions.rs"]
mod actions;
#[path = "draw.rs"]
mod draw;
#[path = "caption_bitmap.rs"]
pub(super) mod caption_bitmap;
#[path = "text.rs"]
mod text;
#[path = "drag.rs"]
mod drag;
#[path = "ime.rs"]
mod ime;
#[path = "layout.rs"]
mod layout;
#[path = "list.rs"]
mod list;
#[path = "wake.rs"]
mod wake;
#[path = "notify.rs"]
mod notify;
#[path = "remote.rs"]
mod remote;
#[path = "results.rs"]
mod results;
#[cfg(feature = "network")]
#[path = "../../network/android.rs"]
pub(super) mod network;
#[path = "vpn.rs"]
mod vpn;
#[path = "storage.rs"]
mod storage;
#[path = "handoff.rs"]
mod handoff;
use results::{Pending, Request, Response};

struct Screen {
    app: RefCell<Box<dyn App>>,
    activity: Global,
    click: Global,
    ticker: Global,
    keys: Global,
    search: std::cell::OnceCell<Global>,
    touch: RefCell<Option<Global>>,
    gesture: Cell<Option<drag::Start>>,
    lists: list::Lists,
    drawings: draw::Drawings,
    actions: actions::Actions,
    layout: layout::State,
    wake: wake::Wake,
    handler: RetainedMainHandler<'static, 'static>,
    back: RefCell<Option<AppBackRegistration<'static, 'static>>>,
    files: PathBuf,
    resumed: Cell<bool>,
    scheduled_ms: Cell<u32>,
    supports_results: bool,
    interrupted: Cell<bool>,
    next_code: Cell<u16>,
    pending: RefCell<Option<Pending>>,
}
thread_local! {
    static SCREENS: RefCell<Vec<Weak<Screen>>> = const { RefCell::new(Vec::new()) };
}
static VM: OnceLock<Vm<'static>> = OnceLock::new();

/// Run a short JNI operation on the calling thread of a `ui_app!` application.
///
/// The UI host must already have started. This obtains the process VM, not an
/// Activity or a main-thread dispatcher. Workers may use framework APIs that do
/// not require the main thread. Never move a callback's `Ui` or local references
/// to the worker. Attachment and exception handling follow [`Vm::with_attached_env`].
/// Returns [`Error::NullVm`] before host startup. Android only, no permissions.
#[doc(alias = "worker JNI")]
pub fn with_ui_env<T>(run: impl for<'frame> FnOnce(&Env<'frame>) -> T) -> std::result::Result<T, Error> {
    VM.get().ok_or(Error::NullVm)?.with_attached_env(run)
}

#[doc(hidden)]
pub struct UiHost<A>(Rc<Screen>, PhantomData<A>);
impl Screen {
    fn create<A: App + Default>(
        env: &Env<'_>,
        activity: Obj,
        vm: &'static Vm<'static>,
    ) -> Result<Rc<Self>> {
        let j = Jni(env);
        // NativeActivity installs its own input/surface consumers before calling
        // into Rust. Give both back to ViewRoot before attachment so native
        // widgets get normal Android input, IME, drawing and accessibility.
        let window = j.object(activity, ACTIVITY, c"getWindow", c"()Landroid/view/Window;")?;
        j.void(
            window.ptr,
            WINDOW,
            c"takeSurface",
            c"(Landroid/view/SurfaceHolder$Callback2;)V",
            &[null()],
        )?;
        j.void(
            window.ptr,
            WINDOW,
            c"takeInputQueue",
            c"(Landroid/view/InputQueue$Callback;)V",
            &[null()],
        )?;
        j.void(
            window.ptr,
            WINDOW,
            c"setSoftInputMode",
            c"(I)V",
            &[int(0x10)],
        )?;
        let click = j.listener(
            activity,
            c"dev.lutinrs.ui.Press",
            "Landroid/view/View$OnClickListener;",
            crate::Method {
                name: "onClick",
                params: &["Landroid/view/View;"],
                ret: "V",
            },
            NativeMethod::new(
                c"onClick",
                c"(Landroid/view/View;)V",
                NonNull::new(click as *mut c_void).unwrap(),
            )
            .ok_or(Error::InvalidClassName)?,
        )?;
        // Key dispatch is still used when the APK manifest
        // does not opt in to OnBackInvokedCallback (including cargo-apk 0.10).
        let keys = j.listener(
            activity,
            c"dev.lutinrs.ui.Keys",
            "Landroid/view/View$OnKeyListener;",
            crate::Method {
                name: "onKey",
                params: &["Landroid/view/View;", "I", "Landroid/view/KeyEvent;"],
                ret: "Z",
            },
            NativeMethod::new(
                c"onKey",
                c"(Landroid/view/View;ILandroid/view/KeyEvent;)Z",
                NonNull::new(key as *mut c_void).unwrap(),
            )
            .ok_or(Error::InvalidClassName)?,
        )?;
        let keys = vm.keep_instance(&unsafe { keys.alloc_instance()? })?;
        let ticker = j.listener(
            activity,
            c"dev.lutinrs.ui.Tick",
            "Ljava/lang/Runnable;",
            crate::Method {
                name: "run",
                params: &[],
                ret: "V",
            },
            NativeMethod::new(c"run", c"()V", NonNull::new(tick as *mut c_void).unwrap())
                .ok_or(Error::InvalidClassName)?,
        )?;
        // SAFETY: the framework's NativeActivity owns a global. Duplicate it
        // instead of adopting it; stateless listeners need no Java constructor.
        let (activity_copy, click, ticker, files) = unsafe {
            let table = env.ready_table()?;
            let new = addr_of!((*table).new_local_ref)
                .read()
                .ok_or(Error::MissingFunction("NewLocalRef"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let local = LocalInstance(env.owned_ref(
                new(env.ptr.as_ptr(), activity.as_ptr()),
                delete,
                "Activity",
            )?);
            (
                vm.keep_instance(&local)?,
                vm.keep_instance(&click.alloc_instance()?)?,
                vm.keep_instance(&ticker.alloc_instance()?)?,
                env.app_files_dir(activity)?,
            )
        };
        let screen = Rc::new(Self {
            app: RefCell::new(Box::<A>::default()),
            activity: activity_copy,
            click,
            ticker,
            keys,
            search: std::cell::OnceCell::new(),
            touch: RefCell::new(None),
            gesture: Cell::new(None),
            lists: list::Lists::default(),
            drawings: draw::Drawings::default(),
            actions: actions::Actions::default(),
            layout: layout::State::default(),
            wake: wake::Wake::new(env, activity, vm)?,
            files,
            handler: env.app_main_handler()?.retain(vm)?,
            back: RefCell::new(None),
            resumed: Cell::new(false),
            scheduled_ms: Cell::new(0),
            supports_results: unsafe { env.object_class_name(activity) }?
                == "dev.lutinrs.ui.ResultActivity",
            interrupted: Cell::new(false),
            next_code: Cell::new(1024),
            pending: RefCell::new(None),
        });
        let frame = Frame {
            j,
            activity,
            screen: &screen,
        };
        // ListView.setAdapter synchronously calls getCount during the first render.
        SCREENS.with(|s| {
            let mut s = s.borrow_mut();
            s.retain(|w| w.strong_count() > 0);
            s.push(Rc::downgrade(&screen));
        });
        screen.app.borrow_mut().create(&Ui(&frame));
        frame.render(screen.app.borrow().view())?;
        // Scoped: the back callback borrows `frame`, which borrows `screen`.
        {
            let class = frame.j.listener(
                activity,
                c"dev.lutinrs.ui.Back",
                "Landroid/window/OnBackInvokedCallback;",
                crate::Method {
                    name: "onBackInvoked",
                    params: &[],
                    ret: "V",
                },
                NativeMethod::new(
                    c"onBackInvoked",
                    c"()V",
                    NonNull::new(back as *mut c_void).unwrap(),
                )
                .ok_or(Error::InvalidClassName)?,
            )?;
            if let Some(main) = env.android_main_thread()? {
                match unsafe { main.prepare_app_back(vm, activity, &class) } {
                    Ok(Some(mut registration)) => match registration.activate(&main) {
                        Ok(()) => *screen.back.borrow_mut() = Some(registration),
                        Err(e) => report(env, &e),
                    },
                    Err(e) => report(env, &e),
                    _ => {}
                }
            }
        }
        Ok(screen)
    }
    fn schedule(&self, env: &Env<'_>) -> Result<()> {
        let delivering = self
            .pending
            .borrow()
            .as_ref()
            .is_some_and(Pending::awaiting_delivery);
        let interval = self.app.try_borrow().map_or(0, |app| app.tick_ms());
        let ms = match (self.resumed.get(), delivering, interval) {
            (false, _, _) | (_, false, 0) => 0,
            (_, true, _) => 50,
            (_, _, ms) => ms.max(32),
        };
        // Re-evaluate after each action, but never postpone an existing
        // deadline on an unrelated click. Zero means no pending callback.
        if self.scheduled_ms.get() == ms {
            return Ok(());
        }
        let handler = self.handler.local(env)?;
        let task = self.ticker.local(env)?;
        // SAFETY: this is the same Activity's retained Handler and Runnable.
        unsafe {
            if self.scheduled_ms.get() != 0 {
                handler.remove(&task)?;
                self.scheduled_ms.set(0);
            }
            if ms > 0 && handler.post_delayed(&task, Duration::from_millis(ms.into()))? {
                self.scheduled_ms.set(ms);
            }
        }
        Ok(())
    }
    /// Post the tick again with a known delay, without consulting the app
    /// (which may be borrowed). No-op when a tick is already pending.
    fn post_tick(&self, env: &Env<'_>, ms: u32) -> Result<()> {
        if self.scheduled_ms.get() != 0 {
            return Ok(());
        }
        let handler = self.handler.local(env)?;
        let task = self.ticker.local(env)?;
        // SAFETY: this is the same Activity's retained Handler and Runnable.
        if unsafe { handler.post_delayed(&task, Duration::from_millis(ms.into())) }? {
            self.scheduled_ms.set(ms);
        }
        Ok(())
    }
    fn pause(&self, env: &Env<'_>) -> Result<()> {
        if let Err(e) = self.cancel_pointer(env) {
            report(env, &e);
        }
        if self.resumed.replace(false) {
            let activity = self.activity.local(env)?;
            let frame = Frame {
                j: Jni(env),
                activity: activity.0.ptr,
                screen: self,
            };
            if let Ok(mut app) = self.app.try_borrow_mut() {
                app.pause(&Ui(&frame))
            }
            self.schedule(env)?;
        }
        Ok(())
    }
}
impl<A: App + Default> NativeActivityHandler for UiHost<A> {
    fn create(
        ctx: &NativeActivity<'_>,
        saved: &[u8],
    ) -> std::result::Result<Self, NativeActivityError> {
        let env = ctx.env()?;
        let raw = ctx.vm()?.as_raw();
        // SAFETY: Android's one process JavaVM lives through native library use.
        if VM.get().is_none() {
            let _ = VM.set(unsafe { Vm::from_raw(raw) }?);
        }
        let vm = VM.get().ok_or(NativeActivityError::AppRejected)?;
        let state =
            Screen::create::<A>(&env, ctx.activity()?, vm).inspect_err(|e| report(&env, e))?;
        remote::start(&env, ctx.activity()?);
        // Never reconstruct an export from a path or resurrect a previous
        // Activity's grant. Reserve its code and surface the interruption.
        if let [b'U', b'I', 1, lo, hi, pending] = *saved {
            state.next_code.set(u16::from_le_bytes([lo, hi]).max(1024));
            state.interrupted.set(pending != 0);
        }
        Ok(Self(state, PhantomData))
    }
    fn save_state(&mut self, _: &NativeActivity<'_>) -> Option<Vec<u8>> {
        let [lo, hi] = self.0.next_code.get().to_le_bytes();
        Some(vec![
            b'U',
            b'I',
            1,
            lo,
            hi,
            u8::from(self.0.pending.borrow().is_some()),
        ])
    }
    fn event(&mut self, ctx: &NativeActivity<'_>, event: ActivityEvent<'_>) {
        let Ok(env) = ctx.env() else { return };
        let result = match event {
            ActivityEvent::Resume if !self.0.resumed.replace(true) => {
                vpn::watch(&self.0.wake.waker);
                remote::watch(&self.0.wake.waker);
                if self.0.interrupted.replace(false) {
                    if let Ok(activity) = ctx.activity() {
                        Frame {
                            j: Jni(&env),
                            activity,
                            screen: &self.0,
                        }
                        .toast("上次系统操作未确认完成，请检查结果后重试");
                    }
                }
                if let Ok(activity) = ctx.activity() {
                    let frame = Frame {
                        j: Jni(&env),
                        activity,
                        screen: &self.0,
                    };
                    let mut app = self.0.app.borrow_mut();
                    match app.resume(&Ui(&frame)) {
                        Update::None => {}
                        Update::Finish => frame.finish(),
                        Update::Rebuild => {
                            if let Err(e) = frame.render(app.view()) {
                                report(&env, &e)
                            }
                        }
                    }
                }
                self.0.wake.resume();
                self.0.schedule(&env)
            }
            ActivityEvent::ConfigurationChanged => {
                if let Err(e) = self.0.cancel_pointer(&env) {
                    report(&env, &e);
                }
                if let Ok(activity) = ctx.activity() {
                    let frame = Frame { j: Jni(&env), activity, screen: &self.0 };
                    if let Ok(mut app) = self.0.app.try_borrow_mut() {
                        match app.configuration_changed(&Ui(&frame)) {
                            Update::None => {}
                            Update::Finish => frame.finish(),
                            Update::Rebuild => {
                                if let Err(e) = frame.render_config(app.view()) { report(&env, &e); }
                            }
                        }
                    }
                }
                self.0.schedule(&env)
            }
            ActivityEvent::Pause | ActivityEvent::Stop => self.0.pause(&env),
            ActivityEvent::Destroy => {
                self.0.wake.close();
                if let (Some(mut registration), Ok(Some(main))) =
                    (self.0.back.borrow_mut().take(), env.android_main_thread())
                {
                    if let Err(e) = registration.close(&main) {
                        report(&env, &e)
                    }
                }
                self.0.pause(&env)
            }
            _ => Ok(()),
        };
        if let Err(e) = result {
            report(&env, &e)
        }
    }
}

enum Event {
    Row(Obj, u32, bool),
    Click(Obj),
    Long(Obj),
    Pointer(Obj, crate::ui::Pointer),
    Search(Obj),
    Drag(Obj, f32, f32),
    Tick,
    Wake,
    Back,
    BackKey,
}
extern "system" fn key(
    raw: *mut c_void,
    receiver: *mut c_void,
    _view: *mut c_void,
    code: i32,
    event: *mut c_void,
) -> u8 {
    if code != 4 || event.is_null() {
        return 0;
    }
    std::panic::catch_unwind(|| {
        let Ok(env) = (unsafe { Env::from_raw(raw) }) else {
            return 0;
        };
        let inspect = || -> Result<bool> {
            let class = env.find_class(c"android/view/KeyEvent")?;
            let table = env.ready_table()?;
            let call = unsafe { addr_of!((*table).call_int_method_a).read() }
                .ok_or(Error::MissingFunction("CallIntMethodA"))?;
            let read = |name: &CStr| -> Result<i32> {
                let method = method_id(&env, &class, name, c"()I", "KeyEvent getter")?;
                // SAFETY: exact KeyEvent receiver and no-argument int getters.
                let result = unsafe { call(env.ptr.as_ptr(), event, method.as_ptr(), ptr::null()) };
                if env.exception_pending()? {
                    return Err(Error::PendingException);
                }
                Ok(result)
            };
            Ok(read(c"getAction")? == 1 && read(c"getFlags")? & 0x20 == 0)
        };
        match inspect() {
            Ok(true) => dispatch(raw, receiver, Event::BackKey),
            Ok(false) => {}
            Err(e) => {
                report(&env, &e);
                return 0;
            }
        }
        1
    })
    .unwrap_or(0)
}
extern "system" fn click(env: *mut c_void, receiver: *mut c_void, view: *mut c_void) {
    if let Some(v) = NonNull::new(view) {
        dispatch(env, receiver, Event::Click(v))
    }
}
extern "system" fn tick(env: *mut c_void, receiver: *mut c_void) {
    dispatch(env, receiver, Event::Tick)
}
extern "system" fn back(env: *mut c_void, receiver: *mut c_void) {
    dispatch(env, receiver, Event::Back)
}
fn dispatch(raw: *mut c_void, receiver: *mut c_void, event: Event) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: these arguments come only from the registered JNI natives.
        let (Ok(env), Some(receiver)) = (unsafe { Env::from_raw(raw) }, NonNull::new(receiver))
        else {
            return;
        };
        if let Err(e) = deliver(&env, receiver, event) {
            report(&env, &e)
        }
    }));
}
fn deliver(env: &Env<'_>, receiver: Obj, event: Event) -> Result<()> {
    let Some(main) = env.android_main_thread()? else {
        return Ok(());
    };
    let screens = SCREENS.with(|s| {
        s.borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .collect::<Vec<_>>()
    });
    for screen in screens {
        if !screen.resumed.get() {
            if matches!(event, Event::Wake) && screen.wake.is(env, receiver)? {
                screen.wake.defer();
            }
            continue;
        }
        let matches = unsafe {
            match event {
                Event::Row(_, _, long) => screen.lists.accepts(env, receiver, long)?,
                Event::Long(_) => match screen.actions.long.get() {Some(l)=>env.is_same_object(l.local(env)?.0.ptr,receiver)?,None=>false},
                Event::Pointer(..) | Event::Drag(..) => screen.is_touch_receiver(env, receiver)?,
                Event::Search(_) => match screen.search.get() {
                    Some(listener) => env.is_same_object(listener.local(env)?.0.ptr, receiver)?,
                    None => false,
                },
                Event::Click(_) => env.is_same_object(screen.click.local(env)?.0.ptr, receiver)?,
                Event::Wake => screen.wake.is(env, receiver)?,
                Event::Tick => env.is_same_object(screen.ticker.local(env)?.0.ptr, receiver)?,
                Event::BackKey => env.is_same_object(screen.keys.local(env)?.0.ptr, receiver)?,
                Event::Back => {
                    if let Some(b) = screen.back.borrow().as_ref() {
                        b.accepts(&main, receiver).unwrap_or(false)
                    } else {
                        false
                    }
                }
            }
        };
        if !matches {
            continue;
        }
        // The Handler has already run this tick; remember its delay in case
        // the app is busy and the tick has to be posted again.
        let fired_ms = if matches!(event, Event::Tick) { screen.scheduled_ms.replace(0) } else { 0 };
        let activity = screen.activity.local(env)?;
        let frame = Frame {
            j: Jni(env),
            activity: activity.0.ptr,
            screen: &screen,
        };
        let ui = Ui(&frame);
        let Ok(mut app) = screen.app.try_borrow_mut() else {
            if matches!(event, Event::Wake) {
                screen.wake.waker.begin_delivery();
                screen.wake.waker.wake();
            }
            // A reentrant tick (nested loop or synchronous callback while the
            // app is borrowed) must not end the chain: `schedule` only runs
            // after a handled event, so nothing else would post it again.
            if fired_ms > 0 {
                screen.post_tick(env, fired_ms)?;
            }
            return Ok(());
        };
        let update = match event {
            Event::Row(view, index, long) => {
                let Some(id) = screen.lists.clicked(env, view, index)? else { return Ok(()); };
                if long { app.row_long_click(id, index, &ui) } else { app.row_click(id, index, &ui) }
            }
            Event::Click(view) | Event::Pointer(view,_) | Event::Long(view) | Event::Search(view) | Event::Drag(view, ..) => {
                let id = frame.j.integer(view, VIEW, c"getId")?;
                if id == -1 && matches!(event, Event::Click(_)) {
                    // List actions deliberately have no global Android view ID.
                    let Some((action, index)) = screen.lists.action(&frame.j, view)? else {
                        return Ok(());
                    };
                    app.row_click(action, index, &ui)
                } else {
                    // A delayed click from a removed layout must not hit its replacement.
                    let current = frame.j.lookup(frame.activity, id)?;
                    if !unsafe { env.is_same_object(current.ptr, view) }? {
                        return Ok(());
                    }
                    if let Event::Pointer(_, p) = event {
                        app.pointer(id, p, &ui)
                    } else if let Event::Long(_) = event {
                        app.long_click(id, &ui)
                    } else if let Event::Search(_) = event {
                        let Some(button) = screen.layout.search_button(id) else { return Ok(()); };
                        app.dispatch_click(button, &ui)
                    } else if let Event::Drag(_, dx, dy) = event {
                        app.drag(id, dx, dy, &ui)
                    } else {
                        app.dispatch_click(id, &ui)
                    }
                }
            }
            Event::Wake => {
                screen.wake.waker.begin_delivery();
                remote::deliver(&frame, &mut **app)?;
                match screen.actions.deliver(&mut **app, &ui) {
                    Update::Finish=>Update::Finish,
                    edits=>match app.wake(&ui) {Update::None=>edits, other=>other},
                }
            }
            Event::Tick => match screen.take_response() {
                Some(Response::PrepareVpn) => match frame.try_start_request(Request::Vpn, "", "") {
                    Ok(()) => Update::None,
                    Err(error) => {
                        // No caller to return it to: log it, then tell the app.
                        report(env, &error);
                        app.vpn_permission(false, &ui)
                    }
                },
                Some(Response::Vpn(granted)) => app.vpn_permission(granted, &ui),
                Some(Response::Document(event)) => app.document(event, &ui),
                Some(Response::Media(event)) => app.media_picked(event, &ui),
                Some(Response::Text(text)) => app.text_edited(text, &ui),
                Some(Response::Permission(results)) => {
                    let results: Vec<_> = results
                        .into_iter()
                        .map(|(name, granted)| {
                            let granted = granted && frame.granted(&name);
                            crate::ui::PermissionResult { name, granted }
                        })
                        .collect();
                    app.request_permissions_result(&results, &ui)
                }
                None if app.tick_ms() > 0 => app.tick(&ui),
                None => Update::None,
            },
            Event::Back | Event::BackKey => app.back(&ui),
        };
        match update {
            Update::None => {}
            Update::Finish => ui.finish(),
            Update::Rebuild => frame.render(app.view())?,
        }
        drop(app);
        screen.schedule(env)?;
        break;
    }
    Ok(())
}
