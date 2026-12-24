//! Native filesystem budgeting from an app-owned descriptor, never a path.
use core::ffi::c_ulong;
use std::{fs::File, io, os::fd::AsRawFd};

#[repr(C)]
#[derive(Default)]
struct StatVfs {
    block: c_ulong,
    fragment: c_ulong,
    blocks: c_ulong,
    free: c_ulong,
    available: c_ulong,
    inodes: c_ulong,
    free_inodes: c_ulong,
    available_inodes: c_ulong,
    fs_id: c_ulong,
    flags: c_ulong,
    max_name: c_ulong,
    #[cfg(target_pointer_width = "64")]
    reserved: [u32; 6],
}
const _: () = {
    let word = core::mem::size_of::<c_ulong>();
    assert!(core::mem::offset_of!(StatVfs, blocks) == 2 * word);
    assert!(core::mem::offset_of!(StatVfs, available) == 4 * word);
    assert!(core::mem::offset_of!(StatVfs, flags) == 9 * word);
    assert!(core::mem::size_of::<StatVfs>() == if word == 8 { 112 } else { 44 });
};

#[link(name = "c")]
unsafe extern "C" {
    fn fstatvfs(fd: i32, out: *mut StatVfs) -> i32;
}

/// One mounted filesystem snapshot, not an allocation or quota guarantee.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct AppFileVolume {
    /// Native allocation accounting unit, distinct from preferred I/O size.
    pub fragment_bytes: u64,
    pub preferred_io_bytes: u64,
    pub total_bytes: u64,
    /// Includes filesystem-reserved blocks.
    pub free_bytes: u64,
    /// Excludes reserved blocks, but not a per-app quota estimate.
    pub available_bytes: u64,
    /// A mount flag only, not a per-file permission check.
    pub read_only_mount: bool,
}

impl AppFileVolume {
    /// Read volume budgeting information for an already-open app-owned
    /// ordinary file or directory. Does not resolve a path or read contents.
    /// Recheck actual allocation and handle concurrent space changes.
    pub fn for_file(file: &File) -> io::Result<Self> {
        let file_type = file.metadata()?.file_type();
        if !file_type.is_file() && !file_type.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "volume snapshot requires a regular file or directory",
            ));
        }
        let mut raw = StatVfs::default();
        // SAFETY: checked platform layout, live descriptor and complete
        // writable storage. libc does not retain either argument.
        if unsafe { fstatvfs(file.as_raw_fd(), &mut raw) } != 0 {
            return Err(io::Error::last_os_error());
        }
        decode(raw)
    }
}

#[cfg(target_pointer_width = "64")]
fn widen(value: c_ulong) -> u64 {
    value
}
#[cfg(target_pointer_width = "32")]
fn widen(value: c_ulong) -> u64 {
    value.into()
}

fn decode(raw: StatVfs) -> io::Result<AppFileVolume> {
    let fragment = widen(raw.fragment);
    if fragment == 0 || raw.available > raw.free || raw.free > raw.blocks {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid native filesystem block accounting",
        ));
    }
    let bytes = |blocks: u64| {
        blocks.checked_mul(fragment).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "native filesystem byte count overflow",
            )
        })
    };
    Ok(AppFileVolume {
        fragment_bytes: fragment,
        preferred_io_bytes: widen(raw.block),
        total_bytes: bytes(widen(raw.blocks))?,
        free_bytes: bytes(widen(raw.free))?,
        available_bytes: bytes(widen(raw.available))?,
        read_only_mount: raw.flags & 1 != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    #[test]
    fn native_volume_conversion_uses_fragments_not_io_block_size() {
        let raw = StatVfs {
            block: 8192,
            fragment: 4096,
            blocks: 7,
            free: 3,
            available: 2,
            flags: 1,
            ..StatVfs::default()
        };
        let exact = decode(raw).unwrap();
        assert_eq!(
            (exact.total_bytes, exact.free_bytes, exact.available_bytes),
            (28_672, 12_288, 8192)
        );
        assert!(exact.read_only_mount);
        #[cfg(target_pointer_width = "64")]
        assert!(decode(StatVfs {
            fragment: 4096,
            blocks: c_ulong::MAX,
            ..StatVfs::default()
        })
        .is_err());
        assert!(decode(StatVfs {
            fragment: 4096,
            blocks: 2,
            free: 1,
            available: 3,
            ..StatVfs::default()
        })
        .is_err());
    }

    #[test]
    fn volume_tracks_live_file_descriptor_after_rename() {
        let root =
            std::env::temp_dir().join(format!("lutinrs-private-volume-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        struct Clean(PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Clean(root.clone());
        let path = root.join("old");
        let file = File::create(&path).unwrap();
        let first = AppFileVolume::for_file(&file).unwrap();
        fs::rename(path, root.join("new")).unwrap();
        let second = AppFileVolume::for_file(&file).unwrap();
        let directory = AppFileVolume::for_file(&File::open(&root).unwrap()).unwrap();
        assert_eq!(first.fragment_bytes, second.fragment_bytes);
        assert_eq!(directory.total_bytes, second.total_bytes);
        assert!(second.total_bytes > 0);
        let (pipe, _writer) = io::pipe().unwrap();
        assert!(AppFileVolume::for_file(&File::from(std::os::fd::OwnedFd::from(pipe))).is_err());
    }
}
