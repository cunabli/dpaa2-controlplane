//! An in-memory fake MC/kernel backend (design D10; restool-baseline): the hardware-free test seam.
//!
//! Because the southbound is a pair of traits, a test double that implements
//! [`McControl`] and [`KernelControl`] over an in-memory [`ObservedTopology`] lets
//! the full observe → reconcile → act → re-observe loop run with zero hardware. It
//! reproduces the two board-verified behaviours that matter for correctness: a
//! connected DPNI **inherits its DPMAC's MAC**, and a PHY-backed netdev appears
//! **asynchronously** some ticks after connection.
//!
//! Enable with the `testkit` feature to use it from downstream crates.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;

use crate::contract::{
    Actuated, Applied, CreateShape, DpdmuxDetail, DpdmuxIfDetail, DpseciDetail,
    DpseciPortalReadout, DpswDetail, DpswIfDetail, DpswIfFace, KernelControl, McControl,
    McFirmwareVersion, Primitive, Probe, Readback, WireControl, WireRead,
};
use crate::core::error::Error;
use crate::core::family::Family;
use crate::core::inventory::Inventory;
use crate::core::model::{
    DpmacId, DpniId, DprcId, Endpoint, LinkType, MacAddr, ObjectRef, ObservedDpmac, ObservedDpni,
    ObservedTopology,
};
use crate::core::types::ConstructName;
use crate::families::dpci::{DpciAttributes, DpciPeer};
use crate::families::dpdcei::{DpdceiAttributes, Engine};
use crate::families::dpdmai::DpdmaiAttributes;
use crate::families::dpdmux::DpdmuxCfg;
use crate::families::dpio::{DpioCfg, Priorities};
use crate::families::dpmac::{
    self, CarrierSource, CounterRead, CounterReadout, DpmacObservation, EthIf,
};
use crate::families::dpni::{DpniCfg, DpniObservation, LinkState, NumQueues};
use crate::families::dprc::{ContainerState, ObservedResident};
use crate::families::dprtc::DprtcAttributes;
use crate::families::dpseci::DpseciCfg;
use crate::families::dpsw::{
    DpswCfg, FdbAgingTime, MaxFdbEntries, MaxFdbMcGroups, MaxFdbs, MaxVlans, NumIfs, ObservedOpts,
};
use crate::families::pool_lifecycle::{ObservedPoolObject, RawDriver, RawLabel};
use crate::families::verbs::{
    self, DpdmuxCreate, DpniCreate, DpswCreate, Issue, LegacyDpbpCreate, LegacyDpconCreate,
    LegacyDpioCreate, LegacyDpmcpCreate, LegacyDpseciCreate,
};
use crate::intent::compiled::Container;
use crate::plan::dprc::ObservedContainer;
use dpaa2_trace::{Capture, CaptureSource};

/// The netdev name the fake assigns a DPNI once its PHY-backed link is up.
fn netdev_name(id: DpniId) -> String {
    format!("eth{}", id.into_inner())
}

/// The read-back detail a freshly-created dpseci reads back (dpseci-typestate task 3.3): the
/// queue counts and priorities verbatim, and the portal Observed with the create's own options
/// mask, so the census judges the created object's true signature on the next pass. The API
/// version is a fixed fake stand-in (it never enters the census).
fn dpseci_detail_of(cfg: &DpseciCfg) -> DpseciDetail {
    let queues = u8::try_from(cfg.num_queues()).unwrap_or(u8::MAX);
    DpseciDetail {
        num_tx_queues: Some(queues),
        num_rx_queues: Some(queues),
        tx_priorities: cfg.priorities().to_vec(),
        portal: DpseciPortalReadout::Observed {
            options: cfg.options().clone(),
            api_major: 5,
            api_minor: 4,
        },
    }
}

/// The read-back detail a freshly-created dpsw reads back (dpsw-typestate task 3.3): every
/// observable-signature line present verbatim and the named options decoded, so the census
/// judges the created object's true signature on the next pass. Each of its `num_ifs`
/// interfaces reads disconnected, as a board's new switch does.
fn dpsw_detail_of(cfg: &DpswCfg) -> DpswDetail {
    DpswDetail {
        num_ifs: NumIfs::new(cfg.num_ifs()).ok(),
        max_vlans: MaxVlans::new(cfg.max_vlans()).ok(),
        max_fdbs: MaxFdbs::new(cfg.max_fdbs()).ok(),
        max_fdb_entries: MaxFdbEntries::new(cfg.max_fdb_entries()).ok(),
        fdb_aging_time: FdbAgingTime::new(cfg.fdb_aging_time()).ok(),
        max_fdb_mc_groups: MaxFdbMcGroups::new(cfg.max_fdb_mc_groups()).ok(),
        component_type: Some(cfg.component_type()),
        flooding_cfg: Some(cfg.flooding_cfg()),
        broadcast_cfg: Some(cfg.broadcast_cfg()),
        mem_size: None,
        options: Some(
            cfg.options()
                .iter()
                .fold(ObservedOpts::empty(), |opts, &flag| opts.with_named(flag)),
        ),
        ifaces: (0..u32::from(cfg.num_ifs()))
            .map(|interface| (interface, switch_interface(DpswIfFace::Disconnected)))
            .collect(),
    }
}

/// The detail a created demux reads: the create block as given, unplugged, and its uplink and
/// `num_ifs` downlinks each facing nothing (object-mutations task 3.4).
fn dpdmux_detail_of(cfg: &DpdmuxCfg) -> DpdmuxDetail {
    DpdmuxDetail {
        id: None,
        plugged: Some(false),
        options: None,
        method: Some(cfg.method),
        manip: None,
        num_ifs: Some(cfg.num_ifs),
        default_if: Some(cfg.default_if),
        mem_size: None,
        max_dmat_entries: Some(cfg.max_dmat_entries),
        max_mc_groups: Some(cfg.max_mc_groups),
        max_vlan_ids: None,
        custom_key_size: None,
        ifaces: (0..=cfg.num_ifs)
            .map(|interface| (interface, demux_interface(DpswIfFace::Disconnected)))
            .collect(),
    }
}

/// One demux interface facing `face`, with nothing else read.
fn demux_interface(face: DpswIfFace) -> DpdmuxIfDetail {
    DpdmuxIfDetail {
        face,
        link: None,
        max_frame_length: None,
        counters: crate::families::dpsw::CounterReadout::new(Vec::new()),
    }
}

/// The refusal of interface `interface` of `object`, which has `count` interfaces numbered
/// from 0 (object-mutations task 3.4).
fn no_interface(object: ObjectRef, interface: u32, count: u32) -> Error {
    Error::Backend(format!(
        "fake: {object} has {count} interfaces, not interface {interface}"
    ))
}

/// The listing row of an object a create just made: unlabelled, unplugged and undrawn.
fn fresh_row(object: ObjectRef) -> ObservedPoolObject {
    ObservedPoolObject {
        object,
        label: RawLabel::from(""),
        plugged: false,
        drawn: false,
    }
}

/// The refusal of an act naming `container`, which the board does not hold
/// (object-mutations task 3.9.1).
fn not_held(container: DprcId) -> Error {
    Error::Backend(format!(
        "fake: {container} is not a container this board holds"
    ))
}

/// One switch interface facing `face`, with nothing else read.
fn switch_interface(face: DpswIfFace) -> DpswIfDetail {
    DpswIfDetail {
        face,
        link: None,
        taildrop: None,
        max_frame_length: None,
        counters: crate::families::dpsw::CounterReadout::new(Vec::new()),
    }
}

/// A configured DPMAC the fake exposes (fixed board state).
struct FakeDpmac {
    link_type: LinkType,
    mac: MacAddr,
}

/// An act the fake accepts without doing, armed by a persistent hook.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Undone {
    /// A [`KernelControl::bind`] that leaves the interface unbound.
    Bind,
    /// A [`KernelControl::unbind`] that leaves the driver bound.
    Unbind,
    /// A [`McControl::set_mac`] that leaves the MAC unchanged.
    MacSet,
    /// A [`McControl::set_label`] that leaves the label unchanged.
    LabelSet,
    /// A wire [`Primitive::SetLabel`] that leaves the object's label unchanged, the label act of
    /// a fake create included.
    WireLabelSet,
    /// A [`McControl::dprc_assign`] that leaves the object where and as it was; every wire assign
    /// and plug rides it, the plug act of a fake create included.
    Assign,
    /// A [`McControl::dprc_unassign`] that leaves the object where it was.
    Unassign,
    /// An edge family's connect, [`McControl::dprc_connect`] or a wire [`Primitive::Connect`] of
    /// a dpci pair, that records no edge.
    Connect,
    /// An edge family's disconnect, [`McControl::dprc_disconnect`] or a wire
    /// [`Primitive::Disconnect`] of a dpci, that leaves the edge.
    Disconnect,
    /// A [`McControl::dprc_set_label`] that leaves the container's label.
    ContainerLabelSet,
    /// A [`KernelControl::vfio_set_override`] that leaves the override.
    DriverOverride,
    /// A container bind, VFIO or kernel, that leaves the container's driver.
    ContainerBind,
    /// A container unbind, VFIO or generic, that leaves the container's driver.
    ContainerUnbind,
    /// An interface connect, [`McControl::connect_switch_port`] or
    /// [`McControl::connect_demux_port`], that records no edge.
    InterfaceConnect,
    /// A wire [`Primitive::Disconnect`] of an interface that leaves the edge.
    InterfaceDisconnect,
    /// A [`KernelControl::unbind_current`] that leaves the object's driver.
    ObjectUnbind,
}

struct FakeState {
    dpmacs: HashMap<DpmacId, FakeDpmac>,
    dpnis: Vec<ObservedDpni>,
    next_index: u32,
    /// Global observation tick, advanced once per [`McControl::observe`].
    tick: u64,
    /// Ticks after connection before a PHY netdev becomes visible.
    bind_latency: u64,
    /// Per-DPNI tick at which its netdev becomes visible.
    ready_at: HashMap<DpniId, u64>,
    /// The hardware offer [`McControl::read_inventory`] returns; injected by tests
    /// (design D2; ADR-0002). Defaults empty — the board offers nothing until seeded.
    inventory: Inventory,
    /// The container this board was opened at, answered by [`McControl::root`].
    root: DprcId,
    /// Next child-DPRC id handed out by [`McControl::dprc_create`]; children start past
    /// the root.
    next_dprc: u32,
    /// Child containers this backend holds, keyed by handle — the state
    /// [`McControl::dprc_create`] populates and [`McControl::observe_containers`]
    /// re-queries, so a create-then-reobserve loop converges idempotently (DPRC-I6).
    containers: BTreeMap<DprcId, ObservedContainer>,
    /// When set, the next [`McControl::dprc_create`] returns this typed refusal instead
    /// of minting a container — the one-shot seam that drives the refusal (non-zero
    /// exit) path. Consumed on use ([`Error`] is not `Clone`).
    refuse_dprc_create: Option<Error>,
    /// When set, every [`McControl::observe`] fails with the error this builds.
    refuse_observe: Option<fn() -> Error>,
    /// When set, every [`McControl::dpni_get_link_state`] fails with the error this builds.
    refuse_link_state: Option<fn() -> Error>,
    /// When set, every [`McControl::dprc_get_connection`] fails with the error this builds.
    refuse_connection: Option<fn() -> Error>,
    /// When set, every [`KernelControl::vfio_set_override`] fails with the error this builds.
    refuse_vfio_override: Option<fn() -> Error>,
    /// When set, every [`KernelControl::vfio_bind`] fails with the error this builds.
    refuse_vfio_bind: Option<fn() -> Error>,
    /// When set, every [`McControl::dprc_connect`] records its edge, then fails with the error
    /// this builds.
    refuse_connect_that_connects: Option<fn() -> Error>,
    /// The acts every call of which is accepted and not done.
    undone: HashSet<Undone>,
    /// When set, every wire [`Primitive::Create`] is refused with the MC no-space status, the
    /// create act of a fake create included.
    refuse_wire_create: bool,
    /// The shape each wire [`Primitive::Create`] made its object with, which the object's
    /// [`WireRead`] probes answer from.
    wire_shapes: HashMap<ObjectRef, CreateShape>,
    /// The interfaces [`KernelControl::unbind`] took from their driver; a [`KernelControl::bind`]
    /// gives them back. Each reads no driver and no netdev while here.
    unbound: HashSet<DpniId>,
    /// The create blocks handed to [`McControl::create_dpni`], in call order — the fake
    /// records what it was told to build so a test can assert the compiled cfg reached
    /// the backend verbatim (dpni-typestate task 4.1).
    created_cfgs: Vec<(DpniId, DpniCfg)>,
    /// The pool objects [`McControl::dpbp_create`] and friends have minted, observed by
    /// [`McControl::observe_pool`] — each paired with the container it was created in
    /// (`None` ⇒ the board's root, the shim default), so a child population is observable
    /// scoped to its own child (pool-objects task 3.3). Each created object is stamped and
    /// plugged (pool-objects task 3.1).
    pool_objects: Vec<(DprcId, ObservedPoolObject)>,
    /// Next pool-object ordinal, shared across families — unique enough for the fake.
    next_pool: u32,
    /// Pool objects a consumer holds that `dprc show` cannot reveal — the ground-truth draw
    /// the unplug probe discovers (pool-objects design D10). `observe_pool` still reports
    /// these `drawn: false` (restool has no draw column), so a reclaim selects them and the
    /// `--plugged=0` probe bounces `-EBUSY`, the in-use refusal that IS the drawn signal.
    in_use: HashSet<ObjectRef>,
    /// Child-dpni connection edges (pool-objects design D11): the peer each dpni was
    /// connected to by [`McControl::dprc_connect`], read back by
    /// [`McControl::dprc_get_connection`]. A child dpni is a pool row (see
    /// [`FakeBackend::create_dpni_in`]), not an [`ObservedDpni`], so its connection lives
    /// here, not on a `connected_to` field.
    endpoints: HashMap<DpniId, ObjectRef>,
    /// Every edge a [`Primitive::Connect`] made, interface-qualified, so a
    /// [`Primitive::Disconnect`] naming either end finds the whole edge, including the edges no
    /// [`McControl`] connect can express (object-mutations design D1).
    wires: Vec<(Endpoint, Endpoint)>,
    /// The bus driver bound to a child dprc, read by [`KernelControl::bound_driver`]
    /// (pool-objects design D11): seeded by [`FakeBackend::with_bound_dprc`], set by
    /// `vfio_bind` and `dprc_kernel_bind`, cleared by `vfio_unbind` and `unbind_current`
    /// (object-mutations design D2).
    bound: HashMap<DprcId, RawDriver>,
    /// The driver bound to an object, read by [`KernelControl::driver_of`]: seeded by
    /// [`FakeBackend::with_bound_object`], cleared by `unbind_current`.
    drivers: HashMap<ObjectRef, RawDriver>,
    /// The `driver_override` of a child dprc, read by [`KernelControl::driver_override`]: set by
    /// `vfio_set_override` and `dprc_kernel_bind`, cleared by `vfio_unbind`
    /// (object-mutations design D2).
    overrides: HashMap<DprcId, String>,
    /// A teardown-ordering audit trail: the VFIO unbind, child-dpni disconnect, and container
    /// destroy calls in issue order, so a test can assert the prune unbinds and disconnects
    /// BEFORE the destroy (pool-objects design D10/D11 teardown walk). Only the ordering-
    /// relevant verbs record; the rest of the surface stays silent.
    audit: Vec<String>,
    /// When set, [`McControl::create_dpni`] reads back a diverging `num_queues` so a
    /// same-run rebuild becomes the loop-breaker refusal (pool-objects design D12) — the
    /// projection defect a real board mispredicts, without a board.
    readback_drift: bool,
    /// Scripted carrier readings per [`CarrierSource`], the way the fake scripts its other
    /// reads (dpmac-typestate design D6). [`KernelControl::carrier`] answers from this map;
    /// an absent entry reads `Ok(None)` — the driverless-port `NoObservable` default.
    carriers: HashMap<CarrierSource, bool>,
    /// Scripted counter read-backs per dpmac (dpmac-typestate design D4). When set,
    /// [`McControl::observe_dpmac`] returns this readout; absent, it answers the default
    /// 28-row all-zero 10.39 vocabulary. Counters never enter reconcile, so a test varies
    /// them freely to prove displayed values never reach the plan.
    counters: HashMap<DpmacId, CounterReadout>,
    /// Scripted dpseci detail per object, answered by [`McControl::observe_dpseci`]
    /// (dpseci-typestate task 4.1; observation-only, create/destroy on bead
    /// dpaa2-controlplane-lbk.12). Absent ⇒ a backend error, mirroring the dpmac
    /// unknown-object arm; the detail carries its own portal readout so a test scripts the
    /// Observed and the honest-unknown faces alike.
    dpseci_details: HashMap<ObjectRef, DpseciDetail>,
    /// Scripted dpsw detail per object, answered by [`McControl::observe_dpsw`] (the
    /// dpsw-typestate task 3.3 census seam). Absent ⇒ a backend error, mirroring the dpseci arm;
    /// the detail carries its own optional sig lines and options, so a test scripts the observed
    /// and honest-unknown faces alike.
    dpsw_details: HashMap<ObjectRef, DpswDetail>,
    /// Scripted dpdmux detail per object, answered by [`McControl::observe_dpdmux`]
    /// (dpdmux-typestate task 5.2). Absent ⇒ a backend error, mirroring the dpsw arm.
    dpdmux_details: HashMap<ObjectRef, DpdmuxDetail>,
    /// The MC-global pool budget — the second counter beside the census (plan-rollback design
    /// D11; ADR-0011): the per-family free count a pool-family create debits and `pool_destroy`
    /// credits back. EMPTY by default, so a family with no entry carries no global budget and
    /// creates unlimited as today; a drained entry refuses the MC no-space status (0x8). It
    /// never touches `pool_objects` or any observation, so the census stays independent.
    global_free: BTreeMap<Family, i64>,
}

