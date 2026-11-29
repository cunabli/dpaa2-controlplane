//! The capture-tap referee (mc-portal-backend design D10): the tap's kernel-boundary
//! payloads cross-checked against the journal's sent frames, so the journal says X,
//! the kernel boundary saw X, and restool sent Y.
//!
//! Attribution is the offline differential's walk (mc-portal-backend design D15): each
//! tap frame is attributed to a family and verb. A harness frame is compared raw, byte
//! for byte, against the journal frame it pairs with; without a harness pid the pairing
//! compares token-canonical forms. The verdict is a partition over the sitting's tap
//! frames with laws over its sums: every frame lands in exactly one bucket, and residue
//! fails even when every matched frame agrees.
//!
//! A refused tap frame pairs with a refused journal attempt the same way, by
//! command bytes, and their errnos must agree (mc-portal-backend design D18).
//! A refused tap frame with no journal twin is residue.
//!
//! A mixed sitting has two writers: restool carries some families, the harness
//! portal the rest. Given the harness pid, a v2 frame from any other pid is
//! foreign-writer before any matching: the journal holds portal sends only, so a
//! foreign frame is neither paired, chatter, nor residue. The harness frames keep
//! every law. An all-restool tapped leg is all foreign-writer by design; the byte
//! law bites on portal legs. Without a harness pid every frame is judged as the
//! harness's, the v1 behavior.
//!
//! The partition claims only what the tap can see. Its predicate admits restool and
//! this harness's own pid; a writer outside both (another process, an in-kernel driver
//! talking to its own portal) never crosses the tap, so its frames are in no bucket.

use dpaa2_trace::{Attempt, Outcome as Sent};

use super::capture::Corpus;
use super::differential::{self, Outcome};

/// Where one tap frame landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    /// Paired with the journal frame of this seq, byte-equal (raw for a harness
    /// frame, token-canonical otherwise).
    Agreed {
        /// The journal capture's seq.
        seq: u64,
    },
    /// Paired with a journal frame, yet the two disagree.
    Mismatched {
        /// The journal attempt's seq.
        seq: u64,
        /// The journal attempt's family.
        family: &'static str,
        /// The journal attempt's verb.
        verb: &'static str,
        /// What disagrees.
        field: Field,
    },
    /// A refusal paired with the refused journal attempt of this seq, the
    /// command bytes and the errno equal.
    Refused {
        /// The journal attempt's seq.
        seq: u64,
        /// The errno both sides saw.
        errno: i32,
    },
    /// Bracketing chatter from the differential's closed word set, journaled by no
    /// one: restool's open, version, and close around each of its verbs.
    Chatter,
    /// Neither paired nor chatter: a frame the journal cannot explain.
    Residue,
    /// Sent by a writer other than the harness, never paired with the journal.
    ForeignWriter {
        /// The writer's pid.
        pid: u32,
    },
}

/// Where a paired tap frame and journal attempt disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The first differing command byte, 0-based over the whole frame.
    Byte(usize),
    /// The errnos of a refusal on both sides.
    Errno {
        /// The errno the tap saw.
        tap: i32,
        /// The errno the journal kept.
        journal: i32,
    },
    /// One side answered, the other refused; `tap` is the tap's errno, if any.
    Outcome {
        /// The tap's errno, `None` when the tap saw an answer.
        tap: Option<i32>,
    },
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
    /// Paired refusals.
    pub refused: usize,
    /// Unexplained.
    pub residue: usize,
    /// Another writer's frames.
    pub foreign: usize,
}

/// A refereed sitting: one row per tap frame, and the journal frames the tap never
/// saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Referee {
    /// One row per tap frame, in tap order.
    pub rows: Vec<Row>,
    /// The journal attempts no tap frame paired with, by seq.
    pub unwitnessed: Vec<(u64, &'static str, &'static str)>,
}

/// The canonical form a frame is compared in: the differential's, else the raw bytes
/// (open and close frames carry no verb to render).
fn canonical(family: Option<&str>, cmd: &[u8; 64]) -> [u8; 64] {
    family
        .and_then(|f| differential::canonical(f, cmd))
        .unwrap_or(*cmd)
}

