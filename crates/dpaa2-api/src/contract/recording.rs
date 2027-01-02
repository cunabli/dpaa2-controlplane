//! The transparent recording layer: a decorator over the southbound control traits that
//! journals each successful mutating actuation as it is observed (plan-rollback design D3/D4).
//! It forwards every verb unchanged — it never alters, reorders, or refuses one, and
//! never inspects an argument beyond what the record needs.
//!
//! The wrapper lives with the trait seams it wraps (plan-rollback design D4) and is a per-trait
//! decorator, not a generic middleware/layer trait: a uniform call shape would need a verb-enum
//! funnel that erases the typestate at the exact seam this project types, so that promotion is
//! refused until a second cross-cutting layer earns it (plan-rollback design D3).
//!
//! **Ordering law (plan-rollback design D3):** recording sits *inside* retry — the wrapped
//! backend verbs carry their own retries (`dpaa2-mc`), so a row is appended once a verb
//! finally returns `Ok`. A verb that errors appends nothing, unless it stopped after its
//! create landed: then it appends a partial row naming the object it left, so rollback
//! addresses what the board received (change typed-orchestration).
//!
//! The record carries the **observed** result (the MC-assigned id/ref, the home container),
//! never an intended input, so a later rollback addresses the object that exists. The
//! verb→record mapping is the authoritative one in [`crate::plan::rollback`]; this layer only
//! applies it. ADR-0008 is untouched: the journal is in-memory and dies with the run —
//! nothing persists and nothing is reserved.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::contract::{
    Actuated, Applied, DpdmuxDetail, DpseciDetail, DpswDetail, KernelControl, McControl,
    McFirmwareVersion, Primitive, WireControl,
};
use crate::core::error::Error;
use crate::core::family::Family;
use crate::core::inventory::Inventory;
use crate::core::model::{DpmacId, DpniId, DprcId, Endpoint, MacAddr, ObjectRef, ObservedTopology};
use crate::core::types::ConstructName;
use crate::families::dpdmux::DpdmuxCfg;
use crate::families::dpio::{DpioCfg, Priorities};
use crate::families::dpmac::{CarrierSource, DpmacObservation};
use crate::families::dpni::{DpniCfg, LinkState};
use crate::families::dprc;
use crate::families::dpseci::DpseciCfg;
use crate::families::dpsw::DpswCfg;
use crate::families::pool_lifecycle::{ObservedPoolObject, RawDriver};
use crate::plan::dprc::ObservedContainer;
use crate::plan::rollback::{ActuationRecord, RunJournal};
use dpaa2_trace::{Attempt, CaptureSource};

/// A single-threaded shared handle to the run journal. Dispatch is serialized, so interior
/// mutability under `Rc<RefCell<_>>` suffices — no `Mutex` (plan-rollback design D3).
pub type JournalHandle = Rc<RefCell<RunJournal>>;

/// Wraps a southbound backend `B`, forwarding every verb to it and appending each successful
/// mutating actuation to a shared [`RunJournal`] (plan-rollback design D3/D4). One generic
/// struct serves both seams: it is [`McControl`] when `B` is, and [`KernelControl`] when `B`
/// is, so a composed backend records both sides against one journal. An MC row also
/// embeds the attempts the backend drains after the verb (ADR-0027); a kernel row has none.
pub struct Recording<B> {
    backend: B,
    journal: JournalHandle,
    root: Option<DprcId>,
}

impl<B> Recording<B> {
    /// Wraps `backend`, sharing `journal` so a composed MC/kernel pair records against one run
    /// journal.
    #[must_use]
    pub fn new(backend: B, journal: JournalHandle) -> Self {
        Self {
            backend,
            journal,
            root: None,
        }
    }

    /// The same layer on the board whose root container is `root`: a carried create in `root`
    /// journals no container, as its [`McControl`] twin does, and a plain connect journals `root`
    /// as its ancestor. Without it, every carried create journals its container and a plain
    /// connect is refused before it is sent.
    #[must_use]
    pub fn with_root(self, root: DprcId) -> Self {
        Self {
            root: Some(root),
            ..self
        }
    }

