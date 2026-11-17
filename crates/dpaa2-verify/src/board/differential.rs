//! The offline byte-differential (mc-portal-backend design D15; bead
//! dpaa2-controlplane-lah.21): every banked CMD frame is attributed to a
//! family, re-rendered through that family's typed verbs, and diffed full
//! width against its token-canonical capture.
//!
//! Matching is per command, never per stream, so restool's open, version,
//! and close chatter is just more frames: re-rendered when a verb carries
//! them, out of gate otherwise. Only CMD frames are diffed; RSP decode
//! fidelity is owned by the hal's 5.1 decode fixtures.

use std::collections::HashMap;

use dpaa2_hal::families::{dpbp, dpcon, dpdmux, dpio, dpmac, dpmcp, dpni, dprc, dpseci, dpsw};
use dpaa2_hal::{
    Dpbp, Dpcon, Dpdmux, Dpio, Dpmac, Dpmcp, Dpni, Dprc, Dpseci, Dpsw, Family, Rerender,
};

use super::capture::Corpus;

/// `*_CMDID_CLOSE`, base 0x800 in every `restool/mc_v10/fsl_*_cmd.h`.
const CLOSE_BASE: u16 = 0x800;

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

const FAMILIES: [Row; 10] = [
    row::<Dpbp>(dpbp::rerender),
    row::<Dpcon>(dpcon::rerender),
    row::<Dpdmux>(dpdmux::rerender),
    row::<Dpio>(dpio::rerender),
    row::<Dpmac>(dpmac::rerender),
    row::<Dpmcp>(dpmcp::rerender),
    row::<Dpni>(dpni::rerender),
    row::<Dprc>(dprc::rerender),
    row::<Dpseci>(dpseci::rerender),
    row::<Dpsw>(dpsw::rerender),
];

/// What the differential found for one CMD frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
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
    /// No verb carries the command word (OPEN, CLOSE, version queries, and
    /// any word outside the typed vocabulary).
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
    pub outcome: Outcome,
}

/// Runs the differential over one parsed corpus, one row per CMD in order.
///
/// # Errors
///
/// Returns a named error when a tokened CMD carries a token no prior OPEN in
/// the same corpus minted (the intra-corpus token-coherence law, mc-portal-backend design D15).
pub fn diff(corpus: &Corpus) -> Result<Vec<Report>, String> {
    let mut live: HashMap<u16, &Row> = HashMap::new();
    let mut rows = Vec::with_capacity(corpus.steps.len());
    for (at, step) in corpus.steps.iter().enumerate() {
        let base = step.cmd_id >> 4;
        let cmd: &[u8; 64] = step
            .cmd
            .as_slice()
            .try_into()
            .map_err(|_| format!("command {at}: frame is not 64 bytes"))?;
        let family = if let Some(opened) = FAMILIES.iter().find(|f| f.open == base) {
            if step.ret == 0 && step.rsp[2] == 0 {
                live.insert(u16::from_le_bytes([step.rsp[4], step.rsp[5]]), opened);
            }
            Some(opened)
        } else if step.token == 0 {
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
            }
            Some(owner)
        };
        rows.push(judge(family, cmd));
    }
    Ok(rows)
}

/// The row for one frame attributed to `family`.
fn judge(family: Option<&Row>, cmd: &[u8; 64]) -> Report {
    let Some(family) = family else {
        return Report {
            family: None,
            verb: None,
            outcome: Outcome::OutOfGate,
        };
    };
    let (verb, outcome) = match (family.rerender)(cmd) {
        Rerender::NotInFamily => (None, Outcome::OutOfGate),
        Rerender::OutOfDomain { subject, name } => (Some((subject, name)), Outcome::Undecodable),
        Rerender::Rendered {
            subject,
            name,
            canonical,
            rendered,
        } => {
            let outcome = canonical
                .iter()
                .zip(rendered)
                .position(|(a, b)| *a != b)
                .map_or(Outcome::Clean, |byte| Outcome::Diverged { byte });
            (Some((subject, name)), outcome)
        }
    };
    Report {
        family: Some(family.name),
        verb,
        outcome,
    }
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
        assert_eq!(rows[1].outcome, Outcome::Clean);
        let reused = Corpus {
            steps: vec![open, get_attr.clone(), close, get_attr],
        };
        assert!(diff(&reused).is_err());
    }
}
