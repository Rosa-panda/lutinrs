//! Passive link observation on an explicitly authorized rooted device. This is
//! separate from the VPN relay. No promiscuous mode or packet injection.
use std::{
    io::{self, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        raw::{c_int, c_void},
    },
    time::{SystemTime, UNIX_EPOCH},
};

// Bionic poll.h uses unsigned int; GNU Linux uses unsigned long, as in fence_wait.
#[cfg(target_os = "android")]
type Nfds = u32;
#[cfg(target_os = "linux")]
type Nfds = core::ffi::c_ulong;
#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}
#[repr(C)]
#[derive(Default)]
struct LinkAddress {
    family: u16,
    protocol: u16,
    index: i32,
    hardware: u16,
    kind: u8,
    length: u8,
    addr: [u8; 8],
}
unsafe extern "C" {
    fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int;
    fn recvfrom(
        fd: c_int,
        buf: *mut c_void,
        size: usize,
        flags: c_int,
        addr: *mut LinkAddress,
        addrlen: *mut u32,
    ) -> isize;
    fn poll(fds: *mut PollFd, count: Nfds, ms: i32) -> i32;
}
fn wait(fds: &mut [PollFd], ms: i32) -> io::Result<bool> {
    // SAFETY: each element is ABI-compatible with pollfd and writable.
    let n = unsafe { poll(fds.as_mut_ptr(), fds.len() as Nfds, ms) };
    if n >= 0 {
        Ok(n > 0)
    } else {
        let e = io::Error::last_os_error();
        if e.kind() == io::ErrorKind::Interrupted {
            Ok(false)
        } else {
            Err(e)
        }
    }
}
const HELLO: &[u8; 8] = b"LRS-L2\x01\0";
const MAX: usize = 65536;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Layer {
    Ethernet = 1,
    Ip = 2,
    Radiotap = 3,
}
pub struct Frame<'a> {
    pub layer: Layer,
    pub outbound: bool,
    pub original: u32,
    pub time_ns: i64,
    pub data: &'a [u8],
}
/// Entry point for a packaged helper binary. stdin is the owner-lifetime
/// pipe; output is framed, not a shell protocol. No arguments are executed.
pub fn helper_main() -> io::Result<()> {
    const AF_PACKET: i32 = 17;
    const SOCK_RAW: i32 = 3;
    const ETH_P_ALL: u16 = 3;
    let raw = unsafe {
        socket(
            AF_PACKET,
            SOCK_RAW | 0o2000000 | 0o4000,
            ETH_P_ALL.to_be() as i32,
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful socket call returned a new descriptor.
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let mut fds = [
        PollFd {
            fd: fd.as_raw_fd(),
            events: 1,
            revents: 0,
        },
        PollFd {
            fd: 0,
            events: 1,
            revents: 0,
        },
        PollFd {
            fd: 1,
            events: 0,
            revents: 0,
        },
    ];
    let mut out = io::stdout().lock();
    out.write_all(HELLO)?;
    out.flush()?;
    let mut data = vec![0u8; MAX];
    loop {
        if !wait(&mut fds, -1)? {
            continue;
        }
        if fds[1].revents != 0 || fds[2].revents != 0 {
            return Ok(());
        }
        if fds[0].revents & 1 == 0 {
            return Err(io::Error::other("网卡监听已断开"));
        }
        let mut addr = LinkAddress::default();
        let mut addrlen = std::mem::size_of::<LinkAddress>() as u32;
        // SAFETY: both buffers live for this call. MSG_TRUNC may return a
        // length greater than capacity, so cap the captured slice separately.
        let n = unsafe {
            recvfrom(
                raw,
                data.as_mut_ptr().cast(),
                data.len(),
                0x20,
                &mut addr,
                &mut addrlen,
            )
        };
        if n < 0 {
            let e = io::Error::last_os_error();
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) {
                continue;
            }
            return Err(e);
        }
        let len = (n as usize).min(data.len());
        let layer = match addr.hardware {
            1 | 772 if len >= 14 => Layer::Ethernet,
            519 | 65534 | 530 if len > 0 && matches!(data[0] >> 4, 4 | 6) => Layer::Ip,
            803 => Layer::Radiotap,
            _ => continue,
        };
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as i64;
        let mut header = [0u8; 18];
        header[0] = layer as u8;
        header[1] = u8::from(addr.kind == 4);
        header[2..6].copy_from_slice(&(n as u32).to_le_bytes());
        header[6..10].copy_from_slice(&(len as u32).to_le_bytes());
        header[10..].copy_from_slice(&time.to_le_bytes());
        out.write_all(&header)?;
        out.write_all(&data[..len])?;
        out.flush()?;
    }
}

#[cfg(target_os = "android")]
pub use client::run;
#[cfg(target_os = "android")]
mod client {
    use super::*;
    use std::{
        ffi::CStr,
        io::{BufReader, Read},
        os::raw::c_char,
        path::Path,
        process::{ChildStdout, Command, Stdio},
        sync::atomic::{AtomicBool, Ordering},
        time::{Duration, Instant},
    };
    #[repr(C)]
    #[derive(Default)]
    struct DlInfo {
        file: *const c_char,
        base: *mut c_void,
        symbol: *const c_char,
        address: *mut c_void,
    }
    #[link(name = "dl")]
    unsafe extern "C" {
        fn dladdr(addr: *const c_void, info: *mut DlInfo) -> c_int;
    }
    fn helper() -> io::Result<String> {
        let mut info = DlInfo::default();
        // SAFETY: the function belongs to this loaded DSO; dladdr fills info.
        if unsafe { dladdr(helper as *const () as *const c_void, &mut info) } == 0
            || info.file.is_null()
        {
            return Err(io::Error::other("找不到应用原生库目录"));
        }
        // SAFETY: dli_fname is a NUL-terminated loader string while this DSO lives.
        let name = unsafe { CStr::from_ptr(info.file) }
            .to_str()
            .map_err(io::Error::other)?;
        let path = Path::new(name).with_file_name("libpacket_helper.so");
        let value = path
            .to_str()
            .ok_or_else(|| io::Error::other("网卡助手路径无效"))?;
        // su -c invokes a shell. Accept only a canonical installed DSO path;
        // never execute a user-controlled path or extract to writable storage.
        if !path.is_absolute()
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/.-_~=+".contains(&b))
            || !path.is_file()
            || path.canonicalize()? != path
        {
            return Err(io::Error::other("未安装网卡助手，请使用带助手的安装包"));
        }
        Ok(value.to_owned())
    }
    fn read(
        reader: &mut BufReader<ChildStdout>,
        mut b: &mut [u8],
        stop: &AtomicBool,
        deadline: Option<Instant>,
    ) -> io::Result<bool> {
        while !b.is_empty() {
            if stop.load(Ordering::Acquire) {
                return Ok(false);
            }
            if deadline.is_some_and(|d| Instant::now() >= d) {
                return Err(io::Error::other("等待 root 授权超时"));
            }
            if reader.buffer().is_empty() {
                let mut fds = [PollFd {
                    fd: reader.get_ref().as_raw_fd(),
                    events: 1,
                    revents: 0,
                }];
                if !wait(&mut fds, 100)? {
                    continue;
                }
            }
            match reader.read(b) {
                Ok(0) => {
                    return Err(io::Error::other(if deadline.is_some() {
                        "没有 root 权限、授权被拒绝或网卡助手启动失败"
                    } else {
                        "网卡助手已退出"
                    }))
                }
                Ok(n) => b = &mut b[n..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(true)
    }
    /// Start only after a user's explicit root-mode selection. Must be called
    /// on a worker thread. `ready` is called after AF_PACKET actually opens.
    pub fn run(
        stop: &AtomicBool,
        ready: impl FnOnce(),
        mut on_frame: impl FnMut(Frame<'_>),
    ) -> io::Result<()> {
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        let path = helper()?;
        let mut child = Command::new("su")
            .arg("-c")
            .arg(format!("exec {path}"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                io::Error::new(
                    e.kind(),
                    format!("无法启动 su，请确认已取得 root 权限：{e}"),
                )
            })?;
        let result = (|| {
            let mut reader = BufReader::new(
                child
                    .stdout
                    .take()
                    .ok_or_else(|| io::Error::other("无法打开助手管道"))?,
            );
            let mut magic = [0; 8];
            if !read(
                &mut reader,
                &mut magic,
                stop,
                Some(Instant::now() + Duration::from_secs(45)),
            )? {
                return Ok(());
            }
            if &magic != HELLO {
                return Err(io::Error::other("su 未返回有效的网卡助手响应"));
            }
            ready();
            let mut data = vec![0; MAX];
            let mut h = [0u8; 18];
            while read(&mut reader, &mut h, stop, None)? {
                let layer = match h[0] {
                    1 => Layer::Ethernet,
                    2 => Layer::Ip,
                    3 => Layer::Radiotap,
                    _ => return Err(io::ErrorKind::InvalidData.into()),
                };
                let original = u32::from_le_bytes([h[2], h[3], h[4], h[5]]);
                let len = u32::from_le_bytes([h[6], h[7], h[8], h[9]]) as usize;
                let time_ns =
                    i64::from_le_bytes([h[10], h[11], h[12], h[13], h[14], h[15], h[16], h[17]]);
                if h[1] > 1 || len > MAX || len == 0 || len > original as usize {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                if !read(&mut reader, &mut data[..len], stop, None)? {
                    break;
                }
                on_frame(Frame {
                    layer,
                    outbound: h[1] == 1,
                    time_ns,
                    original,
                    data: &data[..len],
                });
            }
            Ok(())
        })();
        drop(child.stdin.take());
        if child.try_wait()?.is_none() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }
}
