//! Linux current-thread diagnostic label. No other task can be targeted.
use core::ffi::{c_int, c_ulong, CStr};
use std::io;

const PR_SET_NAME: c_int = 15;
const PR_GET_NAME: c_int = 16;
const COMM_BYTES: usize = 16;
const _: () = assert!(core::mem::size_of::<c_ulong>() == core::mem::size_of::<usize>());

#[link(name = "c")]
unsafe extern "C" {
    fn prctl(option: c_int, ...) -> c_int;
}

/// Exact kernel diagnostic label of one thread at the time of a read.
/// This is unrelated to the cached name of a Rust or Java Thread object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeThreadLabel([u8; COMM_BYTES]);

impl NativeThreadLabel {
    pub fn current() -> io::Result<Self> {
        let mut storage = [0_u8; COMM_BYTES];
        let zero: c_ulong = 0;
        // SAFETY: PR_GET_NAME writes the calling thread's comm into the
        // live 16-byte buffer. All variadic words have the UAPI width.
        let rc = unsafe {
            prctl(PR_GET_NAME, storage.as_mut_ptr().addr() as c_ulong, zero, zero, zero)
        };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        CStr::from_bytes_until_nul(&storage)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "unterminated native thread label"))?;
        Ok(Self(storage))
    }

    pub fn as_c_str(&self) -> &CStr {
        CStr::from_bytes_until_nul(&self.0).expect("validated current thread label")
    }
}

fn set_current(label: &CStr) -> io::Result<()> {
    let zero: c_ulong = 0;
    // SAFETY: PR_SET_NAME only reads the provided live C string and
    // only updates the calling thread. The pointer is one native word.
    let rc = unsafe { prctl(PR_SET_NAME, label.as_ptr().addr() as c_ulong, zero, zero, zero) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

struct RestoreLabel(Option<NativeThreadLabel>);
impl Drop for RestoreLabel {
    fn drop(&mut self) {
        if let Some(old) = self.0 {
            let _ = set_current(old.as_c_str());
        }
    }
}

/// Label synchronous work on the caller's own app worker. The old native
/// label is restored on return and attempted during unwinding. If installing
/// the label fails, work is not called; a restore error cannot erase the
/// work's result.
///
/// Kernel labels allow 15 non-NUL bytes. Reject truncation. This never
/// changes scheduler policy or priority. Async polling after return runs
/// outside the scope; do not use on a real-time callback.
pub fn with_native_thread_label<T>(
    label: &CStr, work: impl FnOnce() -> T,
) -> io::Result<(T, io::Result<()>)> {
    let len = label.to_bytes().len();
    if len == 0 || len >= COMM_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "native thread label requires 1..=15 bytes"));
    }
    let old = NativeThreadLabel::current()?;
    set_current(label)?;
    let mut restore = RestoreLabel(Some(old));
    let value = work();
    let status = set_current(old.as_c_str());
    // On failure, retain the first error even if the guard retries once.
    if status.is_ok() {
        restore.0 = None;
    }
    Ok((value, status))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_labels_restore_and_panic_does_not_leave_worker_renamed() {
        std::thread::spawn(|| {
            let old = NativeThreadLabel::current().unwrap();
            let (value, restored) = with_native_thread_label(c"outer", || {
                assert_eq!(NativeThreadLabel::current().unwrap().as_c_str(), c"outer");
                let (answer, inner) = with_native_thread_label(c"123456789012345", || {
                    assert_eq!(NativeThreadLabel::current().unwrap().as_c_str(), c"123456789012345");
                    42
                }).unwrap();
                inner.unwrap();
                assert_eq!(NativeThreadLabel::current().unwrap().as_c_str(), c"outer");
                answer
            }).unwrap();
            restored.unwrap();
            assert_eq!(value, 42);
            assert_eq!(NativeThreadLabel::current().unwrap(), old);
            let fault = std::panic::catch_unwind(|| {
                let _ = with_native_thread_label(c"temporary", || panic!("fixture"));
            });
            assert!(fault.is_err());
            assert_eq!(NativeThreadLabel::current().unwrap(), old);
            assert!(matches!(with_native_thread_label(c"1234567890123456", || panic!("not called")),
                Err(e) if e.kind() == io::ErrorKind::InvalidInput));
            assert_eq!(NativeThreadLabel::current().unwrap(), old);
        }).join().unwrap();
    }
}
