//! The offline byte-differential (mc-portal-backend design D15; bead
//! dpaa2-controlplane-lah.21): every banked CMD frame is attributed to a
//! family, re-rendered through that family's typed verbs, and diffed full
//! width against its token-canonical capture.
//!
//! Matching is per command, never per stream, so restool's open, version,
//! and close chatter is just more frames, classified as chatter from a closed
//! word set. Only CMD frames are diffed; RSP decode fidelity is owned by the
//! hal's 5.1 decode fixtures. The verdict is a total partition with laws
//! over its sums, so residue fails even when every matched frame is clean.
//!
//! The walk and the judgment are two passes: [`decode`](crate::board::differential::decode) names each frame as a
//! trace-IR attempt with decoded-corpus provenance, and [`diff`](crate::board::differential::diff) judges those
//! attempts (trace-consolidation design D4).

use std::collections::{BTreeSet, HashMap};

use dpaa2_hal::families::{
    dpaiop, dpbp, dpci, dpcon, dpdcei, dpdmai, dpdmux, dpio, dpmac, dpmcp, dpni, dprc, dprtc,
    dpseci, dpsw,
};
use dpaa2_hal::{
    Dpaiop, Dpbp, Dpci, Dpcon, Dpdcei, Dpdmai, Dpdmux, Dpio, Dpmac, Dpmcp, Dpni, Dprc, Dprtc,
    Dpseci, Dpsw, Family, Rerender,
};
use dpaa2_trace::{Attempt, Outcome, Provenance};

use super::capture::Corpus;

/// `*_CMDID_CLOSE`, base 0x800 in every `restool/mc_v10/fsl_*_cmd.h`.
const CLOSE_BASE: u16 = 0x800;

/// Token-0 chatter words outside every family's verbs, by command base: each
/// family's `GET_API_VERSION` and `DPMNG_CMDID_GET_VERSION`, as the IR verb
/// catalogue spells their words (`data/dpaa2/gen/dpaa2.json`). dprc has no
/// catalogued `GET_API_VERSION`, and neither has dpdbg.
const CHATTER: [(u16, &str, &str); 15] = [
    (0xa0a, "dpaiop", "get_api_version"),
    (0xa04, "dpbp", "get_api_version"),
    (0xa07, "dpci", "get_api_version"),
    (0xa08, "dpcon", "get_api_version"),
    (0xa0d, "dpdcei", "get_api_version"),
    (0xa0e, "dpdmai", "get_api_version"),
    (0xa06, "dpdmux", "get_api_version"),
    (0xa03, "dpio", "get_api_version"),
    (0xa0c, "dpmac", "get_api_version"),
    (0xa0b, "dpmcp", "get_api_version"),
    (0xa01, "dpni", "get_api_version"),
    (0xa10, "dprtc", "get_api_version"),
    (0xa09, "dpseci", "get_api_version"),
    (0xa02, "dpsw", "get_api_version"),
    (0x831, "dpmng", "get_version"),
];

/// The verb names chatter attempts carry, as the portal backend stamps them.
/// No family verb uses one, so the name alone tells chatter apart.
pub(crate) const CHATTER_VERBS: [&str; 4] = ["open", "close", "get_api_version", "get_version"];

/// The 16-byte string fields, as frame offsets, of the verbs whose captures
/// carry them. restool copies its whole uninitialized buffers, so bytes past
/// each NUL are capture artifact and are zeroed before decode and diff (the
/// 3.2 label-field mask rule; bead dpaa2-controlplane-lah.21). The hal decode
/// stays strict. A field here that is not a string fires the ADR-0026
/// per-verb layout trigger.
const STRING_FIELDS: [(&str, u16, &[usize]); 3] = [
    // set_obj_label: label at params 8, obj_type at params 24.
    ("dprc", 0x161, &[16, 32]),
    // create_cont: label at params 16.
    ("dprc", 0x151, &[24]),
    // get_res_count: type at params 8.
    ("dprc", 0x15b, &[16]),
];

/// One family the differential can attribute to: its name, its OPEN
/// command base, and its re-render dispatcher.
struct Row {
    name: &'static str,
    open: u16,
    rerender: fn(&[u8; 64]) -> Rerender,
}

const fn row<F: Family>(rerender: fn(&[u8; 64]) -> Rerender) -> Row {
    Row {
        name: F::NAME,
        open: F::OPEN.base(),
        rerender,
    }
}

