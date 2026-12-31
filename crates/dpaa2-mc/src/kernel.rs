//! `KernelControl` over the fsl-mc sysfs bus.
//!
//! The sysfs mechanics live in [`dpaa2_hal::FslMcSysfs`]; this module keeps the
//! adapter policy. Binding `dpaa2-eth` is normally automatic once a DPNI is
//! plugged, so `bind` is best-effort. Netdev observation reads the DPNI's
//! `net/` directory; a fixed-link DPMAC that the driver does not bind simply
//! has no such entry, which is reported as "no netdev" rather than an error
//! (mc-backend spec).

use std::path::PathBuf;
use std::time::Duration;

use dpaa2_api::contract::KernelControl;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef};
use dpaa2_api::families::dpmac::CarrierSource;
use dpaa2_api::families::dprc;
use dpaa2_api::families::pool_lifecycle::RawDriver;
use dpaa2_hal::{ETH_DRIVER, FslMcSysfs};

use crate::retry::{RetryPolicy, SharedBounds};

/// The pause between two looks for a child's device node; the engine polls the kernel bind at
/// the same pace.
const DEVICE_NODE_POLL: Duration = Duration::from_millis(250);

/// How many looks a child's device node gets after the rescan: 20 pauses, so 5 seconds. The
/// kernel registers a child the run just created asynchronously, well within that on the board
/// (bead dpaa2-controlplane-zkxr.51).
const DEVICE_NODE_LOOKS: u32 = 21;

/// Reads DPAA2 netdev state from sysfs under a given root container.
pub struct SysfsKernel {
    bus: FslMcSysfs,
}

impl SysfsKernel {
    /// Observes the given root container (typically `dprc.1`) at the default sysfs
    /// paths.
    #[must_use]
    pub fn new(container: impl Into<String>) -> Self {
        Self {
            bus: FslMcSysfs::new(container),
        }
    }

    /// Overrides the sysfs devices root (for tests against a fixture tree).
    #[must_use]
    pub fn with_devices_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.bus = self.bus.with_devices_root(root);
        self
    }

    /// Overrides the sysfs drivers root (for tests against a fixture tree).
    #[must_use]
    pub fn with_drivers_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.bus = self.bus.with_drivers_root(root);
        self
    }
}

impl KernelControl for SysfsKernel {
    /// A tolerant nudge, never the judgment. Binding `dpaa2-eth` is usually automatic on
    /// plug, so this attempts an explicit bind only where the driver's bind attribute
    /// exists and treats an already-bound device (`EBUSY`) as success. The write's outcome
    /// is NOT the probe verdict — bind liveness is judged per-target by read-back
    /// (`docs/baseline/dpio.md` DPIO-I5; mc-backend spec requirement 2), through
    /// [`observe_bind_probe`](crate::probe::observe_bind_probe), not from this write.
    fn bind(&self, dpni: DpniId) -> Result<(), Error> {
        // Binding is usually automatic; only attempt an explicit bind if the driver
        // bind attribute exists, and treat "already bound" as success.
        if !self.bus.eth_bind_exists() {
            return Ok(());
        }
        match self.bus.bind_eth(&dpni.to_string()) {
            Ok(()) => Ok(()),
            // Already bound (EBUSY) or not-applicable — not fatal for convergence.
            Err(e) if e.kind() == std::io::ErrorKind::ResourceBusy => Ok(()),
            Err(e) => {
                tracing::debug!(%dpni, error = %e, "explicit bind failed (continuing)");
                Ok(())
            }
        }
    }

    /// Level-triggered (ADR-0008 §8): unbind only while `fsl_dpaa2_eth` still holds the
    /// dpni — read back the nested driver link first — so a teardown re-run over an
    /// already-unbound dpni is a no-op, mirroring the child VFIO unbind's idempotence.
    /// The disconnect that precedes unbind makes dpaa2-eth release the netdev
    /// asynchronously (ADR-0008 §8 endpoint-changed path), so a correct write can still
    /// lose the race; `ENODEV` (os error 19) / `ENOENT` from the write is therefore
    /// treated as already-unbound success, not a failure.
    fn unbind(&self, dpni: DpniId) -> Result<(), Error> {
        match self.dpni_driver(dpni)? {
            Some(driver) if driver.as_str() == ETH_DRIVER => {
                match self.bus.unbind_eth(&dpni.to_string()) {
                    Ok(()) => Ok(()),
                    Err(e)
                        if e.kind() == std::io::ErrorKind::NotFound
                            || e.raw_os_error() == Some(19) =>
                    {
                        Ok(())
                    }
                    Err(e) => Err(Error::Io(e)),
                }
            }
            _ => Ok(()),
        }
    }

