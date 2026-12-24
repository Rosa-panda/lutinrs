#!/usr/bin/env sh
set -eu
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/multinetwork.h>
#include <type_traits>
#include <sys/socket.h>
#include <sys/uio.h>
#include <linux/time_types.h>
#include <linux/tcp.h>
#include <linux/udp.h>
#include <netinet/in.h>
#include <linux/in.h>
#include <linux/in6.h>
#include <linux/ipv6.h>
#include <stddef.h>
#include <errno.h>
static_assert(ENOPROTOOPT==92);
static_assert(std::is_same_v<net_handle_t,uint64_t>);
static_assert(std::is_same_v<decltype(&android_setsocknetwork),int(*)(uint64_t,int)>);
static_assert(NETWORK_UNSPECIFIED == uint64_t{0});
#include <linux/sock_diag.h>
#include <linux/sockios.h>
#define BIONIC_IOCTL_NO_SIGNEDNESS_OVERLOAD 1
#include <sys/ioctl.h>
static_assert(std::is_same_v<decltype(&ioctl),int(*)(int,int,...)>);
static_assert(SIOCINQ==FIONREAD && SIOCINQ==0x541b && SIOCOUTQ==0x5411);
static_assert(SO_SNDBUF==7 && SO_RCVBUF==8 && SO_MEMINFO==55);
static_assert(SK_MEMINFO_RMEM_ALLOC==0 && SK_MEMINFO_RCVBUF==1 && SK_MEMINFO_WMEM_ALLOC==2 &&
              SK_MEMINFO_SNDBUF==3 && SK_MEMINFO_FWD_ALLOC==4 && SK_MEMINFO_WMEM_QUEUED==5 &&
              SK_MEMINFO_OPTMEM==6 && SK_MEMINFO_BACKLOG==7 && SK_MEMINFO_DROPS==8 && SK_MEMINFO_VARS>=9);
static_assert(SOL_SOCKET==1 && SO_RCVBUF==8 && SO_TIMESTAMPNS_NEW==64 && SO_RXQ_OVFL==40 && MSG_CTRUNC==8 && MSG_TRUNC==0x20 && MSG_DONTWAIT==0x40);
static_assert(sizeof(socklen_t)==4 && sizeof(iovec)==2*sizeof(void*));
static_assert(sizeof(msghdr)==7*sizeof(void*) && offsetof(msghdr,msg_iov)==2*sizeof(void*) && offsetof(msghdr,msg_control)==4*sizeof(void*) && offsetof(msghdr,msg_flags)==6*sizeof(void*));
static_assert(sizeof(cmsghdr)==sizeof(void*)+8 && offsetof(cmsghdr,cmsg_level)==sizeof(void*) && CMSG_LEN(16)==sizeof(void*)+24);
static_assert(CMSG_LEN(8*sizeof(int))==sizeof(void*)+40 && CMSG_SPACE(8*sizeof(int))==sizeof(void*)+40);
static_assert(sizeof(__kernel_timespec)==16 && offsetof(__kernel_timespec,tv_nsec)==8);
static_assert(std::is_same_v<decltype(&recvmsg),ssize_t(*)(int,msghdr*,int)>);
static_assert(std::is_same_v<decltype(&sendmsg),ssize_t(*)(int,const msghdr*,int)>);
static_assert(IP_RECVTTL==12 && IP_TTL==2 && IPV6_RECVHOPLIMIT==51 &&
              IPV6_HOPLIMIT==52 && IPV6_UNICAST_HOPS==16 && sizeof(int)==4);
static_assert(IP_TOS==1 && IP_RECVTOS==13 && IPV6_RECVTCLASS==66 && IPV6_TCLASS==67);
static_assert(CMSG_SPACE(16)+CMSG_SPACE(4)+CMSG_SPACE(sizeof(in6_pktinfo))+CMSG_SPACE(4)+CMSG_SPACE(4)
              <= (sizeof(void*)==4 ? 112 : 144));
static_assert(IPPROTO_IPV6==41 && IPV6_RECVPKTINFO==49 && IPV6_PKTINFO==50 &&
              sizeof(in6_pktinfo)==20 && offsetof(in6_pktinfo,ipi6_ifindex)==16);
static_assert(IPPROTO_IP==0 && IP_PKTINFO==8 && sizeof(in_pktinfo)==12 &&
              offsetof(in_pktinfo,ipi_spec_dst)==4 && offsetof(in_pktinfo,ipi_addr)==8);
static_assert(IPPROTO_UDP==17 && UDP_SEGMENT==103 && UDP_GRO==104 && CMSG_LEN(sizeof(uint16_t))==sizeof(cmsghdr)+2 &&
              CMSG_SPACE(sizeof(uint16_t))==sizeof(cmsghdr)+sizeof(void*));
static_assert(MSG_PEEK==2 && MSG_TRUNC==0x20 && MSG_DONTWAIT==0x40);
static_assert(std::is_same_v<decltype(&recv),ssize_t(*)(int,void*,size_t,int)>);
static_assert(sizeof(mmsghdr)==8*sizeof(void*) && offsetof(mmsghdr,msg_len)==7*sizeof(void*));
static_assert(std::is_same_v<decltype(&sendmmsg),int(*)(int,const mmsghdr*,unsigned int,int)>);
static_assert(std::is_same_v<decltype(&recvmmsg),int(*)(int,mmsghdr*,unsigned int,int,const timespec*)>);
static_assert(std::is_same_v<decltype(&setsockopt),int(*)(int,int,int,const void*,socklen_t)>);

static_assert(SOL_SOCKET==1 && SO_KEEPALIVE==9 && TCP_KEEPIDLE==4 && TCP_KEEPINTVL==5 && TCP_KEEPCNT==6);
static_assert(IPPROTO_IP==0 && IP_MTU==14 && IPPROTO_IPV6==41 && IPV6_MTU==24);
static_assert(IPPROTO_TCP==6 && TCP_INFO==11 && TCP_USER_TIMEOUT==18 && TCP_NOTSENT_LOWAT==25);
static_assert(std::is_same_v<decltype(&getsockopt),int(*)(int,int,int,void*,socklen_t*)>);
static_assert(offsetof(tcp_info,tcpi_state)==0 && offsetof(tcp_info,tcpi_unacked)==24);
static_assert(offsetof(tcp_info,tcpi_rtt)==68 && offsetof(tcp_info,tcpi_rttvar)==72 && offsetof(tcp_info,tcpi_snd_cwnd)==80);
static_assert(offsetof(tcp_info,tcpi_total_retrans)==100 && offsetof(tcp_info,tcpi_bytes_acked)==120 && offsetof(tcp_info,tcpi_bytes_received)==128);
static_assert(offsetof(tcp_info,tcpi_notsent_bytes)==144 && offsetof(tcp_info,tcpi_min_rtt)==148);
static_assert(offsetof(tcp_info,tcpi_busy_time)==168 && offsetof(tcp_info,tcpi_rwnd_limited)==176 && offsetof(tcp_info,tcpi_sndbuf_limited)==184);
static_assert(sizeof(tcp_info::tcpi_busy_time)==8 && sizeof(tcp_info::tcpi_rwnd_limited)==8 && sizeof(tcp_info::tcpi_sndbuf_limited)==8);

C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang++" -x c++ -std=c++17 -fsyntax-only "$src"
 printf 'Per-socket routing ABI matched: %s\n' "$triple"
done
