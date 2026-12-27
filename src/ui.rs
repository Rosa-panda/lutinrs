//! Rust descriptions of Android views. All App callbacks run on the UI thread.
use std::path::Path;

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
    /// Replace the screen from `view`. Read any unsaved edits first.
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
    fn microphone_permission(&mut self, _granted: bool, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    fn init(&mut self, _ui: &Ui<'_>) {}
    fn view(&self) -> Node;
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
    fn pause(&mut self, _ui: &Ui<'_>) {}
    /// Committed system Back or legacy Back key. Always provide in-app navigation too.
    fn back(&mut self, _ui: &Ui<'_>) -> Update {
        Update::Finish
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
    fn microphone_granted(&self) -> bool;
    fn request_microphone(&self) -> bool;
    fn files_dir(&self) -> &Path;
    fn read(&self, id: i32) -> Option<String>;
    fn set_text(&self, id: i32, text: &str);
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
    pub fn microphone_granted(&self) -> bool {
        self.0.microphone_granted()
    }
    /// Only request following an explicit user action. Never starts capture.
    pub fn request_microphone(&self) -> bool {
        self.0.request_microphone()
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
    Text,
    Button,
    Edit,
    Space,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    Image(Picture),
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
    pub(crate) multiline: bool,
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
            multiline: false,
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
