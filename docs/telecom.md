# App-owned transactional Telecom core

The OS decides which application calls may participate in Telecom. LutinRS
does not implement carrier call control, recording, call-log inspection,
interception or background dialing. Android 14+ provides a public
transactional API for an application's **own** VoIP calls. The direct JNI
`PreparedVoipAccount` constructs a local PhoneAccount and PhoneAccountHandle
without modifying OS state. Account registration remains an explicit app
operation with its own user opt-in, permission check, and package identity;
unregister is scoped to that exact account. No account is registered or
unregistered by the validation application.

`telecom::AppCallSession` is the no-I/O Rust control-state foundation for a
subsequent app-owned adapter. It distinguishes:
- platform creation acceptance versus readiness to activate;
- app-initiated transactions versus requests received from the platform;
- operation pending versus actual accepted/rejected result;
- duplicate, late or cross-session responses versus the current token;
- timeout with uncertain state versus a known failure;
- terminal teardown invalidating all outstanding transitions.

The caller serializes each session on one executor. Tokens do not contain
personal information, and no phone or media data is collected. This state
machine intentionally does not initiate calls or select routes. The
`VoipHandshake` adapter retains an exact app-owned Consumer and
acknowledges only a matching pending platform transition once; a JNI error
after attempted invocation marks the transition uncertain. The separate
CallControl activation/hold adapter retains exact app-owned control identity;
route requests and endpoint observation remain independent. On timeout do not report
success or blindly repeat a side-effecting operation.

The existing standalone AudioManager focus/route lease is **not** the route
backend for Telecom calls. For Telecom-managed calls use the Telecom
endpoint protocol; keep native PCM independent. No simultaneous route
ownership or Bluetooth SCO policy overrides.