/// Every openable family, by name. dpdbg has no row: the catalogue gives it
/// no OPEN and no token-scoped verbs, so its create and destroy decode
/// through dprc's row (tier-c-families design D8).
const FAMILIES: [Row; 15] = [
    row::<Dpaiop>(dpaiop::rerender),
    row::<Dpbp>(dpbp::rerender),
    row::<Dpci>(dpci::rerender),
    row::<Dpcon>(dpcon::rerender),
    row::<Dpdcei>(dpdcei::rerender),
    row::<Dpdmai>(dpdmai::rerender),
    row::<Dpdmux>(dpdmux::rerender),
    row::<Dpio>(dpio::rerender),
    row::<Dpmac>(dpmac::rerender),
    row::<Dpmcp>(dpmcp::rerender),
    row::<Dpni>(dpni::rerender),
    row::<Dprc>(dprc::rerender),
    row::<Dprtc>(dprtc::rerender),
    row::<Dpseci>(dpseci::rerender),
    row::<Dpsw>(dpsw::rerender),
];

/// What the differential found for one CMD frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The re-render equals the token-canonical capture, all 64 bytes.
    Clean,
    /// The re-render differs; `byte` is the first differing frame index.
    Diverged {
        /// The first diverging byte, 0-based over the whole 64-byte frame.
        byte: usize,
    },
    /// A verb carries the command word but the captured operand bytes have
    /// no typed value: a real restool frame the vocabulary cannot express.
    Undecodable,
    /// Bracketing chatter from the closed set: OPEN, CLOSE, a family's
    /// `GET_API_VERSION`, or the firmware `GET_VERSION`.
    Chatter,
    /// An attributed frame no verb and no chatter word carries: residue.
    OutOfGate,
}

/// One CMD frame's report row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// The attributed family, `None` for a token-0 word no family carries.
    pub family: Option<&'static str>,
    /// The matched verb as its ledger `(subject, name)`, when a verb matched.
    pub verb: Option<(&'static str, &'static str)>,
    /// The per-frame verdict.
    pub verdict: Verdict,
}

/// One corpus frame as the attribution walk names it, in corpus order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoded {
    /// A chatter or verb frame, named under its ledger id halves; seq is the
    /// frame's corpus index.
    Attempt(Attempt),
    /// A frame no verb or chatter word names, so it forms no attempt:
    /// residue, attributed to `family` when the walk found one.
    Residue {
        /// The attributed family, `None` for a token-0 word no family carries.
        family: Option<&'static str>,
    },
}

/// Runs the differential over one parsed corpus, one row per CMD in order.
///
/// # Errors
///
/// Returns [`decode`]'s errors.
pub fn diff(corpus: &Corpus) -> Result<Vec<Report>, String> {
    Ok(decode(corpus)?.iter().map(judge).collect())
}

/// Names every frame of one parsed corpus, chatter included, as a trace-IR
/// attempt with decoded-corpus provenance; frames no name fits stay residue.
///
/// # Errors
///
/// Returns a named error when a frame is not 64 bytes, or when a tokened CMD
/// carries a token no prior OPEN in the same corpus minted (the intra-corpus
/// token-coherence law, mc-portal-backend design D15).
pub fn decode(corpus: &Corpus) -> Result<Vec<Decoded>, String> {
    let mut live: HashMap<u16, &Row> = HashMap::new();
    let mut rows = Vec::with_capacity(corpus.steps.len());
    for (at, step) in corpus.steps.iter().enumerate() {
        let base = step.cmd_id >> 4;
        let cmd: &[u8; 64] = step
            .cmd
            .as_slice()
            .try_into()
            .map_err(|_| format!("command {at}: frame is not 64 bytes"))?;
        let rsp: [u8; 64] = step
            .rsp
            .as_slice()
            .try_into()
            .map_err(|_| format!("command {at}: response is not 64 bytes"))?;
        let named = |family, verb| {
            Decoded::Attempt(Attempt {
                seq: at as u64,
                command: *cmd,
                outcome: step
                    .refusal()
                    .map_or(Outcome::Answered(rsp), |errno| Outcome::Refused { errno }),
                family,
                verb,
                provenance: Provenance::DecodedCorpus,
            })
        };
        if let Some(opened) = FAMILIES.iter().find(|f| f.open == base) {
            if step.ret == 0 && step.rsp[2] == 0 {
                live.insert(u16::from_le_bytes([step.rsp[4], step.rsp[5]]), opened);
            }
            rows.push(named(opened.name, "open"));
            continue;
        }
        if step.token == 0
            && let Some((_, family, verb)) = CHATTER.iter().find(|(word, ..)| *word == base)
        {
            rows.push(named(family, verb));
            continue;
        }
        let family = if step.token == 0 {
            let mut carriers = FAMILIES
                .iter()
                .filter(|f| (f.rerender)(cmd) != Rerender::NotInFamily);
            match (carriers.next(), carriers.next()) {
                (Some(only), None) => Some(only),
                _ => None,
            }
        } else {
            let owner = *live.get(&step.token).ok_or_else(|| {
                format!(
                    "command {at}: token {:#06x} was not minted by a prior OPEN (mc-portal-backend design D15)",
                    step.token
                )
            })?;
            if base == CLOSE_BASE {
                live.remove(&step.token);
                rows.push(named(owner.name, "close"));
                continue;
            }
            Some(owner)
        };
        rows.push(
            match family.map(|f| (f, (f.rerender)(&masked(f.name, cmd)))) {
                None => Decoded::Residue { family: None },
                Some((f, Rerender::NotInFamily)) => Decoded::Residue {
                    family: Some(f.name),
                },
                Some((
                    _,
                    Rerender::OutOfDomain { subject, name }
                    | Rerender::Rendered { subject, name, .. },
                )) => named(subject, name),
            },
        );
    }
    Ok(rows)
}

