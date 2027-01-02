//! `dpaa2ctl mc capacity`: each family's ceiling, how many objects exist and how many are free,
//! as the library reads them (nested-cli task 4.1).

use std::process::ExitCode;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::inventory::Ceiling;
use dpaa2_tools::orchestration::run::Run;
use dpaa2_trace::CaptureSource;

use crate::board::{BoardProvider, BoardVisitor, Holdings};
use crate::context::Context;
use crate::error::report::Failure;
use crate::report::cell::Amount;

#[derive(clap::Args, Debug)]
pub(crate) struct Arguments {}

crate::report::report! {
    /// One family's ceiling, existing objects and free count; `unknown` where unmeasured.
    record FamilyCapacity { family: &'static str, ceiling: Amount, existing: usize, free: Amount }
    /// Every family the board's inventory has a ceiling for.
    list Capacity("capacity", 1) of FamilyCapacity;
}

/// Reads the inventory and the holdings of the seated board.
pub(crate) fn run<P: BoardProvider>(
    _arguments: &Arguments,
    context: &mut Context<'_, P>,
) -> Result<Capacity, Failure> {
    let mut capacity = None;
    let _ = context.seat(Reading {
        root: &context.root,
        capacity: &mut capacity,
    })?;
    Ok(capacity.expect("a seated board is read"))
}

/// The reads, run once the board is seated; they leave the report in `capacity`.
struct Reading<'a> {
    root: &'a str,
    capacity: &'a mut Option<Capacity>,
}

impl BoardVisitor for Reading<'_> {
    fn visit<M: McControl + CaptureSource, K: KernelControl>(
        self,
        run: Run<M, K>,
    ) -> Result<ExitCode, Error> {
        let inventory = run.mc().read_inventory()?;
        let Holdings(containers) = Holdings::read(run.mc(), self.root)?;
        let items = inventory
            .ceilings
            .iter()
            .map(|(&family, ceiling)| {
                let (ceiling, free) = match ceiling {
                    Ceiling::Observed { n, .. } => (Some(*n), None),
                    Ceiling::Counted(n) => (None, Some(*n)),
                    Ceiling::Unknown => (None, None),
                };
                FamilyCapacity {
                    family: family.as_str(),
                    ceiling: Amount(ceiling),
                    existing: containers
                        .iter()
                        .flat_map(|block| &block.objects)
                        .filter(|held| held.object.family() == family)
                        .count(),
                    free: Amount(free),
                }
            })
            .collect();
        *self.capacity = Some(Capacity { items });
        Ok(ExitCode::SUCCESS)
    }
}
