#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/looper.h>
#include <sys/eventfd.h>
#include <sys/inotify.h>
#include <fcntl.h>
#include <stdio.h>
#include <unistd.h>
#include <stddef.h>
#define TYPE(fn, sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn), sig), #fn " prototype")
_Static_assert(EFD_NONBLOCK==0x800&&EFD_CLOEXEC==0x80000,"eventfd flags");
_Static_assert(sizeof(eventfd_t)==8,"eventfd counter ABI");
TYPE(eventfd,int(*)(unsigned int,int));
TYPE(eventfd_read,int(*)(int,eventfd_t*));
TYPE(eventfd_write,int(*)(int,eventfd_t));
TYPE(inotify_init1,int(*)(int));
TYPE(inotify_add_watch,int(*)(int,const char*,uint32_t));
_Static_assert(IN_NONBLOCK==0x800&&IN_CLOEXEC==0x80000,"inotify flags");
_Static_assert(IN_ONLYDIR==0x01000000&&IN_Q_OVERFLOW==0x4000&&IN_IGNORED==0x8000,"inotify status");
_Static_assert(sizeof(struct inotify_event)==16&&offsetof(struct inotify_event,wd)==0
    &&offsetof(struct inotify_event,mask)==4&&offsetof(struct inotify_event,cookie)==8
    &&offsetof(struct inotify_event,len)==12,"inotify event layout");
_Static_assert(O_RDWR==2&&O_CREAT==0x40&&O_EXCL==0x80&&O_CLOEXEC==0x80000,"atomic file open flags");
TYPE(openat,int(*)(int,const char*,int,...));
TYPE(renameat,int(*)(int,const char*,int,const char*));
TYPE(unlinkat,int(*)(int,const char*,int));
_Static_assert(ALOOPER_PREPARE_ALLOW_NON_CALLBACKS==1,"prepare flag");
_Static_assert(ALOOPER_EVENT_INPUT==1&&ALOOPER_EVENT_OUTPUT==2&&ALOOPER_EVENT_ERROR==4&&ALOOPER_EVENT_HANGUP==8&&ALOOPER_EVENT_INVALID==16,"poll event bits");
_Static_assert(ALOOPER_POLL_WAKE==-1&&ALOOPER_POLL_CALLBACK==-2&&ALOOPER_POLL_TIMEOUT==-3&&ALOOPER_POLL_ERROR==-4,"poll results");
TYPE(ALooper_forThread,ALooper*(*)(void));
TYPE(ALooper_prepare,ALooper*(*)(int));
TYPE(ALooper_acquire,void(*)(ALooper*));
TYPE(ALooper_release,void(*)(ALooper*));
TYPE(ALooper_wake,void(*)(ALooper*));
TYPE(ALooper_pollOnce,int(*)(int,int*,int*,void**));
TYPE(ALooper_addFd,int(*)(ALooper*,int,int,int,ALooper_callbackFunc,void*));
TYPE(ALooper_removeFd,int(*)(ALooper*,int));
_Static_assert(__builtin_types_compatible_p(ALooper_callbackFunc,int(*)(int,int,void*)),"callback signature");
#include <sys/socket.h>
#include <stddef.h>
TYPE(socketpair,int(*)(int,int,int,int*));
TYPE(sendmsg,ssize_t(*)(int,const struct msghdr*,int));
TYPE(recvmsg,ssize_t(*)(int,struct msghdr*,int));
_Static_assert(sizeof(struct msghdr)==(sizeof(void*)==8?56:28),"socket message ABI");
_Static_assert(offsetof(struct msghdr,msg_iov)==2*sizeof(void*) &&
    offsetof(struct msghdr,msg_flags)==6*sizeof(void*),"socket message fields");
_Static_assert(sizeof(struct cmsghdr)==sizeof(size_t)+2*sizeof(int),"ancillary header ABI");
_Static_assert(CMSG_LEN(sizeof(int))==sizeof(struct cmsghdr)+sizeof(int),"right fd payload length");
_Static_assert(AF_UNIX==1 && SOCK_SEQPACKET==5 && SOCK_NONBLOCK==0x800 && SOCK_CLOEXEC==0x80000 &&
    SOL_SOCKET==1 && SCM_RIGHTS==1 && MSG_DONTWAIT==0x40 && MSG_NOSIGNAL==0x4000 &&
    MSG_CMSG_CLOEXEC==0x40000000 && MSG_TRUNC==0x20 && MSG_CTRUNC==8,"app descriptor channel ABI");

C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
  "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
  printf 'ALooper/eventfd/inotify/at-file ABI matched: %s\n' "$triple"
done
