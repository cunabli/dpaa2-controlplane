//! Spawn-count regression for the link pass (link-hardening task 5.1, S27): each `McControl` read
//! the pass issues (`observe_pool`, `dprc_get_connection`, `observe_containers`) is one restool
//! spawn through the shim, so counting them bounds the per-link spawn cost. A counting decorator
//! wraps the `FakeBackend`, `converge_links` drives a one-link compiled plan, and the total is
//! asserted exact so a regression that re-reads a cached row trips the gate.
//!
//! BEFORE this change the empty-board one-link pass cost 7 spawns (`observe_containers` 1,
//! `observe_pool` 3 — resolve + two plug checks, `dprc_get_connection` 3 — two dispatch reads + one
//! read-back). AFTER the pass cache it costs 3 (`observe_containers` 1, `observe_pool` 1 — the
//! single resolve read, `dprc_get_connection` 1 — the kept post-dispatch read-back): ~7 → ~3/link.
//! Those counts were taken on a root↔root link, a shape now refused at compile (design D4;
//! matcher-unification); the test drives the root↔child link instead, itemized at the assertion.

use std::cell::Cell;
use std::collections::BTreeMap;

use dpaa2_api::contract::DpdmuxDetail;
use dpaa2_api::contract::DpseciDetail;
use dpaa2_api::contract::DpswDetail;
use dpaa2_api::contract::McControl;
use dpaa2_api::contract::McFirmwareVersion;
use dpaa2_api::contract::fake::FakeBackend;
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
use dpaa2_api::intent::refuse::{Compiled, compile};
use dpaa2_api::intent::{Dataplane, Intent, Isolation, Link, Tenant, TenantRef, kernel_tenant};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_api::testkit::ref_inventory;
use dpaa2_tools::orchestration::passes::{self, ConvergeConfig};
use dpaa2_tools::orchestration::run::Run;

const LINK: &str = "l0";

// A root↔child link: the kernel end in dprc.1 and an isolated tenant's
// end in its own child (two tenants sharing one container refuse at compile; design D4;
// matcher-unification).
fn compiled_root_link() -> Compiled {
    let neta = Tenant {
        name: "neta".into(),
        dataplane: Dataplane::UserspacePoll,
        max_cores: 16,
        isolation: Isolation::Isolated,
        renamed: None,
        priority: None,
    };
    let intent = Intent {
        tenants: vec![kernel_tenant(16), neta],
        links: vec![Link {
            name: LINK.into(),
            interface_a: TenantRef::Kernel,
            interface_b: TenantRef::from_name("neta".into()),
            renamed: None,
        }],
        ..Intent::empty()
    };
    compile(&intent, &ref_inventory(16)).expect("the root link intent compiles")
}

fn disruptive() -> ConvergeConfig {
    ConvergeConfig {
        allow: Class::Disruptive,
        ..ConvergeConfig::default()
    }
}

/// Counts the three `McControl` reads that each map to one restool spawn, delegating every verb to
/// the inner [`FakeBackend`]. The three counted reads are the only link-pass spawns the cache
/// targets; mutating verbs (create/connect/assign) stay uncounted — they are not the bead's budget.
struct SpawnCounter {
    inner: FakeBackend,
    pool: Cell<usize>,
    conn: Cell<usize>,
    containers: Cell<usize>,
}

impl SpawnCounter {
    fn new() -> Self {
        Self {
            inner: FakeBackend::new(),
            pool: Cell::new(0),
            conn: Cell::new(0),
            containers: Cell::new(0),
        }
    }

    fn spawns(&self) -> usize {
        self.pool.get() + self.conn.get() + self.containers.get()
    }

    fn bump(cell: &Cell<usize>) {
        cell.set(cell.get() + 1);
    }
}

impl McControl for SpawnCounter {
    fn observe_pool(
        &self,
        container: Option<DprcId>,
        family: Family,
    ) -> Result<Vec<ObservedPoolObject>, Error> {
        Self::bump(&self.pool);
        self.inner.observe_pool(container, family)
    }

