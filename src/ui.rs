//! Rust descriptions of Android views. All App callbacks run on the UI thread.
//! A new `Node::canvas` closure is a new drawing on each `view()` call. Supply
//! `.revision(value)` to skip redraws when all its inputs are unchanged.
//! No permission is required. Use `App::view` to describe current state:
//! ```
//! use lutin_android_bridge::ui::{Id, Node, Span, FontWeight};
//! const SAVE: Id = Id::new("save");
//! let page = Node::column(vec![
//!     Node::rich([Span::new("Total "), Span::new("42").font_weight(FontWeight::Medium)])
//!         .tabular_digits().line_height(24.),
//!     Node::button(SAVE, "Save"),
//! ]).key("counter");
//! assert_eq!(Id::from_raw(SAVE.raw()), Some(SAVE));
//! ```
use std::path::Path as FilePath;

/// Physical sides in dp. `..Edges::default()` leaves unspecified sides at zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
impl Edges {
    pub const fn symmetric(x: i32, y: i32) -> Self { Self { left:x, top:y, right:x, bottom:y } }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemBars { pub color: u32, pub dark_icons: bool }
impl SystemBars {
    pub fn new(color: u32) -> Self {
        let dark_icons = ((color >> 16)&255)*299 + ((color >> 8)&255)*587 + (color&255)*114 > 150_000;
        Self { color, dark_icons }
    }
    pub fn dark_icons(mut self, dark: bool) -> Self { self.dark_icons = dark; self }
}

/// A symbolic ID. Names only need to be unique within the current screen.
/// Match it directly in [`App::clicked`], or use [`Id::from_raw`] for callbacks
/// taking `i32`. Raw numbers are process-local; never persist them. Use row
/// callbacks instead of interning unbounded data IDs.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Id {
    pub name: &'static str,
    pub index: u32,
}
#[derive(Default)]
struct Names {
    ids: Vec<Id>,
    raw: std::collections::HashMap<Id, i32>,
}
// IDs never expire. Publish the common first allocation range into a
// bounded append-only reverse table, shared by every thread. Readers
// need no lock after a slot is initialized; large process-local indices
// and not-yet-published slots use the original interner.
const FAST_REVERSE_IDS: usize = 4096;
static REVERSE_IDS: [std::sync::OnceLock<Id>; FAST_REVERSE_IDS] =
    [const { std::sync::OnceLock::new() }; FAST_REVERSE_IDS];

fn names() -> std::sync::MutexGuard<'static, Names> {
    static NAMES: std::sync::LazyLock<std::sync::Mutex<Names>> = std::sync::LazyLock::new(Default::default);
    NAMES.lock().unwrap_or_else(|e| e.into_inner())
}
impl Id {
    const BASE: i32 = 0x4000_0000;
    /// Name a control for [`App::clicked`] and `cargo lutinrs ui`.
    pub const fn new(name: &'static str) -> Self { Self { name, index: 0 } }
    /// Select a member of a fixed control group, e.g. `TAB.at(2)` for `tab:2`.
    pub const fn at(self, index: u32) -> Self { Self { index, ..self } }
    pub fn raw(self) -> i32 {
        // Only ordinary names and small fixed control groups use the
        // hot slots. Large numbered groups retain the original path.
        if self.index >= 8 { return self.intern(); }
        // Interned IDs never expire. A small thread-local direct-mapped
        // cache can bypass the global lock on repeated UI renders.
        // Static string address and length identify the exact borrowed
        // spelling; different addresses still use normal interning.
        thread_local! {
            static HOT: [std::cell::Cell<Option<(Id, i32)>>; 128] =
                const { [const { std::cell::Cell::new(None) }; 128] };
        }
        let address = self.name.as_ptr().addr();
        let key = address.wrapping_add((self.index as usize).wrapping_mul(0x9e37));
        let mixed = (key ^ (key >> 16)).wrapping_mul(0x45d9f3b);
        let slot = (mixed ^ (mixed >> 16)) & 127;
        HOT.try_with(|cache| {
            if let Some((id, raw)) = cache[slot].get() {
                if id.index == self.index && id.name.len() == self.name.len()
                    && id.name.as_ptr() == self.name.as_ptr()
                {
                    return raw;
                }
            }
            let raw = self.intern();
            cache[slot].set(Some((self, raw)));
            raw
        }).unwrap_or_else(|_| self.intern())
    }
    fn intern(self) -> i32 {
        let mut names = names();
        if let Some(&raw) = names.raw.get(&self) { return raw; }
        let index = names.ids.len();
        let raw = Self::BASE.checked_add(index as i32).expect("too many UI names; use App::row_click for lists");
        names.ids.push(self);
        names.raw.insert(self, raw);
        if let Some(slot) = REVERSE_IDS.get(index) {
            // The mutex establishes a unique index. Publish before leaving
            // it so every returned raw ID has the matching reverse value.
            let published = slot.set(self);
            debug_assert!(published.is_ok());
        }
        raw
    }
    pub fn from_raw(raw: i32) -> Option<Self> {
        if raw < Self::BASE { return None; }
        let index = (raw - Self::BASE) as usize;
        if let Some(id) = REVERSE_IDS.get(index).and_then(|slot| slot.get()) {
            return Some(*id);
        }
        names().ids.get(index).copied()
    }
}
impl From<Id> for i32 {
    fn from(id: Id) -> i32 { id.raw() }
}


#[cfg(test)]
#[test]
fn hot_id_cache_preserves_interner_identity_across_threads_and_collisions() {
    let first: &'static str = Box::leak(String::from("same-name").into_boxed_str());
    let second: &'static str = Box::leak(String::from("same-name").into_boxed_str());
    assert_ne!(first.as_ptr(), second.as_ptr());
    let ids = [
        Id::new(first), Id::new(second),
        Id::new(first).at(1), Id::new(second).at(7),
        Id::new(first).at(8), Id::new(second).at(u32::MAX),
        Id::new(&first[..4]), Id::new("same"),
    ];
    let raw = ids.map(Id::raw);
    assert_eq!(raw[0], raw[1]);
    assert_eq!(raw[6], raw[7]);
    assert_ne!(raw[0], raw[6]);
    assert_ne!(raw[2], raw[3]);
    assert_ne!(raw[4], raw[5]);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for step in 0..1000 {
                    // Repeatedly collide with ordinary, larger indexes and
                    // other names; the interner remains the source of truth.
                    let other = Id::new("other").at(step);
                    assert_eq!(Id::from_raw(other.raw()), Some(other));
                    for (id, expected) in ids.into_iter().zip(raw) {
                        assert_eq!(id.raw(), expected);
                        assert_eq!(Id::from_raw(expected), Some(id));
                    }
                }
            });
        }
    });
}

#[cfg(test)]
#[test]
fn published_reverse_ids_match_the_interner_across_threads_and_outside_fast_range() {
    let name = Id::new("reverse-publication-test");
    // Ensure we exercise a real index outside the fast table as well.
    let ids: Vec<_> = (0..FAST_REVERSE_IDS as u32 + 64).map(|i| name.at(i)).collect();
    let raw: Vec<_> = ids.iter().map(|id| id.raw()).collect();
    assert!(raw.iter().any(|&raw| (raw - Id::BASE) as usize >= FAST_REVERSE_IDS));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for (&id, &raw) in ids.iter().zip(&raw) {
                    assert_eq!(Id::from_raw(raw), Some(id));
                    let index = (raw - Id::BASE) as usize;
                    if let Some(slot) = REVERSE_IDS.get(index) {
                        assert_eq!(slot.get(), Some(&id));
                    }
                }
            });
        }
    });
    assert_eq!(Id::from_raw(i32::MAX), None);
    assert_eq!(Id::from_raw(Id::BASE - 1), None);
}

/// Android 28+ uses numeric weights. Android 26–27 uses system light/medium
/// families and regular/bold styles (monospace falls back to regular or bold).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FontWeight { Light = 300, #[default] Regular = 400, Medium = 500, Bold = 700 }

/// A styled run. Unspecified properties inherit from the node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub(crate) text: String,
    pub(crate) color: Option<u32>,
    pub(crate) background: Option<u32>,
    pub(crate) weight: Option<FontWeight>,
}
impl Span {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), color: None, background: None, weight: None }
    }
    pub fn color(mut self, argb: u32) -> Self { self.color = Some(argb); self }
    /// Paint an ARGB background behind just this run of [`Node::rich`] text.
    /// Combine with [`Self::color`] for contrast. Unlike [`Node::background`],
    /// this leaves the rest of the view, including its padding, untouched.
    pub fn background(mut self, argb: u32) -> Self {
        self.background = Some(argb);
        self
    }
    pub fn font_weight(mut self, weight: FontWeight) -> Self { self.weight = Some(weight); self }
    pub fn bold(self) -> Self { self.font_weight(FontWeight::Bold) }
}

// Rich text already owns its individual span strings. For medium span
// lists a byte-count prepass avoids repeated buffer growth. Very short
// lists do not need it; for large lists the extra walk can dominate the
// cost of many tiny spans, so retain the original single traversal.
fn flatten_rich_spans(spans: &[Span]) -> String {
    if !(8..=256).contains(&spans.len()) {
        return spans.iter().map(|s| s.text.as_str()).collect();
    }
    let capacity = spans.iter().map(|s| s.text.len()).sum();
    let mut text = String::with_capacity(capacity);
    for span in spans {
        text.push_str(&span.text);
    }
    text
}

#[cfg(any(target_os = "android", test))]
pub(crate) mod diff;
// A repeated touch callback usually targets the same live declaration.
// Its mount owns the memo, so replacing that declaration cannot reuse it.
#[cfg(any(target_os = "android", test))]
#[derive(Default)]
pub(crate) struct PointerMemo(std::cell::Cell<Option<(i32, bool)>>);

#[cfg(any(target_os = "android", test))]
impl PointerMemo {
    pub(crate) fn get(&self, id: i32, resolve: impl FnOnce() -> bool) -> bool {
        if let Some((last, enabled)) = self.0.get() {
            if id == last { return enabled; }
        }
        let enabled = resolve();
        self.0.set(Some((id, enabled)));
        enabled
    }
}

#[cfg(test)]
#[test]
fn pointer_memo_reuses_one_id_and_never_survives_a_new_mount() {
    use std::cell::Cell;
    let calls = Cell::new(0);
    let memo = PointerMemo::default();
    let read = |value| { calls.set(calls.get()+1); value };
    assert!(memo.get(7, || read(true)));
    for _ in 0..1000 { assert!(memo.get(7, || panic!("cached ID"))); }
    assert!(!memo.get(8, || read(false)));
    assert!(!memo.get(8, || panic!("cached negative ID")));
    assert!(memo.get(7, || read(true)));
    assert_eq!(calls.get(), 3);
    // A fresh mount (including one with the same ID) starts empty.
    let replacement = PointerMemo::default();
    assert!(!replacement.get(7, || read(false)));
    assert_eq!(calls.get(), 4);
    // The original memo can still accompany the original tree if mount
    // preparation failed before a replacement was published.
    assert!(memo.get(7, || panic!("restored original declaration")));
}

#[cfg(any(target_os = "android", test))]
pub(crate) mod outline;

#[cfg(any(target_os = "android", test))]
pub(crate) mod utf16;