/// In-memory fake implementing both southbound ports over a shared state.
pub struct FakeBackend {
    state: RefCell<FakeState>,
}

impl FakeBackend {
    /// The root a backend built by [`new`](Self::new) is opened at, `dprc.1`.
    pub const DEFAULT_ROOT: DprcId = DprcId::new(1);

    /// Creates an empty backend with no DPMACs and immediate netdev appearance.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: RefCell::new(FakeState {
                dpmacs: HashMap::new(),
                dpnis: Vec::new(),
                next_index: 1,
                tick: 0,
                bind_latency: 0,
                ready_at: HashMap::new(),
                inventory: Inventory::default(),
                root: Self::DEFAULT_ROOT,
                next_dprc: Self::DEFAULT_ROOT.into_inner() + 1,
                containers: BTreeMap::new(),
                refuse_dprc_create: None,
                refuse_observe: None,
                refuse_link_state: None,
                refuse_connection: None,
                refuse_vfio_override: None,
                refuse_vfio_bind: None,
                refuse_connect_that_connects: None,
                undone: HashSet::new(),
                refuse_wire_create: false,
                wire_shapes: HashMap::new(),
                unbound: HashSet::new(),
                created_cfgs: Vec::new(),
                pool_objects: Vec::new(),
                next_pool: 0,
                in_use: HashSet::new(),
                endpoints: HashMap::new(),
                wires: Vec::new(),
                bound: HashMap::new(),
                drivers: HashMap::new(),
                overrides: HashMap::new(),
                audit: Vec::new(),
                readback_drift: false,
                carriers: HashMap::new(),
                counters: HashMap::new(),
                dpseci_details: HashMap::new(),
                dpsw_details: HashMap::new(),
                dpdmux_details: HashMap::new(),
                global_free: BTreeMap::new(),
            }),
        }
    }

    /// Opens the board at `root` instead of `dprc.1`: lists and creates without a
    /// container name it, and child containers are numbered past it.
    #[must_use]
    pub fn with_root(self, root: DprcId) -> Self {
        {
            let mut st = self.state.borrow_mut();
            st.root = root;
            st.next_dprc = st.next_dprc.max(root.into_inner() + 1);
        }
        self
    }

    /// The container `container` names (`None` ⇒ the root), refused when the board does
    /// not hold it (object-mutations task 3.9.1).
    fn home(&self, container: Option<DprcId>) -> Result<DprcId, Error> {
        let st = self.state.borrow();
        let container = container.unwrap_or(st.root);
        if container == st.root || st.containers.contains_key(&container) {
            Ok(container)
        } else {
            Err(not_held(container))
        }
    }

    /// The container `container` names, `None` ⇒ the root.
    fn container(&self, container: Option<DprcId>) -> DprcId {
        container.unwrap_or(self.state.borrow().root)
    }

    /// Issues a create verb through the fake's own wire acts, so a create and the acts it is
    /// made of meet the same state and the same fault switches (change typed-orchestration).
    fn issue_create<V: Issue<Output = ObjectRef>>(&self, verb: V) -> Result<ObjectRef, Error> {
        Ok(verbs::issue(verb, |act| self.take(act.as_command()?))?)
    }

    /// Lists one unlabelled, unplugged dpsw in `container` with a detail synthesized from the
    /// cfg, audited so a create test asserts create → connects → plug (dpsw-typestate task 6.4).
    fn mint_dpsw(&self, container: DprcId, cfg: &DpswCfg) -> Result<ObjectRef, Error> {
        let container = self.home(Some(container))?;
        let mut st = self.state.borrow_mut();
        let object = ObjectRef::new(Family::Dpsw, st.next_pool);
        st.next_pool += 1;
        st.audit.push(format!("create_dpsw:{object}"));
        st.pool_objects.push((container, fresh_row(object)));
        st.dpsw_details.insert(object, dpsw_detail_of(cfg));
        Ok(object)
    }

    /// Lists one unlabelled, unplugged dpdmux in `container`, the dpsw create's bookkeeping
    /// (dpdmux-typestate task 5.1; object-mutations task 3.4).
    fn mint_dpdmux(&self, container: DprcId, cfg: &DpdmuxCfg) -> Result<ObjectRef, Error> {
        let container = self.home(Some(container))?;
        let mut st = self.state.borrow_mut();
        let object = ObjectRef::new(Family::Dpdmux, st.next_pool);
        st.next_pool += 1;
        st.audit.push(format!("create_dpdmux:{object}"));
        st.pool_objects.push((container, fresh_row(object)));
        st.dpdmux_details.insert(object, dpdmux_detail_of(cfg));
        Ok(object)
    }

    /// Observes one unlabelled root dpni built from `cfg` and lists it unplugged in the root.
    fn mint_root_dpni(&self, cfg: &DpniCfg) -> DpniId {
        let mut st = self.state.borrow_mut();
        let id = DpniId::new(st.next_index);
        st.next_index += 1;
        // Record the handed-in block so a test can assert it reached the backend (dpni-typestate task 4.1).
        st.created_cfgs.push((id, cfg.clone()));
        // When armed, a diverging num_queues models the mispredicted read-back (pool-objects design D12).
        let mut observation = DpniObservation::project(cfg);
        if st.readback_drift {
            let bumped = if observation.num_queues.get() >= 2 {
                1
            } else {
                2
            };
            observation.num_queues = NumQueues::new(bumped).expect("1..=2 within the envelope");
        }
        st.dpnis.push(ObservedDpni {
            id,
            label: None,
            connected_to: None,
            mac: None,
            netdev: None,
            attributes: BTreeMap::new(),
            // Project the create's read-back so fake-vs-reconcile tests exercise cfg drift (7fv.2).
            cfg_observation: Some(observation),
        });
        // A root pool row too, read back by the root link pass (cross-dprc-links task 5.2); unplugged
        // on create, as the plug follows the connect (cross-dprc-links design D4).
        let root = st.root;
        st.pool_objects.push((
            root,
            fresh_row(ObjectRef::new(Family::Dpni, id.into_inner())),
        ));
        id
    }

    /// Debits the MC-global pool budget for one pool-family create (plan-rollback design D11):
    /// when a counter exists for `family`, a drained balance refuses the MC no-space status
    /// (0x8) the overcommit sim drives, else it decrements on the create. A family with no
    /// counter is unbudgeted and always creates, so every pre-existing test is untouched. The
    /// debit never touches `pool_objects`, so the census moves independently (ADR-0011).
    fn debit_global(&self, family: Family) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        if let Some(free) = st.global_free.get_mut(&family) {
            if *free <= 0 {
                return Err(Error::McStatus { status: 0x8 });
            }
            *free -= 1;
        }
        Ok(())
    }

    /// Seeds a pool object into `container` as if a prior run or bare restool had left it,
    /// so a test can inject an orphan the create verbs cannot mint — an unplugged foreign
    /// row a child population then prunes (pool-objects task 3.3). The ordinal advances the
    /// next-pool counter so a later create never collides.
    #[must_use]
    pub fn with_pool_object(self, container: DprcId, object: ObservedPoolObject) -> Self {
        {
            let mut st = self.state.borrow_mut();
            if object.object.ordinal() >= st.next_pool {
                st.next_pool = object.object.ordinal() + 1;
            }
            st.pool_objects.push((container, object));
        }
        self
    }

    /// Seeds a pool object a consumer draws that `dprc show` cannot reveal: `observe_pool`
    /// reports it `drawn: false` like restool, but the unplug probe (`dprc assign
    /// --plugged=0`) bounces `-EBUSY` — the in-use refusal that IS the drawn signal
    /// (pool-objects design D10). `object.drawn` is forced `false` so the row reads free to a
    /// census; the draw lives only in the hidden in-use set.
    #[must_use]
    pub fn with_in_use_pool_object(
        self,
        container: DprcId,
        mut object: ObservedPoolObject,
    ) -> Self {
        object.drawn = false;
        let objref = object.object;
        let backend = self.with_pool_object(container, object);
        backend.state.borrow_mut().in_use.insert(objref);
        backend
    }

    /// The create blocks handed to [`McControl::create_dpni`], in call order, so a test
    /// can assert the compiled cfg reached the backend verbatim (dpni-typestate task 4.1).
    #[must_use]
    pub fn created_cfgs(&self) -> Vec<(DpniId, DpniCfg)> {
        self.state.borrow().created_cfgs.clone()
    }

    /// The teardown-ordering audit trail (pool-objects design D10/D11): the VFIO unbind,
    /// child-dpni disconnect, and container destroy calls in issue order, so a prune test can
    /// assert the unbind and disconnect precede the destroy.
    #[must_use]
    pub fn audit(&self) -> Vec<String> {
        self.state.borrow().audit.clone()
    }

    /// Makes the next [`McControl::dprc_create`] refuse with `error` — a typed shim
    /// refusal (`Error::McStatus`/`Error::RestoolGuard`) — so tests exercise the refusal
    /// path (typed attribution, non-zero exit) without a board. One-shot: consumed on
    /// the first create.
    #[must_use]
    pub fn with_dprc_create_refusal(self, error: Error) -> Self {
        self.state.borrow_mut().refuse_dprc_create = Some(error);
        self
    }

    /// Makes every [`McControl::observe`] fail with the error `error` builds, so a test
    /// drives a board that cannot be observed (nested-cli task 4.1).
    #[must_use]
    pub fn with_observe_refusal(self, error: fn() -> Error) -> Self {
        self.state.borrow_mut().refuse_observe = Some(error);
        self
    }

    /// Makes every [`McControl::dpni_get_link_state`] fail with the error `error` builds, so a
    /// test drives a link that cannot be read (nested-cli task 5.2).
    #[must_use]
    pub fn with_link_state_refusal(self, error: fn() -> Error) -> Self {
        self.state.borrow_mut().refuse_link_state = Some(error);
        self
    }

    /// Makes every [`McControl::dprc_get_connection`] fail with the error `error` builds, so a
    /// test drives a connection that cannot be read (nested-cli task 5.2).
    #[must_use]
    pub fn with_connection_refusal(self, error: fn() -> Error) -> Self {
        self.state.borrow_mut().refuse_connection = Some(error);
        self
    }

    /// Makes every [`KernelControl::vfio_set_override`] fail with the error `error` builds, so a
    /// test drives a child handoff that fails (bead dpaa2-controlplane-zkxr.51).
    #[must_use]
    pub fn with_vfio_override_refusal(self, error: fn() -> Error) -> Self {
        self.state.borrow_mut().refuse_vfio_override = Some(error);
        self
    }

    /// Makes every [`KernelControl::vfio_bind`] fail with the error `error` builds, so a test
    /// drives a VFIO bind that stops after its override (object-mutations design D4).
    #[must_use]
    pub fn with_vfio_bind_refusal(self, error: fn() -> Error) -> Self {
        self.state.borrow_mut().refuse_vfio_bind = Some(error);
        self
    }

    /// Makes every [`McControl::dprc_connect`] record its edge as an accepted connect does and
    /// then fail with the error `error` builds: the board refuses a connect it still made (ADR-0009).
    #[must_use]
    pub fn with_connect_refusal_that_connects(self, error: fn() -> Error) -> Self {
        self.state.borrow_mut().refuse_connect_that_connects = Some(error);
        self
    }

    /// Makes every [`KernelControl::bind`] accepted without binding: the interface stays
    /// without a driver, as a probe the kernel defers leaves it.
    #[must_use]
    pub fn with_bind_that_does_not_bind(self) -> Self {
        self.state.borrow_mut().undone.insert(Undone::Bind);
        self
    }

    /// Makes every [`KernelControl::unbind`] accepted without unbinding: the driver stays bound.
    #[must_use]
    pub fn with_unbind_that_leaves_the_driver(self) -> Self {
        self.state.borrow_mut().undone.insert(Undone::Unbind);
        self
    }

    /// Makes every [`McControl::set_mac`] accepted without changing the MAC the interface reads.
    #[must_use]
    pub fn with_mac_set_that_does_not_take(self) -> Self {
        self.state.borrow_mut().undone.insert(Undone::MacSet);
        self
    }

    /// Makes every [`McControl::set_label`] accepted without changing the label the interface
    /// reads, on its observation and on its listing row.
    #[must_use]
    pub fn with_label_set_that_does_not_take(self) -> Self {
        self.state.borrow_mut().undone.insert(Undone::LabelSet);
        self
    }

    /// Makes every wire [`Primitive::SetLabel`] accepted without changing the label the
    /// object reads, the label act of a fake create included.
    #[must_use]
    pub fn with_wire_label_set_that_does_not_take(self) -> Self {
        self.state.borrow_mut().undone.insert(Undone::WireLabelSet);
        self
    }

    /// Makes every wire [`Primitive::Create`] refused with the MC no-space status, listing
    /// nothing; a fake create's create act is one.
    #[must_use]
    pub fn with_wire_create_refusal(self) -> Self {
        self.state.borrow_mut().refuse_wire_create = true;
        self
    }

    /// Makes every [`McControl::dprc_assign`] accepted without moving or plugging the object;
    /// every wire assign and plug rides it, a fake create's plug act included.
    #[must_use]
    pub fn with_assign_that_does_not_take(self) -> Self {
        self.state.borrow_mut().undone.insert(Undone::Assign);
        self
    }

    /// Makes every [`McControl::dprc_unassign`] accepted without returning the object.
    #[must_use]
    pub fn with_unassign_that_does_not_take(self) -> Self {
        self.state.borrow_mut().undone.insert(Undone::Unassign);
        self
    }

    /// Makes every edge family's connect, [`McControl::dprc_connect`] or a wire
    /// [`Primitive::Connect`] of a dpci pair, accepted without recording the edge.
    #[must_use]
    pub fn with_connect_that_does_not_take(self) -> Self {
        self.state.borrow_mut().undone.insert(Undone::Connect);
        self
    }

    /// Makes every edge family's disconnect, [`McControl::dprc_disconnect`] or a wire
    /// [`Primitive::Disconnect`] of a dpci, accepted without dropping the edge.
    #[must_use]
    pub fn with_disconnect_that_does_not_take(self) -> Self {
        self.state.borrow_mut().undone.insert(Undone::Disconnect);
        self
    }

    /// Makes every [`McControl::dprc_set_label`] accepted without changing the container's label.
    #[must_use]
    pub fn with_container_label_set_that_does_not_take(self) -> Self {
        self.state
            .borrow_mut()
            .undone
            .insert(Undone::ContainerLabelSet);
        self
    }

    /// Makes every [`KernelControl::vfio_set_override`] accepted without setting the override.
    #[must_use]
    pub fn with_driver_override_that_does_not_take(self) -> Self {
        self.state
            .borrow_mut()
            .undone
            .insert(Undone::DriverOverride);
        self
    }

    /// Makes every container bind, VFIO or kernel, accepted without binding the container.
    #[must_use]
    pub fn with_container_bind_that_does_not_bind(self) -> Self {
        self.state.borrow_mut().undone.insert(Undone::ContainerBind);
        self
    }

    /// Makes every container unbind, VFIO or generic, accepted without leaving the driver.
    #[must_use]
    pub fn with_container_unbind_that_leaves_the_driver(self) -> Self {
        self.state
            .borrow_mut()
            .undone
            .insert(Undone::ContainerUnbind);
        self
    }

    /// Makes every interface connect, [`McControl::connect_switch_port`] or
    /// [`McControl::connect_demux_port`], accepted without recording the edge.
    #[must_use]
    pub fn with_interface_connect_that_does_not_take(self) -> Self {
        self.state
            .borrow_mut()
            .undone
            .insert(Undone::InterfaceConnect);
        self
    }

    /// Makes every wire [`Primitive::Disconnect`] of an interface accepted without dropping the
    /// edge.
    #[must_use]
    pub fn with_interface_disconnect_that_does_not_take(self) -> Self {
        self.state
            .borrow_mut()
            .undone
            .insert(Undone::InterfaceDisconnect);
        self
    }

    /// Makes every [`KernelControl::unbind_current`] accepted without leaving the object's
    /// driver.
    #[must_use]
    pub fn with_object_unbind_that_leaves_the_driver(self) -> Self {
        self.state.borrow_mut().undone.insert(Undone::ObjectUnbind);
        self
    }

    /// Seeds the MC-global free counter for `family` (plan-rollback design D11): the second
    /// ledger a pool-family create debits, beside the census. EMPTY by default, so an unseeded
    /// family models no global budget and creates unlimited as today; a seeded `free` refuses
    /// the MC no-space status (0x8) once drained, and `pool_destroy` credits it back (bp moves
    /// symmetrically to the object, V-CEIL-1/V-DPRC-7; ADR-0011).
    #[must_use]
    pub fn with_global_pool(self, family: Family, free: i64) -> Self {
        self.state.borrow_mut().global_free.insert(family, free);
        self
    }

    /// The MC-global free count for `family`, or `None` when the family carries no counter
    /// (plan-rollback design D11). A test derives the capacity face's global row from this at
    /// runtime, never hardcoding the count (V-ROLLBACK-1 rev 3).
    #[must_use]
    pub fn global_free(&self, family: Family) -> Option<i64> {
        self.state.borrow().global_free.get(&family).copied()
    }

    /// Seeds the hardware offer [`McControl::read_inventory`] returns, so the
    /// compile path can be driven with a chosen board offer and no hardware
    /// (design D2; ADR-0002; bead gqf.19).
    #[must_use]
    pub fn with_inventory(self, inventory: Inventory) -> Self {
        self.state.borrow_mut().inventory = inventory;
        self
    }

    /// Seeds a child container at `id` as if a prior run or bare restool had created it,
    /// so tests can inject an orphan whose fingerprint [`McControl::dprc_create`] cannot
    /// produce — a partial mask, a voided label, or seeded residents. Feeds the
    /// dprc-encapsulation task 4.3 prune fixtures; the id advances the next-child counter
    /// so a later create never collides.
    #[must_use]
    pub fn with_container(self, id: DprcId, container: ObservedContainer) -> Self {
        {
            let mut st = self.state.borrow_mut();
            st.containers.insert(id, container);
            if id.into_inner() >= st.next_dprc {
                st.next_dprc = id.into_inner() + 1;
            }
        }
        self
    }

    /// Seeds a child dprc as VFIO-bound, the guard input the population pass reads back
    /// (pool-objects design D11; ADR-0017): `bound_driver` returns `driver`, so a bound
    /// child with pending residents is the typed drift refusal and a bound converged child
    /// skips the handoff, without running the bind verbs.
    #[must_use]
    pub fn with_bound_dprc(self, id: DprcId, driver: RawDriver) -> Self {
        self.state.borrow_mut().bound.insert(id, driver);
        self
    }

    /// Seeds `object` as bound to `driver`: [`KernelControl::driver_of`] reads it and
    /// [`McControl::destroy_dpsw`] and [`McControl::destroy_dpdmux`] refuse it until its unbind.
    #[must_use]
    pub fn with_bound_object(self, object: ObjectRef, driver: RawDriver) -> Self {
        self.state.borrow_mut().drivers.insert(object, driver);
        self
    }

    /// Seeds a root topology dpni verbatim, so a test can inject a labelled kernel interface
    /// or an empty-label DPL-born dpni the create verbs cannot mint — the fixtures the
    /// root-dpni prune classifies (pool-objects design D10/D11 one-label law). The id advances
    /// the next-index counter so a later create never collides.
    #[must_use]
    pub fn with_dpni(self, dpni: ObservedDpni) -> Self {
        {
            let mut st = self.state.borrow_mut();
            if dpni.id.into_inner() >= st.next_index {
                st.next_index = dpni.id.into_inner() + 1;
            }
            st.dpnis.push(dpni);
        }
        self
    }

    /// Sets how many observation ticks pass after connect before a PHY netdev
    /// appears, simulating the driver's asynchronous probe.
    #[must_use]
    pub fn with_bind_latency(self, ticks: u64) -> Self {
        self.state.borrow_mut().bind_latency = ticks;
        self
    }

    /// Makes every subsequent [`McControl::create_dpni`] read back a diverging
    /// `num_queues`, so a dpni this run creates looks like cfg drift on the next pass —
    /// the mispredicted projection the loop-breaker must refuse, not churn
    /// (pool-objects design D12).
    #[must_use]
    pub fn with_readback_drift(self) -> Self {
        self.state.borrow_mut().readback_drift = true;
        self
    }

    /// Registers a DPMAC with the given link type and burned-in MAC.
    #[must_use]
    pub fn with_dpmac(self, id: DpmacId, link_type: LinkType, mac: MacAddr) -> Self {
        self.state
            .borrow_mut()
            .dpmacs
            .insert(id, FakeDpmac { link_type, mac });
        self
    }

    /// Scripts a carrier reading for one [`CarrierSource`], answered by
    /// [`KernelControl::carrier`] (dpmac-typestate design D6). An unscripted source reads
    /// `NoObservable` (the driverless default).
    #[must_use]
    pub fn with_carrier(self, source: CarrierSource, up: bool) -> Self {
        self.state.borrow_mut().carriers.insert(source, up);
        self
    }

    /// Re-scripts (or clears, with `None`) a carrier reading between runs, so a test can prove
    /// a changed display never reaches the plan (dpmac-typestate design D6). Interior-mutable
    /// like the other `&self` reads, so the same backend drives two status passes.
    pub fn set_carrier(&self, source: CarrierSource, reading: Option<bool>) {
        let mut st = self.state.borrow_mut();
        match reading {
            Some(up) => {
                st.carriers.insert(source, up);
            }
            None => {
                st.carriers.remove(&source);
            }
        }
    }

    /// Re-scripts a dpmac's counter read-back between runs, so a test can prove a changed
    /// counter display never reaches the plan (dpmac-typestate design D4). Absent, the fake
    /// answers the default 28-row all-zero 10.39 vocabulary.
    pub fn set_counters(&self, dpmac: DpmacId, counters: CounterReadout) {
        self.state.borrow_mut().counters.insert(dpmac, counters);
    }

    /// Scripts the detail [`McControl::observe_dpseci`] reads back for one dpseci object, so a
    /// status-detail test drives the privileged Observed and the honest-unknown portal faces
    /// with no `/dev` node (dpseci-typestate task 4.1). An unscripted object reads a backend
    /// error, the fake's unknown-object arm.
    #[must_use]
    pub fn with_dpseci_detail(self, dpseci: ObjectRef, detail: DpseciDetail) -> Self {
        self.state
            .borrow_mut()
            .dpseci_details
            .insert(dpseci, detail);
        self
    }

    /// Seeds a dpseci row and its scripted detail into `container` in one call, as if a prior
    /// run or bare restool had left it — the fixture the census convergence judges
    /// (dpseci-typestate task 3.3). The row is plugged and stamped `label`; `detail` carries
    /// its own portal readout, so a test seeds a matching signature, a mismatching one, or the
    /// honest-unknown face the census reads as [`crate::plan::dpseci::ObservedSig::Unobservable`].
    /// The ordinal advances the next-pool counter so a later create never collides.
    #[must_use]
    pub fn with_dpseci_object(
        self,
        container: DprcId,
        object: ObjectRef,
        label: &ConstructName,
        detail: DpseciDetail,
    ) -> Self {
        {
            let mut st = self.state.borrow_mut();
            if object.ordinal() >= st.next_pool {
                st.next_pool = object.ordinal() + 1;
            }
            st.pool_objects.push((
                container,
                ObservedPoolObject {
                    object,
                    label: RawLabel::from(label.as_str()),
                    plugged: true,
                    drawn: false,
                },
            ));
            st.dpseci_details.insert(object, detail);
        }
        self
    }

    /// Scripts the detail [`McControl::observe_dpsw`] reads back for one dpsw object, so a census
    /// test drives the observed and honest-unknown faces with no `/dev` node (dpsw-typestate task
    /// 3.3). An unscripted object reads a backend error, the fake's unknown-object arm.
    #[must_use]
    pub fn with_dpsw_detail(self, dpsw: ObjectRef, detail: DpswDetail) -> Self {
        self.state.borrow_mut().dpsw_details.insert(dpsw, detail);
        self
    }

    /// Scripts the detail [`McControl::observe_dpdmux`] reads back for one dpdmux object
    /// (dpdmux-typestate task 5.2). An unscripted object reads a backend error.
    #[must_use]
    pub fn with_dpdmux_detail(self, dpdmux: ObjectRef, detail: DpdmuxDetail) -> Self {
        self.state
            .borrow_mut()
            .dpdmux_details
            .insert(dpdmux, detail);
        self
    }

    /// Seeds a dpsw row and its scripted detail into `container` in one call, as if a prior run
    /// or bare restool had left it — the fixture the dpsw-typestate task 3.3 census convergence
    /// judges. The row is plugged and stamped `label`; `detail` carries its own optional sig
    /// lines and options, so a test seeds a matching signature, a mismatching one, or the
    /// honest-unknown face the census reads as [`crate::plan::dpsw::ObservedFace::SigUnobservable`].
    /// The ordinal advances the next-pool counter so a later create never collides.
    #[must_use]
    pub fn with_dpsw_object(
        self,
        container: DprcId,
        object: ObjectRef,
        label: &ConstructName,
        detail: DpswDetail,
    ) -> Self {
        {
            let mut st = self.state.borrow_mut();
            if object.ordinal() >= st.next_pool {
                st.next_pool = object.ordinal() + 1;
            }
            st.pool_objects.push((
                container,
                ObservedPoolObject {
                    object,
                    label: RawLabel::from(label.as_str()),
                    plugged: true,
                    drawn: false,
                },
            ));
            st.dpsw_details.insert(object, detail);
        }
        self
    }

    /// Seeds an already-connected (and, for PHY, already-bound) DPNI, as if a prior
    /// run or the DPL had provisioned it. Used to test idempotence and foreign
    /// preservation.
    #[must_use]
    pub fn with_connected_dpni(self, dpni: DpniId, dpmac: DpmacId) -> Self {
        {
            let mut st = self.state.borrow_mut();
            let mac = st.dpmacs.get(&dpmac).map(|m| m.mac);
            let netdev = match st.dpmacs.get(&dpmac).map(|m| m.link_type) {
                Some(LinkType::Phy) => Some(netdev_name(dpni)),
                _ => None,
            };
            st.dpnis.push(ObservedDpni {
                id: dpni,
                label: None,
                connected_to: Some(dpmac),
                mac,
                netdev,
                attributes: BTreeMap::new(),
                cfg_observation: None,
            });
            if dpni.into_inner() >= st.next_index {
                st.next_index = dpni.into_inner() + 1;
            }
        }
        self
    }

    /// Returns the netdev name of the DPNI connected to `dpmac`, if visible now.
    /// Test convenience for asserting the rename target.
    #[must_use]
    pub fn netdev_for_dpmac(&self, dpmac: DpmacId) -> Option<String> {
        let st = self.state.borrow();
        let dpni = st.dpnis.iter().find(|d| d.connected_to == Some(dpmac))?;
        Self::visible_netdev(&st, dpni)
    }

    fn visible_netdev(st: &FakeState, dpni: &ObservedDpni) -> Option<String> {
        if st.unbound.contains(&dpni.id) {
            return None;
        }
        let dpmac = dpni.connected_to?;
        let fm = st.dpmacs.get(&dpmac)?;
        if fm.link_type != LinkType::Phy {
            return None;
        }
        let ready = st.ready_at.get(&dpni.id).copied().unwrap_or(0);
        if st.tick >= ready {
            Some(netdev_name(dpni.id))
        } else {
            None
        }
    }
}