    /// Appends one observed actuation. Called only on a verb that returned `Ok`.
    fn record(&self, record: ActuationRecord, attempts: Vec<Attempt>) {
        self.journal.borrow_mut().append(record, attempts);
    }
}

impl<B: CaptureSource> Recording<B> {
    /// Appends one observed actuation with the attempts its session left in the
    /// backend (ADR-0027). Called only on a verb that returned `Ok`.
    fn record_session(&self, record: ActuationRecord) {
        self.record(record, self.backend.drain_attempts());
    }

    /// Appends the partial row of a create verb that stopped after its create landed: the
    /// row `record` names for the object it left. Any other error appends nothing.
    fn record_stopped(&self, error: &Error, record: impl FnOnce(ObjectRef) -> ActuationRecord) {
        if let Error::Stopped(failure) = error
            && let Some(object) = failure.created
        {
            self.journal.borrow_mut().append_partial(
                record(object),
                self.backend.drain_attempts(),
                failure.landed.clone(),
            );
        }
    }
}

impl<B: McControl + CaptureSource> McControl for Recording<B> {
    fn observe(&self) -> Result<ObservedTopology, Error> {
        self.backend.observe()
    }

    fn read_inventory(&self) -> Result<Inventory, Error> {
        self.backend.read_inventory()
    }

    fn firmware_version(&self) -> Result<McFirmwareVersion, Error> {
        self.backend.firmware_version()
    }

    fn observe_dpmac(&self, dpmac: DpmacId) -> Result<DpmacObservation, Error> {
        self.backend.observe_dpmac(dpmac)
    }

    fn observe_dpseci(&self, container: DprcId, dpseci: ObjectRef) -> Result<DpseciDetail, Error> {
        self.backend.observe_dpseci(container, dpseci)
    }

    fn create_dpni(&self, label: &ConstructName, cfg: &DpniCfg) -> Result<DpniId, Error> {
        let dpni = self.backend.create_dpni(label, cfg).inspect_err(|error| {
            self.record_stopped(error, |object| ActuationRecord::DpniCreated {
                dpni: DpniId::new(object.ordinal()),
                container: None,
            });
        })?;
        self.record_session(ActuationRecord::DpniCreated {
            dpni,
            container: None,
        });
        Ok(dpni)
    }

    fn create_dpni_in(
        &self,
        container: DprcId,
        cfg: &DpniCfg,
        label: &ConstructName,
    ) -> Result<DpniId, Error> {
        let dpni = self
            .backend
            .create_dpni_in(container, cfg, label)
            .inspect_err(|error| {
                self.record_stopped(error, |object| ActuationRecord::DpniCreated {
                    dpni: DpniId::new(object.ordinal()),
                    container: Some(container),
                });
            })?;
        self.record_session(ActuationRecord::DpniCreated {
            dpni,
            container: Some(container),
        });
        Ok(dpni)
    }

    fn connect(&self, dpni: DpniId, dpmac: DpmacId) -> Result<(), Error> {
        // A plain connect is issued at the run's root, which a layer opened on no root cannot name.
        let ancestor = self.root.ok_or_else(|| {
            Error::Config("a recording layer opened on no root cannot journal a connect".to_owned())
        })?;
        self.backend.connect(dpni, dpmac)?;
        // The peer is the `dpmac.N` ref (rollback.rs mapping).
        self.record_session(ActuationRecord::Connected {
            ancestor,
            dpni,
            peer: ObjectRef::new(Family::Dpmac, dpmac.into_inner()),
        });
        Ok(())
    }

    fn dprc_connect(&self, ancestor: DprcId, dpni: DpniId, peer: ObjectRef) -> Result<(), Error> {
        self.backend.dprc_connect(ancestor, dpni, peer)?;
        self.record_session(ActuationRecord::Connected {
            ancestor,
            dpni,
            peer,
        });
        Ok(())
    }

    fn dprc_get_connection(&self, dpni: DpniId) -> Result<Option<ObjectRef>, Error> {
        self.backend.dprc_get_connection(dpni)
    }

    fn dpni_get_link_state(&self, dpni: DpniId) -> Result<LinkState, Error> {
        self.backend.dpni_get_link_state(dpni)
    }

