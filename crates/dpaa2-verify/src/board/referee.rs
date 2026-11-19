//! The capture-tap referee (mc-portal-backend design D10): the tap's kernel-boundary
//! payloads cross-checked against the journal's sent frames, so the journal says X,
//! the kernel boundary saw X, and restool sent Y.
//!
//! Attribution is the offline differential's walk (mc-portal-backend design D15): each
//! tap frame is attributed to a family and verb, and compared token-canonical against
//! the journal frame it pairs with. The verdict is a partition over the sitting's tap
//! frames with laws over its sums: every frame lands in exactly one bucket, and residue
//! fails even when every matched frame agrees.
//!
//! The partition claims only what the tap can see. Its predicate admits restool and
//! this harness's own pid; a writer outside both (another process, an in-kernel driver
//! talking to its own portal) never crosses the tap, so its frames are in no bucket.

use dpaa2_trace::Capture;

use super::capture::Corpus;
use super::differential::{self, Outcome};

/// Where one tap frame landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    /// Paired with the journal frame of this seq, byte-equal token-canonical.
    Agreed {
        /// The journal capture's seq.
        seq: u64,
    },
    /// Paired with a journal frame, yet the bytes differ.
    Mismatched {
        /// The journal capture's seq.
        seq: u64,
        /// The journal capture's family.
        family: &'static str,
        /// The journal capture's verb.
        verb: &'static str,
        /// The first differing byte, 0-based over the whole frame.
        byte: usize,
    },
    /// Bracketing chatter from the differential's closed word set, journaled by no
    /// one: restool's open, version, and close around each of its verbs.
    Chatter,
    /// Neither paired nor chatter: a frame the journal cannot explain.
    Residue,
}

/// One tap frame's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// The family the attribution walk named, if any.
    pub family: Option<&'static str>,
    /// The verb the attribution walk named, as its ledger `(subject, name)`.
    pub verb: Option<(&'static str, &'static str)>,
    /// The frame's bucket.
    pub bucket: Bucket,
}

/// The partition's bucket counts. Every tap frame lands in exactly one.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Sums {
    /// Paired and byte-equal.
    pub agreed: usize,
    /// Paired and differing.
    pub mismatched: usize,
    /// Unjournaled bracketing chatter.
    pub chatter: usize,
    /// Unexplained.
    pub residue: usize,
}

/// A refereed sitting: one row per tap frame, and the journal frames the tap never
/// saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Referee {
    /// One row per tap frame, in tap order.
    pub rows: Vec<Row>,
    /// The journal captures no tap frame paired with, by seq.
    pub unwitnessed: Vec<(u64, &'static str, &'static str)>,
}

/// The canonical form a frame is compared in: the differential's, else the raw bytes
/// (open and close frames carry no verb to render).
fn canonical(family: Option<&str>, cmd: &[u8; 64]) -> [u8; 64] {
    family
        .and_then(|f| differential::canonical(f, cmd))
        .unwrap_or(*cmd)
}

/// Referees the `tap` corpus of a sitting against the `journal` captures of the same
/// run, in order.
///
/// # Errors
///
/// Returns the attribution walk's error (a token no prior OPEN minted), or a frame
/// that is not 64 bytes.
pub fn referee(tap: &Corpus, journal: &[Capture]) -> Result<Referee, String> {
    let reports = differential::diff(tap)?;
    let mut cursor = 0;
    let mut rows = Vec::with_capacity(reports.len());
    for (at, (step, report)) in tap.steps.iter().zip(&reports).enumerate() {
        let cmd: &[u8; 64] = step
            .cmd
            .as_slice()
            .try_into()
            .map_err(|_| format!("tap frame {at}: frame is not 64 bytes"))?;
        // ponytail: greedy in-order pairing on the command word; a restool frame with
        // the journal head's word pairs first, so interleaved writers need per-writer
        // tap lines to pair exactly.
        let bucket = match journal.get(cursor) {
            Some(j) if j.command[6..8] == cmd[6..8] => {
                cursor += 1;
                let (seen, sent) = (
                    canonical(report.family, cmd),
                    canonical(Some(j.family), &j.command),
                );
                match seen.iter().zip(sent).position(|(a, b)| *a != b) {
                    None => Bucket::Agreed { seq: j.seq },
                    Some(byte) => Bucket::Mismatched {
                        seq: j.seq,
                        family: j.family,
                        verb: j.verb,
                        byte,
                    },
                }
            }
            _ if report.outcome == Outcome::Chatter => Bucket::Chatter,
            _ => Bucket::Residue,
        };
        rows.push(Row {
            family: report.family,
            verb: report.verb,
            bucket,
        });
    }
    Ok(Referee {
        rows,
        unwitnessed: journal[cursor..]
            .iter()
            .map(|j| (j.seq, j.family, j.verb))
            .collect(),
    })
}

impl Referee {
    /// The bucket counts.
    #[must_use]
    pub fn sums(&self) -> Sums {
        let mut sums = Sums::default();
        for row in &self.rows {
            *match row.bucket {
                Bucket::Agreed { .. } => &mut sums.agreed,
                Bucket::Mismatched { .. } => &mut sums.mismatched,
                Bucket::Chatter => &mut sums.chatter,
                Bucket::Residue => &mut sums.residue,
            } += 1;
        }
        sums
    }

