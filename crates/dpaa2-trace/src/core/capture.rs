//! The capture vocabulary: one answered pair, the run's log, and the drain seam
//! (ADR-0027).

/// One answered command: the frame pair as it crossed the wire, the IR id
/// halves naming the verb (`family.verb`, ADR-0026), and the run-scoped
/// sequence number stamped when the pair formed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capture {
    /// Program order within the run; a gap marks captures discarded unjournaled.
    pub seq: u64,
    /// The 64-byte command frame as sent.
    pub command: [u8; 64],
    /// The 64-byte response frame as received.
    pub response: [u8; 64],
    /// The family half of the verb's ledger id.
    pub family: &'static str,
    /// The verb half of the verb's ledger id.
    pub verb: &'static str,
}

/// An append-only capture log with a run-scoped sequence counter. A single
/// writer appends, so append order is wire order (ADR-0027).
#[derive(Debug, Default)]
pub struct CaptureLog {
    captures: Vec<Capture>,
    next_seq: u64,
}

impl CaptureLog {
    /// An empty log whose first capture gets seq 0.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Append one answered pair, stamping the next seq.
    pub fn append(
        &mut self,
        command: [u8; 64],
        response: [u8; 64],
        family: &'static str,
        verb: &'static str,
    ) {
        self.captures.push(Capture {
            seq: self.next_seq,
            command,
            response,
            family,
            verb,
        });
        self.next_seq += 1;
    }

    /// Take every capture appended since the last drain. The seq counter keeps
    /// counting, so captures drained and discarded leave a gap.
    pub fn drain(&mut self) -> Vec<Capture> {
        std::mem::take(&mut self.captures)
    }
}

/// A backend whose carried frames can be drained as captures (ADR-0027). The
/// recording layer drains after each successful mutating verb; a backend that
/// carries no frames drains empty. Takes `&self`: backends hold the log behind
/// interior mutability, as dispatch is single-threaded.
pub trait CaptureSource {
    /// Take the captures recorded since the last drain.
    fn drain_captures(&self) -> Vec<Capture>;
}

#[cfg(test)]
mod tests {
    use super::CaptureLog;

    fn seqs(log: &mut CaptureLog) -> Vec<u64> {
        log.drain().iter().map(|capture| capture.seq).collect()
    }

    #[test]
    fn drain_takes_everything_and_a_second_drain_is_empty() {
        let mut log = CaptureLog::new();
        log.append([1; 64], [2; 64], "dprc", "open");
        log.append([3; 64], [4; 64], "dprc", "close");
        let drained = log.drain();
        assert_eq!(drained.len(), 2);
        assert_eq!(
            (drained[0].command, drained[0].response),
            ([1; 64], [2; 64])
        );
        assert_eq!((drained[1].family, drained[1].verb), ("dprc", "close"));
        assert_eq!(log.drain(), []);
    }

    #[test]
    fn seq_keeps_counting_across_drains() {
        let mut log = CaptureLog::new();
        log.append([0; 64], [0; 64], "dprc", "open");
        log.append([0; 64], [0; 64], "dprc", "close");
        assert_eq!(seqs(&mut log), [0, 1]);
        log.append([0; 64], [0; 64], "dpni", "open");
        assert_eq!(seqs(&mut log), [2]);
    }
}
