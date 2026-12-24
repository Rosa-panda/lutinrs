//! Current RSS and proportional resident memory for this app process only.
use std::{fs::File, io::{self, Read}};

const MAX_ROLLUP_BYTES: usize = 4096;

/// Process totals from Linux smaps_rollup, separate from peak RSS.
/// Values are bytes; shared pages are fully counted in RSS but apportioned
/// between their mappings in PSS. Sampling walks process mappings and can
/// be expensive; do not sample this on an audio callback or UI hot path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessMemorySnapshot {
    pub resident_bytes: u64,
    pub proportional_resident_bytes: u64,
    pub private_clean_bytes: u64,
    pub private_dirty_bytes: u64,
    pub swapped_bytes: u64,
}

impl ProcessMemorySnapshot {
    /// Read only this process's kernel summary; no PID or path is accepted.
    /// Kernels without a readable smaps_rollup return the original IO error.
    pub fn snapshot() -> io::Result<Self> {
        let mut file = File::open("/proc/self/smaps_rollup")?;
        let mut bytes = [0_u8; MAX_ROLLUP_BYTES + 1];
        let mut filled = 0;
        while filled < bytes.len() {
            match file.read(&mut bytes[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        if filled > MAX_ROLLUP_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "native process memory rollup exceeds bound"));
        }
        parse_rollup(&bytes[..filled])
    }
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid native process memory rollup")
}

fn parse_rollup(bytes: &[u8]) -> io::Result<ProcessMemorySnapshot> {
    if !bytes.ends_with(b"\n") {
        return Err(invalid());
    }
    let mut fields: [Option<u64>; 5] = [None; 5];
    for line in bytes.split(|byte| *byte == b'\n') {
        let Some(colon) = line.iter().position(|byte| *byte == b':') else { continue };
        let field = match &line[..colon] {
            b"Rss" => 0,
            b"Pss" => 1,
            b"Private_Clean" => 2,
            b"Private_Dirty" => 3,
            b"Swap" => 4,
            _ => continue,
        };
        let mut tokens = std::str::from_utf8(&line[colon + 1..]).map_err(|_| invalid())?
            .split_ascii_whitespace();
        let value = tokens.next().ok_or_else(invalid)?;
        if !value.bytes().all(|c| c.is_ascii_digit())
            || tokens.next() != Some("kB") || tokens.next().is_some()
        {
            return Err(invalid());
        }
        let value = value.parse::<u64>().ok().and_then(|value| value.checked_mul(1024))
            .ok_or_else(invalid)?;
        if fields[field].replace(value).is_some() {
            return Err(invalid());
        }
    }
    let [Some(rss), Some(pss), Some(clean), Some(dirty), Some(swap)] = fields else {
        return Err(invalid());
    };
    Ok(ProcessMemorySnapshot {
        resident_bytes: rss,
        proportional_resident_bytes: pss,
        private_clean_bytes: clean,
        private_dirty_bytes: dirty,
        swapped_bytes: swap,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const OK: &[u8] = b"100-200 ---p 0 00:00 0 [rollup]\nRss: 16 kB\nPss: 8 kB\nPrivate_Clean: 0 kB\nPrivate_Dirty: 3 kB\nSwap: 1 kB\n";

    #[test]
    fn smaps_rollup_parses_units_and_unknown_fields_without_matching_subkeys() {
        let mut bytes = OK.to_vec();
        bytes.extend_from_slice(b"Pss_Anon: 123 kB\nUnknown_Metric: 1 future\n");
        assert_eq!(parse_rollup(&bytes).unwrap(), ProcessMemorySnapshot {
            resident_bytes: 16 * 1024,
            proportional_resident_bytes: 8 * 1024,
            private_clean_bytes: 0,
            private_dirty_bytes: 3 * 1024,
            swapped_bytes: 1024,
        });
    }

    #[test]
    fn smaps_rollup_refuses_duplicate_truncated_missing_and_overflow_values() {
        let mut duplicate = OK.to_vec();
        duplicate.extend_from_slice(b"Rss: 12 kB\n");
        for bytes in [&duplicate[..], &OK[..OK.len() - 1], b"Rss: 1 kB\n"] {
            assert_eq!(parse_rollup(bytes).unwrap_err().kind(), io::ErrorKind::InvalidData);
        }
        for bad in ["123 MB", "18446744073709551615 kB", "-2 kB", "+3 kB", "2 kB extra"] {
            let text = std::str::from_utf8(OK).unwrap().replace("16 kB", bad);
            assert_eq!(parse_rollup(text.as_bytes()).unwrap_err().kind(), io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn real_smaps_rollup_observes_the_running_test_process() {
        let live = ProcessMemorySnapshot::snapshot().unwrap();
        assert!(live.resident_bytes > 0);
        assert!(live.proportional_resident_bytes > 0);
        assert!(live.proportional_resident_bytes <= live.resident_bytes);
    }
}
