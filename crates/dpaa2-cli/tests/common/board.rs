//! One fake board both sides of a seat share, and that outlives a run, so a run acts on what
//! the kernel side reads and a second run sees what the first one made (nested-cli task 3.3);
//! the fresh board the run tests start from (nested-cli task 4.2).

use std::collections::BTreeMap;
use std::process::ExitCode;
use std::rc::Rc;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{
    Actuated, DpdmuxDetail, DpseciDetail, DpswDetail, KernelControl, McControl, McFirmwareVersion,
    Primitive, Probe, Readback, WireControl, WireRead,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::Inventory;
use dpaa2_api::core::model::{
    DpmacId, DpniId, DprcId, LinkType, MacAddr, ObjectRef, ObservedTopology,
};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdmux::DpdmuxCfg;
use dpaa2_api::families::dpio::{DpioCfg, Priorities};
use dpaa2_api::families::dpmac::{CarrierSource, DpmacObservation};
use dpaa2_api::families::dpni::{DpniCfg, LinkState};
use dpaa2_api::families::dprc;
use dpaa2_api::families::dpseci::DpseciCfg;
use dpaa2_api::families::dpsw::DpswCfg;
use dpaa2_api::families::pool_lifecycle::RawLabel;
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawDriver};
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_api::testkit::ref_inventory;
use dpaa2_cli::board::{BoardProvider, BoardVisitor, SeatFailure};
use dpaa2_cli::cli::BackendChoice;
use dpaa2_tools::orchestration::run::Run;
use dpaa2_trace::{Capture, CaptureSource, SharedExporter};

use super::{RecordingUdev, Renamed};

/// The board a test keeps: each seat hands out the same fake on both sides, beside a udev that
/// keeps what it is asked, and the root the fake was opened at.
#[derive(Clone)]
pub struct Kept(pub Rc<FakeBackend>, pub RecordingUdev, pub DprcId);

impl Kept {
    pub fn new(board: FakeBackend) -> Self {
        Self::on(board, FakeBackend::DEFAULT_ROOT)
    }

    /// The board `board`, opened at `root`.
    pub fn on(board: FakeBackend, root: DprcId) -> Self {
        Self(Rc::new(board), RecordingUdev::default(), root)
    }
}

impl BoardProvider for Kept {
    type Udev = RecordingUdev;

    fn udev(&self) -> RecordingUdev {
        self.1.clone()
    }

    // The kept board is built before the run names its root, so the two must agree.
    fn seat<V: BoardVisitor>(
        &self,
        root: DprcId,
        _backend: BackendChoice,
        _exporter: Option<SharedExporter>,
        visitor: V,
    ) -> Result<ExitCode, SeatFailure> {
        assert_eq!(root, self.2, "the kept board has another root");
        visitor
            .visit(Run::new(
                Shared(Rc::clone(&self.0), self.1.renamed()),
                Shared(Rc::clone(&self.0), self.1.renamed()),
                root,
            ))
            .map_err(SeatFailure::Command)
    }
}

/// One side of a seat on the kept board; every call goes to the one fake.
/// The kernel side reads an interface name through the renames the udev made.
pub struct Shared(Rc<FakeBackend>, Renamed);

impl McControl for Shared {
    fn observe_pool(
        &self,
        container: Option<DprcId>,
        family: Family,
    ) -> Result<Vec<ObservedPoolObject>, Error> {
        self.0.observe_pool(container, family)
    }

    fn observe_objects(&self, container: Option<DprcId>) -> Result<Vec<ObservedPoolObject>, Error> {
        self.0.observe_objects(container)
    }

    fn dprc_get_connection(&self, dpni: DpniId) -> Result<Option<ObjectRef>, Error> {
        self.0.dprc_get_connection(dpni)
    }

    fn observe_containers(&self) -> Result<BTreeMap<DprcId, ObservedContainer>, Error> {
        self.0.observe_containers()
    }

    fn firmware_version(&self) -> Result<McFirmwareVersion, Error> {
        self.0.firmware_version()
    }

