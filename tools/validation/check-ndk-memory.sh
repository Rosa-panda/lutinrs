#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#define _GNU_SOURCE
#include <android/sharedmem.h>
#include <android/sharedmem_jni.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <pthread.h>
#include <sys/file.h>
#include <sys/statvfs.h>
#include <sys/resource.h>
#include <malloc.h>
_Static_assert(RLIMIT_NOFILE==7 && sizeof(struct rlimit64)==16
        && sizeof(((struct rlimit64*)0)->rlim_cur)==8, "getrlimit64 descriptor fields");
_Static_assert(RLIM64_INFINITY==~0ULL, "64-bit unlimited sentinel");
#include <sys/sendfile.h>
#include <fcntl.h>
#define BIONIC_IOCTL_NO_SIGNEDNESS_OVERLOAD 1
#include <sys/ioctl.h>
#include <unistd.h>
#include <linux/memfd.h>
#include <stddef.h>
#include <stdint.h>
#define TYPE(fn,sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn),sig),#fn " prototype")
_Static_assert(PROT_READ==1&&PROT_WRITE==2&&MAP_SHARED==1&&MAP_PRIVATE==2,"mapping flags");
_Static_assert(sizeof(off_t)==sizeof(void*),"native mmap offset width");
TYPE(prctl,int(*)(int,...));
TYPE(pthread_self,pthread_t(*)(void));
TYPE(pthread_getname_np,int(*)(pthread_t,char*,size_t));
_Static_assert(__builtin_types_compatible_p(pthread_t,long), "Bionic pthread_t ABI");
_Static_assert(PR_GET_NAME==16 && PR_SET_NAME==15 && sizeof(unsigned long)==sizeof(void*),
               "native current-thread diagnostic label ABI");
TYPE(ASharedMemory_create,int(*)(const char*,size_t));
TYPE(getrlimit64,int(*)(int,struct rlimit64*));
TYPE(mallinfo,struct mallinfo(*)(void));
_Static_assert(sizeof(struct mallinfo)==10*sizeof(size_t) &&
               offsetof(struct mallinfo,usmblks)==5*sizeof(size_t) &&
               offsetof(struct mallinfo,uordblks)==7*sizeof(size_t) &&
               offsetof(struct mallinfo,fordblks)==8*sizeof(size_t),
               "Bionic mallinfo layout");
_Static_assert(sizeof(off64_t)==8 && FALLOC_FL_KEEP_SIZE==1,"staging allocation ABI");
TYPE(fallocate64,int(*)(int,int,off64_t,off64_t));
TYPE(sendfile64,ssize_t(*)(int,int,off64_t*,size_t));
TYPE(pread64,ssize_t(*)(int,void*,size_t,off64_t));
TYPE(read,ssize_t(*)(int,void*,size_t));
_Static_assert(LOCK_EX==2 && LOCK_NB==4 && LOCK_UN==8,"local advisory file lease");
TYPE(flock,int(*)(int,int));
TYPE(fstatvfs,int(*)(int,struct statvfs*));
_Static_assert(ST_RDONLY==1 && sizeof(fsblkcnt_t)==sizeof(unsigned long) &&
               sizeof(fsfilcnt_t)==sizeof(unsigned long),"volume counter ABI");
_Static_assert(offsetof(struct statvfs,f_blocks)==2*sizeof(unsigned long) &&
               offsetof(struct statvfs,f_bavail)==4*sizeof(unsigned long) &&
               offsetof(struct statvfs,f_flag)==9*sizeof(unsigned long),
               "descriptor volume offsets");
_Static_assert(sizeof(struct statvfs)==(sizeof(unsigned long)==8 ? 112 : 44),
               "descriptor volume layout");
_Static_assert(SPLICE_F_NONBLOCK==2,"pipe transfer flag");
TYPE(splice,ssize_t(*)(int,off64_t*,int,off64_t*,size_t,unsigned int));
#if __ANDROID_API__ >= 27
TYPE(ASharedMemory_dupFromJava,int(*)(JNIEnv*,jobject));
#endif
#if __ANDROID_API__ >= 30
TYPE(memfd_create,int(*)(const char*,unsigned));
TYPE(getpagesize,int(*)(void));
TYPE(fcntl,int(*)(int,int,...));
TYPE(ioctl,int(*)(int,int,...));
_Static_assert(F_GETPIPE_SZ==1032 && F_SETPIPE_SZ==1031 && FIONREAD==0x541b, "pipe occupancy commands");
_Static_assert(F_GETFD==1 && FD_CLOEXEC==1,"descriptor-only inheritance flags");
_Static_assert(MFD_CLOEXEC==1 && MFD_NOEXEC_SEAL==8,"memfd flags");
_Static_assert(F_ADD_SEALS==1033 && F_GET_SEALS==1034 && F_SEAL_SEAL==1 && F_SEAL_SHRINK==2 &&
               F_SEAL_GROW==4 && F_SEAL_WRITE==8 && F_SEAL_EXEC==0x20,"full immutable memfd seals");
#endif
TYPE(ASharedMemory_getSize,size_t(*)(int));
TYPE(ASharedMemory_setProt,int(*)(int,int));
TYPE(mmap,void*(*)(void*,size_t,int,int,int,off_t));
TYPE(munmap,int(*)(void*,size_t));
TYPE(madvise,int(*)(void*,size_t,int));
_Static_assert(MADV_DONTNEED==4, "advisory mapping flag");
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26 aarch64-linux-android27 armv7a-linux-androideabi27 i686-linux-android27 x86_64-linux-android27 aarch64-linux-android30 armv7a-linux-androideabi30 i686-linux-android30 x86_64-linux-android30; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'ASharedMemory/mmap ABI matched: %s\n' "$triple"
done
