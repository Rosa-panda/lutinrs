# Private local NDK Binder
LutinRS owns a **private application-local endpoint** with Android's
public API29 NDK Binder ABI. It defines fixed internal transaction schemas,
creates its own class/object, receives and writes exact typed parcel fields,
differentiates transport and app result, and owns all parcel and Binder
references. Scalar handling is the default; richer schemas are opt-in. The public Rust interface never accepts or exposes a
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


The [AOSP input transport](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/android15-release/libs/input/InputTransport.cpp)
also requests nonblocking behavior on each socket operation. LutinRS does
so even though the channel is created nonblocking: a readiness duplicate
shares file status flags with its receiver. The
[Linux Unix-socket contract](https://man7.org/linux/man-pages/man7/unix.7.html)
closes rights that do not fit; LutinRS closes the installed descriptors before
returning an error. The local kernel regression sends test-only packets
with a wrong marker and oversized rights data. EOF on the synthetic peer
confirms the copies did not survive rejection.

### Weak lifecycle for owned endpoints

`AppLocalBinder::downgrade` uses the native API29 weak contract. A weak
owner may be retained without keeping the endpoint or Rust handler alive.
`upgrade` promotes only that native object and holds the one strong
reference issued by Android until Drop. After all strong owners go
away, a new endpoint cannot satisfy the old weak reference. Both stay
on the existing control-thread ownership model; no raw pointer, peer
lookup, remote Binder, death notification or service is exposed.

The [public NDK weak-reference contract](https://developer.android.com/ndk/reference/group/ndk-binder#aibinder_weak_promote)
and [pinned AOSP implementation](https://android.googlesource.com/platform/frameworks/native/+/738336992ab96296034c1e72a2df404f72550c40/libs/binder/ndk/ibinder.cpp)
describe the separate weak allocation and strong reference from promotion.
The Android smoke test dispatches through a promoted endpoint after
dropping the original, then checks handler destruction and weak expiry
before and after creating a different endpoint.


### Owned descriptor on the private local parcel

`new_with_fd_handler` opts into one additional fixed-schema private
transaction. The caller lends a valid `BorrowedFd`; the NDK writes a
descriptor duplicate into the parcel and a successful non-null read
creates an independent `OwnedFd` for the Rust handler. The caller
keeps ownership. These handles can still share open-file state such
as the offset; this is not reopening a file or copying its content.
The scalar-only endpoint remains descriptor-disabled. No lookup,
service publication, foreign Binder, or arbitrary transaction is added.

See the [public NDK Binder parcel ownership contract](https://developer.android.com/ndk/reference/group/ndk-binder#aparcel_readparcelfiledescriptor)
and [AOSP's duplicate-on-write implementation](https://android.googlesource.com/platform/frameworks/native/+/master/libs/binder/ndk/parcel.cpp).
The Android fixture uses a same-process socket pair and verifies a
different descriptor number, actual bytes, error propagation, and
original-handle usability after the Binder is closed.


### Bounded byte payloads without arbitrary parcels

The endpoint builder can independently opt into a fixed byte-array
schema. The caller's size is checked before parcel creation, and a
synchronous NDK byte-array allocator independently checks the received
length before reserving memory. Empty is supported; null is not part of
this schema. The handler borrows bytes only after the platform reads
them successfully. Its data cannot outlive that callback without an
application-owned copy. This is not a zero-copy claim: the NDK still
serializes and deserializes its parcel.

See [Android's allocator contract](https://developer.android.com/ndk/reference/group/ndk-binder#aparcel_bytearrayallocator)
and [AOSP's length and callback handling](https://android.googlesource.com/platform/frameworks/native/+/master/libs/binder/ndk/parcel.cpp).
The app-only emulator fixture checks high-bit bytes, empty payload,
over-budget refusal before dispatch, nonzero application errors and
continued scalar support.

`with_byte_reply_handler` adds a separate request/reply schema with
independent limits in both directions. The response envelope preserves
a nonzero application error separately from the transport's response
size error. An over-budget response is never written to the native parcel,
and the caller checks the declared size again before allocating.
`exchange_bytes` returns owned bytes, valid after the parcel or endpoint
is dropped. The transport bounds don't constrain work within your handler.
The emulator checks empty and binary replies, different request and
response limits, oversized reply rejection, ownership and application status.

`exchange_bytes_into` reuses caller-provided `MaybeUninit<u8>` storage
for a successful bounded same-process reply. The public
[NDK AParcel_readByteArray](https://developer.android.com/ndk/reference/group/ndk-binder#aparcel_readbytearray)
allocator sees the length first and refuses a destination that is too
small before providing a writable pointer. The borrowed reply is only the
initialized prefix after a successful read. The unused tail never becomes
part of the reply, and no bytes are promised on error. It avoids allocating
a Rust reply vector; it does not remove Binder parcel serialization.

The separate opt-in `exchange_sealed_memory` protocol carries only
immutable anonymous descriptors, not paths or payload bytes. The local
client and handler check complete kernel seals and the same configured
length limit after reading each duplicated descriptor. The reply can
outlive its parcel, endpoint and request. The fixture also verifies a
handler rejection and an over-budget reply. This is app-owned same-process
Binder, not an endpoint discovery or cross-application protocol.

These private handlers execute synchronously on the caller thread, even
on the serialized path. A byte or descriptor budget does not cap handler
run time. Do not hold a lock the handler may re-enter or run unbounded
work on the UI thread. Caller-storage replies avoid a Rust vector only
at the receiver; allocations in the handler and Android Parcel encoding
still apply. If the job only needs to move to a worker in this process,
use the app's normal Rust scheduling rather than a local Binder call.
The fixture compares exact caller and handler thread identity and checks
the handler completed before the call returned.
See [Android's local Binder threading rules](https://developer.android.com/develop/background-work/services/aidl#Defining).
