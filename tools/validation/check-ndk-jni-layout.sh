#!/usr/bin/env sh
# Verification only: compile header assertions, not a runtime dependency.
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME to a Linux-hosted Android NDK}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <stddef.h>
#include <jni.h>
#include <android/bitmap.h>
_Static_assert(sizeof(AndroidBitmapInfo)==20 && offsetof(AndroidBitmapInfo,format)==12 &&
               offsetof(AndroidBitmapInfo,flags)==16 && ANDROID_BITMAP_FORMAT_RGBA_8888==1 &&
               (uint32_t)ANDROID_BITMAP_FLAGS_IS_HARDWARE==0x80000000u,
               "NDK Bitmap info ABI");
_Static_assert(__builtin_types_compatible_p(__typeof__(&AndroidBitmap_getInfo),
               int (*)(JNIEnv*,jobject,AndroidBitmapInfo*)), "AndroidBitmap_getInfo type");
_Static_assert(__builtin_types_compatible_p(__typeof__(&AndroidBitmap_lockPixels),
               int (*)(JNIEnv*,jobject,void**)), "AndroidBitmap_lockPixels type");
_Static_assert(__builtin_types_compatible_p(__typeof__(&AndroidBitmap_unlockPixels),
               int (*)(JNIEnv*,jobject)), "AndroidBitmap_unlockPixels type");
#if __ANDROID_API__ >= 30
_Static_assert(__builtin_types_compatible_p(__typeof__(&AndroidBitmap_getHardwareBuffer),
               int (*)(JNIEnv*,jobject,AHardwareBuffer**)), "AndroidBitmap_getHardwareBuffer type");
#endif
#include <stddef.h>
_Static_assert(offsetof(struct JNINativeInterface, GetObjectRefType)==232*sizeof(void*),
               "JNI reference-kind slot");
_Static_assert(sizeof(jobjectRefType)==4 && JNILocalRefType==1 && JNIGlobalRefType==2,
               "JNI reference-kind ABI");
_Static_assert(__builtin_types_compatible_p(
                   __typeof__(((struct JNINativeInterface*)0)->GetObjectRefType),
                   jobjectRefType (*)(JNIEnv*, jobject)), "JNI GetObjectRefType prototype");