    fn netdev_of(&self, dpni: DpniId) -> Result<Option<String>, Error> {
        self.bus.netdev_of(&dpni.to_string()).map_err(Error::Io)
    }

    fn dpni_driver(&self, dpni: DpniId) -> Result<Option<RawDriver>, Error> {
        self.bus
            .device_driver(&dpni.to_string())
            .map(|d| d.map(RawDriver::from))
            .map_err(Error::Io)
    }

    /// Reads the carrier of the bus device the core's arbitration mapping picked, via the one
    /// `FslMcSysfs::carrier_of` sysfs route — no restool spawn (mc-backend spec "Carrier
    /// resolves per owner"). The id→bus-device naming follows the module's convention:
    /// `dpni.N` for a `KernelOwned` port's peer, `dpmac.N` for an `Offered`/`RemoteOwned` port,
    /// `dpdmux.N` (its `evb%d` netdev) for a mux-fed port, each
    /// the bare `Display` the sysfs layout resolves by (`dpmac.N`'s netdev is `macN` under
    /// `CONFIG_FSL_DPAA2_MAC_NETDEVS`; `docs/baseline/dpmac.md` DPMAC-I6).
    fn carrier(&self, source: CarrierSource) -> Result<Option<bool>, Error> {
        let device = match source {
            CarrierSource::PeerDpni(dpni) => dpni.to_string(),
            CarrierSource::Dpmac(dpmac) => dpmac.to_string(),
            CarrierSource::EvbUplink(mux) => mux.to_string(),
        };
        self.bus.carrier_of(&device).map_err(Error::Io)
    }

    // ---- child-DPRC VFIO binding (dprc-encapsulation task 3.2) ----
    //
    // Pure sysfs mechanics on the fsl-mc bus: the DPRC's own `driver_override`, the
    // `vfio-fsl-mc` driver's `bind`/`unbind`, and read-back of the `driver` and
    // `iommu_group` links. The driver-name sentinel is `dprc::VFIO_FSL_MC_DRIVER`, read
    // from the core so the adapter never spells its own copy (design D5; ADR-0003). Observations
    // report raw sysfs facts; the core judges them (`dprc::VfioBind::classify`). No
    // method touches the MC object or a lifecycle phase — a bus event is not an MC
    // transition (DPRC-I7).

    fn vfio_set_override(&self, dprc: DprcId) -> Result<(), Error> {
        set_vfio_override(&self.bus, dprc, &SharedBounds)
    }

    fn vfio_bind(&self, dprc: DprcId) -> Result<(), Error> {
        self.bus
            .bind_driver(dprc::VFIO_FSL_MC_DRIVER, &dprc.to_string())
            .map_err(|source| Error::KernelBind {
                dprc,
                path: self.bus.bind_path(dprc::VFIO_FSL_MC_DRIVER),
                source,
            })
    }