pub mod vector;
pub use vector::{Canvas, Paint, Path, Pointer, PointerPhase};
mod viewport;
pub use viewport::TimelineViewport;
#[cfg(any(target_os = "android", test))]
mod subtitles;
#[cfg(target_os = "android")]
pub use subtitles::SubtitleOverlay;
#[cfg(target_os = "android")]
pub use crate::raw::android::CaptionStyle;
pub(crate) mod services;
pub use services::NotificationManager;
#[allow(deprecated)]
pub use services::Notifier;
pub use crate::raw::android::{AppInfo, HapticFeedback, VisualMediaType};
pub mod foreground;
pub use foreground::{ForegroundNotification, ForegroundService, ServiceState, ServiceType, StopReason};
pub const MICROPHONE: &str = "android.permission.RECORD_AUDIO";
pub const NOTIFICATIONS: &str = "android.permission.POST_NOTIFICATIONS";

#[cfg(feature = "vpn")]
pub mod vpn;
#[cfg(feature = "vpn")]
pub use vpn::{Tunnel, TunnelNetwork, VpnNotification, VpnOptions, VpnState};

/// From `Ui::installed_applications`, which loads every app's label on the UI thread:
/// with hundreds of apps that can take seconds. Call it once and keep the list.
#[doc(alias = "InstalledApp")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplicationInfo {
    pub uid: u32,
    pub package: String,
    pub label: String,
    pub system: bool,
}
/// Renamed to [`ApplicationInfo`].
#[deprecated(note = "renamed to ui::ApplicationInfo")]
pub type InstalledApp = ApplicationInfo;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppOwner {
    pub uid: u32,
    pub package: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Keyboard hints for [`Node::edit`]. The keyboard decides which keys to show.
/// These hints do not validate or filter the text; check the value on submit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputType {
    /// Normal text editing, the default.
    #[default]
    Text,
    /// Code or filter expressions. Request no suggestions, autocorrection or capitalization.
    Plain,
    /// URLs, domain names or IP addresses, including IPv6. Requests URI punctuation
    /// without dictionary suggestions, autocorrection or automatic capitalization.
    Uri,
    /// Unsigned integer keypad, for example for a port. A multiline editor uses
    /// [`Self::Plain`] instead so the keyboard can still insert line breaks.
    Number,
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

/// An error dispatching or handling a system UI request. If dispatch returns
/// `Err`, no result callback follows it.
///
/// `Display` prints one English sentence that says what to change, written
/// for the developer: it names functions, Cargo.toml and Android settings,
/// so log it or show it while developing, and give users your own words.
/// `Platform` carries the Java exception class Android threw, and `Jni` a
/// failed JNI call. The enum is `Clone`, `Eq`, `Send` and `Sync`.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum UiError {
    DeviceUnsupported { requires: &'static str },
    /// [`Ui::pick_multiple_images`] got fewer than 2 items or more than the
    /// device allows. `maximum` is `MediaStore.getPickImagesMaxLimit()`, read
    /// when the call was made. Nothing was launched.
    InvalidMediaLimit { requested: u32, maximum: u32 },
    InvalidMediaSelection,
    /// Creating a document requires a concrete MIME type, not a picker filter.
    InvalidDocumentMime,
    /// The proposed display name is empty, a path or a dot component.
    InvalidDocumentName,
    /// The file could not be opened as a readable regular file.
    DocumentSource { kind: std::io::ErrorKind },
    /// [`Ui::request_permissions`] got no names, a repeated name, or one that is
    /// not a dotted identifier such as `android.permission.CAMERA`.
    InvalidPermissions,
    /// Text for another app is longer than [`MAX_HANDOFF_TEXT`] UTF-16 units.
    TextTooLong { maximum: usize },
    /// [`Ui::start_activity`] got an empty action.
    InvalidAction,
    /// No installed app has an Activity for this Intent action.
    ActivityNotFound { action: String },
    /// The app does not hold this permission now.
    PermissionRequired { name: &'static str },
    /// [`Ui::view_file`] got a path that is not a regular file under
    /// [`Ui::external_storage_directory`], or one in `Android/data` or `Android/obb`.
    FileNotViewable,
    /// A foreground service notification needs a title and a stop label.
    InvalidNotification,
    /// A service of this kind is already running.
    ServiceRunning,
    #[cfg(feature = "vpn")]
    /// The [`VpnOptions`] do not describe a tunnel Android accepts.
    InvalidVpnOptions,
    #[cfg(feature = "vpn")]
    /// The user has not allowed this app's VPN yet.
    VpnNotPrepared,
    /// Notifications are off for this app: not granted, or switched off.
    NotificationsOff,
    /// The user switched off this notification channel.
    ChannelOff { channel: String },
    /// A notification channel name is empty or contains NUL.
    InvalidChannel,
    MissingResultActivity,
    NotResumed,
    RequestPending,
    WrongThread,
    Platform { exception: String },
    Jni(crate::raw::Error),
}

impl std::fmt::Display for UiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DeviceUnsupported { requires } => write!(f, "This device needs {requires}"),
            Self::InvalidMediaLimit { requested, maximum } => write!(f, "Requested {requested} items; use 2..={maximum} for pick_multiple_images or pick_images for one"),
            Self::InvalidMediaSelection => f.write_str("The picker returned invalid or excess items; select the media again"),
            Self::InvalidDocumentMime => f.write_str("Supply one concrete MIME type such as text/plain, without wildcards or parameters"),
            Self::InvalidDocumentName => f.write_str("Supply a file name such as report.txt, not a path, an empty name, . or ..; omit NUL"),
            Self::DocumentSource { kind } => write!(f, "Use an existing, readable regular file ({kind})"),
            Self::InvalidPermissions => f.write_str("Pass one or more distinct full permission names, such as android.permission.CAMERA"),
            Self::TextTooLong { maximum } => write!(f, "Shorten the text to at most {maximum} UTF-16 units; Android cannot pass more to another app"),
            Self::InvalidAction => f.write_str("Supply an Intent action such as android.settings.SECURITY_SETTINGS"),
            Self::ActivityNotFound { action } => write!(f, "No installed app handles {action}; check the action or package name"),
            Self::PermissionRequired { name } => write!(f, "Declare {name} in Cargo.toml and get the user's grant first"),
            Self::FileNotViewable => f.write_str("Pass a regular file under Ui::external_storage_directory, outside Android/data and Android/obb"),
            Self::InvalidNotification => f.write_str("Give the foreground notification a nonempty title and stop label"),
            #[cfg(not(feature = "vpn"))]
            Self::ServiceRunning => f.write_str("Call stop_foreground_service before starting another service"),
            #[cfg(feature = "vpn")]
            Self::ServiceRunning => f.write_str("Stop the running service (stop_foreground_service or stop_vpn) before starting another"),
            #[cfg(feature = "vpn")]
            Self::InvalidVpnOptions => f.write_str("Enable ipv4 or ipv6, use an mtu of at least 576 (1280 with ipv6), set only_apps or except_apps but not both, and keep addresses, routes and dns in enabled families with valid prefixes; if you list addresses, give each enabled family one"),
            #[cfg(feature = "vpn")]
            Self::VpnNotPrepared => f.write_str("Call Ui::prepare_vpn and wait for App::vpn_permission(true) before start_vpn"),
            Self::NotificationsOff => f.write_str("Request ui::NOTIFICATIONS, or ask the user to turn notifications on for this app in system settings"),
            Self::ChannelOff { channel } => write!(f, "Ask the user to turn the {channel} notification channel back on in system settings"),
            Self::InvalidChannel => f.write_str("Name the notification channel, such as Reports; no NUL"),
            Self::MissingResultActivity => f.write_str("Build with cargo lutinrs apk to receive Activity results"),
            Self::NotResumed => f.write_str("Wait for the Activity to resume before opening system UI"),
            Self::RequestPending => f.write_str("Wait for the pending Activity result before starting another request"),
            Self::WrongThread => f.write_str("Call this on the Android main thread, from an App callback"),
            Self::Platform { exception } => write!(f, "Android rejected the call: {exception}"),
            Self::Jni(error) => write!(f, "Android call failed: {error}"),
        }
    }
}

impl UiError {
    /// A failed Android call. A pending Java exception is cleared and named,
    /// so the caller can tell a refusal by Android from a broken JNI call.
    pub(crate) fn from_android(env: &crate::raw::Env<'_>, error: crate::raw::Error) -> Self {
        if error == crate::raw::Error::PendingException {
            #[cfg(target_os = "android")]
            if let Ok(Some(thrown)) = env.take_pending_exception() {
                if let Some(thrown) = std::ptr::NonNull::new(thrown.as_raw()) {
                    // SAFETY: `thrown` is a live local in this JNI frame.
                    if let Ok(exception) = unsafe { env.object_class_name(thrown) } {
                        return Self::Platform { exception };
                    }
                }
            }
            let _ = env.discard_pending_exception();
        }
        Self::Jni(error)
    }
    /// As [`Self::from_android`] for a call that starts an Activity for `action`.
    #[cfg(target_os = "android")]
    pub(crate) fn starting(env: &crate::raw::Env<'_>, error: crate::raw::Error, action: &str) -> Self {
        match Self::from_android(env, error) {
            Self::Platform { exception } if exception == "android.content.ActivityNotFoundException" => {
                Self::ActivityNotFound { action: action.into() }
            }
            other => other,
        }
    }
}

impl std::error::Error for UiError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        if let Self::Jni(err) = self { Some(err) } else { None }
    }
}

/// Result of [`Ui::pick_multiple_images`]. Even one chosen item is returned
/// through [`App::media_picked`], never through the single-file callback.
#[derive(Debug)]
pub enum MediaPickerEvent {
    /// Nonempty, in selection order. No file descriptors have been opened yet.
    Selected(Vec<PickedMedia>),
    Canceled,
    Failed(UiError),
}

/// A temporary selection from [`Ui::pick_multiple_images`].
/// Move the items in [`MediaPickerEvent::Selected`] to a worker. They keep
/// the application context, not the Activity. No persistent grant is taken.
///
/// `Send` and `Sync`, not `Clone`: each item is opened at most once.
pub struct PickedMedia {
    #[cfg(target_os = "android")]
    pub(crate) selection: crate::raw::android::SelectedDocument,
    #[cfg(target_os = "android")]
    pub(crate) owner: std::sync::Arc<crate::raw::VmGlobalInstance<'static, 'static>>,
    #[cfg(not(target_os = "android"))]
    _private: (),
}

// What the documentation promises about crossing threads, checked when the
// crate is built for every target and feature set.
const _: () = {
    const fn send_sync<T: Send + Sync>() {}
    send_sync::<PickedMedia>();
    send_sync::<NotificationManager>();
    send_sync::<UiError>();
    send_sync::<MediaPickerEvent>();
};

impl std::fmt::Debug for PickedMedia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PickedMedia").finish_non_exhaustive()
    }
}

impl PickedMedia {
    /// Open this item for reading on a worker, returning `(file, display_name)`.
    /// The name is `None` when the provider gives none; show the app's own
    /// word for it then. This consumes the item, even on error. Calling it from an [`App`] callback
    /// returns [`std::io::ErrorKind::WouldBlock`]; move it to a worker first.
    /// The name may be a numeric alias, not a path or the original file name.
    /// The file can be a pipe. Open, consume and drop one item at a time.
    /// Use [`crate::native::DocumentImport`] for a bounded private copy.
    /// Access may expire; this does not recover selections after a process restart.
    pub fn open(self) -> std::io::Result<(std::fs::File, Option<String>)> {
        #[cfg(target_os = "android")]
        { self.open_android() }
        #[cfg(not(target_os = "android"))]
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "Photo Picker requires Android"))
    }
}

