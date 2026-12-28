//! Everyday Android services on `Ui`, plus the way out to the rest of `raw`.
use super::Ui;
use crate::raw::{
    android::{
        AppInfo, HapticFeedback, MainThread, NotificationImportance, NotificationUpdateAlert,
        TextNotification, TextNotificationPresentation,
    },
    Env, Error,
};
use std::{ffi::c_void, num::NonZeroI32, ptr::NonNull};

const STORE: &str = "ui";
const CHANNEL: &str = "messages";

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
    /// Open the system share sheet with this text. True means it was opened,
    /// not that the user sent anything. Export files with `export_document`.
    pub fn share_text(&self, text: &str) -> bool {
        // SAFETY: `service` supplies the live Activity on the main thread.
        self.service(|_, main, activity| unsafe { main.show_text_sharesheet(activity, text) })
            .is_some()
    }
    /// The text on the clipboard, for a paste button. Android shows the user
    /// that it was read. `None` if it is empty or not plain text.
    pub fn paste(&self) -> Option<String> {
        // SAFETY: as above.
        self.service(|_, main, activity| unsafe { main.paste_plain_text(activity) })?
    }
    /// A small setting saved by `set_preference`, kept until the app is
    /// uninstalled. Use a file under `files_dir` for anything large.
    pub fn preference(&self, key: &str) -> Option<String> {
        // SAFETY: as above.
        self.service(|env, _, activity| unsafe {
            env.app_preferences(activity, STORE)?.string(key, None)
        })?
    }
    /// Save a setting, or remove it with `None`. Written in the background.
    /// ```
    /// # use lutin_android_bridge::ui::Ui;
    /// fn remember(ui: &Ui, sort: &str) { ui.set_preference("sort", Some(sort)); }
    /// fn restore(ui: &Ui) -> String { ui.preference("sort").unwrap_or_default() }
    /// ```
    pub fn set_preference(&self, key: &str, value: Option<&str>) -> bool {
        // SAFETY: as above.
        self.service(|env, _, activity| unsafe {
            let store = env.app_preferences(activity, STORE)?;
            let mut edit = store.edit()?;
            match value {
                Some(value) => edit.put_string(key, value)?,
                None => edit.remove(key)?,
            }
            edit.apply()
        })
        .is_some()
    }
    /// A short vibration, following the user's touch feedback setting.
    pub fn haptic(&self, feedback: HapticFeedback) -> bool {
        // SAFETY: as above.
        self.service(|_, main, activity| unsafe {
            main.activity_haptic_feedback(activity, feedback)
        })
        .unwrap_or(false)
    }
    /// Keep the display on while this window is visible.
    pub fn keep_screen_on(&self, on: bool) -> bool {
        // SAFETY: as above.
        self.service(|_, main, activity| unsafe { main.set_keep_screen_on(activity, on) })
            .is_some()
    }
    /// Post a notification that opens the app when tapped. The same `id`
    /// replaces the earlier one without sounding again. Needs `NOTIFICATIONS`,
    /// declared and granted; false if the user has turned notifications off.
    /// `channel` is the name shown in system settings.
    pub fn notify(&self, id: i32, channel: &str, title: &str, text: &str) -> bool {
        // SAFETY: as above. The class is this library's own Activity.
        self.service(|env, main, activity| unsafe {
            main.ensure_notification_channel(
                activity,
                CHANNEL,
                channel,
                NotificationImportance::Default,
            )?;
            let mut open = env.app_intent(activity, "dev.lutinrs.ui.ResultActivity")?;
            open.reuse_activity()?;
            let note = TextNotification {
                id,
                channel_id: CHANNEL,
                small_icon: env
                    .find_class(c"android/R$drawable")?
                    .static_int(c"stat_notify_chat")?,
                title,
                text,
            };
            main.post_text_notification_with_activity_tap_and_presentation(
                activity,
                note,
                NonZeroI32::MIN,
                &open,
                TextNotificationPresentation::new(NotificationUpdateAlert::OnlyAlertOnce, Some(text)),
            )
        })
        .unwrap_or(false)
    }
    pub fn cancel_notification(&self, id: i32) {
        // SAFETY: as above.
        self.service(|_, main, activity| unsafe { main.cancel_notification(activity, id) });
    }
    /// The user's text size setting; 1 is normal. Multiply by it to compute
    /// how much text at some `size` fits, or the height of a row that holds it.
    pub fn font_scale(&self) -> f32 {
        // SAFETY: as above.
        self.service(|env, _, activity| unsafe { env.app_configuration(activity) })
            .map_or(1., |c| c.font_scale)
    }
    /// This app's package name and version.
    pub fn app_info(&self) -> Option<AppInfo> {
        // SAFETY: as above.
        self.service(|env, _, activity| unsafe { env.app_info(activity) })
    }
}