/// Referees the `tap` corpus of a sitting against the `journal` attempts of the same
/// run, in order. `harness` is the harness pid; `None` judges every frame as the
/// harness's.
///
/// # Errors
///
/// Returns the attribution walk's error (a token no prior OPEN minted), a frame
/// that is not 64 bytes, or, given `harness`, a frame with no pid.
pub fn referee(tap: &Corpus, journal: &[Attempt], harness: Option<u32>) -> Result<Referee, String> {
    let reports = differential::diff(tap)?;
    let mut cursor = 0;
    let mut rows = Vec::with_capacity(reports.len());
    for (at, (step, report)) in tap.steps.iter().zip(&reports).enumerate() {
        let cmd: &[u8; 64] = step
            .cmd
            .as_slice()
            .try_into()
            .map_err(|_| format!("tap frame {at}: frame is not 64 bytes"))?;
        if let Some(harness) = harness {
            let pid = step
                .pid
                .ok_or_else(|| format!("tap frame {at}: no pid to tell its writer by"))?;
            if pid != harness {
                rows.push(Row {
                    family: report.family,
                    verb: report.verb,
                    bucket: Bucket::ForeignWriter { pid },
                });
                continue;
            }
        }
        // ponytail: greedy in-order pairing on the command word; without a harness pid a
        // restool frame with the journal head's word pairs first.
        let refusal = step.refusal();
        let bucket = match journal.get(cursor) {
            Some(j) if j.command[6..8] == cmd[6..8] => {
                cursor += 1;
                // A harness frame pairs raw, token included
                // (mc-portal-backend design D10); a pid-less pairing compares canonical forms.
                let (seen, sent) = if harness.is_some() {
                    (*cmd, j.command)
                } else {
                    (
                        canonical(report.family, cmd),
                        canonical(Some(j.family), &j.command),
                    )
                };
                let mismatch = |field| Bucket::Mismatched {
                    seq: j.seq,
                    family: j.family,
                    verb: j.verb,
                    field,
                };
                match (
                    seen.iter().zip(sent).position(|(a, b)| *a != b),
                    refusal,
                    j.outcome,
                ) {
                    (Some(byte), _, _) => mismatch(Field::Byte(byte)),
                    (None, None, Sent::Answered(_)) => Bucket::Agreed { seq: j.seq },
                    (None, Some(tap), Sent::Refused { errno }) if tap == errno => {
                        Bucket::Refused { seq: j.seq, errno }
                    }
                    (None, Some(tap), Sent::Refused { errno }) => mismatch(Field::Errno {
                        tap,
                        journal: errno,
                    }),
                    (None, tap, _) => mismatch(Field::Outcome { tap }),
                }
            }
            _ if refusal.is_none() && report.outcome == Outcome::Chatter => Bucket::Chatter,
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
                Bucket::Refused { .. } => &mut sums.refused,
                Bucket::Residue => &mut sums.residue,
                Bucket::ForeignWriter { .. } => &mut sums.foreign,
            } += 1;
        }
        sums
    }

    /// The laws: no paired frame differs, no frame is residue, every journal frame
    /// crossed the tap, and the buckets sum to the pinned tap total.
    ///
    /// # Errors
    ///
    /// Names the first broken law: a mismatch by seq, family, verb, and field; a
    /// residue frame by tap index and attribution; an unwitnessed journal attempt.
    pub fn check(&self, pinned_total: usize) -> Result<(), String> {
        for row in &self.rows {
            if let Bucket::Mismatched {
                seq,
                family,
                verb,
                field,
            } = row.bucket
            {
                let saw = match field {
                    Field::Byte(byte) => format!("a different frame, first at byte {byte}"),
                    Field::Errno { tap, journal } => {
                        format!("errno {tap} where the journal kept errno {journal}")
                    }
                    Field::Outcome { tap: Some(errno) } => {
                        format!("errno {errno} where the journal kept an answer")
                    }
                    Field::Outcome { tap: None } => {
                        "an answer where the journal kept a refusal".to_owned()
                    }
                };
                return Err(format!(
                    "journal seq {seq} ({family}.{verb}): the tap saw {saw}"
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
        let total = sums.agreed
            + sums.mismatched
            + sums.chatter
            + sums.refused
            + sums.residue
            + sums.foreign;
        if total != pinned_total {
            return Err(format!("buckets sum to {total}, pinned {pinned_total}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dpaa2_trace::Provenance;

    /// A banked V-HARVEST-1 sitting: restool wiring dprc containers.
    const SITTING: &str =
        include_str!("../../../../models/board/V-HARVEST-1/corpus/capture-phase-3-dprc-wiring.mc");

    /// The journal a run that sent the sitting's verb frames itself would have kept:
    /// every frame the walk does not call chatter, in order, its attribution stamped.
    fn reconstructed(tap: &Corpus) -> Vec<Attempt> {
        let reports = differential::diff(tap).unwrap();
        tap.steps
            .iter()
            .zip(&reports)
            .filter(|(_, r)| r.outcome != Outcome::Chatter)
            .enumerate()
            .map(|(seq, (step, r))| Attempt {
                seq: seq as u64,
                command: step.cmd.as_slice().try_into().unwrap(),
                outcome: step.refusal().map_or_else(
                    || Sent::Answered(step.rsp.as_slice().try_into().unwrap()),
                    |errno| Sent::Refused { errno },
                ),
                family: r.family.unwrap_or("unattributed"),
                verb: r.verb.map_or("unknown", |(_, verb)| verb),
                provenance: Provenance::Synthetic,
            })
            .collect()
    }

    /// Self-check replay: the sitting refereed against its own reconstructed journal
    /// is clean, with the partition's sums pinned.
    #[test]
    fn a_banked_sitting_referees_clean_against_its_journal() {
        let tap = Corpus::parse(SITTING).unwrap();
        let journal = reconstructed(&tap);
        let refereed = referee(&tap, &journal, None).unwrap();
        refereed.check(1125).unwrap();
        assert_eq!(
            refereed.sums(),
            Sums {
                agreed: 861,
                mismatched: 0,
                chatter: 264,
                refused: 0,
                residue: 0,
                foreign: 0,
            }
        );
        assert_eq!(refereed.sums().agreed, journal.len());
    }

    /// A sibling-crate exporter implements the leaf seam over a banked journal.
    #[test]
    fn a_verify_side_exporter_implements_the_leaf_seam() {
        struct Answered(usize);
        impl dpaa2_trace::Exporter for Answered {
            fn export(&mut self, attempts: &[Attempt]) {
                self.0 += attempts.iter().filter_map(Attempt::capture).count();
            }
        }
        let journal = reconstructed(&Corpus::parse(SITTING).unwrap());
        let mut answered = Answered(0);
        dpaa2_trace::Exporter::export(&mut answered, &journal);
        assert_eq!(answered.0, 861);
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
        let err = referee(&tap, &journal, None)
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
        let refereed = referee(&tap, &journal, None).unwrap();
        assert_eq!(refereed.sums().residue, 1);
        assert_eq!(refereed.sums().mismatched, 0);
        let err = refereed.check(tap.steps.len()).unwrap_err();
        assert!(
            err.starts_with(&format!("tap frame {at} is residue")),
            "{err}"
        );
    }

    /// A 64-byte frame: `prefix` then zeros.
    fn frame(prefix: &[u8]) -> [u8; 64] {
        let mut f = [0u8; 64];
        f[..prefix.len()].copy_from_slice(prefix);
        f
    }

    /// The `dprc list` bracket as v2 tap lines (the 6.3/6.4 null-hypothesis
    /// pattern): firmware version and OPEN chatter, an answered `get_obj_count`,
    /// a `get_obj` refused with errno 13, and CLOSE chatter.
    fn v2_sitting(with_refusal: bool) -> Corpus {
        Corpus::parse(&harness_lines(with_refusal)).unwrap()
    }

    /// One v2 CMD/RSP pair written by `pid` on its own tid.
    fn pair_by(pid: u32, cmd: &[u8; 64], ret: i64, rsp: &[u8; 64]) -> String {
        let line = |kind: &str, count: String, f: &[u8; 64]| {
            let esc: String = f
                .iter()
                .map(|&b| match b {
                    0x20..=0x7e => (b as char).to_string(),
                    _ => format!("\\x{b:02x}"),
                })
                .collect();
            format!("{kind} ns=1 cpu=0 pid={pid} tid={pid} {count} comm=w{pid} {esc}\n")
        };
        line("CMD", "fd=3".to_owned(), cmd) + &line("RSP", format!("ret={ret}"), rsp)
    }

    /// The v2 sitting's lines, all written by the harness pid 7.
    fn harness_lines(with_refusal: bool) -> String {
        let pair = |cmd: &[u8; 64], ret: i64, rsp: &[u8; 64]| pair_by(7, cmd, ret, rsp);
        let refused = frame(&[0, 0, 1, 0, 0x3e, 0x03, 0xa1, 0x15]);
        let mut text = [
            pair(
                &frame(&[0, 0, 1, 0, 0, 0, 0x11, 0x83]),
                0,
                &frame(&[0xd1, 0, 0, 0, 0, 0, 0x11, 0x83]),
            ),
            pair(
                &frame(&[0, 0, 1, 0, 0, 0, 0x51, 0x80, 0x01]),
                0,
                &frame(&[0xd1, 0, 0, 0, 0x3e, 0x03, 0x51, 0x80, 0x01]),
            ),
            pair(
                &frame(&[0, 0, 1, 0, 0x3e, 0x03, 0x91, 0x15]),
                0,
                &frame(&[0xd1, 0, 0, 0, 0x3e, 0x03, 0x91, 0x15, 0, 0, 0, 0, 0x61]),
            ),
        ]
        .concat();
        if with_refusal {
            text += &pair(&refused, -13, &refused);
        }
        text += &pair(
            &frame(&[0, 0, 1, 0, 0x3e, 0x03, 0x01, 0x80]),
            0,
            &frame(&[0xd1, 0, 0, 0, 0x3e, 0x03, 0x01, 0x80]),
        );
        text
    }

    /// The v2 sitting's journal: the answered verb, then the refused one.
    fn v2_journal(errno: i32) -> Vec<Attempt> {
        let tap = v2_sitting(true);
        let command = |at: usize| -> [u8; 64] { tap.steps[at].cmd.as_slice().try_into().unwrap() };
        vec![
            Attempt {
                seq: 0,
                command: command(2),
                outcome: Sent::Answered(tap.steps[2].rsp.as_slice().try_into().unwrap()),
                family: "dprc",
                verb: "get_obj_count",
                provenance: Provenance::Synthetic,
            },
            Attempt {
                seq: 1,
                command: command(3),
                outcome: Sent::Refused { errno },
                family: "dprc",
                verb: "get_obj",
                provenance: Provenance::Synthetic,
            },
        ]
    }

    /// Answered pair, refusal, and chatter each land in their bucket, the
    /// refusal keeping its errno, and the buckets foot to the tap total.
    #[test]
    fn a_v2_sitting_buckets_answered_refused_and_chatter() {
        let refereed = referee(&v2_sitting(true), &v2_journal(13), None).unwrap();
        refereed.check(5).unwrap();
        let buckets: Vec<Bucket> = refereed.rows.iter().map(|r| r.bucket).collect();
        assert_eq!(
            buckets,
            [
                Bucket::Chatter,
                Bucket::Chatter,
                Bucket::Agreed { seq: 0 },
                Bucket::Refused { seq: 1, errno: 13 },
                Bucket::Chatter,
            ]
        );
        assert_eq!(refereed.sums().refused, 1);
    }

    /// Errno control: equal command bytes with a different errno fail naming
    /// the step and the field.
    #[test]
    fn a_refusal_with_another_errno_fails_naming_the_step() {
        let err = referee(&v2_sitting(true), &v2_journal(1), None)
            .unwrap()
            .check(5)
            .unwrap_err();
        assert_eq!(
            err,
            "journal seq 1 (dprc.get_obj): the tap saw errno 13 where the journal kept errno 1"
        );
    }

    /// Residue control: a tap refusal with no journal twin is residue by tap
    /// index; a journal refusal the tap never saw is unwitnessed.
    #[test]
    fn an_unmatched_refusal_fails_on_either_side() {
        let mut journal = v2_journal(13);
        let refused = journal.pop().unwrap();
        let err = referee(&v2_sitting(true), &journal, None)
            .unwrap()
            .check(5)
            .unwrap_err();
        assert!(err.starts_with("tap frame 3 is residue"), "{err}");
        journal.push(refused);
        let err = referee(&v2_sitting(false), &journal, None)
            .unwrap()
            .check(4)
            .unwrap_err();
        assert_eq!(err, "journal seq 1 (dprc.get_obj) never crossed the tap");
    }

    /// A mixed sitting: restool (pid 9) runs its own session, a verb and an
    /// errno-6 refusal with no journal twin, interleaved line by line with the
    /// harness (pid 7). `extra` repeats the harness verb with no twin.
    fn mixed(extra: bool) -> Corpus {
        let harness: Vec<String> = harness_lines(true)
            .lines()
            .map(|l| format!("{l}\n"))
            .collect();
        let restool_verb = frame(&[0, 0, 1, 0, 0x44, 0x04, 0xa1, 0x15]);
        let restool = [
            pair_by(
                9,
                &frame(&[0, 0, 1, 0, 0, 0, 0x51, 0x80, 0x02]),
                0,
                &frame(&[0xd1, 0, 0, 0, 0x44, 0x04, 0x51, 0x80, 0x02]),
            ),
            pair_by(
                9,
                &frame(&[0, 0, 1, 0, 0x44, 0x04, 0x91, 0x15]),
                0,
                &frame(&[0xd1, 0, 0, 0, 0x44, 0x04, 0x91, 0x15]),
            ),
            pair_by(9, &restool_verb, -6, &restool_verb),
            pair_by(
                9,
                &frame(&[0, 0, 1, 0, 0x44, 0x04, 0x01, 0x80]),
                0,
                &frame(&[0xd1, 0, 0, 0, 0x44, 0x04, 0x01, 0x80]),
            ),
        ];
        // Harness pairs are lines 2k, 2k+1: version, open, count, get_obj, close.
        let h = |k: usize| harness[2 * k].clone() + &harness[2 * k + 1];
        let mut text = h(0) + &h(1) + &restool[0] + &restool[1] + &h(2);
        if extra {
            text += &h(2);
        }
        text += &(restool[2].clone() + &h(3) + &restool[3] + &h(4));
        Corpus::parse(&text).unwrap()
    }

    /// Given the harness pid, restool's verb and refusal are foreign-writer and
    /// the run passes; the harness frames keep their buckets, all in the sum.
    #[test]
    fn a_mixed_sitting_sets_the_other_writer_aside() {
        let refereed = referee(&mixed(false), &v2_journal(13), Some(7)).unwrap();
        refereed.check(9).unwrap();
        let buckets: Vec<Bucket> = refereed.rows.iter().map(|r| r.bucket).collect();
        let foreign = Bucket::ForeignWriter { pid: 9 };
        assert_eq!(
            buckets,
            [
                Bucket::Chatter,
                Bucket::Chatter,
                foreign,
                foreign,
                Bucket::Agreed { seq: 0 },
                foreign,
                Bucket::Refused { seq: 1, errno: 13 },
                foreign,
                Bucket::Chatter,
            ]
        );
        assert_eq!(refereed.sums().foreign, 4);
    }

    /// Residue control: a harness frame with no twin stays fatal by tap index.
    #[test]
    fn a_harness_frame_with_no_twin_is_still_residue() {
        let err = referee(&mixed(true), &v2_journal(13), Some(7))
            .unwrap()
            .check(10)
            .unwrap_err();
        assert!(err.starts_with("tap frame 5 is residue"), "{err}");
    }

    /// With no harness pid the same sitting is judged as today: restool's verb
    /// takes the journal head, the harness verbs fall to residue, and the run fails.
    #[test]
    fn without_a_harness_pid_the_mixed_sitting_fails_as_before() {
        let refereed = referee(&mixed(false), &v2_journal(13), None).unwrap();
        assert_eq!(refereed.sums().residue, 2);
        assert_eq!(refereed.sums().foreign, 0);
        assert!(refereed.check(9).is_err());
    }

    /// The V-FLIP-DPIO-1 rev2 shape: a dprc OPEN, a dprc-word child create (0x903,
    /// token 934) journaled under its ledger subject dpio, and a dprc CLOSE, all
    /// sent by the harness pid 7, with the journal the portal keeps for it.
    fn cross_family() -> (Corpus, Vec<Attempt>) {
        let open = frame(&[0, 0, 1, 0, 0, 0, 0x51, 0x80, 0x01]);
        let create = frame(&[0, 0, 1, 0, 0xa6, 0x03, 0x31, 0x90, 0, 0, 0, 0, 0x02]);
        let close = frame(&[0, 0, 1, 0, 0xa6, 0x03, 0x01, 0x80]);
        let text = [
            pair_by(
                7,
                &open,
                0,
                &frame(&[0xd1, 0, 0, 0, 0xa6, 0x03, 0x51, 0x80, 0x01]),
            ),
            pair_by(
                7,
                &create,
                0,
                &frame(&[0xd1, 0, 0, 0, 0xa6, 0x03, 0x31, 0x90, 5]),
            ),
            pair_by(
                7,
                &close,
                0,
                &frame(&[0xd1, 0, 0, 0, 0xa6, 0x03, 0x01, 0x80]),
            ),
        ]
        .concat();
        let tap = Corpus::parse(&text).unwrap();
        let journal = portal_journal(&tap);
        (tap, journal)
    }

    /// The journal the portal keeps for a [`cross_family`] tap: byte-identical frames,
    /// the session under dprc, the create under dpio.
    fn portal_journal(tap: &Corpus) -> Vec<Attempt> {
        [("dprc", "open"), ("dpio", "create"), ("dprc", "close")]
            .into_iter()
            .zip(&tap.steps)
            .enumerate()
            .map(|(seq, ((family, verb), step))| Attempt {
                seq: seq as u64,
                command: step.cmd.as_slice().try_into().unwrap(),
                outcome: Sent::Answered(step.rsp.as_slice().try_into().unwrap()),
                family,
                verb,
                provenance: Provenance::Synthetic,
            })
            .collect()
    }

    /// A harness frame pairs raw: the create whose journal family (dpio) is not
    /// the frame's decoding family (dprc) still agrees, token intact.
    #[test]
    fn a_cross_family_harness_create_referees_clean() {
        let (tap, journal) = cross_family();
        let refereed = referee(&tap, &journal, Some(7)).unwrap();
        refereed.check(3).unwrap();
        assert_eq!(refereed.sums().agreed, 3);
        assert_eq!(refereed.sums().mismatched, 0);
        // The pre-fix trigger is present: the walk decodes the create as dprc.
        assert_eq!(refereed.rows[1].family, Some("dprc"));
        assert_ne!(refereed.rows[1].family, Some(journal[1].family));
    }

    /// Negative control: one flipped payload byte in the journaled create fails
    /// naming the journal's seq, family, and verb.
    #[test]
    fn a_cross_family_harness_create_with_a_flipped_byte_fails() {
        let (tap, mut journal) = cross_family();
        journal[1].command[12] ^= 0x01;
        let err = referee(&tap, &journal, Some(7))
            .unwrap()
            .check(3)
            .unwrap_err();
        assert_eq!(
            err,
            "journal seq 1 (dpio.create): the tap saw a different frame, first at byte 12"
        );
    }

    /// A harness pid with a frame that carries none is a named error, never a
    /// silent default to the harness.
    #[test]
    fn a_frame_with_no_pid_cannot_be_told_by_writer() {
        let tap = Corpus::parse(SITTING).unwrap();
        let err = referee(&tap, &[], Some(7)).unwrap_err();
        assert_eq!(err, "tap frame 0: no pid to tell its writer by");
    }
}
