// Witnesses "A non-whitelisted id has no constructor" (mc-portal-backend design D1, ADR-0021).

use dpaa2_hal::{CommandId, Frame};

fn main() {
    // DPMAC_CMDID_SET_LINK_STATE = 0x0c32, refused EACCES (no IR whitelist row, ADR-0026).
    let _ = Frame::command(CommandId::versioned(0x0c3, 2), 0);
}
