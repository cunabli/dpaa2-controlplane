//! Refusal disposition (ADR-0028; trace-consolidation design D8): a refused step is matched
//! against the indicator catalog before anything is filed. A match records a typed sighting
//! and files no finding; a novel refusal becomes a typed finding carrying the prefix, the
//! refusing step, and the model's reason.
//!
//! Matching judges the refusing journal entry's witnesses, the (family, verb) pairs of its
//! captures and attempts: the lifts walk records, and the raw frames ride only the entry.
//! Disposition is infallible, so a conformance run reports and never fails the build.

use dpaa2_api::plan::rollback::RunJournal;

use crate::board::differential::CHATTER_VERBS;
use crate::intent::catalog::Catalog;
use crate::intent::{conformance, lift, orchestration};

/// One matched occurrence of a catalog row (ADR-0028).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SightingRecord {
    /// The matched indicator's stable id.
    pub indicator: String,
    /// The refusing step's journal position.
    pub step: usize,
    /// The family and verb of the matched witness.
    pub witness: (String, String),
    /// The MC firmware the run occurred under.
    pub fw: String,
}

/// A refusal no catalog row explains (ADR-0028; trace-consolidation design D8).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Finding {
    /// The admitted or lifted actions before the refusing step, in order.
    pub prefix: Vec<String>,
    /// The refusing step's journal position.
    pub step: usize,
    /// The refused action, or the unliftable record.
    pub action: String,
    /// The model's reason.
    pub reason: String,
    /// The refusing entry's family/verb pairs.
    pub witnesses: Vec<(String, String)>,
}

/// What disposition files for one refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disposition {
    /// Known behavior: a sighting, no finding.
    Sighting(SightingRecord),
    /// Novel divergence.
    Finding(Finding),
}

/// Disposes of a lifecycle refusal. The lifecycle lift is one step per journal entry, so the
/// refusal index is the journal index.
#[must_use]
pub fn of_lifecycle(
    catalog: &Catalog,
    fw: &str,
    journal: &RunJournal,
    refusal: &conformance::Refusal,
) -> Disposition {
    let prefix = refusal
        .admitted
        .iter()
        .map(|s| format!("{:?}", s.action))
        .collect();
    let action = format!("{:?}", refusal.action);
    dispose(
        catalog,
        fw,
        journal,
        refusal.index,
        action,
        refusal.reason.to_string(),
        prefix,
    )
}

/// Disposes of an orchestration refusal; its index is the journal position.
#[must_use]
pub fn of_orchestration(
    catalog: &Catalog,
    fw: &str,
    journal: &RunJournal,
    refusal: &orchestration::Refusal,
) -> Disposition {
    let prefix = refusal
        .admitted
        .iter()
        .map(|s| format!("{:?}", s.action))
        .collect();
    let action = format!("{:?}", refusal.action);
    dispose(
        catalog,
        fw,
        journal,
        refusal.index,
        action,
        refusal.reason.to_string(),
        prefix,
    )
}

/// Disposes of an entry the lift stopped at; the action is the unliftable record.
#[must_use]
pub fn of_lift(
    catalog: &Catalog,
    fw: &str,
    journal: &RunJournal,
    finding: &lift::LiftFinding,
) -> Disposition {
    let prefix = finding
        .steps
        .iter()
        .map(|s| format!("{:?}", s.action))
        .collect();
    let action = format!("{:?}", finding.record);
    dispose(
        catalog,
        fw,
        journal,
        finding.index,
        action,
        finding.cause.to_string(),
        prefix,
    )
}

fn dispose(
    catalog: &Catalog,
    fw: &str,
    journal: &RunJournal,
    step: usize,
    action: String,
    reason: String,
    prefix: Vec<String>,
) -> Disposition {
    let witnesses = witnesses(journal, step);
    for row in &catalog.indicators {
        if let Some((family, verb)) = matched(&row.id, &witnesses) {
            return Disposition::Sighting(SightingRecord {
                indicator: row.id.clone(),
                step,
                witness: (family.to_owned(), verb.to_owned()),
                fw: fw.to_owned(),
            });
        }
    }
    Disposition::Finding(Finding {
        prefix,
        step,
        action,
        reason,
        witnesses: witnesses
            .iter()
            .map(|(f, v)| ((*f).to_owned(), (*v).to_owned()))
            .collect(),
    })
}

/// The entry's attempt and capture pairs, first occurrence order; empty past the journal end.
fn witnesses(journal: &RunJournal, index: usize) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    if let Some(entry) = journal.entries().nth(index) {
        let attempts = entry.attempts.iter().map(|a| (a.family, a.verb));
        let captures = entry.captures.iter().map(|c| (c.family, c.verb));
        for pair in attempts.chain(captures) {
            if !out.contains(&pair) {
                out.push(pair);
            }
        }
    }
    out
}

/// The witness a row's pattern matches, keyed by indicator id.
// restool-label-tail has no arm: the differential's mask rule absorbs it before any compare.
// Rows without an arm never match until their pattern vocabulary exists (ADR-0028, revisit triggers).
fn matched(
    id: &str,
    witnesses: &[(&'static str, &'static str)],
) -> Option<(&'static str, &'static str)> {
    match id {
        "restool-bracketing-chatter" => witnesses
            .iter()
            .all(|(_, verb)| CHATTER_VERBS.contains(verb))
            .then(|| witnesses.first().copied())
            .flatten(),
        "dprc-get-res-ids-harness-only" => witnesses
            .iter()
            .copied()
            .find(|w| *w == ("dprc", "get_res_ids")),
        _ => None,
    }
}
