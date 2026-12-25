# Predictive Back for one Android app window (API 34+)

Generate `app_back_animation_spec`, bind the four exact native methods
and prepare it using the same app-owned `prepare_app_back` registration
as committed Back. Binding is unavailable below API 34; the existing
API 33 committed callback path is unchanged. Prepare and activate only
for the intended live Activity using the Android main-thread proof.
Use its existing receiver admission and explicit close, including for
progress that may already have been posted.

After admission, `MainThread::back_event_snapshot` copies absolute
coordinates, normalized progress, and edge. Both NaN coordinates mean
no touch location; mixed nonfinite or infinite coordinates and progress
outside 0–1 are rejected, not clamped. Later or unknown edge codes remain
distinguishable. This does not collect global gestures, synthesize input,
or change another window.

[Android OnBackAnimationCallback](https://developer.android.com/reference/android/window/OnBackAnimationCallback),
[BackEvent](https://developer.android.com/reference/android/window/BackEvent),
and [AOSP Android 15 implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r14/core/java/android/window/OnBackAnimationCallback.java)
define the exact public contract. API 35 uses synthetic BackEvent payloads
for progress, then exercises one real dispatcher-routed committed Back
on the registered app window. The fixture does not claim physical edge
animation, launcher transition behavior, or OEM gesture timing.

For a series of animation frames, prepare an `AppBackEventReader` once on
the main thread and reuse it. The reader keeps the platform class and
its four method IDs, not a Java environment, window or input event.
Each use checks its current frame and exact event type. This avoids
repeating class and method lookup without changing how applications
admit callbacks or promising a measured frame-rate improvement.

An experimental disposable API 35 fixture enables the standard gestural
navigation overlay for the test if needed, then restores its prior state.
It injects edge touch sequences only while the fixture Activity owns the
window, and checks Android-dispatched progress plus distinct cancel and
commit outcomes against the exact registration. This is emulated input,
not physical touch hardware, OEM behavior or animation timing evidence.
Run separately with workflow input `test_predictive_swipe`. A normal CI
attempt on the hosted API 35 AVD injected input but observed no system
start/progress callback; it is not the predictive Back acceptance gate.
The required checks continue to exercise synthetic progress payloads and
an actual platform-dispatched committed Back, not real gesture progress.
