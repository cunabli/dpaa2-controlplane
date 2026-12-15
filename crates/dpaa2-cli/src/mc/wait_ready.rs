//! `dpaa2ctl mc wait-ready`: waits until the Management Complex answers
//! (nested-cli task 2.1; nested-cli design D3).

use std::process::ExitCode;
use std::time::Duration;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_tools::engine;
use dpaa2_trace::CaptureSource;

use crate::board::{BoardProvider, BoardVisitor};
use crate::context::Context;
use crate::error::exit::Exit;
use crate::error::report::Failure;

#[derive(clap::Args, Debug)]
pub(crate) struct Arguments {
    #[arg(
        long,
        default_value_t = 60,
        help = "Maximum seconds to wait for the MC to become responsive"
    )]
    timeout: u64,
}

crate::report::report! {
    /// Whether the Management Complex answered before the timeout.
    show Readiness("readiness", 1) { ready: bool }
}

/// Waits on the seated board; the answer is no when the MC did not answer in time.
pub(crate) fn run<P: BoardProvider>(
    arguments: &Arguments,
    context: &mut Context<'_, P>,
) -> Result<(Readiness, Exit), Failure> {
    let mut ready = false;
    // The answer is left in `ready`; the seat's own exit says the same.
    let _ = context.provider.seat(
        &context.container,
        context.southbound,
        Wait {
            timeout: arguments.timeout,
            ready: &mut ready,
        },
    )?;
    let exit = if ready { Exit::Done } else { Exit::No };
    Ok((Readiness { ready }, exit))
}

/// The wait, run once the board is seated; it leaves its answer in `ready`.
struct Wait<'a> {
    timeout: u64,
    ready: &'a mut bool,
}

impl BoardVisitor for Wait<'_> {
    fn visit<M: McControl + CaptureSource, K: KernelControl>(
        self,
        mc: M,
        _kernel: K,
    ) -> Result<ExitCode, Error> {
        let ready = engine::wait_ready(
            &mc,
            Duration::from_secs(self.timeout),
            Duration::from_millis(500),
        )?;
        *self.ready = ready;
        Ok(if ready {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        })
    }
}
