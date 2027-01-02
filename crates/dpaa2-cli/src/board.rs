//! The board provider: seats the backends only when a command needs them
//! (nested-cli task 1.4; nested-cli design D2).

use std::process::ExitCode;

use clap::ValueEnum;
use dpaa2_api::contract::{KernelControl, McControl, WireControl, WireRead};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::DprcId;
use dpaa2_mc::{
    Backend, DispatchMc, LEDGER_PROJECTION, PortalMc, RestoolMc, SysfsKernel, probe_root_device,
};
use dpaa2_tools::link::{SystemUdev, Udev};
use dpaa2_tools::orchestration::run::Run;
use dpaa2_trace::{CaptureSource, SharedExporter};

use crate::cli::BackendChoice;
use crate::error::mapping::BOARD_NOT_ACCESSIBLE;
use crate::error::refusal::{BoardNotAccessible, system_reason};
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::report::cell::{ContainerBlock, DprcState, HeldObject};

/// Why a seat gave no exit: the board was never seated, or the command failed on it.
#[derive(Debug)]
pub enum SeatFailure {
    /// The root container's device could not be opened, for the reason given; nothing ran.
    NotSeated(BoardNotAccessible),
    /// The command failed on the seated board.
    Command(Error),
}

/// An unseated board is refused before anything ran (nested-cli task 5.5.1).
impl From<SeatFailure> for Failure {
    fn from(failure: SeatFailure) -> Self {
        match failure {
            SeatFailure::NotSeated(refused) => Self::refused(ErrorReport::from(Reason::of(
                BOARD_NOT_ACCESSIBLE,
                &refused,
            ))),
            SeatFailure::Command(error) => error.into(),
        }
    }
}

/// A command that runs once the backends are seated. The seated types differ per provider,
/// so the provider calls back with the run opened on them rather than returning it.
pub trait BoardVisitor {
    /// Runs on the run opened on the seated backends.
    ///
    /// # Errors
    /// Propagates a backend read or dispatch error.
    fn visit<M: McControl + WireRead + WireControl + CaptureSource, K: KernelControl>(
        self,
        run: Run<M, K>,
    ) -> Result<ExitCode, Error>;
}

/// Seats the backends for a root container and a backend choice, on demand, and names the udev
/// the host step drives.
pub trait BoardProvider {
    /// The udev the host step drives.
    type Udev: Udev;

    /// The udev beside this board. There is no default, so no provider reaches the host's udev
    /// unless it names it (nested-cli task 4.2).
    fn udev(&self) -> Self::Udev;

    /// Seats the backends, opens the run on them and `root`, and hands it to `visitor`; an
    /// `exporter` given is attached where the backends record their exchanges.
    ///
    /// # Errors
    /// Says the board could not be seated, or propagates the visitor's error.
    fn seat<V: BoardVisitor>(
        &self,
        root: DprcId,
        backend: BackendChoice,
        exporter: Option<SharedExporter>,
        visitor: V,
    ) -> Result<ExitCode, SeatFailure>;
}

crate::report::report! {
    /// The backend one family's commands take this run.
    record Route {
        /// The family.
        family: &'static str,
        /// `restool` or `portal`.
        backend: &'static str,
    }
}

/// Each family with the backend its commands take: the ledger's, or restool for every family
/// when the invocation forces it.
pub(crate) fn routes(forced: bool) -> Vec<Route> {
    LEDGER_PROJECTION
        .iter()
        .map(|&(family, backend)| Route {
            family: family.as_str(),
            backend: if forced || backend == Backend::Restool {
                "restool"
            } else {
                "portal"
            },
        })
        .collect()
}

/// The word an option value is given as.
pub(crate) fn word(value: &impl ValueEnum) -> String {
    value
        .to_possible_value()
        .map(|value| value.get_name().to_owned())
        .unwrap_or_default()
}

/// Every container the board shows with the objects it holds: the root first, then each child
/// container the root holds, by id (nested-cli task 4.1).
pub(crate) struct Holdings(pub Vec<ContainerBlock>);

