# Private local NDK Binder
LutinRS owns a **private application-local scalar endpoint** with Android's
public API29 NDK Binder ABI. It defines a single fixed interface/transaction
schema, creates its own class/object, receives and writes exact typed parcel
fields, differentiates transport and app result, and owns all parcel and
Binder references. The public Rust interface never accepts or exposes a
foreign Binder handle, arbitrary transaction codes, system-service names,
global service manager access, or cross-process publication. The caller's
app-defined operation is a bounded scalar field in the fixed schema.

The NDK recommends avoiding parceling for known-local calls; the explicit
`call_direct` method calls the same handler without JNI, Binder, buffering,
or serialization. `call_serialized` tests the precise NDK contract against
the endpoint we just allocated, rather than pretending it is a performance
optimization for same-process use. Callback state is retained until the
last Binder reference and Rust endpoint release their own ownership. Panic
unwinding is caught at the native handler boundary where supported; app
handlers must not panic in abort-mode builds.

Sources: [Android NDK Binder public contract](https://developer.android.com/ndk/reference/group/ndk-binder)
and [pinned AOSP libbinder_ndk implementation](https://android.googlesource.com/platform/frameworks/native/+/738336992ab96296034c1e72a2df404f72550c40/libs/binder/ndk/ibinder.cpp).
The dynamic symbol set is fixed to the public API29 symbols and unavailable
on older systems, so the rest of LutinRS does not require API29 linking.
Four-ABI NDK declaration checks and the disposable emulator's own-object
scalar success/failure/teardown fixture verify the contract. No foreign
service interaction or privilege boundary is tested.


### Private native descriptor handoff

`app_fd_channel` creates an unnamed, app-owned Linux Unix sequence-packet
pair (no service registry or external peer). The protocol transfers exactly
one descriptor with `SCM_RIGHTS`, retains no caller buffer, and installs the
received owner with close-on-exec. The sender keeps its original descriptor;
both refer to the same open file description, so access policy and offset
coordination remain app responsibilities. Do not write through readiness
duplicates or change their socket options. The test hands off a synthetic
app socket descriptor and verifies data after the sender closes its original
reference, plus readiness from the app's native Looper.

See [Linux Unix socket descriptor ownership](https://man7.org/linux/man-pages/man7/unix.7.html)
and [Android's Bionic socket ABI](https://android.googlesource.com/platform/bionic/+/refs/heads/main/libc/include/sys/socket.h).