    // Attribute overwrite: the prior value is not observed, so rollback leans on the object's
    // own destroy reversal and the level-triggered re-stamp — not journaled (rollback.rs mapping).
    fn set_mac(&self, dpni: DpniId, mac: MacAddr) -> Result<(), Error> {
        self.backend.set_mac(dpni, mac)
    }

    fn set_label(&self, dpni: DpniId, label: &ConstructName) -> Result<(), Error> {
        self.backend.set_label(dpni, label)
    }

    // Teardown verb: reversing it would restore a prior generation, a plan-rollback D1 non-goal.
    fn dprc_disconnect(&self, ancestor: DprcId, dpni: DpniId) -> Result<(), Error> {
        self.backend.dprc_disconnect(ancestor, dpni)
    }

    fn destroy(&self, dpni: DpniId) -> Result<(), Error> {
        self.backend.destroy(dpni)
    }

    fn observe_containers(&self) -> Result<BTreeMap<DprcId, ObservedContainer>, Error> {
        self.backend.observe_containers()
    }

    fn observe_container(&self, id: DprcId) -> Result<Option<ObservedContainer>, Error> {
        self.backend.observe_container(id)
    }

    fn dprc_create(
        &self,
        parent: DprcId,
        options: dprc::Options,
        label: &ConstructName,
    ) -> Result<DprcId, Error> {
        let dprc = self.backend.dprc_create(parent, options, label)?;
        self.record_session(ActuationRecord::DprcCreated { dprc });
        Ok(dprc)
    }

    fn dprc_destroy(&self, container: DprcId) -> Result<(), Error> {
        self.backend.dprc_destroy(container)
    }

    // Placement overwrite: subsumed by the object's destroy reversal — not journaled.
    fn dprc_assign(
        &self,
        container: DprcId,
        object: ObjectRef,
        child: Option<DprcId>,
        plugged: Option<bool>,
    ) -> Result<(), Error> {
        self.backend.dprc_assign(container, object, child, plugged)
    }

    fn dprc_unassign(&self, parent: DprcId, child: DprcId, object: ObjectRef) -> Result<(), Error> {
        self.backend.dprc_unassign(parent, child, object)
    }

    fn dprc_set_label(&self, container: DprcId, label: &ConstructName) -> Result<(), Error> {
        self.backend.dprc_set_label(container, label)
    }

    fn dprc_set_locked(&self, child: DprcId, locked: bool) -> Result<(), Error> {
        self.backend.dprc_set_locked(child, locked)
    }