impl Holdings {
    /// Reads the holdings of `root`. The root's objects come from one object listing, grouped
    /// by family; the children and their residents come from the container read.
    ///
    /// # Errors
    /// Propagates a backend read error.
    pub(crate) fn read<M: McControl>(mc: &M, root: &str) -> Result<Self, Error> {
        let mut objects: Vec<HeldObject> = mc
            .observe_objects(None)?
            .into_iter()
            .map(|row| HeldObject {
                object: row.object,
                plugged: row.plugged,
            })
            .collect();
        // A stable sort keeps the listing order within each family.
        objects.sort_by_key(|held| held.object.family());
        let mut blocks = vec![ContainerBlock {
            index: 1,
            container: root.to_owned(),
            holder: None,
            options: None,
            label: None,
            state: None,
            objects,
        }];
        for (id, child) in mc.observe_containers()? {
            blocks.push(ContainerBlock {
                index: blocks.len() + 1,
                container: id.to_string(),
                holder: Some(root.to_owned()),
                options: Some(child.options),
                label: Some(child.label).filter(|label| !label.as_str().is_empty()),
                state: Some(DprcState(child.state)),
                objects: child
                    .residents
                    .iter()
                    .map(|(object, resident)| HeldObject {
                        object: *object,
                        plugged: resident.plugged,
                    })
                    .collect(),
            });
        }
        Ok(Self(blocks))
    }
}

/// The failure a root-device probe of `device` ends in: a device that cannot be opened was never
/// seated; any other error, a collision that never cleared, is the library's own.
fn unseated(device: &str, error: Error) -> SeatFailure {
    match error {
        Error::Io(error) => SeatFailure::NotSeated(BoardNotAccessible {
            object: device.to_owned(),
            reason: system_reason(&error),
        }),
        other => SeatFailure::Command(other),
    }
}

/// The board this machine carries, reached through restool, sysfs and the MC portal.
pub struct SystemBoard;

impl BoardProvider for SystemBoard {
    type Udev = SystemUdev;

    fn udev(&self) -> SystemUdev {
        SystemUdev
    }

    /// Seats the backend the invocation selects, then runs the visitor (mc-portal-backend
    /// task 5.5; mc-portal-backend design D6). The portal opens only when the ledger routes a
    /// family to it and the lever is off; a failure to open it is refused before any verb.
    /// Otherwise plain restool is seated, which routes identically when no family is migrated.
    /// Either way the root container's device is opened first, so both backends fail alike
    /// when it cannot be.
    fn seat<V: BoardVisitor>(
        &self,
        root: DprcId,
        backend: BackendChoice,
        exporter: Option<SharedExporter>,
        visitor: V,
    ) -> Result<ExitCode, SeatFailure> {
        let device = format!("/dev/{root}");
        probe_root_device(&device).map_err(|error| unseated(&device, error))?;
        let restool = RestoolMc::with_runner(dpaa2_mc::RestoolRunner::new(), root);
        let kernel = SysfsKernel::new(root);
        let forced = backend == BackendChoice::Restool;
        let portal_needed = !forced && LEDGER_PROJECTION.iter().any(|(_, b)| *b == Backend::Portal);
        if !portal_needed {
            return visitor
                .visit(Run::new(restool, kernel, root))
                .map_err(SeatFailure::Command);
        }
        let mut portal = PortalMc::open(root).map_err(|error| unseated(&device, error))?;
        // Only the portal carries frames; restool alone leaves the exporter empty.
        if let Some(exporter) = exporter {
            portal = portal.with_exporter(exporter);
        }
        visitor
            .visit(Run::new(
                DispatchMc::new(restool, portal, root, false),
                kernel,
                root,
            ))
            .map_err(SeatFailure::Command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::exit::Exit;
    use crate::report::Format;

    /// The exit and the JSON report a refused root-device probe gives.
    fn refused(error: Error) -> (Exit, serde_json::Value) {
        let mut out = Vec::new();
        let exit = Failure::from(unseated("/dev/dprc.1", error)).write(
            Format::Json,
            false,
            &mut out,
            &mut Vec::new(),
        );
        (exit, serde_json::from_slice(&out).unwrap())
    }

    // A collision with a concurrent opener that outlasts the retry is the portal-busy code,
    // never board-not-accessible (V-CONC-1).
    #[test]
    fn a_persistent_collision_at_seat_is_portal_busy() {
        let (exit, document) = refused(Error::PortalBusy {
            attempts: 5,
            detail: "busy".into(),
        });
        assert_eq!(exit, Exit::Refused);
        assert_eq!(document["errors"][0]["code"], "E0402", "{document}");
    }

    #[test]
    fn a_device_that_cannot_open_is_board_not_accessible() {
        let (exit, document) = refused(Error::Io(std::io::Error::from_raw_os_error(13)));
        assert_eq!(exit, Exit::Refused);
        assert_eq!(document["errors"][0]["code"], "E0416", "{document}");
        assert_eq!(
            document["errors"][0]["detail"], "/dev/dprc.1 could not be read: Permission denied",
            "{document}"
        );
    }
}
