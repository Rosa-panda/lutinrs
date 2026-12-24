//! Scoped, non-privileged scheduling affinity for an app's current worker only.
use core::ffi::c_void;
use std::io;

const LIMIT: usize = 1024;
const WORD_BITS: usize = usize::BITS as usize;
const WORDS: usize = LIMIT / WORD_BITS;

#[link(name = "c")]
unsafe extern "C" {
    fn sched_getaffinity(pid: i32, bytes: usize, mask: *mut c_void) -> i32;
    fn sched_getcpu() -> i32;
    fn sched_setaffinity(pid: i32, bytes: usize, mask: *const c_void) -> i32;
}

/// Read the logical CPU executing the calling worker at this instant.
/// This is independent of its allowed affinity mask. The caller may be
/// migrated again immediately after the observation.
pub fn current_worker_cpu() -> io::Result<usize> {
    // SAFETY: the public libc call observes only the calling thread.
    let cpu = unsafe { sched_getcpu() };
    usize::try_from(cpu).map_err(|_| io::Error::last_os_error())
}

/// The two observed endpoints of one synchronous calling-worker operation.
/// Equal observations do not rule out intermediate migration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerCpuEndpoints {
    pub before: usize,
    pub after: usize,
}

/// Observe the same worker before and after running the operation once.
/// Neither observation changes affinity. An observation failure does not
/// prevent the operation and is returned separately from its result.
pub fn observe_worker_cpu_endpoints<T>(
    work: impl FnOnce() -> T,
) -> (T, io::Result<WorkerCpuEndpoints>) {
    let before = current_worker_cpu();
    let result = work();
    let after = current_worker_cpu();
    (result, before.and_then(|before| after.map(|after| WorkerCpuEndpoints { before, after })))
}

/// CPU IDs in a fixed native-word mask. CPUs are a kernel allowance, not
/// a performance class, frequency, topology, or availability promise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerCpuMask([usize; WORDS]);
impl WorkerCpuMask {
    /// Construct a nonempty request from logical CPU IDs below 1024.
    pub fn from_cpus(cpus: &[usize]) -> io::Result<Self> {
        if cpus.is_empty() || cpus.iter().any(|&cpu| cpu >= LIMIT) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a nonempty CPU list below 1024",
            ));
        }
        let mut mask = Self([0; WORDS]);
        for &cpu in cpus {
            mask.0[cpu / WORD_BITS] |= 1 << (cpu % WORD_BITS);
        }
        Ok(mask)
    }

    pub fn contains(&self, cpu: usize) -> bool {
        cpu < LIMIT && self.0[cpu / WORD_BITS] & (1 << (cpu % WORD_BITS)) != 0
    }

    pub fn cpus(&self) -> impl Iterator<Item = usize> + '_ {
        self.0
            .iter()
            .copied()
            .enumerate()
            .flat_map(|(word, mut bits)| {
                std::iter::from_fn(move || {
                    if bits == 0 {
                        return None;
                    }
                    let bit = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    Some(word * WORD_BITS + bit)
                })
            })
    }

    fn is_subset(&self, allowed: &Self) -> bool {
        self.0
            .iter()
            .zip(&allowed.0)
            .all(|(asked, permitted)| asked & !permitted == 0)
    }
}

/// Read the kernel's effective mask of the calling thread, without changing policy.
pub fn current_worker_cpu_mask() -> io::Result<WorkerCpuMask> {
    let mut mask = WorkerCpuMask([0; WORDS]);
    // SAFETY: zero-initialized native-word buffer and exact byte count.
    // pid=0 hard-codes the currently executing thread.
    let code = unsafe { sched_getaffinity(0, size_of_val(&mask.0), mask.0.as_mut_ptr().cast()) };
    if code < 0 {
        return Err(io::Error::last_os_error());
    }
    if mask.cpus().next().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "kernel returned an empty CPU mask",
        ));
    }
    Ok(mask)
}

fn apply_exact(mask: &WorkerCpuMask) -> io::Result<()> {
    // SAFETY: same caller-only ABI and a live, aligned borrowed buffer.
    let code = unsafe { sched_setaffinity(0, size_of_val(&mask.0), mask.0.as_ptr().cast()) };
    if code < 0 {
        return Err(io::Error::last_os_error());
    }
    if &current_worker_cpu_mask()? != mask {
        return Err(io::Error::other(
            "kernel or cpuset did not retain the requested CPU mask",
        ));
    }
    Ok(())
}