impl Default for FakeBackend {
    fn default() -> Self {
        Self::new()
    }
}

/// Folds the container's homed pool rows into its observed residents: a real `dprc show`
/// lists every homed object with its plugged column, so the observation face must surface
/// what the eviction law unplugs — a `dprc_destroy` refusal over a plugged pool resident
/// without the matching row is a fake-fidelity split (pool-objects design D11; ADR-0007
/// §3). Origin is `None` — restool cannot observe who created the object — and a seeded
/// resident entry wins over a merged one.
fn merge_pool_residents(
    container: DprcId,
    pool_objects: &[(DprcId, ObservedPoolObject)],
    observed: &mut ObservedContainer,
) {
    for (_, object) in pool_objects.iter().filter(|(c, _)| *c == container) {
        observed
            .residents
            .entry(object.object)
            .or_insert(ObservedResident {
                origin: None,
                plugged: object.plugged,
            });
    }
}

impl McControl for FakeBackend {
    fn root(&self) -> DprcId {
        self.state.borrow().root
    }

    fn observe(&self) -> Result<ObservedTopology, Error> {
        let mut st = self.state.borrow_mut();
        if let Some(error) = st.refuse_observe {
            return Err(error());
        }
        st.tick += 1;

        let dpmacs = st
            .dpmacs
            .iter()
            .map(|(id, m)| ObservedDpmac {
                id: *id,
                link_type: m.link_type,
                mac: Some(m.mac),
            })
            .collect();

        // MC observe reports objects and edges but not netdevs; the shell enriches
        // netdev via KernelControl. We still fill netdev here for backends that use
        // the fake standalone in reconcile tests.
        let dpnis = st
            .dpnis
            .iter()
            .map(|d| ObservedDpni {
                netdev: Self::visible_netdev(&st, d),
                ..d.clone()
            })
            .collect();

        Ok(ObservedTopology { dpnis, dpmacs })
    }

