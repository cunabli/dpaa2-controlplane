//! The run: the backends, the root and the journal of one invocation, built once where the
//! frontend assembles the backends (change typed-orchestration, design D8).
//!
//! No layer asks a backend for the root: a pass, a mutation and the frontend take it from the
//! run. The ten sequences of [`McControl`], and every create, label, plug or connect a pass or a
//! mutation issues, are called only through the run, and the journal is written only by the
//! recording layers the run puts around its backends.

use std::cell::RefCell;
use std::rc::Rc;

use dpaa2_api::contract::{
    Act, ActError, ActVerb, Acting, Applied, JournalHandle, McControl, Primitive, Recording,
    WireControl,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, Endpoint, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdmux::DpdmuxCfg;
use dpaa2_api::families::dpio::{DpioCfg, Priorities};
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::families::dprc::Options;
use dpaa2_api::families::dpseci::DpseciCfg;
use dpaa2_api::families::dpsw::DpswCfg;
use dpaa2_api::plan::rollback::RunJournal;

/// One run on the board: the MC backend, the kernel backend, the root container they were
/// opened at, and the journal of what the run changed.
pub struct Run<M, K> {
    mc: M,
    kernel: K,
    root: DprcId,
    journal: JournalHandle,
}

impl<M, K> Run<M, K> {
    /// Opens a run on the root container `root` over the backends `mc` and `kernel`, with an
    /// empty journal.
    #[must_use]
    pub fn new(mc: M, kernel: K, root: DprcId) -> Self {
        Self {
            mc,
            kernel,
            root,
            journal: Rc::new(RefCell::new(RunJournal::new())),
        }
    }

    /// The root container the run was opened at.
    #[must_use]
    pub fn root(&self) -> DprcId {
        self.root
    }

    /// The MC backend, for its reads and its single changes.
    #[must_use]
    pub fn mc(&self) -> &M {
        &self.mc
    }

    /// The kernel backend.
    #[must_use]
    pub fn kernel(&self) -> &K {
        &self.kernel
    }

    /// The same run with each backend inside a recording layer that writes the run's journal
    /// (plan-rollback design D3/D4).
    #[must_use]
    pub fn recording(self) -> Run<Recording<M>, Recording<K>> {
        Run {
            mc: Recording::new(self.mc, Rc::clone(&self.journal)).with_root(self.root),
            kernel: Recording::new(self.kernel, Rc::clone(&self.journal)).with_root(self.root),
            root: self.root,
            journal: self.journal,
        }
    }

    /// A copy of what the run journaled so far.
    #[must_use]
    pub fn journal(&self) -> RunJournal {
        self.journal.borrow().clone()
    }
}

/// The ten sequences, each issued on the backend's own route; a failure names its act.
impl<M: McControl, K> Run<M, K> {
    /// Creates a dpni in the root, as [`McControl::create_dpni`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn create_dpni(&self, label: &ConstructName, cfg: &DpniCfg) -> Result<DpniId, ActError> {
        Acting::new(&self.mc).create_dpni(label, cfg)
    }

    /// Creates a dpni in the child `container`, as [`McControl::create_dpni_in`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn create_dpni_in(
        &self,
        container: DprcId,
        cfg: &DpniCfg,
        label: &ConstructName,
    ) -> Result<DpniId, ActError> {
        Acting::new(&self.mc).create_dpni_in(container, cfg, label)
    }

    /// Connects a dpni to a port, as [`McControl::connect`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn connect(&self, dpni: DpniId, dpmac: DpmacId) -> Result<(), ActError> {
        Acting::new(&self.mc).connect(dpni, dpmac)
    }

    /// Creates a dpbp, as [`McControl::dpbp_create`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn dpbp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, ActError> {
        Acting::new(&self.mc).dpbp_create(container, label)
    }

    /// Creates a dpmcp, as [`McControl::dpmcp_create`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn dpmcp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, ActError> {
        Acting::new(&self.mc).dpmcp_create(container, label)
    }

    /// Creates a dpcon, as [`McControl::dpcon_create`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn dpcon_create(
        &self,
        container: Option<DprcId>,
        priorities: Priorities,
        label: &ConstructName,
    ) -> Result<ObjectRef, ActError> {
        Acting::new(&self.mc).dpcon_create(container, priorities, label)
    }

    /// Creates a dpio, as [`McControl::dpio_create`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn dpio_create(
        &self,
        container: Option<DprcId>,
        cfg: DpioCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, ActError> {
        Acting::new(&self.mc).dpio_create(container, cfg, label)
    }

    /// Creates a dpseci, as [`McControl::create_dpseci_in`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn create_dpseci_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpseciCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, ActError> {
        Acting::new(&self.mc).create_dpseci_in(container, cfg, label)
    }

    /// Creates a dpsw, as [`McControl::create_dpsw_in`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn create_dpsw_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpswCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, ActError> {
        Acting::new(&self.mc).create_dpsw_in(container, cfg, label)
    }

    /// Creates a dpdmux, as [`McControl::create_dpdmux_in`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn create_dpdmux_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpdmuxCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, ActError> {
        Acting::new(&self.mc).create_dpdmux_in(container, cfg, label)
    }
}