/// The capture with every string field's bytes past its NUL zeroed, for the
/// verbs [`STRING_FIELDS`] names.
fn masked(family: &str, cmd: &[u8; 64]) -> [u8; 64] {
    let mut cmd = *cmd;
    let base = u16::from_le_bytes([cmd[6], cmd[7]]) >> 4;
    let fields = STRING_FIELDS
        .iter()
        .filter(|(owner, word, _)| *owner == family && *word == base)
        .flat_map(|(_, _, starts)| starts.iter());
    for &start in fields {
        let field = &mut cmd[start..start + 16];
        if let Some(nul) = field.iter().position(|&b| b == 0) {
            field[nul..].fill(0);
        }
    }
    cmd
}

/// The token-canonical, string-masked form of a frame `family` carries: the frame
/// the diff compares (mc-portal-backend design D15). `None` when no verb of the
/// family renders it.
pub(crate) fn canonical(family: &str, cmd: &[u8; 64]) -> Option<[u8; 64]> {
    let row = FAMILIES.iter().find(|f| f.name == family)?;
    match (row.rerender)(&masked(row.name, cmd)) {
        Rerender::Rendered { canonical, .. } => Some(canonical),
        Rerender::NotInFamily | Rerender::OutOfDomain { .. } => None,
    }
}

/// The row for one decoded frame. A verb attempt re-renders through the family
/// whose verb carries its ledger id: the carrier, which differs from the id's
/// family for a dprc child create or destroy.
fn judge(decoded: &Decoded) -> Report {
    let attempt = match decoded {
        Decoded::Residue { family } => {
            return Report {
                family: *family,
                verb: None,
                verdict: Verdict::OutOfGate,
            };
        }
        Decoded::Attempt(attempt) if CHATTER_VERBS.contains(&attempt.verb) => {
            return Report {
                family: Some(attempt.family),
                verb: None,
                verdict: Verdict::Chatter,
            };
        }
        Decoded::Attempt(attempt) => attempt,
    };
    let id = (attempt.family, attempt.verb);
    let judged = FAMILIES.iter().find_map(|family| {
        let verdict = match (family.rerender)(&masked(family.name, &attempt.command)) {
            Rerender::OutOfDomain { subject, name } if (subject, name) == id => {
                Verdict::Undecodable
            }
            Rerender::Rendered {
                subject,
                name,
                canonical,
                rendered,
            } if (subject, name) == id => canonical
                .iter()
                .zip(rendered)
                .position(|(a, b)| *a != b)
                .map_or(Verdict::Clean, |byte| Verdict::Diverged { byte }),
            _ => return None,
        };
        Some((family.name, verdict))
    });
    match judged {
        Some((family, verdict)) => Report {
            family: Some(family),
            verb: Some(id),
            verdict,
        },
        None => Report {
            family: Some(attempt.family),
            verb: None,
            verdict: Verdict::OutOfGate,
        },
    }
}