    fn read_inventory(&self) -> Result<Inventory, Error> {
        Ok(self.state.borrow().inventory.clone())
    }

    /// The built-for firmware; a dpaa2-mc test ties this literal to its pin.
    fn firmware_version(&self) -> Result<McFirmwareVersion, Error> {
        Ok(McFirmwareVersion {
            major: 10,
            minor: 39,
            revision: 0,
        })
    }

    fn observe_dpmac(&self, dpmac: DpmacId) -> Result<DpmacObservation, Error> {
        let st = self.state.borrow();
        let Some(m) = st.dpmacs.get(&dpmac) else {
            return Err(Error::Backend(format!("fake: no dpmac {dpmac}")));
        };
        let link_type: dpmac::LinkType = m.link_type.into();
        let mac = m.mac;
        // Default readout: the reference row count all-zero under placeholder names (verbatim
        // names live in the shim, ADR-0018; immaterial — counters never reconcile, design D4).
        let counters = st.counters.get(&dpmac).cloned().unwrap_or_else(|| {
            CounterReadout::Vocabulary(
                (0..dpmac::DPMAC_1039_COUNTER_ROWS)
                    .map(|i| (format!("counter-{i}"), CounterRead::Known(0)))
                    .collect(),
            )
        });
        Ok(DpmacObservation {
            eth_if: EthIf::OtherSerdesProtocol,
            link_type,
            mac,
            max_rate: 10_000,
            counters,
        })
    }

    // Scripted per object; an unscripted dpseci is a backend error (the unknown-object arm,
    // the dpmac `observe_dpmac` precedent). The scripted detail carries its own portal
    // readout, so a test feeds the Observed and the honest-unknown faces alike (dpseci-typestate task 4.1).
    fn observe_dpseci(&self, _container: DprcId, dpseci: ObjectRef) -> Result<DpseciDetail, Error> {
        self.state
            .borrow()
            .dpseci_details
            .get(&dpseci)
            .cloned()
            .ok_or_else(|| Error::Backend(format!("fake: no dpseci {dpseci}")))
    }

    // Labelled before any read, unplugged: the plug follows the connect (ADR-0010 §4).
    fn create_dpni(
        &self,
        label: &crate::core::types::ConstructName,
        cfg: &DpniCfg,
    ) -> Result<DpniId, Error> {
        let root = self.state.borrow().root;
        let object = self.issue_create(DpniCreate::new(root, label, cfg.clone(), false))?;
        Ok(DpniId::new(object.ordinal()))
    }

    // A bare child dpni is a plugged, stamped pool row in `container`, so
    // `observe_pool(Some(child), Dpni)` reads it back — the dpni half of a child
    // population (pool-objects task 3.3). No dependency chain and no connect, matching
    // the shim's bare create; the id follows the pool ordinal.
    fn create_dpni_in(
        &self,
        container: DprcId,
        cfg: &DpniCfg,
        label: &ConstructName,
    ) -> Result<DpniId, Error> {
        let object = self.issue_create(DpniCreate::new(container, label, cfg.clone(), true))?;
        Ok(DpniId::new(object.ordinal()))
    }

    fn connect(&self, dpni: DpniId, dpmac: DpmacId) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        let tick = st.tick;
        let latency = st.bind_latency;
        let inherited = st.dpmacs.get(&dpmac).map(|m| m.mac);
        let obj = st
            .dpnis
            .iter_mut()
            .find(|d| d.id == dpni)
            .ok_or_else(|| Error::Backend(format!("{dpni} does not exist")))?;
        obj.connected_to = Some(dpmac);
        // A connected DPNI inherits the DPMAC's MAC (board-verified).
        if obj.mac.is_none() {
            obj.mac = inherited;
        }
        st.ready_at.insert(dpni, tick + latency);
        Ok(())
    }

    // Records the ancestor-connect edge; a same-peer re-connect is the idempotent no-op, an end held
    // by a DIFFERENT peer refuses raw (pool-objects design D11; link-hardening design D2 — the MC is
    // the refusal authority). A dpni↔dpni wire is symmetric, so the reverse edge mirrors too (cross-dprc-links task 5.2).
    fn dprc_connect(&self, ancestor: DprcId, dpni: DpniId, peer: ObjectRef) -> Result<(), Error> {
        self.home(Some(ancestor))?;
        let mut st = self.state.borrow_mut();
        if st.undone.contains(&Undone::Connect) {
            return Ok(());
        }
        if let Some(&held) = st.endpoints.get(&dpni)
            && held != peer
        {
            return Err(Error::Backend(format!(
                "{dpni} is already connected to {held}"
            )));
        }
        if peer.family() == Family::Dpni {
            let peer_dpni = DpniId::new(peer.ordinal());
            let back = ObjectRef::new(Family::Dpni, dpni.into_inner());
            if let Some(&held) = st.endpoints.get(&peer_dpni)
                && held != back
            {
                return Err(Error::Backend(format!(
                    "{peer_dpni} is already connected to {held}"
                )));
            }
        }
        st.endpoints.insert(dpni, peer);
        if peer.family() == Family::Dpni {
            st.endpoints.insert(
                DpniId::new(peer.ordinal()),
                ObjectRef::new(Family::Dpni, dpni.into_inner()),
            );
        }
        if let Some(error) = st.refuse_connect_that_connects {
            return Err(error());
        }
        Ok(())
    }

    // A recorded child-dpni edge, else a root dpni's `connected_to` as a dpmac ref, else None.
    fn dprc_get_connection(&self, dpni: DpniId) -> Result<Option<ObjectRef>, Error> {
        let st = self.state.borrow();
        if let Some(error) = st.refuse_connection {
            return Err(error());
        }
        if let Some(&peer) = st.endpoints.get(&dpni) {
            return Ok(Some(peer));
        }
        Ok(st
            .dpnis
            .iter()
            .find(|d| d.id == dpni)
            .and_then(|d| d.connected_to)
            .map(|m| ObjectRef::new(Family::Dpmac, m.into_inner())))
    }

    // An unbound board never leaves link-down: link-up is the consumer's to grant (DPCI-I5 analog).
    fn dpni_get_link_state(&self, _dpni: DpniId) -> Result<LinkState, Error> {
        if let Some(error) = self.state.borrow().refuse_link_state {
            return Err(error());
        }
        Ok(LinkState::Down)
    }

    fn set_mac(&self, dpni: DpniId, mac: MacAddr) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        let takes = !st.undone.contains(&Undone::MacSet);
        let obj = st
            .dpnis
            .iter_mut()
            .find(|d| d.id == dpni)
            .ok_or_else(|| Error::Backend(format!("{dpni} does not exist")))?;
        if takes {
            obj.mac = Some(mac);
        }
        Ok(())
    }

    fn set_label(
        &self,
        dpni: DpniId,
        label: &crate::core::types::ConstructName,
    ) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        let takes = !st.undone.contains(&Undone::LabelSet);
        let obj = st
            .dpnis
            .iter_mut()
            .find(|d| d.id == dpni)
            .ok_or_else(|| Error::Backend(format!("{dpni} does not exist")))?;
        if !takes {
            return Ok(());
        }
        obj.label = Some(label.clone());
        // Reports read the label on the listing row too.
        let object = ObjectRef::new(Family::Dpni, dpni.into_inner());
        if let Some((_, row)) = st
            .pool_objects
            .iter_mut()
            .find(|(_, row)| row.object == object)
        {
            row.label = RawLabel::from(label.as_str());
        }
        Ok(())
    }

    fn dprc_disconnect(&self, ancestor: DprcId, dpni: DpniId) -> Result<(), Error> {
        self.home(Some(ancestor))?;
        let mut st = self.state.borrow_mut();
        st.audit.push(format!("disconnect:{dpni}"));
        if st.undone.contains(&Undone::Disconnect) {
            return Ok(());
        }
        // A child dpni is a pool row whose edge lives in `endpoints`, not `connected_to`
        // (pool-objects design D11): clear both faces so the DPNI-I9 disconnect reaches it.
        // A dpni↔dpni wire is symmetric: the peer's mirror edge drops too, so both ends read None (cross-dprc-links task 5.2).
        let removed_peer = st.endpoints.remove(&dpni);
        if let Some(peer) = removed_peer
            && peer.family() == Family::Dpni
        {
            st.endpoints.remove(&DpniId::new(peer.ordinal()));
        }
        let child_edge = removed_peer.is_some();
        if let Some(obj) = st.dpnis.iter_mut().find(|d| d.id == dpni) {
            obj.connected_to = None;
            obj.netdev = None;
            st.ready_at.remove(&dpni);
        } else if !child_edge {
            return Err(Error::Backend(format!("{dpni} does not exist")));
        }
        Ok(())
    }

    fn destroy(&self, dpni: DpniId) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        st.audit.push(format!("destroy:{dpni}"));
        st.dpnis.retain(|d| d.id != dpni);
        st.ready_at.remove(&dpni);
        // The edge drops atomically with the endpoint (V-LINK-6 rev 1): the peer's mirror reads None too.
        if let Some(peer) = st.endpoints.remove(&dpni)
            && peer.family() == Family::Dpni
        {
            st.endpoints.remove(&DpniId::new(peer.ordinal()));
        }
        // A destroyed root dpni leaves the root pool, so observe_pool(None, Dpni) omits it (V-LINK-6 rev 1).
        let gone = ObjectRef::new(Family::Dpni, dpni.into_inner());
        st.pool_objects.retain(|(_, o)| o.object != gone);
        // A destroyed consumer releases the pool draws it held (pool-objects design D10 teardown
        // walk): the fake models one consumer, so its teardown clears the hidden in-use set.
        // ponytail: whole-set clear, per-consumer draw tracking if a test needs it.
        st.in_use.clear();
        Ok(())
    }

    fn observe_containers(&self) -> Result<BTreeMap<DprcId, ObservedContainer>, Error> {
        let st = self.state.borrow();
        let mut containers = st.containers.clone();
        for (id, observed) in &mut containers {
            merge_pool_residents(*id, &st.pool_objects, observed);
        }
        Ok(containers)
    }

    // Per-candidate re-observation is a map lookup here; `None` is honest absence (dpni-typestate design D5).
    fn observe_container(&self, id: DprcId) -> Result<Option<ObservedContainer>, Error> {
        let st = self.state.borrow();
        let Some(mut observed) = st.containers.get(&id).cloned() else {
            return Ok(None);
        };
        merge_pool_residents(id, &st.pool_objects, &mut observed);
        Ok(Some(observed))
    }

    // `dprc_create` mints a fresh, unplugged child container and records it so a
    // subsequent [`observe_containers`] re-queries it (the create-then-reobserve loop,
    // DPRC-I6). A created DPRC reads back on the [`ContainerState::Created`] (unplugged)
    // face with its create-time mask (the whole mutation — restool cannot plug a DPRC).
    fn dprc_create(
        &self,
        parent: DprcId,
        options: crate::families::dprc::Options,
        label: &crate::core::types::ConstructName,
    ) -> Result<DprcId, Error> {
        let mut st = self.state.borrow_mut();
        if let Some(error) = st.refuse_dprc_create.take() {
            return Err(error);
        }
        // Children are created under the root only: nested containers are not modelled.
        if parent != st.root {
            return Err(not_held(parent));
        }
        let id = DprcId::new(st.next_dprc);
        st.next_dprc += 1;
        // The parent lists the new child unplugged, as `dprc show` does (object-mutations design D2).
        st.pool_objects.push((
            parent,
            ObservedPoolObject {
                object: ObjectRef::new(Family::Dprc, id.into_inner()),
                label: RawLabel::from(label.as_str()),
                plugged: false,
                drawn: false,
            },
        ));
        st.containers.insert(
            id,
            ObservedContainer {
                state: ContainerState::Created,
                options,
                label: label.clone(),
                placement: Container::Root,
                residents: BTreeMap::new(),
            },
        );
        Ok(id)
    }

    // A plugged resident — seeded, or a pool object homed in the container — bounces destroy
    // `-EBUSY` (MC `0xa`); the eviction law unplugs first (ADR-0007 §3; ADR-0020 §3).
    fn dprc_destroy(&self, container: DprcId) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        let seeded_resident = st
            .containers
            .get(&container)
            .is_some_and(|observed| observed.residents.values().any(|r| r.plugged));
        let pool_resident = st
            .pool_objects
            .iter()
            .any(|(c, o)| *c == container && o.plugged);
        if seeded_resident || pool_resident {
            return Err(Error::McStatus { status: 0xa });
        }
        st.audit.push(format!("dprc_destroy:{container}"));
        st.containers.remove(&container);
        // The destroyed container takes its resident pool rows with it (pool-objects design D11).
        st.pool_objects.retain(|(c, _)| *c != container);
        // Its parent no longer lists it.
        let listed = ObjectRef::new(Family::Dprc, container.into_inner());
        st.pool_objects.retain(|(_, row)| row.object != listed);
        Ok(())
    }

    // `--plugged=0` is the reclaim unplug probe: the MC refuses it `-EBUSY` (`0xa`) when the object is drawn — the in-use refusal IS the drawn signal (pool-objects design D10).
    fn dprc_assign(
        &self,
        container: DprcId,
        object: ObjectRef,
        child: Option<DprcId>,
        plugged: Option<bool>,
    ) -> Result<(), Error> {
        self.home(Some(container))?;
        if let Some(child) = child {
            self.home(Some(child))?;
        }
        let mut st = self.state.borrow_mut();
        if st.undone.contains(&Undone::Assign) {
            return Ok(());
        }
        // The plug runs before the move, so a refused plug leaves the row where it was:
        // restool carries both as one command (object-mutations task 1.2).
        if let Some(plugged) = plugged {
            // The dpsw and dpdmux plugs are audited so a create test asserts each lands last, after
            // the port connects (dpsw-typestate task 6.4; bead dpaa2-controlplane-17y.28).
            // The network interface plug is audited so a connect test counts it (object-mutations task 4.2.2).
            if object.family() == Family::Dpsw && plugged {
                st.audit.push(format!("plug_dpsw:{object}"));
            }
            if object.family() == Family::Dpni && plugged {
                st.audit.push(format!("plug_dpni:{object}"));
            }
            if object.family() == Family::Dpdmux {
                if plugged {
                    st.audit.push(format!("plug_dpdmux:{object}"));
                }
                // The scripted read-back follows, as the demux connect arm does.
                if let Some(detail) = st.dpdmux_details.get_mut(&object) {
                    detail.plugged = Some(plugged);
                }
            }
            let in_use = st.in_use.contains(&object);
            if let Some((holder, obj)) =
                st.pool_objects.iter_mut().find(|(_, o)| o.object == object)
            {
                if *holder != container {
                    return Err(Error::Backend(format!(
                        "fake: {container} does not hold {object}"
                    )));
                }
                if !plugged && (obj.drawn || in_use) {
                    return Err(Error::McStatus { status: 0xa });
                }
                obj.plugged = plugged;
            }
        }
        // A row homed elsewhere is left alone, so tests that seed objects elsewhere keep today's no-op.
        if let Some(child) = child
            && let Some((holder, _)) = st
                .pool_objects
                .iter_mut()
                .find(|(holder, row)| *holder == container && row.object == object)
        {
            *holder = child;
        }
        Ok(())
    }

    fn dprc_unassign(&self, parent: DprcId, child: DprcId, object: ObjectRef) -> Result<(), Error> {
        self.home(Some(parent))?;
        self.home(Some(child))?;
        let mut st = self.state.borrow_mut();
        if st.undone.contains(&Undone::Unassign) {
            return Ok(());
        }
        if let Some((holder, _)) = st
            .pool_objects
            .iter_mut()
            .find(|(holder, row)| *holder == child && row.object == object)
        {
            *holder = parent;
        }
        Ok(())
    }

    // The label reads back on the container, as `observe_container` shows it; both config
    // calls are audited so a test asserts their order (object-mutations design D1).
    fn dprc_set_label(
        &self,
        container: DprcId,
        label: &crate::core::types::ConstructName,
    ) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        st.audit.push(format!("dprc_set_label:{container}"));
        if st.undone.contains(&Undone::ContainerLabelSet) {
            return Ok(());
        }
        if let Some(observed) = st.containers.get_mut(&container) {
            observed.label = label.clone();
        }
        Ok(())
    }

    // No backend reads the lock back, so the fake shows no more than a board: the call is
    // audited and changes nothing (object-mutations design D2).
    fn dprc_set_locked(&self, child: DprcId, _locked: bool) -> Result<(), Error> {
        self.state
            .borrow_mut()
            .audit
            .push(format!("dprc_set_locked:{child}"));
        Ok(())
    }

    // The pool verbs create in `container` (None ⇒ root) in the reconciler's order, so
    // `observe_pool` reads each back stamped, plugged and undrawn (pool-objects task 3.1; draw seeded separately, design D10).
    fn dpbp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.issue_create(LegacyDpbpCreate::new(self.container(container), label))
    }

    fn dpmcp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.issue_create(LegacyDpmcpCreate::new(self.container(container), label))
    }

    fn dpcon_create(
        &self,
        container: Option<DprcId>,
        priorities: Priorities,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let verb = LegacyDpconCreate::new(self.container(container), label, priorities);
        self.issue_create(verb)
    }

    fn dpio_create(
        &self,
        container: Option<DprcId>,
        cfg: DpioCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.issue_create(LegacyDpioCreate::new(self.container(container), label, cfg))
    }

    // Removing the row credits the MC-global counter back when the family carries one, the
    // symmetric move bp proves (plan-rollback design D11; V-CEIL-1/V-DPRC-7).
    fn pool_destroy(&self, object: &ObjectRef) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        st.pool_objects.retain(|(_, o)| &o.object != object);
        st.wire_shapes.remove(object);
        if let Some(free) = st.global_free.get_mut(&object.family()) {
            *free += 1;
        }
        Ok(())
    }

    // A created dpseci is a plugged, stamped pool row plus a recorded detail, so the census
    // converges on a second pass (dpseci-typestate task 3.3).
    fn create_dpseci_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpseciCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let verb = LegacyDpseciCreate::new(self.container(container), label, cfg.clone());
        self.issue_create(verb)
    }

    // Removes the object from the pool rows and detail map, auditing like the dpni destroy (dpseci-typestate task 3.3).
    fn destroy_dpseci(&self, _container: Option<DprcId>, dpseci: &ObjectRef) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        st.audit.push(format!("destroy:{dpseci}"));
        st.pool_objects.retain(|(_, o)| &o.object != dpseci);
        st.dpseci_details.remove(dpseci);
        st.wire_shapes.remove(dpseci);
        Ok(())
    }

    // Scripted per object; an unscripted dpsw is a backend error, the dpseci observe arm
    // (dpsw-typestate task 3.3). The scripted detail carries its own sig lines and options, so a
    // test feeds the observed and honest-unknown faces alike.
    fn observe_dpsw(&self, _container: DprcId, dpsw: ObjectRef) -> Result<DpswDetail, Error> {
        self.state
            .borrow()
            .dpsw_details
            .get(&dpsw)
            .cloned()
            .ok_or_else(|| Error::Backend(format!("fake: no dpsw {dpsw}")))
    }

    // A created dpsw is an UNPLUGGED, stamped pool row plus a recorded detail synthesized from
    // the cfg, matching the restool contract: create+stamp, then the reconciler plugs last
    // (`docs/baseline/dpsw.md` "Lifecycle ordering"). The plug rides `dprc_assign(..., Some(true))`.
    fn create_dpsw_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpswCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.issue_create(DpswCreate::new(
            self.container(container),
            label,
            cfg.clone(),
        ))
    }

    // Records the switch-port edge on the dpsw's detail so a later observe_dpsw reflects the
    // connected interface, and audits the ordered call so a create test asserts create → connects
    // → plug (dpsw-typestate task 6.4). An unscripted dpsw is tolerated (no detail to annotate).
    fn connect_switch_port(
        &self,
        ancestor: DprcId,
        dpsw: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.home(Some(ancestor))?;
        let mut st = self.state.borrow_mut();
        st.audit
            .push(format!("connect_switch_port:{dpsw}.{ifx}->{peer}"));
        if let Some(count) = st
            .dpsw_details
            .get(&dpsw)
            .and_then(|detail| detail.num_ifs)
            .map(|num_ifs| u32::from(num_ifs.get()))
            .filter(|count| ifx >= *count)
        {
            return Err(no_interface(dpsw, ifx, count));
        }
        if st.undone.contains(&Undone::InterfaceConnect) {
            return Ok(());
        }
        if let Some(detail) = st.dpsw_details.get_mut(&dpsw) {
            detail
                .ifaces
                .insert(ifx, switch_interface(DpswIfFace::Connected(peer)));
        }
        Ok(())
    }

    // Removes the object from the pool rows and detail map, auditing like the dpseci destroy (dpsw-typestate task 3.3).
    // A bound switch is refused as the portal refuses it.
    fn destroy_dpsw(&self, _container: Option<DprcId>, dpsw: &ObjectRef) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        if let Some(driver) = st.drivers.get(dpsw) {
            return Err(Error::RestoolGuard {
                detail: format!(
                    "{dpsw} cannot be destroyed because it is bound to driver {}",
                    driver.as_str()
                ),
            });
        }
        st.audit.push(format!("destroy:{dpsw}"));
        st.pool_objects.retain(|(_, o)| &o.object != dpsw);
        st.dpsw_details.remove(dpsw);
        Ok(())
    }

    // Scripted per object; an unscripted dpdmux is a backend error, the dpsw observe arm
    // (dpdmux-typestate task 5.2).
    fn observe_dpdmux(&self, _container: DprcId, dpdmux: ObjectRef) -> Result<DpdmuxDetail, Error> {
        self.state
            .borrow()
            .dpdmux_details
            .get(&dpdmux)
            .cloned()
            .ok_or_else(|| Error::Backend(format!("fake: no dpdmux {dpdmux}")))
    }

    // A created dpdmux is an UNPLUGGED, stamped pool row plus a detail synthesized from the cfg,
    // the dpsw create's bookkeeping (dpdmux-typestate task 5.1; object-mutations task 3.4).
    fn create_dpdmux_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpdmuxCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.issue_create(DpdmuxCreate::new(self.container(container), label, *cfg))
    }

    // Removes the object from the pool rows and detail map, auditing like the dpsw destroy
    // (dpdmux-typestate task 5.1). A bound demux is refused as a bound switch is.
    fn destroy_dpdmux(&self, _container: Option<DprcId>, dpdmux: &ObjectRef) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        if let Some(driver) = st.drivers.get(dpdmux) {
            return Err(Error::RestoolGuard {
                detail: format!(
                    "{dpdmux} cannot be destroyed because it is bound to driver {}",
                    driver.as_str()
                ),
            });
        }
        st.audit.push(format!("destroy:{dpdmux}"));
        st.pool_objects.retain(|(_, o)| &o.object != dpdmux);
        st.dpdmux_details.remove(dpdmux);
        Ok(())
    }

    // Records the demux-port edge on the scripted detail and audits the call, the dpsw connect
    // arm's bookkeeping (dpdmux-typestate task 4.2). An unscripted dpdmux is tolerated.
    fn connect_demux_port(
        &self,
        ancestor: DprcId,
        dpdmux: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.home(Some(ancestor))?;
        let mut st = self.state.borrow_mut();
        st.audit
            .push(format!("connect_demux_port:{dpdmux}.{ifx}->{peer}"));
        if let Some(num_ifs) = st
            .dpdmux_details
            .get(&dpdmux)
            .and_then(|detail| detail.num_ifs)
            .filter(|num_ifs| ifx > *num_ifs)
        {
            return Err(no_interface(dpdmux, ifx, num_ifs + 1));
        }
        if st.undone.contains(&Undone::InterfaceConnect) {
            return Ok(());
        }
        if let Some(detail) = st.dpdmux_details.get_mut(&dpdmux) {
            detail
                .ifaces
                .insert(ifx, demux_interface(DpswIfFace::Connected(peer)));
        }
        Ok(())
    }

    fn observe_pool(
        &self,
        container: Option<DprcId>,
        family: Family,
    ) -> Result<Vec<ObservedPoolObject>, Error> {
        let st = self.state.borrow();
        let want = container.unwrap_or(st.root);
        Ok(st
            .pool_objects
            .iter()
            .filter(|(c, o)| *c == want && o.object.family() == family)
            .map(|(_, o)| o.clone())
            .collect())
    }

    // In family order, as one pool read per family gives them (nested-cli task 4.1.1).
    fn observe_objects(&self, container: Option<DprcId>) -> Result<Vec<ObservedPoolObject>, Error> {
        let st = self.state.borrow();
        let want = container.unwrap_or(st.root);
        let mut rows: Vec<ObservedPoolObject> = st
            .pool_objects
            .iter()
            .filter(|(c, _)| *c == want)
            .map(|(_, o)| o.clone())
            .collect();
        rows.sort_by_key(|row| row.object.family());
        Ok(rows)
    }
}

