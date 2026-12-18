//! The board provider: seats the backends only when a command needs them
//! (nested-cli task 1.4; nested-cli design D2).

use std::process::ExitCode;

use clap::ValueEnum;
use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_mc::{Backend, DispatchMc, LEDGER_PROJECTION, PortalMc, RestoolMc, SysfsKernel};
use dpaa2_tools::link::{SystemUdev, Udev};
use dpaa2_trace::{CaptureSource, SharedExporter};

use crate::cli::BackendChoice;
use crate::error::report::Failure;
use crate::report::cell::{ContainerBlock, DprcState, HeldObject};

/// Why a seat gave no exit: the board was never seated, or the command failed on it.
#[derive(Debug)]
pub enum SeatFailure {
    /// The portal could not be opened, for the reason given; nothing ran.
    NotSeated(String),
    /// The command failed on the seated board.
    Command(Error),
}

/// An unseated board is a backend failure before anything ran (nested-cli task 2.4).
impl From<SeatFailure> for Failure {
    fn from(failure: SeatFailure) -> Self {
        match failure {
            SeatFailure::NotSeated(why) => {
                Error::Backend(format!("the MC portal could not be opened: {why}")).into()
            }
            SeatFailure::Command(error) => error.into(),
        }
    }
}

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

/// Seats the backends for a root container and a backend choice, on demand, and names the udev
/// the host step drives.
pub trait BoardProvider {
    /// The udev the host step drives.
    type Udev: Udev;

    /// The udev beside this board. There is no default, so no provider reaches the host's udev
    /// unless it names it (nested-cli task 4.2).
    fn udev(&self) -> Self::Udev;

    /// Seats the backends and hands them to `visitor`; an `exporter` given is attached where
    /// the backends record their exchanges.
    ///
    /// # Errors
    /// Says the board could not be seated, or propagates the visitor's error.
    fn seat<V: BoardVisitor>(
        &self,
        root: &str,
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
        .map_or_default(|value| value.get_name().to_owned())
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
    fn seat<V: BoardVisitor>(
        &self,
        root: &str,
        backend: BackendChoice,
        exporter: Option<SharedExporter>,
        visitor: V,
    ) -> Result<ExitCode, SeatFailure> {
        let restool = RestoolMc::with_runner(dpaa2_mc::RestoolRunner::new(), root.to_owned());
        let kernel = SysfsKernel::new(root);
        let forced = backend == BackendChoice::Restool;
        let portal_needed = !forced && LEDGER_PROJECTION.iter().any(|(_, b)| *b == Backend::Portal);
        if !portal_needed {
            return visitor.visit(restool, kernel).map_err(SeatFailure::Command);
        }
        let mut portal = PortalMc::open(root).map_err(SeatFailure::NotSeated)?;
        // Only the portal carries frames; restool alone leaves the exporter empty.
        if let Some(exporter) = exporter {
            portal = portal.with_exporter(exporter);
        }
        let root = portal.root();
        visitor
            .visit(DispatchMc::new(restool, portal, root, false), kernel)
            .map_err(SeatFailure::Command)
    }
}