    fn observe(&self) -> Result<ObservedTopology, Error> {
        self.0.observe()
    }
    fn read_inventory(&self) -> Result<Inventory, Error> {
        self.0.read_inventory()
    }
    fn observe_dpmac(&self, dpmac: DpmacId) -> Result<DpmacObservation, Error> {
        self.0.observe_dpmac(dpmac)
    }
    fn observe_dpseci(&self, container: DprcId, dpseci: ObjectRef) -> Result<DpseciDetail, Error> {
        self.0.observe_dpseci(container, dpseci)
    }
    fn create_dpni(&self, label: &ConstructName, cfg: &DpniCfg) -> Result<DpniId, Error> {
        self.0.create_dpni(label, cfg)
    }
    fn create_dpni_in(
        &self,
        container: DprcId,
        cfg: &DpniCfg,
        label: &ConstructName,
    ) -> Result<DpniId, Error> {
        self.0.create_dpni_in(container, cfg, label)
    }
    fn connect(&self, dpni: DpniId, dpmac: DpmacId) -> Result<(), Error> {
        self.0.connect(dpni, dpmac)
    }
    fn dprc_connect(&self, ancestor: DprcId, dpni: DpniId, peer: ObjectRef) -> Result<(), Error> {
        self.0.dprc_connect(ancestor, dpni, peer)
    }
    fn dpni_get_link_state(&self, dpni: DpniId) -> Result<LinkState, Error> {
        self.0.dpni_get_link_state(dpni)
    }
    fn set_mac(&self, dpni: DpniId, mac: MacAddr) -> Result<(), Error> {
        self.0.set_mac(dpni, mac)
    }
    fn set_label(&self, dpni: DpniId, label: &ConstructName) -> Result<(), Error> {
        self.0.set_label(dpni, label)
    }
    fn dprc_disconnect(&self, ancestor: DprcId, dpni: DpniId) -> Result<(), Error> {
        self.0.dprc_disconnect(ancestor, dpni)
    }
    fn destroy(&self, dpni: DpniId) -> Result<(), Error> {
        self.0.destroy(dpni)
    }
    fn observe_container(&self, id: DprcId) -> Result<Option<ObservedContainer>, Error> {
        self.0.observe_container(id)
    }
    fn dprc_create(
        &self,
        parent: DprcId,
        options: dprc::Options,
        label: &ConstructName,
    ) -> Result<DprcId, Error> {
        self.0.dprc_create(parent, options, label)
    }
    fn dprc_destroy(&self, container: DprcId) -> Result<(), Error> {
        self.0.dprc_destroy(container)
    }
    fn dprc_assign(
        &self,
        container: DprcId,
        object: ObjectRef,
        child: Option<DprcId>,
        plugged: Option<bool>,
    ) -> Result<(), Error> {
        self.0.dprc_assign(container, object, child, plugged)
    }
    fn dprc_unassign(&self, parent: DprcId, child: DprcId, object: ObjectRef) -> Result<(), Error> {
        self.0.dprc_unassign(parent, child, object)
    }
    fn dprc_set_label(&self, container: DprcId, label: &ConstructName) -> Result<(), Error> {
        self.0.dprc_set_label(container, label)
    }
    fn dprc_set_locked(&self, child: DprcId, locked: bool) -> Result<(), Error> {
        self.0.dprc_set_locked(child, locked)
    }
    fn dpbp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.0.dpbp_create(container, label)
    }
    fn dpmcp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.0.dpmcp_create(container, label)
    }
    fn dpcon_create(
        &self,
        container: Option<DprcId>,
        priorities: Priorities,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.0.dpcon_create(container, priorities, label)
    }
    fn dpio_create(
        &self,
        container: Option<DprcId>,
        cfg: DpioCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.0.dpio_create(container, cfg, label)
    }
    fn pool_destroy(&self, object: &ObjectRef) -> Result<(), Error> {
        self.0.pool_destroy(object)
    }
    fn create_dpseci_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpseciCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.0.create_dpseci_in(container, cfg, label)
    }
    fn destroy_dpseci(&self, container: Option<DprcId>, dpseci: &ObjectRef) -> Result<(), Error> {
        self.0.destroy_dpseci(container, dpseci)
    }
    fn observe_dpsw(&self, container: DprcId, dpsw: ObjectRef) -> Result<DpswDetail, Error> {
        self.0.observe_dpsw(container, dpsw)
    }
    fn create_dpsw_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpswCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.0.create_dpsw_in(container, cfg, label)
    }
    fn destroy_dpsw(&self, container: Option<DprcId>, dpsw: &ObjectRef) -> Result<(), Error> {
        self.0.destroy_dpsw(container, dpsw)
    }
    fn create_dpdmux_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpdmuxCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        self.0.create_dpdmux_in(container, cfg, label)
    }
    fn destroy_dpdmux(&self, container: Option<DprcId>, dpdmux: &ObjectRef) -> Result<(), Error> {
        self.0.destroy_dpdmux(container, dpdmux)
    }
    fn observe_dpdmux(&self, container: DprcId, dpdmux: ObjectRef) -> Result<DpdmuxDetail, Error> {
        self.0.observe_dpdmux(container, dpdmux)
    }
    fn connect_switch_port(
        &self,
        ancestor: DprcId,
        dpsw: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.0.connect_switch_port(ancestor, dpsw, ifx, peer)
    }
    fn connect_demux_port(
        &self,
        ancestor: DprcId,
        dpdmux: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.0.connect_demux_port(ancestor, dpdmux, ifx, peer)
    }
}

