//! `dpaa2ctl mc version`: the firmware the board runs beside the one this tool is built for
//! (nested-cli task 4.1).

use std::process::ExitCode;

use dpaa2_api::contract::{KernelControl, McControl, McFirmwareVersion};
use dpaa2_api::core::error::Error;
use dpaa2_tools::orchestration::run::Run;
use dpaa2_trace::CaptureSource;

use crate::board::{BoardProvider, BoardVisitor};
use crate::context::Context;
use crate::error::report::Failure;
use crate::report::cell::FirmwareVersion;

#[derive(clap::Args, Debug)]
pub(crate) struct Arguments {}

crate::report::report! {
    /// The firmware the board runs and the firmware this tool is built for.
    show Firmware("firmware_version", 1) { firmware: FirmwareVersion, built_for: FirmwareVersion }
}

/// Reads the version on the seated board.
pub(crate) fn run<P: BoardProvider>(
    _arguments: &Arguments,
    context: &mut Context<'_, P>,
) -> Result<Firmware, Failure> {
    let mut firmware = None;
    let _ = context.seat(Reading {
        firmware: &mut firmware,
    })?;
    Ok(Firmware {
        firmware: FirmwareVersion(firmware.expect("a seated board is read")),
        built_for: FirmwareVersion(dpaa2_mc::BUILT_FOR_FIRMWARE),
    })
}

/// The read, run once the board is seated; it leaves the version in `firmware`.
struct Reading<'a> {
    firmware: &'a mut Option<McFirmwareVersion>,
}

impl BoardVisitor for Reading<'_> {
    fn visit<M: McControl + CaptureSource, K: KernelControl>(
        self,
        run: Run<M, K>,
    ) -> Result<ExitCode, Error> {
        *self.firmware = Some(run.mc().firmware_version()?);
        Ok(ExitCode::SUCCESS)
    }
}
