//! The board provider: seats the southbound backends only when a command needs them
//! (nested-cli task 1.4; nested-cli design D2).

use std::process::ExitCode;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_mc::{Backend, DispatchMc, LEDGER_PROJECTION, PortalMc, RestoolMc, SysfsKernel};
use dpaa2_trace::CaptureSource;

use crate::cli::SouthboundArg;

/// A command that runs once the backends are seated. The seated types differ per provider,
/// so the provider calls back with them rather than returning them.
pub trait BoardVisitor {
    /// Runs on the seated backends.
    ///
    /// # Errors
    /// Propagates a backend read or dispatch error.
    fn visit<M: McControl + CaptureSource, K: KernelControl>(
        self,
        mc: M,
        kernel: K,
    ) -> Result<ExitCode, Error>;
}

/// Seats the backends for a root container and a southbound choice, on demand.
pub trait BoardProvider {
    /// Seats the backends and hands them to `visitor`.
    ///
    /// # Errors
    /// Propagates the visitor's error.
    fn seat<V: BoardVisitor>(
        &self,
        container: &str,
        southbound: SouthboundArg,
        visitor: V,
    ) -> Result<ExitCode, Error>;
}

/// The board this machine carries, reached through restool, sysfs and the MC portal.
pub struct SystemBoard;

impl BoardProvider for SystemBoard {
    /// Seats the southbound the invocation selects, then runs the visitor (mc-portal-backend
    /// task 5.5; mc-portal-backend design D6). The portal opens only when the ledger routes a
    /// family to it and the lever is off; a failure to open it is refused before any verb.
    /// Otherwise plain restool is seated, which routes identically when no family is migrated.
    fn seat<V: BoardVisitor>(
        &self,
        container: &str,
        southbound: SouthboundArg,
        visitor: V,
    ) -> Result<ExitCode, Error> {
        let restool = RestoolMc::with_runner(dpaa2_mc::RestoolRunner::new(), container.to_owned());
        let kernel = SysfsKernel::new(container);
        let forced = southbound == SouthboundArg::Restool;
        let portal_needed = !forced && LEDGER_PROJECTION.iter().any(|(_, b)| *b == Backend::Portal);
        if !portal_needed {
            return visitor.visit(restool, kernel);
        }
        match PortalMc::open(container) {
            Ok(portal) => {
                let root = portal.root();
                visitor.visit(DispatchMc::new(restool, portal, root, false), kernel)
            }
            Err(why) => {
                println!(
                    "refused: the ledger routes families to the portal, but {why}; nothing ran.\n\
                     re-run with `--southbound restool` to bypass the portal."
                );
                Ok(ExitCode::FAILURE)
            }
        }
    }
}
