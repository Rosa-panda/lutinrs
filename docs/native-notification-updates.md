# Post and replace an app-owned notification from Rust

This recipe uses ordinary notifications on API 26+. The bridge is not a
notification listener and does not implement a foreground service. Pin a
verified public revision that includes `TextNotificationPresentation` and
the new submission method; both are on [draft PR #2](https://github.com/Rosa-panda/lutinrs/pull/2),
not the earlier main baseline.

## Set up once

Use the same app-owned channel ID for the same category. For example,
`main.ensure_notification_channel(context, "session-updates", "Session updates", importance)`
uses the app's current main-thread Context. Do this as setup, not on every
post. Android persists channel choices, and your app should not try to
override the user's settings. See
[Android channels](https://developer.android.com/develop/ui/views/notifications/channels)
and [Android notification permission](https://developer.android.com/develop/ui/views/notifications/notification-permission).
API 33+ needs the normal manifest and runtime permission flow in your app.
The Rust helper can check permission, but will not request it for you.

## Submit the current text

Choose a stable, app-unique integer per live item. This function posts or
replaces just that entry. The caller provides a live app Context, real icon
resource and the main-thread guard for the current JNI frame.

```rust
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{
    android::{MainThread, NotificationUpdateAlert, TextNotification, TextNotificationPresentation},
    Error,
};

/// # Safety
/// context belongs to this app and is valid in main's current JNI frame.
unsafe fn post_session_status(
    main: &MainThread<'_, '_>,
    context: NonNull<c_void>,
    icon: i32,
    session_id: i32,
    is_update: bool,
) -> Result<bool, Error> {
    let alert = if is_update {
        NotificationUpdateAlert::OnlyAlertOnce
    } else {
        NotificationUpdateAlert::PlatformDefault
    };
    let text = TextNotification {
        id: session_id,
        channel_id: "session-updates",
        small_icon: icon,
        title: "Session status",
        text: "The sync is ready.",
    };
    let presentation = TextNotificationPresentation::new(
        alert, Some("The sync is ready.\nOpen the app to review it."),
    );
    // SAFETY: the caller supplied the current own Context and app resource.
    unsafe { main.post_text_notification_with_presentation(context, text, presentation) }
}
```

`Ok(false)` means the app was not permitted to post; `Ok(true)` means
submitted, not necessarily visible. Use Android's permission and channel
state to decide whether to show an in-app fallback. The same ID replaces
the earlier entry; pass `None` for expanded text to leave the normal
template alone. Only-alert-once is an update request, not a silent first
post. Actual visibility, rendering, sound and vibration belong to Android
and the user's settings.

To remove the entry, call `main.cancel_notification(context, session_id)`
in the same type of valid app frame. To add a user-controlled tap, use
`post_text_notification_with_activity_tap_and_presentation` with an
explicit Activity from this app and a stable nonzero request code separate
for each item. Changing extras does not create a different tap token.
Submitting the notification does not send the token. To handle an Intent
delivered to an already-open Activity, see the
[generated Activity recipe](native-activity-callback-recipe.md).
See [PendingIntent](https://developer.android.com/reference/android/app/PendingIntent).

The [disposable API 35 ledger test](../tools/validation/art/check-notification-ledger.sh)
checks refusal, one entry per ID, exact collapsed and expanded text, the
only-alert-once flag, token identity and cancellation. In a separate step
it sends one own synthetic token to verify the Rust warm callback on the
same Activity. It is not a shade-click, rendering or sound test.
