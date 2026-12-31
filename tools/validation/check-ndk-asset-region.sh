#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#define BIONIC_IOCTL_NO_SIGNEDNESS_OVERLOAD 1
#include <android/asset_manager.h>
#include <type_traits>
#include <stdio.h>
#include <fcntl.h>
#include <sys/sendfile.h>
#include <sys/uio.h>
#include <sys/mman.h>
static_assert(PROT_READ==1 && MAP_PRIVATE==2);
static_assert(std::is_same_v<decltype(&mmap64),void*(*)(void*,size_t,int,int,int,off64_t)>);
static_assert(std::is_same_v<decltype(&munmap),int(*)(void*,size_t)>);
#include <unistd.h>
#include <errno.h>
#include <linux/fs.h>
#include <sys/ioctl.h>
#include <cstddef>
static_assert(std::is_same_v<decltype(&ioctl),int(*)(int,int,...)>);
static_assert(FICLONERANGE==0x4020940d && sizeof(file_clone_range)==32);
static_assert(offsetof(file_clone_range,src_fd)==0 && offsetof(file_clone_range,src_offset)==8
              && offsetof(file_clone_range,src_length)==16 && offsetof(file_clone_range,dest_offset)==24);
#include <linux/falloc.h>
static_assert(sizeof(off64_t)==8);
static_assert(POSIX_FADV_WILLNEED==3);
static_assert(std::is_same_v<decltype(&posix_fadvise64),int(*)(int,off64_t,off64_t,int)>);
static_assert(FALLOC_FL_KEEP_SIZE==1 && FALLOC_FL_PUNCH_HOLE==2);
static_assert(std::is_same_v<decltype(&fallocate64),int(*)(int,int,off64_t,off64_t)>);
static_assert(SEEK_DATA==3 && SEEK_HOLE==4);
static_assert(ENXIO==6 && EINVAL==22 && EOPNOTSUPP==95);
static_assert(std::is_same_v<decltype(&lseek64),off64_t(*)(int,off64_t,int)>);
static_assert(O_PATH==0x200000 && O_CLOEXEC==0x80000);
#if defined(__aarch64__) || defined(__arm__)
static_assert(O_NOFOLLOW==0x8000);
#else
static_assert(O_NOFOLLOW==0x20000);
#endif
static_assert(sizeof(iovec)==2*sizeof(void*));
static_assert(std::is_same_v<decltype(&preadv64),ssize_t(*)(int,const iovec*,int,off64_t)>);
static_assert(std::is_same_v<decltype(&AAssetManager_openDir),AAssetDir*(*)(AAssetManager*,const char*)>);
static_assert(std::is_same_v<decltype(&AAssetDir_getNextFileName),const char*(*)(AAssetDir*)>);
static_assert(std::is_same_v<decltype(&AAssetDir_rewind),void(*)(AAssetDir*)>);
static_assert(std::is_same_v<decltype(&AAssetDir_close),void(*)(AAssetDir*)>);
static_assert(std::is_same_v<decltype(&sendfile64),ssize_t(*)(int,int,off64_t*,size_t)>);
static_assert(std::is_same_v<decltype(&AAsset_getBuffer),const void*(*)(AAsset*)>);
static_assert(std::is_same_v<decltype(&AAsset_isAllocated),int(*)(AAsset*)>);
static_assert(std::is_same_v<decltype(&AAsset_openFileDescriptor64),int(*)(AAsset*,off64_t*,off64_t*)>);
#if __ANDROID_API__ >= 30
static_assert(RENAME_NOREPLACE==1);
static_assert(std::is_same_v<decltype(&renameat2),int(*)(int,const char*,int,const char*,unsigned)>);
#endif
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang++" -x c++ -std=c++17 -fsyntax-only "$src"
 printf 'Asset descriptor, sendfile64 and lseek64 ABI matched: %s\n' "$triple"
done
# The renameat2/RENAME_NOREPLACE block above is guarded by API 30, so it is
# only compiled when the same source is checked at that API level.
for triple in aarch64-linux-android30 armv7a-linux-androideabi30 i686-linux-android30 x86_64-linux-android30; do
 "$bin/$triple-clang++" -x c++ -std=c++17 -fsyntax-only "$src"
 printf 'Asset descriptor ABI and API 30 renameat2 matched: %s\n' "$triple"
done