    fn dpbp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let object = self
            .backend
            .dpbp_create(container, label)
            .inspect_err(|error| {
                self.record_stopped(error, |object| ActuationRecord::PoolObjectCreated {
                    object,
                    container,
                });
            })?;
        self.record_session(ActuationRecord::PoolObjectCreated { object, container });
        Ok(object)
    }

    fn dpmcp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let object = self
            .backend
            .dpmcp_create(container, label)
            .inspect_err(|error| {
                self.record_stopped(error, |object| ActuationRecord::PoolObjectCreated {
                    object,
                    container,
                });
            })?;
        self.record_session(ActuationRecord::PoolObjectCreated { object, container });
        Ok(object)
    }

    fn dpcon_create(
        &self,
        container: Option<DprcId>,
        priorities: Priorities,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let object = self
            .backend
            .dpcon_create(container, priorities, label)
            .inspect_err(|error| {
                self.record_stopped(error, |object| ActuationRecord::PoolObjectCreated {
                    object,
                    container,
                });
            })?;
        self.record_session(ActuationRecord::PoolObjectCreated { object, container });
        Ok(object)
    }

    fn dpio_create(
        &self,
        container: Option<DprcId>,
        cfg: DpioCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let object = self
            .backend
            .dpio_create(container, cfg, label)
            .inspect_err(|error| {
                self.record_stopped(error, |object| ActuationRecord::PoolObjectCreated {
                    object,
                    container,
                });
            })?;
        self.record_session(ActuationRecord::PoolObjectCreated { object, container });
        Ok(object)
    }

    fn pool_destroy(&self, object: &ObjectRef) -> Result<(), Error> {
        self.backend.pool_destroy(object)
    }

    fn create_dpseci_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpseciCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let object = self
            .backend
            .create_dpseci_in(container, cfg, label)
            .inspect_err(|error| {
                self.record_stopped(error, |object| ActuationRecord::DpseciCreated {
                    object,
                    container,
                });
            })?;
        self.record_session(ActuationRecord::DpseciCreated { object, container });
        Ok(object)
    }

    fn destroy_dpseci(&self, container: Option<DprcId>, dpseci: &ObjectRef) -> Result<(), Error> {
        self.backend.destroy_dpseci(container, dpseci)
    }

    fn observe_dpsw(&self, container: DprcId, dpsw: ObjectRef) -> Result<DpswDetail, Error> {
        self.backend.observe_dpsw(container, dpsw)
    }

    fn create_dpsw_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpswCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let object = self
            .backend
            .create_dpsw_in(container, cfg, label)
            .inspect_err(|error| {
                self.record_stopped(error, |object| ActuationRecord::DpswCreated {
                    object,
                    container,
                });
            })?;
        self.record_session(ActuationRecord::DpswCreated { object, container });
        Ok(object)
    }

    fn destroy_dpsw(&self, container: Option<DprcId>, dpsw: &ObjectRef) -> Result<(), Error> {
        self.backend.destroy_dpsw(container, dpsw)
    }

    fn create_dpdmux_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpdmuxCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let object = self
            .backend
            .create_dpdmux_in(container, cfg, label)
            .inspect_err(|error| {
                self.record_stopped(error, |object| ActuationRecord::DpdmuxCreated {
                    object,
                    container,
                });
            })?;
        self.record_session(ActuationRecord::DpdmuxCreated { object, container });
        Ok(object)
    }

    fn destroy_dpdmux(&self, container: Option<DprcId>, dpdmux: &ObjectRef) -> Result<(), Error> {
        self.backend.destroy_dpdmux(container, dpdmux)
    }

    fn observe_dpdmux(&self, container: DprcId, dpdmux: ObjectRef) -> Result<DpdmuxDetail, Error> {
        self.backend.observe_dpdmux(container, dpdmux)
    }

    fn connect_switch_port(
        &self,
        ancestor: DprcId,
        dpsw: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.backend
            .connect_switch_port(ancestor, dpsw, ifx, peer)?;
        self.record_session(ActuationRecord::SwitchPortConnected {
            ancestor,
            dpsw,
            ifx,
            peer,
        });
        Ok(())
    }

    // Unrecorded: a demux edge dies with its dpdmux, no undo to journal (dpdmux-typestate design D3).
    fn connect_demux_port(
        &self,
        ancestor: DprcId,
        dpdmux: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.backend.connect_demux_port(ancestor, dpdmux, ifx, peer)
    }

    fn observe_pool(
        &self,
        container: Option<DprcId>,
        family: Family,
    ) -> Result<Vec<ObservedPoolObject>, Error> {
        self.backend.observe_pool(container, family)
    }

    fn observe_objects(&self, container: Option<DprcId>) -> Result<Vec<ObservedPoolObject>, Error> {
        self.backend.observe_objects(container)
    }
}

// The wire port journals here too, never in a second layer: one verb-to-record mapping
// (plan-rollback design D3/D4; ruling R-5.2-6 on bead dpaa2-controlplane-4dy6.13).
// Kernel binds ride below this seam, so a wire witness lawfully carries no bind rows (ADR-0027).
impl<B: WireControl + CaptureSource> WireControl for Recording<B> {
    fn actuate(&self, step: &Primitive) -> Actuated {
        let actuated = self.backend.actuate(step);
        // A refused or transport-failed primitive appends nothing.
        if let Ok(Ok(applied)) = &actuated.outcome
            && let Some(record) = wire_record(step, *applied, self.root)
        {
            self.record_session(record);
        }
        actuated
    }
}

