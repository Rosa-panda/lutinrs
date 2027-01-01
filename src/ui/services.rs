//! Everyday Android services on `Ui`, plus the way out to the rest of `raw`.
use super::Ui;
use crate::raw::{
    android::{
        AppInfo, HapticFeedback, MainThread, NotificationImportance, NotificationUpdateAlert,
        ReportedChannelImportance, SharedPreferences, TextNotification, TextNotificationPresentation,
    },
    Env, Error,
};
use std::{ffi::c_void, num::NonZeroI32, ptr::NonNull, sync::Arc};

const STORE: &str = "ui";
/// Channel id kept for the name "messages" (any case), so apps that already
/// posted under it keep the channel and user settings they had.
const DEFAULT_CHANNEL: &str = "messages";

/// The Android channel id for a channel name: the name itself, so different
/// names are separate channels the user can switch off one by one.
fn channel_id(name: &str) -> &str {
    if name.eq_ignore_ascii_case(DEFAULT_CHANNEL) { DEFAULT_CHANNEL } else { name }
}

/// Before channels were per name, every name posted to "messages". A user who
/// switched that channel off keeps it off for names that have no channel of
/// their own yet: nothing is created or posted for them until the user turns
/// "messages" back on. A channel that already exists follows its own setting.
fn inherits_block(own: Option<ReportedChannelImportance>, legacy: Option<ReportedChannelImportance>) -> bool {
    own.is_none() && legacy == Some(ReportedChannelImportance::None)
}

/// One PendingIntent request code per notification id. Android treats
/// (request code, Intent) as the token's identity, and every notification
/// here opens the same Activity, so a shared code would make all of them
/// share one one-shot token. Ids 0 and `i32::MIN` share a code because
/// request codes here must be non-zero.
fn tap_request_code(id: i32) -> NonZeroI32 {
    NonZeroI32::new(id).unwrap_or(NonZeroI32::MIN)
}

pub(crate) trait Post: Send + Sync {
    fn notify(&self, id: i32, channel: &str, title: &str, text: &str) -> Result<(), super::UiError>;
    fn cancel(&self, id: i32) -> Result<(), super::UiError>;
}
/// Posts and cancels notifications from any thread, from
/// [`Ui::notification_manager`]. It outlives the Activity. Both operations
/// return an error if the Android application context was unavailable.
/// `Clone` (a shared handle), `Send` and `Sync`: clone it into workers.
#[doc(alias = "Notifier")]
#[derive(Clone)]
pub struct NotificationManager(pub(crate) Result<Arc<dyn Post>, super::UiError>);
impl Default for NotificationManager {
    fn default() -> Self {
        Self(Err(super::UiError::DeviceUnsupported { requires: "an Android app" }))
    }
}
/// Renamed to [`NotificationManager`].
#[deprecated(note = "renamed to ui::NotificationManager")]
pub type Notifier = NotificationManager;
impl NotificationManager {
    /// Same as [`Ui::notify`].
    pub fn notify(&self, id: i32, channel: &str, title: &str, text: &str) -> Result<(), super::UiError> {
        self.0.as_ref().map_err(Clone::clone)?.notify(id, channel, title, text)
    }
    /// Remove this app's notification with the same ID as [`Self::notify`].
    /// `Ok(())` means Android accepted the request, even if that notification
    /// was already dismissed or never posted.
    #[doc(alias = "cancel_notification")]
    pub fn cancel(&self, id: i32) -> Result<(), super::UiError> {
        self.0.as_ref().map_err(Clone::clone)?.cancel(id)
    }
}
/// # Safety
/// `context` is a live Context of this app.
pub(crate) unsafe fn post(
    env: &Env<'_>,
    main: &MainThread<'_, '_>,
    context: NonNull<c_void>,
    id: i32,
    channel: &str,
    title: &str,
    text: &str,
) -> Result<(), super::UiError> {
    use super::UiError;
    if channel.is_empty() || channel.contains('\0') {
        return Err(UiError::InvalidChannel);
    }
    // SAFETY: caller supplies the Context; the class is this library's Activity.
    let posted = unsafe {
        let channel_id = channel_id(channel);
        (|| -> Result<Result<(), UiError>, Error> {
            let own = main.app_notification_channel_policy(context, channel_id)?.channel_importance;
            if own == Some(ReportedChannelImportance::None) {
                // Android would accept the post and show nothing.
                return Ok(Err(UiError::ChannelOff { channel: channel.into() }));
            }
            if channel_id != DEFAULT_CHANNEL && own.is_none() {
                let legacy = main.app_notification_channel_policy(context, DEFAULT_CHANNEL)?.channel_importance;
                if inherits_block(own, legacy) {
                    return Ok(Err(UiError::ChannelOff { channel: DEFAULT_CHANNEL.into() }));
                }
            }
            main.ensure_notification_channel(context, channel_id, channel, NotificationImportance::Default)?;
            let mut open = env.app_intent(context, "dev.lutinrs.ui.ResultActivity")?;
            open.reuse_activity()?;
            let note = TextNotification {
                id,
                channel_id,
                small_icon: env
                    .find_class(c"android/R$drawable")?
                    .static_int(c"stat_notify_chat")?,
                title,
                text,
            };
            let shown = main.post_text_notification_with_activity_tap_and_presentation(
                context,
                note,
                tap_request_code(id),
                &open,
                TextNotificationPresentation::new(NotificationUpdateAlert::OnlyAlertOnce, Some(text)),
            )?;
            Ok(if shown { Ok(()) } else { Err(UiError::NotificationsOff) })
        })()
    };
    posted.unwrap_or_else(|e| Err(UiError::from_android(env, e)))
}