    /// Writes `driver_override = fsl_mc_dprc` on the child dprc, then binds it to that driver —
    /// the mandatory order the board proved (V-DPSW-5 rev 7, bead dpaa2-controlplane-dbf.19,
    /// finding 54). A runtime-created child dprc reads back `unplugged` in its parent and restool
    /// refuses to plug a dprc by design; the fsl-mc bus match skips unplugged objects (only the
    /// root dprc is exempt), so a bare `bind` write returns `ENODEV` with zero probe activity — the
    /// match refusing, not a probe failure. The override bypasses the plugged check (the same
    /// mechanism `vfio-fsl-mc` uses on child dprcs, which are never plugged either), so it is
    /// required, not optional — the rev-3 "matching driver, so no override" belief is refuted.
    /// Both writes race the asynchronous bus scan that follows `restool dprc sync`, so a freshly
    /// created child reads `ENOENT` (device node absent) or `ENODEV` before it registers; either is
    /// deferral — return without binding, the next ensure pass re-observes and re-kicks — not
    /// failure. The registered name carries the underscore in sysfs (`dprc::FSL_MC_DPRC_DRIVER`;
    /// V-DPRTC-3 lore).
    fn dprc_kernel_bind(&self, dprc: DprcId) -> Result<(), Error> {
        let dprc = dprc.to_string();
        match self
            .bus
            .set_driver_override(&dprc, dprc::FSL_MC_DPRC_DRIVER)
        {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound || e.raw_os_error() == Some(19) => {
                return Ok(());
            }
            Err(e) => return Err(Error::Io(e)),
        }
        tolerate_unscanned_dprc(self.bus.bind_driver(dprc::FSL_MC_DPRC_DRIVER, &dprc))
    }

    fn vfio_unbind(&self, dprc: DprcId) -> Result<(), Error> {
        // Unbind, then clear the override to driverless — an unplugged child never matches by id table, so a later fsl_mc_dprc handoff must re-write the override (V-DPSW-5 rev 7, finding 54).
        let dprc = dprc.to_string();
        self.bus
            .unbind_driver(dprc::VFIO_FSL_MC_DRIVER, &dprc)
            .map_err(Error::Io)?;
        self.bus.set_driver_override(&dprc, "").map_err(Error::Io)
    }

    fn bound_driver(&self, dprc: DprcId) -> Result<Option<RawDriver>, Error> {
        self.bus
            .bound_driver(&dprc.to_string())
            .map(|d| d.map(RawDriver::from))
            .map_err(Error::Io)
    }

    fn driver_override(&self, dprc: DprcId) -> Result<Option<String>, Error> {
        self.bus
            .driver_override(&dprc.to_string())
            .map_err(Error::Io)
    }

    fn iommu_group(&self, dprc: DprcId) -> Result<Option<u32>, Error> {
        self.bus.iommu_group(&dprc.to_string()).map_err(Error::Io)
    }

    /// Reads the flat root device's bound driver first, then unbinds only while one holds it —
    /// a dpsw the kernel left unbound carries no driver and is a no-op, so a teardown re-run
    /// converges (level-triggered, mirroring [`unbind`](Self::unbind)). A lost release race
    /// (`ENODEV`/`ENOENT`) is already-unbound success, not a failure (ADR-0008 §8).
    fn unbind_current(&self, object: &ObjectRef) -> Result<(), Error> {
        let name = object.to_string();
        match self.bus.bound_driver(&name).map_err(Error::Io)? {
            Some(driver) => match self.bus.unbind_driver(&driver, &name) {
                Ok(()) => Ok(()),
                Err(e)
                    if e.kind() == std::io::ErrorKind::NotFound || e.raw_os_error() == Some(19) =>
                {
                    Ok(())
                }
                Err(e) => Err(Error::Io(e)),
            },
            None => Ok(()),
        }
    }

    fn driver_of(&self, object: &ObjectRef) -> Result<Option<RawDriver>, Error> {
        self.bus
            .bound_driver(&object.to_string())
            .map(|d| d.map(RawDriver::from))
            .map_err(Error::Io)
    }
}

/// Writes the `vfio-fsl-mc` override once the child's device node is on the bus. The kernel
/// registers a child the run just created asynchronously, so an absent node gets a bus rescan and
/// a bounded wait under `policy`; a node that never appears fails naming its path, and a failed
/// write names the override's (bead dpaa2-controlplane-zkxr.51).
fn set_vfio_override(
    bus: &FslMcSysfs,
    dprc: DprcId,
    policy: &impl RetryPolicy,
) -> Result<(), Error> {
    let name = dprc.to_string();
    let node = bus.device_path(&name);
    if !node.exists() {
        // A nudge only: the kernel's own scan may still register the node, so the wait decides.
        let _ = bus.rescan();
        let (present, looks) = policy.run_within(
            DEVICE_NODE_LOOKS,
            DEVICE_NODE_POLL,
            || node.exists(),
            |present| !present,
        );
        if !present {
            let waited = DEVICE_NODE_POLL * (looks - 1);
            return Err(Error::KernelBind {
                dprc,
                path: node,
                source: std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!(
                        "the device did not appear within {} seconds",
                        waited.as_secs()
                    ),
                ),
            });
        }
    }
    bus.set_driver_override(&name, dprc::VFIO_FSL_MC_DRIVER)
        .map_err(|source| Error::KernelBind {
            dprc,
            path: bus.driver_override_path(&name),
            source,
        })
}

