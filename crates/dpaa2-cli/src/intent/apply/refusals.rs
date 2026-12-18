//! Each pass's refusal as coded reasons: the code from the shared mapping, the detail in plain
//! words, the object it is about (nested-cli task 3.3; nested-cli design D7).

use std::fmt::Display;

use dpaa2_tools::GateRefusal;
use dpaa2_tools::engine::{
    ContainerOutcome, DemuxOutcome, DriftCause, FamilyPruneOutcome, LinkOutcome, Outcome,
    PoolOutcome, PopulationOutcome, PruneOutcome, RootDpniPruneOutcome, SwitchOutcome,
};

use crate::error::mapping::{Code, Coded, Codes, UNCLASSIFIED};
use crate::error::report::{ErrorReport, Failure, Reason};

/// The failure of a refusing outcome, one reason per code, each written by `reason`; none
/// when the outcome refuses nothing.
fn refusal<O: Codes>(outcome: &O, reason: impl FnMut(Code) -> Reason) -> Option<Failure> {
    ErrorReport::new(outcome.codes().into_iter().map(reason)).map(Failure::refused)
}

/// A code's summary as its detail.
fn summary(code: Code) -> Reason {
    Reason::new(code, &code.entry().summary)
}

/// A list of objects as one object cell.
fn joined<T: Display>(items: &[T]) -> String {
    items
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// An admission refusal, one reason per budget in its catalogue detail; none for a gate that
/// refused at another stage.
pub(super) fn admission(refusal: &GateRefusal) -> Option<Failure> {
    let GateRefusal::Admission(refusals) = refusal else {
        return None;
    };
    ErrorReport::new(refusals.iter().map(|refusal| Reason::of(refusal.code(), refusal)))
        .map(Failure::refused)
}

/// A failure no catalogue code names.
pub(super) fn unclassified(detail: impl Display) -> Failure {
    Failure::refused(Reason::new(UNCLASSIFIED, detail).into())
}

pub(super) fn pools(outcome: &PoolOutcome) -> Option<Failure> {
    refusal(outcome, |code| match outcome {
        PoolOutcome::DisruptionRefused { .. } => Reason::of(code, outcome),
        PoolOutcome::ShrinkRefused { refusal } => Reason::new(code, refusal),
        PoolOutcome::Converged => summary(code),
    })
}

/// The port pass; a deadline is not a refusal here, as the later passes still run.
pub(super) fn ports(outcome: &Outcome) -> Option<Failure> {
    match outcome {
        Outcome::Converged | Outcome::DeadlineExceeded { .. } => None,
        Outcome::DisruptionRefused { .. } => refusal(outcome, |code| Reason::of(code, outcome)),
        Outcome::RebuildRefused { refusals } => {
            let mut each = refusals.iter();
            refusal(outcome, |code| {
                each.next()
                    .map_or_else(|| summary(code), |rebuild| Reason::of(code, rebuild))
            })
        }
    }
}

/// The ports that had not converged when the deadline passed, one reason each.
pub(super) fn late(outcome: &Outcome) -> Failure {
    let Outcome::DeadlineExceeded { unconverged } = outcome else {
        unreachable!("only a late run is reported late");
    };
    let code = outcome.codes()[0];
    let reasons = unconverged.iter().map(|dpmac| summary(code).about(dpmac));
    let report = ErrorReport::new(reasons).unwrap_or_else(|| summary(code).into());
    Failure::refused(report)
}

pub(super) fn containers(outcome: &ContainerOutcome) -> Option<Failure> {
    refusal(outcome, |code| match outcome {
        ContainerOutcome::DisruptionRefused { .. } => Reason::of(code, outcome),
        ContainerOutcome::Converged => summary(code),
    })
}

pub(super) fn population(outcome: &PopulationOutcome) -> Option<Failure> {
    refusal(outcome, |code| match outcome {
        PopulationOutcome::DisruptionRefused { .. } => Reason::of(code, outcome),
        PopulationOutcome::DriftRefused {
            label,
            cause: DriftCause::RebindDeclined,
            ..
        } => Reason::of(code, outcome).about(label),
        PopulationOutcome::DriftRefused { label, .. } => summary(code).about(label),
        PopulationOutcome::ShrinkRefused { label, refusal } => {
            Reason::new(code, refusal).about(label)
        }
        PopulationOutcome::Converged => summary(code),
    })
}

pub(super) fn links(outcome: &LinkOutcome) -> Option<Failure> {
    match outcome {
        LinkOutcome::RewireRefused { refusals } => {
            let mut each = refusals.iter();
            refusal(outcome, |code| {
                each.next()
                    .map_or_else(|| summary(code), |held| Reason::of(code, held))
            })
        }
        LinkOutcome::DisruptionRefused { .. } => refusal(outcome, |code| Reason::of(code, outcome)),
        LinkOutcome::Converged => None,
    }
}

pub(super) fn switches(outcome: &SwitchOutcome) -> Option<Failure> {
    refusal(outcome, |code| match outcome {
        SwitchOutcome::DisruptionRefused { .. } => Reason::of(code, outcome),
        SwitchOutcome::Converged => summary(code),
    })
}

/// The shared-uplink pass; an unobservable demux is one reason per shared uplink.
pub(super) fn demuxes(outcome: &DemuxOutcome) -> Option<Failure> {
    let mut each = match outcome {
        DemuxOutcome::Unobservable { labels } => labels.iter(),
        _ => [].iter(),
    };
    refusal(outcome, |code| match outcome {
        DemuxOutcome::DisruptionRefused { .. } => Reason::of(code, outcome),
        DemuxOutcome::Refused { label, .. } => summary(code).about(label),
        DemuxOutcome::Unobservable { .. } => each.next().map_or_else(
            || summary(code),
            |label| {
                let one = DemuxOutcome::Unobservable {
                    labels: vec![label.clone()],
                };
                Reason::of(code, &one)
            },
        ),
        DemuxOutcome::Converged => summary(code),
    })
}

pub(super) fn pruned_containers(outcome: &PruneOutcome) -> Option<Failure> {
    refusal(outcome, |code| match outcome {
        PruneOutcome::DisruptionRefused { .. } => Reason::of(code, outcome),
        PruneOutcome::Refused { id, .. } => summary(code).about(id),
        PruneOutcome::Clean | PruneOutcome::ReportOnly { .. } | PruneOutcome::Pruned { .. } => {
            summary(code)
        }
    })
}

pub(super) fn family(outcome: &FamilyPruneOutcome) -> Option<Failure> {
    refusal(outcome, |code| match outcome {
        FamilyPruneOutcome::DisruptionRefused { candidates, .. } => {
            Reason::of(code, outcome).about(joined(candidates))
        }
        _ => summary(code),
    })
}

pub(super) fn root_dpnis(outcome: &RootDpniPruneOutcome) -> Option<Failure> {
    refusal(outcome, |code| match outcome {
        RootDpniPruneOutcome::DisruptionRefused { candidates, .. } => {
            Reason::of(code, outcome).about(joined(candidates))
        }
        _ => summary(code),
    })
}
