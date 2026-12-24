# VM-owned weak object references

`Vm::keep_weak_instance` creates a weak global JNI reference from a
strong local app object. It does not keep the Java object reachable.
Use `VmWeakInstance::local` on an attached thread before using the
object. This single JNI operation either produces an independently
strong local reference or returns None if the VM supplied no reference
without a Java exception. A separate comparison to null is not used
because the collector could run between the check and use.

Explicit close and Drop use the matching DeleteWeakGlobalRef entry,
not DeleteGlobalRef. Already promoted locals remain independent of
the weak handle's lifetime. This does not unregister Android callbacks
or make Android UI objects callable from an arbitrary thread.

Host tests simulate cleared refs and pending exceptions to exercise the
distinction without forcing garbage collection. API 35 uses an
actual Application and checks a successful local promotion, weak
release, and exact object identity on the remaining local. The build
checks both JNI indexes and C signatures against four NDK ABIs.
See the [JNI weak reference specification](https://docs.oracle.com/en/java/javase/24/docs/specs/jni/functions.html#weak-global-references).