/// The row a carried primitive appends on the board rooted at `root`: the row its
/// [`McControl`] twin appends, or `None` where the twin journals nothing (placements, plugs,
/// labels, locks, MAC writes, disconnects, rescans, destroys, demux edges).
fn wire_record(
    step: &Primitive,
    applied: Applied,
    root: Option<DprcId>,
) -> Option<ActuationRecord> {
    // The twin's root call names no container; a child placement names its own.
    let home = |c: DprcId| (Some(c) != root).then_some(c);
    match (step, applied) {
        (Primitive::CreateContainer { .. }, Applied::Created(o)) => {
            Some(ActuationRecord::DprcCreated {
                dprc: DprcId::new(o.ordinal()),
            })
        }
        (Primitive::Create { container, .. }, Applied::Created(object)) => {
            let container = home(*container);
            Some(match object.family() {
                Family::Dpni => ActuationRecord::DpniCreated {
                    dpni: DpniId::new(object.ordinal()),
                    container,
                },
                Family::Dprc => ActuationRecord::DprcCreated {
                    dprc: DprcId::new(object.ordinal()),
                },
                Family::Dpbp | Family::Dpmcp | Family::Dpcon | Family::Dpio => {
                    ActuationRecord::PoolObjectCreated { object, container }
                }
                Family::Dpseci => ActuationRecord::DpseciCreated { object, container },
                Family::Dpsw => ActuationRecord::DpswCreated { object, container },
                Family::Dpdmux => ActuationRecord::DpdmuxCreated { object, container },
                _ => return None,
            })
        }
        (Primitive::Connect { ancestor, a, b }, Applied::Done) => connect_record(*ancestor, *a, *b),
        _ => None,
    }
}

/// A connect's row by its twin: a dpsw end is `connect_switch_port`, a dpdmux end the
/// unrecorded `connect_demux_port`, a dpni end `dprc_connect`.
fn connect_record(ancestor: DprcId, a: Endpoint, b: Endpoint) -> Option<ActuationRecord> {
    let is = |e: Endpoint, f| e.object().family() == f;
    let ends = |f| {
        if is(a, f) {
            Some((a, b))
        } else if is(b, f) {
            Some((b, a))
        } else {
            None
        }
    };
    if let Some((sw, peer)) = ends(Family::Dpsw) {
        return Some(ActuationRecord::SwitchPortConnected {
            ancestor,
            dpsw: sw.object(),
            ifx: sw.interface()?,
            peer: peer.object(),
        });
    }
    if ends(Family::Dpdmux).is_some() {
        return None;
    }
    let (dpni, peer) = ends(Family::Dpni)?;
    Some(ActuationRecord::Connected {
        ancestor,
        dpni: DpniId::new(dpni.object().ordinal()),
        peer: peer.object(),
    })
}

impl<B: KernelControl> KernelControl for Recording<B> {
    fn bind(&self, dpni: DpniId) -> Result<(), Error> {
        self.backend.bind(dpni)?;
        self.record(ActuationRecord::DpniBound { dpni }, Vec::new());
        Ok(())
    }

    // Teardown verb, a plan-rollback design D1 non-goal to reverse (it restores a prior generation).
    fn unbind(&self, dpni: DpniId) -> Result<(), Error> {
        self.backend.unbind(dpni)
    }

    fn netdev_of(&self, dpni: DpniId) -> Result<Option<String>, Error> {
        self.backend.netdev_of(dpni)
    }

    fn carrier(&self, source: CarrierSource) -> Result<Option<bool>, Error> {
        self.backend.carrier(source)
    }

    fn dpni_driver(&self, dpni: DpniId) -> Result<Option<RawDriver>, Error> {
        self.backend.dpni_driver(dpni)
    }

    // The three child-dprc bind verbs all record `DprcBound`; one `vfio_unbind` reverses them
    // (rollback.rs mapping).
    fn vfio_set_override(&self, dprc: DprcId) -> Result<(), Error> {
        self.backend.vfio_set_override(dprc)?;
        self.record(ActuationRecord::DprcBound { dprc }, Vec::new());
        Ok(())
    }

    fn vfio_bind(&self, dprc: DprcId) -> Result<(), Error> {
        self.backend.vfio_bind(dprc)?;
        self.record(ActuationRecord::DprcBound { dprc }, Vec::new());
        Ok(())
    }

    fn dprc_kernel_bind(&self, dprc: DprcId) -> Result<(), Error> {
        self.backend.dprc_kernel_bind(dprc)?;
        self.record(ActuationRecord::DprcBound { dprc }, Vec::new());
        Ok(())
    }

