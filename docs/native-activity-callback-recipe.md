# Route Android Activity callbacks to Rust without an app-written Java class

LutinRS can generate a manifest-visible class with native overrides. This
is a recipe for apps that already build an Android APK and own an Activity.
It does not change the framework's unmodified NativeActivity or the default
LutinRS starter. The [disposable API 35 test](../tools/validation/art/check-notification-ledger.sh)
uses a regular Activity generated from
[this specification](../tools/lutinrs/specs/cloud-permission-activity.toml).

## Declare the callback class when packaging

In this example, replace the package and library name with your own:

```toml
kind = "manifest-class"
class = "Ldev/example/app/RustActivity;"
superclass = "Landroid/app/Activity;"
library = "my_app"

[[methods]]
name = "onNewIntent"
params = ["Landroid/content/Intent;"]
ret = "V"

[[methods]]
name = "onRequestPermissionsResult"
params = ["I", "[Ljava/lang/String;", "[I"]
ret = "V"
```

Run `lutinrs emit activity.toml -o activity.dex` and package the result
as a normal numbered app DEX (`classes.dex`, `classes2.dex`, and so on).
Use the next available slot rather than overwriting an existing DEX.
Set `android:hasCode="true"`, package `libmy_app.so` for the chosen ABI,
and declare the same fully-qualified Activity in the manifest. A private
notification destination does not need an intent filter or
`android:exported="true"`. In the warm-route example, the destination is
`android:exported="false"` and `android:launchMode="singleTop"`.
`singleTop` only reuses an instance already at the top of the selected task;
it does not ensure warm routing. See the
[Android activity declaration](https://developer.android.com/guide/topics/manifest/activity-element)
and [DEX format](https://source.android.com/docs/core/runtime/dex-format).

## Handle the exact callback argument

Your native `extern "system"` methods return `()` and take the JNI
environment pointer and Activity receiver first. The uniquely named methods
above use `Java_dev_example_app_RustActivity_onNewIntent` with one Intent
pointer, and `Java_dev_example_app_RustActivity_onRequestPermissionsResult`
with an `i32` code and two array pointers. Export the exact JNI symbol for
your class. Do not retain a raw JNI local reference or let a Rust panic
unwind into ART.

**New Intent.** Construct `Env` from the callback's current JNI
environment and use `env.borrow_intent` on its actual Intent argument.
`env.activity_intent` still returns the old stored Intent. Validate the
callback's action and extras before routing; extras are not proof of
identity or authority. If you want future `getIntent` reads to see the
accepted object, use `main.replace_activity_intent(activity, &intent)`;
this neither launches it nor preserves `ComponentCaller`. On API 35+,
`replace_activity_intent_with_current_caller` retains both in the current
callback when needed; it leaves Android's exception pending outside the
callback and returns false without changing state before API 35. This
does not share identity, authenticate extras, or grant access.
Move only the app data you need to long-lived state. Handle the initial launch separately
through `activity_intent`. See the
[Activity Intent contract](https://developer.android.com/reference/android/app/Activity#getIntent()).

**Permission result.** Pair the framework's two arrays using
`env.borrow_platform_permission_results(code, names, states, max_permissions)`.
Use a fixed small budget appropriate for what you requested. Register the
expected code and names before calling `request_permissions`: Android can
call back synchronously with empty arrays when another request is pending.
Never hold a lock the callback needs across the call.
`PendingPermissionRequest::new(code, names)` validates up to 64 distinct
expected names. Submit the same validated spec via
`main.request_pending_permissions(activity, &pending)`, then use
`pending.classify(&result)` to distinguish an unrelated
code, an empty completion, an exact set, and a conflicting set without
allocating or changing the callback order. An exact set means the request
matches, not that any permission was granted. Recheck live permission
before using the feature. Use normal Android consent and manifest rules.

## What was tested

API 35 verified the generated callbacks delivered an already-granted
permission result and an overlapping request's empty result, and that an
app-owned synthetic notification token sent to a warm Activity reached the
same existing instance. That test uses no notification-shade click or
permission-dialog interaction. It does not establish cold-launch routing,
background launch behavior, caller attribution, or physical-device support.
