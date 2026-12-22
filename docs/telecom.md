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
after attempted invocation marks the transition uncertain. The future
CallControl adapter must still retain exact app-owned control identity,
separate events from requests, and use independent
endpoint observation and user-consented routing. On timeout do not report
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