/// The partition's bucket counts over a run (mc-portal-backend design D15).
/// Every report lands in exactly one bucket.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    /// Re-rendered byte-equal.
    pub clean: usize,
    /// Re-rendered with a differing byte.
    pub diverged: usize,
    /// Matched a verb whose operand bytes have no typed value.
    pub undecodable: usize,
    /// Bracketing chatter from the closed word set.
    pub chatter: usize,
    /// Attributed to a family, yet no verb or chatter word carries it.
    pub out_of_gate: usize,
    /// Attributed to no family.
    pub unattributed: usize,
}

impl Summary {
    /// Adds `reports` into the bucket counts.
    pub fn add(&mut self, reports: &[Report]) {
        for report in reports {
            let bucket = match (report.family, report.verdict) {
                (None, _) => &mut self.unattributed,
                (_, Verdict::Clean) => &mut self.clean,
                (_, Verdict::Diverged { .. }) => &mut self.diverged,
                (_, Verdict::Undecodable) => &mut self.undecodable,
                (_, Verdict::Chatter) => &mut self.chatter,
                (_, Verdict::OutOfGate) => &mut self.out_of_gate,
            };
            *bucket += 1;
        }
    }

    /// Every frame counted.
    #[must_use]
    pub fn total(&self) -> usize {
        self.clean
            + self.diverged
            + self.undecodable
            + self.chatter
            + self.out_of_gate
            + self.unattributed
    }

    /// The conservation laws: the buckets sum to the pinned corpus total, no
    /// frame diverges, and no residue is out of gate or unattributed.
    ///
    /// # Errors
    ///
    /// Names the first broken law.
    pub fn check(&self, pinned_total: usize) -> Result<(), String> {
        if self.total() != pinned_total {
            return Err(format!(
                "buckets sum to {}, pinned {pinned_total}",
                self.total()
            ));
        }
        if self.diverged != 0 {
            return Err(format!("{} frames diverged", self.diverged));
        }
        if self.out_of_gate != 0 || self.unattributed != 0 {
            return Err(format!(
                "residue: {} out of gate, {} unattributed",
                self.out_of_gate, self.unattributed
            ));
        }
        Ok(())
    }
}

/// Every verb the family dispatchers compile, as ledger `(subject, name)`:
/// each dispatcher is probed with every command base, so the set comes from
/// the same one list that declares the verbs.
#[must_use]
pub fn compiled_verbs() -> BTreeSet<(&'static str, &'static str)> {
    let mut verbs = BTreeSet::new();
    for family in &FAMILIES {
        for base in 0..0x1000u16 {
            let mut frame = [0u8; 64];
            frame[6..8].copy_from_slice(&((base << 4) | 1).to_le_bytes());
            match (family.rerender)(&frame) {
                Rerender::NotInFamily => {}
                Rerender::OutOfDomain { subject, name }
                | Rerender::Rendered { subject, name, .. } => {
                    verbs.insert((subject, name));
                }
            }
        }
    }
    verbs
}

/// The uncovered law, both ways: every compiled verb with no corpus instance
/// is named in `allowlist`, and every allowlist entry is a compiled verb with
/// no corpus instance (mc-portal-backend design D15).
///
/// # Errors
///
/// Names a newly uncovered verb or a stale allowlist entry.
pub fn check_uncovered(
    covered: &BTreeSet<(&str, &str)>,
    allowlist: &[(&str, &str)],
) -> Result<(), String> {
    let compiled = compiled_verbs();
    for verb in compiled.iter().filter(|v| !covered.contains(*v)) {
        if !allowlist.contains(verb) {
            return Err(format!(
                "{verb:?} has no corpus instance and is not allowlisted"
            ));
        }
    }
    for entry in allowlist {
        if covered.contains(entry) || !compiled.contains(entry) {
            return Err(format!("allowlist entry {entry:?} is stale"));
        }
    }
    Ok(())
}