    fn observe_objects(&self, container: Option<DprcId>) -> Result<Vec<ObservedPoolObject>, Error> {
        self.inner.observe_objects(container)
    }

    fn dprc_get_connection(&self, dpni: DpniId) -> Result<Option<ObjectRef>, Error> {
        Self::bump(&self.conn);
        self.inner.dprc_get_connection(dpni)
    }

    fn observe_containers(&self) -> Result<BTreeMap<DprcId, ObservedContainer>, Error> {
        Self::bump(&self.containers);
        self.inner.observe_containers()
    }

    fn observe(&self) -> Result<ObservedTopology, Error> {
        self.inner.observe()
    }
    fn read_inventory(&self) -> Result<Inventory, Error> {
        self.inner.read_inventory()
    }
    fn firmware_version(&self) -> Result<McFirmwareVersion, Error> {
        self.inner.firmware_version()
    }
    fn observe_dpmac(&self, dpmac: DpmacId) -> Result<DpmacObservation, Error> {
        self.inner.observe_dpmac(dpmac)
    }
    fn observe_dpseci(&self, container: DprcId, dpseci: ObjectRef) -> Result<DpseciDetail, Error> {
        self.inner.observe_dpseci(container, dpseci)
    }
    fn create_dpni(&self, label: &ConstructName, cfg: &DpniCfg) -> Result<DpniId, Error> {
        self.inner.create_dpni(label, cfg)
    }
    fn create_dpni_in(
        &self,
        container: DprcId,
        cfg: &DpniCfg,
        label: &ConstructName,
    ) -> Result<DpniId, Error> {
        self.inner.create_dpni_in(container, cfg, label)
    }
    fn connect(&self, dpni: DpniId, dpmac: DpmacId) -> Result<(), Error> {
        self.inner.connect(dpni, dpmac)
    }
    fn dprc_connect(&self, ancestor: DprcId, dpni: DpniId, peer: ObjectRef) -> Result<(), Error> {
        self.inner.dprc_connect(ancestor, dpni, peer)
    }
    fn dpni_get_link_state(&self, dpni: DpniId) -> Result<LinkState, Error> {
        self.inner.dpni_get_link_state(dpni)
    }
    fn set_mac(&self, dpni: DpniId, mac: MacAddr) -> Result<(), Error> {
        self.inner.set_mac(dpni, mac)
    }
    fn set_label(&self, dpni: DpniId, label: &ConstructName) -> Result<(), Error> {
        self.inner.set_label(dpni, label)
    }
    fn dprc_disconnect(&self, ancestor: DprcId, dpni: DpniId) -> Result<(), Error> {
        self.inner.dprc_disconnect(ancestor, dpni)
    }
    fn destroy(&self, dpni: DpniId) -> Result<(), Error> {
        self.inner.destroy(dpni)
    }
    fn observe_container(&self, id: DprcId) -> Result<Option<ObservedContainer>, Error> {
        self.inner.observe_container(id)
    }
    fn dprc_create(
        &self,
        parent: DprcId,
        options: dprc::Options,
        label: &ConstructName,
    ) -> Result<DprcId, Error> {
        self.inner.dprc_create(parent, options, label)
    }
    fn dprc_destroy(&self, container: DprcId) -> Result<(), Error> {
        self.inner.dprc_destroy(container)
    }
    fn dprc_assign(
        &self,
        container: DprcId,
        object: ObjectRef,
        child: Option<DprcId>,
        plugged: Option<bool>,
    ) -> Result<(), Error> {
        self.inner.dprc_assign(container, object, child, plugged)
    }
    fn dprc_unassign(&self, parent: DprcId, child: DprcId, object: ObjectRef) -> Result<(), Error> {
        self.inner.dprc_unassign(parent, child, object)
    }
    fn dprc_set_label(&self, container: DprcId, label: &ConstructName) -> Result<(), Error> {
        self.inner.dprc_set_label(container, label)
    }
    fn dprc_set_locked(&self, child: DprcId, locked: bool) -> Result<(), Error> {
        self.inner.dprc_set_locked(child, locked)
    }
    fn dpbp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.inner.dpbp_create(container, label)
    }
    fn dpmcp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.inner.dpmcp_create(container, label)
    }
    fn dpcon_create(
        &self,
        container: Option<DprcId>,
        priorities: Priorities,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.inner.dpcon_create(container, priorities, label)
    }
    fn dpio_create(
        &self,
        container: Option<DprcId>,
        cfg: DpioCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.inner.dpio_create(container, cfg, label)
    }
    fn pool_destroy(&self, object: &ObjectRef) -> Result<(), Error> {
        self.inner.pool_destroy(object)
    }
    fn create_dpseci_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpseciCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.inner.create_dpseci_in(container, cfg, label)
    }
    fn destroy_dpseci(&self, container: Option<DprcId>, dpseci: &ObjectRef) -> Result<(), Error> {
        self.inner.destroy_dpseci(container, dpseci)
    }
    fn observe_dpsw(&self, container: DprcId, dpsw: ObjectRef) -> Result<DpswDetail, Error> {
        self.inner.observe_dpsw(container, dpsw)
    }
    fn create_dpsw_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpswCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.inner.create_dpsw_in(container, cfg, label)
    }
    fn destroy_dpsw(&self, container: Option<DprcId>, dpsw: &ObjectRef) -> Result<(), Error> {
        self.inner.destroy_dpsw(container, dpsw)
    }
    fn create_dpdmux_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpdmuxCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.inner.create_dpdmux_in(container, cfg, label)
    }
    fn destroy_dpdmux(&self, container: Option<DprcId>, dpdmux: &ObjectRef) -> Result<(), Error> {
        self.inner.destroy_dpdmux(container, dpdmux)
    }
    fn observe_dpdmux(&self, container: DprcId, dpdmux: ObjectRef) -> Result<DpdmuxDetail, Error> {
        self.inner.observe_dpdmux(container, dpdmux)
    }
    fn connect_switch_port(
        &self,
        ancestor: DprcId,
        dpsw: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.inner.connect_switch_port(ancestor, dpsw, ifx, peer)
    }
    fn connect_demux_port(
        &self,
        ancestor: DprcId,
        dpdmux: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.inner.connect_demux_port(ancestor, dpdmux, ifx, peer)
    }
}

