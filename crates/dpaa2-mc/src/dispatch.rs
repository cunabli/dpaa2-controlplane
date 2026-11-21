//! Verb-owner dispatch between the restool and portal backends. Each [`McControl`] method
//! routes by the ledger family that owns its verb, through a per-family backend projection;
//! one global lever forces every method back to restool (mc-portal-backend design D5).

use std::collections::BTreeMap;

use dpaa2_api::contract::{
    Actuated, DpdmuxDetail, DpseciDetail, DpswDetail, McControl, Primitive, WireControl,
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
use dpaa2_api::families::dpsw::DpswCfg;
use dpaa2_api::families::pool_lifecycle::ObservedPoolObject;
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
pub const LEDGER_PROJECTION: [(Family, Backend); 10] = [
    (Family::Dprc, Backend::Restool),
    (Family::Dpni, Backend::Restool),
    (Family::Dpmac, Backend::Restool),
    (Family::Dpbp, Backend::Restool),
    (Family::Dpio, Backend::Restool),
    (Family::Dpcon, Backend::Restool),
    (Family::Dpmcp, Backend::Restool),
    (Family::Dpseci, Backend::Restool),
    (Family::Dpsw, Backend::Restool),
    (Family::Dpdmux, Backend::Restool),
];

/// A [`McControl`] that routes each method to the restool or the portal backend.
#[derive(Debug)]
pub struct DispatchMc<R, P> {
    restool: R,
    portal: P,
    projection: BTreeMap<Family, Backend>,
    force_restool: bool,
}

impl<R, P> DispatchMc<R, P> {
    /// Routes by [`LEDGER_PROJECTION`]; `force_restool` sends every method to restool.
    pub fn new(restool: R, portal: P, force_restool: bool) -> Self {
        Self::with_projection(restool, portal, &LEDGER_PROJECTION, force_restool)
    }

    /// Routes by `projection` instead of the ledger: the harness's forcing lever, a whole
    /// run onto one backend or the ledger with one family flipped
    /// (mc-portal-backend design D8, D16). A family `projection` omits rides restool.
    pub fn with_projection(
        restool: R,
        portal: P,
        projection: &[(Family, Backend)],
        force_restool: bool,
    ) -> Self {
        Self {
            restool,
            portal,
            projection: projection.iter().copied().collect(),
            force_restool,
        }
    }

    /// Whether `family`'s verbs ride the portal.
    fn on_portal(&self, family: Family) -> bool {
        !self.force_restool && self.projection.get(&family) == Some(&Backend::Portal)
    }
}

impl<R: McControl, P: McControl> DispatchMc<R, P> {
    /// The backend that carries `family`'s verbs; a family the projection omits rides restool.
    fn owner(&self, family: Family) -> &dyn McControl {
        if self.on_portal(family) {
            &self.portal
        } else {
            &self.restool
        }
    }
}

/// Each primitive routes by the family that owns its verb, as the intent verbs do: a child
/// create or destroy credits its target family, a MAC write rides dpni, and wiring,
/// plugging, and the rescan ride dprc (mc-portal-backend design D4, D16).
impl<R: WireControl, P: WireControl> WireControl for DispatchMc<R, P> {
    fn actuate(&self, step: &Primitive) -> Actuated {
        let family = match step {
            Primitive::Create { family, .. } => *family,
            Primitive::Destroy { object } => object.family(),
            Primitive::SetMac { .. } => Family::Dpni,
            Primitive::CreateContainer { .. }
            | Primitive::Assign { .. }
            | Primitive::Unassign { .. }
            | Primitive::SetPlugged { .. }
            | Primitive::Connect { .. }
            | Primitive::Disconnect { .. }
            | Primitive::Rescan
            | Primitive::SetLocked { .. } => Family::Dprc,
        };
        if self.on_portal(family) {
            self.portal.actuate(step)
        } else {
            self.restool.actuate(step)
        }
    }
}

/// Drains the restool leg, then the portal leg. The portal leg carries the frames (ADR-0027);
/// restool's drain is empty today (mc-portal-backend task 5.5).
impl<R: CaptureSource, P: CaptureSource> CaptureSource for DispatchMc<R, P> {
    fn drain_captures(&self) -> Vec<Capture> {
        let mut captures = self.restool.drain_captures();
        captures.extend(self.portal.drain_captures());
        captures
    }

    fn drain_attempts(&self) -> Vec<Attempt> {
        let mut attempts = self.restool.drain_attempts();
        attempts.extend(self.portal.drain_attempts());
        attempts
    }
}

// Child create/destroy credit the target family; wiring and census verbs ride dprc (mc-portal-backend design D4).
impl<R: McControl, P: McControl> McControl for DispatchMc<R, P> {
    fn observe(&self) -> Result<ObservedTopology, Error> {
        self.owner(Family::Dprc).observe()
    }

    fn read_inventory(&self) -> Result<Inventory, Error> {
        self.owner(Family::Dprc).read_inventory()
    }

    fn observe_dpmac(&self, dpmac: DpmacId) -> Result<DpmacObservation, Error> {
        self.owner(Family::Dpmac).observe_dpmac(dpmac)
    }

    fn observe_dpseci(&self, container: DprcId, dpseci: ObjectRef) -> Result<DpseciDetail, Error> {
        self.owner(Family::Dpseci).observe_dpseci(container, dpseci)
    }

    fn create_dpni(&self, label: &ConstructName, cfg: &DpniCfg) -> Result<DpniId, Error> {
        self.owner(Family::Dpni).create_dpni(label, cfg)
    }

    fn create_dpni_in(
        &self,
        container: DprcId,
        cfg: &DpniCfg,
        label: &ConstructName,
    ) -> Result<DpniId, Error> {
        self.owner(Family::Dpni)
            .create_dpni_in(container, cfg, label)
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

    fn dpbp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.owner(Family::Dpbp).dpbp_create(container, label)
    }

    fn dpmcp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.owner(Family::Dpmcp).dpmcp_create(container, label)
    }

    fn dpcon_create(
        &self,
        container: Option<DprcId>,
        priorities: Priorities,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.owner(Family::Dpcon)
            .dpcon_create(container, priorities, label)
    }

    fn dpio_create(
        &self,
        container: Option<DprcId>,
        cfg: DpioCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.owner(Family::Dpio).dpio_create(container, cfg, label)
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
        self.owner(Family::Dpseci)
            .create_dpseci_in(container, cfg, label)
    }

    fn destroy_dpseci(&self, container: Option<DprcId>, dpseci: &ObjectRef) -> Result<(), Error> {
        self.owner(Family::Dpseci).destroy_dpseci(container, dpseci)
    }

    fn observe_dpsw(&self, container: DprcId, dpsw: ObjectRef) -> Result<DpswDetail, Error> {
        self.owner(Family::Dpsw).observe_dpsw(container, dpsw)
    }

    fn create_dpsw_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpswCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.owner(Family::Dpsw)
            .create_dpsw_in(container, cfg, label)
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
        self.owner(Family::Dpdmux)
            .create_dpdmux_in(container, cfg, label)
    }

    fn destroy_dpdmux(&self, container: Option<DprcId>, dpdmux: &ObjectRef) -> Result<(), Error> {
        self.owner(Family::Dpdmux).destroy_dpdmux(container, dpdmux)
    }

    fn observe_dpdmux(&self, container: DprcId, dpdmux: ObjectRef) -> Result<DpdmuxDetail, Error> {
        self.owner(Family::Dpdmux).observe_dpdmux(container, dpdmux)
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
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use dpaa2_api::families::dpdmux::KERNEL_CFG;
    use dpaa2_api::families::dpseci::OptionMask;
    use dpaa2_api::intent::compiled::Attributes;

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
    /// (a mixed family included), or a portal row of a family the projection omits.
    fn projection_drift(
        projection: &[(Family, Backend)],
        rows: &[(String, String)],
    ) -> Vec<String> {
        let mut red = Vec::new();
        for &(family, backend) in projection {
            let seen: BTreeSet<&str> = rows
                .iter()
                .filter(|(f, _)| f == family.as_str())
                .map(|(_, b)| b.as_str())
                .collect();
            if seen != BTreeSet::from([name(backend)]) {
                red.push(format!(
                    "{family}: projected {}, ledger {seen:?}",
                    name(backend)
                ));
            }
        }
        for (family, backend) in rows {
            if backend == "portal" && !projection.iter().any(|(f, _)| f.as_str() == family) {
                red.push(format!("{family}: portal in the ledger, not projected"));
            }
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
        ];
        let red = projection_drift(&[(Family::Dpni, Backend::Portal)], &rows);
        assert_eq!(red.len(), 2, "{red:#?}");
    }

    /// A backend whose every method fails with its tag, so a call names who carried it.
    struct Tag(&'static str);

    impl Tag {
        fn hit<T>(&self) -> Result<T, Error> {
            Err(Error::Backend(self.0.to_owned()))
        }
    }

    impl McControl for Tag {
        fn observe(&self) -> Result<ObservedTopology, Error> {
            self.hit()
        }
        fn read_inventory(&self) -> Result<Inventory, Error> {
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
    }

    impl WireControl for Tag {
        fn actuate(&self, _: &Primitive) -> Actuated {
            Actuated {
                outcome: Ok(self.hit()),
                evidence: Vec::new(),
            }
        }
    }

    impl CaptureSource for Tag {
        fn drain_captures(&self) -> Vec<Capture> {
            vec![Capture {
                seq: 0,
                command: [0; 64],
                response: [0; 64],
                family: self.0,
                verb: "open",
            }]
        }
    }

    fn dispatch(projection: &[(Family, Backend)], force_restool: bool) -> DispatchMc<Tag, Tag> {
        DispatchMc::with_projection(Tag("restool"), Tag("portal"), projection, force_restool)
    }

    fn carrier<T: std::fmt::Debug>(result: Result<T, Error>) -> String {
        match result {
            Err(Error::Backend(tag)) => tag,
            other => panic!("no tag: {other:?}"),
        }
    }

    /// The tag an error names.
    fn tag(error: Option<Error>) -> String {
        match error {
            Some(Error::Backend(tag)) => tag,
            other => panic!("no tag: {other:?}"),
        }
    }

    /// The carrier of every trait method, in trait order.
    fn every_carrier(mc: &impl McControl) -> Vec<String> {
        every_error(mc).into_iter().map(tag).collect()
    }

    /// The error of every trait method, in trait order.
    fn every_error(mc: &impl McControl) -> Vec<Option<Error>> {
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
        vec![
            mc.observe().err(),
            mc.read_inventory().err(),
            mc.observe_dpmac(mac).err(),
            mc.observe_dpseci(rc, obj).err(),
            mc.create_dpni(&label, &dpni_cfg).err(),
            mc.create_dpni_in(rc, &dpni_cfg, &label).err(),
            mc.connect(ni, mac).err(),
            mc.dprc_connect(rc, ni, obj).err(),
            mc.dprc_get_connection(ni).err(),
            mc.dpni_get_link_state(ni).err(),
            mc.set_mac(ni, MacAddr::new([0; 6])).err(),
            mc.set_label(ni, &label).err(),
            mc.dprc_disconnect(rc, ni).err(),
            mc.destroy(ni).err(),
            mc.observe_containers().err(),
            mc.observe_container(rc).err(),
            mc.dprc_create(rc, dprc::Options::DEFAULT, &label).err(),
            mc.dprc_destroy(rc).err(),
            mc.dprc_assign(rc, obj, None, None).err(),
            mc.dprc_unassign(rc, rc, obj).err(),
            mc.dprc_set_label(rc, &label).err(),
            mc.dprc_set_locked(rc, true).err(),
            mc.dpbp_create(None, &label).err(),
            mc.dpmcp_create(None, &label).err(),
            mc.dpcon_create(None, Priorities::new(2).unwrap(), &label)
                .err(),
            mc.dpio_create(None, crate::pool::default_dpio_cfg(), &label)
                .err(),
            mc.pool_destroy(&obj).err(),
            mc.create_dpseci_in(None, &seci, &label).err(),
            mc.destroy_dpseci(None, &obj).err(),
            mc.observe_dpsw(rc, obj).err(),
            mc.create_dpsw_in(None, &sw, &label).err(),
            mc.destroy_dpsw(None, &obj).err(),
            mc.create_dpdmux_in(None, &KERNEL_CFG, &label).err(),
            mc.destroy_dpdmux(None, &obj).err(),
            mc.observe_dpdmux(rc, obj).err(),
            mc.connect_switch_port(rc, obj, 1, obj).err(),
            mc.connect_demux_port(rc, obj, 1, obj).err(),
            mc.observe_pool(None, Family::Dpbp).err(),
        ]
    }

    #[test]
    fn a_migrated_dpni_creates_on_the_portal_while_dprc_wires_on_restool() {
        let mc = dispatch(
            &[
                (Family::Dpni, Backend::Portal),
                (Family::Dprc, Backend::Restool),
            ],
            false,
        );
        let cfg = DpniCfg::defaults();
        assert_eq!(
            carrier(mc.create_dpni(&ConstructName::from("x"), &cfg)),
            "portal"
        );
        assert_eq!(
            carrier(mc.connect(DpniId::new(1), DpmacId::new(1))),
            "restool"
        );
    }

    /// The carrier of one primitive.
    fn wire_carrier(mc: &impl WireControl, step: &Primitive) -> String {
        match mc.actuate(step).outcome {
            Ok(r) => carrier(r),
            Err(e) => panic!("no tag: {e:?}"),
        }
    }

    // One family flipped onto the portal: its creates, destroys, and MAC writes ride the
    // portal, while every dprc-owned step and every other family stays on restool
    // (mc-portal-backend design D8, D16).
    #[test]
    fn primitives_route_by_the_owning_family() {
        let flipped = LEDGER_PROJECTION.map(|(family, backend)| {
            (
                family,
                if family == Family::Dpni {
                    Backend::Portal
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
                container: DprcId::ROOT,
                flags: None,
            },
            Primitive::Destroy { object: dpni },
            Primitive::SetMac {
                dpni: DpniId::new(1),
                mac: MacAddr::new([0; 6]),
            },
        ];
        for step in &on_portal {
            assert_eq!(wire_carrier(&mc, step), "portal", "{step:?}");
        }
        let on_restool = [
            Primitive::Create {
                family: Family::Dpbp,
                container: DprcId::ROOT,
                flags: None,
            },
            Primitive::SetPlugged {
                container: DprcId::ROOT,
                object: dpni,
                plugged: true,
            },
            Primitive::Rescan,
            Primitive::Create {
                family: Family::Dpci,
                container: DprcId::ROOT,
                flags: None,
            },
        ];
        for step in &on_restool {
            assert_eq!(wire_carrier(&mc, step), "restool", "{step:?}");
        }
        for step in on_portal.iter().chain(&on_restool) {
            assert_eq!(wire_carrier(&dispatch(&flipped, true), step), "restool");
        }
    }

    #[test]
    fn the_lever_sends_every_method_to_restool() {
        let all_portal = LEDGER_PROJECTION.map(|(family, _)| (family, Backend::Portal));
        assert!(
            every_carrier(&dispatch(&all_portal, false))
                .iter()
                .all(|c| c == "portal")
        );
        let forced = every_carrier(&dispatch(&all_portal, true));
        assert_eq!(forced, vec!["restool"; forced.len()]);
    }

    /// The choreography model's frozen D3 walk (portal-carried-surface design D6).
    const CHOREOGRAPHY_ITF: &str =
        include_str!("../../../models/traces/choreography/campaignTest.itf.json");

    /// Cross-family composites whose whole routing puts a leg on the portal against restool
    /// rows in some walk state (portal-carried-surface design D4). A slice that moves one to
    /// the dispatch altitude drops it here.
    const PENDING: [&str; 19] = [
        "create_dpni",
        "create_dpni_in",
        "destroy",
        "dpbp_create",
        "dpmcp_create",
        "dpcon_create",
        "dpio_create",
        "pool_destroy(dpbp)",
        "pool_destroy(dpcon)",
        "pool_destroy(dpio)",
        "pool_destroy(dpmcp)",
        "create_dpseci_in",
        "destroy_dpseci",
        "observe_dpsw",
        "create_dpsw_in",
        "destroy_dpsw",
        "create_dpdmux_in",
        "destroy_dpdmux",
        "observe_dpdmux",
    ];

    /// Every method's carrier keyed by its model name, `pool_destroy` once per pool family.
    fn named_carriers(mc: &impl McControl) -> BTreeMap<String, String> {
        named_errors(mc)
            .into_iter()
            .map(|(method, error)| (method, tag(error)))
            .collect()
    }

    /// Every method's error keyed by its model name, `pool_destroy` once per pool family.
    fn named_errors(mc: &impl McControl) -> BTreeMap<String, Option<Error>> {
        const METHODS: [&str; 38] = [
            "observe",
            "read_inventory",
            "observe_dpmac",
            "observe_dpseci",
            "create_dpni",
            "create_dpni_in",
            "connect",
            "dprc_connect",
            "dprc_get_connection",
            "dpni_get_link_state",
            "set_mac",
            "set_label",
            "dprc_disconnect",
            "destroy",
            "observe_containers",
            "observe_container",
            "dprc_create",
            "dprc_destroy",
            "dprc_assign",
            "dprc_unassign",
            "dprc_set_label",
            "dprc_set_locked",
            "dpbp_create",
            "dpmcp_create",
            "dpcon_create",
            "dpio_create",
            "pool_destroy(dpbp)",
            "create_dpseci_in",
            "destroy_dpseci",
            "observe_dpsw",
            "create_dpsw_in",
            "destroy_dpsw",
            "create_dpdmux_in",
            "destroy_dpdmux",
            "observe_dpdmux",
            "connect_switch_port",
            "connect_demux_port",
            "observe_pool",
        ];
        let mut named: BTreeMap<String, Option<Error>> = METHODS
            .iter()
            .map(|m| (*m).to_owned())
            .zip(every_error(mc))
            .collect();
        for family in [Family::Dpcon, Family::Dpio, Family::Dpmcp] {
            named.insert(
                format!("pool_destroy({family})", family = family.as_str()),
                mc.pool_destroy(&ObjectRef::new(family, 1)).err(),
            );
        }
        named
    }

    /// Each method's owner, re-derived as the one family whose lone flip moves it.
    fn owners() -> BTreeMap<String, &'static str> {
        let mut moved: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
        for (family, _) in LEDGER_PROJECTION {
            for (method, carried) in named_carriers(&dispatch(&[(family, Backend::Portal)], false))
            {
                let entry = moved.entry(method).or_default();
                if carried == "portal" {
                    entry.push(family.as_str());
                }
            }
        }
        moved
            .into_iter()
            .map(|(method, families)| {
                assert_eq!(families.len(), 1, "{method} moves with {families:?}");
                (method, families[0])
            })
            .collect()
    }

    fn strs(value: &serde_json::Value) -> Vec<&str> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect()
    }

    // Rule 6: each walk state's verdicts are re-derived from its routes, and the routes from
    // the dispatch itself; a single-family composite routes whole to its owner, and only the
    // pinned composites split onto a refused portal (portal-carried-surface design D4, D6).
    #[test]
    fn the_choreography_walk_replays_against_the_dispatch() {
        let itf: serde_json::Value = serde_json::from_str(CHOREOGRAPHY_ITF).unwrap();
        let owners = owners();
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
            let carriers = named_carriers(&dispatch(&projection, false));
            let routes = state["routes"].as_array().unwrap();
            let methods: BTreeSet<&str> = routes
                .iter()
                .map(|r| r["method"].as_str().unwrap())
                .collect();
            assert_eq!(
                methods,
                carriers.keys().map(String::as_str).collect(),
                "state {i}"
            );
            let (mut no_refused, mut never_splits) = (true, true);
            for route in routes {
                let (method, owner) = (
                    route["method"].as_str().unwrap(),
                    route["owner"].as_str().unwrap(),
                );
                assert_eq!(
                    owners.get(method),
                    Some(&owner),
                    "state {i}: {method} owner"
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
                // Backend-local today: every leg rides the method's carrier.
                let carried = carriers[method].as_str();
                let split: Vec<&str> = legs
                    .iter()
                    .filter(|(f, _)| refused(f, carried))
                    .map(|(f, _)| *f)
                    .collect();
                if single {
                    assert_eq!(carried, backend(owner), "state {i}: {method} split whole");
                }
                if pending.contains(method) {
                    assert_eq!(split, model_split, "state {i}: {method}");
                } else {
                    assert!(
                        split.is_empty(),
                        "state {i}: {method} rides a refused portal"
                    );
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

    /// Each family's dispatch-routed methods, transcribed for reading and held to the routing
    /// by a drift check (portal-carried-surface design D1).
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
                "dprc_create",
                "dprc_destroy",
                "dprc_assign",
                "dprc_unassign",
                "dprc_set_label",
                "dprc_set_locked",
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
        for (method, family) in owners() {
            routed.entry(family).or_default().insert(method);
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

    /// The methods the portal carries, probed: a not-carried method refuses typed before any
    /// frame, a carried one sends its first frame and fails on the timeout.
    fn carried() -> BTreeSet<String> {
        let portal = crate::PortalMc::new(
            Inert(0),
            crate::portal_judgment::HeldCapabilities {
                effective: dpaa2_hal::Capabilities::NET_ADMIN,
            },
            1,
            dpaa2_hal::FslMcSysfs::new("dprc.1").with_devices_root("/nonexistent"),
        );
        let carried: BTreeSet<String> = named_errors(&portal)
            .into_iter()
            .filter(|(_, error)| !matches!(error, Some(Error::NotCarried { .. })))
            .map(|(method, _)| method)
            .collect();
        assert_eq!(
            portal.carrier().0,
            carried.len(),
            "one frame per carried method"
        );
        carried
    }

    /// Each portal-flipped family's routed method the portal does not carry, as
    /// `family: method` (portal-carried-surface design D1).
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
                    .filter(|method| !carried.contains(*method))
                    .map(move |method| format!("{family}: {method}"))
            })
            .collect()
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
        let carried = carried();
        let expected = [
            "observe",
            "observe_dpmac",
            "create_dpni",
            "connect",
            "set_mac",
            "destroy",
        ];
        assert_eq!(carried, expected.map(str::to_owned).into());
    }

    // The flip precondition over the exported ledger and over one synthetic portal row per
    // family: dpmac's routed surface is carried, every other family names what is not.
    #[test]
    fn a_family_with_an_uncarried_routed_method_cannot_flip() {
        let (routed, carried) = (routed(), carried());
        assert_eq!(
            uncarried_flips(&ledger(), &routed, &carried),
            Vec::<String>::new()
        );
        let flip = |family: Family| {
            let row = (family.as_str().to_owned(), "portal".to_owned());
            uncarried_flips(&[row], &routed, &carried)
        };
        assert_eq!(flip(Family::Dpmac), Vec::<String>::new());
        for (family, named) in [
            (
                Family::Dpio,
                &["dpio: dpio_create", "dpio: pool_destroy(dpio)"][..],
            ),
            (Family::Dpni, &["dpni: dpni_get_link_state"]),
            (Family::Dpsw, &["dpsw: observe_dpsw"]),
        ] {
            let red = flip(family);
            for method in named {
                assert!(red.iter().any(|r| r == method), "{family:?}: {red:?}");
            }
        }
        for (family, _) in LEDGER_PROJECTION {
            if family != Family::Dpmac {
                assert!(!flip(family).is_empty(), "{family:?} flips uncarried");
            }
        }
    }

    #[test]
    fn a_drain_carries_the_restool_leg_then_the_portal_leg() {
        let families: Vec<_> = dispatch(&LEDGER_PROJECTION, false)
            .drain_captures()
            .iter()
            .map(|c| c.family)
            .collect();
        assert_eq!(families, ["restool", "portal"]);
    }
}
