//! `dpaa2ctl mc objects`: every object, listed by the container that holds it
//! (nested-cli task 4.1).

use std::process::ExitCode;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_tools::orchestration::run::Run;
use dpaa2_trace::CaptureSource;

use crate::board::{BoardProvider, BoardVisitor, Holdings};
use crate::context::Context;
use crate::error::report::Failure;
use crate::report::Report;
use crate::report::cell::ContainerBlock;

#[derive(clap::Args, Debug)]
pub(crate) struct Arguments {}

/// Every container the board shows, one block each.
#[derive(serde::Serialize, Debug)]
pub struct Objects {
    /// The root first, then each child container by id.
    pub containers: Vec<ContainerBlock>,
}

impl Report for Objects {
    const KIND: &'static str = "objects";
    const SCHEMA_VERSION: u32 = 1;

    fn table(&self, color: bool, out: &mut String) {
        for block in &self.containers {
            block.write(color, out);
        }
    }
}

/// Reads the holdings of the seated board.
pub(crate) fn run<P: BoardProvider>(
    _arguments: &Arguments,
    context: &mut Context<'_, P>,
) -> Result<Objects, Failure> {
    let mut holdings = None;
    let _ = context.seat(Reading {
        root: &context.root,
        holdings: &mut holdings,
    })?;
    let Holdings(containers) = holdings.expect("a seated board is read");
    Ok(Objects { containers })
}

/// The read, run once the board is seated; it leaves the holdings in `holdings`.
struct Reading<'a> {
    root: &'a str,
    holdings: &'a mut Option<Holdings>,
}

impl BoardVisitor for Reading<'_> {
    fn visit<M: McControl + CaptureSource, K: KernelControl>(
        self,
        run: Run<M, K>,
    ) -> Result<ExitCode, Error> {
        *self.holdings = Some(Holdings::read(run.mc(), self.root)?);
        Ok(ExitCode::SUCCESS)
    }
}
