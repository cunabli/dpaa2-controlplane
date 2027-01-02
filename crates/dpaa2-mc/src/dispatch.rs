//! Verb-owner dispatch between the restool and portal backends. Each [`McControl`] method
//! routes by the ledger family that owns its verb, through a per-family backend projection;
//! one global lever forces every method back to restool (mc-portal-backend design D5).

use std::cell::RefCell;
use std::collections::BTreeMap;

use dpaa2_api::contract::{
    Actuated, Applied, CreateShape, DpdmuxDetail, DpdmuxIfDetail, DpseciDetail, DpswDetail,
    DpswIfDetail, DpswIfFace, McControl, McFirmwareVersion, Primitive, Probe, Readback,
    WireControl, WireRead,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::Inventory;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, MacAddr, ObjectRef, ObservedTopology};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdmux::DpdmuxCfg;
use dpaa2_api::families::dpio::{DpioCfg, Priorities};
use dpaa2_api::families::dpmac::DpmacObservation;
use dpaa2_api::families::dpni::{DpniCfg, LinkState};
use dpaa2_api::families::dprc;
use dpaa2_api::families::dpseci::DpseciCfg;
use dpaa2_api::families::dpsw::{CounterReadout, DpswCfg};
use dpaa2_api::families::pool_lifecycle::ObservedPoolObject;
use dpaa2_api::families::verbs::{self, LegacyDpbpCreate};
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_trace::{Attempt, Capture, CaptureSource};

/// The backend a ledger family rides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// The restool shim.
    Restool,
    /// The in-process MC portal.
    Portal,
}

/// The ledger projected per family, transcribed from the exported ledger and re-derived
/// against it by a `cfg(test)` check (mc-portal-backend design D5).
pub const LEDGER_PROJECTION: [(Family, Backend); 16] = [
    (Family::Dprc, Backend::Portal),
    (Family::Dpni, Backend::Portal),
    (Family::Dpmac, Backend::Portal),
    (Family::Dpbp, Backend::Portal),
    (Family::Dpio, Backend::Portal),
    (Family::Dpcon, Backend::Portal),
    (Family::Dpmcp, Backend::Portal),
    (Family::Dpseci, Backend::Portal),
    (Family::Dpsw, Backend::Portal),
    (Family::Dpdmux, Backend::Portal),
    (Family::Dpaiop, Backend::Portal),
    (Family::Dpci, Backend::Portal),
    (Family::Dpdcei, Backend::Portal),
    (Family::Dpdmai, Backend::Portal),
    (Family::Dprtc, Backend::Portal),
    (Family::Dpdbg, Backend::Portal),
];

/// A dprc leg that follows a composed create (portal-carried-surface design D4). Each
/// family's composite lists them in restool's own order: a dpni labels then plugs, a pool
/// object plugs then labels, a switch or demux only labels.
#[derive(Debug, Clone, Copy)]
enum After {
    /// Stamp the create-time label.
    Label,
    /// Plug the object in its container.
    Plug,
}

/// A [`McControl`] that routes each method to the restool or the portal backend.
#[derive(Debug)]
pub struct DispatchMc<R, P> {
    restool: R,
    portal: P,
    projection: BTreeMap<Family, Backend>,
    root: DprcId,
    force_restool: bool,
    /// Earlier legs' attempts: each portal leg drains its backend's log at entry, so the
    /// dispatch gathers every leg's frames before the next leg runs (ADR-0027;
    /// portal-carried-surface design D4).
    gathered: RefCell<Vec<Attempt>>,
}

impl<R, P> DispatchMc<R, P> {
    /// Routes by [`LEDGER_PROJECTION`]; `force_restool` sends every method to restool. A
    /// composite with no container named composes in `root`, the backends' own container.
    pub fn new(restool: R, portal: P, root: DprcId, force_restool: bool) -> Self {
        Self::with_projection(restool, portal, root, &LEDGER_PROJECTION, force_restool)
    }

    /// Routes by `projection` instead of the ledger: the harness's forcing lever, a whole
    /// run onto one backend or the ledger with one family flipped
    /// (mc-portal-backend design D8, D16). A family `projection` omits rides restool.
    pub fn with_projection(
        restool: R,
        portal: P,
        root: DprcId,
        projection: &[(Family, Backend)],
        force_restool: bool,
    ) -> Self {
        Self {
            restool,
            portal,
            projection: projection.iter().copied().collect(),
            root,
            force_restool,
            gathered: RefCell::default(),
        }
    }

    /// Borrows the portal backend, for tests that inspect what it sent.
    pub fn portal(&self) -> &P {
        &self.portal
    }

    /// Whether `family`'s verbs ride the portal.
    fn on_portal(&self, family: Family) -> bool {
        !self.force_restool && self.projection.get(&family) == Some(&Backend::Portal)
    }
}

impl<
    R: McControl + WireControl + WireRead + CaptureSource,
    P: McControl + WireControl + WireRead + CaptureSource,
> DispatchMc<R, P>
{
    /// The backend that carries `family`'s verbs; a family the projection omits rides restool.
    fn owner(&self, family: Family) -> &dyn McControl {
        if self.on_portal(family) {
            &self.portal
        } else {
            &self.restool
        }
    }

    /// One leg of a dispatch-altitude composite, on the backend `family` rides.
    fn leg(&self, family: Family, step: &Primitive) -> Result<Applied, Error> {
        let (actuated, attempts) = if self.on_portal(family) {
            (self.portal.actuate(step), self.portal.drain_attempts())
        } else {
            (self.restool.actuate(step), self.restool.drain_attempts())
        };
        // Gathered before the outcome, so a refused leg keeps its frames too.
        self.gathered.borrow_mut().extend(attempts);
        actuated.outcome.and_then(|outcome| outcome)
    }

    /// One read leg of a dispatch-composed observe, on the backend its family rides.
    fn read(&self, probe: &Probe) -> Result<Readback, Error> {
        if self.on_portal(probe.family()) {
            self.portal.read(probe)
        } else {
            self.restool.read(probe)
        }
    }

    /// A shaped create composed from routed legs: the create on its family's backend, then
    /// the dprc legs `after` names, in restool's order for that family
    /// (portal-carried-surface design D4; rulings R1 on bead dpaa2-controlplane-teb.8 and the
    /// slices on beads dpaa2-controlplane-teb.9 to teb.11).
    fn composed_create(
        &self,
        container: DprcId,
        shape: CreateShape,
        label: &ConstructName,
        after: &[After],
    ) -> Result<ObjectRef, Error> {
        // A refused composite journals nothing, so its gathered frames are stale here, as a
        // portal primitive discards its stale log at entry.
        self.gathered.take();
        let family = shape.family();
        let create = Primitive::Create {
            family,
            container,
            flags: None,
            shape: Some(shape),
        };
        let Applied::Created(object) = self.leg(family, &create)? else {
            return Err(Error::Backend(format!(
                "the {} create named no object",
                family.as_str()
            )));
        };
        for leg in after {
            let step = match leg {
                After::Label => Primitive::SetLabel {
                    container,
                    object,
                    label: label.clone(),
                },
                After::Plug => Primitive::SetPlugged {
                    container,
                    object,
                    plugged: true,
                },
            };
            self.leg(Family::Dprc, &step)?;
        }
        Ok(object)
    }
}

/// Each primitive routes by the family that owns its verb, as the intent verbs do: a child
/// create or destroy credits its target family, a MAC write rides dpni, and wiring and
/// plugging ride dprc (mc-portal-backend design D4, D16). The rescan is a kernel bus write,
/// no MC frame, so it rides a fixed path outside the ledger
/// (portal-carried-surface design D6; ruling R-3.7-2) and lands on the portal leg's hal bus
/// write; no production path spawns restool for it (tier-c-families mc-backend spec, "The
/// bus rescan is a kernel bus write").
impl<R: WireControl, P: WireControl> WireControl for DispatchMc<R, P> {
    fn actuate(&self, step: &Primitive) -> Actuated {
        let Some(family) = owner_of(step) else {
            return self.portal.actuate(step);
        };
        if self.on_portal(family) {
            self.portal.actuate(step)
        } else {
            self.restool.actuate(step)
        }
    }
}

/// The family whose verb `step` belongs to; `None` for the rescan, which rides no family.
fn owner_of(step: &Primitive) -> Option<Family> {
    Some(match step {
        Primitive::Rescan => return None,
        Primitive::Create { family, .. } => *family,
        Primitive::Destroy { object } => object.family(),
        Primitive::SetMac { .. } => Family::Dpni,
        Primitive::CreateContainer { .. }
        | Primitive::Assign { .. }
        | Primitive::Unassign { .. }
        | Primitive::SetPlugged { .. }
        | Primitive::Connect { .. }
        | Primitive::Disconnect { .. }
        | Primitive::SetLocked { .. }
        | Primitive::SetLabel { .. } => Family::Dprc,
    })
}

/// Each probe routes to the backend that owns its family, as the verbs do.
impl<R: WireRead, P: WireRead> WireRead for DispatchMc<R, P> {
    fn read(&self, probe: &Probe) -> Result<Readback, Error> {
        if self.on_portal(probe.family()) {
            self.portal.read(probe)
        } else {
            self.restool.read(probe)
        }
    }
}

/// Drains the gathered composite legs, then the restool leg, then the portal leg. The portal
/// leg carries the frames (ADR-0027); restool's drain is empty today (mc-portal-backend task
/// 5.5).
impl<R: CaptureSource, P: CaptureSource> CaptureSource for DispatchMc<R, P> {
    fn drain_captures(&self) -> Vec<Capture> {
        let gathered = self.gathered.take();
        let mut captures: Vec<Capture> = gathered.iter().filter_map(Attempt::capture).collect();
        captures.extend(self.restool.drain_captures());
        captures.extend(self.portal.drain_captures());
        captures
    }

    fn drain_attempts(&self) -> Vec<Attempt> {
        let mut attempts = self.gathered.take();
        attempts.extend(self.restool.drain_attempts());
        attempts.extend(self.portal.drain_attempts());
        attempts
    }
}

