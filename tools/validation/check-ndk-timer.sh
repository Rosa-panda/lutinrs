#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#define _GNU_SOURCE
#include <sys/timerfd.h>
#include <errno.h>
#include <sched.h>
#include <sys/resource.h>
#include <stddef.h>
#define TYPE(fn,sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn),sig),#fn " prototype")
_Static_assert(sizeof(struct timespec)==2*sizeof(long),"timespec size");
_Static_assert(offsetof(struct timespec,tv_sec)==0 && offsetof(struct timespec,tv_nsec)==sizeof(long),"timespec layout");
_Static_assert(__builtin_types_compatible_p(__typeof__(((struct timespec*)0)->tv_sec),long),"ABI time_t");
_Static_assert(__builtin_types_compatible_p(__typeof__(((struct timespec*)0)->tv_nsec),long),"ABI nanoseconds");
_Static_assert(sizeof(struct itimerspec)==2*sizeof(struct timespec),"itimerspec size");
_Static_assert(offsetof(struct itimerspec,it_interval)==0 && offsetof(struct itimerspec,it_value)==sizeof(struct timespec),"itimerspec layout");
_Static_assert(CLOCK_REALTIME==0 && CLOCK_MONOTONIC==1 && CLOCK_PROCESS_CPUTIME_ID==2 && CLOCK_THREAD_CPUTIME_ID==3 && CLOCK_BOOTTIME==7 && TFD_NONBLOCK==0x800 && TFD_CLOEXEC==0x80000 && TFD_TIMER_ABSTIME==1 && TFD_TIMER_CANCEL_ON_SET==2 && ECANCELED==125,"timer constants");
TYPE(timerfd_create,int(*)(int,int));
_Static_assert(sizeof(struct sched_param)==sizeof(int) && offsetof(struct sched_param, sched_priority)==0,
               "sched_param layout");
_Static_assert(PRIO_PROCESS == 0, "getpriority selection constants");
TYPE(sched_getscheduler,int(*)(pid_t));
TYPE(sched_getcpu,int(*)(void));
TYPE(sched_getparam,int(*)(pid_t,struct sched_param*));
TYPE(getpriority,int(*)(int,id_t));
TYPE(sched_getaffinity,int(*)(pid_t,size_t,cpu_set_t*));
TYPE(sched_setaffinity,int(*)(pid_t,size_t,const cpu_set_t*));
_Static_assert(sizeof(pid_t)==4 && sizeof(__CPU_BITTYPE)==sizeof(void*),"worker affinity bit ABI");
TYPE(timerfd_settime,int(*)(int,int,const struct itimerspec*,struct itimerspec*));
TYPE(timerfd_gettime,int(*)(int,struct itimerspec*));
TYPE(clock_gettime,int(*)(clockid_t,struct timespec*));
TYPE(clock_nanosleep,int(*)(clockid_t,int,const struct timespec*,struct timespec*));
_Static_assert(TIMER_ABSTIME==1 && EINTR==4,"absolute worker sleep flags and errors");
_Static_assert(RUSAGE_SELF==0 && RUSAGE_THREAD==1 && sizeof(struct timeval)==2*sizeof(long), "own resource selector and timeval size");
_Static_assert(offsetof(struct timeval,tv_sec)==0 && offsetof(struct timeval,tv_usec)==sizeof(long), "timeval offsets");
_Static_assert(sizeof(struct rusage)==18*sizeof(long) && offsetof(struct rusage,ru_utime)==0 &&
               offsetof(struct rusage,ru_stime)==2*sizeof(long) && offsetof(struct rusage,ru_maxrss)==4*sizeof(long) &&
               offsetof(struct rusage,ru_minflt)==8*sizeof(long) && offsetof(struct rusage,ru_majflt)==9*sizeof(long) &&
               offsetof(struct rusage,ru_nvcsw)==16*sizeof(long) && offsetof(struct rusage,ru_nivcsw)==17*sizeof(long),
               "process resource layout");
TYPE(getrusage,int(*)(int,struct rusage*));
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'Android timerfd ABI matched: %s\n' "$triple"
done