/// The fake carries no frames, so every drain is empty (ADR-0027).
impl CaptureSource for FakeBackend {
    fn drain_captures(&self) -> Vec<Capture> {
        Vec::new()
    }
}

/// The fake reads the DPL-born dprtc.0, which every reference board holds (ruling
/// R-7.1-4 on bead dpaa2-controlplane-lvt1.16), and the tier-C objects the backend contract
/// suite reads: dpci.0 and dpci.1 peered with the link up, dpci.3 with no peer and the link
/// down, dpdcei.0 and dpdcei.1 with both engines, and dpdmai.0; dpci.5 answers every read as
/// absent. An object a wire create made answers from its create shape instead. Every other
/// probe is not carried.
impl WireRead for FakeBackend {
    fn read(&self, probe: &Probe) -> Result<Readback, Error> {
        if let Some(read) = self.created_read(probe) {
            return Ok(read);
        }
        match probe {
            Probe::DpciAttributes { dpci } if matches!(dpci.ordinal(), 0 | 1 | 3) => {
                Ok(Readback::DpciAttributes(DpciAttributes {
                    id: Some(dpci.ordinal()),
                    num_priorities: Some(if dpci.ordinal() == 3 { 1 } else { 2 }),
                }))
            }
            Probe::DpciPeer { dpci } if matches!(dpci.ordinal(), 0 | 1) => {
                Ok(Readback::DpciPeer(Some(DpciPeer::Connected {
                    id: 1 - dpci.ordinal(),
                    num_priorities: Some(2),
                })))
            }
            Probe::DpciPeer { dpci } if dpci.ordinal() == 3 => {
                Ok(Readback::DpciPeer(Some(DpciPeer::NoPeer)))
            }
            Probe::DpciLinkState { dpci } if matches!(dpci.ordinal(), 0 | 1 | 3) => {
                Ok(Readback::DpciLinkState(Some(dpci.ordinal() != 3)))
            }
            Probe::DpciAttributes { dpci } if dpci.ordinal() == 5 => {
                Ok(Readback::DpciAttributes(DpciAttributes {
                    id: Some(5),
                    num_priorities: None,
                }))
            }
            Probe::DpciPeer { dpci } if dpci.ordinal() == 5 => Ok(Readback::DpciPeer(None)),
            Probe::DpciLinkState { dpci } if dpci.ordinal() == 5 => {
                Ok(Readback::DpciLinkState(None))
            }
            Probe::DpdceiAttributes { dpdcei } if dpdcei.ordinal() <= 1 => {
                Ok(Readback::DpdceiAttributes(DpdceiAttributes {
                    id: Some(dpdcei.ordinal()),
                    engine: Some(if dpdcei.ordinal() == 0 {
                        Engine::Compression
                    } else {
                        Engine::Decompression
                    }),
                }))
            }
            Probe::DpdmaiAttributes { dpdmai } if dpdmai.ordinal() == 0 => {
                Ok(Readback::DpdmaiAttributes(DpdmaiAttributes {
                    id: Some(0),
                    num_priorities: Some(2),
                    num_queues: Some(4),
                    options: Some(0x1),
                }))
            }
            Probe::DprtcAttributes { dprtc } if dprtc.ordinal() == 0 => {
                Ok(Readback::DprtcAttributes(DprtcAttributes {
                    id: Some(0),
                    version: Some((2, 0)),
                }))
            }
            _ => Err(Error::NotCarried {
                method: "fake wire read",
            }),
        }
    }
}

impl FakeBackend {
    /// What `probe` reads of an object a wire create made, from the shape it was created with:
    /// a dpci with the peer a wire connect gave it, or none, and its link down, a dpdmai with two priorities and no option set,
    /// and a dprtc as the board's own clock reads; `None` for any other object.
    fn created_read(&self, probe: &Probe) -> Option<Readback> {
        let object = match probe {
            Probe::DpciAttributes { dpci }
            | Probe::DpciPeer { dpci }
            | Probe::DpciLinkState { dpci } => dpci,
            Probe::DpdceiAttributes { dpdcei } => dpdcei,
            Probe::DpdmaiAttributes { dpdmai } => dpdmai,
            Probe::DprtcAttributes { dprtc } => dprtc,
            _ => return None,
        };
        let id = Some(object.ordinal());
        let state = self.state.borrow();
        Some(match (probe, state.wire_shapes.get(object)?) {
            (Probe::DpciAttributes { .. }, CreateShape::Dpci(priorities)) => {
                Readback::DpciAttributes(DpciAttributes {
                    id,
                    num_priorities: Some(priorities.get()),
                })
            }
            // A wired dpci reads its own count as the peer's, as the board does
            // (`docs/baseline/dpci.md` unknown 5).
            (Probe::DpciPeer { .. }, CreateShape::Dpci(priorities)) => {
                let peer = state.wires.iter().find_map(|(a, b)| {
                    if a.object() == *object {
                        Some(b.object())
                    } else if b.object() == *object {
                        Some(a.object())
                    } else {
                        None
                    }
                });
                Readback::DpciPeer(Some(peer.map_or(DpciPeer::NoPeer, |peer| {
                    DpciPeer::Connected {
                        id: peer.ordinal(),
                        num_priorities: Some(priorities.get()),
                    }
                })))
            }
            (Probe::DpciLinkState { .. }, CreateShape::Dpci(_)) => {
                Readback::DpciLinkState(Some(false))
            }
            (Probe::DpdceiAttributes { .. }, CreateShape::Dpdcei(configuration)) => {
                Readback::DpdceiAttributes(DpdceiAttributes {
                    id,
                    engine: Some(configuration.engine),
                })
            }
            (Probe::DpdmaiAttributes { .. }, CreateShape::Dpdmai(configuration)) => {
                Readback::DpdmaiAttributes(DpdmaiAttributes {
                    id,
                    num_priorities: Some(2),
                    num_queues: Some(configuration.num_queues.get()),
                    options: Some(0),
                })
            }
            (Probe::DprtcAttributes { .. }, CreateShape::Dprtc) => {
                Readback::DprtcAttributes(DprtcAttributes {
                    id,
                    version: Some((2, 0)),
                })
            }
            _ => return None,
        })
    }

