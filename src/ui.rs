//! Rust descriptions of Android views. All App callbacks run on the UI thread.
use std::path::Path;

#[cfg(any(target_os = "android", test))]
#[path = "raw/widget_diff.rs"]
pub(crate) mod diff;

#[path = "raw/vpn_foreground.rs"]
pub mod foreground;
pub use foreground::{ForegroundNotification, ForegroundService, ServiceState, ServiceType};
pub const MICROPHONE: &str = "android.permission.RECORD_AUDIO";
pub const NOTIFICATIONS: &str = "android.permission.POST_NOTIFICATIONS";

#[path = "raw/vpn.rs"]
pub mod vpn;
pub use vpn::{AppOwner, InstalledApp, Tunnel, TunnelNetwork, VpnOptions, VpnState};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    /// Keep native state, including the keyboard, selection and scroll offset.
    None,
    /// Reconcile `view()` with the current screen. Reused editors retain live
    /// input unless their declared text changes. Change the root key to navigate.
    Rebuild,
    Finish,
}

/// A response to one explicit system picker request. Display names are
/// untrusted metadata, never file paths. The descriptor can be a pipe.
#[derive(Debug)]
pub enum DocumentEvent {
    Opened { file: std::fs::File, name: String },
    Exported { bytes: u64 },
    Canceled,
    Failed(String),
}

/// Bounded, premultiplied RGBA8888 image, cheaply cloned across layouts.
#[derive(Clone)]
pub struct Picture {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: std::sync::Arc<Vec<u8>>,
}
impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bytes", &self.pixels.len())
            .finish()
    }
}
impl Picture {
    pub fn from_rgba(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        if !(1..=4096).contains(&width)
            || !(1..=4096).contains(&height)
            || width * height > 4_194_304
            || pixels.len() != (width * height * 4) as usize
        {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels: std::sync::Arc::new(pixels),
        })
    }
}