_Static_assert(sizeof(jint) == 4, "JNI integer width");
_Static_assert(sizeof(jboolean) == 1, "JNI boolean width");
_Static_assert(offsetof(struct JNINativeInterface, GetVersion) == 4 * sizeof(void *), "GetVersion slot");
_Static_assert(offsetof(struct JNINativeInterface, ExceptionCheck) == 228 * sizeof(void *), "ExceptionCheck slot");
_Static_assert(offsetof(struct JNINativeInterface, GetDirectBufferAddress) == 230 * sizeof(void *), "GetDirectBufferAddress slot");
_Static_assert(offsetof(struct JNINativeInterface, GetDirectBufferCapacity) == 231 * sizeof(void *), "GetDirectBufferCapacity slot");
_Static_assert(__builtin_types_compatible_p(__typeof__(((struct JNINativeInterface*)0)->GetDirectBufferAddress), void* (*)(JNIEnv*, jobject)), "GetDirectBufferAddress type");
_Static_assert(__builtin_types_compatible_p(__typeof__(((struct JNINativeInterface*)0)->GetDirectBufferCapacity), jlong (*)(JNIEnv*, jobject)), "GetDirectBufferCapacity type");
_Static_assert(__builtin_types_compatible_p(__typeof__(((struct JNINativeInterface*)0)->GetVersion), jint (*)(JNIEnv*)), "GetVersion type");
_Static_assert(__builtin_types_compatible_p(__typeof__(((struct JNINativeInterface*)0)->ExceptionCheck), jboolean (*)(JNIEnv*)), "ExceptionCheck type");
#define JNI_SLOT(name, index) _Static_assert(offsetof(struct JNINativeInterface, name) == index * sizeof(void *), #name " slot")
#define JNI_TYPE(name, type) _Static_assert(__builtin_types_compatible_p(__typeof__(((struct JNINativeInterface*)0)->name), type), #name " type")
JNI_SLOT(FindClass, 6);
JNI_SLOT(Throw, 13);
JNI_SLOT(ExceptionOccurred, 15);
JNI_SLOT(ExceptionClear, 17);
JNI_SLOT(NewGlobalRef, 21);
JNI_SLOT(DeleteGlobalRef, 22);
JNI_SLOT(DeleteLocalRef, 23);
JNI_SLOT(IsSameObject, 24);
JNI_SLOT(NewLocalRef, 25);
JNI_SLOT(NewWeakGlobalRef, 226);
JNI_SLOT(DeleteWeakGlobalRef, 227);
JNI_SLOT(AllocObject, 27);
JNI_SLOT(NewObjectA, 30);
JNI_SLOT(IsInstanceOf, 32);
JNI_SLOT(GetMethodID, 33);
JNI_SLOT(CallObjectMethodA, 36);
JNI_SLOT(CallBooleanMethodA, 39);
JNI_SLOT(CallIntMethodA, 51);
JNI_SLOT(CallLongMethodA, 54);
JNI_SLOT(CallFloatMethodA, 57);
JNI_SLOT(CallDoubleMethodA, 60);
JNI_SLOT(CallVoidMethodA, 63);
JNI_SLOT(GetFieldID, 94);
JNI_SLOT(GetObjectField, 95);
JNI_SLOT(GetBooleanField, 96);
JNI_SLOT(GetIntField, 100);
JNI_SLOT(GetLongField, 101);
JNI_SLOT(GetFloatField, 102);
JNI_SLOT(CallStaticIntMethodA, 131);
JNI_SLOT(CallStaticLongMethodA, 134);
JNI_SLOT(CallStaticFloatMethodA, 137);
JNI_SLOT(GetStaticFieldID, 144);
JNI_SLOT(GetStaticObjectField, 145);
JNI_SLOT(GetStaticIntField, 150);
JNI_SLOT(NewString, 163);
JNI_SLOT(GetStringLength, 164);
JNI_SLOT(NewStringUTF, 167);
JNI_SLOT(GetStringRegion, 220);
JNI_SLOT(GetStaticMethodID, 113);
JNI_SLOT(CallStaticObjectMethodA, 116);
JNI_SLOT(GetArrayLength, 171);
JNI_SLOT(NewObjectArray, 172);
JNI_SLOT(GetObjectArrayElement, 173);
JNI_SLOT(SetObjectArrayElement, 174);
JNI_SLOT(NewByteArray, 176);
JNI_SLOT(NewIntArray, 179);
JNI_SLOT(GetCharArrayRegion, 201);
JNI_SLOT(GetShortArrayRegion, 202);
JNI_SLOT(GetIntArrayRegion, 203);
JNI_SLOT(SetCharArrayRegion, 209);
JNI_SLOT(SetShortArrayRegion, 210);
JNI_SLOT(SetIntArrayRegion, 211);
JNI_SLOT(NewLongArray, 180);
JNI_SLOT(NewFloatArray, 181);
JNI_SLOT(GetLongArrayRegion, 204);
JNI_SLOT(GetFloatArrayRegion, 205);
JNI_SLOT(GetDoubleArrayRegion, 206);
JNI_SLOT(SetLongArrayRegion, 212);
JNI_SLOT(SetFloatArrayRegion, 213);
JNI_SLOT(SetDoubleArrayRegion, 214);
JNI_SLOT(GetBooleanArrayRegion, 199);
JNI_SLOT(GetByteArrayRegion, 200);
JNI_SLOT(SetBooleanArrayRegion, 207);
JNI_SLOT(SetByteArrayRegion, 208);
JNI_SLOT(RegisterNatives, 215);
JNI_SLOT(GetJavaVM, 219);
_Static_assert(offsetof(struct JNIInvokeInterface, AttachCurrentThread) == 4 * sizeof(void *), "AttachCurrentThread slot");
_Static_assert(offsetof(struct JNIInvokeInterface, DetachCurrentThread) == 5 * sizeof(void *), "DetachCurrentThread slot");
_Static_assert(__builtin_types_compatible_p(__typeof__(((struct JNIInvokeInterface*)0)->AttachCurrentThread), jint (*)(JavaVM*, JNIEnv**, void*)), "AttachCurrentThread type");
_Static_assert(__builtin_types_compatible_p(__typeof__(((struct JNIInvokeInterface*)0)->DetachCurrentThread), jint (*)(JavaVM*)), "DetachCurrentThread type");
_Static_assert(offsetof(struct JNIInvokeInterface, GetEnv) == 6 * sizeof(void *), "GetEnv slot");
_Static_assert(__builtin_types_compatible_p(__typeof__(((struct JNIInvokeInterface*)0)->GetEnv), jint (*)(JavaVM*, void**, jint)), "GetEnv type");
JNI_TYPE(FindClass, jclass (*)(JNIEnv*, const char*));
JNI_TYPE(Throw, jint (*)(JNIEnv*, jthrowable));
JNI_TYPE(ExceptionOccurred, jthrowable (*)(JNIEnv*));
JNI_TYPE(ExceptionClear, void (*)(JNIEnv*));
JNI_TYPE(NewGlobalRef, jobject (*)(JNIEnv*, jobject));
JNI_TYPE(DeleteGlobalRef, void (*)(JNIEnv*, jobject));
JNI_TYPE(DeleteLocalRef, void (*)(JNIEnv*, jobject));
JNI_TYPE(IsSameObject, jboolean (*)(JNIEnv*, jobject, jobject));
JNI_TYPE(NewLocalRef, jobject (*)(JNIEnv*, jobject));
JNI_TYPE(NewWeakGlobalRef, jweak (*)(JNIEnv*, jobject));
JNI_TYPE(DeleteWeakGlobalRef, void (*)(JNIEnv*, jweak));
JNI_TYPE(AllocObject, jobject (*)(JNIEnv*, jclass));
JNI_TYPE(NewObjectA, jobject (*)(JNIEnv*, jclass, jmethodID, const jvalue*));
JNI_TYPE(IsInstanceOf, jboolean (*)(JNIEnv*, jobject, jclass));
JNI_TYPE(GetMethodID, jmethodID (*)(JNIEnv*, jclass, const char*, const char*));
JNI_TYPE(CallObjectMethodA, jobject (*)(JNIEnv*, jobject, jmethodID, const jvalue*));
JNI_TYPE(CallBooleanMethodA, jboolean (*)(JNIEnv*, jobject, jmethodID, const jvalue*));
JNI_TYPE(CallIntMethodA, jint (*)(JNIEnv*, jobject, jmethodID, const jvalue*));
JNI_TYPE(CallLongMethodA, jlong (*)(JNIEnv*, jobject, jmethodID, const jvalue*));
JNI_TYPE(CallFloatMethodA, jfloat (*)(JNIEnv*, jobject, jmethodID, const jvalue*));
JNI_TYPE(CallDoubleMethodA, jdouble (*)(JNIEnv*, jobject, jmethodID, const jvalue*));
JNI_TYPE(CallVoidMethodA, void (*)(JNIEnv*, jobject, jmethodID, const jvalue*));
JNI_TYPE(GetFieldID, jfieldID (*)(JNIEnv*, jclass, const char*, const char*));
JNI_TYPE(GetObjectField, jobject (*)(JNIEnv*, jobject, jfieldID));
JNI_TYPE(GetBooleanField, jboolean (*)(JNIEnv*, jobject, jfieldID));
JNI_TYPE(GetLongField, jlong (*)(JNIEnv*, jobject, jfieldID));
JNI_TYPE(GetIntField, jint (*)(JNIEnv*, jobject, jfieldID));
JNI_TYPE(GetFloatField, jfloat (*)(JNIEnv*, jobject, jfieldID));
JNI_TYPE(CallStaticIntMethodA, jint (*)(JNIEnv*, jclass, jmethodID, const jvalue*));
JNI_TYPE(CallStaticLongMethodA, jlong (*)(JNIEnv*, jclass, jmethodID, const jvalue*));
JNI_TYPE(CallStaticFloatMethodA, jfloat (*)(JNIEnv*, jclass, jmethodID, const jvalue*));
JNI_TYPE(GetStaticFieldID, jfieldID (*)(JNIEnv*, jclass, const char*, const char*));
JNI_TYPE(GetStaticObjectField, jobject (*)(JNIEnv*, jclass, jfieldID));
JNI_TYPE(GetStaticIntField, jint (*)(JNIEnv*, jclass, jfieldID));
JNI_TYPE(NewString, jstring (*)(JNIEnv*, const jchar*, jsize));
JNI_TYPE(GetStringLength, jsize (*)(JNIEnv*, jstring));
JNI_TYPE(GetStringRegion, void (*)(JNIEnv*, jstring, jsize, jsize, jchar*));
JNI_TYPE(NewStringUTF, jstring (*)(JNIEnv*, const char*));
_Static_assert(sizeof(jvalue) == 8, "jvalue width");
_Static_assert(_Alignof(jvalue) == _Alignof(jlong) && _Alignof(jvalue) == _Alignof(jdouble), "jvalue alignment");
JNI_TYPE(GetStaticMethodID, jmethodID (*)(JNIEnv*, jclass, const char*, const char*));
JNI_TYPE(CallStaticObjectMethodA, jobject (*)(JNIEnv*, jclass, jmethodID, const jvalue*));
JNI_TYPE(GetArrayLength, jsize (*)(JNIEnv*, jarray));
JNI_TYPE(NewObjectArray, jobjectArray (*)(JNIEnv*, jsize, jclass, jobject));
JNI_TYPE(GetObjectArrayElement, jobject (*)(JNIEnv*, jobjectArray, jsize));
JNI_TYPE(SetObjectArrayElement, void (*)(JNIEnv*, jobjectArray, jsize, jobject));
JNI_TYPE(NewByteArray, jbyteArray (*)(JNIEnv*, jsize));
JNI_TYPE(NewIntArray, jintArray (*)(JNIEnv*, jsize));
JNI_TYPE(GetCharArrayRegion, void (*)(JNIEnv*, jcharArray, jsize, jsize, jchar*));
JNI_TYPE(GetShortArrayRegion, void (*)(JNIEnv*, jshortArray, jsize, jsize, jshort*));
JNI_TYPE(GetIntArrayRegion, void (*)(JNIEnv*, jintArray, jsize, jsize, jint*));
JNI_TYPE(SetCharArrayRegion, void (*)(JNIEnv*, jcharArray, jsize, jsize, const jchar*));
JNI_TYPE(SetShortArrayRegion, void (*)(JNIEnv*, jshortArray, jsize, jsize, const jshort*));
JNI_TYPE(SetIntArrayRegion, void (*)(JNIEnv*, jintArray, jsize, jsize, const jint*));
JNI_TYPE(NewLongArray, jlongArray (*)(JNIEnv*, jsize));
JNI_TYPE(NewFloatArray, jfloatArray (*)(JNIEnv*, jsize));
JNI_TYPE(GetLongArrayRegion, void (*)(JNIEnv*, jlongArray, jsize, jsize, jlong*));
JNI_TYPE(GetFloatArrayRegion, void (*)(JNIEnv*, jfloatArray, jsize, jsize, jfloat*));
JNI_TYPE(GetDoubleArrayRegion, void (*)(JNIEnv*, jdoubleArray, jsize, jsize, jdouble*));
JNI_TYPE(SetLongArrayRegion, void (*)(JNIEnv*, jlongArray, jsize, jsize, const jlong*));
JNI_TYPE(SetFloatArrayRegion, void (*)(JNIEnv*, jfloatArray, jsize, jsize, const jfloat*));
JNI_TYPE(SetDoubleArrayRegion, void (*)(JNIEnv*, jdoubleArray, jsize, jsize, const jdouble*));
JNI_TYPE(GetBooleanArrayRegion, void (*)(JNIEnv*, jbooleanArray, jsize, jsize, jboolean*));
JNI_TYPE(GetByteArrayRegion, void (*)(JNIEnv*, jbyteArray, jsize, jsize, jbyte*));
JNI_TYPE(SetBooleanArrayRegion, void (*)(JNIEnv*, jbooleanArray, jsize, jsize, const jboolean*));
JNI_TYPE(SetByteArrayRegion, void (*)(JNIEnv*, jbyteArray, jsize, jsize, const jbyte*));
JNI_TYPE(GetJavaVM, jint (*)(JNIEnv*, JavaVM**));
JNI_TYPE(RegisterNatives, jint (*)(JNIEnv*, jclass, const JNINativeMethod*, jint));
_Static_assert(sizeof(JNINativeMethod) == 3 * sizeof(void *), "native table row width");
_Static_assert(offsetof(JNINativeMethod, name) == 0, "native method name");
_Static_assert(offsetof(JNINativeMethod, signature) == sizeof(void *), "native method signature");
_Static_assert(offsetof(JNINativeMethod, fnPtr) == 2 * sizeof(void *), "native method pointer");
C
for target in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26 aarch64-linux-android30 armv7a-linux-androideabi30 i686-linux-android30 x86_64-linux-android30; do
    "$bin/$target-clang" -x c -std=c11 -fsyntax-only "$src"
    printf 'JNI ABI matched: %s\n' "$target"
done