/// A response to one explicit system picker request. Display names are
/// untrusted metadata, never file paths; `None` when the provider gives
/// none. The descriptor can be a pipe.
#[derive(Debug)]
pub enum DocumentEvent {
    Opened { file: std::fs::File, name: Option<String> },
    Exported { bytes: u64 },
    Canceled,
    /// `match` the reason to tell the user in the app's own words.
    Failed(DocumentFailure),
}
/// Why a document request failed. `Display` is a short English sentence for
/// logs; show the user the app's own text for each case.
///
/// ```
/// use lutin_android_bridge::ui::DocumentFailure;
/// fn message(why: DocumentFailure) -> &'static str {
///     match why {
///         DocumentFailure::Busy => "Another export is still running. Try again shortly.",
///         DocumentFailure::Snapshot => "Not enough space to copy the file first.",
///         _ => "The file could not be read or saved.",
///     }
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DocumentFailure {
    /// An earlier export is still writing. Nothing changed; try again later.
    Busy,
    /// A source shared with other apps could not be copied first (no space,
    /// or it got shorter while it was copied). The target is unchanged.
    Snapshot,
    /// The file could not be opened, read or written: a provider error, a
    /// revoked permission or no space.
    Io,
    /// The worker that opened or wrote the file ended without a result.
    Interrupted,
    /// The system picker's answer could not be used.
    InvalidResult,
}
impl std::fmt::Display for DocumentFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Busy => "an earlier export is still writing; try again later",
            Self::Snapshot => "the source could not be copied first (no space, or it shrank while copied); the target is unchanged",
            Self::Io => "the selected file could not be read or written; check permissions and free space",
            Self::Interrupted => "the file operation was interrupted",
            Self::InvalidResult => "the system picker's result could not be handled",
        })
    }
}
impl std::error::Error for DocumentFailure {}

