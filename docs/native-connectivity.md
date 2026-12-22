# Android default network callbacks

The explicit API-24+ `Vm::register_app_default_network` pairs Android's
default callback registration with `DefaultNetworkSubscription::unregister`.
The VM-owned token pins the original manager and initialized callback across
frames, and checks that an unregistering environment belongs to the same VM.
A local error before dispatch is retryable; a throwing dispatch returns an
uncertain result, and unregister is not automatically repeated. Retain the
token even when registration is uncertain and explicitly close it at the
app's lifecycle boundary; the Rust token's destructor only drops JNI
references. Deliver callbacks to the app's own generation-scoped receiver.
Queued Rust deliveries may outlive unregister and must be discarded when
closing that generation. Use a fresh callback object for a new registration.

`Env::network_availability_from_callback` uses only Android's supplied
capability object; never synchronously ask the manager for the current
network from a callback. The
[AOSP implementation](https://android.googlesource.com/platform/frameworks/base/+/android10-release/core/java/android/net/ConnectivityManager.java)
pairs a callback object with its request, dispatches on the framework's
handler, and implements explicit unregister. Host CheckJNI exercises
original-object pairing across attachments, permission/type denial and both
exception-after-effect cases using local stubs. The permission-free ART
fixture checks descriptors and permission refusal; it does not register a real
subscription or use the network. Capability parsing is covered by the
CheckJNI fixture, not by real callback delivery yet.
