//! `dpaa2ctl systemd service apply`: the convergence `intent apply` runs, then the host step that
//! writes the `.link` files, reloads udev and triggers each rename
//! (nested-cli task 4.2; nested-cli design D13).
//!
//! The host step runs only on a converged board, while it is still seated. Each interface name
//! is read back after it; a failure of the step is its own code, and the run's acts stand.

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_tools::orchestration::passes;
use dpaa2_tools::link::{self, Udev};

use super::LinkDirectory;
use crate::board::BoardProvider;
use crate::context::Context;
use crate::error::mapping::HOST_NAMING_FAILED;
use crate::error::refusal::NameKept;
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::intent::{AfterConverged, Applied, Converged, Convergence, converge_with};
use crate::report::cell::{FilePath, InterfaceName, Label, MacAddress, Maybe};
use crate::report::journal::Unwind;

#[derive(clap::Args, Debug)]
pub(crate) struct Arguments {
    #[command(flatten)]
    convergence: Convergence,
    #[command(flatten)]
    link: LinkDirectory,
}

crate::report::report! {
    /// One port the host step considered: the file it wrote, the rename it asked for, and the
    /// name the kernel gives the interface after it.
    record AppliedName {
        port: Label,
        file: Maybe<FilePath>,
        mac: Option<MacAddress>,
        renamed_from: Maybe<InterfaceName>,
        interface: Option<InterfaceName>,
    }
    /// What a converged run did, then what the host step did.
    show ServiceConvergence("service_convergence", 1) extends Applied {
        host: Vec<AppliedName>,
    }
}

/// Converges as `intent apply` does; on a converged board runs the host step. A refusal before
/// acting is exit 3 with no host step; any later failure is exit 4.
pub(crate) fn run<P: BoardProvider>(
    arguments: &Arguments,
    context: &mut Context<'_, P>,
) -> Result<ServiceConvergence, Failure> {
    let mut step = HostStep {
        udev: context.provider.udev(),
        directory: &arguments.link.link_dir,
        root: context.root.clone(),
        outcome: None,
    };
    let base = converge_with(&arguments.convergence, context, &mut step)?;
    let host = step.outcome.expect("a converged run runs the host step")?;
    Ok(ServiceConvergence { base, host })
}

/// The host step, run on the converged board; it leaves its rows or its failure in `outcome`.
struct HostStep<'a, U> {
    udev: U,
    directory: &'a Path,
    root: String,
    outcome: Option<Result<Vec<AppliedName>, Failure>>,
}

impl<U: Udev> AfterConverged for HostStep<'_, U> {
    fn after<M: McControl, K: KernelControl>(
        &mut self,
        converged: &mut Converged,
        mc: &M,
        kernel: &K,
    ) {
        let outcome = self.name(converged, mc, kernel).map_err(|report| {
            Failure::while_acting(report).acted(Unwind::standing(&converged.journal, &self.root))
        });
        self.outcome = Some(outcome);
    }
}

impl<U: Udev> HostStep<'_, U> {
    /// Writes the files, drives udev, then reads each interface name back into the run's last
    /// observation; a port whose rename did not land is one reason.
    fn name<M: McControl, K: KernelControl>(
        &self,
        converged: &mut Converged,
        mc: &M,
        kernel: &K,
    ) -> Result<Vec<AppliedName>, ErrorReport> {
        let considered = link::planned(&converged.desired, &converged.observed, self.directory);
        let written = link::apply(
            &self.udev,
            &converged.desired,
            &converged.observed,
            self.directory,
        )
        .map_err(|error| failed(&error))?;
        converged.observed = passes::observe(mc, kernel).map_err(|error| failed(&error))?;
        // The step reloads and triggers only when it wrote a file.
        let triggered = !written.is_empty();
        let rows: Vec<AppliedName> = considered
            .into_iter()
            .map(|planned| {
                let interface = converged
                    .desired
                    .ports()
                    .iter()
                    .find(|port| port.name == planned.port)
                    .and_then(|port| converged.observed.dpni_connected_to(port.dpmac))
                    .and_then(|dpni| dpni.netdev.clone());
                AppliedName {
                    file: Maybe(
                        written
                            .iter()
                            .any(|file| file.path == planned.path)
                            .then(|| FilePath(planned.path.clone())),
                    ),
                    mac: planned.mac.map(MacAddress),
                    renamed_from: Maybe(
                        planned
                            .stale_netdev
                            .filter(|_| triggered)
                            .map(InterfaceName),
                    ),
                    interface: interface.map(InterfaceName),
                    port: Label(planned.port),
                }
            })
            .collect();
        let kept = rows.iter().filter_map(|row| {
            let interface = row.interface.as_ref()?;
            (row.renamed_from.0.is_some() && interface.0 != row.port.0.as_str()).then(|| {
                let kept = NameKept {
                    port: row.port.0.clone(),
                    interface: interface.0.clone(),
                };
                Reason::of(HOST_NAMING_FAILED, &kept)
            })
        });
        match ErrorReport::new(kept) {
            Some(report) => Err(report),
            None => Ok(rows),
        }
    }
}

/// A host error under the host step's own code, in the error's own words.
fn failed(error: &Error) -> ErrorReport {
    ErrorReport::from(Reason::from(error).coded(HOST_NAMING_FAILED))
}
