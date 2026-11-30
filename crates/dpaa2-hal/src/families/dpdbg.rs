//! The dpdbg family's operand vocabulary (tier-c-families design D8). The
//! verb catalogue holds only dpdbg create and destroy, both riding the dprc
//! token, so they live in [`crate::families::dprc`] and the family has no
//! handle marker. Layouts mirror `restool/mc_v10/fsl_dpdbg_cmd.h`.

/// dpdbg create config (`struct dpdbg_cmd_create`,
/// `restool/mc_v10/fsl_dpdbg_cmd.h`), filled as `dpdbg_create_v10` fills it
/// (`restool/mc_v10/dpdbg.c`). Marshalled as sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpdbgCreate {
    /// The requested dpdbg id, le32 at params byte 0.
    pub dpdbg_id: u32,
    /// The container the dpdbg belongs to, le32 at params byte 4.
    pub dpdbg_container_id: u32,
}
