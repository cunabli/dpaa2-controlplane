//! The rows a reconcile plan yields, shared by the reports that show one: each transition as a
//! change row, each create-time attribute that drifted, and each value the intent asserts that
//! the board does not hold (nested-cli task 3.4; nested-cli design D17).

use std::collections::BTreeSet;

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, ObservedTopology};
use dpaa2_api::intent::Intent;
use dpaa2_api::plan::{AssertMismatch, Class, DriftReport, Transition};

use super::JsonOnly;
use super::cell::{
    Action, ContainerName, Disruption, FreeText, Label, MacAddress, Maybe, ObjectName, Source,
    SourceKind,
};

crate::report::report! {
    /// One change the plan makes, to `count` identical objects.
    record Change {
        class: Disruption,
        action: Action,
        object: ObjectName,
        count: usize,
        peer: Maybe<ObjectName>,
        r#in: ContainerName,
        from: Maybe<Source>,
    }
    /// A create-time attribute of a dpni that differs from the intent; never changed.
    record Drift {
        object: ObjectName,
        attribute: String,
        detail: FreeText,
    }
    /// A value the intent asserts that the board does not hold; reported, never written.
    record Assertion {
        port: Label,
        field: String,
        asserted: Maybe<MacAddress>,
        observed: Maybe<MacAddress>,
        detail: JsonOnly<String>,
    }
}

/// One change row acting on `count` identical objects.
pub fn row(
    class: Class,
    action: Action,
    object: ObjectName,
    count: i64,
    container: &ContainerName,
    from: Option<Source>,
) -> Change {
    Change {
        class: Disruption(class),
        action,
        object,
        count: usize::try_from(count).unwrap_or_default(),
        peer: Maybe(None),
        r#in: container.clone(),
        from: Maybe(from),
    }
}

/// The reconcile transitions, one row each. Every transition acts on a root port's dpni: a
/// dpni the board holds is named by its board id, one this run creates by its port.
pub fn transitions(
    transitions: &[Transition],
    intent: &Intent,
    observed: &ObservedTopology,
    root: &ContainerName,
) -> Vec<Change> {
    let wired_to = |dpni: DpniId| {
        observed
            .dpnis
            .iter()
            .find(|observed| observed.id == dpni)
            .and_then(|observed| observed.connected_to)
    };
    let mut created: BTreeSet<DpmacId> = BTreeSet::new();
    let mut rows = Vec::new();
    for transition in transitions {
        let (action, dpmac, dpni, has_peer) = match transition {
            Transition::Create { port, .. } => (Action::Create, Some(*port), None, false),
            Transition::Connect { port } => (Action::Connect, Some(*port), None, true),
            Transition::Bind { port } => (Action::Bind, Some(*port), None, false),
            Transition::SetMac { port, .. } => (Action::Config, Some(*port), None, false),
            Transition::Disconnect { dpni } => {
                (Action::Disconnect, wired_to(*dpni), Some(*dpni), true)
            }
            Transition::Unbind { proof } => {
                let dpni = proof.dpni();
                (Action::Unbind, wired_to(dpni), Some(dpni), false)
            }
            Transition::Destroy { dpni } => (Action::Destroy, wired_to(*dpni), Some(*dpni), false),
            Transition::SetLabel { dpni, .. } => {
                (Action::Config, wired_to(*dpni), Some(*dpni), false)
            }
        };
        if action == Action::Create
            && let Some(dpmac) = dpmac
        {
            created.insert(dpmac);
        }
        let port = dpmac.and_then(|dpmac| intent.ports.iter().find(|port| port.dpmac == dpmac));
        // A port's standing dpni is the one wired to its dpmac, until this run recreates it.
        let standing = dpni.or_else(|| {
            dpmac
                .filter(|dpmac| !created.contains(dpmac))
                .and_then(|dpmac| observed.dpni_connected_to(dpmac))
                .map(|observed| observed.id)
        });
        let object = match (standing, port) {
            (Some(dpni), _) => ObjectName::existing(Family::Dpni, dpni),
            (None, Some(port)) => ObjectName::planned(Family::Dpni, port.name.clone()),
            (None, None) => ObjectName::existing(
                Family::Dpmac,
                dpmac.map(|d| d.to_string()).unwrap_or_default(),
            ),
        };
        let mut change = row(
            transition.class(),
            action,
            object,
            1,
            root,
            port.map(|port| Source {
                kind: SourceKind::Port,
                construct: port.name.clone(),
            }),
        );
        change.peer = Maybe(
            dpmac
                .filter(|_| has_peer)
                .map(|dpmac| ObjectName::existing(Family::Dpmac, dpmac)),
        );
        rows.push(change);
    }
    rows
}

/// Each assert-mode mismatch, its values read from the intent and the observation the plan was
/// reconciled against. Only the MAC is asserted: the declared one against the one read back.
pub fn assertions(
    mismatches: &[AssertMismatch],
    intent: &Intent,
    observed: &ObservedTopology,
) -> Vec<Assertion> {
    mismatches
        .iter()
        .map(|assertion| {
            let port = intent
                .ports
                .iter()
                .find(|port| port.dpmac == assertion.port);
            let mac = assertion.field == "mac";
            Assertion {
                port: Label(port.map_or_else(
                    || assertion.port.to_string().as_str().into(),
                    |port| port.name.clone(),
                )),
                field: assertion.field.clone(),
                asserted: Maybe(
                    port.and_then(|port| port.mac)
                        .filter(|_| mac)
                        .map(MacAddress),
                ),
                observed: Maybe(
                    observed
                        .dpni_connected_to(assertion.port)
                        .and_then(|dpni| dpni.mac)
                        .filter(|_| mac)
                        .map(MacAddress),
                ),
                detail: JsonOnly(assertion.detail.clone()),
            }
        })
        .collect()
}

/// Each drifted attribute, its dpni by board id, in the library's words.
pub fn drift(reports: &[DriftReport]) -> Vec<Drift> {
    reports
        .iter()
        .map(|report| Drift {
            object: ObjectName::existing(Family::Dpni, report.dpni),
            attribute: report.attribute.clone(),
            detail: FreeText(report.detail.clone()),
        })
        .collect()
}
