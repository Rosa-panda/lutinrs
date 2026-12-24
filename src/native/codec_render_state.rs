//! Bounded, host-testable state for informational decoder render reports.

/// One informational event reported by this codec for its output surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodecRenderSample {
    pub presentation_time_us: i64,
    pub system_time_ns: u64,
}

/// A coalescing snapshot. A late/missing event has no effect on codec output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CodecRenderSnapshot {
    pub latest: Option<CodecRenderSample>,
    pub samples: usize,
    /// Malformed timestamps discarded while this observation was active.
    /// This is not a count of all omitted or coalesced notifications.
    pub malformed: usize,
    pub closed: bool,
}

impl CodecRenderSnapshot {
    pub(super) fn record(&mut self, media_us: i64, system_ns: i64) -> bool {
        if self.closed {
            return false;
        }
        if system_ns <= 0 {
            self.malformed = self.malformed.saturating_add(1);
            return false;
        }
        self.samples = self.samples.saturating_add(1);
        self.latest = Some(CodecRenderSample {
            presentation_time_us: media_us,
            system_time_ns: system_ns as u64,
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_reports_coalesce_preserve_signed_pts_and_freeze() {
        let mut report = CodecRenderSnapshot::default();
        assert!(!report.record(100, 0));
        assert!(!report.record(-3, -1));
        assert_eq!(report.malformed, 2);
        assert_eq!(report.latest, None);
        assert!(report.record(110, 5));
        assert!(report.record(-3, 16));
        assert_eq!(report.samples, 2);
        assert_eq!(
            report.latest,
            Some(CodecRenderSample {
                presentation_time_us: -3,
                system_time_ns: 16,
            })
        );
        report.closed = true;
        let frozen = report;
        assert!(!report.record(1, 2));
        assert!(!report.record(1, -2));
        assert_eq!(report, frozen);
    }
}