#[test]
fn converge_links_spends_seven_spawns_per_root_child_link() {
    // A one-link board with its child end resident: the root end is created, connected, and plugged
    // this pass. The pass cache still reads each container's rows once (link-hardening task 5.1,
    // S27): observe_containers 1, observe_pool 2 (root and child), dprc_get_connection 4 — the
    // child row's wire for the peer rung (design D5; matcher-unification), the lone-end held check,
    // the dispatch re-read of the resident end, and the post-dispatch read-back.
    let compiled = compiled_root_link();
    let mc = SpawnCounter::new();
    // The child end as population leaves it, seeded through the uncounted inner fake.
    let child = mc
        .inner
        .dprc_create(
            FakeBackend::DEFAULT_ROOT,
            dprc::Options::DEFAULT,
            &ConstructName::from("neta"),
        )
        .unwrap();
    mc.inner
        .create_dpni_in(child, &DpniCfg::defaults(), &ConstructName::from(LINK))
        .unwrap();
    let outcome = passes::converge_links(
        &compiled.plan,
        &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
        disruptive(),
    )
    .unwrap();
    assert!(
        matches!(outcome, passes::LinkOutcome::Converged),
        "the one-link pass converges: {outcome:?}"
    );
    assert_eq!(
        mc.spawns(),
        7,
        "one-link pass spawns: observe_pool={}, dprc_get_connection={}, observe_containers={}",
        mc.pool.get(),
        mc.conn.get(),
        mc.containers.get(),
    );
}
