//! The dpseci family marker (mc-portal-backend design D3).

use crate::core::frame::CommandId;
use crate::core::handle::{Family, sealed};

/// The dpseci family marker.
#[derive(Debug)]
pub enum Dpseci {}

impl sealed::Sealed for Dpseci {}

impl Family for Dpseci {
    /// `DPSECI_CMDID_OPEN` (`restool/mc_v10/fsl_dpseci_cmd.h`).
    const OPEN: CommandId = CommandId::v1(0x809);
    const NAME: &'static str = "dpseci";
}