// Child create/destroy credit the target family; wiring and census verbs ride dprc (mc-portal-backend design D4).
impl<
    R: McControl + WireControl + WireRead + CaptureSource,
    P: McControl + WireControl + WireRead + CaptureSource,
> McControl for DispatchMc<R, P>
{
    fn root(&self) -> DprcId {
        self.root
    }

    fn observe(&self) -> Result<ObservedTopology, Error> {
        self.owner(Family::Dprc).observe()
    }

    fn read_inventory(&self) -> Result<Inventory, Error> {
        self.owner(Family::Dprc).read_inventory()
    }

    /// The portal's open already read the version; restool would spawn for it.
    fn firmware_version(&self) -> Result<McFirmwareVersion, Error> {
        self.portal.firmware_version()
    }

    fn observe_dpmac(&self, dpmac: DpmacId) -> Result<DpmacObservation, Error> {
        self.owner(Family::Dpmac).observe_dpmac(dpmac)
    }

    fn observe_dpseci(&self, container: DprcId, dpseci: ObjectRef) -> Result<DpseciDetail, Error> {
        self.owner(Family::Dpseci).observe_dpseci(container, dpseci)
    }

    // Both dpni creates ride the dispatch altitude, as `dpio_create` does; with every leg on
    // restool, restool's own composite runs whole (portal-carried-surface design D4).
    fn create_dpni(&self, label: &ConstructName, cfg: &DpniCfg) -> Result<DpniId, Error> {
        if !self.on_portal(Family::Dpni) && !self.on_portal(Family::Dprc) {
            return self.restool.create_dpni(label, cfg);
        }
        let shape = CreateShape::Dpni(cfg.clone());
        let object = self.composed_create(self.root, shape, label, &[After::Label])?;
        Ok(DpniId::new(object.ordinal()))
    }

    fn create_dpni_in(
        &self,
        container: DprcId,
        cfg: &DpniCfg,
        label: &ConstructName,
    ) -> Result<DpniId, Error> {
        if !self.on_portal(Family::Dpni) && !self.on_portal(Family::Dprc) {
            return self.restool.create_dpni_in(container, cfg, label);
        }
        let shape = CreateShape::Dpni(cfg.clone());
        let object = self.composed_create(container, shape, label, &[After::Label, After::Plug])?;
        Ok(DpniId::new(object.ordinal()))
    }

    fn connect(&self, dpni: DpniId, dpmac: DpmacId) -> Result<(), Error> {
        self.owner(Family::Dprc).connect(dpni, dpmac)
    }

    fn dprc_connect(&self, ancestor: DprcId, dpni: DpniId, peer: ObjectRef) -> Result<(), Error> {
        self.owner(Family::Dprc).dprc_connect(ancestor, dpni, peer)
    }

    fn dprc_get_connection(&self, dpni: DpniId) -> Result<Option<ObjectRef>, Error> {
        self.owner(Family::Dprc).dprc_get_connection(dpni)
    }

    fn dpni_get_link_state(&self, dpni: DpniId) -> Result<LinkState, Error> {
        self.owner(Family::Dpni).dpni_get_link_state(dpni)
    }

    fn set_mac(&self, dpni: DpniId, mac: MacAddr) -> Result<(), Error> {
        self.owner(Family::Dpni).set_mac(dpni, mac)
    }

    fn set_label(&self, dpni: DpniId, label: &ConstructName) -> Result<(), Error> {
        self.owner(Family::Dprc).set_label(dpni, label)
    }

    fn dprc_disconnect(&self, ancestor: DprcId, dpni: DpniId) -> Result<(), Error> {
        self.owner(Family::Dprc).dprc_disconnect(ancestor, dpni)
    }

    fn destroy(&self, dpni: DpniId) -> Result<(), Error> {
        self.owner(Family::Dpni).destroy(dpni)
    }

    fn observe_containers(&self) -> Result<BTreeMap<DprcId, ObservedContainer>, Error> {
        self.owner(Family::Dprc).observe_containers()
    }

    fn observe_container(&self, id: DprcId) -> Result<Option<ObservedContainer>, Error> {
        self.owner(Family::Dprc).observe_container(id)
    }

    fn dprc_create(
        &self,
        parent: DprcId,
        options: dprc::Options,
        label: &ConstructName,
    ) -> Result<DprcId, Error> {
        self.owner(Family::Dprc).dprc_create(parent, options, label)
    }

    fn dprc_destroy(&self, container: DprcId) -> Result<(), Error> {
        self.owner(Family::Dprc).dprc_destroy(container)
    }

    fn dprc_assign(
        &self,
        container: DprcId,
        object: ObjectRef,
        child: Option<DprcId>,
        plugged: Option<bool>,
    ) -> Result<(), Error> {
        self.owner(Family::Dprc)
            .dprc_assign(container, object, child, plugged)
    }

    fn dprc_unassign(&self, parent: DprcId, child: DprcId, object: ObjectRef) -> Result<(), Error> {
        self.owner(Family::Dprc)
            .dprc_unassign(parent, child, object)
    }

    fn dprc_set_label(&self, container: DprcId, label: &ConstructName) -> Result<(), Error> {
        self.owner(Family::Dprc).dprc_set_label(container, label)
    }

    fn dprc_set_locked(&self, child: DprcId, locked: bool) -> Result<(), Error> {
        self.owner(Family::Dprc).dprc_set_locked(child, locked)
    }

    // Plug then label, restool's pool order (portal-carried-surface design D4; R-3.6-3).
    fn dpbp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        if !self.on_portal(Family::Dpbp) && !self.on_portal(Family::Dprc) {
            return self.restool.dpbp_create(container, label);
        }
        // A refused verb journals nothing, so the frames gathered before it are stale.
        self.gathered.take();
        let verb = LegacyDpbpCreate::new(container.unwrap_or(self.root), label);
        Ok(verbs::issue(verb, |act| {
            let step = act.as_command()?;
            self.leg(owner_of(step).unwrap_or(Family::Dprc), step)
        })?)
    }

    fn dpmcp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        if !self.on_portal(Family::Dpmcp) && !self.on_portal(Family::Dprc) {
            return self.restool.dpmcp_create(container, label);
        }
        let container = container.unwrap_or(self.root);
        self.composed_create(
            container,
            CreateShape::Dpmcp,
            label,
            &[After::Plug, After::Label],
        )
    }

    fn dpcon_create(
        &self,
        container: Option<DprcId>,
        priorities: Priorities,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        if !self.on_portal(Family::Dpcon) && !self.on_portal(Family::Dprc) {
            return self.restool.dpcon_create(container, priorities, label);
        }
        let container = container.unwrap_or(self.root);
        let shape = CreateShape::Dpcon(priorities);
        self.composed_create(container, shape, label, &[After::Plug, After::Label])
    }

    // A cross-family composite rides the dispatch altitude: the create leg on dpio's
    // backend, the label and plug legs on dprc's (portal-carried-surface design D4). With
    // every leg on restool, restool's own composite runs whole.
    fn dpio_create(
        &self,
        container: Option<DprcId>,
        cfg: DpioCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        if !self.on_portal(Family::Dpio) && !self.on_portal(Family::Dprc) {
            return self.restool.dpio_create(container, cfg, label);
        }
        // The create primitive carries no dpio operands: it sends the default shape.
        if cfg != crate::pool::default_dpio_cfg() {
            return Err(Error::NotCarried {
                method: "dpio_create with a non-default cfg",
            });
        }
        let container = container.unwrap_or(self.root);
        self.gathered.take();
        let create = Primitive::Create {
            family: Family::Dpio,
            container,
            flags: None,
            shape: None,
        };
        let Applied::Created(object) = self.leg(Family::Dpio, &create)? else {
            return Err(Error::Backend("the dpio create named no object".to_owned()));
        };
        // Label before plug, so no read-back shows the object unlabelled (ADR-0010 §4): a
        // deliberate divergence from restool's create, plug, label pool order.
        let label = label.clone();
        self.leg(
            Family::Dprc,
            &Primitive::SetLabel {
                container,
                object,
                label,
            },
        )?;
        let plug = Primitive::SetPlugged {
            container,
            object,
            plugged: true,
        };
        self.leg(Family::Dprc, &plug)?;
        Ok(object)
    }

    fn pool_destroy(&self, object: &ObjectRef) -> Result<(), Error> {
        self.owner(object.family()).pool_destroy(object)
    }

    fn create_dpseci_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpseciCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        // Restool's pool order: create, plug, then label (portal-carried-surface design D4).
        if !self.on_portal(Family::Dpseci) && !self.on_portal(Family::Dprc) {
            return self.restool.create_dpseci_in(container, cfg, label);
        }
        let container = container.unwrap_or(self.root);
        let shape = CreateShape::Dpseci(cfg.clone());
        self.composed_create(container, shape, label, &[After::Plug, After::Label])
    }

    fn destroy_dpseci(&self, container: Option<DprcId>, dpseci: &ObjectRef) -> Result<(), Error> {
        self.owner(Family::Dpseci).destroy_dpseci(container, dpseci)
    }

    // On restool, dpsw's one `info` spawn answers whole, interfaces included, whatever dprc
    // rides. On the portal, the attributes come from the portal and each interface's far end
    // and link from the dprc facts on dprc's backend, with nothing else read of the interface
    // (portal-carried-surface design D4).
    fn observe_dpsw(&self, container: DprcId, dpsw: ObjectRef) -> Result<DpswDetail, Error> {
        if !self.on_portal(Family::Dpsw) {
            return self.restool.observe_dpsw(container, dpsw);
        }
        let mut detail = self.portal.observe_dpsw(container, dpsw)?;
        let facts = Probe::DprcFacts {
            object: dpsw,
            interfaces: detail.num_ifs.map_or(0, |n| u32::from(n.get())),
        };
        let Readback::DprcFacts { ports, .. } = self.read(&facts)? else {
            return Err(Error::Backend("a read answered another probe".to_owned()));
        };
        for (k, port) in ports {
            let iface = DpswIfDetail {
                face: port.face,
                link: port.link,
                taildrop: None,
                max_frame_length: None,
                counters: CounterReadout::new(Vec::new()),
            };
            detail.ifaces.insert(k, iface);
        }
        Ok(detail)
    }

    fn create_dpsw_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpswCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        // Create and label, no plug (portal-carried-surface design D4).
        if !self.on_portal(Family::Dpsw) && !self.on_portal(Family::Dprc) {
            return self.restool.create_dpsw_in(container, cfg, label);
        }
        let container = container.unwrap_or(self.root);
        self.composed_create(
            container,
            CreateShape::Dpsw(cfg.clone()),
            label,
            &[After::Label],
        )
    }

    fn destroy_dpsw(&self, container: Option<DprcId>, dpsw: &ObjectRef) -> Result<(), Error> {
        self.owner(Family::Dpsw).destroy_dpsw(container, dpsw)
    }

    fn create_dpdmux_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpdmuxCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        // Create and label, no plug, as `create_dpsw_in` (portal-carried-surface design D4).
        if !self.on_portal(Family::Dpdmux) && !self.on_portal(Family::Dprc) {
            return self.restool.create_dpdmux_in(container, cfg, label);
        }
        let container = container.unwrap_or(self.root);
        self.composed_create(container, CreateShape::Dpdmux(*cfg), label, &[After::Label])
    }

    fn destroy_dpdmux(&self, container: Option<DprcId>, dpdmux: &ObjectRef) -> Result<(), Error> {
        self.owner(Family::Dpdmux).destroy_dpdmux(container, dpdmux)
    }

    // The first dispatch-composed read: the attributes on dpdmux's backend, the plugged bit
    // and each interface's far end on dprc's, then each interface's own readout on dpdmux's,
    // which skips an unconnected uplink as restool does. With every leg on restool, restool's
    // one spawn runs whole (portal-carried-surface design D4).
    fn observe_dpdmux(&self, container: DprcId, dpdmux: ObjectRef) -> Result<DpdmuxDetail, Error> {
        if !self.on_portal(Family::Dpdmux) && !self.on_portal(Family::Dprc) {
            return self.restool.observe_dpdmux(container, dpdmux);
        }
        let unexpected = || Error::Backend("a read answered another probe".to_owned());
        let Readback::DpdmuxAttributes(mut detail) =
            self.read(&Probe::DpdmuxAttributes { dpdmux })?
        else {
            return Err(unexpected());
        };
        let interfaces = detail.num_ifs.map_or(0, |n| n + 1);
        let facts = Probe::DprcFacts {
            object: dpdmux,
            interfaces,
        };
        let Readback::DprcFacts { plugged, ports } = self.read(&facts)? else {
            return Err(unexpected());
        };
        let skip_uplink = ports.get(&0).map(|p| &p.face) == Some(&DpswIfFace::Disconnected);
        let own = Probe::DpdmuxPorts {
            dpdmux,
            interfaces,
            skip_uplink,
        };
        let Readback::DpdmuxPorts(mut readouts) = self.read(&own)? else {
            return Err(unexpected());
        };
        detail.plugged = plugged;
        for (k, port) in ports {
            let readout = readouts.remove(&k).ok_or_else(unexpected)?;
            let iface = DpdmuxIfDetail {
                face: port.face,
                link: port.link,
                max_frame_length: readout.max_frame_length,
                counters: readout.counters,
            };
            detail.ifaces.insert(k, iface);
        }
        Ok(detail)
    }

    fn connect_switch_port(
        &self,
        ancestor: DprcId,
        dpsw: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.owner(Family::Dprc)
            .connect_switch_port(ancestor, dpsw, ifx, peer)
    }

    fn connect_demux_port(
        &self,
        ancestor: DprcId,
        dpdmux: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.owner(Family::Dprc)
            .connect_demux_port(ancestor, dpdmux, ifx, peer)
    }

    fn observe_pool(
        &self,
        container: Option<DprcId>,
        family: Family,
    ) -> Result<Vec<ObservedPoolObject>, Error> {
        self.owner(Family::Dprc).observe_pool(container, family)
    }

    fn observe_objects(&self, container: Option<DprcId>) -> Result<Vec<ObservedPoolObject>, Error> {
        self.owner(Family::Dprc).observe_objects(container)
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use std::cell::RefCell;
    use std::collections::BTreeSet;
    use std::rc::Rc;

    use dpaa2_api::core::family::ALL_FAMILIES;
    use dpaa2_api::families::dpdmux::KERNEL_CFG;
    use dpaa2_api::families::dpseci::OptionMask;
    use dpaa2_api::intent::compiled::Attributes;
    use dpaa2_trace::{CaptureLog, Provenance};

    use super::*;

    const SILICON_JSON: &str = include_str!("../../../data/dpaa2/lx2160a/gen/lx2160a.json");

    /// Every exported ledger row as `(family, backend)`.
    fn ledger() -> Vec<(String, String)> {
        let ir: serde_json::Value = serde_json::from_str(SILICON_JSON).unwrap();
        ir["ledger"]
            .as_object()
            .expect("the IR exports a ledger")
            .values()
            .map(|row| {
                let id = row["id"].as_str().unwrap();
                let family = id.split_once('.').map_or(id, |(family, _)| family);
                (
                    family.to_owned(),
                    row["backend"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    fn name(backend: Backend) -> &'static str {
        match backend {
            Backend::Restool => "restool",
            Backend::Portal => "portal",
        }
    }

    /// Where `projection` disagrees with `rows`: a family whose rows are not all its backend
    /// (a mixed family included), or a routed row of a family the projection omits.
    fn projection_drift(
        projection: &[(Family, Backend)],
        rows: &[(String, String)],
    ) -> Vec<String> {
        let mut red = Vec::new();
        for &(family, backend) in projection {
            let seen: BTreeSet<&str> = rows
                .iter()
                // An unreachable row is a disposition, not a route (ADR-0026).
                .filter(|(f, b)| f == family.as_str() && b != "unreachable")
                .map(|(_, b)| b.as_str())
                .collect();
            if seen != BTreeSet::from([name(backend)]) {
                red.push(format!(
                    "{family}: projected {}, ledger {seen:?}",
                    name(backend)
                ));
            }
        }
        let unprojected: BTreeSet<&str> = rows
            .iter()
            // dpmng rides the fixed startup assertion (ADR-0004 §4); all-unreachable is a disposition, not a route (ADR-0026).
            // dpmng has no projection entry to drift against; the hal zero-restool ledger gate catches a flip-back.
            .filter(|(f, b)| {
                b != "unreachable"
                    && f != "dpmng"
                    && !projection.iter().any(|(p, _)| p.as_str() == f)
            })
            .map(|(f, _)| f.as_str())
            .collect();
        for family in unprojected {
            red.push(format!("{family}: in the ledger, not projected"));
        }
        red
    }

    #[test]
    fn the_projection_matches_the_exported_ledger() {
        let red = projection_drift(&LEDGER_PROJECTION, &ledger());
        assert!(red.is_empty(), "projection drift: {red:#?}");
    }

    #[test]
    fn a_mixed_family_and_an_unprojected_flip_trip_the_drift_check() {
        let rows = [
            ("dpni".to_owned(), "portal".to_owned()),
            ("dpni".to_owned(), "restool".to_owned()),
            ("dpci".to_owned(), "portal".to_owned()),
            ("dpmng".to_owned(), "portal".to_owned()),
        ];
        let red = projection_drift(&[(Family::Dpni, Backend::Portal)], &rows);
        assert_eq!(red.len(), 2, "{red:#?}");
        assert!(
            red.iter().all(|line| !line.starts_with("dpmng")),
            "{red:#?}"
        );
    }

    #[test]
    fn an_unreachable_row_leaves_its_portal_family_unmixed() {
        let rows = [
            ("dpni".to_owned(), "portal".to_owned()),
            ("dpni".to_owned(), "unreachable".to_owned()),
        ];
        let red = projection_drift(&[(Family::Dpni, Backend::Portal)], &rows);
        assert!(red.is_empty(), "{red:#?}");
    }

    #[test]
    fn an_unprojected_all_unreachable_family_is_not_drift() {
        let rows = [("dprtc".to_owned(), "unreachable".to_owned())];
        let red = projection_drift(&[], &rows);
        assert!(red.is_empty(), "{red:#?}");
    }

    /// Every call a [`Tag`] took, in order: its carrier and, for a primitive leg, the
    /// family this test maps the leg to.
    type Log = Rc<RefCell<Vec<(&'static str, Option<Family>)>>>;

    /// A backend whose every method fails with its tag, so a call names who carried it. A
    /// primitive succeeds instead, so a composite runs every leg; each call is logged.
    struct Tag(&'static str, Log, RefCell<Vec<Capture>>);

    impl Tag {
        fn hit<T>(&self) -> Result<T, Error> {
            self.1.borrow_mut().push((self.0, None));
            Err(Error::Backend(self.0.to_owned()))
        }
    }

    impl McControl for Tag {
        fn root(&self) -> DprcId {
            dpaa2_api::contract::fake::FakeBackend::DEFAULT_ROOT
        }
        fn observe(&self) -> Result<ObservedTopology, Error> {
            self.hit()
        }
        fn read_inventory(&self) -> Result<Inventory, Error> {
            self.hit()
        }
        fn firmware_version(&self) -> Result<McFirmwareVersion, Error> {
            self.hit()
        }
        fn observe_dpmac(&self, _: DpmacId) -> Result<DpmacObservation, Error> {
            self.hit()
        }
        fn observe_dpseci(&self, _: DprcId, _: ObjectRef) -> Result<DpseciDetail, Error> {
            self.hit()
        }
        fn create_dpni(&self, _: &ConstructName, _: &DpniCfg) -> Result<DpniId, Error> {
            self.hit()
        }
        fn create_dpni_in(
            &self,
            _: DprcId,
            _: &DpniCfg,
            _: &ConstructName,
        ) -> Result<DpniId, Error> {
            self.hit()
        }
        fn connect(&self, _: DpniId, _: DpmacId) -> Result<(), Error> {
            self.hit()
        }
        fn dprc_connect(&self, _: DprcId, _: DpniId, _: ObjectRef) -> Result<(), Error> {
            self.hit()
        }
        fn dprc_get_connection(&self, _: DpniId) -> Result<Option<ObjectRef>, Error> {
            self.hit()
        }
        fn dpni_get_link_state(&self, _: DpniId) -> Result<LinkState, Error> {
            self.hit()
        }
        fn set_mac(&self, _: DpniId, _: MacAddr) -> Result<(), Error> {
            self.hit()
        }
        fn set_label(&self, _: DpniId, _: &ConstructName) -> Result<(), Error> {
            self.hit()
        }
        fn dprc_disconnect(&self, _: DprcId, _: DpniId) -> Result<(), Error> {
            self.hit()
        }
        fn destroy(&self, _: DpniId) -> Result<(), Error> {
            self.hit()
        }
        fn observe_containers(&self) -> Result<BTreeMap<DprcId, ObservedContainer>, Error> {
            self.hit()
        }
        fn observe_container(&self, _: DprcId) -> Result<Option<ObservedContainer>, Error> {
            self.hit()
        }
        fn dprc_create(
            &self,
            _: DprcId,
            _: dprc::Options,
            _: &ConstructName,
        ) -> Result<DprcId, Error> {
            self.hit()
        }
        fn dprc_destroy(&self, _: DprcId) -> Result<(), Error> {
            self.hit()
        }
        fn dprc_assign(
            &self,
            _: DprcId,
            _: ObjectRef,
            _: Option<DprcId>,
            _: Option<bool>,
        ) -> Result<(), Error> {
            self.hit()
        }
        fn dprc_unassign(&self, _: DprcId, _: DprcId, _: ObjectRef) -> Result<(), Error> {
            self.hit()
        }
        fn dprc_set_label(&self, _: DprcId, _: &ConstructName) -> Result<(), Error> {
            self.hit()
        }
        fn dprc_set_locked(&self, _: DprcId, _: bool) -> Result<(), Error> {
            self.hit()
        }
        fn dpbp_create(&self, _: Option<DprcId>, _: &ConstructName) -> Result<ObjectRef, Error> {
            self.hit()
        }
        fn dpmcp_create(&self, _: Option<DprcId>, _: &ConstructName) -> Result<ObjectRef, Error> {
            self.hit()
        }
        fn dpcon_create(
            &self,
            _: Option<DprcId>,
            _: Priorities,
            _: &ConstructName,
        ) -> Result<ObjectRef, Error> {
            self.hit()
        }
        fn dpio_create(
            &self,
            _: Option<DprcId>,
            _: DpioCfg,
            _: &ConstructName,
        ) -> Result<ObjectRef, Error> {
            self.hit()
        }
        fn pool_destroy(&self, _: &ObjectRef) -> Result<(), Error> {
            self.hit()
        }
        fn create_dpseci_in(
            &self,
            _: Option<DprcId>,
            _: &DpseciCfg,
            _: &ConstructName,
        ) -> Result<ObjectRef, Error> {
            self.hit()
        }
        fn destroy_dpseci(&self, _: Option<DprcId>, _: &ObjectRef) -> Result<(), Error> {
            self.hit()
        }
        fn observe_dpsw(&self, _: DprcId, _: ObjectRef) -> Result<DpswDetail, Error> {
            self.hit()
        }
        fn create_dpsw_in(
            &self,
            _: Option<DprcId>,
            _: &DpswCfg,
            _: &ConstructName,
        ) -> Result<ObjectRef, Error> {
            self.hit()
        }
        fn destroy_dpsw(&self, _: Option<DprcId>, _: &ObjectRef) -> Result<(), Error> {
            self.hit()
        }
        fn create_dpdmux_in(
            &self,
            _: Option<DprcId>,
            _: &DpdmuxCfg,
            _: &ConstructName,
        ) -> Result<ObjectRef, Error> {
            self.hit()
        }
        fn destroy_dpdmux(&self, _: Option<DprcId>, _: &ObjectRef) -> Result<(), Error> {
            self.hit()
        }
        fn observe_dpdmux(&self, _: DprcId, _: ObjectRef) -> Result<DpdmuxDetail, Error> {
            self.hit()
        }
        fn connect_switch_port(
            &self,
            _: DprcId,
            _: ObjectRef,
            _: u32,
            _: ObjectRef,
        ) -> Result<(), Error> {
            self.hit()
        }
        fn connect_demux_port(
            &self,
            _: DprcId,
            _: ObjectRef,
            _: u32,
            _: ObjectRef,
        ) -> Result<(), Error> {
            self.hit()
        }
        fn observe_pool(
            &self,
            _: Option<DprcId>,
            _: Family,
        ) -> Result<Vec<ObservedPoolObject>, Error> {
            self.hit()
        }
        fn observe_objects(&self, _: Option<DprcId>) -> Result<Vec<ObservedPoolObject>, Error> {
            self.hit()
        }
    }

    impl WireControl for Tag {
        fn actuate(&self, step: &Primitive) -> Actuated {
            // The leg's family, stated here rather than taken from the dispatch.
            let (family, applied) = match step {
                Primitive::Create { family, .. } => {
                    (*family, Applied::Created(ObjectRef::new(*family, 7)))
                }
                Primitive::Destroy { object } => (object.family(), Applied::Done),
                Primitive::SetMac { .. } => (Family::Dpni, Applied::Done),
                _ => (Family::Dprc, Applied::Done),
            };
            self.1.borrow_mut().push((self.0, Some(family)));
            let verb = match step {
                Primitive::Create { .. } => "create",
                Primitive::SetLabel { .. } => "set_label",
                Primitive::SetPlugged { .. } => "set_plugged",
                _ => "other",
            };
            // One capture per primitive, the stale log discarded at entry as the portal does.
            let mut log = CaptureLog::new(Provenance::ObservedFake);
            log.append([0; 64], [0; 64], self.0, verb);
            self.2.replace(log.drain());
            Actuated {
                outcome: Ok(Ok(applied)),
                evidence: Vec::new(),
            }
        }
    }

    impl WireRead for Tag {
        fn read(&self, probe: &Probe) -> Result<Readback, Error> {
            // The leg's family, stated here rather than taken from the probe; one interface
            // past the uplink, connected, so every leg runs.
            let family = match probe {
                Probe::DpdmuxAttributes { .. } | Probe::DpdmuxPorts { .. } => Family::Dpdmux,
                Probe::DprcFacts { .. } => Family::Dprc,
                Probe::DpciAttributes { .. }
                | Probe::DpciPeer { .. }
                | Probe::DpciLinkState { .. } => Family::Dpci,
                Probe::DpdceiAttributes { .. } => Family::Dpdcei,
                Probe::DpdmaiAttributes { .. } => Family::Dpdmai,
                Probe::DprtcAttributes { .. } => Family::Dprtc,
            };
            self.1.borrow_mut().push((self.0, Some(family)));
            Ok(match probe {
                Probe::DpdmuxAttributes { .. } => Readback::DpdmuxAttributes(DpdmuxDetail {
                    id: None,
                    plugged: None,
                    options: None,
                    method: None,
                    manip: None,
                    num_ifs: Some(1),
                    default_if: None,
                    mem_size: None,
                    max_dmat_entries: None,
                    max_mc_groups: None,
                    max_vlan_ids: None,
                    custom_key_size: None,
                    ifaces: BTreeMap::new(),
                }),
                Probe::DprcFacts { interfaces, .. } => Readback::DprcFacts {
                    plugged: Some(true),
                    ports: (0..*interfaces)
                        .map(|k| {
                            let peer = ObjectRef::new(Family::Dpni, k);
                            let face = dpaa2_api::contract::PortFace {
                                face: DpswIfFace::Connected(peer),
                                link: None,
                            };
                            (k, face)
                        })
                        .collect(),
                },
                Probe::DpdmuxPorts { interfaces, .. } => Readback::DpdmuxPorts(
                    (0..*interfaces)
                        .map(|k| {
                            let readout = dpaa2_api::contract::PortReadout {
                                max_frame_length: None,
                                counters: dpaa2_api::families::dpsw::CounterReadout::new(vec![]),
                            };
                            (k, readout)
                        })
                        .collect(),
                ),
                Probe::DpciAttributes { .. } => {
                    Readback::DpciAttributes(dpaa2_api::families::dpci::DpciAttributes {
                        id: None,
                        num_priorities: None,
                    })
                }
                Probe::DpciPeer { .. } => Readback::DpciPeer(None),
                Probe::DpciLinkState { .. } => Readback::DpciLinkState(None),
                Probe::DpdceiAttributes { .. } => {
                    Readback::DpdceiAttributes(dpaa2_api::families::dpdcei::DpdceiAttributes {
                        id: None,
                        engine: None,
                    })
                }
                Probe::DpdmaiAttributes { .. } => {
                    Readback::DpdmaiAttributes(dpaa2_api::families::dpdmai::DpdmaiAttributes {
                        id: None,
                        num_priorities: None,
                        num_queues: None,
                        options: None,
                    })
                }
                Probe::DprtcAttributes { .. } => {
                    Readback::DprtcAttributes(dpaa2_api::families::dprtc::DprtcAttributes {
                        id: None,
                        version: None,
                    })
                }
            })
        }
    }

    impl CaptureSource for Tag {
        fn drain_captures(&self) -> Vec<Capture> {
            self.2.take()
        }
    }

    fn dispatch(projection: &[(Family, Backend)], force_restool: bool) -> DispatchMc<Tag, Tag> {
        let log = Log::default();
        let (restool, portal) = (
            Tag("restool", Rc::clone(&log), RefCell::default()),
            Tag("portal", log, RefCell::default()),
        );
        DispatchMc::with_projection(
            restool,
            portal,
            FakeBackend::DEFAULT_ROOT,
            projection,
            force_restool,
        )
    }

    // object-mutations task 3.9.1: the dispatch answers the root it was built with.
    #[test]
    fn root_answers_the_container_the_dispatch_was_built_with() {
        let tag = |name| Tag(name, Log::default(), RefCell::default());
        let mc = DispatchMc::new(tag("restool"), tag("portal"), DprcId::new(5), false);
        assert_eq!(mc.root(), DprcId::new(5));
        assert_eq!(dispatch(&LEDGER_PROJECTION, false).root(), DprcId::new(1));
    }

    /// The calls logged since the last drain.
    fn drain(mc: &DispatchMc<Tag, Tag>) -> Vec<(&'static str, Option<Family>)> {
        mc.restool.1.borrow_mut().drain(..).collect()
    }

    fn carrier<T: std::fmt::Debug>(result: Result<T, Error>) -> String {
        match result {
            Err(Error::Backend(tag)) => tag,
            other => panic!("no tag: {other:?}"),
        }
    }

    /// Calls every trait method, `pool_destroy` once per pool family, handing each result to
    /// `each` under its model name.
    fn every_call(mc: &impl McControl, each: &mut dyn FnMut(&str, Option<Error>)) {
        let (rc, ni, mac) = (DprcId::new(1), DpniId::new(1), DpmacId::new(1));
        let label = ConstructName::from("x");
        let obj = ObjectRef::new(Family::Dpbp, 1);
        let dpni_cfg = DpniCfg::defaults();
        let seci = DpseciCfg::new(OptionMask::empty(), 1, vec![1]).unwrap();
        let sw = dpaa2_api::plan::dpsw::cfg_from_attributes(&Attributes::Dpsw {
            num_ifs: 2,
            max_fdbs: 2,
            max_fdb_entries: 1024,
            per_fdb_flooding: true,
            per_fdb_broadcast: true,
            ctrl_if: true,
        })
        .unwrap();
        let dpio_cfg = crate::pool::default_dpio_cfg();
        each("observe", mc.observe().err());
        each("read_inventory", mc.read_inventory().err());
        each("observe_dpmac", mc.observe_dpmac(mac).err());
        each("observe_dpseci", mc.observe_dpseci(rc, obj).err());
        each("create_dpni", mc.create_dpni(&label, &dpni_cfg).err());
        each(
            "create_dpni_in",
            mc.create_dpni_in(rc, &dpni_cfg, &label).err(),
        );
        each("connect", mc.connect(ni, mac).err());
        each("dprc_connect", mc.dprc_connect(rc, ni, obj).err());
        each("dprc_get_connection", mc.dprc_get_connection(ni).err());
        each("dpni_get_link_state", mc.dpni_get_link_state(ni).err());
        each("set_mac", mc.set_mac(ni, MacAddr::new([0; 6])).err());
        each("set_label", mc.set_label(ni, &label).err());
        each("dprc_disconnect", mc.dprc_disconnect(rc, ni).err());
        each("destroy", mc.destroy(ni).err());
        each("observe_containers", mc.observe_containers().err());
        each("observe_container", mc.observe_container(rc).err());
        each(
            "dprc_create",
            mc.dprc_create(rc, dprc::Options::DEFAULT, &label).err(),
        );
        each("dprc_destroy", mc.dprc_destroy(rc).err());
        each(
            "dprc_assign",
            mc.dprc_assign(rc, obj, None, Some(true)).err(),
        );
        each("dprc_unassign", mc.dprc_unassign(rc, rc, obj).err());
        each("dprc_set_label", mc.dprc_set_label(rc, &label).err());
        each("dprc_set_locked", mc.dprc_set_locked(rc, true).err());
        each("dpbp_create", mc.dpbp_create(None, &label).err());
        each("dpmcp_create", mc.dpmcp_create(None, &label).err());
        let prio = Priorities::new(2).unwrap();
        each("dpcon_create", mc.dpcon_create(None, prio, &label).err());
        each("dpio_create", mc.dpio_create(None, dpio_cfg, &label).err());
        each(
            "create_dpseci_in",
            mc.create_dpseci_in(None, &seci, &label).err(),
        );
        each("destroy_dpseci", mc.destroy_dpseci(None, &obj).err());
        each("observe_dpsw", mc.observe_dpsw(rc, obj).err());
        each("create_dpsw_in", mc.create_dpsw_in(None, &sw, &label).err());
        each("destroy_dpsw", mc.destroy_dpsw(None, &obj).err());
        each(
            "create_dpdmux_in",
            mc.create_dpdmux_in(None, &KERNEL_CFG, &label).err(),
        );
        each("destroy_dpdmux", mc.destroy_dpdmux(None, &obj).err());
        each("observe_dpdmux", mc.observe_dpdmux(rc, obj).err());
        each(
            "connect_switch_port",
            mc.connect_switch_port(rc, obj, 1, obj).err(),
        );
        each(
            "connect_demux_port",
            mc.connect_demux_port(rc, obj, 1, obj).err(),
        );
        each("observe_pool", mc.observe_pool(None, Family::Dpbp).err());
        for family in [Family::Dpbp, Family::Dpcon, Family::Dpio, Family::Dpmcp] {
            let method = format!("pool_destroy({})", family.as_str());
            each(&method, mc.pool_destroy(&ObjectRef::new(family, 1)).err());
        }
    }

    /// Every method's error keyed by its model name.
    fn named_errors(mc: &impl McControl) -> BTreeMap<String, Option<Error>> {
        let mut named = BTreeMap::new();
        every_call(mc, &mut |method, error| {
            named.insert(method.to_owned(), error);
        });
        named
    }

    /// Every method's logged calls keyed by its model name: one whole call, or its legs.
    fn named_routes(
        mc: &DispatchMc<Tag, Tag>,
    ) -> BTreeMap<String, Vec<(&'static str, Option<Family>)>> {
        let mut named = BTreeMap::new();
        every_call(mc, &mut |method, _| {
            named.insert(method.to_owned(), drain(mc));
        });
        named
    }

    // With dpni on the portal and dprc on restool, each dpni create rides the portal and
    // its label, then in a child its plug, ride restool; the wiring stays on restool
    // (portal-carried-surface design D4; ruling R1 on bead dpaa2-controlplane-teb.8).
    #[test]
    fn a_migrated_dpni_creates_on_the_portal_while_dprc_labels_plugs_and_wires_on_restool() {
        let mc = dispatch(
            &[
                (Family::Dpni, Backend::Portal),
                (Family::Dprc, Backend::Restool),
            ],
            false,
        );
        let (cfg, label) = (DpniCfg::defaults(), ConstructName::from("x"));
        assert_eq!(mc.create_dpni(&label, &cfg).unwrap(), DpniId::new(7));
        let (create, dprc) = (
            ("portal", Some(Family::Dpni)),
            ("restool", Some(Family::Dprc)),
        );
        assert_eq!(drain(&mc), [create, dprc]);
        let child = DprcId::new(2);
        assert_eq!(
            mc.create_dpni_in(child, &cfg, &label).unwrap(),
            DpniId::new(7)
        );
        assert_eq!(drain(&mc), [create, dprc, dprc]);
        assert_eq!(
            carrier(mc.connect(DpniId::new(1), DpmacId::new(1))),
            "restool"
        );
    }

    // With dpsw on the portal and dprc on restool, the dpsw create rides the portal and its
    // label restool, with no plug (portal-carried-surface design D4; bead
    // dpaa2-controlplane-teb.9).
    #[test]
    fn a_flipped_dpsw_creates_on_the_portal_and_labels_on_restool() {
        let mc = dispatch(&[(Family::Dpsw, Backend::Portal)], false);
        let cfg = dpaa2_api::plan::dpsw::cfg_from_attributes(&Attributes::Dpsw {
            num_ifs: 2,
            max_fdbs: 2,
            max_fdb_entries: 1024,
            per_fdb_flooding: true,
            per_fdb_broadcast: true,
            ctrl_if: true,
        })
        .unwrap();
        let created = mc.create_dpsw_in(None, &cfg, &ConstructName::from("x"));
        assert_eq!(created.unwrap(), ObjectRef::new(Family::Dpsw, 7));
        assert_eq!(
            drain(&mc),
            [
                ("portal", Some(Family::Dpsw)),
                ("restool", Some(Family::Dprc))
            ]
        );
    }

    // With dpdmux on the portal and dprc on restool, the dpdmux create rides the portal and
    // its label restool, with no plug (portal-carried-surface design D4; bead
    // dpaa2-controlplane-teb.10).
    #[test]
    fn a_flipped_dpdmux_creates_on_the_portal_and_labels_on_restool() {
        let mc = dispatch(&[(Family::Dpdmux, Backend::Portal)], false);
        let created = mc.create_dpdmux_in(None, &KERNEL_CFG, &ConstructName::from("x"));
        assert_eq!(created.unwrap(), ObjectRef::new(Family::Dpdmux, 7));
        assert_eq!(
            drain(&mc),
            [
                ("portal", Some(Family::Dpdmux)),
                ("restool", Some(Family::Dprc))
            ]
        );
    }

    // With dpdmux on the portal and dprc on restool, the attribute and port reads ride the
    // portal and the dprc facts restool (portal-carried-surface design D4).
    #[test]
    fn a_flipped_dpdmux_observes_its_own_reads_on_the_portal_and_dprc_facts_on_restool() {
        let mc = dispatch(&[(Family::Dpdmux, Backend::Portal)], false);
        let detail =
            mc.observe_dpdmux(FakeBackend::DEFAULT_ROOT, ObjectRef::new(Family::Dpdmux, 2));
        assert_eq!(detail.unwrap().ifaces.len(), 2);
        assert_eq!(
            drain(&mc),
            [
                ("portal", Some(Family::Dpdmux)),
                ("restool", Some(Family::Dprc)),
                ("portal", Some(Family::Dpdmux)),
            ]
        );
    }

    // With dpsw on the portal and dprc on restool, the attributes ride the portal and each
    // interface's face and link the dprc facts on restool (portal-carried-surface design D4).
    #[test]
    fn a_flipped_dpsw_observes_its_interfaces_from_the_dprc_facts() {
        let cfg = dpaa2_api::plan::dpsw::cfg_from_attributes(&Attributes::Dpsw {
            num_ifs: 2,
            max_fdbs: 2,
            max_fdb_entries: 1024,
            per_fdb_flooding: true,
            per_fdb_broadcast: true,
            ctrl_if: true,
        })
        .unwrap();
        let portal = dpaa2_api::contract::fake::FakeBackend::new();
        let dpsw = portal
            .create_dpsw_in(None, &cfg, &ConstructName::from("x"))
            .unwrap();
        let restool = Tag("restool", Log::default(), RefCell::default());
        let projection = [(Family::Dpsw, Backend::Portal)];
        let mc = DispatchMc::with_projection(
            restool,
            portal,
            FakeBackend::DEFAULT_ROOT,
            &projection,
            false,
        );
        let detail = mc.observe_dpsw(FakeBackend::DEFAULT_ROOT, dpsw).unwrap();
        let faces: Vec<_> = detail.ifaces.values().map(|iface| &iface.face).collect();
        let peer = |k| DpswIfFace::Connected(ObjectRef::new(Family::Dpni, k));
        assert_eq!(faces, [&peer(0), &peer(1)]);
        assert!(detail.ifaces.values().all(|iface| iface.taildrop.is_none()));
        assert_eq!(
            mc.restool.1.borrow_mut().drain(..).collect::<Vec<_>>(),
            [("restool", Some(Family::Dprc))]
        );
    }

    // With dpsw on restool and dprc on the portal, restool's own read answers whole: no
    // interface detail is replaced by the dprc facts (portal-carried-surface design D4).
    #[test]
    fn a_dpsw_on_restool_keeps_its_own_interface_detail_with_dprc_on_the_portal() {
        let cfg = dpaa2_api::plan::dpsw::cfg_from_attributes(&Attributes::Dpsw {
            num_ifs: 2,
            max_fdbs: 2,
            max_fdb_entries: 1024,
            per_fdb_flooding: true,
            per_fdb_broadcast: true,
            ctrl_if: true,
        })
        .unwrap();
        let restool = dpaa2_api::contract::fake::FakeBackend::new();
        let dpsw = restool
            .create_dpsw_in(None, &cfg, &ConstructName::from("x"))
            .unwrap();
        let mut own = restool
            .observe_dpsw(FakeBackend::DEFAULT_ROOT, dpsw)
            .unwrap();
        own.ifaces.get_mut(&0).unwrap().max_frame_length = Some(1536);
        let restool = restool.with_dpsw_detail(dpsw, own.clone());
        let portal = Tag("portal", Log::default(), RefCell::default());
        let projection = [(Family::Dprc, Backend::Portal)];
        let mc = DispatchMc::with_projection(
            restool,
            portal,
            FakeBackend::DEFAULT_ROOT,
            &projection,
            false,
        );
        assert_eq!(
            mc.observe_dpsw(FakeBackend::DEFAULT_ROOT, dpsw).unwrap(),
            own
        );
        assert!(mc.portal().1.borrow().is_empty());
    }

    // A wire read reaches the backend its family rides, and no other.
    #[test]
    fn a_wire_read_reaches_the_backend_that_owns_its_family() {
        let mc = dispatch(&[(Family::Dpci, Backend::Portal)], false);
        let dpci = ObjectRef::new(Family::Dpci, 0);
        let dprtc = ObjectRef::new(Family::Dprtc, 0);
        WireRead::read(&mc, &Probe::DpciPeer { dpci }).unwrap();
        WireRead::read(&mc, &Probe::DprtcAttributes { dprtc }).unwrap();
        assert_eq!(
            drain(&mc),
            [
                ("portal", Some(Family::Dpci)),
                ("restool", Some(Family::Dprtc)),
            ]
        );
    }

    // With dpseci on the portal and dprc on restool, the dpseci create rides the portal, then
    // the plug and the label ride restool in restool's pool order (portal-carried-surface
    // design D4; bead dpaa2-controlplane-teb.11).
    #[test]
    fn a_flipped_dpseci_creates_on_the_portal_and_plugs_then_labels_on_restool() {
        let mc = dispatch(&[(Family::Dpseci, Backend::Portal)], false);
        let cfg = DpseciCfg::new(OptionMask::empty(), 1, vec![1]).unwrap();
        let created = mc.create_dpseci_in(None, &cfg, &ConstructName::from("x"));
        assert_eq!(created.unwrap(), ObjectRef::new(Family::Dpseci, 7));
        assert_eq!(
            drain(&mc),
            [
                ("portal", Some(Family::Dpseci)),
                ("restool", Some(Family::Dprc)),
                ("restool", Some(Family::Dprc)),
            ]
        );
    }

    /// The carrier of one primitive.
    fn wire_carrier(mc: &DispatchMc<Tag, Tag>, step: &Primitive) -> &'static str {
        mc.actuate(step);
        let calls = drain(mc);
        assert_eq!(calls.len(), 1, "{step:?}");
        calls[0].0
    }

    // One family flipped onto the portal: its creates, destroys, and MAC writes ride the
    // portal, and so does every dprc-owned step since the dprc flip; an in-ledger family the
    // projection routes to restool stays there (mc-portal-backend design D8, D16).
    #[test]
    fn primitives_route_by_the_owning_family() {
        // The ledger routes no family to restool any more, so dpaiop stands in for one.
        let flipped = LEDGER_PROJECTION.map(|(family, backend)| {
            (
                family,
                if family == Family::Dpni {
                    Backend::Portal
                } else if family == Family::Dpaiop {
                    Backend::Restool
                } else {
                    backend
                },
            )
        });
        let mc = dispatch(&flipped, false);
        let dpni = ObjectRef::new(Family::Dpni, 1);
        let on_portal = [
            Primitive::Create {
                family: Family::Dpni,
                container: FakeBackend::DEFAULT_ROOT,
                flags: None,
                shape: None,
            },
            Primitive::Destroy { object: dpni },
            Primitive::SetMac {
                dpni: DpniId::new(1),
                mac: MacAddr::new([0; 6]),
            },
            Primitive::SetPlugged {
                container: FakeBackend::DEFAULT_ROOT,
                object: dpni,
                plugged: true,
            },
        ];
        for step in &on_portal {
            assert_eq!(wire_carrier(&mc, step), "portal", "{step:?}");
        }
        let on_restool = [Primitive::Create {
            family: Family::Dpaiop,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: None,
        }];
        for step in &on_restool {
            assert_eq!(wire_carrier(&mc, step), "restool", "{step:?}");
        }
        for step in on_portal.iter().chain(&on_restool) {
            assert_eq!(wire_carrier(&dispatch(&flipped, true), step), "restool");
        }
    }

    #[test]
    fn the_rescan_rides_the_bus_write_outside_the_ledger() {
        let all_restool = LEDGER_PROJECTION.map(|(family, _)| (family, Backend::Restool));
        for force_restool in [false, true] {
            let mc = dispatch(&all_restool, force_restool);
            assert_eq!(wire_carrier(&mc, &Primitive::Rescan), "portal");
        }
    }

    #[test]
    fn the_lever_sends_every_method_to_restool() {
        let all_portal = LEDGER_PROJECTION.map(|(family, _)| (family, Backend::Portal));
        let carriers = |force_restool| -> BTreeSet<&str> {
            let routes = named_routes(&dispatch(&all_portal, force_restool));
            routes
                .values()
                .flatten()
                .map(|(carrier, _)| *carrier)
                .collect()
        };
        assert_eq!(carriers(false), BTreeSet::from(["portal"]));
        assert_eq!(carriers(true), BTreeSet::from(["restool"]));
    }

    /// The backend routing model's frozen D3 walk (portal-carried-surface design D6).
    const ROUTING_ITF: &str =
        include_str!("../../../models/traces/backend_routing/campaignTest.itf.json");

    /// Cross-family composites whose whole routing puts a leg on the portal against restool
    /// rows in some walk state (portal-carried-surface design D4). A slice that moves one to
    /// the dispatch altitude drops it here.
    const PENDING: [&str; 0] = [];

    /// The tier-C families: unpinned and routing no dispatch method, since no intent
    /// derives them (tier-c-families design D8).
    const TIER_C: [Family; 6] = [
        Family::Dpaiop,
        Family::Dpci,
        Family::Dpdcei,
        Family::Dpdmai,
        Family::Dprtc,
        Family::Dpdbg,
    ];

    /// The families whose lone flip moves any call of each method onto the portal, swept
    /// over every family so the unpinned tier-C rows re-derive their empty routing too.
    fn moves() -> BTreeMap<String, BTreeSet<&'static str>> {
        let mut moved: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
        for family in ALL_FAMILIES {
            let routes = named_routes(&dispatch(&[(family, Backend::Portal)], false));
            for (method, calls) in routes {
                let entry = moved.entry(method).or_default();
                if calls.iter().any(|(carrier, _)| *carrier == "portal") {
                    entry.insert(family.as_str());
                }
            }
        }
        moved
    }

    fn strs(value: &serde_json::Value) -> Vec<&str> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect()
    }

    /// The backend each model leg family rides in `calls`: a whole call carries every leg, a
    /// composite's legs each name theirs. A leg of a family the model omits fails.
    fn leg_backends<'a>(
        calls: &[(&'static str, Option<Family>)],
        families: &[&'a str],
        at: &str,
    ) -> BTreeMap<&'a str, &'static str> {
        if let [(carrier, None)] = calls {
            return families.iter().map(|f| (*f, *carrier)).collect();
        }
        for (_, family) in calls {
            let family = family.unwrap_or_else(|| panic!("{at}: a whole call among legs"));
            assert!(
                families.contains(&family.as_str()),
                "{at}: leg {family:?} off the model"
            );
        }
        families
            .iter()
            .map(|f| {
                let carriers: BTreeSet<&str> = calls
                    .iter()
                    .filter(|(_, family)| family.map(Family::as_str) == Some(*f))
                    .map(|(carrier, _)| *carrier)
                    .collect();
                assert_eq!(carriers.len(), 1, "{at}: leg {f} rides {carriers:?}");
                (*f, carriers.into_iter().next().unwrap())
            })
            .collect()
    }

    // Rule 6: each walk state's verdicts are re-derived from its routes, and the routes from
    // the dispatch itself, leg by leg; a single-family composite routes whole to its owner,
    // and only the pinned composites split onto a refused portal
    // (portal-carried-surface design D4, D6).
    #[test]
    fn the_routing_walk_replays_against_the_dispatch() {
        let itf: serde_json::Value = serde_json::from_str(ROUTING_ITF).unwrap();
        let movers = moves();
        let pending: BTreeSet<&str> = PENDING.into_iter().collect();
        let mut split_seen = BTreeSet::new();
        for (i, state) in itf["states"].as_array().unwrap().iter().enumerate() {
            let portal: BTreeSet<&str> = strs(&state["portal"]).into_iter().collect();
            let rides = |f: &str| {
                if portal.contains(f) {
                    Backend::Portal
                } else {
                    Backend::Restool
                }
            };
            let backend = |f: &str| name(rides(f));
            let refused = |f: &str, b: &str| b == "portal" && !portal.contains(f);
            let projection = LEDGER_PROJECTION.map(|(family, _)| (family, rides(family.as_str())));
            let observed = named_routes(&dispatch(&projection, false));
            let routes = state["routes"].as_array().unwrap();
            let methods: BTreeSet<&str> = routes
                .iter()
                .map(|r| r["method"].as_str().unwrap())
                .collect();
            assert_eq!(
                methods,
                observed.keys().map(String::as_str).collect(),
                "state {i}"
            );
            let (mut no_refused, mut never_splits) = (true, true);
            for route in routes {
                let (method, owner) = (
                    route["method"].as_str().unwrap(),
                    route["owner"].as_str().unwrap(),
                );
                let legs: Vec<(&str, &str)> = route["legs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|l| {
                        (
                            l["family"].as_str().unwrap(),
                            l["backend"].as_str().unwrap(),
                        )
                    })
                    .collect();
                let families: Vec<&str> = legs.iter().map(|(f, _)| *f).collect();
                let moved = &movers[method];
                assert!(
                    moved.contains(owner) && moved.iter().all(|f| families.contains(f)),
                    "state {i}: {method} owned by {owner}, moved by {moved:?}"
                );
                let single = legs.iter().all(|(f, _)| *f == owner);
                for &(f, b) in &legs {
                    assert_eq!(b, backend(f), "state {i}: {method} leg {f} off the law");
                    no_refused &= !refused(f, b);
                    never_splits &= !single || b == backend(owner);
                }
                let model_split: Vec<&str> = legs
                    .iter()
                    .filter(|(f, _)| refused(f, backend(owner)))
                    .map(|(f, _)| *f)
                    .collect();
                assert_eq!(
                    strs(&route["split"]),
                    model_split,
                    "state {i}: {method} split"
                );
                let at = format!("state {i}: {method}");
                let rode = leg_backends(&observed[method], &families, &at);
                let split: Vec<&str> = families
                    .iter()
                    .filter(|f| refused(f, rode[*f]))
                    .copied()
                    .collect();
                if single {
                    assert_eq!(rode[owner], backend(owner), "{at} split whole");
                }
                if pending.contains(method) {
                    assert_eq!(split, model_split, "{at}");
                } else {
                    assert!(split.is_empty(), "{at} rides a refused portal");
                }
                if !split.is_empty() {
                    split_seen.insert(method);
                }
            }
            assert_eq!(state["noRefused"].as_bool(), Some(no_refused), "state {i}");
            assert_eq!(
                state["neverSplits"].as_bool(),
                Some(never_splits),
                "state {i}"
            );
        }
        assert_eq!(split_seen, pending, "the pending pin is stale or short");
    }

    // With dpio on the portal and dprc on restool, the create leg rides the portal and the
    // label then the plug ride restool (portal-carried-surface design D4; ADR-0010 §4).
    #[test]
    fn a_flipped_dpio_creates_on_the_portal_and_labels_and_plugs_on_restool() {
        let mc = dispatch(&[(Family::Dpio, Backend::Portal)], false);
        let label = ConstructName::from("x");
        let created = mc.dpio_create(None, crate::pool::default_dpio_cfg(), &label);
        assert_eq!(created.unwrap(), ObjectRef::new(Family::Dpio, 7));
        assert_eq!(
            drain(&mc),
            [
                ("portal", Some(Family::Dpio)),
                ("restool", Some(Family::Dprc)),
                ("restool", Some(Family::Dprc)),
            ]
        );
        let other = DpioCfg {
            mode: dpaa2_api::families::dpio::ChannelMode::NoChannel,
            ..crate::pool::default_dpio_cfg()
        };
        assert!(matches!(
            mc.dpio_create(None, other, &label),
            Err(Error::NotCarried { .. })
        ));
        assert_eq!(drain(&mc), []);
    }

    /// Each family's dispatch-routed methods, transcribed for reading and held to the routing
    /// by a drift check (portal-carried-surface design D1). A dispatch-altitude composite
    /// is routed to every family whose legs it composes.
    const ROUTED: [(Family, &[&str]); 10] = [
        (
            Family::Dprc,
            &[
                "observe",
                "read_inventory",
                "connect",
                "dprc_connect",
                "dprc_get_connection",
                "set_label",
                "dprc_disconnect",
                "observe_containers",
                "observe_container",
                "observe_dpdmux",
                "dprc_create",
                "dprc_destroy",
                "dprc_assign",
                "dprc_unassign",
                "dprc_set_label",
                "dprc_set_locked",
                "create_dpni",
                "create_dpni_in",
                "dpio_create",
                "dpbp_create",
                "dpmcp_create",
                "dpcon_create",
                "create_dpseci_in",
                "create_dpsw_in",
                "create_dpdmux_in",
                "connect_switch_port",
                "connect_demux_port",
                "observe_pool",
            ],
        ),
        (
            Family::Dpni,
            &[
                "create_dpni",
                "create_dpni_in",
                "dpni_get_link_state",
                "set_mac",
                "destroy",
            ],
        ),
        (Family::Dpmac, &["observe_dpmac"]),
        (Family::Dpbp, &["dpbp_create", "pool_destroy(dpbp)"]),
        (Family::Dpio, &["dpio_create", "pool_destroy(dpio)"]),
        (Family::Dpcon, &["dpcon_create", "pool_destroy(dpcon)"]),
        (Family::Dpmcp, &["dpmcp_create", "pool_destroy(dpmcp)"]),
        (
            Family::Dpseci,
            &["observe_dpseci", "create_dpseci_in", "destroy_dpseci"],
        ),
        (
            Family::Dpsw,
            &["observe_dpsw", "create_dpsw_in", "destroy_dpsw"],
        ),
        (
            Family::Dpdmux,
            &["create_dpdmux_in", "destroy_dpdmux", "observe_dpdmux"],
        ),
    ];

    /// Each family's routed methods, re-derived from the dispatch.
    fn routed() -> BTreeMap<&'static str, BTreeSet<String>> {
        let mut routed: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for (method, families) in moves() {
            for family in families {
                routed.entry(family).or_default().insert(method.clone());
            }
        }
        routed
    }

    /// A carrier that times out every frame and counts them; a timeout is never retried.
    struct Inert(usize);

    impl dpaa2_hal::Carrier for Inert {
        fn carry(
            &mut self,
            _: dpaa2_hal::Frame,
        ) -> Result<dpaa2_hal::ResponseFrame, dpaa2_hal::TransportRefusal> {
            self.0 += 1;
            Err(dpaa2_hal::TransportRefusal::TimedOut)
        }
    }

    /// Each family's routed methods the portal carries, as `family: method`, probed through
    /// the dispatch with that family alone on a timing-out portal: a not-carried method
    /// refuses typed before any frame, a carried one sends its first portal frame and fails
    /// on the timeout.
    fn carried(routed: &BTreeMap<&str, BTreeSet<String>>) -> BTreeSet<String> {
        let mut carried = BTreeSet::new();
        for family in ALL_FAMILIES {
            let portal = crate::PortalMc::new(
                Inert(0),
                crate::portal_judgment::HeldCapabilities {
                    effective: dpaa2_hal::Capabilities::NET_ADMIN,
                },
                1,
                dpaa2_hal::FslMcSysfs::new("dprc.1").with_devices_root("/nonexistent"),
                dpaa2_trace::Provenance::ObservedFake,
            );
            let restool = Tag("restool", Log::default(), RefCell::default());
            let projection = [(family, Backend::Portal)];
            let mc = DispatchMc::with_projection(
                restool,
                portal,
                FakeBackend::DEFAULT_ROOT,
                &projection,
                false,
            );
            let errors = named_errors(&mc);
            let mine: Vec<&String> = routed
                .get(family.as_str())
                .into_iter()
                .flatten()
                .filter(|m| !matches!(errors[*m], Some(Error::NotCarried { .. })))
                .collect();
            assert_eq!(
                mc.portal.carrier().0,
                mine.len(),
                "{family:?}: one frame each"
            );
            carried.extend(
                mine.into_iter()
                    .map(|m| format!("{}: {m}", family.as_str())),
            );
        }
        carried
    }

    /// Each portal-flipped family's routed method the portal does not carry, or that is a
    /// composite still pending its dispatch altitude, as `family: method`
    /// (portal-carried-surface design D1, D4). The pending names are the replay-checked
    /// [`PENDING`] pin and the routing is the re-derived one, so no second list is kept
    /// (ruling R4 on bead dpaa2-controlplane-teb.8).
    fn uncarried_flips(
        rows: &[(String, String)],
        routed: &BTreeMap<&str, BTreeSet<String>>,
        carried: &BTreeSet<String>,
    ) -> Vec<String> {
        let flipped: BTreeSet<&str> = rows
            .iter()
            .filter(|(_, backend)| backend == "portal")
            .map(|(family, _)| family.as_str())
            .collect();
        flipped
            .into_iter()
            .flat_map(|family| {
                routed
                    .get(family)
                    .into_iter()
                    .flatten()
                    .filter(move |method| {
                        PENDING.contains(&method.as_str())
                            || !carried.contains(&format!("{family}: {method}"))
                    })
                    .map(move |method| format!("{family}: {method}"))
            })
            .collect()
    }

    /// The campaign families still on restool while `rows` flip dprc, as `family: unflipped`:
    /// dprc's backend-local cross-family reads are safe only with dprc last
    /// (portal-carried-surface design D3, D4; ruling R-3.7-3).
    /// The law binds portal-projected families; a restool-projected one joins it when its row flips.
    fn dprc_flips_early(rows: &[(String, String)]) -> Vec<String> {
        let on_portal = |family: Family| {
            rows.iter()
                .any(|(f, b)| f == family.as_str() && b == "portal")
        };
        if !on_portal(Family::Dprc) {
            return Vec::new();
        }
        LEDGER_PROJECTION
            .iter()
            .filter(|(_, backend)| *backend == Backend::Portal)
            .map(|(family, _)| *family)
            .filter(|family| *family != Family::Dprc && !on_portal(*family))
            .map(|family| format!("{family}: unflipped"))
            .collect()
    }

    // The exported ledger holds the dprc-last order; a dprc row flipped ahead of the other
    // campaign families names each one still on restool, and none once all have flipped.
    #[test]
    fn the_dprc_flip_waits_for_every_other_family() {
        assert_eq!(dprc_flips_early(&ledger()), Vec::<String>::new());
        let row = |family: Family| (family.as_str().to_owned(), "portal".to_owned());
        let early = dprc_flips_early(&[row(Family::Dprc), row(Family::Dpio)]);
        let on_portal = LEDGER_PROJECTION
            .iter()
            .filter(|(_, backend)| *backend == Backend::Portal)
            .count();
        assert_eq!(early.len(), on_portal - 2, "{early:?}");
        assert!(early.contains(&"dpmac: unflipped".to_owned()), "{early:?}");
        assert!(!early.iter().any(|e| e.starts_with("dpio")), "{early:?}");
        let all: Vec<_> = LEDGER_PROJECTION.iter().map(|(f, _)| row(*f)).collect();
        assert_eq!(dprc_flips_early(&all), Vec::<String>::new());
    }

    #[test]
    fn the_routed_transcription_matches_the_dispatch() {
        let transcribed: BTreeMap<&str, BTreeSet<String>> = ROUTED
            .iter()
            .map(|(family, methods)| {
                let methods = methods.iter().map(|m| (*m).to_owned()).collect();
                (family.as_str(), methods)
            })
            .collect();
        assert_eq!(transcribed, routed());
    }

    #[test]
    fn the_probe_names_the_carried_surface() {
        let expected = [
            "dprc: observe",
            "dprc: read_inventory",
            "dprc: observe_containers",
            "dprc: observe_container",
            "dprc: observe_pool",
            "dprc: dprc_get_connection",
            "dprc: connect",
            "dprc: dprc_connect",
            "dprc: connect_switch_port",
            "dprc: connect_demux_port",
            "dprc: dprc_disconnect",
            "dprc: set_label",
            "dprc: dprc_set_label",
            "dprc: dprc_assign",
            "dprc: dprc_unassign",
            "dprc: dprc_set_locked",
            "dprc: dprc_create",
            "dprc: dprc_destroy",
            "dprc: create_dpni",
            "dprc: create_dpni_in",
            "dprc: dpio_create",
            "dpni: create_dpni",
            "dpni: create_dpni_in",
            "dpni: dpni_get_link_state",
            "dpni: set_mac",
            "dpni: destroy",
            "dpmac: observe_dpmac",
            "dprc: create_dpsw_in",
            "dpsw: observe_dpsw",
            "dpsw: create_dpsw_in",
            "dpsw: destroy_dpsw",
            "dprc: create_dpdmux_in",
            "dpdmux: create_dpdmux_in",
            "dpdmux: destroy_dpdmux",
            "dpdmux: observe_dpdmux",
            "dprc: observe_dpdmux",
            "dprc: create_dpseci_in",
            "dpseci: create_dpseci_in",
            "dpseci: destroy_dpseci",
            "dpseci: observe_dpseci",
            "dpio: dpio_create",
            "dpio: pool_destroy(dpio)",
            "dpbp: pool_destroy(dpbp)",
            "dpcon: pool_destroy(dpcon)",
            "dpmcp: pool_destroy(dpmcp)",
            "dprc: dpbp_create",
            "dpbp: dpbp_create",
            "dprc: dpmcp_create",
            "dpmcp: dpmcp_create",
            "dprc: dpcon_create",
            "dpcon: dpcon_create",
        ];
        assert_eq!(carried(&routed()), expected.map(str::to_owned).into());
    }

    // The flip precondition over the exported ledger and over one synthetic portal row per
    // family: the listed families flip clean, every other names what is not. The tier-C
    // families route no method, so their composite lists are empty and flip clean, as
    // flip(Dprc)==[] did (tier-c-families design D8); with nothing counted carried, every
    // family that routes a method refuses.
    #[test]
    fn a_family_with_an_uncarried_routed_method_cannot_flip() {
        let routed = routed();
        let carried = carried(&routed);
        assert_eq!(
            uncarried_flips(&ledger(), &routed, &carried),
            Vec::<String>::new()
        );
        let flip = |family: Family| {
            let row = (family.as_str().to_owned(), "portal".to_owned());
            uncarried_flips(&[row], &routed, &carried)
        };
        let flippable = [
            Family::Dpmac,
            Family::Dpio,
            Family::Dpni,
            Family::Dpbp,
            Family::Dpcon,
            Family::Dpmcp,
            Family::Dprc,
            Family::Dpsw,
            Family::Dpdmux,
            Family::Dpseci,
        ];
        for family in flippable.into_iter().chain(TIER_C) {
            assert_eq!(flip(family), Vec::<String>::new(), "{family:?}");
        }
        for family in ALL_FAMILIES {
            if !flippable.contains(&family) && !TIER_C.contains(&family) {
                assert!(!flip(family).is_empty(), "{family:?} flips uncarried");
            }
        }
        let none = BTreeSet::new();
        for family in ALL_FAMILIES {
            let row = (family.as_str().to_owned(), "portal".to_owned());
            let refused = uncarried_flips(&[row], &routed, &none);
            assert_eq!(
                refused.is_empty(),
                !routed.contains_key(family.as_str()),
                "{family:?}: {refused:?}"
            );
        }
        for family in TIER_C {
            assert!(!routed.contains_key(family.as_str()), "{family:?} routes");
        }
    }

    // A carried method still pending its dispatch altitude refuses the flip too: with the
    // whole routed surface counted carried, each family names exactly its pending
    // composites (ruling R4 on bead dpaa2-controlplane-teb.8).
    #[test]
    fn a_family_owning_a_pending_composite_cannot_flip() {
        let routed = routed();
        let all: BTreeSet<String> = routed
            .iter()
            .flat_map(|(family, methods)| methods.iter().map(move |m| format!("{family}: {m}")))
            .collect();
        let flip = |family: Family| {
            let row = (family.as_str().to_owned(), "portal".to_owned());
            uncarried_flips(&[row], &routed, &all)
        };
        let clean = [
            Family::Dpni,
            Family::Dpio,
            Family::Dpbp,
            Family::Dpcon,
            Family::Dpmcp,
            Family::Dpmac,
            Family::Dpsw,
            Family::Dpdmux,
            Family::Dpseci,
            Family::Dprc,
        ];
        for family in clean.into_iter().chain(TIER_C) {
            assert_eq!(flip(family), Vec::<String>::new(), "{family:?}");
        }
    }

    #[test]
    fn a_rescan_writes_the_bus_and_spawns_no_restool() {
        let root = std::env::temp_dir().join("dpaa2-mc-dispatch-rescan-test");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let portal = crate::PortalMc::new(
            Inert(0),
            crate::portal_judgment::HeldCapabilities {
                effective: dpaa2_hal::Capabilities::NET_ADMIN,
            },
            1,
            dpaa2_hal::FslMcSysfs::new("dprc.1").with_bus_root(&root),
            dpaa2_trace::Provenance::ObservedFake,
        );
        let restool = Tag("restool", Log::default(), RefCell::default());
        let mc = DispatchMc::with_projection(restool, portal, FakeBackend::DEFAULT_ROOT, &[], true);
        let a = mc.actuate(&Primitive::Rescan);
        assert!(
            matches!(a.outcome, Ok(Ok(Applied::Done))),
            "{:?}",
            a.outcome
        );
        assert_eq!(std::fs::read_to_string(root.join("rescan")).unwrap(), "1");
        assert!(mc.restool.1.borrow().is_empty(), "no restool call");
        assert_eq!(mc.portal.carrier().0, 0, "no MC frame");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_drain_carries_the_restool_leg_then_the_portal_leg() {
        let mc = dispatch(&[(Family::Dpbp, Backend::Portal)], false);
        let create = Primitive::Create {
            family: Family::Dpbp,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: None,
        };
        mc.actuate(&create);
        mc.actuate(&Primitive::Create {
            family: Family::Dpci,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: None,
        });
        let families: Vec<_> = mc.drain_captures().iter().map(|c| c.family).collect();
        assert_eq!(families, ["restool", "portal"]);
    }

    // All-portal, a composed create's every leg reaches the drain: each portal leg drains
    // its backend at entry, so the dispatch gathers between legs (ADR-0027; bead
    // dpaa2-controlplane-teb.13).
    #[test]
    fn an_all_portal_composite_drains_every_legs_frames() {
        let all_portal = LEDGER_PROJECTION.map(|(family, _)| (family, Backend::Portal));
        let mc = dispatch(&all_portal, false);
        mc.dpbp_create(None, &ConstructName::from("x")).unwrap();
        let legs: Vec<_> = mc
            .drain_captures()
            .iter()
            .map(|c| (c.family, c.verb))
            .collect();
        assert_eq!(
            legs,
            [
                ("portal", "create"),
                ("portal", "set_plugged"),
                ("portal", "set_label"),
            ]
        );
        assert_eq!(mc.drain_captures(), []);
    }
}