/// The one-act verbs a pass or a mutation issues: a create, label, plug or connect of one
/// object. A connect is issued under the run's root, the ancestor of every connect (ADR-0022).
impl<M: McControl, K> Run<M, K> {
    /// Creates a child container under `parent`, as [`McControl::dprc_create`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn dprc_create(
        &self,
        parent: DprcId,
        options: Options,
        label: &ConstructName,
    ) -> Result<DprcId, ActError> {
        Acting::new(&self.mc).dprc_create(parent, options, label)
    }

    /// Moves or plugs `object` in `container`, as [`McControl::dprc_assign`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn dprc_assign(
        &self,
        container: DprcId,
        object: ObjectRef,
        child: Option<DprcId>,
        plugged: Option<bool>,
    ) -> Result<(), ActError> {
        Acting::new(&self.mc).dprc_assign(container, object, child, plugged)
    }

    /// Labels the container `container`, as [`McControl::dprc_set_label`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn dprc_set_label(&self, container: DprcId, label: &ConstructName) -> Result<(), ActError> {
        Acting::new(&self.mc).dprc_set_label(container, label)
    }

    /// Labels the dpni `dpni`, as [`McControl::set_label`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn set_label(&self, dpni: DpniId, label: &ConstructName) -> Result<(), ActError> {
        Acting::new(&self.mc).set_label(dpni, label)
    }

    /// Connects `dpni` to `peer` under the run's root, as [`McControl::dprc_connect`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn dprc_connect(&self, dpni: DpniId, peer: ObjectRef) -> Result<(), ActError> {
        Acting::new(&self.mc).dprc_connect(self.root, dpni, peer)
    }

    /// Connects interface `ifx` of `dpsw` to `peer` under the run's root, as
    /// [`McControl::connect_switch_port`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn connect_switch_port(
        &self,
        dpsw: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), ActError> {
        Acting::new(&self.mc).connect_switch_port(self.root, dpsw, ifx, peer)
    }

    /// Connects interface `ifx` of `dpdmux` to `peer` under the run's root, as
    /// [`McControl::connect_demux_port`].
    ///
    /// # Errors
    /// The backend's error, beside the act that failed.
    pub fn connect_demux_port(
        &self,
        dpdmux: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), ActError> {
        Acting::new(&self.mc).connect_demux_port(self.root, dpdmux, ifx, peer)
    }
}

/// The acts carried on the wire: a verb row's acts one at a time, for a flow that checks the
/// board between them, and the one-act label and connect of an object.
impl<M: WireControl, K> Run<M, K> {
    /// Carries one act of a verb row on the wire.
    ///
    /// # Errors
    /// The backend's refusal or failure, or a kernel write, which no wire carries.
    pub fn carry(&self, act: &Act) -> Result<Applied, Error> {
        self.mc
            .actuate(act.as_command()?)
            .outcome
            .and_then(|refused| refused)
    }

    /// Labels `object`, held in `container`, on the wire.
    ///
    /// # Errors
    /// The config of `object`, beside the backend's refusal or failure.
    pub fn label_object(
        &self,
        container: DprcId,
        object: ObjectRef,
        label: &ConstructName,
    ) -> Result<(), ActError> {
        let step = Primitive::SetLabel {
            container,
            object,
            label: label.clone(),
        };
        self.mc
            .actuate(&step)
            .outcome
            .and_then(|refused| refused)
            .map(drop)
            .map_err(|cause| ActError::refused(ActVerb::Config, object, None, None, cause))
    }

    /// Connects `object` to `peer` on the wire under the run's root.
    ///
    /// # Errors
    /// The connect of `object` to `peer` in the root, beside the backend's refusal or failure.
    pub fn connect_objects(&self, object: ObjectRef, peer: ObjectRef) -> Result<(), ActError> {
        let step = Primitive::Connect {
            ancestor: self.root,
            a: Endpoint::new(object, None),
            b: Endpoint::new(peer, None),
        };
        self.mc
            .actuate(&step)
            .outcome
            .and_then(|refused| refused)
            .map(drop)
            .map_err(|cause| {
                ActError::refused(ActVerb::Connect, object, Some(peer), Some(self.root), cause)
            })
    }
}
