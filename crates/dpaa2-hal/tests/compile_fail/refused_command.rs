// Witnesses "A non-whitelisted id has no constructor" (mc-portal-backend design D1, ADR-0021).

use dpaa2_hal::{CommandId, Frame};

fn main() {
    // DPMAC_CMDID_SET_LINK_STATE = 0x0c32, refused EACCES (docs/baseline/mc-ioctl-policy.md).
    let _ = Frame::command(CommandId::versioned(0x0c3, 2), 0);
}