impl KernelControl for Shared {
    fn bind(&self, dpni: DpniId) -> Result<(), Error> {
        self.0.bind(dpni)
    }
    fn unbind(&self, dpni: DpniId) -> Result<(), Error> {
        self.0.unbind(dpni)
    }
    fn netdev_of(&self, dpni: DpniId) -> Result<Option<String>, Error> {
        let netdev = self.0.netdev_of(dpni)?;
        let renamed = self.1.borrow();
        Ok(netdev.map(|name| renamed.get(&name).cloned().unwrap_or(name)))
    }
    fn carrier(&self, source: CarrierSource) -> Result<Option<bool>, Error> {
        self.0.carrier(source)
    }
    fn dpni_driver(&self, dpni: DpniId) -> Result<Option<RawDriver>, Error> {
        self.0.dpni_driver(dpni)
    }
    fn vfio_set_override(&self, dprc: DprcId) -> Result<(), Error> {
        self.0.vfio_set_override(dprc)
    }
    fn vfio_bind(&self, dprc: DprcId) -> Result<(), Error> {
        self.0.vfio_bind(dprc)
    }
    fn dprc_kernel_bind(&self, dprc: DprcId) -> Result<(), Error> {
        self.0.dprc_kernel_bind(dprc)
    }
    fn vfio_unbind(&self, dprc: DprcId) -> Result<(), Error> {
        self.0.vfio_unbind(dprc)
    }
    fn bound_driver(&self, dprc: DprcId) -> Result<Option<RawDriver>, Error> {
        self.0.bound_driver(dprc)
    }
    fn driver_override(&self, dprc: DprcId) -> Result<Option<String>, Error> {
        self.0.driver_override(dprc)
    }
    fn iommu_group(&self, dprc: DprcId) -> Result<Option<u32>, Error> {
        self.0.iommu_group(dprc)
    }
    fn unbind_current(&self, object: &ObjectRef) -> Result<(), Error> {
        self.0.unbind_current(object)
    }
    fn driver_of(&self, object: &ObjectRef) -> Result<Option<RawDriver>, Error> {
        self.0.driver_of(object)
    }
}

impl WireRead for Shared {
    fn read(&self, probe: &Probe) -> Result<Readback, Error> {
        self.0.read(probe)
    }
}

impl WireControl for Shared {
    fn actuate(&self, step: &Primitive) -> Actuated {
        self.0.actuate(step)
    }
}

impl CaptureSource for Shared {
    fn drain_captures(&self) -> Vec<Capture> {
        self.0.drain_captures()
    }
}

/// The dpmacs the test intents name, each a PHY port with its burned-in MAC.
pub fn with_ports(board: FakeBackend) -> FakeBackend {
    [4, 5, 7, 9].into_iter().fold(board, |board, number| {
        let mac = MacAddr::new([0x02, 0, 0, 0, 0, u8::try_from(number).unwrap()]);
        board.with_dpmac(DpmacId::new(number), LinkType::Phy, mac)
    })
}

/// `count` objects of `family` in the root from `first`, free or drawn by a consumer.
pub fn seed(
    board: FakeBackend,
    family: Family,
    first: u32,
    count: u32,
    drawn: bool,
) -> FakeBackend {
    seed_on(
        board,
        FakeBackend::DEFAULT_ROOT,
        family,
        first,
        count,
        drawn,
    )
}

/// [`seed`] on a board opened at `root`.
pub fn seed_on(
    board: FakeBackend,
    root: DprcId,
    family: Family,
    first: u32,
    count: u32,
    drawn: bool,
) -> FakeBackend {
    (first..first + count).fold(board, |board, ordinal| {
        board.with_pool_object(
            root,
            ObservedPoolObject {
                object: ObjectRef::new(family, ordinal),
                label: RawLabel::from(""),
                plugged: drawn,
                drawn,
            },
        )
    })
}

/// A fresh board on `inventory`: the root pools hold what the board's layout leaves free.
fn fresh_on(inventory: Inventory) -> FakeBackend {
    let board = with_ports(FakeBackend::new().with_inventory(inventory));
    let board = seed(board, Family::Dpbp, 0, 16, false);
    let board = seed(board, Family::Dpmcp, 16, 64, false);
    seed(board, Family::Dpcon, 80, 64, false)
}

/// A fresh board with sixteen CPUs and the reference dpmacs.
pub fn fresh() -> FakeBackend {
    fresh_on(ref_inventory(16))
}

/// One port the kernel terminates.
pub const ONE_PORT: &str = "[port.lan0]\ndpmac = \"dpmac.4\"\nrate = 25000\ntenant = \"kernel\"\n";

/// The kernel port beside a userspace router on its own port, so the run creates a container.
pub const WITH_ROUTER: &str = "[tenant.router]\ndataplane = \"userspace-poll\"\nmax_cores = 4\n\
    [port.lan0]\ndpmac = \"dpmac.4\"\nrate = 25000\ntenant = \"kernel\"\n\
    [port.wan0]\ndpmac = \"dpmac.7\"\nrate = 10000\ntenant = \"router\"\n";