impl Ui<'_> {
    /// The JNI environment and the current Activity, for anything in
    /// `raw::android` that has no method here. Both are only valid inside this
    /// callback; the Activity is also the Context those calls ask for.
    /// `None` outside Android.
    /// ```
    /// # use lutin_android_bridge::ui::Ui;
    /// fn package(ui: &Ui) -> Option<String> {
    ///     let (env, activity) = ui.android()?;
    ///     // SAFETY: `Ui` guarantees a live Activity on the main thread.
    ///     unsafe { env.app_info(activity) }.ok().map(|info| info.package_name)
    /// }
    /// ```
    pub fn android(&self) -> Option<(&Env<'_>, NonNull<c_void>)> {
        self.0.android()
    }
    fn service<T>(
        &self,
        run: impl FnOnce(&Env<'_>, &MainThread<'_, '_>, NonNull<c_void>) -> Result<T, Error>,
    ) -> Option<T> {
        let (env, activity) = self.android()?;
        let result = match env.android_main_thread() {
            Ok(Some(main)) => run(env, &main, activity),
            Ok(None) => return None,
            Err(e) => Err(e),
        };
        result.map_err(|e| self.0.report(&e)).ok()
    }
    /// As [`Self::service`], with the reason on failure.
    fn try_service<T>(
        &self,
        run: impl FnOnce(&Env<'_>, &MainThread<'_, '_>, NonNull<c_void>) -> Result<T, Error>,
    ) -> Result<T, super::UiError> {
        use super::UiError;
        let (env, activity) = self.android().ok_or(UiError::DeviceUnsupported { requires: "an Android Activity" })?;
        let main = env
            .android_main_thread()
            .map_err(|e| UiError::from_android(env, e))?
            .ok_or(UiError::WrongThread)?;
        run(env, &main, activity).map_err(|e| UiError::from_android(env, e))
    }
    /// Open the system share sheet with this text. `Ok(())` means it was opened,
    /// not that the user sent anything. Save files with [`Ui::create_document_from_file`].
    #[doc(alias = "share_text")]
    #[doc(alias = "ACTION_SEND")]
    pub fn send_text(&self, text: &str) -> Result<(), super::UiError> {
        // SAFETY: `try_service` supplies the live Activity on the main thread.
        self.try_service(|_, main, activity| unsafe { main.show_text_sharesheet(activity, text) })
    }
    /// Renamed to [`Ui::send_text`], which returns the reason.
    #[deprecated(note = "use Ui::send_text and handle its Result<(), UiError>")]
    pub fn share_text(&self, text: &str) -> bool {
        self.send_text(text).is_ok()
    }
    /// The text on the clipboard, for a paste button. Android shows the user
    /// that it was read. `None` if it is empty or not plain text.
    #[doc(alias = "paste")]
    #[doc(alias = "getPrimaryClip")]
    pub fn primary_clip_text(&self) -> Option<String> {
        // SAFETY: as above.
        self.service(|_, main, activity| unsafe { main.paste_plain_text(activity) })?
    }
    /// Renamed to [`Ui::primary_clip_text`].
    #[deprecated(note = "renamed to Ui::primary_clip_text")]
    pub fn paste(&self) -> Option<String> {
        self.primary_clip_text()
    }
    /// This app's own settings file, private to the app and kept until it is
    /// uninstalled. Read with `string`, `int`, `long`, `float`, `boolean` or
    /// `contains`; write with `edit()`, then `put_string`, `put_int`, `remove`
    /// and so on, then `apply()` (written in the background) or `commit()`.
    /// Those calls return [`raw::Error`](crate::raw::Error). Keep values small
    /// and use a file under `files_dir` for anything large. Do not end a string
    /// with a line break: Android reads it back with spaces added after the
    /// next start. Use the handle inside the callback that got it.
    /// ```
    /// # use lutin_android_bridge::ui::{Ui, UiError};
    /// fn remember(ui: &Ui, sort: &str) -> Result<(), UiError> {
    ///     let mut edit = ui.shared_preferences()?.edit().map_err(UiError::Jni)?;
    ///     edit.put_string("sort", sort).map_err(UiError::Jni)?;
    ///     edit.apply().map_err(UiError::Jni)
    /// }
    /// fn restore(ui: &Ui) -> String {
    ///     let store = ui.shared_preferences().ok();
    ///     store.and_then(|s| s.string("sort", None).ok().flatten()).unwrap_or_default()
    /// }
    /// ```
    #[doc(alias = "getSharedPreferences")]
    #[doc(alias = "preference")]
    #[doc(alias = "set_preference")]
    pub fn shared_preferences(&self) -> Result<SharedPreferences<'_, '_>, super::UiError> {
        use super::UiError;
        let (env, activity) = self.android().ok_or(UiError::DeviceUnsupported { requires: "an Android Activity" })?;
        env.android_main_thread()
            .map_err(|e| UiError::from_android(env, e))?
            .ok_or(UiError::WrongThread)?;
        // SAFETY: the live Activity of this callback, on the main thread.
        unsafe { env.app_preferences(activity, STORE) }.map_err(|e| UiError::from_android(env, e))
    }
    /// One string from [`Ui::shared_preferences`].
    #[deprecated(note = "use Ui::shared_preferences()?.string(key, None)")]
    pub fn preference(&self, key: &str) -> Option<String> {
        self.shared_preferences().ok()?.string(key, None).ok()?
    }
    /// Save or remove (`None`) one string in [`Ui::shared_preferences`].
    #[deprecated(note = "use Ui::shared_preferences()?.edit(), then put_string or remove, then apply")]
    pub fn set_preference(&self, key: &str, value: Option<&str>) -> bool {
        let Ok(store) = self.shared_preferences() else { return false };
        let write = || {
            let mut edit = store.edit()?;
            match value {
                Some(value) => edit.put_string(key, value)?,
                None => edit.remove(key)?,
            }
            edit.apply()
        };
        write().is_ok()
    }
    /// A short vibration, following the user's touch feedback setting.
    /// `Ok(false)` is Android's answer that it did not vibrate, for example
    /// because the user turned touch feedback off; nothing to fix.
    #[doc(alias = "haptic")]
    #[doc(alias = "performHapticFeedback")]
    pub fn perform_haptic_feedback(&self, feedback: HapticFeedback) -> Result<bool, super::UiError> {
        // SAFETY: as above.
        self.try_service(|_, main, activity| unsafe {
            main.activity_haptic_feedback(activity, feedback)
        })
    }
    /// Renamed to [`Ui::perform_haptic_feedback`], which returns the reason.
    #[deprecated(note = "use Ui::perform_haptic_feedback and handle its Result<bool, UiError>")]
    pub fn haptic(&self, feedback: HapticFeedback) -> bool {
        self.perform_haptic_feedback(feedback) == Ok(true)
    }
    /// Keep the display on while this window is visible.
    #[doc(alias = "keep_screen_on")]
    #[doc(alias = "setKeepScreenOn")]
    pub fn set_keep_screen_on(&self, on: bool) -> Result<(), super::UiError> {
        // SAFETY: as above.
        self.try_service(|_, main, activity| unsafe { main.set_keep_screen_on(activity, on) })
    }
    /// Renamed to [`Ui::set_keep_screen_on`], which returns the reason.
    #[deprecated(note = "use Ui::set_keep_screen_on and handle its Result<(), UiError>")]
    pub fn keep_screen_on(&self, on: bool) -> bool {
        self.set_keep_screen_on(on).is_ok()
    }
    /// Keep the app behind this window running as if still on screen, although
    /// this window covers it. Android 15 closes every connection of an app
    /// about five seconds after it leaves the screen; use this while the user
    /// answers something here that the other app is waiting for. Works when they
    /// came straight from that app: a notification or recent apps, not the
    /// launcher. Call it in `App::resume`; it lasts until turned off.
    /// `Ok(false)` is Android's own `setTranslucent` answer that the window
    /// did not change.
    #[doc(alias = "keep_behind_visible")]
    #[doc(alias = "setTranslucent")]
    pub fn set_translucent(&self, on: bool) -> Result<bool, super::UiError> {
        // SAFETY: as above.
        self.try_service(|_, main, activity| unsafe { main.set_activity_translucent(activity, on) })
    }
    /// Renamed to [`Ui::set_translucent`], which returns the reason.
    #[deprecated(note = "use Ui::set_translucent and handle its Result<bool, UiError>")]
    pub fn keep_behind_visible(&self, on: bool) -> bool {
        self.set_translucent(on) == Ok(true)
    }
    /// Post a notification that opens the app when tapped and goes away once
    /// tapped. The same `id` replaces the earlier one without sounding again.
    /// Build with `cargo lutinrs apk`. Add
    /// `name = "android.permission.POST_NOTIFICATIONS"` under
    /// `[[package.metadata.android.uses_permission]]` in Cargo.toml and request
    /// [`NOTIFICATIONS`](crate::ui::NOTIFICATIONS) at run time. Returns
    /// [`UiError::NotificationsOff`](super::UiError::NotificationsOff) if the app may not post
    /// notifications now. `channel` is both the name shown in system
    /// settings and the channel's identity: each distinct name is its own
    /// channel the user can turn off separately, so keep names stable.
    /// "messages" (any case) maps to the original "messages" channel.
    /// Upgrading from a version where every name shared "messages": while the
    /// user has that channel switched off, a name without its own channel yet
    /// stays off too ([`UiError::ChannelOff`](super::UiError::ChannelOff)); it gets
    /// one once "messages" is back on. A channel the user switched off also
    /// returns `ChannelOff` and posts nothing.
    ///
    /// ```no_run
    /// use lutin_android_bridge::ui::{App, Id, Node, PermissionResult, Ui, Update, NOTIFICATIONS};
    /// #[derive(Default)]
    /// struct Alerts;
    /// fn post(ui: &Ui<'_>) {
    ///     if let Err(e) = ui.notify(1, "Reports", "Report ready", "Tap to open") { ui.toast(&e.to_string()); }
    /// }
    /// impl App for Alerts {
    ///     fn view(&self) -> Node { Node::button(Id::new("post"), "Send notification") }
    ///     fn clicked(&mut self, _: Id, ui: &Ui<'_>) -> Update {
    ///         if ui.check_self_permission(NOTIFICATIONS) { post(ui); }
    ///         else if let Err(e) = ui.request_permissions(&[NOTIFICATIONS]) { ui.toast(&e.to_string()); }
    ///         Update::None
    ///     }
    ///     fn request_permissions_result(&mut self, results: &[PermissionResult], ui: &Ui<'_>) -> Update {
    ///         if results.iter().any(|r| r.name == NOTIFICATIONS && r.granted) { post(ui); }
    ///         Update::None
    ///     }
    /// }
    /// lutin_android_bridge::ui_app!(Alerts);
    /// ```
    pub fn notify(&self, id: i32, channel: &str, title: &str, text: &str) -> Result<(), super::UiError> {
        // SAFETY: as above.
        self.try_service(|env, main, activity| Ok(unsafe { post(env, main, activity, id, channel, title, text) }))?
    }
    /// The same from any thread, also while the app is off screen. Callbacks
    /// such as `App::wake` wait until the app is back, so a service that needs
    /// the user has to use this.
    /// ```
    /// # use lutin_android_bridge::ui::Ui;
    /// fn watch(ui: &Ui) {
    ///     let notifier = ui.notification_manager();
    ///     std::thread::spawn(move || notifier.notify(1, "Alerts", "Disk full", "Tap to free space"));
    /// }
    /// ```
    #[doc(alias = "notifier")]
    #[doc(alias = "NotificationManager")]
    pub fn notification_manager(&self) -> NotificationManager {
        self.0.notifier()
    }
    /// Renamed to [`Ui::notification_manager`].
    #[deprecated(note = "renamed to Ui::notification_manager")]
    pub fn notifier(&self) -> NotificationManager {
        self.notification_manager()
    }
    /// Replaced by [`NotificationManager::cancel`], which returns the reason on failure.
    #[deprecated(note = "use Ui::notification_manager().cancel(id) and handle its Result<(), UiError>")]
    pub fn cancel_notification(&self, id: i32) {
        // SAFETY: as above.
        self.service(|_, main, activity| unsafe { main.cancel_notification(activity, id) });
    }
    /// The user's informational text-size setting; 1 is normal and also the
    /// fallback outside Android. Do not multiply SP by this setting to size
    /// text: Android 14+ may scale different font sizes nonlinearly.
    /// Use [`Self::sp_to_dp`] for a text dimension in declarative DP units.
    pub fn font_scale(&self) -> f32 {
        // SAFETY: as above.
        self.service(|env, _, activity| unsafe { env.app_configuration(activity) })
            .map_or(1., |c| c.font_scale)
    }
    /// Convert one nonnegative finite SP text dimension to DP using the
    /// current Activity's Android resource metrics, including nonlinear
    /// font scaling on Android 14+. Useful for custom text sizing with DP
    /// coordinates. This does not measure glyphs, line height or text fit;
    /// keep non-text padding and layout spacing in DP.
    /// Returns None without a live Android Activity, on bridge failure,
    /// or if the supplied size or resulting dimension is invalid.
    pub fn sp_to_dp(&self, sp: f32) -> Option<f32> {
        // SAFETY: service supplies the live Activity on this main-thread frame.
        self.service(|env, _, activity| unsafe { env.app_sp_to_dp(activity, sp) })?
    }

    /// This app's package name and version.
    pub fn app_info(&self) -> Option<AppInfo> {
        // SAFETY: as above.
        self.service(|env, _, activity| unsafe { env.app_info(activity) })
    }
}

#[cfg(test)]
mod tests {
    use super::{channel_id, inherits_block, tap_request_code, ReportedChannelImportance};

    #[test]
    fn channel_names_select_their_own_channel() {
        assert_eq!(channel_id("Alerts"), "Alerts");
        assert_eq!(channel_id("Chat"), "Chat");
        assert_ne!(channel_id("Alerts"), channel_id("Chat"));
        assert_eq!(channel_id("messages"), "messages");
        assert_eq!(channel_id("Messages"), "messages");
    }

    #[test]
    fn a_blocked_messages_channel_keeps_new_names_off_until_turned_on() {
        use ReportedChannelImportance as I;
        assert!(inherits_block(None, Some(I::None)), "upgraded user switched messages off");
        assert!(!inherits_block(None, Some(I::Default)));
        assert!(!inherits_block(None, None), "new install");
        assert!(!inherits_block(Some(I::Default), Some(I::None)), "own channel decides");
        assert!(!inherits_block(Some(I::None), Some(I::Default)));
    }

    #[test]
    fn each_notification_id_gets_its_own_tap_token() {
        assert_eq!(tap_request_code(1).get(), 1);
        assert_eq!(tap_request_code(-7).get(), -7);
        assert_ne!(tap_request_code(1), tap_request_code(2));
        assert_eq!(tap_request_code(0), tap_request_code(i32::MIN));
    }
}
