//! `dpaa2ctl intent status`: whether the board matches the intent, changing nothing
//! (nested-cli task 3.4; nested-cli design D13).
//!
//! The answer is the library's status report: the board has diverged when the report says so,
//! and the exit is 1 with the report, never an error. The report renders the library's
//! judgment and makes none. Each port's kernel interface name and each pending rebind are
//! observations: neither changes the exit. A rebind check the board cannot answer reads unknown
//! with a warning, and the answer stays the ports'.

use std::process::ExitCode;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_tools::engine;
use dpaa2_tools::status::StatusReport;
use dpaa2_trace::CaptureSource;

use super::{IntentFile, PortFace, Route, routes, word};
use crate::board::{BoardProvider, BoardVisitor};
use crate::cli::SouthboundArg;
use crate::context::Context;
use crate::error::exit::Exit;
use crate::error::report::Failure;
use crate::report::cell::{
    BoardStatus, CommandLine, ContainerName, InterfaceName, Label, Maybe, ObjectName, PortState,
};
use crate::report::reconcile::{Assertion, Change, Drift, assertions, drift, transitions};
use crate::report::{IfAny, JsonOnly};

#[derive(clap::Args, Debug)]
pub(crate) struct Arguments {
    #[command(flatten)]
    file: IntentFile,
}

crate::report::report! {
    /// One declared port: its dpni, its dpmac, how far the dpni has come, and the name the
    /// kernel gives its interface now.
    record PortStanding {
        port: Label,
        object: Maybe<ObjectName>,
        peer: ObjectName,
        state: PortState,
        interface: Maybe<InterfaceName>,
        rename_with: Maybe<CommandLine>,
    }
    /// A tenant's container whose new objects the kernel sees only after a rebind.
    record PendingRebind {
        container: ContainerName,
        tenant: Label,
        rebind_with: CommandLine,
    }
    /// Whether the board matches the intent, and what a run would still change.
    show IntentStatus("intent_status", 1) {
        status: BoardStatus,
        backend: String,
        ports: Vec<PortStanding>,
        changes: Vec<Change>,
        drift: IfAny<Drift>,
        assertions: IfAny<Assertion>,
        pending_rebind: Option<Vec<PendingRebind>>,
        routes: JsonOnly<Vec<Route>>,
    }
}

/// Judges the seated board; a refused intent is the failure, and a diverged board is the answer
/// no.
pub(crate) fn run<P: BoardProvider>(
    arguments: &Arguments,
    context: &mut Context<'_, P>,
) -> Result<(IntentStatus, Exit), Failure> {
    let mut judged = None;
    let _ = context.seat(Judging {
        file: &arguments.file,
        root: &context.container,
        backend: word(&context.southbound),
        forced: context.southbound == SouthboundArg::Restool,
        judged: &mut judged,
    })?;
    let status = judged.expect("a seated board is judged")?;
    let exit = match status.status {
        BoardStatus::Converged => Exit::Done,
        BoardStatus::Diverged => Exit::No,
    };
    Ok((status, exit))
}

/// The judgment, made once the board is seated; it leaves its result in `judged`.
struct Judging<'a> {
    file: &'a IntentFile,
    root: &'a str,
    backend: String,
    forced: bool,
    judged: &'a mut Option<Result<IntentStatus, Failure>>,
}

impl BoardVisitor for Judging<'_> {
    fn visit<M: McControl + CaptureSource, K: KernelControl>(
        self,
        mc: M,
        kernel: K,
    ) -> Result<ExitCode, Error> {
        *self.judged = Some(judge(&mc, &kernel, &self));
        Ok(ExitCode::SUCCESS)
    }
}

fn judge<M: McControl, K: KernelControl>(
    mc: &M,
    kernel: &K,
    judging: &Judging<'_>,
) -> Result<IntentStatus, Failure> {
    let (intent, compiled) = judging.file.load_on_board(mc)?;
    let desired = compiled.desired_topology_root(&intent);
    let observed = engine::observe(mc, kernel)?;
    let report = StatusReport::compute(&desired, &observed);
    // Only this read is softened: the rebind check is display-only, so the answer stands without it.
    let obligations = engine::link_obligations(&compiled.plan, mc, kernel)
        .inspect_err(|error| tracing::warn!("the pending rebinds could not be read: {error}"))
        .ok();
    let root = ContainerName {
        id: Some(judging.root.to_owned()),
        label: None,
    };
    let ports = report
        .ports
        .iter()
        .map(|port| {
            let face = PortFace::of(&port.name, observed.dpni_connected_to(port.dpmac));
            PortStanding {
                port: Label(port.name.clone()),
                object: face.object,
                peer: ObjectName::existing(Family::Dpmac, port.dpmac),
                state: PortState(port.lifecycle),
                interface: face.interface,
                rename_with: face.rename_with,
            }
        })
        .collect();
    let pending_rebind = obligations.map(|obligations| {
        obligations
            .iter()
            .map(|obligation| PendingRebind {
                container: ContainerName {
                    id: Some(obligation.child().to_string()),
                    label: Some(obligation.label().clone()),
                },
                tenant: Label(obligation.label().clone()),
                rebind_with: CommandLine::REBIND,
            })
            .collect()
    });
    Ok(IntentStatus {
        status: if report.has_diverged() {
            BoardStatus::Diverged
        } else {
            BoardStatus::Converged
        },
        backend: judging.backend.clone(),
        ports,
        changes: transitions(&report.plan.transitions, &intent, &observed, &root),
        drift: IfAny(drift(&report.plan.drift)),
        assertions: IfAny(assertions(&report.plan.assertions, &intent, &observed)),
        pending_rebind,
        routes: JsonOnly(routes(judging.forced)),
    })
}

#[cfg(test)]
mod tests {
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::DpniId;
    use dpaa2_api::plan::DriftReport;

    use super::{BoardStatus, IfAny, IntentStatus, JsonOnly, drift};
    use crate::report::cell::ObjectName;
    use crate::report::{Format, write};

    // The library builds no drift entry today, so the report is built by hand.
    #[test]
    fn a_drifted_attribute_is_a_row_after_the_changes() {
        let report = DriftReport {
            dpni: DpniId::new(3),
            attribute: "num_queues".to_owned(),
            detail: "wanted 8 observed 4".to_owned(),
        };
        let status = IntentStatus {
            status: BoardStatus::Diverged,
            backend: "ledger".to_owned(),
            ports: vec![],
            changes: vec![],
            drift: IfAny(drift(&[report])),
            assertions: IfAny(vec![]),
            pending_rebind: None,
            routes: JsonOnly(vec![]),
        };
        let mut table = Vec::new();
        write(&status, Format::Table, false, &mut table).unwrap();
        assert_eq!(
            String::from_utf8(table).unwrap(),
            "status: diverged\nbackend: ledger\nports: none\nchanges: none\ndrift: 1\n  \
             OBJECT  ATTRIBUTE   DETAIL\n  dpni.3  num_queues  wanted 8 observed 4\n\
             pending_rebind: unknown\n"
        );
        let mut document = Vec::new();
        write(&status, Format::Json, false, &mut document).unwrap();
        let document: serde_json::Value = serde_json::from_slice(&document).unwrap();
        let object = serde_json::to_value(ObjectName::existing(Family::Dpni, "dpni.3")).unwrap();
        assert_eq!(
            document["drift"],
            serde_json::json!([{
                "object": object, "attribute": "num_queues", "detail": "wanted 8 observed 4"
            }])
        );
        assert_eq!(document["pending_rebind"], serde_json::Value::Null);
    }
}