    fn vfio_unbind(&self, dprc: DprcId) -> Result<(), Error> {
        self.backend.vfio_unbind(dprc)
    }

    fn bound_driver(&self, dprc: DprcId) -> Result<Option<RawDriver>, Error> {
        self.backend.bound_driver(dprc)
    }

    fn driver_override(&self, dprc: DprcId) -> Result<Option<String>, Error> {
        self.backend.driver_override(dprc)
    }

    fn iommu_group(&self, dprc: DprcId) -> Result<Option<u32>, Error> {
        self.backend.iommu_group(dprc)
    }

    fn unbind_current(&self, object: &ObjectRef) -> Result<(), Error> {
        self.backend.unbind_current(object)
    }

    fn driver_of(&self, object: &ObjectRef) -> Result<Option<RawDriver>, Error> {
        self.backend.driver_of(object)
    }
}

#[cfg(test)]
mod tests {
    use super::{JournalHandle, Recording};
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::contract::fake::FakeBackend;
    use crate::contract::{Actuated, KernelControl, McControl, Primitive, WireControl};
    use crate::core::error::Error;
    use crate::core::family::Family;
    use crate::core::model::{DpmacId, DpniId, DprcId, Endpoint, LinkType, MacAddr, ObjectRef};
    use crate::core::types::ConstructName;
    use crate::families::dpdmux::KERNEL_CFG;
    use crate::families::dpni::DpniCfg;
    use crate::plan::rollback::ActuationRecord;

    fn handle() -> JournalHandle {
        Rc::new(RefCell::new(crate::plan::rollback::RunJournal::new()))
    }

    fn rows(journal: &JournalHandle) -> Vec<ActuationRecord> {
        journal.borrow().iter().copied().collect()
    }

    // Spec "The journal records observations, not intent": the row carries the id the fake
    // assigned, which the wrapper cannot know until the verb returns.
    #[test]
    fn create_journals_the_observed_id() {
        let journal = handle();
        let backend = Recording::new(FakeBackend::new(), Rc::clone(&journal));
        let label = ConstructName::from("port");

        let first = backend.create_dpni(&label, &DpniCfg::defaults()).unwrap();
        let second = backend.create_dpni(&label, &DpniCfg::defaults()).unwrap();
        assert_ne!(first, second, "the fake assigns distinct ids");

        assert_eq!(
            rows(&journal),
            vec![
                ActuationRecord::DpniCreated {
                    dpni: first,
                    container: None,
                },
                ActuationRecord::DpniCreated {
                    dpni: second,
                    container: None,
                },
            ],
        );
    }

    // Spec "The journal records observations, not intent": a dpdmux create journals the id the
    // fake assigned and its home container (dpdmux-typestate task 7.1).
    #[test]
    fn dpdmux_create_journals_the_observed_id() {
        let journal = handle();
        let board = FakeBackend::new();
        let child = board.dprc_create(
            FakeBackend::DEFAULT_ROOT,
            crate::families::dprc::Options::DEFAULT,
            &ConstructName::from("child"),
        );
        let home = Some(child.unwrap());
        let backend = Recording::new(board, Rc::clone(&journal));

        let object = backend
            .create_dpdmux_in(home, &KERNEL_CFG, &ConstructName::from("uplink"))
            .unwrap();

        assert_eq!(
            rows(&journal),
            vec![ActuationRecord::DpdmuxCreated {
                object,
                container: home,
            }],
        );
    }

    // A plain connect journals the layer's root as its ancestor, on any root
    // (object-mutations task 3.9.3).
    #[test]
    fn a_plain_connect_journals_the_backend_root() {
        let journal = handle();
        let root = DprcId::new(5);
        let backend =
            Recording::new(FakeBackend::new().with_root(root), Rc::clone(&journal)).with_root(root);
        let dpni = backend
            .create_dpni(&ConstructName::from("port"), &DpniCfg::defaults())
            .unwrap();
        backend.connect(dpni, DpmacId::new(3)).unwrap();
        assert_eq!(
            rows(&journal)[1],
            ActuationRecord::Connected {
                ancestor: root,
                dpni,
                peer: ObjectRef::new(Family::Dpmac, 3),
            },
        );
    }