pub trait App: 'static {
    fn document(&mut self, _event: DocumentEvent, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    fn vpn_permission(&mut self, _granted: bool, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    /// Result of `Ui::request_permission`, rechecked at delivery time.
    fn permission(&mut self, name: &str, granted: bool, ui: &Ui<'_>) -> Update {
        match name {
            MICROPHONE => self.microphone_permission(granted, ui),
            _ => Update::None,
        }
    }
    fn microphone_permission(&mut self, _granted: bool, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    fn init(&mut self, _ui: &Ui<'_>) {}
    fn view(&self) -> Node;
    /// Called on demand by ListView. Keep rows cheap and use the same layout
    /// across indices to allow recycling; the list handles taps and long presses.
    fn row(&self, _list: i32, _index: u32) -> Node {
        Node::space()
    }
    fn row_click(&mut self, _list: i32, _index: u32, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    fn row_long_click(&mut self, _list: i32, _index: u32, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    fn click(&mut self, id: i32, ui: &Ui<'_>) -> Update;
    /// Completed one-finger drag in fractions of the widget width/height.
    /// Positive deltas go right/down. Taps still deliver `click` instead.
    fn drag(&mut self, _id: i32, _dx: f32, _dy: f32, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    /// Refresh capabilities when returning from system settings.
    fn resume(&mut self, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    /// Configuration-only rebuilds retain edit text and list positions by ID.
    fn configuration_changed(&mut self, _ui: &Ui<'_>) -> Update {
        Update::Rebuild
    }
    fn pause(&mut self, _ui: &Ui<'_>) {}
    /// Committed system Back or legacy Back key. Always provide in-app navigation too.
    fn back(&mut self, _ui: &Ui<'_>) -> Update {
        Update::Finish
    }
    /// A worker used `Ui::waker`, or a `Task` made progress or finished. Runs in
    /// the foreground only; one that arrives while paused is delivered on resume.
    fn wake(&mut self, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    fn tick(&mut self, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    /// Rechecked after each action while in the foreground. Return 0 when
    /// idle, otherwise the next tick is scheduled at a minimum of 32 ms.
    fn tick_ms(&self) -> u32 {
        0
    }
}

pub(crate) trait Platform {
    fn shared_storage(&self) -> Option<std::path::PathBuf>;
    fn request_shared_storage(&self) -> bool;
    fn open_shared_file(&self, path: &Path) -> bool;
    fn open_document(&self, mime: &str) -> bool;
    fn export_document(&self, source: &Path, mime: &str, name: &str) -> bool;
    fn request_vpn(&self) -> bool;
    fn start_vpn(&self, options: VpnOptions, worker: vpn::Worker) -> bool;
    fn stop_vpn(&self);
    fn installed_apps(&self) -> Vec<InstalledApp>;
    fn app_icon(&self, package: &str) -> Option<Picture>;
    fn permission_granted(&self, name: &str) -> bool;
    fn request_permission(&self, name: &str) -> bool;
    fn start_foreground(&self, kind: ServiceType, note: ForegroundNotification, worker: foreground::Worker) -> bool;
    fn stop_foreground(&self);
    fn files_dir(&self) -> &Path;
    fn read(&self, id: i32) -> Option<String>;
    fn set_text(&self, id: i32, text: &str);
    fn hide_keyboard(&self) {}
    fn list_changed(&self, _id: i32, _count: u32) {}
    fn list_scroll_to(&self, _id: i32, _index: u32) {}
    fn list_at_end(&self, _id: i32) -> bool { false }
    fn list_first(&self, _id: i32) -> u32 { 0 }
    fn width_dp(&self) -> u32 { 360 }
    fn dark_mode(&self) -> bool { false }
    fn waker(&self) -> crate::task::Waker {
        crate::task::Waker::disconnected()
    }
    fn toast(&self, text: &str);
    fn copy(&self, text: &str);
    fn finish(&self);
}
/// A scoped handle to the current Activity. Never send it to a worker.
pub struct Ui<'a>(pub(crate) &'a dyn Platform);
impl Ui<'_> {
    /// Launch a system picker on explicit user action. True means dispatched,
    /// not completed. The result is delivered to `App::document` on the UI thread.
    pub fn open_document(&self, mime: &str) -> bool {
        self.0.open_document(mime)
    }
    /// Export a regular file below files_dir(), without deleting the source.
    pub fn export_document(&self, source: &Path, mime: &str, suggested_name: &str) -> bool {
        self.0.export_document(source, mime, suggested_name)
    }
    /// Request consent after a user action. True means dispatched; even an
    /// existing grant is delivered asynchronously through `App::vpn_permission`.
    pub fn request_vpn(&self) -> bool {
        self.0.request_vpn()
    }
    /// Starts a foreground service. The worker owns the tunnel until it returns.
    pub fn start_vpn(&self, options: VpnOptions, on_tunnel: Box<dyn FnOnce(Tunnel) + Send>) -> bool {
        self.0.start_vpn(options, on_tunnel)
    }
    pub fn stop_vpn(&self) {
        self.0.stop_vpn()
    }
    pub fn installed_apps(&self) -> Vec<InstalledApp> {
        self.0.installed_apps()
    }
    pub fn app_icon(&self, package: &str) -> Option<Picture> {
        self.0.app_icon(package)
    }
    /// Start a user-visible worker. Declare the matching `foreground_services`
    /// type in the APK and obtain notification and type-specific permissions first.
    pub fn start_foreground(
        &self,
        kind: ServiceType,
        notification: ForegroundNotification,
        worker: impl FnOnce(ForegroundService) + Send + 'static,
    ) -> bool {
        self.0.start_foreground(kind, notification, Box::new(worker))
    }
    pub fn stop_foreground(&self) {
        self.0.stop_foreground()
    }
    pub fn permission_granted(&self, name: &str) -> bool {
        self.0.permission_granted(name)
    }
    /// Request one manifest-declared Android runtime permission on explicit
    /// user action. Returns dispatch status, not the grant. See `App::permission`.
    pub fn request_permission(&self, name: &str) -> bool {
        self.0.request_permission(name)
    }
    pub fn microphone_granted(&self) -> bool {
        self.permission_granted(MICROPHONE)
    }
    /// Only request following an explicit user action. Never starts capture.
    pub fn request_microphone(&self) -> bool {
        self.request_permission(MICROPHONE)
    }
    /// Primary shared storage only if Android currently grants all-files management.
    pub fn shared_storage(&self) -> Option<std::path::PathBuf> {
        self.0.shared_storage()
    }
    /// Open the app-specific Settings page. This does NOT grant access.
    pub fn request_shared_storage(&self) -> bool {
        self.0.request_shared_storage()
    }
    /// Offer one selected regular file to another viewer, read-only.
    pub fn open_shared_file(&self, path: &Path) -> bool {
        self.0.open_shared_file(path)
    }
    pub fn files_dir(&self) -> &Path {
        self.0.files_dir()
    }
    pub fn read(&self, id: i32) -> Option<String> {
        self.0.read(id)
    }
    pub fn set_text(&self, id: i32, text: &str) {
        self.0.set_text(id, text)
    }
    /// Request that Android hide the soft keyboard without clearing focus or input.
    pub fn hide_keyboard(&self) {
        self.0.hide_keyboard()
    }
    /// Publish a new row count or invalidate visible rows without replacing the list.
    pub fn list_changed(&self, id: i32, count: u32) {
        self.0.list_changed(id, count)
    }
    pub fn list_scroll_to(&self, id: i32, index: u32) {
        self.0.list_scroll_to(id, index)
    }
    pub fn list_at_end(&self, id: i32) -> bool {
        self.0.list_at_end(id)
    }
    pub fn list_first(&self, id: i32) -> u32 {
        self.0.list_first(id)
    }
    pub fn width_dp(&self) -> u32 {
        self.0.width_dp()
    }
    pub fn dark_mode(&self) -> bool {
        self.0.dark_mode()
    }
    /// A handle any thread can use to schedule `App::wake`. See `task::Task`.
    pub fn waker(&self) -> crate::task::Waker {
        self.0.waker()
    }
    pub fn toast(&self, text: &str) {
        self.0.toast(text)
    }
    /// For a user-initiated copy action in the foreground.
    pub fn copy(&self, text: &str) {
        self.0.copy(text)
    }
    pub fn finish(&self) {
        self.0.finish()
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Kind {
    Row,
    Column,
    Scroll,
    ScrollX,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    List { count: u32, row_dp: i32, first: u32, fast: bool },
    Text,
    Button,
    Edit,
    Space,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    Image(Picture),
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    AppIcon(String),
}
/// Colors are ARGB, dimensions are dp (-1 match parent, -2 wrap content),
/// font sizes are sp. Use unique positive IDs for editable or updated views.
#[derive(Debug, Clone)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct Node {
    pub(crate) kind: Kind,
    pub(crate) children: Vec<Node>,
    pub(crate) text: String,
    pub(crate) hint: String,
    pub(crate) id: i32,
    pub(crate) key: Option<String>,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) weight: f32,
    pub(crate) padding: (i32, i32),
    pub(crate) margin: (i32, i32),
    pub(crate) background: Option<u32>,
    pub(crate) radius: f32,
    pub(crate) color: u32,
    pub(crate) size: f32,
    pub(crate) align: Align,
    pub(crate) bold: bool,
    pub(crate) mono: bool,
    pub(crate) multiline: bool,
    pub(crate) search_action: i32,
    pub(crate) lines: i32,
    pub(crate) enabled: bool,
    pub(crate) draggable: bool,
}
impl Node {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            children: Vec::new(),
            text: String::new(),
            hint: String::new(),
            id: 0,
            key: None,
            width: -1,
            height: -2,
            weight: 0.,
            padding: (0, 0),
            margin: (0, 0),
            background: None,
            radius: 0.,
            color: 0xff1c293d,
            size: 16.,
            align: Align::Left,
            bold: false,
            mono: false,
            multiline: false,
            search_action: 0,
            lines: 0,
            enabled: true,
            draggable: false,
        }
    }
    pub fn row(children: Vec<Self>) -> Self {
        Self {
            children,
            ..Self::new(Kind::Row)
        }
    }
    pub fn column(children: Vec<Self>) -> Self {
        Self {
            children,
            ..Self::new(Kind::Column)
        }
    }
    pub fn scroll(child: Self) -> Self {
        Self {
            children: vec![child],
            ..Self::new(Kind::Scroll)
        }
    }
    /// Give the list a bounded viewport (e.g. height(0).weight(1.) in a column).
    pub fn list(id: i32, count: u32, row_height_dp: i32) -> Self {
        Self::new(Kind::List { count, row_dp: row_height_dp.max(1), first: 0, fast: false }).id(id)
    }
    /// Use Android's draggable fast-scroll thumb on a long list.
    pub fn fast_scroll(mut self) -> Self {
        if let Kind::List { fast, .. } = &mut self.kind { *fast = true; }
        self
    }
    /// First visible row on construction. Use Ui::list_scroll_to for an existing list.
    pub fn first_row(mut self, index: u32) -> Self {
        if let Kind::List { first, .. } = &mut self.kind { *first = index; }
        self
    }
    pub fn scroll_x(child: Self) -> Self {
        Self { children: vec![child], ..Self::new(Kind::ScrollX) }
    }
    pub fn monospace(mut self) -> Self {
        self.mono = true;
        self
    }
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::new(Kind::Text)
        }
    }
    pub fn button(id: i32, text: impl Into<String>) -> Self {
        Self {
            id,
            text: text.into(),
            align: Align::Center,
            padding: (8, 8),
            background: Some(0xffe3ecf7),
            radius: 12.,
            ..Self::new(Kind::Button)
        }
    }
    pub fn edit(id: i32, text: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            id,
            text: text.into(),
            hint: hint.into(),
            padding: (8, 10),
            ..Self::new(Kind::Edit)
        }
    }
    /// On a single-line editor, send Search or Enter to `App::click` with
    /// this positive action ID. Use `Ui::hide_keyboard` after a successful submit.
    pub fn search_action(mut self, button_id: i32) -> Self {
        if matches!(self.kind, Kind::Edit) && !self.multiline {
            self.search_action = button_id.max(0);
        }
        self
    }
    /// A centered, aspect-preserving image. Give the view a finite area.
    pub fn image(picture: Picture) -> Self {
        Self::new(Kind::Image(picture))
    }
    pub fn space() -> Self {
        Self::new(Kind::Space)
    }
    /// Enable one-finger drag on a clickable, enabled button, row or column.
    pub fn draggable(mut self) -> Self {
        self.draggable = true;
        self
    }
    /// Stable sibling identity, independent of the Android view ID. Give each
    /// screen a different root key. Duplicate siblings fall back to position.
    pub fn key(mut self, key: impl ToString) -> Self {
        self.key = Some(key.to_string());
        self
    }
    /// Load a package icon on first display, not while constructing the model.
    pub fn app_icon(package: impl Into<String>) -> Self {
        Self::new(Kind::AppIcon(package.into()))
    }
    pub fn id(mut self, v: i32) -> Self {
        self.id = v;
        self
    }
    pub fn width(mut self, v: i32) -> Self {
        self.width = v;
        self
    }
    pub fn height(mut self, v: i32) -> Self {
        self.height = v;
        self
    }
    pub fn weight(mut self, v: f32) -> Self {
        self.weight = v;
        self
    }
    pub fn padding(mut self, x: i32, y: i32) -> Self {
        self.padding = (x, y);
        self
    }
    pub fn margin(mut self, x: i32, y: i32) -> Self {
        self.margin = (x, y);
        self
    }
    pub fn background(mut self, argb: u32) -> Self {
        self.background = Some(argb);
        self
    }
    pub fn radius(mut self, v: f32) -> Self {
        self.radius = v;
        self
    }
    pub fn color(mut self, argb: u32) -> Self {
        self.color = argb;
        self
    }
    pub fn size(mut self, sp: f32) -> Self {
        self.size = sp;
        self
    }
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }
    pub fn align(mut self, v: Align) -> Self {
        self.align = v;
        self
    }
    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self.search_action = 0;
        self
    }
    pub fn lines(mut self, v: i32) -> Self {
        self.lines = v;
        self
    }
    pub fn enabled(mut self, v: bool) -> Self {
        self.enabled = v;
        self
    }
}

/// Export one Rust UI as the APK's NativeActivity entry point.
#[macro_export]
macro_rules! ui_app {
    ($app:ty) => {
        #[cfg(target_os = "android")]
        $crate::rust_native_activity!($crate::raw::android::UiHost<$app>);
    };
}

/// Host packaging counterpart of `ui_app!`. NativeActivity has no result
/// callbacks in its C ABI, so generate only the two missing overrides.
#[doc(hidden)]
pub fn activity_dex(library: &str) -> Result<Vec<u8>, crate::Error> {
    crate::manifest_class(
        "Ldev/lutinrs/ui/ResultActivity;",
        "Landroid/app/NativeActivity;",
        library,
        &[
            crate::Method {
                name: "onActivityResult",
                params: &["I", "I", "Landroid/content/Intent;"],
                ret: "V",
            },
            crate::Method {
                name: "onRequestPermissionsResult",
                params: &["I", "[Ljava/lang/String;", "[I"],
                ret: "V",
            },
        ],
    )
}