References:
- [Android PhoneAccount](https://developer.android.com/reference/android/telecom/PhoneAccount)
  transactional capability and [CallControlCallback](https://developer.android.com/reference/android/telecom/CallControlCallback)
  request completion semantics.
- [Android Telecom VoIP integration](https://developer.android.com/develop/connectivity/telecom/voip-app/telecom)
  separation of call/audio policy.
- [AndroidX CallsManager pinned source](https://android.googlesource.com/platform/frameworks/support/+/e116306cb7388284ed4919eaffa199f063293f88/core/core-telecom/src/main/java/androidx/core/telecom/CallsManager.kt)
  package-scoped transactional account handle and asynchronous setup.
- [AndroidX CallSession pinned source](https://android.googlesource.com/platform/frameworks/support/+/faea5bc11aa75a503acf2753de366cc516f79a51/core/core-telecom/src/main/java/androidx/core/telecom/internal/CallSession.kt)
  callbacks complete after the application operation rather than on receipt.

The implementation is original Rust/JNI code; no AndroidX Telecom dependency.
API 35 SDK declarations cross-check the constructor and method signatures.
Host tests exercise the state model and identity/label checks. The emulator
fixture validates only account object preparation and capability reading;
actual account registration and call media/control are not part of this test.

`VoipCallbackClass` supplies separate single-source DEX and JNI descriptors
for all API 35 `CallControlCallback` and `CallEventCallback` methods plus the
erased `OutcomeReceiver` signatures. This is a build-time extension seam,
not a running adapter. In particular, a streaming request must be rejected
by apps that do not implement streaming; the library does not enable it.

The synthetic on-device Consumer fixture receives boxed true and false outcomes, rejects a different session and duplicate/late acknowledgement, and exercises retained JNI reference identity. The standalone host CheckJNI fixture additionally verifies a throwing Consumer transitions to uncertain and is never retried. No Telecom call is created or registered. The adapter must serialize session access, respect the platform callback deadline, and invoke acknowledgement only after actual app operation completion.

The same prepared account can construct a local API34 audio `CallAttributes` with an app SIP peer key, direction, and optional hold capability. No carrier address, video/streaming flag, log suppression or call initiation is provided. The descriptor summary checks only direction, audio and hold. The separate event decoder reads the route *category* from an already delivered own-call endpoint and does not expose the endpoint identity, device label or address or request a route. Sources: [CallAttributes.Builder](https://developer.android.com/reference/android/telecom/CallAttributes.Builder) and [CallEndpoint](https://developer.android.com/reference/android/telecom/CallEndpoint). The disposable Android fixture constructs only a local synthetic call description; it never registers or creates a call.


### Available-endpoint callback payload

`Env::voip_endpoint_list` reads the bounded, application-owned
[`onAvailableCallEndpointsChanged`](https://developer.android.com/reference/android/telecom/CallEventCallback#onAvailableCallEndpointsChanged(java.util.List%3Candroid.telecom.CallEndpoint%3E))
payload without a Rust copy of the list. It checks List and CallEndpoint
assignability through [JNI slot 32](https://docs.oracle.com/en/java/javase/25/docs/specs/jni/functions.html#isinstanceof)
before dispatch, caches local method IDs for this guard, and reads choices
one at a time. Two entries can share the same route type; the borrowed
reference retains the exact platform object for this callback, without
extracting endpoint names, identifiers or device addresses. Choice indices
are not durable keys. An app must not reuse a choice after a new list event.

This follows the platform distinction between current and available endpoints
and preserves the exact available-list object needed by a later
[`CallControl`](https://developer.android.com/reference/android/telecom/CallControl)
adapter. Compare the pinned [AndroidX CallSession](https://android.googlesource.com/platform/frameworks/support/+/46d66f49c9f153bf54cf090e44494519f96214f5/core/core-telecom/src/main/java/androidx/core/telecom/internal/CallSession.kt),
which consumes platform endpoint-list updates independently of requests.
This path does not invoke a route request or register an account.
Linux CheckJNI exercises range bounds, two same-kind entries, unknown kinds,
wrong object type, oversized lists, and original exception propagation
against synthetic callback payloads. Actual Android Telecom delivery is not
covered by that host fixture.

The optional disposable cloud APK instrumentation also constructs three actual
[API 34 CallEndpoint](https://developer.android.com/reference/android/telecom/CallEndpoint)
objects on ART. Two share a type. Rust verifies that each guarded reference is
the exact expected object using JNI IsSameObject, and rejects an absent index
without making a Java list call. This fixture uses
[Android Instrumentation](https://developer.android.com/reference/android/app/Instrumentation)
in its own app package and does not start, register or route a call. No
fixture is included unless the cloud smoke build opts in.

### User-mediated system dialer

The normal phone handoff is separate from app-owned VoIP.
`Env::prepare_system_dialer` makes a frame-local
[`ACTION_DIAL` Intent](https://developer.android.com/guide/components/intents-common#Phone)
optionally prefilled with an app-supplied plain number. Rust constructs the
opaque tel URI with
[`Uri.fromParts`](https://developer.android.com/reference/android/net/Uri#fromParts(java.lang.String,java.lang.String,java.lang.String))
and no fragment; USSD/MMI syntax, separators and URI fragments are not accepted.
As in the
[AOSP Dialer manifest](https://android.googlesource.com/platform/packages/apps/Dialer/+/android-cts-7.1_r24/AndroidManifest.xml),
the OS matches the user-visible action and scheme. Only the foreground
`MainThread::show_system_dialer` path starts that Intent, after an explicit
app-user action. It neither selects a carrier account nor requests CALL_PHONE,
and does not invoke ACTION_CALL. Host CheckJNI checks dispatch into a non-launching
Activity stub. The Android fixture builds and checks synthetic
empty and prefilled Intents without opening the dialer or placing a call.

### App-origin activation and hold

After Android supplies a `CallControl` for an already-added app-owned VoIP
call, the app may retain it against that one Rust session. The bridge
checks the platform class and JNI VM, then admits only one activation/hold
submission for a matching app-origin transition. A copied transaction or a
second control guard cannot send it again. JNI return does not change state;
that requires the matching exact `OutcomeReceiver` object and current token.
A dispatch exception makes state uncertain and leaves the original JNI
exception pending. Rejection, timeout, teardown and duplicate handling remain
separate. The callback adapter must serialize completions and never reenter
the session during JNI submission.

The method descriptors follow [Android CallControl](https://developer.android.com/reference/android/telecom/CallControl);
compare the [pinned AndroidX CallsManager](https://android.googlesource.com/platform/frameworks/support/+/6705df693ed04890228c0971b2c22b49e2eb0c64/core/core-telecom/src/main/java/androidx/core/telecom/CallsManager.kt)
for retaining the per-call object from the add-call outcome. Linux CheckJNI
uses private platform-shaped stubs for exact calls, wrong/duplicate callback
rejection, and an exception after attempted submission. The Android
instrumentation only reflects the actual API's method descriptors. No fixture
invokes a real activation/hold or creates a call, and the adapter does not
cover carrier calls, dialing, routing or recording.


### Retaining the latest route choices

`VoipRouteCatalog` retains the exact objects from the latest available route
event for one live app-owned session, using the same bounded frame parser.
A user-facing selection token contains a unique generation and a position,
not an endpoint identifier or even an assumed device name. Same-kind entries
remain distinct. A new callback invalidates all old tokens even when its
format is invalid; partial JNI references are dropped. The endpoint is usable
as a scoped JNI reference only while borrowing the matching catalog and live
session; it cannot escape with a safe reference. Session teardown or an
uncertain state prevents resolution.

[Android CallControl](https://developer.android.com/reference/android/telecom/CallControl)
requires an endpoint from the available list, and the pinned
[AndroidX CallSession](https://android.googlesource.com/platform/frameworks/support/+/46d66f49c9f153bf54cf090e44494519f96214f5/core/core-telecom/src/main/java/androidx/core/telecom/internal/CallSession.kt)
also separates available choices from requests. The catalog itself does not request a route change. The host fixture checks cross-session rejection,
reordering, malformed/empty replacement and teardown; the disposable ART
fixture checks exact real objects after reordering and rejects stale choices
and choices from another catalog. Neither uses audio hardware or a real call.

### Explicit app-owned route request

`AppVoipControl::request_route` is a separate action for the app user's
deliberate choice in an active, application-owned call. It passes only the
exact original CallEndpoint from the current catalog to
[requestCallEndpointChange](https://developer.android.com/reference/android/telecom/CallControl),
not a synthesized route or stale index. Unknown and streaming choices
are not accepted. The same Rust session allows one pending route request;
a separately retained exact OutcomeReceiver correlates the result. Accepted
means only Telecom accepted the request. The later endpoint event is still
the source of truth about the observed route. A timeout or uncertain JNI
submission prevents retries in that call rather than guessing; ordinary
call control stays available.

CheckJNI exercises a private fake CallControl and verifies the exact
fresh reordered endpoint, wrong/stale options, duplicate requests,
wrong callback identity, and timeout. ART reflects the actual SDK route
method descriptor; it never invokes a real endpoint change. This is not
a global audio-device, carrier call or hardware-routing control.


### Correlate an already-delivered app control without another call operation

`AppVoipControl::call_id` reads the public API 34
[CallControl ID](https://developer.android.com/reference/android/telecom/CallControl#getCallId())
from the exact retained control. The UUID's bytes are copied into an
opaque, equality-comparable Rust value with redacted debug output.
An unrelated, disconnected, or uncertain session is refused before JNI.
Do not use the ID as a transaction token, permission, or key to access
other calls. The host CheckJNI fixture verifies synthetic high-bit UUID
values, wrong-session and retired refusal, and a preserved Java exception.

Source implementation: [pinned AOSP CallControl](https://android.googlesource.com/platform/frameworks/base/+/412454e5731d/telecomm/java/android/telecom/CallControl.java).
This reads only an already-delivered control; it does not place, answer,
monitor, or enumerate calls.

### Explicit local VoIP hang-up

`AppVoipControl::submit_disconnect` accepts only a deliberate local user
action for an already app-owned call with the matching Rust Disconnect
transition. It constructs the framework's public
[`DisconnectCause.LOCAL`](https://developer.android.com/reference/android/telecom/DisconnectCause#LOCAL)
and submits the matching CallControl method once. It does not let the app
invent carrier, remote, or emergency causes. JNI return leaves the phase
untouched; a matching accepted outcome closes the logical call and
invalidates outstanding route selections. The host CheckJNI fixture verifies
the cause, exact result receiver and duplicate rejection. ART validates the
real descriptor and local-cause construction, not a live call operation.

### Distinguishing a platform refusal from uncertainty

The typed error path reads only
[`CallException.getCode()`](https://developer.android.com/reference/android/telecom/CallException#getCode()),
not its text, stack, phone number or device data. The documented codes also
appear in the [AOSP CallException contract](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/telecomm/java/android/telecom/CallException.java).
A definitive refusal keeps the previous state. A timeout, unspecified error,
or future unknown code is handled conservatively: do not assume success or
retry automatically. NotTracked closes only this app's logical Telecom
session, so old selections and callbacks cannot revive a removed call.

State and route outcomes still validate the exact receiver and pending token
before interpreting an error. Route uncertainty does not change the call
phase, while a terminal event invalidates outstanding work. The host fixture
simulates both paths against Java stubs. The ART fixture only constructs real
CallException objects and verifies their documented codes without adding or
operating a call.

### User-selected audio answer

For an already ringing app-owned incoming call,
`AppVoipControl::submit_audio_answer` accepts only the app-origin Answer
transaction after the user's explicit action. It uses the real framework
[`CallAttributes.AUDIO_CALL`](https://developer.android.com/reference/android/telecom/CallAttributes#AUDIO_CALL)
with the public [CallControl answer method](https://developer.android.com/reference/android/telecom/CallControl);
it cannot request video or open a microphone. This is separate from a
platform-origin Answer request, which still uses the callback handshake.
Rust remains Ringing until the matching outcome; duplicate and wrong
receivers do not apply the operation. The host fixture verifies exact
arguments and side effects on a mock; ART only checks the framework
descriptor and constant without answering a real call.

### Matching the app-owned admission outcome

`Env::prepare_app_voip_admission` binds one fresh OutcomeReceiver to one
logical app-owned session before submitting any platform operation. Only the
exact matching result with an actual CallControl can move the pending
session to Ringing or Dialing. A mismatched/late result or a timed-out
admission cannot resurrect it. Host CheckJNI uses a private fixture; the
Android instrumentation verifies only the real
[TelecomManager.addCall](https://developer.android.com/reference/android/telecom/TelecomManager)
descriptor, without invoking it.

Preparing this guard does not submit addCall. Before an app wires submission,
it needs its own MANAGE_OWN_CALLS setup, account/user authorization, and
the platform's separately declared protected ConnectionService where
required for the documented temporary background-activity-launch grant.
The same PhoneAccountHandle identity is not that service. No manifest
permissions, registration or background launch are added by this guard.

### Protected connection-service preflight

`Env::inspect_voip_binding_service` checks the separately declared, fully
qualified service in the caller's own package. It first checks
MANAGE_OWN_CALLS, then uses Android's public package-restricted
[queryIntentServices](https://developer.android.com/reference/android/content/pm/PackageManager)
over the ConnectionService action. The exact resolved name must be enabled,
exported, and protected by BIND_TELECOM_CONNECTION_SERVICE. The app loader
must define a concrete public subclass of ConnectionService; the class
is checked without creating a Service instance. The framework's
[ServiceInfo declaration](https://android.googlesource.com/platform/frameworks/base/+/a35f3f45f67cc158fbe87b43bf445b8dc5c1c/core/java/android/content/pm/ServiceInfo.java)
provides this metadata. Ambiguous, cross-package, or malformed results
fail closed; the app queries only its own package.

This is a read-only best-effort preflight, not a service bind, caller check,
privilege grant, account registration, or proof that Telecom will accept a
call. Do not add synthetic services or permissions to production to pass the
check. Host CheckJNI verifies positive and negative result shapes and exact
intent scoping. The permission-free Android APK tests denial before the
package query; it never opens a dialer or submits a call.

### Foreground submission of a prepared own-app call

`AppVoipAdmission::submit_add_call` is a separate explicit action for a
foreground app user. It requires a same-package, audio-only prepared
CallAttributes with the matching Rust call direction, current readiness of
the protected service, a granted MANAGE_OWN_CALLS permission, and the
matching, correctly typed app-owned callbacks. The application remains
responsible for opt-in, its registered transactional account and its own
VoIP signaling. The bridge neither registers an account automatically nor
dials a carrier number, accesses contacts or opens audio.

The call into
[TelecomManager.addCall](https://developer.android.com/reference/android/telecom/TelecomManager)
uses the same action/outcome ordering as the
[pinned AndroidX transactional integration](https://android.googlesource.com/platform/frameworks/support/+/6705df693ed04890228c0971b2c22b49e2eb0c64/core/core-telecom/src/main/java/androidx/core/telecom/CallsManager.kt).
No success is inferred from JNI return, a submission is never retried after
an exception, and receipt processing still checks the originating receiver.
Host CheckJNI only records the exact fake-manager arguments, including
missing-service denial, wrong direction, duplicate and thrown submission.
The Android fixture continues to verify the public descriptor only: it has
no MANAGE_OWN_CALLS permission and never submits or registers a real call.

### An inert Rust-generated binding component

For a new app, the CLI can generate that class and a matching protected
manifest overlay in an empty, new output directory:

```sh
lutinrs telecom-binding --package-id dev.example.voip --output ./own-telecom-binding
```

Add `telecom-binding.dex` to your app's DEX set and merge
`AndroidManifest.telecom.xml` using your Android packaging tool. The
overlay declares only the protected service; it does not add uses-permission
or edit an existing APK. The app must separately decide whether to declare
MANAGE_OWN_CALLS and register its own transactional account.
`--service-class` optionally chooses a fully qualified name in the same
package; the default is that package plus `.LutinRsTelecomBindingService`.

The opt-in `telecom-binding-class` declaration emits a concrete Android
ConnectionService subclass with one public zero-argument constructor only:

```toml
kind = "telecom-binding-class"
class = "Ldev/example/voip/OwnConnectionBinding;"
```

Run `lutinrs emit binding.toml -o binding.dex` and package that class in
the app's ordinary DEX set. Follow the public
[ConnectionService declaration](https://developer.android.com/reference/android/telecom/ConnectionService)
and [transactional Telecom contract](https://developer.android.com/reference/android/telecom/TelecomManager):
the own app declares a service distinct from the transactional account
component, exported for the system, protected by
`android.permission.BIND_TELECOM_CONNECTION_SERVICE`, with action
`android.telecom.ConnectionService`. The generated class has no static
initializer, JNI methods, library loading or call callbacks. Generation
does not edit a manifest, obtain MANAGE_OWN_CALLS, authorize background
launches or register a service. The disposable Android fixture packs the
DEX without any service declaration and only loads and checks the class;
it never instantiates or binds the service.

The positive emulator check uses a **separate, disposable package** whose
only manifest permission is MANAGE_OWN_CALLS and whose generated service
requires BIND_TELECOM_CONNECTION_SERVICE. Its instrumentation calls the
read-only Rust preflight, verifying the real package manager can resolve the
exact enabled, exported and protected class. It never binds the service,
asks for signature permissions, registers an account, adds a call or opens
any audio. The existing negative smoke APK remains permission-free.

### Read-only confirmation of the prepared account

`PreparedVoipAccount::is_reported_registered` verifies the original
package and MANAGE_OWN_CALLS, then queries
[TelecomManager.getOwnSelfManagedPhoneAccounts](https://developer.android.com/reference/android/telecom/TelecomManager#getOwnSelfManagedPhoneAccounts()).
The [Android 15 registrar](https://android.googlesource.com/platform/packages/services/Telecomm/+/refs/heads/android15-release/src/com/android/server/telecom/PhoneAccountRegistrar.java)
adds the self-managed bit when registering a transactional account.
Rust passes the original full handle to Java List membership, using
platform value equality, with no account labels or identifiers copied
or exposed. A negative result means only that the prepared handle
wasn't observed; the framework can return an empty list when its
service is unavailable. It is not a permission or call admission check.

Host CheckJNI tests permission denial before lookup and exact logical
equality. On Android the isolated binding probe verifies an unregistered
own handle isn't reported, without registering an account, binding the
service, or starting audio or calls.


### Observe mute for one admitted app call

Opt in with `observe_mute_on_submit` before `submit_add_call`. The same
exact `CallEventCallback` passed to Telecom is retained only on this path.
After accepting the admission, take the observer once; forward
`onMuteStateChanged(boolean)` from that callback on the app's serial adapter.
Queue callbacks received before adoption. Until the first notification the
state is `Unknown`; an equal value is coalesced, and a different callback,
different call, completed call, or uncertain call cannot update the snapshot.
This reports Telecom's notification, not microphone permission, mic hardware,
or whether samples are being transmitted. No global mute write or audio access.

Sources: [public API 34 CallEventCallback contract](https://developer.android.com/reference/android/telecom/CallEventCallback),
[AOSP dispatch by call ID to the registered callback and executor](https://android.googlesource.com/platform/prebuilts/fullsdk/sources/+/refs/heads/androidx-main/android-37.0/com/android/internal/telecom/ClientTransactionalServiceWrapper.java).
The host fixture uses private synthetic callbacks; the ART check verifies only
the real Android interface signature and does not register or place a call.


### Correlate reported and selectable endpoints

`VoipRouteCatalog::resolve_reported_endpoint` joins the app-owned
`onCallEndpointChanged` value to the latest availability generation.
`CallEndpoint.getIdentifier()` supplies an opaque `ParcelUuid`; its value,
not the Java wrapper, endpoint category, or label, determines the match.
The UUID stays in local JVM references and is never logged or exposed by
Rust. Missing members return no match, duplicate identifiers are rejected,
and a matching identifier with an inconsistent category is invalid.
The method is bounded by the existing per-call catalog limit. It neither
changes the route nor reports a request as successful.

Sources: [public CallEndpoint identifier](https://developer.android.com/reference/android/telecom/CallEndpoint#getIdentifier()),
[AOSP parcel serialization](https://android.googlesource.com/platform/frameworks/base/+/main/telecomm/java/android/telecom/CallEndpoint.java).
The ART fixture constructs different Java objects with equal opaque IDs and
does not register a Telecom account, request a route or start a call.


### Keep the reason on an app-owned disconnect request

In the app's own `CallControlCallback.onDisconnect` adapter,
`Env::retain_voip_disconnect_handshake` validates the pending platform
disconnect and the classes of both live JNI arguments. It reads only
`DisconnectCause.getCode()` and returns the typed cause plus the existing
one-shot acknowledgement object. Unknown platform values are preserved.
The cause describes the request; it neither completes cleanup nor
acknowledges it. The adapter retains the existing requirement to report
its actual result within Android's callback deadline. No labels,
descriptions, carrier disconnect data, or system-wide calls are read.

Sources: the [Android callback contract](https://developer.android.com/reference/android/telecom/CallControlCallback#onDisconnect(android.telecom.DisconnectCause,%20java.util.function.Consumer))
and [AOSP DisconnectCause code values](https://android.googlesource.com/platform/frameworks/base/+/master/telecomm/java/android/telecom/DisconnectCause.java).
The disposable emulator fixture uses a real Android value object, a
private synthetic Consumer, and a local Rust session, never a live call.


### Recheck the app communication route at callback delivery

`CommunicationAudioSession::observe_route_notification` verifies the
exact retained listener instance, the route generation captured after
registration, and a healthy active session before
using the argument. It keeps the notified route category separate from
a fresh `AudioManager.getCommunicationDevice` readback. Their private
short-lived Android ID and exact type are used only to tell whether the
notification still describes the current route. Confirmation of the
app's own request remains based on the fresh readback, not a delayed
event or a matching speaker category. A reused Java listener cannot validate an
older generation. This neither changes audio routing
nor reports hardware activity.

See the
[public API 31 listener](https://developer.android.com/reference/android/media/AudioManager.OnCommunicationDeviceChangedListener)
and [AOSP AudioManager listener dispatch](https://android.googlesource.com/platform/frameworks/base/+/master/media/java/android/media/AudioManager.java).
The CheckJNI fixture compares distinct synthetic same-type device values,
an unexpected listener instance, a null notification, and loss of focus.
The Android ART fixture checks the real platform signatures without
registering a listener or touching audio. Neither fixture exercises a live
route change.

### Retain the focus listener and its session generation

`focus_callback_token` captures an app session's focus generation.
JNI adapters should pass that saved token and the actual retained
listener receiver to `observe_focus_notification`. A closed session,
unregistered request, different Java listener, or previous generation
cannot change eligibility for app audio. The adapter must carry the
generation assigned to that callback, not read the latest token on
delivery. This does not claim app audio is audible, observe any
other application's focus, or start/answer a call.

See [Android's delayed-focus callback contract](https://developer.android.com/media/optimize/audio-focus)
and [AOSP AudioManager's focus dispatcher](https://android.googlesource.com/platform/frameworks/base/+/master/media/java/android/media/AudioManager.java).
The synthetic CheckJNI test covers an event before registration, wrong
listener, valid loss and gain, post-close delivery, and reuse of the same
fixture listener with an earlier token, without actual audio focus changes.

### Bound deferred acknowledgements to the callback that owns them

On Android, capture a `VoipAckBudget` at callback entry and bind it to
the exact pending platform transition before deferring app work. A budget
can be attached once and cannot be moved from another call or transition.
The local elapsed clock is `CLOCK_BOOTTIME`, including suspend. Rust checks
it before preparing JNI arguments and again immediately before invoking
`Consumer.accept`. If the cutoff is reached or the clock read fails, Rust
does not invoke that Consumer, retires the transition as uncertain, and
requires app reconciliation. Dropping a handshake still sends nothing.
For existing clients, an unbound handshake continues to rely on the
adapter's own timing check.

The budget is local, not a measurement of Android's remaining time.
Android documents a five-second callback timeout, and AOSP schedules
server-side callback transactions independently of the client's executor.
A local budget must leave time for dispatch and is not a guarantee of
acceptance by Telecom. See [CallControlCallback](https://developer.android.com/reference/android/telecom/CallControlCallback)
and [AOSP's Telecom callback transaction dispatch](https://android.googlesource.com/platform/packages/services/Telecomm/+/e20864c052e3eea526f91f4145f50e2d6dcda893/src/com/android/server/telecom/TransactionalServiceWrapper.java).
The fixture uses only synthetic sessions and one private Java consumer;
it never starts or answers a call.

For an adapter that defers work without a completion callback,
`ack_timer_deadline` exposes a typed absolute cutoff for the existing
native BootTime timer. On wake, `retire_expired_budget` checks that
the same request is still pending before retiring it, without a JNI
call. An early wake is not expiry and cannot change call state.

### Permanent focus loss cannot silently reopen app audio

Transient loss pauses eligibility; an exact later gain can resume this
app's existing request. Permanent `AUDIOFOCUS_LOSS` instead closes the
output gate and marks the exact retained resources for explicit cleanup.
A delayed gain from that same listener cannot reopen it. After closing,
only an explicit fresh session can request focus again. Explicit close
also revokes the local output gate before Java cleanup, even when Android
refuses cleanup and the caller must retry with the same retained objects.
`AudioSessionState::may_feed_owned_output` reads that conservative gate;
it does not start a stream, check hardware audibility, or grant metadata
access beyond the existing app session.

See [Android's permanent loss contract](https://developer.android.com/media/optimize/audio-focus#permanent-loss)
and [AOSP focus stack treatment](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-release/services/core/java/com/android/server/audio/MediaFocusControl.java).
The synthetic CheckJNI audio manager exercises transient recovery, a
late gain after permanent loss, a fresh generation, and cleanup refusal
without opening a stream, microphone, or actual call.


### Read this app's dialer role without requesting it

`Env::app_dialer_role_state` reads the calling app's current
`ROLE_DIALER` state from its own Context. It distinguishes pre-API-29,
a missing RoleManager, an unavailable dialer role, an available role
not held, and a held role. The calls are read-only, non-atomic
observations. They do not assess dialer eligibility or permissions,
identify any other role holder, change defaults, start role UI, or
place a call. Use only the app's own Context for its current user.

[Android RoleManager](https://developer.android.com/reference/android/app/role/RoleManager)
defines role availability and whether the calling application holds
the role. [Android 35 framework source](https://android.googlesource.com/platform/prebuilts/fullsdk/sources/+/refs/heads/androidx-xr-arcore-release/android-35/android/app/role/RoleManager.java)
shows the call is scoped to the Context package. The disposable
Android fixture compares Rust JNI with the public Java read, rejects
a non-Context object, and verifies that the app was not made a dialer.


`Env::device_telecom_features` reads three static public system
feature declarations from PackageManager. Legacy `FEATURE_TELEPHONY`
only indicates support for telephony radio/data; it does not stand in
for the API 33 split `FEATURE_TELECOM` and
`FEATURE_TELEPHONY_CALLING`, which are each reported independently.
Before API 33 those two names are marked not defined, not falsely
absent. These declarations are not the app's role, permissions, or a
live account, SIM, network, or call status. See the official
[PackageManager feature reference](https://developer.android.com/reference/android/content/pm/PackageManager#FEATURE_TELEPHONY_CALLING).
The Android disposable fixture compares the result to the SDK read
without opening Telecom or Telephony services.

### Inspect the format profiles of one own communication route

`CommunicationAudioSession::route_output_profiles` accepts only a token
from this app's current session generation and matches it against the
platform's current route list by ephemeral device ID and category.
Two outputs with the same category can report different profiles.
Old-session tokens cannot inspect a newer session. A route may disappear
or change after lookup; the result is advisory, not route selection or
hardware configuration.

The API 31+ lookup reuses the same bounded connected-output profile
decoder. It does not request focus, change mode, choose a route,
register a call, or start playback or capture. The CheckJNI fixture
uses two same-kind synthetic choices with disjoint rates and checks the
old token is rejected without making these other audio changes.

For ordinary Rust PCM, use `AudioProfileRequest::for_pcm::<i16>` or
`::<f32>` with an explicit rate and `OutputChannelLayout`. This converts
sample types to framework encoding constants, which are not the AAudio
format enum, and shifts only known output position bits to the framework
namespace. Equal channel counts (for example, side versus back 5.1) do
not match each other; a channel index mask is never substituted. A
matching profile is an advertisement, not an AAudio open or direct
hardware-path guarantee. See the [AAudio channel mask docs](https://developer.android.com/ndk/reference/group/audio)
and the [Android 15 AudioFormat conversion](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/media/java/android/media/AudioFormat.java#L688-L705).

### Generate the communication-device listener in Rust

Use `communication_route_listener_spec` in the app build and
`Env::bind_communication_route_listener_class` with that exact trusted
artifact and an app-owned loader. This supplies Android's one
`onCommunicationDeviceChanged(AudioDeviceInfo)` method with a typed
JNI receiver and nullable device argument; no handwritten Java
listener is required. The generated class has no instance state.
Keep your callback native code and exact app-owned registration alive
as required by the existing session adapter; capture the original
session generation when forwarding the event. Binding does not
register the listener, request focus, change routing or capture audio.

See [AudioManager's listener](https://developer.android.com/reference/android/media/AudioManager.OnCommunicationDeviceChangedListener)
and [Android 15 AudioManager](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/media/java/android/media/AudioManager.java).
The ART fixture tests callback argument shapes by direct invocation and
verifies that Android accepts listener registration/removal on the same
object. It does not generate a route change or test real phone audio.

The matching `audio_focus_listener_spec` and
`Env::bind_audio_focus_listener_class` remove the handwritten class from
the other half of an app-owned focus session. The single native callback
receives the exact Java receiver and the signed focus value unchanged.
Use the session's saved token and receiver rather than attaching a stale
callback to a newer focus request. Binding does not request or abandon
audio focus. The disposable ART fixture builds, but never submits, an
AudioFocusRequest containing the generated object, and verifies positive,
negative, and unrecognized signed callback values by direct invocation.

See [AudioManager focus callback](https://developer.android.com/reference/android/media/AudioManager.OnAudioFocusChangeListener)
and [Android 15 AudioFocusRequest](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/media/java/android/media/AudioFocusRequest.java#L405-L412).

### Classify incoming dial-screen prefills

`ActivityIntent::incoming_plain_dial` inspects this app's received
`ACTION_DIAL` only and returns a redacted, owned plain number for the
app to display. No-data, unsupported data and unrelated actions
(including `ACTION_CALL`) stay distinct. An opaque `tel:` URI may
contain percent-encoded ASCII digits or a leading +; Android decodes it
once, after a small bound on the encoded payload, and Rust then applies
the existing plain-ASCII number rules. Fragments, control characters,
separators that act as post-dial or service commands, nested percent
encoding and foreign URI schemes are not accepted.

Receiving or decoding an Intent does not authorize immediate dialing.
The API does not open an Activity, read contacts, initiate a call or
log a number. Use the explicit user action separately. See
[Android ACTION_DIAL](https://developer.android.com/reference/android/content/Intent#ACTION_DIAL)
and [Android 15 URI component decoding](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/net/Uri.java).

### Verify real focus delivery without playing sound

A dedicated foreground Activity in the disposable API 35 fixture uses
the generated listener for request A and a different app-owned
listener for transient request B. Both are in the tested app process.
The system, not a direct invocation in the fixture, must deliver A's
transient loss and then gain on the exact chosen Handler thread after
B relinquishes focus. The fixture explicitly abandons both requests
and consumes no microphone, route, call, playback, or real device data.
It has no cross-app or carrier-call claims.

This diagnostic runs only on the isolated emulator and observes Android
15's public [foreground audio focus requirement](https://developer.android.com/media/optimize/audio-focus#android-12)
rather than trying to relax eligibility checks. See [Android 15 focus stack](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/services/core/java/com/android/server/audio/MediaFocusControl.java#L319-L329)
and [listener Handler dispatch](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/media/java/android/media/AudioManager.java#L4057-L4074).

### App audio focus without entering communication mode

Use `MainThread::prepare_app_audio_focus` if your app needs an
AudioFocusRequest without changing Android's mode or communication route.
Choose typed gain, usage and content, plus deliberate delayed-gain and
ducking behavior. Preparation does not ask for focus. Request once when
the user starts the app feature, capture the exact callback token and
listener, and forward the app's own events to `observe`. A permanent
loss or an abandon attempt immediately stops accepting callbacks
through that request. Explicitly abandon the request even after Android
refuses or a JNI operation fails; the Java framework can retain its
local listener after submission fails. A refused abandon is retryable
with the same identity.

The test does not open playback, touch a microphone, update the audio
mode or route, or place a call. See [Android 15 foreground focus requirements](https://developer.android.com/media/optimize/audio-focus)
and [Android AudioFocusRequest.Builder](https://developer.android.com/reference/android/media/AudioFocusRequest.Builder).

The same focus-only owner can optionally attach its own native AAudio
gate. A grant makes an explicit arm eligible, not automatically ready.
The callback must acknowledge the new PCM era; stale audio is not
silently revived. Transient loss, duck requests and unknown codes
suspend this conservative gate, and a later gain still requires explicit
re-arm. Permanent loss or abandon retires it even if abandonment fails.
Apps implementing their own ducking need not attach the gate. The
disposable test opens but never starts its AAudio stream, so it verifies
request/gate state, not audible output or performance.

The isolated focus stack fixture then uses a distinct long-term request.
The first listener must receive permanent loss on its intended Handler;
after the replacement abandons focus it must not regain focus during the
bounded observation. See [Android 15 removal of definitively lost entries](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/services/core/java/com/android/server/audio/MediaFocusControl.java).
This is a same-app focus stack test; it does not play or record audio.

### Advisory AAudio performance preference

An app can request no preference, power saving or low latency for one
owned native output. Existing calls still prefer low latency. Android
negotiates the actual mode; use `OutputFormat::negotiated_performance`
rather than assuming the request was granted. Unknown return codes remain
observable, and this callback output doesn't request offloaded playback.
The API 35 fixture checks that a stream requested and negotiated no
special preference without starting playback. It does not measure latency
or power. See the [public AAudio builder/getter contract](https://developer.android.com/ndk/reference/group/audio#aaudiostreambuilder_setperformancemode).