/// The ledger cross-foot: every undecodable verb is a restool-backed row of
/// the IR ledger (`ledger` is the lx2160a export's JSON; ADR-0026), so no
/// portal-backed verb carries a frame its vocabulary cannot express.
///
/// # Errors
///
/// Names an undecodable verb with no ledger row or a non-restool backend, or
/// a ledger that does not parse.
pub fn check_ledger<'a>(
    undecodable: impl IntoIterator<Item = (&'a str, &'a str)>,
    ledger: &str,
) -> Result<(), String> {
    let ir: serde_json::Value = serde_json::from_str(ledger).map_err(|e| e.to_string())?;
    for (subject, name) in undecodable {
        let id = format!("{subject}.{name}");
        match ir["ledger"][&id]["backend"].as_str() {
            Some("restool") => {}
            other => {
                return Err(format!(
                    "undecodable {id} is backed by {other:?}, not restool"
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::capture::PortalStep;

    fn step(cmd_id: u16, token: u16, rsp_token: u16) -> PortalStep {
        let mut cmd = vec![0u8; 64];
        cmd[2] = 1;
        cmd[4..6].copy_from_slice(&token.to_le_bytes());
        cmd[6..8].copy_from_slice(&cmd_id.to_le_bytes());
        let mut rsp = vec![0u8; 64];
        rsp[4..6].copy_from_slice(&rsp_token.to_le_bytes());
        PortalStep {
            fd: 3,
            ret: 0,
            cmd_id,
            token,
            cmd,
            rsp,
            ns: None,
            cpu: None,
            pid: None,
            tid: None,
            comm: None,
        }
    }

    /// A tokened command whose token no prior OPEN minted breaks the
    /// coherence law loudly; after the OPEN it attributes, and after the
    /// CLOSE the token is dead again (mc-portal-backend design D15).
    #[test]
    fn token_coherence_is_a_law() {
        let get_attr = step(0x0041, 0x0111, 0);
        let orphan = Corpus {
            steps: vec![get_attr.clone()],
        };
        assert!(diff(&orphan).unwrap_err().contains("not minted"));

        let open = step(0x80c1, 0, 0x0111);
        let close = step(0x8001, 0x0111, 0);
        let bracket = Corpus {
            steps: vec![open.clone(), get_attr.clone(), close.clone()],
        };
        let rows = diff(&bracket).unwrap();
        assert_eq!(rows[1].family, Some("dpmac"));
        assert_eq!(rows[1].verdict, Verdict::Clean);
        let reused = Corpus {
            steps: vec![open, get_attr.clone(), close, get_attr],
        };
        assert!(diff(&reused).is_err());
    }

    /// Chatter is told apart by its verb name, so no compiled verb may carry one.
    #[test]
    fn no_compiled_verb_uses_a_chatter_name() {
        assert!(
            compiled_verbs()
                .iter()
                .all(|(_, name)| !CHATTER_VERBS.contains(name))
        );
    }

    /// The bracket decodes to decoded-corpus attempts in corpus order, its
    /// chatter stamped with the real command names.
    #[test]
    fn decode_names_chatter_and_verbs_as_attempts() {
        let open = step(0x80c1, 0, 0x0111);
        let get_attr = step(0x0041, 0x0111, 0);
        let close = step(0x8001, 0x0111, 0);
        let names: Vec<_> = decode(&Corpus {
            steps: vec![open, get_attr, close],
        })
        .unwrap()
        .into_iter()
        .map(|d| match d {
            Decoded::Attempt(a) => {
                assert_eq!(a.provenance, Provenance::DecodedCorpus);
                (a.seq, a.family, a.verb)
            }
            Decoded::Residue { .. } => panic!("residue"),
        })
        .collect();
        assert_eq!(
            names,
            [
                (0, "dpmac", "open"),
                (1, "dpmac", "get_attr"),
                (2, "dpmac", "close")
            ]
        );
    }

    /// Every catalogued tier-C verb decodes by name: as a compiled verb, or
    /// as the open, close, or API-version chatter the decode walk names
    /// (tier-c-families design D8).
    #[test]
    fn the_corpus_decode_names_every_tier_c_verb() {
        const TIER_C: [&str; 6] = ["dpaiop", "dpci", "dpdcei", "dpdmai", "dprtc", "dpdbg"];
        let ir: serde_json::Value =
            serde_json::from_str(include_str!("../../../../data/dpaa2/gen/dpaa2.json")).unwrap();
        let compiled = compiled_verbs();
        let mut seen = 0;
        for (id, verb) in ir["verbs"].as_object().expect("verb catalogue") {
            let (family, name) = id.split_once('.').expect("family.verb id");
            if !TIER_C.contains(&family) {
                continue;
            }
            seen += 1;
            let base = u16::try_from(verb["base"].as_u64().unwrap()).unwrap();
            let row = FAMILIES.iter().find(|f| f.name == family);
            let named = compiled.contains(&(family, name))
                || match name {
                    "open" => row.is_some_and(|f| f.open == base),
                    "close" => row.is_some() && base == CLOSE_BASE,
                    "get_api_version" => CHATTER.contains(&(base, family, name)),
                    _ => false,
                };
            assert!(named, "{id} (base {base:#05x}) decodes by no name");
        }
        assert_eq!(seen, 36, "catalogued tier-C verbs");
    }
}