/// An error before the user's scoped worker operation began.
#[derive(Debug)]
pub struct WorkerAffinityStartError {
    pub cause: io::Error,
    /// Present only if application attempted to set or verify a new mask.
    pub restoration: Option<io::Result<()>>,
}
impl core::fmt::Display for WorkerAffinityStartError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "worker affinity operation did not start: {}", self.cause)
    }
}
impl std::error::Error for WorkerAffinityStartError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

/// The operation may have succeeded even if Android changed the allowed set
/// and the previous exact mask could not be restored.
#[must_use]
pub struct WorkerAffinityOutcome<T> {
    pub result: T,
    pub restoration: io::Result<()>,
}

struct RestoreMask(Option<WorkerCpuMask>);
impl RestoreMask {
    fn restore(&mut self) -> io::Result<()> {
        self.0.take().map_or(Ok(()), |mask| apply_exact(&mask))
    }
}
impl Drop for RestoreMask {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

/// Run a synchronous operation with a subset of this app worker's existing
/// CPU allowance. No thread ID is accepted. It does not change priority,
/// CPU frequency, scheduling policy, system settings, or another thread.
///
/// Use a dedicated worker, not the Activity thread. The body runs only after
/// exact readback. The old mask is restored and verified on normal return;
/// if unwinding, restoration is best-effort. Do not edit the mask through
/// other APIs while the operation is active.
pub fn with_narrowed_worker_affinity<T>(
    requested: &WorkerCpuMask,
    body: impl FnOnce() -> T,
) -> Result<WorkerAffinityOutcome<T>, WorkerAffinityStartError> {
    let initial = current_worker_cpu_mask().map_err(|cause| WorkerAffinityStartError {
        cause,
        restoration: None,
    })?;
    if !requested.is_subset(&initial) {
        return Err(WorkerAffinityStartError {
            cause: io::Error::new(
                io::ErrorKind::InvalidInput,
                "requested CPU is outside this worker's allowance",
            ),
            restoration: None,
        });
    }
    let mut guard = RestoreMask(Some(initial));
    if let Err(cause) = apply_exact(requested) {
        return Err(WorkerAffinityStartError {
            cause,
            restoration: Some(guard.restore()),
        });
    }
    let result = body();
    Ok(WorkerAffinityOutcome {
        result,
        restoration: guard.restore(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_native_word_mask_has_stable_cpu_order() {
        let mask = WorkerCpuMask::from_cpus(&[1023, 0, 256, 0, 64, 31]).unwrap();
        assert_eq!(mask.cpus().collect::<Vec<_>>(), [0, 31, 64, 256, 1023]);
        assert!(!mask.contains(1024));
        assert!(WorkerCpuMask::from_cpus(&[]).is_err());
        assert!(WorkerCpuMask::from_cpus(&[1024]).is_err());
    }

    #[test]
    fn native_worker_scope_restores_on_normal_return_and_unwind() {
        std::thread::spawn(|| {
            let previous = current_worker_cpu_mask().unwrap();
            let index = previous.cpus().next().unwrap();
            let one = WorkerCpuMask::from_cpus(&[index]).unwrap();
            let outcome = with_narrowed_worker_affinity(&one, || {
                observe_worker_cpu_endpoints(current_worker_cpu_mask)
            }).unwrap();
            let (mask, endpoints) = outcome.result;
            assert_eq!(mask.unwrap(), one);
            assert_eq!(endpoints.unwrap(), WorkerCpuEndpoints { before: index, after: index });
            outcome.restoration.unwrap();
            assert_eq!(current_worker_cpu_mask().unwrap(), previous);
            let panicked = std::panic::catch_unwind(|| {
                let _never =
                    with_narrowed_worker_affinity(&one, || panic!("worker fixture unwind"));
            });
            assert!(panicked.is_err());
            assert_eq!(current_worker_cpu_mask().unwrap(), previous);
            if let Some(outside) = (0..LIMIT).find(|&cpu| !previous.contains(cpu)) {
                let invalid = WorkerCpuMask::from_cpus(&[outside]).unwrap();
                let result =
                    with_narrowed_worker_affinity(&invalid, || panic!("invalid selection ran"));
                assert!(matches!(
                    result,
                    Err(WorkerAffinityStartError {
                        restoration: None,
                        ..
                    })
                ));
            }
        })
        .join()
        .unwrap();
    }
}
