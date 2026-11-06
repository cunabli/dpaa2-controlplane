//! The dprc family marker (mc-portal-backend design D3).

use crate::core::frame::CommandId;
use crate::core::handle::{Family, sealed};

/// The dprc family marker.
#[derive(Debug)]
pub enum Dprc {}

impl sealed::Sealed for Dprc {}

impl Family for Dprc {
    /// `DPRC_CMDID_OPEN` (`restool/mc_v10/fsl_dprc_cmd.h`).
    const OPEN: CommandId = CommandId::v1(0x805);
    const NAME: &'static str = "dprc";
}