/// Bounded, premultiplied RGBA8888 image, cheaply cloned across layouts.
#[doc(alias = "Picture")]
#[derive(Clone)]
pub struct Bitmap {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: std::sync::Arc<Vec<u8>>,
}
impl std::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bitmap")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bytes", &self.pixels.len())
            .finish()
    }
}
/// Renamed to [`Bitmap`].
#[deprecated(note = "renamed to ui::Bitmap")]
pub type Picture = Bitmap;
impl Bitmap {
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

/// A screen written in Rust: [`App::view`] describes it, the other methods
/// react to input and to system results. Register it with `ui_app!`.
///
/// Every method runs on the Android main (UI) thread, one at a time.
///
/// Result callbacks ([`App::media_picked`], [`App::document`],
/// [`App::request_permissions_result`], [`App::text_edited`] and, with the
/// `vpn` feature, `vpn_permission`): after a request method returned
/// `Ok(())`, exactly one of them follows for that request, also for a
/// cancellation. It arrives only while the Activity is resumed, checked
/// every 50 ms, so a result that comes back during a pause waits for the
/// resume. [`App::document`] for a picked document arrives once a worker
/// has opened it. Only one request runs at a time; another gets
/// [`UiError::RequestPending`]. Rotation, locale and dark mode do not
/// recreate the Activity under `cargo lutinrs apk`, so results still
/// arrive. After a real recreation (the process was killed, or a change
/// the manifest does not list) the new App never gets the old request's
/// result: [`App::request_lost`] runs instead, before the first
/// [`App::resume`], and the app should offer to try again.
pub trait App: 'static {
    /// A system request made by an earlier instance of this screen (a
    /// picker, a document, a permission or VPN dialog) never delivered its
    /// result, because Android recreated the Activity meanwhile. Runs once,
    /// on the first resume after the recreation, before [`App::resume`].
    /// Tell the user in the app's words that the last action may not have
    /// finished, e.g. with [`Ui::toast`]. The default does nothing.
    fn request_lost(&mut self, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    /// Result of [`Ui::pick_multiple_images`]. Move the selected items to a
    /// worker before opening them. Runs on the UI thread, while resumed; see
    /// [`App`] for when it arrives.
    fn media_picked(&mut self, _event: MediaPickerEvent, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    /// Result of [`Ui::pick_images`], [`Ui::open_document`] or [`Ui::create_document_from_file`].
    /// An opened file belongs to the app; move it to a worker for reading.
    /// Runs on the UI thread, while resumed; see [`App`] for when it arrives.
    fn document(&mut self, _event: DocumentEvent, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    /// Result of [`Ui::prepare_vpn`]: `true` once the user allowed this app's
    /// VPN. Runs on the UI thread, while resumed; see [`App`].
    #[cfg(feature = "vpn")]
    fn vpn_permission(&mut self, _granted: bool, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    /// Result of `Ui::edit_text_in`; `None` if the user canceled. Runs on the
    /// UI thread, while resumed; see [`App`].
    fn text_edited(&mut self, _text: Option<String>, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    /// Result of [`Ui::request_permissions`]: one entry per requested name, in
    /// request order, each rechecked at delivery time. A dismissed dialog
    /// reports every name as not granted. Its default calls the deprecated
    /// [`App::permission`] once per entry, so apps that implement it keep working.
    ///
    /// ```
    /// use lutin_android_bridge::ui::{App, Node, PermissionResult, Ui, Update};
    /// struct Camera { allowed: bool }
    /// impl App for Camera {
    ///     fn view(&self) -> Node { Node::text(if self.allowed { "Ready" } else { "Camera off" }) }
    ///     fn request_permissions_result(&mut self, results: &[PermissionResult], _: &Ui) -> Update {
    ///         self.allowed = results.iter().all(|r| r.granted);
    ///         Update::Rebuild
    ///     }
    /// }
    /// ```
    #[doc(alias = "onRequestPermissionsResult")]
    #[doc(alias = "permission")]
    fn request_permissions_result(&mut self, results: &[PermissionResult], ui: &Ui<'_>) -> Update {
        let mut update = Update::None;
        for result in results {
            #[allow(deprecated)]
            let next = self.permission(&result.name, result.granted, ui);
            update = match (update, next) {
                (Update::Finish, _) | (_, Update::Finish) => Update::Finish,
                (Update::Rebuild, _) | (_, Update::Rebuild) => Update::Rebuild,
                _ => Update::None,
            };
        }
        update
    }
    /// One permission from the deprecated single-name request. Implement
    /// [`App::request_permissions_result`] instead.
    #[deprecated(note = "implement App::request_permissions_result")]
    fn permission(&mut self, name: &str, granted: bool, ui: &Ui<'_>) -> Update {
        match name {
            MICROPHONE => self.microphone_permission(granted, ui),
            _ => Update::None,
        }
    }
    fn microphone_permission(&mut self, _granted: bool, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    /// Runs once when the screen is created, before the first [`App::view`].
    /// Read [`Ui::process_text_intent`] or saved preferences here. Its
    /// default calls the deprecated [`App::init`], so apps that implement
    /// `init` keep working.
    #[doc(alias = "onCreate")]
    #[doc(alias = "init")]
    fn create(&mut self, ui: &Ui<'_>) {
        #[allow(deprecated)]
        self.init(ui)
    }
    /// Renamed to [`App::create`]. Implement `create` instead.
    #[deprecated(note = "renamed to App::create")]
    fn init(&mut self, _ui: &Ui<'_>) {}
    fn view(&self) -> Node;
    /// Called on demand by ListView. Keep rows cheap and use the same layout
    /// across indices to allow recycling; the list handles taps and long presses.
    fn row(&self, _list: i32, _index: u32) -> Node {
        Node::space()
    }
    /// A tap on a row delivers the list ID. A tap on a [`Node::row_action`]
    /// child delivers its action ID instead, with the same zero-based row index.
    fn row_click(&mut self, _list: i32, _index: u32, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    fn row_long_click(&mut self, _list: i32, _index: u32, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    /// Handle a named control's click or editor submission on the UI thread.
    ///
    /// Pass an [`Id`] to [`Node::button`] or [`Node::search_action`]. This callback
    /// receives the name and index directly. Its default calls [`App::click`] with
    /// the original integer. Overriding it replaces that forwarding, so a named
    /// click runs only your `clicked` handler. List actions use [`App::row_click`].
    /// Available in `ui_app!`, no permissions or features.
    ///
    /// ```no_run
    /// use lutin_android_bridge::ui::{App, Id, Node, Ui, Update};
    /// const TAB: Id = Id::new("tab");
    /// #[derive(Default)]
    /// struct Tabs(u32);
    /// impl App for Tabs {
    ///     fn view(&self) -> Node {
    ///         Node::column(vec![
    ///             Node::segments(TAB, ["Files", "Photos"], self.0 as usize),
    ///             Node::text(if self.0 == 0 { "Files" } else { "Photos" }),
    ///         ])
    ///     }
    ///     fn clicked(&mut self, id: Id, _: &Ui<'_>) -> Update {
    ///         if id.name != TAB.name { return Update::None; }
    ///         self.0 = id.index;
    ///         Update::Rebuild
    ///     }
    /// }
    /// lutin_android_bridge::ui_app!(Tabs);
    /// ```
    #[doc(alias = "onClick")]
    fn clicked(&mut self, id: Id, ui: &Ui<'_>) -> Update {
        self.click(id.raw(), ui)
    }
    /// Handle a plain integer ID, or a named control via the default [`App::clicked`].
    /// IDs that [`Id::from_raw`] cannot resolve arrive here unchanged. Existing
    /// apps implementing only `click` continue to receive both kinds of ID.
    ///
    /// ```no_run
    /// use lutin_android_bridge::ui::{App, Node, Ui, Update};
    /// #[derive(Default)]
    /// struct Legacy;
    /// impl App for Legacy {
    ///     fn view(&self) -> Node { Node::button(42, "Close") }
    ///     fn click(&mut self, id: i32, _: &Ui<'_>) -> Update {
    ///         if id == 42 { Update::Finish } else { Update::None }
    ///     }
    /// }
    /// lutin_android_bridge::ui_app!(Legacy);
    /// ```
    fn click(&mut self, _id: i32, _ui: &Ui<'_>) -> Update {
        Update::None
    }
    /// Changes from an editor marked `on_edit`, coalesced on the UI queue.
    fn edited(&mut self, _id: i32, _text: &str, _ui: &Ui<'_>) -> Update { Update::None }
    /// Long presses on views marked `on_long_click`. Replaces the short click.
    fn long_click(&mut self, _id: i32, _ui: &Ui<'_>) -> Update { Update::None }
    fn pointer(&mut self, _id: i32, _p: Pointer, _ui: &Ui<'_>) -> Update { Update::None }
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

// Android views and the debug UI both carry raw integers. Only the existing
// interner can say whether an integer represents a named control.
#[cfg(any(target_os = "android", test))]
impl dyn App {
    pub(crate) fn dispatch_click(&mut self, raw: i32, ui: &Ui<'_>) -> Update {
        match Id::from_raw(raw) {
            Some(id) => self.clicked(id, ui),
            None => self.click(raw, ui),
        }
    }
}

#[cfg(test)]
mod no_platform {
    use super::*;

    // A host callback or an invalid argument must not reach Android.
    pub(super) struct NoPlatform;
    impl Platform for NoPlatform {
        fn shared_storage(&self) -> Option<std::path::PathBuf> { unreachable!() }
        fn request_shared_storage(&self) -> Result<(), UiError> { unreachable!() }
        fn open_shared_file(&self, _: &FilePath) -> Result<(), UiError> { unreachable!() }
        fn open_document(&self, _: &str) -> Result<(), UiError> { unreachable!() }
        fn create_document_from_file(&self, _: &FilePath, _: &str, _: &str) -> Result<(), UiError> { unreachable!() }
        #[cfg(feature = "vpn")]
        fn request_vpn(&self) -> Result<(), UiError> { unreachable!() }
        #[cfg(feature = "vpn")]
        fn start_vpn(&self, _: VpnOptions, _: vpn::Worker) -> Result<(), UiError> { unreachable!() }
        #[cfg(feature = "vpn")]
        fn stop_vpn(&self) { unreachable!() }
        fn installed_apps(&self) -> Vec<ApplicationInfo> { unreachable!() }
        fn app_icon(&self, _: &str) -> Option<Bitmap> { unreachable!() }
        fn permission_granted(&self, _: &str) -> bool { unreachable!() }
        fn request_permissions(&self, _: &[&str]) -> Result<(), UiError> { unreachable!() }
        fn start_foreground(&self, _: ServiceType, _: ForegroundNotification, _: foreground::Worker) -> Result<(), UiError> { unreachable!() }
        fn stop_foreground(&self) { unreachable!() }
        fn files_dir(&self) -> &FilePath { unreachable!() }
        fn read(&self, _: i32) -> Option<String> { unreachable!() }
        fn set_text(&self, _: i32, _: &str) { unreachable!() }
        fn toast(&self, _: &str) { unreachable!() }
        fn finish(&self) { unreachable!() }
    }
}

#[test]
fn create_document_rejects_bad_metadata_before_opening_the_source() {
    let ui = Ui(&no_platform::NoPlatform);
    let source = FilePath::new("unused");
    for mime in ["", "text", "*/*", "image/*", "text/plain; charset=utf-8"] {
        assert_eq!(ui.create_document_from_file(source, mime, "report.txt"), Err(UiError::InvalidDocumentMime));
    }
    for name in ["", ".", "..", "a/b", "a\\b", "x\0y"] {
        assert_eq!(ui.create_document_from_file(source, "text/plain", name), Err(UiError::InvalidDocumentName));
    }
}

#[test]
fn request_methods_reject_bad_arguments_before_reaching_android() {
    let ui = Ui(&no_platform::NoPlatform);
    assert_eq!(ui.request_permissions(&[]), Err(UiError::InvalidPermissions));
    assert_eq!(ui.request_permissions(&[NOTIFICATIONS, ""]), Err(UiError::InvalidPermissions));
    assert_eq!(ui.request_permissions(&[NOTIFICATIONS, NOTIFICATIONS]), Err(UiError::InvalidPermissions));
    assert_eq!(ui.request_permissions(&["CAMERA"]), Err(UiError::InvalidPermissions));
    assert_eq!(ui.start_activity(""), Err(UiError::InvalidAction));
    let long = "x".repeat(MAX_HANDOFF_TEXT + 1);
    let too_long = Err(UiError::TextTooLong { maximum: MAX_HANDOFF_TEXT });
    assert_eq!(ui.edit_text_in("", "", &long), too_long);
    assert_eq!(ui.set_process_text_result(&long), too_long);
}

#[test]
#[allow(deprecated)]
fn permission_results_reach_apps_that_only_implement_the_old_callback() {
    #[derive(Default)]
    struct Old(Vec<(String, bool)>);
    impl App for Old {
        fn view(&self) -> Node { Node::space() }
        fn permission(&mut self, name: &str, granted: bool, _: &Ui) -> Update {
            self.0.push((name.into(), granted));
            if granted { Update::Rebuild } else { Update::None }
        }
    }
    let ui = Ui(&no_platform::NoPlatform);
    let mut app = Old::default();
    let results = [
        PermissionResult { name: NOTIFICATIONS.into(), granted: false },
        PermissionResult { name: "android.permission.CAMERA".into(), granted: true },
    ];
    assert_eq!(app.request_permissions_result(&results, &ui), Update::Rebuild);
    assert_eq!(app.0, [(NOTIFICATIONS.to_string(), false), ("android.permission.CAMERA".to_string(), true)]);
    assert_eq!(app.request_permissions_result(&[], &ui), Update::None);
    struct Mic(bool);
    impl App for Mic {
        fn view(&self) -> Node { Node::space() }
        fn microphone_permission(&mut self, granted: bool, _: &Ui) -> Update {
            self.0 = granted;
            Update::Finish
        }
    }
    let mut mic = Mic(false);
    let granted = [PermissionResult { name: MICROPHONE.into(), granted: true }];
    assert_eq!(mic.request_permissions_result(&granted, &ui), Update::Finish);
    assert!(mic.0);
}

#[test]
fn named_and_integer_clicks_dispatch_once_and_preserve_the_update() {
    use no_platform::NoPlatform;
    #[derive(Default)]
    struct Legacy(Vec<i32>);
    impl App for Legacy {
        fn view(&self) -> Node { Node::space() }
        fn click(&mut self, id: i32, _: &Ui) -> Update {
            self.0.push(id);
            Update::Rebuild
        }
    }
    #[derive(Default)]
    struct Both { named: Vec<Id>, old: Legacy }
    impl App for Both {
        fn view(&self) -> Node { Node::space() }
        fn clicked(&mut self, id: Id, _: &Ui) -> Update {
            self.named.push(id);
            Update::Finish
        }
        fn click(&mut self, id: i32, ui: &Ui) -> Update { self.old.click(id, ui) }
    }
    let ui = Ui(&NoPlatform);
    let named = Id::new("tab").at(17);
    let mut old = Legacy::default();
    let mut both = Both::default();
    for raw in [2, named.raw(), i32::MAX] {
        assert_eq!((&mut old as &mut dyn App).dispatch_click(raw, &ui), Update::Rebuild);
        let expected = if raw == named.raw() { Update::Finish } else { Update::Rebuild };
        assert_eq!((&mut both as &mut dyn App).dispatch_click(raw, &ui), expected);
    }
    assert_eq!(old.0, [2, named.raw(), i32::MAX]);
    assert_eq!(both.old.0, [2, i32::MAX]);
    assert_eq!(both.named, [named]);
}

pub(crate) trait Platform {
    fn shared_storage(&self) -> Option<std::path::PathBuf>;
    fn request_shared_storage(&self) -> Result<(), UiError>;
    fn open_shared_file(&self, path: &FilePath) -> Result<(), UiError>;
    fn open_document(&self, mime: &str) -> Result<(), UiError>;
    fn pick_images(&self, _media: VisualMediaType) -> Result<(), UiError> {
        Err(UiError::DeviceUnsupported { requires: "a system Photo Picker that handles ACTION_PICK_IMAGES" })
    }
    fn pick_multiple_images(&self, _media: VisualMediaType, _max_items: u32) -> Result<(), UiError> {
        Err(UiError::DeviceUnsupported { requires: "a system Photo Picker with ordered multiple selection" })
    }
    fn create_document_from_file(&self, source: &FilePath, mime: &str, name: &str) -> Result<(), UiError>;
    fn edit_text_in(&self, _package: &str, _label: &str, _text: &str) -> Result<(), UiError> {
        Err(UiError::DeviceUnsupported { requires: "an Android Activity" })
    }
    fn incoming_text(&self) -> Option<IncomingText> { None }
    fn return_text(&self, _text: &str) -> Result<(), UiError> {
        Err(UiError::DeviceUnsupported { requires: "an Android Activity" })
    }
    fn open_settings(&self, _action: &str) -> Result<(), UiError> {
        Err(UiError::DeviceUnsupported { requires: "an Android Activity" })
    }
    fn notifier(&self) -> NotificationManager { NotificationManager::default() }
    #[cfg(feature = "network")]
    fn network_current(&self) -> crate::network::Result<Option<crate::network::NetworkInfo>> {
        Err(crate::network::Error::NoActivity)
    }
    #[cfg(feature = "network")]
    fn network_watch(&self) -> crate::network::Result<crate::network::NetworkWatch> {
        Err(crate::network::Error::NoActivity)
    }
    #[cfg(feature = "network")]
    fn network_shared(&self) -> crate::network::Result<Vec<String>> {
        Err(crate::network::Error::NoActivity)
    }
    #[cfg(feature = "vpn")]
    fn request_vpn(&self) -> Result<(), UiError>;
    #[cfg(feature = "vpn")]
    fn start_vpn(&self, options: VpnOptions, worker: vpn::Worker) -> Result<(), UiError>;
    #[cfg(feature = "vpn")]
    fn stop_vpn(&self);
    fn installed_apps(&self) -> Vec<ApplicationInfo>;
    fn app_icon(&self, package: &str) -> Option<Bitmap>;
    fn permission_granted(&self, name: &str) -> bool;
    fn request_permissions(&self, names: &[&str]) -> Result<(), UiError>;
    fn start_foreground(&self, kind: ServiceType, note: ForegroundNotification, worker: foreground::Worker) -> Result<(), UiError>;
    fn stop_foreground(&self);
    fn files_dir(&self) -> &FilePath;
    fn read(&self, id: i32) -> Option<String>;
    fn set_text(&self, id: i32, text: &str);
    fn set_image(&self, _id: i32, _picture: Bitmap) {}
    fn set_canvas(&self, _id: i32, _drawing: vector::Drawing) {}
    fn hide_keyboard(&self) {}
    fn forget_page(&self, _key:&str) {}
    fn android(&self) -> Option<(&crate::raw::Env<'_>, std::ptr::NonNull<std::ffi::c_void>)> { None }
    fn report(&self, _problem: &dyn std::fmt::Debug) {}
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
    fn set_primary_clip(&self, _text: &str) -> Result<(), UiError> {
        Err(UiError::DeviceUnsupported { requires: "Android ClipboardManager" })
    }
    fn finish(&self);
}
/// Text another app asked this one to process, see [`Ui::process_text_intent`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingText {
    pub text: String,
    /// What the caller calls it, possibly empty.
    pub label: String,
    /// The caller does not take a changed text back.
    pub read_only: bool,
    /// Package that waits for the result, as reported by Android.
    pub caller: Option<String>,
}
/// One entry of [`App::request_permissions_result`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionResult {
    /// The full name that was requested, such as `android.permission.CAMERA`.
    pub name: String,
    /// The app holds it now.
    pub granted: bool,
}
/// Longest text for [`Ui::edit_text_in`] and [`Ui::set_process_text_result`], in UTF-16 units.
pub const MAX_HANDOFF_TEXT: usize = 200_000;
/// Binder transactions are limited to about 1 MB, two bytes per unit.
fn fits_handoff(text: &str) -> Result<(), UiError> {
    if text.encode_utf16().count() <= MAX_HANDOFF_TEXT {
        Ok(())
    } else {
        Err(UiError::TextTooLong { maximum: MAX_HANDOFF_TEXT })
    }
}

/// A scoped handle to the current Activity. Never send it to a worker.
pub struct Ui<'a>(pub(crate) &'a dyn Platform);
impl Ui<'_> {
    /// Hand a text to a screen of another app and get the edited text back in
    /// [`App::text_edited`]. Uses Android's `ACTION_PROCESS_TEXT`, so any app that
    /// offers it works, across app UIDs and without a permission. `package` picks
    /// the app; empty lets the user choose. `label` is shown by apps built with
    /// this library. `Err` means nothing was opened and no callback follows:
    /// [`UiError::TextTooLong`], [`UiError::ActivityNotFound`] when `package`
    /// has no such screen, or the usual request errors.
    ///
    /// ```
    /// use lutin_android_bridge::ui::{App, Id, Node, Ui, Update};
    /// struct Client { body: String }
    /// impl App for Client {
    ///     fn view(&self) -> Node { Node::button(Id::new("edit"), &self.body) }
    ///     fn clicked(&mut self, _: Id, ui: &Ui) -> Update {
    ///         if let Err(e) = ui.edit_text_in("com.example.editor", "Request body", &self.body) {
    ///             ui.toast(&e.to_string());
    ///         }
    ///         Update::None
    ///     }
    ///     fn text_edited(&mut self, text: Option<String>, _: &Ui) -> Update {
    ///         if let Some(text) = text { self.body = text; } // None: canceled
    ///         Update::Rebuild
    ///     }
    /// }
    /// ```
    #[doc(alias = "activity result")]
    pub fn edit_text_in(&self, package: &str, label: &str, text: &str) -> Result<(), UiError> {
        fits_handoff(text)?;
        self.0.edit_text_in(package, label, text)
    }
    /// The text this screen was opened with by another app, or by "process text"
    /// in the text selection menu. Declare the entry in Cargo.toml with
    /// `process_text = "Menu label"` under `[package.metadata.android]`. Check it
    /// in [`App::create`]; answer with [`set_process_text_result`](Self::set_process_text_result) and `Finish`.
    #[doc(alias = "incoming_text")]
    #[doc(alias = "ACTION_PROCESS_TEXT")]
    pub fn process_text_intent(&self) -> Option<IncomingText> {
        self.0.incoming_text()
    }
    /// Renamed to [`Ui::process_text_intent`].
    #[deprecated(note = "renamed to Ui::process_text_intent")]
    pub fn incoming_text(&self) -> Option<IncomingText> {
        self.process_text_intent()
    }
    /// Set the result for the waiting caller of [`process_text_intent`](Self::process_text_intent);
    /// it is delivered once this screen finishes ([`Update::Finish`]). Finishing
    /// without calling this means canceled. [`UiError::TextTooLong`] above
    /// [`MAX_HANDOFF_TEXT`].
    #[doc(alias = "return_text")]
    #[doc(alias = "setResult")]
    pub fn set_process_text_result(&self, text: &str) -> Result<(), UiError> {
        fits_handoff(text)?;
        self.0.return_text(text)
    }
    /// Renamed to [`Ui::set_process_text_result`], which returns the reason.
    #[deprecated(note = "use Ui::set_process_text_result and handle its Result<(), UiError>")]
    pub fn return_text(&self, text: &str) -> bool {
        self.set_process_text_result(text).is_ok()
    }
    /// Start the Activity for an Intent action (`Context.startActivity`),
    /// usually a settings screen such as `android.settings.SECURITY_SETTINGS`
    /// (`Settings.ACTION_*`). There is no result callback: recheck state in
    /// [`App::resume`]. [`UiError::ActivityNotFound`] if no installed app handles it.
    #[doc(alias = "open_settings")]
    #[doc(alias = "startActivity")]
    pub fn start_activity(&self, action: &str) -> Result<(), UiError> {
        if action.is_empty() {
            return Err(UiError::InvalidAction);
        }
        self.0.open_settings(action)
    }
    /// Renamed to [`Ui::start_activity`], which returns the reason.
    #[deprecated(note = "use Ui::start_activity and handle its Result<(), UiError>")]
    pub fn open_settings(&self, action: &str) -> bool {
        self.start_activity(action).is_ok()
    }
    /// Open the system file picker to choose a document (`ACTION_OPEN_DOCUMENT`).
    ///
    /// Build with `cargo lutinrs apk`. No storage
    /// permission or Cargo feature is needed. `Err` means no request was
    /// sent; `Ok(())` means wait for [`App::document`], including cancellation.
    /// [`DocumentEvent::Opened`] gives a display name, not a path. To read
    /// the file, move it to a worker and use [`native::DocumentImport`](crate::native::DocumentImport);
    /// the descriptor may be a pipe.
    ///
    /// ```no_run
    /// use lutin_android_bridge::ui::{App, DocumentEvent, Id, Node, Ui, Update};
    /// #[derive(Default)]
    /// struct Files(String);
    /// impl App for Files {
    ///     fn view(&self) -> Node { Node::column(vec![Node::button(Id::new("pick"), "Choose file"), Node::text(&self.0)]) }
    ///     fn clicked(&mut self, _: Id, ui: &Ui<'_>) -> Update {
    ///         if let Err(e) = ui.open_document("*/*") { self.0 = e.to_string(); }
    ///         Update::Rebuild
    ///     }
    ///     fn document(&mut self, event: DocumentEvent, _: &Ui<'_>) -> Update {
    ///         self.0 = match event {
    ///             DocumentEvent::Opened { name, .. } => name.unwrap_or_else(|| "Unnamed file".into()),
    ///             DocumentEvent::Canceled => "Canceled".into(),
    ///             DocumentEvent::Failed(_) => "Could not open the file".into(),
    ///             DocumentEvent::Exported { .. } => return Update::None,
    ///         };
    ///         Update::Rebuild
    ///     }
    /// }
    /// lutin_android_bridge::ui_app!(Files);
    /// ```
    #[doc(alias = "ACTION_OPEN_DOCUMENT")]
    #[doc(alias = "file picker")]
    pub fn open_document(&self, mime: &str) -> Result<(), UiError> {
        self.0.open_document(mime)
    }
    /// Save a copy of a regular file where the user chooses (`ACTION_CREATE_DOCUMENT`).
    ///
    /// Build with `cargo lutinrs apk`. No extra feature
    /// or storage permission is needed for the destination. Supply one concrete
    /// MIME type without parameters and a nonempty file name (no path separators,
    /// NUL, `.` or `..`). The user can change the name in the system dialog.
    ///
    /// Call from a foreground callback. `Err` means not dispatched: no callback
    /// follows. [`UiError::DocumentSource`] carries the I/O error kind, distinct
    /// from bad arguments, [`UiError::RequestPending`] and missing picker support.
    /// `Ok(())` means dispatched, **not saved**. Keep the source unchanged until
    /// [`App::document`] receives [`DocumentEvent::Exported`],
    /// [`DocumentEvent::Canceled`] or [`DocumentEvent::Failed`].
    ///
    /// Below [`Ui::files_dir`] the source is opened without following symlinks.
    /// Other readable regular files are first copied on a worker to an unnamed
    /// private cache file in case the user picks the source itself. This needs
    /// space for one extra copy. A snapshot failure leaves the destination untouched.
    ///
    /// ```no_run
    /// use lutin_android_bridge::ui::Ui;
    /// // After a worker has finished writing report.txt in the app's files directory:
    /// fn save_as(ui: &Ui<'_>) {
    ///     let source = ui.files_dir().join("report.txt");
    ///     if let Err(error) = ui.create_document_from_file(&source, "text/plain", "report.txt") {
    ///         ui.toast(&error.to_string());
    ///     }
    /// }
    /// ```
    #[doc(alias = "ACTION_CREATE_DOCUMENT")]
    #[doc(alias = "export_document")]
    pub fn create_document_from_file(
        &self, source: &FilePath, mime: &str, suggested_name: &str,
    ) -> Result<(), UiError> {
        if !crate::raw::android::valid_create_document_mime(mime) {
            return Err(UiError::InvalidDocumentMime);
        }
        if !crate::raw::android::valid_document_name(suggested_name) {
            return Err(UiError::InvalidDocumentName);
        }
        self.0.create_document_from_file(source, mime, suggested_name)
    }
    /// Compatibility wrapper for [`Ui::create_document_from_file`]. Returns
    /// `true` only when dispatched; use the new method to inspect failures.
    #[deprecated(note = "use Ui::create_document_from_file and handle its Result<(), UiError>")]
    pub fn export_document(&self, source: &FilePath, mime: &str, suggested_name: &str) -> bool {
        self.create_document_from_file(source, mime, suggested_name).is_ok()
    }
    #[cfg(feature = "vpn")]
    /// Ask Android for VPN consent (`VpnService.prepare`), first asking for
    /// `POST_NOTIFICATIONS` if needed. `Ok(())` means dispatched; even an existing
    /// grant is delivered asynchronously through [`App::vpn_permission`].
    #[doc(alias = "request_vpn")]
    #[doc(alias = "VpnService.prepare")]
    pub fn prepare_vpn(&self) -> Result<(), UiError> {
        self.0.request_vpn()
    }
    #[cfg(feature = "vpn")]
    /// Renamed to [`Ui::prepare_vpn`], which returns the reason.
    #[deprecated(note = "use Ui::prepare_vpn and handle its Result<(), UiError>")]
    pub fn request_vpn(&self) -> bool {
        self.prepare_vpn().is_ok()
    }
    #[cfg(feature = "vpn")]
    /// Start the VPN foreground service. The worker owns the tunnel until it returns.
    /// [`UiError::VpnNotPrepared`] before [`App::vpn_permission`] reported `true`,
    /// [`UiError::InvalidVpnOptions`], [`UiError::ServiceRunning`] or [`UiError::NotResumed`].
    #[doc(alias = "VpnService.Builder")]
    pub fn start_vpn(&self, options: VpnOptions, on_tunnel: Box<dyn FnOnce(Tunnel) + Send>) -> Result<(), UiError> {
        self.0.start_vpn(options, on_tunnel)
    }
    #[cfg(feature = "vpn")]
    pub fn stop_vpn(&self) {
        self.0.stop_vpn()
    }
    /// Installed apps this app can see (`PackageManager.getInstalledApplications`),
    /// user apps first, then by label. Declare `query_all_packages = true` under
    /// `[package.metadata.android]` to see every app. Loads each label on the UI
    /// thread, which takes seconds with hundreds of apps: call once and keep the
    /// list. Empty if the call fails.
    #[doc(alias = "installed_apps")]
    #[doc(alias = "getInstalledApplications")]
    pub fn installed_applications(&self) -> Vec<ApplicationInfo> {
        self.0.installed_apps()
    }
    /// Renamed to [`Ui::installed_applications`].
    #[deprecated(note = "renamed to Ui::installed_applications")]
    pub fn installed_apps(&self) -> Vec<ApplicationInfo> {
        self.installed_applications()
    }
    /// An installed app's icon (`PackageManager.getApplicationIcon`) as a small
    /// [`Bitmap`] for [`Node::image`]. [`Node::app_icon`] shows one without
    /// this call. `None` if the package is not visible to this app or the call fails.
    #[doc(alias = "app_icon")]
    #[doc(alias = "getApplicationIcon")]
    pub fn application_icon(&self, package: &str) -> Option<Bitmap> {
        self.0.app_icon(package)
    }
    /// Renamed to [`Ui::application_icon`].
    #[deprecated(note = "renamed to Ui::application_icon")]
    pub fn app_icon(&self, package: &str) -> Option<Bitmap> {
        self.application_icon(package)
    }
    /// Start a user-visible worker. Declare the matching `foreground_services`
    /// type in the APK and obtain notification and type-specific permissions first.
    /// `Ok(())` means the service was asked to start and the worker will run.
    /// [`UiError::ServiceRunning`], [`UiError::InvalidNotification`] or
    /// [`UiError::NotResumed`] mean it was not.
    #[doc(alias = "start_foreground")]
    #[doc(alias = "startForegroundService")]
    pub fn start_foreground_service(
        &self,
        kind: ServiceType,
        notification: ForegroundNotification,
        worker: impl FnOnce(ForegroundService) + Send + 'static,
    ) -> Result<(), UiError> {
        self.0.start_foreground(kind, notification, Box::new(worker))
    }
    /// Renamed to [`Ui::start_foreground_service`], which returns the reason.
    #[deprecated(note = "use Ui::start_foreground_service and handle its Result<(), UiError>")]
    pub fn start_foreground(
        &self,
        kind: ServiceType,
        notification: ForegroundNotification,
        worker: impl FnOnce(ForegroundService) + Send + 'static,
    ) -> bool {
        self.start_foreground_service(kind, notification, worker).is_ok()
    }
    /// Stop the service started by [`Ui::start_foreground_service`].
    #[doc(alias = "stop_foreground")]
    pub fn stop_foreground_service(&self) {
        self.0.stop_foreground()
    }
    /// Renamed to [`Ui::stop_foreground_service`].
    #[deprecated(note = "renamed to Ui::stop_foreground_service")]
    pub fn stop_foreground(&self) {
        self.stop_foreground_service()
    }
    /// Check whether this app currently holds a permission (`Context.checkSelfPermission`).
    #[doc(alias = "checkSelfPermission")]
    #[doc(alias = "permission_granted")]
    pub fn check_self_permission(&self, name: &str) -> bool {
        self.0.permission_granted(name)
    }
    /// Renamed to [`Ui::check_self_permission`].
    #[deprecated(note = "renamed to Ui::check_self_permission")]
    pub fn permission_granted(&self, name: &str) -> bool {
        self.check_self_permission(name)
    }
    /// Request Android runtime permissions in one system dialog
    /// (`Activity.requestPermissions`). Declare each full name under
    /// `[[package.metadata.android.uses_permission]]` in Cargo.toml and build
    /// with `cargo lutinrs apk`. Check [`Ui::check_self_permission`] first.
    /// `Err` means no request was sent and no callback follows; `Ok(())` means
    /// wait for [`App::request_permissions_result`], not that access was granted.
    /// If every permission is already held, the result still arrives there.
    /// See [`Ui::notify`] for an example.
    #[doc(alias = "requestPermissions")]
    #[doc(alias = "request_permission")]
    pub fn request_permissions(&self, names: &[&str]) -> Result<(), UiError> {
        // Android rejects the same name twice and names that are not dotted
        // identifiers; say so here instead of as a JNI failure.
        if names.is_empty() || names.iter().enumerate().any(|(i, name)| {
            !crate::raw::android::permission_name(name) || names[..i].contains(name)
        }) {
            return Err(UiError::InvalidPermissions);
        }
        self.0.request_permissions(names)
    }
    /// Replaced by [`Ui::request_permissions`], which takes several names and
    /// returns the reason.
    #[deprecated(note = "use Ui::request_permissions with a one-name slice and handle its Result<(), UiError>")]
    pub fn request_permission(&self, name: &str) -> bool {
        self.request_permissions(&[name]).is_ok()
    }
    pub fn microphone_granted(&self) -> bool {
        self.check_self_permission(MICROPHONE)
    }
    /// Request `RECORD_AUDIO`. Does not start capture.
    pub fn request_microphone(&self) -> Result<(), UiError> {
        self.request_permissions(&[MICROPHONE])
    }
    /// Primary shared storage only if Android currently grants all-files management.
    #[doc(alias = "shared_storage")]
    #[doc(alias = "getExternalStorageDirectory")]
    pub fn external_storage_directory(&self) -> Option<std::path::PathBuf> {
        self.0.shared_storage()
    }
    /// Renamed to [`Ui::external_storage_directory`].
    #[deprecated(note = "renamed to Ui::external_storage_directory")]
    pub fn shared_storage(&self) -> Option<std::path::PathBuf> {
        self.external_storage_directory()
    }
    /// Open the app-specific Settings page where the user allows all-files
    /// access. This does NOT grant it and has no callback: check
    /// [`Ui::external_storage_directory`] in [`App::resume`].
    #[doc(alias = "request_shared_storage")]
    #[doc(alias = "MANAGE_EXTERNAL_STORAGE")]
    pub fn request_manage_external_storage(&self) -> Result<(), UiError> {
        self.0.request_shared_storage()
    }
    /// Renamed to [`Ui::request_manage_external_storage`], which returns the reason.
    #[deprecated(note = "use Ui::request_manage_external_storage and handle its Result<(), UiError>")]
    pub fn request_shared_storage(&self) -> bool {
        self.request_manage_external_storage().is_ok()
    }
    /// Open a shared file in another app's viewer (`ACTION_VIEW`), read-only.
    /// Requires `MANAGE_EXTERNAL_STORAGE` declared and granted, and a
    /// regular file under [`Ui::external_storage_directory`]. Build with `cargo lutinrs apk`.
    /// `Ok(())` means launched; there is no result callback.
    /// [`UiError::PermissionRequired`] without the grant, [`UiError::FileNotViewable`]
    /// for another path, [`UiError::ActivityNotFound`] if no app views this type.
    /// To let the user choose a file for this app instead, use [`Ui::open_document`].
    #[doc(alias = "ACTION_VIEW")]
    #[doc(alias = "open_shared_file")]
    pub fn view_file(&self, path: &FilePath) -> Result<(), UiError> {
        self.0.open_shared_file(path)
    }
    /// Renamed to [`Ui::view_file`], which returns the reason.
    #[deprecated(note = "use Ui::view_file and handle its Result<(), UiError>")]
    pub fn open_shared_file(&self, path: &FilePath) -> bool {
        self.view_file(path).is_ok()
    }
    /// Open the system Photo Picker for one image or video.
    ///
    /// Uses `MediaStore.ACTION_PICK_IMAGES`. No media or storage permissions,
    /// Cargo features or manifest changes are needed. Build with `cargo lutinrs apk`.
    /// Call from a foreground [`App`] callback. `Ok(())` means dispatched;
    /// [`App::document`] receives [`DocumentEvent::Opened`], [`DocumentEvent::Canceled`]
    /// or [`DocumentEvent::Failed`]. The file can be a pipe: use
    /// [`crate::native::DocumentImport`] on a worker before seeking or decoding.
    /// For a file browser instead of a gallery use [`Self::open_document`].
    ///
    /// ```no_run
    /// use lutin_android_bridge::ui::{App, DocumentEvent, Id, Node, Ui, Update, VisualMediaType};
    /// #[derive(Default)]
    /// struct Gallery(String);
    /// impl App for Gallery {
    ///     fn view(&self) -> Node {
    ///         Node::column(vec![Node::button(Id::new("video"), "Pick video"), Node::text(&self.0)])
    ///     }
    ///     fn clicked(&mut self, _: Id, ui: &Ui<'_>) -> Update {
    ///         if let Err(e) = ui.pick_images(VisualMediaType::VideoOnly) { self.0 = e.to_string(); }
    ///         Update::Rebuild
    ///     }
    ///     fn document(&mut self, event: DocumentEvent, _: &Ui<'_>) -> Update {
    ///         if let DocumentEvent::Opened { name, .. } = event { self.0 = name.unwrap_or_default(); }
    ///         Update::Rebuild
    ///     }
    /// }
    /// lutin_android_bridge::ui_app!(Gallery);
    /// ```
    #[doc(alias = "ACTION_PICK_IMAGES")]
    #[doc(alias = "PickVisualMedia")]
    #[doc(alias = "gallery")]
    pub fn pick_images(&self, media: VisualMediaType) -> Result<(), UiError> {
        self.0.pick_images(media)
    }
    /// Pick multiple photos or videos in selection order.
    ///
    /// Build with `cargo lutinrs apk`; no storage permission or Cargo feature
    /// is required. `max_items` must be 2 through `MediaStore.getPickImagesMaxLimit()`,
    /// the device's own limit, read from Android when the call is made.
    /// Otherwise nothing opens and [`UiError::InvalidMediaLimit`] reports that
    /// maximum; no [`App::media_picked`] follows. For a single
    /// slot call [`Self::pick_images`] instead. `Ok(())` means launched. The
    /// result arrives in [`App::media_picked`], including cancellation and a
    /// one-item selection. Duplicate URIs retain their first position.
    ///
    /// ```no_run
    /// use lutin_android_bridge::{task::Task, ui::{PickedMedia, Ui, UiError, VisualMediaType}};
    /// use std::io;
    /// fn choose(ui: &Ui<'_>) -> Result<(), UiError> {
    ///     ui.pick_multiple_images(VisualMediaType::VideoOnly, 8)
    /// }
    /// // In App::media_picked, pass MediaPickerEvent::Selected(items) here.
    /// // Keep the returned Task in app state until App::wake takes its result.
    /// fn names(ui: &Ui<'_>, items: Vec<PickedMedia>) -> io::Result<Task<io::Result<Vec<Option<String>>>, ()>> {
    ///     Task::spawn(ui.waker(), move |_| {
    ///         items.into_iter().map(|item| item.open().map(|(_, name)| name)).collect()
    ///     })
    /// }
    /// ```
    #[doc(alias = "PickMultipleVisualMedia")]
    #[doc(alias = "EXTRA_PICK_IMAGES_MAX")]
    #[doc(alias = "EXTRA_PICK_IMAGES_IN_ORDER")]
    #[doc(alias = "multi-select")]
    pub fn pick_multiple_images(&self, media: VisualMediaType, max_items: u32) -> Result<(), UiError> {
        self.0.pick_multiple_images(media, max_items)
    }
    pub fn files_dir(&self) -> &FilePath {
        self.0.files_dir()
    }
    /// Read the live text of a mounted editor, button or label by ID.
    /// An empty editor returns `Some(String::new())`. `None` means the view
    /// is missing or could not be read. See [`Node::edit`] and [`Self::set_text`].
    ///
    /// ```no_run
    /// use lutin_android_bridge::ui::{Id, Node, Ui};
    /// const TITLE: Id = Id::new("title");
    /// fn field() -> Node { Node::edit(TITLE, "", "Project title") }
    /// // In the Save button callback, before leaving this screen:
    /// fn title(ui: &Ui<'_>) -> Option<String> { ui.read(TITLE) }
    /// ```
    pub fn read(&self, id: impl Into<i32>) -> Option<String> {
        self.0.read(id.into())
    }
    /// Set the text of one mounted text, button or editor without a rebuild. On an
    /// editor this replaces what the user typed, which an unchanged [`Node::edit`]
    /// description does not.
    pub fn set_text(&self, id: impl Into<i32>, text: &str) {
        self.0.set_text(id.into(), text)
    }
    /// Replace the picture of one mounted [`Node::image`] without rebuilding the screen.
    /// No permission required.
    ///
    /// Keep the new [`Bitmap`] in your state, pass a cheap clone here and return
    /// [`Update::None`]. The next [`Update::Rebuild`] uses [`App::view`] again.
    /// Each new picture is copied into a fresh Android bitmap on the UI thread.
    ///
    /// Use a unique positive ID. Missing IDs, app icons and other non-image nodes
    /// are ignored. For recycled list rows, update the model and call [`Ui::list_changed`].
    #[doc(alias = "preview frame")]
    #[doc(alias = "refresh image")]
    pub fn set_image(&self, id: impl Into<i32>, picture: Bitmap) {
        self.0.set_image(id.into(), picture)
    }
    /// Replace the drawing of one mounted [`Node::canvas`] and request a redraw.
    /// Return [`Update::None`] to leave the view tree, scroll offsets and input intact.
    /// Android calls the latest closure on the UI thread with the actual size in dp
    /// (see [`Canvas::size`]), including after a resize. A later [`Update::Rebuild`]
    /// uses the drawing declared by [`App::view`] again, even with the same revision.
    ///
    /// Use a unique positive ID. Missing IDs, icons and other non-canvas nodes are
    /// ignored. For recycled list rows, update the model and call [`Ui::list_changed`].
    pub fn set_canvas(&self, id: impl Into<i32>, draw: impl Fn(&mut Canvas) + 'static) {
        self.0.set_canvas(id.into(), vector::Drawing::Dynamic(std::rc::Rc::new(draw), None))
    }
    /// Request that Android hide the soft keyboard without clearing focus or input.
    pub fn hide_keyboard(&self) {
        self.0.hide_keyboard()
    }
    /// A page with a root `key` keeps its scroll positions, and the text of
    /// editors without `on_edit`, when another page replaces it and gets them
    /// back when it returns (the last 16 pages; give scrolls and lists an ID).
    /// Call this before leaving a page that should start fresh next time.
    pub fn forget_page(&self, key:impl ToString) { self.0.forget_page(&key.to_string()); }
    /// Publish a new row count or invalidate visible rows without replacing the list.
    pub fn list_changed(&self, id: impl Into<i32>, count: u32) {
        self.0.list_changed(id.into(), count)
    }
    pub fn list_scroll_to(&self, id: impl Into<i32>, index: u32) {
        self.0.list_scroll_to(id.into(), index)
    }
    pub fn list_at_end(&self, id: impl Into<i32>) -> bool {
        self.0.list_at_end(id.into())
    }
    pub fn list_first(&self, id: impl Into<i32>) -> u32 {
        self.0.list_first(id.into())
    }
    /// Width available to the page, without system bars and cutouts.
    #[doc(alias = "width_dp")]
    #[doc(alias = "screenWidthDp")]
    pub fn screen_width_dp(&self) -> u32 {
        self.0.width_dp()
    }
    /// Renamed to [`Ui::screen_width_dp`].
    #[deprecated(note = "renamed to Ui::screen_width_dp")]
    pub fn width_dp(&self) -> u32 {
        self.screen_width_dp()
    }
    /// Whether the dark theme is on (`Configuration.isNightModeActive`). Check it
    /// again in [`App::configuration_changed`]. False if it cannot be read.
    #[doc(alias = "dark_mode")]
    #[doc(alias = "isNightModeActive")]
    pub fn is_night_mode_active(&self) -> bool {
        self.0.dark_mode()
    }
    /// Renamed to [`Ui::is_night_mode_active`].
    #[deprecated(note = "renamed to Ui::is_night_mode_active")]
    pub fn dark_mode(&self) -> bool {
        self.is_night_mode_active()
    }
    /// A handle any thread can use to schedule `App::wake`. See `task::Task`.
    pub fn waker(&self) -> crate::task::Waker {
        self.0.waker()
    }
    pub fn toast(&self, text: &str) {
        self.0.toast(text)
    }
    /// Write plain text to the clipboard (`ClipboardManager.setPrimaryClip`).
    /// `Ok(())` means Android's write call returned without an error. This never
    /// reads the clipboard to verify its contents or their availability later.
    /// Read it back with [`Ui::primary_clip_text`].
    ///
    /// [`UiError::WrongThread`] off the main thread, [`UiError::Jni`] when the
    /// write fails, [`UiError::DeviceUnsupported`] outside Android. Errors do
    /// not include the supplied text.
    ///
    /// ```
    /// # use lutin_android_bridge::ui::Ui;
    /// fn copy_link(ui: &Ui, link: &str) {
    ///     if let Err(error) = ui.set_primary_clip(link) { ui.toast(&error.to_string()); }
    /// }
    /// ```
    #[doc(alias = "copy")]
    #[doc(alias = "try_copy")]
    #[doc(alias = "setPrimaryClip")]
    pub fn set_primary_clip(&self, text: &str) -> Result<(), UiError> {
        self.0.set_primary_clip(text)
    }
    /// Renamed to [`Ui::set_primary_clip`], which reports failures.
    #[deprecated(note = "renamed to Ui::set_primary_clip, which returns Result<(), UiError>")]
    pub fn copy(&self, text: &str) {
        let _ = self.set_primary_clip(text);
    }
    /// Renamed to [`Ui::set_primary_clip`], which returns [`UiError`].
    #[deprecated(note = "renamed to Ui::set_primary_clip, which returns Result<(), UiError>")]
    pub fn try_copy(&self, text: &str) -> Result<(), String> {
        self.set_primary_clip(text).map_err(|e| e.to_string())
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
    Image(Bitmap),
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    AppIcon(String),
    #[cfg_attr(not(target_os="android"), allow(dead_code))]
    Canvas(vector::Drawing),
    #[cfg_attr(not(target_os="android"), allow(dead_code))]
    Switch(bool),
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
    pub(crate) row_action: i32,
    pub(crate) key: Option<String>,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) weight: f32,
    pub(crate) padding: Edges,
    pub(crate) margin: Edges,
    pub(crate) background: Option<u32>,
    pub(crate) radius: f32,
    pub(crate) color: u32,
    pub(crate) size: f32,
    pub(crate) align: Align,
    pub(crate) font_weight: FontWeight,
    pub(crate) tabular: bool,
    pub(crate) line_height: Option<f32>,
    pub(crate) spans: Vec<Span>,
    pub(crate) shadow: f32,
    pub(crate) ripple: Option<u32>,
    pub(crate) bars: Option<SystemBars>,
    pub(crate) hide_ime: bool,
    pub(crate) list_divider: Option<(u32,i32,i32)>,
    pub(crate) mono: bool,
    pub(crate) multiline: bool,
    pub(crate) input_type: InputType,
    pub(crate) search_action: i32,
    pub(crate) lines: i32,
    pub(crate) enabled: bool,
    pub(crate) draggable: bool,
    pub(crate) pointer: bool,
    pub(crate) touch_target: bool,
    pub(crate) description: String,
    pub(crate) long_click: bool,
    pub(crate) on_edit: bool,
    pub(crate) selected: bool,
    pub(crate) segment: Option<usize>,
}
impl Node {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            children: Vec::new(),
            text: String::new(),
            hint: String::new(),
            id: 0,
            row_action: 0,
            key: None,
            width: -1,
            height: -2,
            weight: 0.,
            padding: Edges::symmetric(0, 0),
            margin: Edges::symmetric(0, 0),
            background: None,
            radius: 0.,
            color: 0xff1c293d,
            size: 16.,
            align: Align::Left,
            font_weight: FontWeight::Regular,
            tabular: false,
            line_height: None,
            spans: Vec::new(),
            shadow: 0.,
            ripple: None,
            bars: None,
            hide_ime: false,
            list_divider: None,
            mono: false,
            multiline: false,
            input_type: InputType::Text,
            search_action: 0,
            lines: 0,
            enabled: true,
            draggable: false,
            pointer:false,
            touch_target:false,
            description:String::new(),
            long_click:false,
            on_edit:false,
            selected:false,
            segment:None,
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
    pub fn list(id: impl Into<i32>, count: u32, row_height_dp: i32) -> Self {
        Self::new(Kind::List { count, row_dp: row_height_dp.max(1), first: 0, fast: false }).id(id)
    }
    /// Give a text, row, column or button inside [`App::row`] its own tap action.
    /// Tapping it calls [`App::row_click`] with `(action, current_row_index, ui)`
    /// instead of the regular row tap or [`App::clicked`]. The rest of the row is
    /// unaffected. Outside a list row this setting is ignored.
    ///
    /// Reuse the same positive action ID in every row, distinct from the list ID.
    /// For example, use `Node::text(value).row_action(CELL.at(column))` for a
    /// table, not a new ID for every record. The action replaces any view ID on
    /// this child; refresh the row with [`Ui::list_changed`], not `set_text`.
    pub fn row_action(mut self, action: impl Into<i32>) -> Self {
        if matches!(self.kind, Kind::Text | Kind::Row | Kind::Column | Kind::Button) {
            self.row_action = action.into().max(0);
        }
        self
    }
    /// A draggable thumb while scrolling a list several screens long.
    pub fn fast_scroll(mut self) -> Self {
        if let Kind::List { fast, .. } = &mut self.kind { *fast = true; }
        self
    }
    /// First visible row on construction, ahead of a remembered position.
    /// Use `Ui::list_scroll_to` for an existing list.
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
    /// A button. Pass an [`Id`] for [`App::clicked`] or a positive integer for [`App::click`].
    pub fn button(id: impl Into<i32>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            align: Align::Center,
            padding: Edges::symmetric(8, 8),
            background: Some(0xffe3ecf7),
            radius: 12.,
            ..Self::new(Kind::Button)
        }
    }
    /// A text field. Read what the user typed with [`Ui::read`].
    ///
    /// A rebuild replaces the typed text only when `text` differs from the previous
    /// description, so a draft survives redraws. To clear or reset a field whose
    /// described text stays the same, call [`Ui::set_text`] or change its `key`.
    pub fn edit(id: impl Into<i32>, text: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            hint: hint.into(),
            padding: Edges::symmetric(8, 10),
            ..Self::new(Kind::Edit)
        }
    }
    /// Choose the keyboard for an editor without replacing its draft. Ignored on
    /// other nodes. Defaults to [`InputType::Text`].
    ///
    /// For a URL next to a submit button in a row, use
    /// `Node::edit(1, "", "URL").input_type(InputType::Uri).width(0).weight(1.).search_action(2)`
    /// and `Node::button(2, "Go").width(-2)`. The URL scrolls horizontally in the
    /// remaining space. Search and the button both call [`App::click`] with ID 2.
    pub fn input_type(mut self, input_type: InputType) -> Self {
        if matches!(self.kind, Kind::Edit) {
            self.input_type = input_type;
        }
        self
    }
    /// On a single-line editor, send Search or Enter to the same callback as
    /// a button: [`App::clicked`] for an [`Id`], [`App::click`] for a plain integer.
    /// Use [`Ui::hide_keyboard`] after a successful submit.
    pub fn search_action(mut self, button_id: impl Into<i32>) -> Self {
        if matches!(self.kind, Kind::Edit) && !self.multiline {
            self.search_action = button_id.into().max(0);
        }
        self
    }
    /// A centered, aspect-preserving image. Give the view a finite area.
    /// Assign an ID to replace the picture in place with [`Ui::set_image`].
    pub fn image(picture: Bitmap) -> Self {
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
    pub fn id(mut self, v: impl Into<i32>) -> Self {
        self.id = v.into();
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
        self.padding = Edges::symmetric(x, y);
        self
    }
    pub fn margin(mut self, x: i32, y: i32) -> Self {
        self.margin = Edges::symmetric(x, y);
        self
    }
    pub fn background(mut self, argb: u32) -> Self {
        self.background = Some(argb);
        self.style_segments();
        self
    }
    pub fn radius(mut self, v: f32) -> Self {
        self.radius = v;
        self
    }
    pub fn color(mut self, argb: u32) -> Self {
        self.color = argb;
        self.style_segments();
        self
    }
    pub fn size(mut self, sp: f32) -> Self {
        self.size = sp;
        self
    }
    pub fn bold(self) -> Self { self.font_weight(FontWeight::Bold) }
    pub fn font_weight(mut self, weight: FontWeight) -> Self { self.font_weight = weight; self }
    /// Request tabular digits without changing the surrounding typeface.
    pub fn tabular_digits(mut self) -> Self { self.tabular = true; self }
    /// Baseline step in sp for multiline text, not an extra margin.
    pub fn line_height(mut self, sp: f32) -> Self { self.line_height = Some(sp.max(1.)); self }
    pub fn rich(spans: impl IntoIterator<Item = Span>) -> Self {
        let spans: Vec<_> = spans.into_iter().collect();
        let text = flatten_rich_spans(&spans);
        Self { spans, ..Self::text(text) }
    }
    pub fn padding_edges(mut self, edges: Edges) -> Self { self.padding = edges; self }
    pub fn margin_edges(mut self, edges: Edges) -> Self { self.margin = edges; self }
    /// Elevation on light surfaces, subdued on dark surfaces. Leave space around the node.
    pub fn shadow(mut self, dp: f32) -> Self { self.shadow = dp.max(0.); self }
    /// ARGB press feedback clipped to the node radius.
    pub fn ripple(mut self, argb: u32) -> Self { self.ripple = Some(argb); self }
    /// A line one physical pixel thick, like `list_divider`.
    pub fn divider(argb: u32) -> Self { Self::space().height(Self::HAIRLINE).background(argb) }
    pub(crate) const HAIRLINE: i32 = i32::MIN;
    /// Add an inset, one-physical-pixel separator to a list.
    pub fn list_divider(mut self, argb: u32, left_dp: i32, right_dp: i32) -> Self {
        self.list_divider = Some((argb,left_dp.max(0),right_dp.max(0))); self
    }
    /// Set on the root to paint both system bars. Insets remain automatic.
    pub fn system_bars(mut self, bars: SystemBars) -> Self { self.bars = Some(bars); self }
    /// Hide this subtree (e.g. bottom navigation) while the soft keyboard is visible.
    pub fn hide_on_keyboard(mut self) -> Self { self.hide_ime = true; self }

    /// Traverse the model once, resolving a native view only when a hidden
    /// node (or its descendant) actually needs that view. Each ancestor is
    /// retained for the rest of its branch, so sibling targets reuse it.
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn visit_keyboard_hidden<V, E>(
        &self,
        resolve: &mut dyn FnMut() -> std::result::Result<V, E>,
        child: &impl Fn(&V, usize) -> std::result::Result<V, E>,
        update: &impl Fn(&V) -> std::result::Result<(), E>,
    ) -> std::result::Result<(), E> {
        fn resolved<'a, V, E>(
            view: &'a mut Option<V>,
            resolve: &mut dyn FnMut() -> std::result::Result<V, E>,
        ) -> std::result::Result<&'a V, E> {
            if view.is_none() {
                *view = Some(resolve()?);
            }
            Ok(view.as_ref().expect("resolved view"))
        }

        let mut view = None;
        if self.hide_ime {
            update(resolved(&mut view, resolve)?)?;
        }
        for (index, node) in self.children.iter().enumerate() {
            if node.hide_ime || !node.children.is_empty() {
                // The resolver is only invoked when this branch contains
                // a target. It may resolve shared ancestor handles first.
                let mut resolve_child = || child(resolved(&mut view, resolve)?, index);
                node.visit_keyboard_hidden(&mut resolve_child, child, update)?;
            }
        }
        Ok(())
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
    /// Subscribe this editor to `App::edited`. Programmatic writes are silent.
    pub fn on_edit(mut self)->Self { self.on_edit=true; self }
    pub fn on_edited(self)->Self { self.on_edit() }
    pub fn on_long_click(mut self)->Self { self.long_click=true; self }
    pub fn description(mut self,text:impl Into<String>)->Self {self.description=text.into();self}
    /// Reserve at least 48dp in each dimension. A weighted parent must have
    /// enough room for the requested targets.
    pub fn touch_target(mut self)->Self {self.touch_target=true;self}
    /// Change the state in [`App::clicked`] (or [`App::click`] for a plain integer),
    /// then return [`Update::Rebuild`].
    pub fn switch(id:impl Into<i32>, checked:bool)->Self {
        Self::new(Kind::Switch(checked)).id(id).width(56).height(48).color(0xff2968bb).background(0xff888888)
    }
    /// The first label uses `first_id`, then consecutive integers or `Id::at`
    /// indices. `color` is the selected background; `background` the track.
    pub fn segments(first_id:impl Into<i32>, labels:impl IntoIterator<Item=impl Into<String>>, selected:usize)->Self {
        let first=first_id.into();
        let named=Id::from_raw(first);
        let children=labels.into_iter().enumerate().map(|(i,label)| {
            let id=if let Some(name)=named {name.at(name.index.checked_add(i as u32).expect("segment index overflow")).raw()} else {first.checked_add(i as i32).expect("segment id overflow")};
            let mut b=Self::button(id,label).width(0).weight(1.).lines(1).padding(4,4).radius(10.);
            b.selected=i==selected;b
        }).collect();
        let mut n=Self::row(children).radius(10.);n.segment=Some(selected);n.background(0xffeeeeee).color(0xff2968bb)
    }
    fn style_segments(&mut self){
        if let Some(selected)=self.segment {
            for (i,b) in self.children.iter_mut().enumerate(){
                let bg=if i==selected{self.color}else{self.background.unwrap_or(0)};
                b.background=Some(if i==selected{bg}else{0});
                b.color=if SystemBars::new(bg).dark_icons{0xff191919}else{0xfff7f7f7};
            }
        }
    }
    pub fn enabled(mut self, v: bool) -> Self {
        if self.segment.is_some(){for child in &mut self.children {child.enabled=v;}}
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

#[cfg(test)]
#[test]
fn rich_flattening_preserves_span_order_styles_and_utf8_bytes() {
    let strings=["", "ascii", "中文", "é", "😀", "a\0b", "𐐀字"];
    for count in [0,1,4,7,8,16,100,255,256,257,1000] {
        let spans:Vec<_>=(0..count).map(|i| {
            let text=strings[i%strings.len()].repeat(i%11);
            let span=Span::new(text).color(i as u32).background(!(i as u32));
            if i%2==0 { span.bold() } else { span }
        }).collect();
        let expected=spans.iter().map(|s|s.text.as_str()).collect::<String>();
        let node=Node::rich(spans.clone());
        assert_eq!(node.text,expected);
        assert_eq!(node.spans,spans);
        assert_eq!(flatten_rich_spans(&spans).as_bytes(),expected.as_bytes());
    }
    let empty:Vec<_>=(0..100).map(|_|Span::new("")).collect();
    assert_eq!(flatten_rich_spans(&empty),"");
}
#[cfg(test)]
#[test]
fn keyboard_hidden_views_are_resolved_once_and_only_along_needed_paths() {
    use std::cell::RefCell;

    fn tree(depth: usize, next: &mut i32, hidden: &impl Fn(i32) -> bool) -> Node {
        let id = *next;
        *next += 1;
        let node = if depth == 0 { Node::space() } else {
            Node::column((0..4).map(|_| tree(depth - 1, next, hidden)).collect())
        }.id(id);
        if hidden(id) { node.hide_on_keyboard() } else { node }
    }
    fn old_walk(node: &Node, path: &mut Vec<usize>, reads: &mut Vec<Vec<usize>>, hides: &mut Vec<Vec<usize>>) {
        reads.push(path.clone());
        if node.hide_ime { hides.push(path.clone()); }
        for (i, child) in node.children.iter().enumerate() {
            if child.hide_ime || !child.children.is_empty() {
                path.push(i);
                old_walk(child, path, reads, hides);
                path.pop();
            }
        }
    }
    for (depth, count) in [(0, 1), (1, 5), (5, 1365)] {
        for mode in 0..6 {
            let node = tree(depth, &mut 1, &|id| match mode {
                0 => false, 1 => id == 1, 2 => id == 2,
                3 => id == count, 4 => id % 17 == 0, _ => true,
            });
            let (mut old_reads, mut old_hides) = (Vec::new(), Vec::new());
            old_walk(&node, &mut Vec::new(), &mut old_reads, &mut old_hides);
            let (reads, hides) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
            node.visit_keyboard_hidden(
                &mut || { reads.borrow_mut().push(Vec::new()); Ok::<_, ()>(Vec::new()) },
                &|parent: &Vec<usize>, index| {
                    let mut path = parent.clone(); path.push(index);
                    reads.borrow_mut().push(path.clone()); Ok(path)
                },
                &|view| { hides.borrow_mut().push(view.clone()); Ok(()) },
            ).unwrap();
            let reads = reads.into_inner();
            assert_eq!(old_hides, hides.into_inner());
            // Only prefixes of actual target paths are needed, in the
            // original traversal order, with no duplicate child lookups.
            let needed: Vec<_> = old_reads.iter().filter(|p| old_hides.iter().any(|h| h.starts_with(p))).cloned().collect();
            assert_eq!(reads, needed);
            if depth == 5 && mode == 0 {
                assert_eq!(old_reads.len(), 341);
                assert!(reads.is_empty());
            }
        }
    }
    // A failure to resolve an unrelated branch must not affect the
    // hidden node. A failure on the actual target still propagates.
    let node = Node::column(vec![Node::column(vec![Node::space()]), Node::text("nav").hide_on_keyboard()]);
    let resolves = RefCell::new(Vec::new());
    let result = node.visit_keyboard_hidden(
        &mut || Ok::<_, ()>(0),
        &|_, i| { resolves.borrow_mut().push(i); if i == 0 { Err(()) } else { Ok(i) } },
        &|_| Ok(()),
    );
    assert_eq!(result, Ok(()));
    assert_eq!(resolves.into_inner(), [1]);
    assert_eq!(node.visit_keyboard_hidden(&mut || Ok::<_, ()>(0), &|_, _| Err(()), &|_| Ok(())), Err(()));
}

#[cfg(test)]
#[test]
fn lazy_keyboard_view_handles_drop_on_update_failure() {
    use std::cell::Cell;
    struct Handle<'a>(&'a Cell<usize>);
    impl Drop for Handle<'_> {
        fn drop(&mut self) { self.0.set(self.0.get() + 1); }
    }
    let node = Node::column(vec![
        Node::column(vec![Node::text("one").hide_on_keyboard(), Node::text("two").hide_on_keyboard()]),
        Node::text("three").hide_on_keyboard(),
    ]);
    let (created, dropped, updates) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let make = || { created.set(created.get() + 1); Ok::<_, ()>(Handle(&dropped)) };
    let result = node.visit_keyboard_hidden(
        &mut || make(),
        &|_: &Handle<'_>, _| make(),
        &|_| {
            updates.set(updates.get() + 1);
            if updates.get() == 2 { Err(()) } else { Ok(()) }
        },
    );
    assert_eq!(result, Err(()));
    assert_eq!(updates.get(), 2);
    assert_eq!(created.get(), 4); // root, their shared parent, two targets
    assert_eq!(dropped.get(), created.get());
}
