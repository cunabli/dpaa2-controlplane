//! The capture vocabulary: one attempt and its outcome, the answered-pair view,
//! the run's log, and the drain seam (ADR-0027; mc-portal-backend design D18).

use crate::core::export::SharedExporter;

/// The origin class of a witness, named where the witness forms and never
/// inferred downstream (ADR-0027; trace-consolidation design D2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    /// Carried over a live MC portal.
    ObservedLive,
    /// Carried over a fake standing in for the MC.
    ObservedFake,
    /// Decoded from a recorded frame corpus.
    DecodedCorpus,
    /// Written by hand as an expected trace.
    Synthetic,
}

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
    /// Where the witness came from.
    pub provenance: Provenance,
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
    /// Where the witness came from.
    pub provenance: Provenance,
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
                provenance: self.provenance,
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
            provenance: capture.provenance,
        }
    }
}

/// An append-only capture log with a run-scoped sequence counter. A single
/// writer appends, so append order is wire order (ADR-0027). Every attempt
/// carries the log's provenance.
pub struct CaptureLog {
    attempts: Vec<Attempt>,
    next_seq: u64,
    provenance: Provenance,
    exporter: Option<SharedExporter>,
}

impl std::fmt::Debug for CaptureLog {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CaptureLog")
            .field("attempts", &self.attempts)
            .field("next_seq", &self.next_seq)
            .field("provenance", &self.provenance)
            .field("exporter", &self.exporter.is_some())
            .finish()
    }
}

impl CaptureLog {
    /// An empty log of `provenance` witnesses whose first capture gets seq 0.
    #[must_use]
    pub fn new(provenance: Provenance) -> Self {
        Self {
            attempts: Vec::new(),
            next_seq: 0,
            provenance,
            exporter: None,
        }
    }

    /// Attaches `exporter`, which then sees every attempt as it is stamped, before any drain
    /// or discard (ADR-0027). It replaces an exporter attached before.
    pub fn attach(&mut self, exporter: SharedExporter) {
        self.exporter = Some(exporter);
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
        let attempt = Attempt {
            seq: self.next_seq,
            command,
            outcome,
            family,
            verb,
            provenance: self.provenance,
        };
        if let Some(exporter) = &self.exporter {
            exporter.borrow_mut().export(&[attempt]);
        }
        self.attempts.push(attempt);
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
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::{Attempt, CaptureLog, Outcome, Provenance};
    use crate::core::export::Exporter;

    #[derive(Default)]
    struct Seen(Vec<Attempt>);

    impl Exporter for Seen {
        fn export(&mut self, attempts: &[Attempt]) {
            self.0.extend_from_slice(attempts);
        }
    }

    #[test]
    fn an_attached_exporter_sees_every_attempt_in_wire_order_even_discarded_ones() {
        let seen = Rc::new(RefCell::new(Seen::default()));
        let mut log = CaptureLog::new(Provenance::Synthetic);
        log.attach(seen.clone());
        log.append([1; 64], [2; 64], "dprc", "open");
        log.refuse([3; 64], 16, "dprc", "close");
        // A session start discards what came before; the exporter already has it.
        log.drain();
        log.append([4; 64], [5; 64], "dprc", "open");
        let seen = &seen.borrow().0;
        let seqs: Vec<u64> = seen.iter().map(|attempt| attempt.seq).collect();
        assert_eq!(seqs, [0, 1, 2]);
        assert_eq!(seen[0].outcome, Outcome::Answered([2; 64]));
        assert_eq!(seen[1].outcome, Outcome::Refused { errno: 16 });
        assert_eq!(log.drain_attempts(), [seen[2]]);
    }

    fn seqs(log: &mut CaptureLog) -> Vec<u64> {
        log.drain().iter().map(|capture| capture.seq).collect()
    }

    #[test]
    fn drain_takes_everything_and_a_second_drain_is_empty() {
        let mut log = CaptureLog::new(Provenance::Synthetic);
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
        let mut log = CaptureLog::new(Provenance::Synthetic);
        log.append([0; 64], [0; 64], "dprc", "open");
        log.append([0; 64], [0; 64], "dprc", "close");
        assert_eq!(seqs(&mut log), [0, 1]);
        log.append([0; 64], [0; 64], "dpni", "open");
        assert_eq!(seqs(&mut log), [2]);
    }

    #[test]
    fn a_refused_attempt_keeps_its_frame_and_errno_and_leaves_the_capture_view() {
        let mut log = CaptureLog::new(Provenance::Synthetic);
        log.refuse([7; 64], 16, "dprc", "open");
        log.append([7; 64], [8; 64], "dprc", "open");
        let attempts = log.drain_attempts();
        assert_eq!(attempts[0].command, [7; 64]);
        assert_eq!(attempts[0].outcome, Outcome::Refused { errno: 16 });
        assert_eq!(attempts[0].capture(), None);
        let capture = attempts[1].capture().expect("answered");
        assert_eq!((capture.seq, capture.response), (1, [8; 64]));
    }

    #[test]
    fn append_and_refuse_stamp_the_log_provenance() {
        let mut log = CaptureLog::new(Provenance::ObservedLive);
        log.append([0; 64], [0; 64], "dprc", "open");
        log.refuse([0; 64], 16, "dprc", "open");
        let attempts = log.drain_attempts();
        assert!(
            attempts
                .iter()
                .all(|attempt| attempt.provenance == Provenance::ObservedLive)
        );
        assert_eq!(
            attempts[0].capture().map(|capture| capture.provenance),
            Some(Provenance::ObservedLive)
        );
    }

    #[test]
    fn logs_of_different_provenance_yield_distinguishable_captures() {
        let mut live = CaptureLog::new(Provenance::ObservedLive);
        let mut fake = CaptureLog::new(Provenance::ObservedFake);
        live.append([1; 64], [2; 64], "dprc", "open");
        fake.append([1; 64], [2; 64], "dprc", "open");
        let (live, fake) = (live.drain(), fake.drain());
        assert_ne!(live, fake);
        assert_eq!(fake[0].provenance, Provenance::ObservedFake);
    }
}