    /// The laws: no paired frame differs, no frame is residue, every journal frame
    /// crossed the tap, and the buckets sum to the pinned tap total.
    ///
    /// # Errors
    ///
    /// Names the first broken law: a mismatch by seq, family, verb, and byte; a
    /// residue frame by tap index and attribution; an unwitnessed journal frame.
    pub fn check(&self, pinned_total: usize) -> Result<(), String> {
        for row in &self.rows {
            if let Bucket::Mismatched {
                seq,
                family,
                verb,
                byte,
            } = row.bucket
            {
                return Err(format!(
                    "journal seq {seq} ({family}.{verb}): the tap saw a different frame, first at byte {byte}"
                ));
            }
        }
        if let Some((at, row)) = self
            .rows
            .iter()
            .enumerate()
            .find(|(_, r)| r.bucket == Bucket::Residue)
        {
            return Err(format!(
                "tap frame {at} is residue: family {:?}, verb {:?}",
                row.family, row.verb
            ));
        }
        if let Some((seq, family, verb)) = self.unwitnessed.first() {
            return Err(format!(
                "journal seq {seq} ({family}.{verb}) never crossed the tap"
            ));
        }
        let sums = self.sums();
        let total = sums.agreed + sums.mismatched + sums.chatter + sums.residue;
        if total != pinned_total {
            return Err(format!("buckets sum to {total}, pinned {pinned_total}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A banked V-HARVEST-1 sitting: restool wiring dprc containers.
    const SITTING: &str =
        include_str!("../../../../models/board/V-HARVEST-1/corpus/capture-phase-3-dprc-wiring.mc");

    /// The journal a run that sent the sitting's verb frames itself would have kept:
    /// every frame the walk does not call chatter, in order, its attribution stamped.
    fn reconstructed(tap: &Corpus) -> Vec<Capture> {
        let reports = differential::diff(tap).unwrap();
        tap.steps
            .iter()
            .zip(&reports)
            .filter(|(_, r)| r.outcome != Outcome::Chatter)
            .enumerate()
            .map(|(seq, (step, r))| Capture {
                seq: seq as u64,
                command: step.cmd.as_slice().try_into().unwrap(),
                response: step.rsp.as_slice().try_into().unwrap(),
                family: r.family.unwrap_or("unattributed"),
                verb: r.verb.map_or("unknown", |(_, verb)| verb),
            })
            .collect()
    }

    /// Self-check replay: the sitting refereed against its own reconstructed journal
    /// is clean, with the partition's sums pinned.
    #[test]
    fn a_banked_sitting_referees_clean_against_its_journal() {
        let tap = Corpus::parse(SITTING).unwrap();
        let journal = reconstructed(&tap);
        let refereed = referee(&tap, &journal).unwrap();
        refereed.check(1125).unwrap();
        assert_eq!(
            refereed.sums(),
            Sums {
                agreed: 861,
                mismatched: 0,
                chatter: 264,
                residue: 0,
            }
        );
        assert_eq!(refereed.sums().agreed, journal.len());
    }

    /// Positive control: the journal says Y where the tap saw X for one step, and the
    /// referee fails naming that step and the byte.
    #[test]
    fn a_seeded_mismatch_fails_naming_the_step() {
        let tap = Corpus::parse(SITTING).unwrap();
        let mut journal = reconstructed(&tap);
        let target = journal.len() / 2;
        journal[target].command[20] ^= 0x01;
        let (seq, family, verb) = (
            journal[target].seq,
            journal[target].family,
            journal[target].verb,
        );
        let err = referee(&tap, &journal)
            .unwrap()
            .check(tap.steps.len())
            .unwrap_err();
        assert_eq!(
            err,
            format!(
                "journal seq {seq} ({family}.{verb}): the tap saw a different frame, first at byte 20"
            )
        );
    }

    /// Residue control: one tap frame no journal frame explains and no chatter word
    /// covers fails by name, though every paired frame agrees.
    #[test]
    fn one_unexplained_tap_frame_is_named_residue() {
        let mut tap = Corpus::parse(SITTING).unwrap();
        let journal = reconstructed(&tap);
        // Repeat a verb frame in place, inside its session, where the journal's next
        // frame carries another word, so nothing can pair the repeat.
        let reports = differential::diff(&tap).unwrap();
        let mut paired = 0;
        let mut at = None;
        for (i, r) in reports.iter().enumerate() {
            if r.outcome == Outcome::Chatter {
                continue;
            }
            paired += 1;
            let next = journal.get(paired).map(|j| [j.command[6], j.command[7]]);
            if next != Some([tap.steps[i].cmd[6], tap.steps[i].cmd[7]]) {
                at = Some(i);
                break;
            }
        }
        let at = at.unwrap() + 1;
        let extra = tap.steps[at - 1].clone();
        tap.steps.insert(at, extra);
        let refereed = referee(&tap, &journal).unwrap();
        assert_eq!(refereed.sums().residue, 1);
        assert_eq!(refereed.sums().mismatched, 0);
        let err = refereed.check(tap.steps.len()).unwrap_err();
        assert!(
            err.starts_with(&format!("tap frame {at} is residue")),
            "{err}"
        );
    }
}