    // Each act the fake's McControl already performs is delegated to it, so state and
    // scripted refusals have one source (object-mutations design D1).
    #[allow(clippy::too_many_lines)] // one arm per primitive
    fn take(&self, step: &Primitive) -> Result<Applied, Error> {
        match step {
            Primitive::CreateContainer { parent, .. } => self
                .dprc_create(
                    *parent,
                    crate::families::dprc::Options::DEFAULT,
                    &ConstructName::empty(),
                )
                .map(|id| Applied::Created(ObjectRef::new(Family::Dprc, id.into_inner()))),
            Primitive::Create { .. } if self.state.borrow().refuse_wire_create => {
                Err(Error::McStatus { status: 0x8 })
            }
            Primitive::Create {
                flags: Some(_),
                shape: Some(_),
                ..
            } => Err(Error::Config(
                "a create states restool flags or a shape, never both".to_owned(),
            )),
            Primitive::Create {
                family,
                shape: Some(shape),
                ..
            } if shape.family() != *family => Err(Error::Config(format!(
                "a {} create carries another family's shape",
                family.as_str()
            ))),
            Primitive::Create {
                container,
                shape: Some(CreateShape::Dpsw(config)),
                ..
            } => self.mint_dpsw(*container, config).map(Applied::Created),
            Primitive::Create {
                container,
                shape: Some(CreateShape::Dpdmux(config)),
                ..
            } => self.mint_dpdmux(*container, config).map(Applied::Created),
            Primitive::Create {
                container,
                shape: Some(CreateShape::Dpni(config)),
                ..
            } if *container == self.state.borrow().root => Ok(Applied::Created(ObjectRef::new(
                Family::Dpni,
                self.mint_root_dpni(config).into_inner(),
            ))),
            Primitive::Create {
                family,
                container,
                shape,
                ..
            } => {
                // The board holds one clock and one debug object: a second is refused no-space
                // (docs/baseline/dprtc.md DPRTC-I1; docs/baseline/dpdbg.md DPDBG-I1).
                let listed = |family| {
                    self.state
                        .borrow()
                        .pool_objects
                        .iter()
                        .any(|(_, row)| row.object.family() == family)
                };
                if matches!(family, Family::Dprtc | Family::Dpdbg) && listed(*family) {
                    return Err(Error::McStatus { status: 0x8 });
                }
                self.home(Some(*container))?;
                self.debit_global(*family)?;
                let mut state = self.state.borrow_mut();
                let object = ObjectRef::new(*family, state.next_pool);
                state.next_pool += 1;
                // A dpseci reads back its create block as `create_dpseci_in` records it.
                if let Some(CreateShape::Dpseci(cfg)) = shape {
                    state.dpseci_details.insert(object, dpseci_detail_of(cfg));
                }
                if let Some(shape) = shape {
                    state.wire_shapes.insert(object, shape.clone());
                }
                state.pool_objects.push((
                    *container,
                    ObservedPoolObject {
                        object,
                        label: RawLabel::from(""),
                        plugged: false,
                        drawn: false,
                    },
                ));
                Ok(Applied::Created(object))
            }
            Primitive::SetMac { dpni, mac } => self.set_mac(*dpni, *mac).map(|()| Applied::Done),
            Primitive::Assign {
                parent,
                object,
                child,
            } => self
                .dprc_assign(*parent, *object, Some(*child), None)
                .map(|()| Applied::Done),
            Primitive::Unassign {
                parent,
                object,
                child,
            } => self
                .dprc_unassign(*parent, *child, *object)
                .map(|()| Applied::Done),
            Primitive::SetPlugged {
                container,
                object,
                plugged,
            } => self
                .dprc_assign(*container, *object, None, Some(*plugged))
                .map(|()| Applied::Done),
            Primitive::Connect { ancestor, a, b } => {
                self.home(Some(*ancestor))?;
                if [a, b]
                    .iter()
                    .all(|end| end.object().family() == Family::Dpci)
                    && self.state.borrow().undone.contains(&Undone::Connect)
                {
                    return Ok(Applied::Done);
                }
                let ends = [(a, b), (b, a)];
                if let Some((dpni, peer)) = ends
                    .iter()
                    .find(|(end, _)| end.object().family() == Family::Dpni)
                {
                    let dpni = DpniId::new(dpni.object().ordinal());
                    self.dprc_connect(*ancestor, dpni, peer.object())?;
                }
                for (end, peer) in ends {
                    match (end.object().family(), end.interface()) {
                        (Family::Dpsw, Some(interface)) => self.connect_switch_port(
                            *ancestor,
                            end.object(),
                            interface,
                            peer.object(),
                        )?,
                        (Family::Dpdmux, Some(interface)) => self.connect_demux_port(
                            *ancestor,
                            end.object(),
                            interface,
                            peer.object(),
                        )?,
                        _ => {}
                    }
                }
                self.state.borrow_mut().wires.push((*a, *b));
                Ok(Applied::Done)
            }
            Primitive::Disconnect { ancestor, endpoint } => {
                self.home(Some(*ancestor))?;
                if endpoint.object().family() == Family::Dpci
                    && self.state.borrow().undone.contains(&Undone::Disconnect)
                {
                    return Ok(Applied::Done);
                }
                if matches!(endpoint.object().family(), Family::Dpsw | Family::Dpdmux)
                    && self
                        .state
                        .borrow()
                        .undone
                        .contains(&Undone::InterfaceDisconnect)
                {
                    return Ok(Applied::Done);
                }
                let ends = {
                    let mut state = self.state.borrow_mut();
                    match state
                        .wires
                        .iter()
                        .position(|(a, b)| a == endpoint || b == endpoint)
                    {
                        Some(index) => {
                            let (a, b) = state.wires.remove(index);
                            vec![a, b]
                        }
                        None => vec![*endpoint],
                    }
                };
                // One dprc disconnect clears both ends of a dpni edge.
                if let Some(dpni) = ends
                    .iter()
                    .find(|end| end.object().family() == Family::Dpni)
                {
                    self.dprc_disconnect(*ancestor, DpniId::new(dpni.object().ordinal()))?;
                }
                let mut state = self.state.borrow_mut();
                for end in ends {
                    let Some(interface) = end.interface() else {
                        continue;
                    };
                    if let Some(detail) = state.dpsw_details.get_mut(&end.object()) {
                        detail
                            .ifaces
                            .insert(interface, switch_interface(DpswIfFace::Disconnected));
                    }
                    if let Some(detail) = state.dpdmux_details.get_mut(&end.object()) {
                        detail
                            .ifaces
                            .insert(interface, demux_interface(DpswIfFace::Disconnected));
                    }
                }
                Ok(Applied::Done)
            }
            Primitive::Rescan => Ok(Applied::Done),
            Primitive::SetLocked { container, locked } => self
                .dprc_set_locked(*container, *locked)
                .map(|()| Applied::Done),
            // Matched by container too: a root dpni and a child's can share an ordinal on the fake.
            Primitive::SetLabel {
                container,
                object,
                label,
            } => {
                let mut state = self.state.borrow_mut();
                let takes = !state.undone.contains(&Undone::WireLabelSet);
                let root = state.root;
                let (_, row) = state
                    .pool_objects
                    .iter_mut()
                    .find(|(holder, row)| holder == container && row.object == *object)
                    .ok_or_else(|| Error::Backend(format!("{object} does not exist")))?;
                if !takes {
                    return Ok(Applied::Done);
                }
                row.label = RawLabel::from(label.as_str());
                // A root dpni's observation reads the label too, as `set_label` leaves it.
                if *container == root
                    && object.family() == Family::Dpni
                    && let Some(dpni) = state
                        .dpnis
                        .iter_mut()
                        .find(|dpni| dpni.id.into_inner() == object.ordinal())
                {
                    dpni.label = Some(label.clone());
                }
                Ok(Applied::Done)
            }
            Primitive::Destroy { object } => {
                let held = {
                    let state = self.state.borrow();
                    state
                        .pool_objects
                        .iter()
                        .any(|(_, row)| row.object == *object)
                        || (object.family() == Family::Dprc
                            && state
                                .containers
                                .contains_key(&DprcId::new(object.ordinal())))
                        || (object.family() == Family::Dpni
                            && state
                                .dpnis
                                .iter()
                                .any(|dpni| dpni.id.into_inner() == object.ordinal()))
                };
                if !held {
                    return Err(Error::Backend(format!("{object} does not exist")));
                }
                match object.family() {
                    Family::Dprc => self.dprc_destroy(DprcId::new(object.ordinal())),
                    Family::Dpni => self.destroy(DpniId::new(object.ordinal())),
                    Family::Dpseci => self.destroy_dpseci(None, object),
                    Family::Dpsw => self.destroy_dpsw(None, object),
                    Family::Dpdmux => self.destroy_dpdmux(None, object),
                    _ => self.pool_destroy(object),
                }?;
                let mut state = self.state.borrow_mut();
                state
                    .wires
                    .retain(|(a, b)| a.object() != *object && b.object() != *object);
                state.wire_shapes.remove(object);
                Ok(Applied::Done)
            }
        }
    }
}

/// The fake board carries every primitive over its own state, so a caller sees each act
/// through the fake's reads (object-mutations design D1). It has no transport, so the outer
/// outcome is always `Ok` and no evidence is kept.
impl WireControl for FakeBackend {
    fn actuate(&self, step: &Primitive) -> Actuated {
        Actuated {
            outcome: Ok(self.take(step)),
            evidence: Vec::new(),
        }
    }
}

impl KernelControl for FakeBackend {
    // Binding is automatic on plug for `dpaa2-eth`; a bind only gives back what an unbind took.
    fn bind(&self, dpni: DpniId) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        if !st.undone.contains(&Undone::Bind) {
            st.unbound.remove(&dpni);
        }
        Ok(())
    }

    // The unbound interface reads no driver and no netdev until its bind.
    fn unbind(&self, dpni: DpniId) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        st.audit.push(format!("unbind:{dpni}"));
        if !st.undone.contains(&Undone::Unbind) {
            st.unbound.insert(dpni);
        }
        Ok(())
    }

    fn netdev_of(&self, dpni: DpniId) -> Result<Option<String>, Error> {
        let st = self.state.borrow();
        let Some(obj) = st.dpnis.iter().find(|d| d.id == dpni) else {
            return Ok(None);
        };
        Ok(Self::visible_netdev(&st, obj))
    }

    // Scripted per source; an unscripted source reads None — the NoObservable default the
    // caller judges as the driverless-port diagnosis (dpmac-typestate design D6).
    fn carrier(&self, source: CarrierSource) -> Result<Option<bool>, Error> {
        Ok(self.state.borrow().carriers.get(&source).copied())
    }

    // One honest source: the fake reports fsl_dpaa2_eth bound exactly when its netdev is
    // visible, so dpni_driver and netdev_of never disagree (DPNI-I4 read-back).
    fn dpni_driver(&self, dpni: DpniId) -> Result<Option<RawDriver>, Error> {
        let st = self.state.borrow();
        Ok(st
            .dpnis
            .iter()
            .find(|d| d.id == dpni)
            .and_then(|obj| Self::visible_netdev(&st, obj))
            .map(|_| RawDriver::from("fsl_dpaa2_eth")))
    }

    // The binds read back through `bound_driver` and `driver_override`
    // (object-mutations design D2), and are audited so a test asserts a kernel child is never
    // VFIO-grabbed (bead dpaa2-controlplane-dbf.19). The fake keeps no IOMMU group.
    fn vfio_set_override(&self, dprc: DprcId) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        if let Some(error) = st.refuse_vfio_override {
            return Err(error());
        }
        st.audit.push(format!("vfio_set_override:{dprc}"));
        if st.undone.contains(&Undone::DriverOverride) {
            return Ok(());
        }
        // The value the real backend writes (`dpaa2-mc` `set_vfio_override`).
        st.overrides
            .insert(dprc, crate::families::dprc::VFIO_FSL_MC_DRIVER.to_owned());
        Ok(())
    }

    fn vfio_bind(&self, dprc: DprcId) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        if let Some(error) = st.refuse_vfio_bind {
            return Err(error());
        }
        st.audit.push(format!("vfio_bind:{dprc}"));
        if st.undone.contains(&Undone::ContainerBind) {
            return Ok(());
        }
        st.bound.insert(
            dprc,
            RawDriver::from(crate::families::dprc::VFIO_FSL_MC_DRIVER),
        );
        Ok(())
    }

    fn dprc_kernel_bind(&self, dprc: DprcId) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        st.audit.push(format!("dprc_kernel_bind:{dprc}"));
        // The override first, as `dpaa2-mc` `dprc_kernel_bind` writes it.
        st.overrides
            .insert(dprc, crate::families::dprc::FSL_MC_DPRC_DRIVER.to_owned());
        if st.undone.contains(&Undone::ContainerBind) {
            return Ok(());
        }
        st.bound.insert(
            dprc,
            RawDriver::from(crate::families::dprc::FSL_MC_DPRC_DRIVER),
        );
        Ok(())
    }

    fn vfio_unbind(&self, dprc: DprcId) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        st.audit.push(format!("vfio_unbind:{dprc}"));
        if st.undone.contains(&Undone::ContainerUnbind) {
            return Ok(());
        }
        st.bound.remove(&dprc);
        st.overrides.remove(&dprc);
        Ok(())
    }

    fn bound_driver(&self, dprc: DprcId) -> Result<Option<RawDriver>, Error> {
        Ok(self.state.borrow().bound.get(&dprc).cloned())
    }

    fn driver_override(&self, dprc: DprcId) -> Result<Option<String>, Error> {
        Ok(self.state.borrow().overrides.get(&dprc).cloned())
    }

    fn iommu_group(&self, _dprc: DprcId) -> Result<Option<u32>, Error> {
        Ok(None)
    }

    // The audit records the unbind, so a teardown test asserts unbind_current precedes
    // destroy_dpsw; a dprc's driver is the one in-memory state it clears (ADR-0008 §8).
    fn unbind_current(&self, object: &ObjectRef) -> Result<(), Error> {
        let mut st = self.state.borrow_mut();
        st.audit.push(format!("unbind_current:{object}"));
        if object.family() == Family::Dprc && !st.undone.contains(&Undone::ContainerUnbind) {
            st.bound.remove(&DprcId::new(object.ordinal()));
        }
        if !st.undone.contains(&Undone::ObjectUnbind) {
            st.drivers.remove(object);
        }
        Ok(())
    }

    // A container reads its bound driver, the same device read as the real adapter's; any
    // other object the driver seated on it.
    fn driver_of(&self, object: &ObjectRef) -> Result<Option<RawDriver>, Error> {
        match object.family() {
            Family::Dprc => self.bound_driver(DprcId::new(object.ordinal())),
            _ => Ok(self.state.borrow().drivers.get(object).cloned()),
        }
    }
}

/// A hardware-free [`WireControl`] double (mc-portal-backend design D16): it names each
/// created object with the next ordinal from one counter, keeps every step it was asked to
/// take, and — when built [`refusing`](Self::refusing) — refuses every step with one MC
/// status. It carries no wire, so it surfaces no evidence.
#[derive(Debug)]
pub struct FakeWire {
    next: std::cell::Cell<u32>,
    steps: RefCell<Vec<Primitive>>,
    refusal: Option<u8>,
}

impl FakeWire {
    /// A fake that carries every step, numbering creates from `first`.
    #[must_use]
    pub fn new(first: u32) -> Self {
        Self {
            next: std::cell::Cell::new(first),
            steps: RefCell::new(Vec::new()),
            refusal: None,
        }
    }