/// Maps a `fsl_mc_dprc` bind write's outcome: `ENODEV` (os error 19) is the lost race against the
/// post-`sync` bus scan — deferral, the next ensure pass re-kicks — so it reads as success; every
/// other error propagates (V-DPSW-5 rev 4, bead dpaa2-controlplane-dbf.19).
fn tolerate_unscanned_dprc(result: std::io::Result<()>) -> Result<(), Error> {
    match result {
        Err(e) if e.raw_os_error() == Some(19) => Ok(()),
        other => other.map_err(Error::Io),
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::families::dprc::{VFIO_FSL_MC_DRIVER, VfioBind};

    use super::*;

    /// A fixture fsl-mc bus: a `devices/dprc.2` node, a `drivers/vfio-fsl-mc` dir, and
    /// an `iommu_groups/11` dir, plus a [`SysfsKernel`] pointed at them. The whole VFIO
    /// face runs against this tree with no board (the sysfs-mock idiom).
    struct Fixture {
        base: PathBuf,
        devices: PathBuf,
        drivers: PathBuf,
        kernel: SysfsKernel,
    }

    impl Fixture {
        fn new(tag: &str) -> Self {
            let base = std::env::temp_dir().join(format!("dpaa2-mc-vfio-{tag}"));
            let _ = std::fs::remove_dir_all(&base);
            let devices = base.join("devices");
            let drivers = base.join("drivers");
            std::fs::create_dir_all(devices.join("dprc.2")).unwrap();
            std::fs::create_dir_all(drivers.join(VFIO_FSL_MC_DRIVER)).unwrap();
            std::fs::create_dir_all(base.join("iommu_groups/11")).unwrap();
            let kernel = SysfsKernel {
                bus: FslMcSysfs::new("dprc.1")
                    .with_devices_root(&devices)
                    .with_drivers_root(&drivers)
                    .with_bus_root(&base),
            };
            Self {
                base,
                devices,
                drivers,
                kernel,
            }
        }

        /// Model the kernel's post-bind links: `driver` -> vfio-fsl-mc, `iommu_group` -> 11.
        fn link_bound(&self) {
            let dprc_dir = self.devices.join("dprc.2");
            std::os::unix::fs::symlink(
                self.drivers.join(VFIO_FSL_MC_DRIVER),
                dprc_dir.join("driver"),
            )
            .unwrap();
            std::os::unix::fs::symlink(
                self.base.join("iommu_groups/11"),
                dprc_dir.join("iommu_group"),
            )
            .unwrap();
        }

        /// Fabricate the NESTED dpni `driver` link (`devices/dprc.1/dpni.7/driver` ->
        /// the dpaa2-eth driver dir), unlike [`link_bound`](Self::link_bound)'s flat dprc
        /// path — the layout `device_driver` reads.
        fn link_dpni_driver(&self) {
            let dev = self.devices.join("dprc.1/dpni.7");
            std::fs::create_dir_all(&dev).unwrap();
            let driver = self.drivers.join("fsl_dpaa2_eth");
            std::fs::create_dir_all(&driver).unwrap();
            std::os::unix::fs::symlink(&driver, dev.join("driver")).unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn bind_scenario_sets_override_binds_and_is_observed_bound_with_a_group() {
        // Spec scenario "Bind a scratch child to VFIO": set override + bind ⇒ observed
        // bound to vfio-fsl-mc and its IOMMU group exists.
        let fx = Fixture::new("bind");
        let dprc = DprcId::new(2);

        fx.kernel.vfio_set_override(dprc).expect("override");
        assert_eq!(
            fx.kernel.driver_override(dprc).expect("read override"),
            Some(VFIO_FSL_MC_DRIVER.to_owned())
        );

        fx.kernel.vfio_bind(dprc).expect("bind");
        assert_eq!(
            std::fs::read_to_string(fx.drivers.join(VFIO_FSL_MC_DRIVER).join("bind")).unwrap(),
            "dprc.2"
        );

        fx.link_bound();
        let bound = fx.kernel.bound_driver(dprc).expect("bound driver");
        assert_eq!(
            bound.as_ref().map(RawDriver::as_str),
            Some(VFIO_FSL_MC_DRIVER)
        );
        // The core judges the raw name into the plugged-face bind state.
        assert_eq!(
            VfioBind::classify(bound.as_ref().map(RawDriver::as_str)),
            VfioBind::BoundVfioFslMc
        );
        assert_eq!(fx.kernel.iommu_group(dprc).expect("group"), Some(11));
    }

    #[test]
    fn vfio_handoff_sets_override_binds_and_classifies_the_driver_link() {
        // pool-objects task 3.3: the composing handoff writes driver_override + the bind
        // node, then classifies the read-back driver link (the core judges, not the write).
        let fx = Fixture::new("handoff");
        let dprc = DprcId::new(2);
        // The kernel's post-bind links are present when the handoff reads them back.
        fx.link_bound();

        let bind = crate::vfio_handoff(&fx.kernel, dprc).expect("handoff");

        // The override was written and the bind node carries the child id.
        assert_eq!(
            fx.kernel.driver_override(dprc).expect("override"),
            Some(VFIO_FSL_MC_DRIVER.to_owned())
        );
        assert_eq!(
            std::fs::read_to_string(fx.drivers.join(VFIO_FSL_MC_DRIVER).join("bind")).unwrap(),
            "dprc.2"
        );
        assert_eq!(bind, VfioBind::BoundVfioFslMc);
    }

    #[test]
    fn unbind_scenario_clears_the_override_and_reads_back_unbound() {
        // Spec scenario "Unbind restores the unbound state": unbind + clear override ⇒
        // observed unbound (no driver), override cleared, eligible for fsl_mc_dprc again.
        let fx = Fixture::new("unbind");
        let dprc = DprcId::new(2);
        fx.kernel.vfio_set_override(dprc).expect("override");

        fx.kernel.vfio_unbind(dprc).expect("unbind");
        assert_eq!(
            std::fs::read_to_string(fx.drivers.join(VFIO_FSL_MC_DRIVER).join("unbind")).unwrap(),
            "dprc.2"
        );
        // The override is cleared as part of the unbind contract, so it reads unset.
        assert_eq!(
            fx.kernel.driver_override(dprc).expect("override read"),
            None
        );
        // No `driver` link ⇒ no bound driver ⇒ the core reads it Unbound.
        let bound = fx.kernel.bound_driver(dprc).expect("bound");
        assert_eq!(bound, None);
        assert_eq!(
            VfioBind::classify(bound.as_ref().map(RawDriver::as_str)),
            VfioBind::Unbound
        );
    }

    #[test]
    fn observation_reads_absent_facts_as_none_never_an_error() {
        // A pristine child (no override, no driver, no group) reports every observation
        // as None — an absent fact is not an error (adapters report, never judge).
        let fx = Fixture::new("absent");
        let dprc = DprcId::new(2);
        assert_eq!(fx.kernel.driver_override(dprc).unwrap(), None);
        assert_eq!(fx.kernel.bound_driver(dprc).unwrap(), None);
        assert_eq!(fx.kernel.iommu_group(dprc).unwrap(), None);
    }

    #[test]
    fn dpni_driver_reads_the_nested_driver_link() {
        // The per-target probe read-back (DPNI-I4): the nested dpni driver link, absent
        // then present, reported verbatim — the core judges the name, not this face.
        let fx = Fixture::new("dpni-driver");
        let dpni = DpniId::new(7);
        assert_eq!(fx.kernel.dpni_driver(dpni).unwrap(), None);
        fx.link_dpni_driver();
        assert_eq!(
            fx.kernel
                .dpni_driver(dpni)
                .unwrap()
                .as_ref()
                .map(RawDriver::as_str),
            Some("fsl_dpaa2_eth")
        );
    }

    #[test]
    fn eth_unbind_writes_the_bound_dpni_and_is_a_noop_when_already_unbound() {
        // unbind releases fsl_dpaa2_eth (the §8 teardown verb); a re-run over an already-unbound dpni writes nothing (pool-objects design D12).
        let fx = Fixture::new("eth-unbind");
        let dpni = DpniId::new(7);
        let unbind = fx.drivers.join("fsl_dpaa2_eth").join("unbind");
        fx.link_dpni_driver();

        fx.kernel.unbind(dpni).expect("unbind");
        // Bare bus device name, no container prefix (fsl-mc-bus.c dev_set_name; the driver attribute resolves by bus device name via bus.c bus_find_device_by_name).
        assert_eq!(std::fs::read_to_string(&unbind).unwrap(), "dpni.7");

        std::fs::remove_file(fx.devices.join("dprc.1/dpni.7/driver")).unwrap();
        std::fs::write(&unbind, b"sentinel").unwrap();
        fx.kernel.unbind(dpni).expect("idempotent unbind");
        assert_eq!(std::fs::read_to_string(&unbind).unwrap(), "sentinel");
    }

    /// A lost release race is already-unbound, not fatal (ADR-0008 §8): the disconnect ahead
    /// of unbind can make dpaa2-eth release the netdev first, so a correct write returns
    /// ENODEV (os error 19). The fixture reproduces the same branch with ENOENT — a nested
    /// driver link naming `fsl_dpaa2_eth` still present, but no unbind attribute to write — and
    /// the tolerant unbind stays a no-op success (teardown is level-triggered).
    #[test]
    fn eth_unbind_tolerates_a_lost_release_race() {
        let fx = Fixture::new("eth-unbind-race");
        let dpni = DpniId::new(7);
        let dev = fx.devices.join("dprc.1/dpni.7");
        std::fs::create_dir_all(&dev).unwrap();
        std::os::unix::fs::symlink(fx.drivers.join("fsl_dpaa2_eth"), dev.join("driver")).unwrap();
        fx.kernel
            .unbind(dpni)
            .expect("a lost release race is already-unbound, not a failure");
    }

    #[test]
    fn unbind_current_releases_the_bound_driver_and_is_a_noop_when_unbound() {
        // The dpsw teardown verb (ADR-0008 §8): read the flat device's driver, unbind only
        // while one holds it, and a re-run over an already-unbound device writes nothing.
        use dpaa2_api::core::family::Family;

        let fx = Fixture::new("unbind-current");
        let dpsw = ObjectRef::new(Family::Dpsw, 7);
        let driver = fx.drivers.join("fsl_dpaa2_switch");
        std::fs::create_dir_all(&driver).unwrap();
        let dev = fx.devices.join("dpsw.7");
        std::fs::create_dir_all(&dev).unwrap();
        std::os::unix::fs::symlink(&driver, dev.join("driver")).unwrap();

        fx.kernel.unbind_current(&dpsw).expect("unbind current");
        assert_eq!(
            std::fs::read_to_string(driver.join("unbind")).unwrap(),
            "dpsw.7"
        );

        // No driver link ⇒ nothing bound ⇒ a no-op that leaves the unbind attribute untouched.
        std::fs::remove_file(dev.join("driver")).unwrap();
        std::fs::write(driver.join("unbind"), b"sentinel").unwrap();
        fx.kernel
            .unbind_current(&dpsw)
            .expect("idempotent unbind current");
        assert_eq!(
            std::fs::read_to_string(driver.join("unbind")).unwrap(),
            "sentinel"
        );
    }

    #[test]
    fn carrier_reads_the_source_device_over_one_sysfs_route() {
        // mc-backend spec "Carrier resolves per owner": the PeerDpni source reads dpni.N's
        // netdev carrier, the Dpmac source reads dpmac.N's macN carrier, and a driverless
        // dpmac (no net/) reads None — all via carrier_of, no restool spawn.
        use dpaa2_api::core::model::DpmacId;
        use dpaa2_api::families::dpmac::CarrierSource;

        let fx = Fixture::new("carrier");
        let dpni_net = fx.devices.join("dprc.1/dpni.7/net/eth1");
        std::fs::create_dir_all(&dpni_net).unwrap();
        std::fs::write(dpni_net.join("carrier"), "1\n").unwrap();
        let mac_net = fx.devices.join("dprc.1/dpmac.4/net/mac4");
        std::fs::create_dir_all(&mac_net).unwrap();
        std::fs::write(mac_net.join("carrier"), "0\n").unwrap();
        std::fs::create_dir_all(fx.devices.join("dprc.1/dpmac.9")).unwrap();

        assert_eq!(
            fx.kernel
                .carrier(CarrierSource::PeerDpni(DpniId::new(7)))
                .unwrap(),
            Some(true)
        );
        assert_eq!(
            fx.kernel
                .carrier(CarrierSource::Dpmac(DpmacId::new(4)))
                .unwrap(),
            Some(false)
        );
        assert_eq!(
            fx.kernel
                .carrier(CarrierSource::Dpmac(DpmacId::new(9)))
                .unwrap(),
            None
        );
    }

    #[test]
    fn override_propagation_is_observed_on_a_subsequently_added_child() {
        // The propagation surface: a child added after the container was bound inherits
        // the override, observed here as a pre-set driver_override on a child that was
        // never explicitly overridden by this adapter (the kernel's bus notifier wrote
        // it). The observation reports the raw inherited value.
        let fx = Fixture::new("propagation");
        let added = fx.devices.join("dprc.5");
        std::fs::create_dir_all(&added).unwrap();
        std::fs::write(added.join("driver_override"), VFIO_FSL_MC_DRIVER).unwrap();

        let child = DprcId::new(5);
        assert_eq!(
            fx.kernel
                .driver_override(child)
                .expect("inherited override"),
            Some(VFIO_FSL_MC_DRIVER.to_owned())
        );
    }

    /// `dprc_kernel_bind` writes `driver_override = fsl_mc_dprc` first, then the driver's `bind`
    /// file — the mandatory override-then-bind order the board proved (V-DPSW-5 rev 7, finding 54).
    #[test]
    fn dprc_kernel_bind_sets_the_override_then_binds_a_present_device() {
        let fx = Fixture::new("kernel-bind");
        std::fs::create_dir_all(fx.drivers.join(dprc::FSL_MC_DPRC_DRIVER)).unwrap();
        let dprc = DprcId::new(2);

        fx.kernel.dprc_kernel_bind(dprc).expect("bind");

        assert_eq!(
            fx.kernel.driver_override(dprc).expect("override"),
            Some(dprc::FSL_MC_DPRC_DRIVER.to_owned())
        );
        assert_eq!(
            std::fs::read_to_string(fx.drivers.join(dprc::FSL_MC_DPRC_DRIVER).join("bind"))
                .unwrap(),
            "dprc.2"
        );
    }

    /// An absent device node (`devices/dprc.9` missing, so no `driver_override` file to write) is
    /// the unscanned race: the override write returns ENOENT, so the bind is deferred — Ok, and
    /// nothing reaches the driver's `bind` file (V-DPSW-5 rev 7, finding 54).
    #[test]
    fn dprc_kernel_bind_defers_when_the_device_node_is_absent() {
        let fx = Fixture::new("kernel-bind-absent");
        std::fs::create_dir_all(fx.drivers.join(dprc::FSL_MC_DPRC_DRIVER)).unwrap();
        let bind = fx.drivers.join(dprc::FSL_MC_DPRC_DRIVER).join("bind");

        fx.kernel
            .dprc_kernel_bind(DprcId::new(9))
            .expect("absent device defers, not fails");

        assert!(
            !bind.exists(),
            "no bind write when the device node is unscanned"
        );
    }

    /// The `fsl_mc_dprc` bind write that loses the race against the post-`sync` bus scan returns
    /// `ENODEV` (os error 19); that is deferral, so the kick reads as success — any other errno
    /// still fails (V-DPSW-5 rev 4, bead dpaa2-controlplane-dbf.19).
    #[test]
    fn dprc_kernel_bind_defers_on_the_unscanned_enodev_but_fails_other_errors() {
        tolerate_unscanned_dprc(Err(std::io::Error::from_raw_os_error(19)))
            .expect("ENODEV is deferral, not failure");
        assert!(matches!(
            tolerate_unscanned_dprc(Err(std::io::Error::from_raw_os_error(13))),
            Err(Error::Io(_))
        ));
    }
    /// A test pace that counts its pauses and, when given a device node, registers it at the
    /// first pause, as the kernel's scan does after the rescan.
    struct Looks {
        appears: Option<PathBuf>,
        pauses: std::cell::Cell<u32>,
    }

    impl Looks {
        fn new(appears: Option<PathBuf>) -> Self {
            Self {
                appears,
                pauses: std::cell::Cell::new(0),
            }
        }
    }

    impl RetryPolicy for Looks {
        fn pause(&self, backoff: Duration) {
            assert_eq!(backoff, DEVICE_NODE_POLL);
            self.pauses.set(self.pauses.get() + 1);
            if let Some(node) = &self.appears {
                std::fs::create_dir_all(node).unwrap();
            }
        }
    }

    /// A child the run just created whose node the bus has not registered yet: the override
    /// rescans, waits for the node, then writes as it would on a present node (bead
    /// dpaa2-controlplane-zkxr.51).
    #[test]
    fn vfio_override_rescans_and_waits_for_an_unregistered_child() {
        let fx = Fixture::new("override-late-node");
        let node = fx.devices.join("dprc.9");
        let looks = Looks::new(Some(node.clone()));

        set_vfio_override(&fx.kernel.bus, DprcId::new(9), &looks).expect("override");

        assert_eq!(
            std::fs::read_to_string(fx.base.join("rescan")).unwrap(),
            "1"
        );
        assert_eq!(looks.pauses.get(), 1);
        assert_eq!(
            std::fs::read_to_string(node.join("driver_override")).unwrap(),
            VFIO_FSL_MC_DRIVER
        );
    }

    /// A present node is written at once: no rescan, no wait.
    #[test]
    fn vfio_override_on_a_present_node_neither_rescans_nor_waits() {
        let fx = Fixture::new("override-present-node");
        let looks = Looks::new(None);

        set_vfio_override(&fx.kernel.bus, DprcId::new(2), &looks).expect("override");

        assert!(!fx.base.join("rescan").exists());
        assert_eq!(looks.pauses.get(), 0);
    }

    /// A node that never appears fails after the bounded looks, naming the node's path, never a
    /// bare io error and never an override write.
    #[test]
    fn vfio_override_names_the_node_that_never_appeared() {
        let fx = Fixture::new("override-no-node");
        let looks = Looks::new(None);

        let error = set_vfio_override(&fx.kernel.bus, DprcId::new(9), &looks).unwrap_err();

        assert_eq!(looks.pauses.get(), DEVICE_NODE_LOOKS - 1);
        let Error::KernelBind { dprc, path, source } = &error else {
            panic!("{error:?}");
        };
        assert_eq!(*dprc, DprcId::new(9));
        assert_eq!(*path, fx.devices.join("dprc.9"));
        assert_eq!(source.kind(), std::io::ErrorKind::TimedOut);
        assert_eq!(
            error.to_string(),
            format!(
                "binding dprc.9 to its driver failed at {}: the device did not appear within 5 \
                 seconds",
                path.display()
            )
        );
    }

    /// A failed bind write names the driver's `bind` attribute it wrote.
    #[test]
    fn vfio_bind_names_the_attribute_it_failed_to_write() {
        let fx = Fixture::new("bind-no-driver");
        std::fs::remove_dir_all(fx.drivers.join(VFIO_FSL_MC_DRIVER)).unwrap();

        let error = fx.kernel.vfio_bind(DprcId::new(2)).unwrap_err();

        assert!(
            matches!(&error, Error::KernelBind { path, .. }
                if *path == fx.drivers.join(VFIO_FSL_MC_DRIVER).join("bind")),
            "{error:?}"
        );
    }
}
