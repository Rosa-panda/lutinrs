# Private application service binding

The Rust state machine tracks one attempt by a fresh ID. It is not an
Android bind implementation yet. The direct JNI adapter should use an
explicit intent restricted to its own package and an enabled,
non-exported service, retain the exact Context and ServiceConnection
pair, and enter Java without holding the Rust callback-state lock.
Foreign packages, service scanning and background-start exceptions are
not part of the contract.

Accepted submission is not evidence of a connected service. A callback
can arrive before the result is recorded, a normal disconnect may
reconnect, but null binding and binding death require retiring the
connection. The platform contract requires unbind even when bind
returns false. An exception is not proof no dispatcher exists, and the
adapter must deal with its pending exception before explicitly resolving
cleanup. Release is one-shot, and an uncertain release never makes the
attempt reusable. Desktop tests cover these state transitions only.

References: [Android Context bind and unbind contracts](https://developer.android.com/reference/android/content/Context),
[ServiceConnection callback contract](https://developer.android.com/reference/android/content/ServiceConnection)
and [Android 15 ContextImpl](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/app/ContextImpl.java).

The read-only preflight uses an explicit app Intent and one
`PackageManager.resolveService(Intent, int)` call. It treats null as
unavailable, checks the exact returned package and class, and keeps
disabled and exported distinct from private/ready. It does not call
bindService. See [PackageManager resolveService](https://developer.android.com/reference/android/content/pm/PackageManager#resolveService(android.content.Intent,%20int)).
The isolated instrumentation package declares one inert private Service
alongside the existing protected Telecom fixture. The preflight checks the
private exact class, rejects the exported class, preserves a missing result,
and rejects another package before querying Android. Neither service is
started or bound by this test.
