#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <dlfcn.h>
#include <unistd.h>
#include <android/binder_ibinder.h>
#include <android/binder_ibinder_jni.h>
#include <android/binder_parcel.h>
#include <android/binder_status.h>
#define TYPE(fn,sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn),sig),#fn " prototype")
_Static_assert(sizeof(transaction_code_t)==4 && sizeof(binder_flags_t)==4 && sizeof(binder_status_t)==4,"Binder integer ABI");
_Static_assert(FIRST_CALL_TRANSACTION==1 && STATUS_PERMISSION_DENIED==-1 && STATUS_BAD_VALUE==-22 && STATUS_UNKNOWN_TRANSACTION==-74 && STATUS_FAILED_TRANSACTION==(-2147483647-1+2),"Binder constants");
_Static_assert(__builtin_types_compatible_p(AIBinder_Class_onCreate,void*(*)(void*)),"create callback");
_Static_assert(__builtin_types_compatible_p(AIBinder_Class_onDestroy,void(*)(void*)),"destroy callback");
_Static_assert(__builtin_types_compatible_p(AIBinder_Class_onTransact,binder_status_t(*)(AIBinder*,transaction_code_t,const AParcel*,AParcel*)),"private protocol callback");
TYPE(AIBinder_Class_define,AIBinder_Class*(*)(const char*,AIBinder_Class_onCreate,AIBinder_Class_onDestroy,AIBinder_Class_onTransact));
TYPE(AIBinder_new,AIBinder*(*)(const AIBinder_Class*,void*));
TYPE(AIBinder_decStrong,void(*)(AIBinder*));
TYPE(AIBinder_getClass,const AIBinder_Class*(*)(AIBinder*));
TYPE(AIBinder_getCallingPid,pid_t(*)(void));
TYPE(getpid,pid_t(*)(void));
TYPE(AIBinder_fromJavaBinder,AIBinder*(*)(JNIEnv*,jobject));
TYPE(AIBinder_toJavaBinder,jobject(*)(JNIEnv*,AIBinder*));
TYPE(AIBinder_isRemote,bool(*)(const AIBinder*));
TYPE(AIBinder_isAlive,bool(*)(const AIBinder*));
TYPE(AIBinder_Weak_new,AIBinder_Weak*(*)(AIBinder*));
TYPE(AIBinder_Weak_delete,void(*)(AIBinder_Weak*));
TYPE(AIBinder_Weak_promote,AIBinder*(*)(AIBinder_Weak*));
#if defined(__LP64__)
_Static_assert(RTLD_NOW == 2, "LP64 dlopen flag");
#else
_Static_assert(RTLD_NOW == 0, "LP32 dlopen flag");
#endif
TYPE(AIBinder_getUserData,void*(*)(AIBinder*));
TYPE(AIBinder_prepareTransaction,binder_status_t(*)(AIBinder*,AParcel**));
TYPE(AIBinder_transact,binder_status_t(*)(AIBinder*,transaction_code_t,AParcel**,AParcel**,binder_flags_t));
TYPE(AParcel_delete,void(*)(AParcel*));
_Static_assert(__builtin_types_compatible_p(AParcel_byteArrayAllocator,bool(*)(void*,int32_t,int8_t**)), "ABI for bounded byte-array allocator");
TYPE(AParcel_writeByteArray,binder_status_t(*)(AParcel*,const int8_t*,int32_t));
TYPE(AParcel_readByteArray,binder_status_t(*)(const AParcel*,void*,AParcel_byteArrayAllocator));
TYPE(AParcel_writeParcelFileDescriptor,binder_status_t(*)(AParcel*,int));
TYPE(AParcel_readParcelFileDescriptor,binder_status_t(*)(const AParcel*,int*));
TYPE(AParcel_writeInt32,binder_status_t(*)(AParcel*,int32_t));
TYPE(AParcel_writeInt64,binder_status_t(*)(AParcel*,int64_t));
TYPE(AParcel_readInt32,binder_status_t(*)(const AParcel*,int32_t*));
TYPE(AParcel_readInt64,binder_status_t(*)(const AParcel*,int64_t*));
C
for triple in aarch64-linux-android29 armv7a-linux-androideabi29 i686-linux-android29 x86_64-linux-android29; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'Private local Binder ABI matched: %s\n' "$triple"
done