    // Spec "A verb whose first act fails leaves no journal row": a refused create appends
    // nothing.
    #[test]
    fn a_failed_verb_leaves_no_row() {
        let journal = handle();
        let backend = Recording::new(
            FakeBackend::new().with_dprc_create_refusal(Error::McStatus { status: 0x6 }),
            Rc::clone(&journal),
        );

        let refused = backend.dprc_create(
            FakeBackend::DEFAULT_ROOT,
            crate::families::dprc::Options::DEFAULT,
            &ConstructName::from("child"),
        );
        assert!(refused.is_err());
        assert_eq!(rows(&journal), Vec::new());
    }

    // The layer never alters a verb's result or the backend's observed state: a wrapped run and
    // an unwrapped one over the same sequence agree on ids and on re-observation.
    #[test]
    fn passthrough_is_result_and_state_equivalent() {
        let mac = MacAddr::new([0x02, 0, 0, 0, 0, 0x07]);
        let dpmac = DpmacId::new(1);
        let label = ConstructName::from("port");

        let plain = FakeBackend::new().with_dpmac(dpmac, LinkType::Phy, mac);
        let plain_id = plain.create_dpni(&label, &DpniCfg::defaults()).unwrap();
        plain.connect(plain_id, dpmac).unwrap();

        let journal = handle();
        let wrapped = Recording::new(
            FakeBackend::new().with_dpmac(dpmac, LinkType::Phy, mac),
            Rc::clone(&journal),
        )
        .with_root(FakeBackend::DEFAULT_ROOT);
        let wrapped_id = wrapped.create_dpni(&label, &DpniCfg::defaults()).unwrap();
        wrapped.connect(wrapped_id, dpmac).unwrap();

        assert_eq!(plain_id, wrapped_id);
        assert_eq!(plain.observe().unwrap(), wrapped.observe().unwrap());
        assert_eq!(
            plain.observe_pool(None, Family::Dpni).unwrap(),
            wrapped.observe_pool(None, Family::Dpni).unwrap(),
        );
    }

    // A teardown verb is a reversal, never a reversible actuation: destroy adds no row.
    #[test]
    fn teardown_journals_nothing() {
        let journal = handle();
        let backend = Recording::new(FakeBackend::new(), Rc::clone(&journal));
        let created = backend
            .create_dpni(&ConstructName::from("port"), &DpniCfg::defaults())
            .unwrap();

        backend.destroy(created).unwrap();

        assert_eq!(
            rows(&journal),
            vec![ActuationRecord::DpniCreated {
                dpni: created,
                container: None,
            }],
            "the create journals; the destroy does not",
        );
    }

    // Kernel side: bind journals DpniBound; an excluded observing verb (netdev_of) journals nothing.
    #[test]
    fn bind_journals_but_observation_does_not() {
        let journal = handle();
        let backend = Recording::new(FakeBackend::new(), Rc::clone(&journal));
        let dpni = DpniId::new(3);

        backend.bind(dpni).unwrap();
        backend.netdev_of(dpni).unwrap();

        assert_eq!(rows(&journal), vec![ActuationRecord::DpniBound { dpni }]);
    }

    /// A wire double: the fake wire's outcomes, one logged frame per carried step, and an
    /// optional transport failure on every step.
    struct Wire {
        fake: crate::contract::fake::FakeWire,
        log: RefCell<dpaa2_trace::CaptureLog>,
        down: bool,
    }

    impl Wire {
        fn new(fake: crate::contract::fake::FakeWire) -> Self {
            Self {
                fake,
                log: RefCell::new(dpaa2_trace::CaptureLog::new(
                    dpaa2_trace::Provenance::Synthetic,
                )),
                down: false,
            }
        }
    }

    impl WireControl for Wire {
        fn actuate(&self, step: &Primitive) -> Actuated {
            self.log
                .borrow_mut()
                .append([1; 64], [0; 64], "dprc", "step");
            if self.down {
                return Actuated {
                    outcome: Err(Error::Backend("transport down".to_owned())),
                    evidence: Vec::new(),
                };
            }
            self.fake.actuate(step)
        }
    }

