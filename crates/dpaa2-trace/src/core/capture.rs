//! The capture vocabulary: one attempt and its outcome, the answered-pair view,
//! the run's log, and the drain seam (ADR-0027; mc-portal-backend design D18).

/// One answered command: the frame pair as it crossed the wire, the IR id
/// halves naming the verb (`family.verb`, ADR-0026), and the run-scoped
/// sequence number stamped when the pair formed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capture {
    /// Program order within the run; a gap marks captures discarded unjournaled
    /// or an attempt that drew no answer.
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

/// How one attempt ended at the kernel boundary, in raw numbers. Typing a
/// refusal is `dpaa2-mc` policy, never this crate's (mc-portal-backend design D18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The MC answered with this 64-byte response frame.
    Answered([u8; 64]),
    /// The ioctl failed with this positive errno; no response frame came back.
    Refused {
        /// The errno the failed ioctl returned.
        errno: i32,
    },
}

/// One sent command and how it ended, refused and resent attempts included
/// (mc-portal-backend design D18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attempt {
    /// Program order within the run, shared with the [`Capture`] it projects to.
    pub seq: u64,
    /// The 64-byte command frame as sent.
    pub command: [u8; 64],
    /// The boundary outcome.
    pub outcome: Outcome,
    /// The family half of the verb's ledger id.
    pub family: &'static str,
    /// The verb half of the verb's ledger id.
    pub verb: &'static str,
}

impl Attempt {
    /// The answered-pair view, `None` for a refused attempt.
    #[must_use]
    pub fn capture(&self) -> Option<Capture> {
        match self.outcome {
            Outcome::Answered(response) => Some(Capture {
                seq: self.seq,
                command: self.command,
                response,
                family: self.family,
                verb: self.verb,
            }),
            Outcome::Refused { .. } => None,
        }
    }
}

impl From<Capture> for Attempt {
    fn from(capture: Capture) -> Self {
        Self {
            seq: capture.seq,
            command: capture.command,
            outcome: Outcome::Answered(capture.response),
            family: capture.family,
            verb: capture.verb,
        }
    }
}

/// An append-only capture log with a run-scoped sequence counter. A single
/// writer appends, so append order is wire order (ADR-0027).
#[derive(Debug, Default)]
pub struct CaptureLog {
    attempts: Vec<Attempt>,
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
        self.push(command, Outcome::Answered(response), family, verb);
    }

    /// Append one refused attempt, stamping the next seq.
    pub fn refuse(
        &mut self,
        command: [u8; 64],
        errno: i32,
        family: &'static str,
        verb: &'static str,
    ) {
        self.push(command, Outcome::Refused { errno }, family, verb);
    }

    fn push(
        &mut self,
        command: [u8; 64],
        outcome: Outcome,
        family: &'static str,
        verb: &'static str,
    ) {
        self.attempts.push(Attempt {
            seq: self.next_seq,
            command,
            outcome,
            family,
            verb,
        });
        self.next_seq += 1;
    }

    /// Take every capture appended since the last drain, refused attempts
    /// dropped. The seq counter keeps counting, so captures drained and
    /// discarded leave a gap.
    pub fn drain(&mut self) -> Vec<Capture> {
        self.drain_attempts()
            .iter()
            .filter_map(Attempt::capture)
            .collect()
    }

    /// Take every attempt appended since the last drain, in wire order.
    pub fn drain_attempts(&mut self) -> Vec<Attempt> {
        std::mem::take(&mut self.attempts)
    }
}

/// A backend whose carried frames can be drained as captures (ADR-0027). The
/// recording layer drains after each successful mutating verb; a backend that
/// carries no frames drains empty. Takes `&self`: backends hold the log behind
/// interior mutability, as dispatch is single-threaded.
pub trait CaptureSource {
    /// Take the captures recorded since the last drain.
    fn drain_captures(&self) -> Vec<Capture>;

    /// Take the attempts recorded since the last drain. A backend that records
    /// only answered pairs lifts its captures (mc-portal-backend design D18).
    fn drain_attempts(&self) -> Vec<Attempt> {
        self.drain_captures()
            .into_iter()
            .map(Attempt::from)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{CaptureLog, Outcome};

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

    #[test]
    fn a_refused_attempt_keeps_its_frame_and_errno_and_leaves_the_capture_view() {
        let mut log = CaptureLog::new();
        log.refuse([7; 64], 16, "dprc", "open");
        log.append([7; 64], [8; 64], "dprc", "open");
        let attempts = log.drain_attempts();
        assert_eq!(attempts[0].command, [7; 64]);
        assert_eq!(attempts[0].outcome, Outcome::Refused { errno: 16 });
        assert_eq!(attempts[0].capture(), None);
        let capture = attempts[1].capture().expect("answered");
        assert_eq!((capture.seq, capture.response), (1, [8; 64]));
    }
}