    /// A fake that refuses every step with MC `status`.
    #[must_use]
    pub fn refusing(status: u8) -> Self {
        Self {
            refusal: Some(status),
            ..Self::new(0)
        }
    }

    /// Every step taken so far, in order.
    #[must_use]
    pub fn steps(&self) -> Vec<Primitive> {
        self.steps.borrow().clone()
    }

    fn mint(&self, family: Family) -> Applied {
        let ordinal = self.next.get();
        self.next.set(ordinal + 1);
        Applied::Created(ObjectRef::new(family, ordinal))
    }
}

impl WireControl for FakeWire {
    fn actuate(&self, step: &Primitive) -> Actuated {
        self.steps.borrow_mut().push(step.clone());
        let outcome = match (self.refusal, step) {
            (Some(status), _) => Err(Error::McStatus { status }),
            (None, Primitive::CreateContainer { .. }) => Ok(self.mint(Family::Dprc)),
            (None, Primitive::Create { family, .. }) => Ok(self.mint(*family)),
            (None, _) => Ok(Applied::Done),
        };
        Actuated {
            outcome: Ok(outcome),
            evidence: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Both directions plus the idempotent re-connect path (pool-objects design D11).
    #[test]
    fn dprc_connect_then_connection_reads_back_and_is_idempotent() {
        let backend = FakeBackend::new();
        let label = ConstructName::from("tenant-port");
        let dpni = backend
            .create_dpni_in(child(&backend), &DpniCfg::defaults(), &label)
            .expect("create child dpni");
        let peer = ObjectRef::new(Family::Dpmac, 7);

        assert_eq!(backend.dprc_get_connection(dpni).expect("read"), None);

        backend
            .dprc_connect(DprcId::new(1), dpni, peer)
            .expect("connect");
        assert_eq!(backend.dprc_get_connection(dpni).expect("read"), Some(peer));

        backend
            .dprc_connect(DprcId::new(1), dpni, peer)
            .expect("re-connect");
        assert_eq!(backend.dprc_get_connection(dpni).expect("read"), Some(peer));
    }

    #[test]
    fn a_connect_refusal_that_connects_still_records_the_edge() {
        let backend = FakeBackend::new()
            .with_connect_refusal_that_connects(|| Error::McStatus { status: 0x6 });
        let dpni = backend
            .create_dpni_in(
                child(&backend),
                &DpniCfg::defaults(),
                &ConstructName::from("p"),
            )
            .expect("create child dpni");
        let peer = ObjectRef::new(Family::Dpmac, 7);
        assert!(
            backend
                .dprc_connect(FakeBackend::DEFAULT_ROOT, dpni, peer)
                .is_err()
        );
        assert_eq!(backend.dprc_get_connection(dpni).expect("read"), Some(peer));
    }

    // The scripted dpseci detail reads back verbatim; an unscripted object is the honest
    // backend error (the dpmac unknown-object precedent, dpseci-typestate task 4.1).
    #[test]
    fn observe_dpseci_reads_back_the_scripted_detail() {
        use crate::contract::DpseciPortalReadout;
        use crate::families::dpseci::{DpseciOpt, OptionMask};

        let dpseci = ObjectRef::new(Family::Dpseci, 4);
        let detail = DpseciDetail {
            num_tx_queues: Some(3),
            num_rx_queues: Some(3),
            tx_priorities: vec![2, 2, 2],
            portal: DpseciPortalReadout::Observed {
                options: OptionMask::empty().with_flag(DpseciOpt::HasCg),
                api_major: 5,
                api_minor: 4,
            },
        };
        let backend = FakeBackend::new().with_dpseci_detail(dpseci, detail.clone());

        assert_eq!(
            backend
                .observe_dpseci(DprcId::new(5), dpseci)
                .expect("scripted detail"),
            detail
        );
        assert!(
            backend
                .observe_dpseci(DprcId::new(5), ObjectRef::new(Family::Dpseci, 9))
                .is_err(),
            "an unscripted dpseci is the unknown-object backend error"
        );
    }

    // A dpni↔dpni peer reads back with its own family (the cross-container case, DPNI-I9).
    #[test]
    fn endpoint_reads_back_a_dpni_peer() {
        let backend = FakeBackend::new();
        let dpni = backend
            .create_dpni_in(
                child(&backend),
                &DpniCfg::defaults(),
                &ConstructName::from("a"),
            )
            .expect("create");
        let peer = ObjectRef::new(Family::Dpni, 9);
        backend
            .dprc_connect(DprcId::new(1), dpni, peer)
            .expect("connect");
        assert_eq!(backend.dprc_get_connection(dpni).expect("read"), Some(peer));
    }

    // V-LINK-6 rev 1 (models/board/VERDICTS.json V-LINK-6-rev1, board README:110): the MC removes a
    // dpni↔dpni edge atomically — disconnect clears both ends; a destroy of a still-connected end leaves the survivor None and drops its id from the root pool.
    #[test]
    fn dpni_peer_edge_drops_with_disconnect_and_with_destroy() {
        let backend = FakeBackend::new();
        let a = backend
            .create_dpni(&ConstructName::from("a"), &DpniCfg::defaults())
            .expect("create a");
        let b = backend
            .create_dpni(&ConstructName::from("b"), &DpniCfg::defaults())
            .expect("create b");
        let a_ref = ObjectRef::new(Family::Dpni, a.into_inner());
        let b_ref = ObjectRef::new(Family::Dpni, b.into_inner());

        backend
            .dprc_connect(FakeBackend::DEFAULT_ROOT, a, b_ref)
            .expect("connect");
        assert_eq!(backend.dprc_get_connection(a).expect("read"), Some(b_ref));
        assert_eq!(backend.dprc_get_connection(b).expect("read"), Some(a_ref));
        backend
            .dprc_disconnect(FakeBackend::DEFAULT_ROOT, a)
            .expect("disconnect");
        assert_eq!(backend.dprc_get_connection(a).expect("read"), None);
        assert_eq!(backend.dprc_get_connection(b).expect("read"), None);

        backend
            .dprc_connect(FakeBackend::DEFAULT_ROOT, a, b_ref)
            .expect("reconnect");
        backend.destroy(b).expect("destroy b");
        assert_eq!(backend.dprc_get_connection(a).expect("read"), None);
        let pool = backend
            .observe_pool(None, Family::Dpni)
            .expect("observe pool");
        assert!(
            pool.iter().all(|o| o.object != b_ref),
            "the destroyed end leaves the root pool (V-LINK-6 rev 1)"
        );
    }

    // A homed pool row reads back as a plugged resident so the eviction law unplugs it before
    // destroy; still plugged, destroy bounces `0xa` (pool-objects design D11; ADR-0007 §3).
    #[test]
    fn homed_pool_row_observes_as_resident_and_gates_destroy() {
        let container = DprcId::new(5);
        let object = ObjectRef::new(Family::Dpbp, 3);
        let backend = FakeBackend::new()
            .with_container(
                container,
                ObservedContainer {
                    state: ContainerState::Populated,
                    options: crate::families::dprc::Options::DEFAULT,
                    label: ConstructName::from("orphan"),
                    placement: Container::Root,
                    residents: BTreeMap::new(),
                },
            )
            .with_pool_object(
                container,
                ObservedPoolObject {
                    object,
                    label: RawLabel::from("kern0"),
                    plugged: true,
                    drawn: false,
                },
            );

        let observed = backend
            .observe_container(container)
            .expect("observe")
            .expect("container present");
        assert_eq!(
            observed.residents.get(&object),
            Some(&ObservedResident {
                origin: None,
                plugged: true,
            }),
            "the homed pool row lists as a plugged resident"
        );

        assert!(
            matches!(
                backend.dprc_destroy(container),
                Err(Error::McStatus { status: 0xa })
            ),
            "destroy bounces while the pool row is plugged"
        );

        backend
            .dprc_assign(container, object, None, Some(false))
            .expect("unplug probe");
        backend
            .dprc_destroy(container)
            .expect("destroy succeeds once unplugged");
    }

    // nested-cli task 4.1.1: one listing equals one pool read per family, in family order.
    #[test]
    fn observe_objects_equals_every_family_pool_read_in_family_order() {
        let row = |family, id| ObservedPoolObject {
            object: ObjectRef::new(family, id),
            label: RawLabel::from(""),
            plugged: true,
            drawn: false,
        };
        let backend = FakeBackend::new()
            .with_pool_object(FakeBackend::DEFAULT_ROOT, row(Family::Dpbp, 1))
            .with_pool_object(FakeBackend::DEFAULT_ROOT, row(Family::Dprc, 2))
            .with_pool_object(FakeBackend::DEFAULT_ROOT, row(Family::Dpbp, 0))
            .with_pool_object(FakeBackend::DEFAULT_ROOT, row(Family::Dpni, 3))
            .with_pool_object(DprcId::new(2), row(Family::Dpio, 4));
        for container in [None, Some(DprcId::new(2))] {
            let per_family: Vec<ObservedPoolObject> = crate::core::family::ALL_FAMILIES
                .into_iter()
                .flat_map(|family| backend.observe_pool(container, family).unwrap())
                .collect();
            assert_eq!(backend.observe_objects(container).unwrap(), per_family);
        }
    }

    fn take(backend: &FakeBackend, step: &Primitive) -> Result<Applied, Error> {
        backend
            .actuate(step)
            .outcome
            .expect("the fake has no transport")
    }

    fn create(backend: &FakeBackend, family: Family, container: DprcId) -> ObjectRef {
        let step = Primitive::Create {
            family,
            container,
            flags: None,
            shape: None,
        };
        match take(backend, &step) {
            Ok(Applied::Created(object)) => object,
            other => panic!("create answered {other:?}"),
        }
    }

    fn row(
        backend: &FakeBackend,
        container: DprcId,
        object: ObjectRef,
    ) -> Option<ObservedPoolObject> {
        backend
            .observe_objects(Some(container))
            .expect("listing")
            .into_iter()
            .find(|row| row.object == object)
    }

    // object-mutations task 1.1: a family with no McControl create still lists after a wire create.
    #[test]
    fn wire_create_lists_the_object_unlabelled_and_unplugged() {
        let backend = FakeBackend::new();
        let container = child(&backend);
        for family in [Family::Dpdbg, Family::Dpci] {
            let object = create(&backend, family, container);
            assert_eq!(object.family(), family);
            assert_eq!(
                row(&backend, container, object),
                Some(ObservedPoolObject {
                    object,
                    label: RawLabel::from(""),
                    plugged: false,
                    drawn: false,
                })
            );
        }
    }

    #[test]
    fn wire_destroy_unlists_the_object_and_refuses_a_second_time() {
        let backend = FakeBackend::new();
        let object = create(&backend, Family::Dpci, FakeBackend::DEFAULT_ROOT);
        let destroy = || take(&backend, &Primitive::Destroy { object });
        assert!(matches!(destroy(), Ok(Applied::Done)));
        assert_eq!(row(&backend, FakeBackend::DEFAULT_ROOT, object), None);
        assert!(matches!(destroy(), Err(Error::Backend(_))));
    }

    #[test]
    fn wire_create_refuses_flags_with_a_shape_and_a_foreign_shape() {
        let backend = FakeBackend::new();
        let both = Primitive::Create {
            family: Family::Dpdbg,
            container: FakeBackend::DEFAULT_ROOT,
            flags: Some(crate::contract::RestoolCreateFlags::new(Vec::new())),
            shape: Some(CreateShape::Dpdbg),
        };
        assert!(matches!(take(&backend, &both), Err(Error::Config(_))));
        let foreign = Primitive::Create {
            family: Family::Dpci,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: Some(CreateShape::Dprtc),
        };
        assert!(matches!(take(&backend, &foreign), Err(Error::Config(_))));
        assert_eq!(backend.observe_objects(None).expect("listing"), Vec::new());
    }

    #[test]
    fn a_wire_created_dpci_reads_its_shape_over_the_canned_ordinal() {
        let backend = FakeBackend::new();
        let priorities = crate::families::dpci::Priorities::new(1).expect("in range");
        let step = Primitive::Create {
            family: Family::Dpci,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: Some(CreateShape::Dpci(priorities)),
        };
        let Ok(Applied::Created(dpci)) = take(&backend, &step) else {
            panic!("the create answers its object");
        };
        assert_eq!(dpci.ordinal(), 0, "the canned dpci.0 reads two priorities");
        assert_eq!(
            backend.read(&Probe::DpciAttributes { dpci }).ok(),
            Some(Readback::DpciAttributes(DpciAttributes {
                id: Some(0),
                num_priorities: Some(1),
            }))
        );
        assert_eq!(
            backend.read(&Probe::DpciPeer { dpci }).ok(),
            Some(Readback::DpciPeer(Some(DpciPeer::NoPeer)))
        );
        let canned = ObjectRef::new(Family::Dpci, 1);
        assert!(backend.read(&Probe::DpciPeer { dpci: canned }).is_ok());
    }

    #[test]
    fn a_second_wire_created_clock_or_debug_object_is_refused_no_space() {
        for family in [Family::Dprtc, Family::Dpdbg] {
            let backend = FakeBackend::new();
            create(&backend, family, FakeBackend::DEFAULT_ROOT);
            let again = Primitive::Create {
                family,
                container: DprcId::new(2),
                flags: None,
                shape: None,
            };
            assert!(matches!(
                take(&backend, &again),
                Err(Error::McStatus { status: 0x8 })
            ));
        }
    }

    #[test]
    fn a_refused_wire_create_lists_nothing() {
        let backend = FakeBackend::new().with_wire_create_refusal();
        let step = Primitive::Create {
            family: Family::Dpci,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: None,
        };
        assert!(matches!(
            take(&backend, &step),
            Err(Error::McStatus { status: 0x8 })
        ));
        assert_eq!(backend.observe_objects(None).expect("listing"), Vec::new());
    }

    #[test]
    fn wire_set_plugged_and_set_label_show_in_the_listing() {
        let backend = FakeBackend::new();
        let container = child(&backend);
        let object = create(&backend, Family::Dpdbg, container);
        take(
            &backend,
            &Primitive::SetPlugged {
                container,
                object,
                plugged: true,
            },
        )
        .expect("plug");
        take(
            &backend,
            &Primitive::SetLabel {
                container,
                object,
                label: ConstructName::from("debug"),
            },
        )
        .expect("label");
        let listed = row(&backend, container, object).expect("listed");
        assert!(listed.plugged);
        assert_eq!(listed.label, RawLabel::from("debug"));
    }

    #[test]
    fn a_wire_label_set_that_does_not_take_keeps_the_label() {
        let backend = FakeBackend::new().with_wire_label_set_that_does_not_take();
        let container = child(&backend);
        let object = create(&backend, Family::Dpdbg, container);
        take(
            &backend,
            &Primitive::SetLabel {
                container,
                object,
                label: ConstructName::from("debug"),
            },
        )
        .expect("label");
        let listed = row(&backend, container, object).expect("listed");
        assert_eq!(listed.label, RawLabel::from(""));
    }

    #[test]
    fn wire_disconnect_of_a_switch_interface_drops_the_whole_edge() {
        let backend = FakeBackend::new();
        let dpsw = create(&backend, Family::Dpsw, FakeBackend::DEFAULT_ROOT);
        let dpni = create(&backend, Family::Dpni, FakeBackend::DEFAULT_ROOT);
        let switch_port = Endpoint::new(dpsw, Some(1));
        take(
            &backend,
            &Primitive::Connect {
                ancestor: FakeBackend::DEFAULT_ROOT,
                a: switch_port,
                b: Endpoint::new(dpni, None),
            },
        )
        .expect("connect");
        let dpni_id = DpniId::new(dpni.ordinal());
        assert_eq!(
            backend.dprc_get_connection(dpni_id).expect("read"),
            Some(dpsw)
        );
        take(
            &backend,
            &Primitive::Disconnect {
                ancestor: FakeBackend::DEFAULT_ROOT,
                endpoint: switch_port,
            },
        )
        .expect("disconnect");
        assert_eq!(backend.dprc_get_connection(dpni_id).expect("read"), None);
    }

    // object-mutations task 3.3: a switch interface a wire edge held reads disconnected again.
    #[test]
    fn wire_disconnect_of_a_switch_interface_reads_it_disconnected() {
        let backend = FakeBackend::new();
        let configuration =
            crate::plan::dpsw::cfg_from_attributes(&crate::intent::compiled::Attributes::Dpsw {
                num_ifs: 2,
                max_fdbs: 2,
                max_fdb_entries: 1024,
                per_fdb_flooding: true,
                per_fdb_broadcast: true,
                ctrl_if: true,
            })
            .expect("a bindable block");
        let dpsw = backend
            .create_dpsw_in(None, &configuration, &ConstructName::from("sw0"))
            .expect("create");
        let switch_port = Endpoint::new(dpsw, Some(1));
        let peer = Endpoint::new(ObjectRef::new(Family::Dpmac, 7), None);
        let face = |backend: &FakeBackend| {
            backend
                .observe_dpsw(FakeBackend::DEFAULT_ROOT, dpsw)
                .expect("detail")
                .ifaces[&1]
                .face
                .clone()
        };
        let connect = Primitive::Connect {
            ancestor: FakeBackend::DEFAULT_ROOT,
            a: switch_port,
            b: peer,
        };
        take(&backend, &connect).expect("connect");
        assert_eq!(face(&backend), DpswIfFace::Connected(peer.object()));
        let disconnect = Primitive::Disconnect {
            ancestor: FakeBackend::DEFAULT_ROOT,
            endpoint: switch_port,
        };
        take(&backend, &disconnect).expect("disconnect");
        assert_eq!(face(&backend), DpswIfFace::Disconnected);
    }

    // object-mutations task 1.2: the read-back after an assign shows the new holder.
    #[test]
    fn assign_to_a_child_moves_the_row_and_unassign_brings_it_back() {
        let backend = FakeBackend::new();
        let child = child(&backend);
        let object = create(&backend, Family::Dpbp, FakeBackend::DEFAULT_ROOT);
        backend
            .dprc_assign(FakeBackend::DEFAULT_ROOT, object, Some(child), None)
            .expect("assign");
        assert!(row(&backend, child, object).is_some());
        assert_eq!(row(&backend, FakeBackend::DEFAULT_ROOT, object), None);
        backend
            .dprc_unassign(FakeBackend::DEFAULT_ROOT, child, object)
            .expect("unassign");
        assert!(row(&backend, FakeBackend::DEFAULT_ROOT, object).is_some());
        assert_eq!(row(&backend, child, object), None);
    }

    #[test]
    fn assign_with_a_child_and_a_plug_moves_and_plugs_the_row() {
        let backend = FakeBackend::new();
        let child = child(&backend);
        let object = create(&backend, Family::Dpbp, FakeBackend::DEFAULT_ROOT);
        backend
            .dprc_assign(FakeBackend::DEFAULT_ROOT, object, Some(child), Some(true))
            .expect("assign");
        assert!(row(&backend, child, object).expect("moved").plugged);
    }

    #[test]
    fn wire_assign_moves_the_row() {
        let backend = FakeBackend::new();
        let child = child(&backend);
        let object = create(&backend, Family::Dpci, FakeBackend::DEFAULT_ROOT);
        take(
            &backend,
            &Primitive::Assign {
                parent: FakeBackend::DEFAULT_ROOT,
                object,
                child,
            },
        )
        .expect("assign");
        assert!(row(&backend, child, object).is_some());
    }

    #[test]
    fn wire_create_container_surfaces_the_scripted_refusal() {
        let backend = FakeBackend::new().with_dprc_create_refusal(Error::McStatus { status: 0x8 });
        let step = Primitive::CreateContainer {
            parent: FakeBackend::DEFAULT_ROOT,
            flags: None,
        };
        assert!(matches!(
            take(&backend, &step),
            Err(Error::McStatus { status: 0x8 })
        ));
    }

    /// A root interface labelled `a` and the board it lives on.
    fn labelled() -> (FakeBackend, DpniId) {
        let backend = FakeBackend::new();
        let dpni = backend
            .create_dpni(&ConstructName::from("a"), &DpniCfg::defaults())
            .expect("create");
        (backend, dpni)
    }

    fn listed_label(backend: &FakeBackend, dpni: DpniId) -> String {
        let object = ObjectRef::new(Family::Dpni, dpni.into_inner());
        row(backend, FakeBackend::DEFAULT_ROOT, object)
            .expect("the root lists the interface")
            .label
            .as_str()
            .to_owned()
    }

    #[test]
    fn set_label_shows_on_the_listing_row() {
        let (backend, dpni) = labelled();
        backend
            .set_label(dpni, &ConstructName::from("b"))
            .expect("set_label");
        assert_eq!(listed_label(&backend, dpni), "b");
    }

    #[test]
    fn a_label_set_that_does_not_take_keeps_the_label() {
        let (backend, dpni) = labelled();
        let backend = backend.with_label_set_that_does_not_take();
        backend
            .set_label(dpni, &ConstructName::from("b"))
            .expect("set_label");
        assert_eq!(listed_label(&backend, dpni), "a");
    }

    #[test]
    fn a_mac_set_that_does_not_take_keeps_the_mac() {
        let (backend, dpni) = labelled();
        let backend = backend.with_mac_set_that_does_not_take();
        backend
            .set_mac(dpni, MacAddr::new([2, 0, 0, 0, 0, 1]))
            .expect("set_mac");
        let observed = backend.observe().expect("observe");
        let interface = observed.dpnis.iter().find(|d| d.id == dpni).expect("dpni");
        assert_eq!(interface.mac, None);
    }

    const PORT: DpmacId = DpmacId::new(7);

    /// A board whose `dpni.1` is connected to a PHY port and bound.
    fn live() -> (FakeBackend, DpniId) {
        let dpni = DpniId::new(1);
        let backend = FakeBackend::new()
            .with_dpmac(PORT, LinkType::Phy, MacAddr::new([2, 0, 0, 0, 0, 7]))
            .with_connected_dpni(dpni, PORT);
        (backend, dpni)
    }

    fn bound(backend: &FakeBackend, dpni: DpniId) -> bool {
        let driver = backend.dpni_driver(dpni).expect("driver read");
        let netdev = backend.netdev_of(dpni).expect("netdev read");
        assert_eq!(driver.is_some(), netdev.is_some());
        driver.is_some()
    }

    #[test]
    fn an_unbind_hides_the_driver_until_the_bind() {
        let (backend, dpni) = live();
        assert!(bound(&backend, dpni));
        backend.unbind(dpni).expect("unbind");
        assert!(!bound(&backend, dpni));
        assert_eq!(backend.audit(), [format!("unbind:{dpni}")]);
        backend.bind(dpni).expect("bind");
        assert!(bound(&backend, dpni));
    }

    #[test]
    fn a_bind_that_does_not_bind_leaves_the_interface_unbound() {
        let (backend, dpni) = live();
        let backend = backend.with_bind_that_does_not_bind();
        backend.unbind(dpni).expect("unbind");
        backend.bind(dpni).expect("bind");
        assert!(!bound(&backend, dpni));
    }

    #[test]
    fn an_unbind_that_leaves_the_driver_keeps_it_bound() {
        let (backend, dpni) = live();
        let backend = backend.with_unbind_that_leaves_the_driver();
        backend.unbind(dpni).expect("unbind");
        assert!(bound(&backend, dpni));
    }

    /// A child container labelled `a` on `backend`.
    fn child(backend: &FakeBackend) -> DprcId {
        backend
            .dprc_create(
                FakeBackend::DEFAULT_ROOT,
                crate::families::dprc::Options::DEFAULT,
                &ConstructName::from("a"),
            )
            .expect("the child")
    }

    #[test]
    fn an_assign_that_does_not_take_leaves_the_row() {
        let backend = FakeBackend::new();
        let child = child(&backend);
        let object = backend
            .dpbp_create(None, &ConstructName::from("p"))
            .expect("dpbp");
        let backend = backend.with_assign_that_does_not_take();
        backend
            .dprc_assign(FakeBackend::DEFAULT_ROOT, object, Some(child), Some(false))
            .expect("assign");
        assert!(
            row(&backend, FakeBackend::DEFAULT_ROOT, object)
                .expect("still in the root")
                .plugged
        );
    }

    #[test]
    fn an_unassign_that_does_not_take_leaves_the_row() {
        let backend = FakeBackend::new().with_unassign_that_does_not_take();
        let child = child(&backend);
        let object = backend
            .dpbp_create(Some(child), &ConstructName::from("p"))
            .expect("dpbp");
        backend
            .dprc_unassign(FakeBackend::DEFAULT_ROOT, child, object)
            .expect("unassign");
        assert!(row(&backend, child, object).is_some());
    }

    // object-mutations task 3.9.1: a board opened at dprc.5 lists, creates and numbers by it.
    #[test]
    fn a_board_on_another_root_lists_and_creates_by_it() {
        let root = DprcId::new(5);
        let backend = FakeBackend::new().with_root(root);
        assert_eq!(backend.root(), root);
        let object = backend
            .dpbp_create(None, &ConstructName::from("p"))
            .expect("dpbp");
        assert!(row(&backend, root, object).is_some());
        assert_eq!(
            backend.observe_pool(None, Family::Dpbp).expect("pool"),
            backend
                .observe_pool(Some(root), Family::Dpbp)
                .expect("pool")
        );
        let dpni = backend
            .create_dpni(&ConstructName::from("i"), &DpniCfg::defaults())
            .expect("dpni");
        let listed = ObjectRef::new(Family::Dpni, dpni.into_inner());
        assert!(row(&backend, root, listed).is_some());
        let child = child_of(&backend);
        assert_ne!(child, root);
        assert!(backend.observe_container(child).expect("read").is_some());
    }

    // object-mutations task 3.9.1: a board refuses an act naming a container it does not hold.
    #[test]
    fn a_board_on_another_root_refuses_a_container_it_does_not_hold() {
        let root = DprcId::new(5);
        let backend = FakeBackend::new().with_root(root);
        let dpni = backend
            .create_dpni(&ConstructName::from("i"), &DpniCfg::defaults())
            .expect("dpni");
        let peer = ObjectRef::new(Family::Dpmac, 7);
        assert!(matches!(
            backend.dprc_connect(FakeBackend::DEFAULT_ROOT, dpni, peer),
            Err(Error::Backend(_))
        ));
        backend.dprc_connect(root, dpni, peer).expect("connect");
        let object = backend
            .dpbp_create(None, &ConstructName::from("p"))
            .expect("dpbp");
        assert!(matches!(
            backend.dprc_assign(root, object, Some(DprcId::new(9)), None),
            Err(Error::Backend(_))
        ));
        assert!(matches!(
            backend.dpbp_create(Some(FakeBackend::DEFAULT_ROOT), &ConstructName::from("p")),
            Err(Error::Backend(_))
        ));
        assert!(matches!(
            backend.dprc_create(
                FakeBackend::DEFAULT_ROOT,
                crate::families::dprc::Options::DEFAULT,
                &ConstructName::from("a"),
            ),
            Err(Error::Backend(_))
        ));
        // A plug names the container that holds the object.
        let child = child_of(&backend);
        assert!(matches!(
            backend.dprc_assign(child, object, None, Some(true)),
            Err(Error::Backend(_))
        ));
        assert!(row(&backend, root, object).is_some());
    }

    // object-mutations task 3.9.1: the default board is opened at dprc.1, its first child dprc.2.
    #[test]
    fn the_default_board_is_opened_at_dprc_1() {
        let backend = FakeBackend::new();
        assert_eq!(backend.root(), FakeBackend::DEFAULT_ROOT);
        assert_eq!(FakeBackend::DEFAULT_ROOT, DprcId::new(1));
        let object = backend
            .dpbp_create(None, &ConstructName::from("p"))
            .expect("dpbp");
        assert!(row(&backend, DprcId::new(1), object).is_some());
        assert_eq!(child_of(&backend), DprcId::new(2));
    }

    /// A child container of `backend`'s root.
    fn child_of(backend: &FakeBackend) -> DprcId {
        backend
            .dprc_create(
                backend.root(),
                crate::families::dprc::Options::DEFAULT,
                &ConstructName::from("a"),
            )
            .expect("the child")
    }

    fn child_interface(backend: &FakeBackend) -> DpniId {
        backend
            .create_dpni_in(
                child(backend),
                &DpniCfg::defaults(),
                &ConstructName::from("p"),
            )
            .expect("create child dpni")
    }

    #[test]
    fn a_connect_that_does_not_take_records_no_edge() {
        let backend = FakeBackend::new().with_connect_that_does_not_take();
        let dpni = child_interface(&backend);
        backend
            .dprc_connect(
                FakeBackend::DEFAULT_ROOT,
                dpni,
                ObjectRef::new(Family::Dpmac, 7),
            )
            .expect("connect");
        assert_eq!(backend.dprc_get_connection(dpni).expect("read"), None);
    }

    #[test]
    fn a_disconnect_that_does_not_take_leaves_the_edge() {
        let backend = FakeBackend::new().with_disconnect_that_does_not_take();
        let dpni = child_interface(&backend);
        let peer = ObjectRef::new(Family::Dpmac, 7);
        backend
            .dprc_connect(FakeBackend::DEFAULT_ROOT, dpni, peer)
            .expect("connect");
        backend
            .dprc_disconnect(FakeBackend::DEFAULT_ROOT, dpni)
            .expect("disconnect");
        assert_eq!(backend.dprc_get_connection(dpni).expect("read"), Some(peer));
    }

    #[test]
    fn a_container_label_set_that_does_not_take_keeps_the_label() {
        let backend = FakeBackend::new().with_container_label_set_that_does_not_take();
        let child = child(&backend);
        backend
            .dprc_set_label(child, &ConstructName::from("b"))
            .expect("set_label");
        let observed = backend
            .observe_container(child)
            .expect("read")
            .expect("the child");
        assert_eq!(observed.label, ConstructName::from("a"));
    }

    #[test]
    fn a_driver_override_that_does_not_take_sets_none() {
        let backend = FakeBackend::new().with_driver_override_that_does_not_take();
        let child = child(&backend);
        backend.vfio_set_override(child).expect("override");
        assert_eq!(backend.driver_override(child).expect("read"), None);
    }

    #[test]
    fn a_container_bind_that_does_not_bind_leaves_no_driver() {
        let backend = FakeBackend::new().with_container_bind_that_does_not_bind();
        let child = child(&backend);
        backend.dprc_kernel_bind(child).expect("kernel bind");
        backend.vfio_bind(child).expect("vfio bind");
        assert_eq!(backend.bound_driver(child).expect("read"), None);
    }

    #[test]
    fn a_container_unbind_that_leaves_the_driver_keeps_it() {
        let driver = RawDriver::from(crate::families::dprc::VFIO_FSL_MC_DRIVER);
        let backend = FakeBackend::new()
            .with_bound_dprc(DprcId::new(2), driver.clone())
            .with_container_unbind_that_leaves_the_driver();
        let child = child(&backend);
        backend.vfio_unbind(child).expect("vfio unbind");
        backend
            .unbind_current(&ObjectRef::new(Family::Dprc, child.into_inner()))
            .expect("unbind");
        assert_eq!(backend.bound_driver(child).expect("read"), Some(driver));
    }
}