    impl dpaa2_trace::CaptureSource for Wire {
        fn drain_captures(&self) -> Vec<dpaa2_trace::Capture> {
            self.log.borrow_mut().drain()
        }
    }

    fn end(family: Family, num: u32, ifx: Option<u32>) -> Endpoint {
        Endpoint::new(ObjectRef::new(family, num), ifx)
    }

    // Ruling R-5.2-6: a carried create journals its twin's row with the observed id, and the
    // row embeds the attempts its session left (ADR-0027).
    #[test]
    fn wire_creates_journal_their_twin_rows() {
        let journal = handle();
        let wire = Recording::new(
            Wire::new(crate::contract::fake::FakeWire::new(4)),
            Rc::clone(&journal),
        )
        .with_root(FakeBackend::DEFAULT_ROOT);
        let child = DprcId::new(2);
        wire.actuate(&Primitive::CreateContainer {
            parent: FakeBackend::DEFAULT_ROOT,
            flags: None,
        });
        for (family, container) in [
            (Family::Dpni, child),
            (Family::Dpbp, FakeBackend::DEFAULT_ROOT),
        ] {
            wire.actuate(&Primitive::Create {
                family,
                container,
                flags: None,
                shape: None,
            });
        }
        assert_eq!(
            rows(&journal),
            vec![
                ActuationRecord::DprcCreated {
                    dprc: DprcId::new(4)
                },
                ActuationRecord::DpniCreated {
                    dpni: DpniId::new(5),
                    container: Some(child),
                },
                ActuationRecord::PoolObjectCreated {
                    object: ObjectRef::new(Family::Dpbp, 6),
                    container: None,
                },
            ],
        );
        assert!(journal.borrow().entries().all(|e| e.attempts.len() == 1));
    }

    // Spec "A verb whose first act fails leaves no journal row": a refused and a
    // transport-failed primitive both append nothing.
    #[test]
    fn a_failed_primitive_leaves_no_row() {
        let create = Primitive::CreateContainer {
            parent: FakeBackend::DEFAULT_ROOT,
            flags: None,
        };
        let journal = handle();
        let refusing = Recording::new(
            Wire::new(crate::contract::fake::FakeWire::refusing(0x6)),
            Rc::clone(&journal),
        );
        refusing.actuate(&create);
        let mut down = Wire::new(crate::contract::fake::FakeWire::new(4));
        down.down = true;
        Recording::new(down, Rc::clone(&journal)).actuate(&create);
        assert_eq!(rows(&journal), Vec::new());
    }

    // Connects map as their twins do; a demux edge and every teardown or placement
    // primitive journal nothing.
    #[test]
    fn wire_connects_journal_by_twin_and_teardown_journals_nothing() {
        let journal = handle();
        let wire = Recording::new(
            Wire::new(crate::contract::fake::FakeWire::new(4)),
            Rc::clone(&journal),
        );
        let anc = DprcId::new(2);
        let connect = |a, b| Primitive::Connect {
            ancestor: anc,
            a,
            b,
        };
        for step in [
            connect(end(Family::Dpmac, 3, None), end(Family::Dpni, 1, None)),
            connect(end(Family::Dpni, 1, None), end(Family::Dpsw, 0, Some(2))),
            connect(end(Family::Dpdmux, 0, Some(1)), end(Family::Dpni, 1, None)),
            Primitive::Destroy {
                object: ObjectRef::new(Family::Dpni, 1),
            },
            Primitive::SetPlugged {
                container: anc,
                object: ObjectRef::new(Family::Dpni, 1),
                plugged: true,
            },
            Primitive::Rescan,
        ] {
            wire.actuate(&step);
        }
        assert_eq!(
            rows(&journal),
            vec![
                ActuationRecord::Connected {
                    ancestor: anc,
                    dpni: DpniId::new(1),
                    peer: ObjectRef::new(Family::Dpmac, 3),
                },
                ActuationRecord::SwitchPortConnected {
                    ancestor: anc,
                    dpsw: ObjectRef::new(Family::Dpsw, 0),
                    ifx: 2,
                    peer: ObjectRef::new(Family::Dpni, 1),
                },
            ],
        );
    }
}
