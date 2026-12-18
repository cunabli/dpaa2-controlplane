//! `dpaa2ctl systemd service plan`: the plan `intent plan` shows, then the `.link` files and the
//! renames the host step would make; nothing is written and udev is not asked
//! (nested-cli task 4.2; nested-cli design D13).

use std::path::Path;

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DesiredTopology, ObservedTopology};
use dpaa2_tools::link;

use super::LinkDirectory;
use crate::board::BoardProvider;
use crate::context::Context;
use crate::error::report::Failure;
use crate::intent::{Execution, Plan, planned};
use crate::report::JsonOnly;
use crate::report::cell::{FilePath, InterfaceName, Label, MacAddress, Maybe, ObjectName, Reading};

#[derive(clap::Args, Debug)]
#[command(mut_arg("link_dir", |argument| {
    argument.help("Directory the generated `.link` files would be written into")
}))]
pub(crate) struct Arguments {
    #[command(flatten)]
    execution: Execution,
    #[command(flatten)]
    link: LinkDirectory,
}

crate::report::report! {
    /// One `.link` file the host step would write, and the rename it would trigger.
    record PlannedName {
        port: Label,
        object: JsonOnly<Maybe<ObjectName>>,
        file: FilePath,
        mac: Reading<MacAddress>,
        interface: Reading<InterfaceName>,
        rename_to: Maybe<Label>,
    }
    /// What applying the intent would change, then what the host step would do.
    show ServicePlan("service_plan", 1) extends Plan {
        host: Vec<PlannedName>,
    }
}

/// Plans on the seated board as `intent plan` does, then lists the host step; changes nothing.
pub(crate) fn run<P: BoardProvider>(
    arguments: &Arguments,
    context: &mut Context<'_, P>,
) -> Result<ServicePlan, Failure> {
    let (base, desired, observed) = planned(&arguments.execution, context)?;
    Ok(ServicePlan {
        base,
        host: host(&desired, &observed, &arguments.link.link_dir),
    })
}

/// One row per `.link` file the host step would write into `directory`.
fn host(
    desired: &DesiredTopology,
    observed: &ObservedTopology,
    directory: &Path,
) -> Vec<PlannedName> {
    link::planned(desired, observed, directory)
        .into_iter()
        .map(|planned| {
            let dpni = desired
                .ports()
                .iter()
                .find(|port| port.name == planned.port)
                .and_then(|port| observed.dpni_connected_to(port.dpmac));
            let exists = dpni.is_some();
            PlannedName {
                object: JsonOnly(Maybe(
                    dpni.map(|dpni| ObjectName::existing(Family::Dpni, dpni.id)),
                )),
                file: FilePath(planned.path),
                mac: Reading::of(planned.mac.map(MacAddress), exists),
                interface: Reading::of(
                    dpni.and_then(|dpni| dpni.netdev.clone()).map(InterfaceName),
                    exists,
                ),
                rename_to: Maybe(
                    planned
                        .stale_netdev
                        .is_some()
                        .then(|| Label(planned.port.clone())),
                ),
                port: Label(planned.port),
            }
        })
        .collect()
}
