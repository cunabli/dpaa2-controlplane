//! The exporter seam: emission is a projection of witnesses for a consumer
//! (ADR-0027; trace-consolidation design D1). The leaf defines the seam only.
//! An exporter needing a sibling workspace crate lives in that sibling; one
//! needing an external dependency lives here behind a cargo feature.

use crate::core::capture::Attempt;

/// A consumer-facing projection of witnesses, fed one drained batch at a time
/// in wire order.
pub trait Exporter {
    /// Project one batch of attempts, refused ones included.
    fn export(&mut self, attempts: &[Attempt]);
}

#[cfg(test)]
mod tests {
    use super::Exporter;
    use crate::core::capture::{Attempt, CaptureLog, Provenance};

    struct Seqs(Vec<u64>);

    impl Exporter for Seqs {
        fn export(&mut self, attempts: &[Attempt]) {
            self.0.extend(attempts.iter().map(|attempt| attempt.seq));
        }
    }

    #[test]
    fn a_drained_log_feeds_the_seam_in_wire_order() {
        let mut log = CaptureLog::new(Provenance::Synthetic);
        let mut seqs = Seqs(Vec::new());
        log.append([0; 64], [0; 64], "dprc", "open");
        log.refuse([0; 64], 16, "dprc", "close");
        seqs.export(&log.drain_attempts());
        log.append([0; 64], [0; 64], "dprc", "close");
        seqs.export(&log.drain_attempts());
        assert_eq!(seqs.0, [0, 1, 2]);
    }
}
