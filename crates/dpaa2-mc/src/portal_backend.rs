//! The portal-backed [`McControl`] (mc-portal-backend design D13).
//!
//! Reads ride the census engine in [`crate::portal`]. Writes ride one actuation shape:
//! resolve the container, open its dprc session, run the cited guards and the verbs,
//! and close explicitly. Each family's create recipe and restool's outcome-affecting
//! client guards live in that family's plug, cited to the restool line they mirror;
//! restool's print-only quirks drop. Every method the portal does not carry yet
//! returns one typed [`Error::NotCarried`] refusal.

use std::cell::{Ref, RefCell};
use std::collections::BTreeMap;
use std::time::Duration;

use dpaa2_api::contract::{
    Actuated, DpdmuxDetail, DpseciDetail, DpswDetail, McControl, Primitive, WireControl,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::Inventory;
use dpaa2_api::core::model::{
    DpmacId, DpniId, DprcId, MacAddr, ObjectRef, ObservedDpmac, ObservedDpni, ObservedTopology,
};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdmux::DpdmuxCfg;
use dpaa2_api::families::dpio::{DpioCfg, Priorities};
use dpaa2_api::families::dpmac::DpmacObservation;
use dpaa2_api::families::dpni::{DpniCfg, DpniOpt, LinkState};
use dpaa2_api::families::dprc;
use dpaa2_api::families::dpseci::DpseciCfg;
use dpaa2_api::families::dpsw::DpswCfg;
use dpaa2_api::families::pool_lifecycle::ObservedPoolObject;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_hal::families::dpni::{GetAttributes, SetPrimaryMac};
use dpaa2_hal::families::dprc::{Assign, Connect, CreateDpni, DestroyDpni, SetObjLabel};
use dpaa2_hal::{
    Carrier, DpmacCounter, Dpni, DpniAttributes, DpniCreate, Dprc, Endpoint, Frame, FslMcSysfs,
    Handle, Label, ObjectType, ResponseFrame, TransportRefusal, Verb,
};
use dpaa2_trace::{Capture, CaptureLog, CaptureSource};

use crate::parse::dpmac_link_type;
use crate::portal::{
    self, ContainerCensus, NamedCarrier, PortalError, names, parent_in, send, session, walk,
};
use crate::portal_judgment::{HeldCapabilities, Refusal, Transport};
use crate::restool::{
    DPMAC_COUNTERS_1039, PORTAL_OPEN_ATTEMPTS, PORTAL_OPEN_BACKOFF, classify_dpmac_counters,
    default_cores, dpni_opt_bit, dpni_options_mask, map_dpmac_eth_if,
};

/// The api error for a method the portal does not carry yet (mc-portal-backend design D13).
fn not_carried(method: &'static str) -> Error {
    Error::NotCarried { method }
}

/// The api error for a portal failure: a firmware status keeps its raw byte, a guard
/// keeps restool's message, a busy window that never cleared is restool's typed give-up,
/// and every other refusal is a backend failure.
pub(crate) fn api_error(error: PortalError) -> Error {
    match error {
        PortalError::Refused(Refusal::Firmware(status)) => Error::McStatus {
            status: status.code(),
        },
        PortalError::Guard(detail) => Error::RestoolGuard {
            detail: detail.to_owned(),
        },
        PortalError::Refused(Refusal::Transport(Transport::Busy)) => Error::PortalBusy {
            attempts: PORTAL_OPEN_ATTEMPTS,
            detail: TransportRefusal::Busy.to_string(),
        },
        other => Error::Backend(format!("portal refusal: {other:?}")),
    }
}

/// The counters `dpmac info` reads, in its print order, each paired with the name
/// [`DPMAC_COUNTERS_1039`] spells (`restool/dpmac_commands.c`:279-307).
const COUNTERS_1039: [DpmacCounter; 28] = [
    DpmacCounter::IngAllFrame,
    DpmacCounter::IngGoodFrame,
    DpmacCounter::IngErrFrame,
    DpmacCounter::IngFrameDiscard,
    DpmacCounter::IngUcastFrame,
    DpmacCounter::IngBcastFrame,
    DpmacCounter::IngMcastFrame,
    DpmacCounter::IngFrame64,
    DpmacCounter::IngFrame127,
    DpmacCounter::IngFrame255,
    DpmacCounter::IngFrame511,
    DpmacCounter::IngFrame1023,
    DpmacCounter::IngFrame1518,
    DpmacCounter::IngFrame1519Max,
    DpmacCounter::IngFrag,
    DpmacCounter::IngJabber,
    DpmacCounter::IngAlignErr,
    DpmacCounter::IngOversized,
    DpmacCounter::IngValidPauseFrame,
    DpmacCounter::IngByte,
    DpmacCounter::EgrGoodFrame,
    DpmacCounter::EgrUcastFrame,
    DpmacCounter::EgrMcastFrame,
    DpmacCounter::EgrBcastFrame,
    DpmacCounter::EgrErrFrame,
    DpmacCounter::EgrUndersized,
    DpmacCounter::EgrValidPauseFrame,
    DpmacCounter::EgrByte,
];

/// The `DPMAC_ETH_IF_*` token of each raw `enum dpmac_eth_if` value
/// (`restool/mc_v9/fsl_dpmac.h`:108-121).
const ETH_IF_TOKENS: [&str; 12] = [
    "DPMAC_ETH_IF_MII",
    "DPMAC_ETH_IF_RMII",
    "DPMAC_ETH_IF_SMII",
    "DPMAC_ETH_IF_GMII",
    "DPMAC_ETH_IF_RGMII",
    "DPMAC_ETH_IF_SGMII",
    "DPMAC_ETH_IF_QSGMII",
    "DPMAC_ETH_IF_XAUI",
    "DPMAC_ETH_IF_XFI",
    "DPMAC_ETH_IF_CAUI",
    "DPMAC_ETH_IF_1000BASEX",
    "DPMAC_ETH_IF_USXGMII",
];

/// The `DPMAC_LINK_TYPE_*` token of each raw `enum dpmac_link_type` value
/// (`restool/mc_v9/fsl_dpmac.h`:86-91).
const LINK_TYPE_TOKENS: [&str; 4] = [
    "DPMAC_LINK_TYPE_NONE",
    "DPMAC_LINK_TYPE_FIXED",
    "DPMAC_LINK_TYPE_PHY",
    "DPMAC_LINK_TYPE_BACKPLANE",
];

/// The token of a raw dpmac enum byte, or a parse error naming the field.
fn token(tokens: &[&'static str], raw: u8, field: &str) -> Result<&'static str, Error> {
    tokens
        .get(usize::from(raw))
        .copied()
        .ok_or_else(|| Error::Parse(format!("dpmac {field} {raw} outside the enum")))
}

/// A per-family actuation plug: the family a create recipe makes and the dprc verb
/// that makes it (mc-portal-backend design D4, D13).
trait FamilyActuator {
    /// The family the recipe makes.
    type Family: dpaa2_hal::Family;
    /// The family as a dprc verb names it.
    const OBJECT: ObjectType;
    /// The dprc verb that creates one object and reads back its id.
    type Create: Verb<Family = Dprc, Readback = u32>;
}

/// The create recipe on an open `dprc` session: create, then stamp the label before
/// any read-back window can show the object unlabelled (ADR-0010 §4).
fn create_labelled<P: FamilyActuator, C: NamedCarrier>(
    dprc: &mut Handle<Dprc>,
    carrier: &mut C,
    caps: HeldCapabilities,
    create: P::Create,
    label: Label,
) -> Result<u32, PortalError> {
    let id = send(dprc, carrier, caps, create)?;
    send(dprc, carrier, caps, SetObjLabel(P::OBJECT, id, label))?;
    Ok(id)
}

/// The dpni plug.
enum DpniActuator {}

impl FamilyActuator for DpniActuator {
    type Family = Dpni;
    const OBJECT: ObjectType = ObjectType::Dpni;
    type Create = CreateDpni;
}

impl DpniActuator {
    /// restool's message when the `NO_MAC_FILTER` guard refuses
    /// (`restool/dpni_commands.c`:2039).
    const NO_MAC_FILTER: &'static str =
        "Cannot set MAC address when DPNI_OPT_NO_MAC_FILTER is set!";

    /// The create operands for `cfg`, with `queues` standing in for an unsized block.
    /// The hal create carries no `mac_filter_entries`, `dist_key_size`, or `num_opr`
    /// operand, so a block setting one is not carried rather than silently dropped.
    fn create(cfg: &DpniCfg, queues: u8) -> Result<CreateDpni, Error> {
        if cfg.mac_filter_entries.get() != 0 {
            return Err(not_carried("create_dpni with mac_filter_entries"));
        }
        if cfg.dist_key_size.get() != 0 {
            return Err(not_carried("create_dpni with dist_key_size"));
        }
        if cfg.num_opr.get() != 0 {
            return Err(not_carried("create_dpni with num_opr"));
        }
        let narrow = |value: u16, field: &str| {
            u8::try_from(value)
                .map_err(|_| Error::Config(format!("dpni {field} {value} exceeds one byte")))
        };
        let num_queues = match cfg.num_queues.get() {
            0 => queues,
            sized => narrow(sized, "num_queues")?,
        };
        Ok(CreateDpni(DpniCreate {
            options: dpni_options_mask(&cfg.options),
            num_queues,
            num_tcs: narrow(cfg.num_tcs.get(), "num_tcs")?,
            num_ceetm_ch: narrow(cfg.num_ceetm_ch.get(), "num_ceetm_ch")?,
            vlan_filter_entries: narrow(cfg.vlan_filter_entries.get(), "vlan_filter_entries")?,
            qos_entries: narrow(cfg.qos_entries.get(), "qos_entries")?,
            fs_entries: cfg.fs_entries.get(),
            num_cgs: narrow(cfg.num_cgs.get(), "num_cgs")?,
        }))
    }

    /// restool reads the attributes before a MAC update and refuses it under
    /// `DPNI_OPT_NO_MAC_FILTER`, sending no `SET_PRIM_MAC`
    /// (`restool/dpni_commands.c`:2031-2041). restool still exits 0 there; the refusal
    /// here is typed instead, because the MAC is not set.
    fn no_mac_filter_guard(attributes: DpniAttributes) -> Result<(), PortalError> {
        if attributes.options & dpni_opt_bit(DpniOpt::NoMacFilter) != 0 {
            return Err(PortalError::Guard(Self::NO_MAC_FILTER));
        }
        Ok(())
    }

    /// restool refuses to destroy a dpni bound to a driver (`restool/dpni_commands.c`:1955,
    /// `in_use` at `restool/restool.c`:587-615).
    fn in_use_guard(bus: &FslMcSysfs, dpni: DpniId) -> Result<(), Error> {
        let name = dpni.to_string();
        match bus.device_driver(&name)? {
            Some(driver) => Err(Error::RestoolGuard {
                detail: format!(
                    "{name} cannot be destroyed because it is bound to driver {driver}"
                ),
            }),
            None => Ok(()),
        }
    }
}

/// A carrier that resends a frame the portal refused as busy, within the bounds the
/// restool shim uses (mc-portal-backend design D9, bead dpaa2-controlplane-f59). EBUSY
/// means the MC did not run the command, whether the kernel portal or the MC's own
/// `CMD_STATUS_BUSY` raised it (docs/findings/mc-response-surface.md §4.4), so the
/// resend cannot double-create. A timeout is never resent: the command may have run.
struct Retrying<C: Carrier> {
    inner: C,
    backoff: Duration,
}

impl<C: Carrier> Retrying<C> {
    fn new(inner: C) -> Self {
        Self {
            inner,
            backoff: PORTAL_OPEN_BACKOFF,
        }
    }
}

impl<C: Carrier> Carrier for Retrying<C> {
    fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        let mut attempt = 1;
        loop {
            match self.inner.carry(frame) {
                Err(TransportRefusal::Busy) if attempt < PORTAL_OPEN_ATTEMPTS => {
                    std::thread::sleep(self.backoff);
                    attempt += 1;
                }
                outcome => return outcome,
            }
        }
    }
}

impl<C: Carrier> NamedCarrier for Retrying<C> {}

/// Records every answered pair under the names the send seam noted (ADR-0027).
/// It sits above [`Retrying`], so a resent busy attempt never forms a pair
/// (docs/findings/mc-response-surface.md §4.4).
struct Teed<C: Carrier> {
    inner: C,
    family: &'static str,
    verb: &'static str,
    log: CaptureLog,
}

impl<C: Carrier> Teed<C> {
    fn new(inner: C) -> Self {
        Self {
            inner,
            family: "",
            verb: "",
            log: CaptureLog::new(),
        }
    }
}

impl<C: Carrier> Carrier for Teed<C> {
    fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        let response = self.inner.carry(frame)?;
        self.log
            .append(frame.bytes(), response.bytes(), self.family, self.verb);
        Ok(response)
    }
}

impl<C: Carrier> NamedCarrier for Teed<C> {
    fn note(&mut self, family: &'static str, verb: &'static str) {
        (self.family, self.verb) = (family, verb);
    }
}

/// The MC backend over one portal carrier, sending frames instead of spawning restool.
pub struct PortalMc<C: Carrier> {
    carrier: RefCell<Teed<Retrying<C>>>,
    caps: HeldCapabilities,
    root: u32,
    bus: FslMcSysfs,
    queues: u8,
}

impl<C: Carrier> PortalMc<C> {
    /// A backend over `carrier` rooted at dprc `root`, holding `caps`, reading driver
    /// binding from `bus`. An unsized dpni create takes one queue per core.
    pub fn new(carrier: C, caps: HeldCapabilities, root: u32, bus: FslMcSysfs) -> Self {
        Self {
            carrier: RefCell::new(Teed::new(Retrying::new(carrier))),
            caps,
            root,
            bus,
            queues: u8::try_from(default_cores()).unwrap_or(u8::MAX),
        }
    }

    /// Overrides the unsized-create queue count.
    #[must_use]
    pub fn with_queues(mut self, queues: u8) -> Self {
        self.queues = queues;
        self
    }

    /// Borrows the carrier, for tests that inspect what was sent.
    ///
    /// # Panics
    /// Panics when a method holds the carrier, which no caller outside a method can see.
    pub fn carrier(&self) -> Ref<'_, C> {
        Ref::map(self.carrier.borrow(), |teed| &teed.inner.inner)
    }

    /// Open the dprc session of `container`, run `body`, and close it. Captures left
    /// by earlier traffic are discarded first, so a drain after it holds this session
    /// alone (ADR-0027).
    fn actuate<T>(
        &self,
        container: u32,
        body: impl FnOnce(&mut Handle<Dprc>, &mut Teed<Retrying<C>>) -> Result<T, PortalError>,
    ) -> Result<T, Error> {
        let mut carrier = self.carrier.borrow_mut();
        carrier.log.drain();
        session::<Dprc, _, _>(&mut *carrier, self.caps, container, body).map_err(api_error)
    }

    /// The container listing object `id` of family `F`, from one rows-only walk.
    fn parent_of<F: dpaa2_hal::Family>(&self, id: u32) -> Result<Option<u32>, Error> {
        let containers: Vec<ContainerCensus> = walk(
            &mut *self.carrier.borrow_mut(),
            self.caps,
            self.root,
            |_, _, _| Ok(()),
        )
        .map_err(api_error)?;
        Ok(parent_in::<F>(&containers, id))
    }
}

impl<C: Carrier> CaptureSource for PortalMc<C> {
    fn drain_captures(&self) -> Vec<Capture> {
        self.carrier.borrow_mut().log.drain()
    }
}

/// No wire primitive rides the portal yet; the skeleton over the hal's typed verbs lands
/// in its own round (mc-portal-backend design D16). Restool create flags are refused by
/// name even then: the portal never parses them (bead dpaa2-controlplane-lah.22.3).
impl<C: Carrier> WireControl for PortalMc<C> {
    fn actuate(&self, step: &Primitive) -> Actuated {
        let method = match step {
            Primitive::CreateContainer { flags: Some(_), .. }
            | Primitive::Create { flags: Some(_), .. } => "create with restool create flags",
            Primitive::CreateContainer { .. } => "wire create container",
            Primitive::Create { .. } => "wire create",
            Primitive::SetMac { .. } => "wire set mac",
            Primitive::Assign { .. } => "wire assign",
            Primitive::Unassign { .. } => "wire unassign",
            Primitive::SetPlugged { .. } => "wire set plugged",
            Primitive::Connect { .. } => "wire connect",
            Primitive::Disconnect { .. } => "wire disconnect",
            Primitive::Rescan => "wire rescan",
            Primitive::SetLocked { .. } => "wire set locked",
            Primitive::Destroy { .. } => "wire destroy",
        };
        Actuated {
            outcome: Ok(Err(not_carried(method))),
            evidence: Vec::new(),
        }
    }
}

impl<C: Carrier> McControl for PortalMc<C> {
    fn observe(&self) -> Result<ObservedTopology, Error> {
        let census = portal::observe(&mut *self.carrier.borrow_mut(), self.caps, self.root)
            .map_err(api_error)?;
        // The root container's rows only, as `dprc show <root>` lists them.
        let rows = census
            .containers
            .first()
            .map_or(&[][..], |root| &root.objects[..]);
        let dpnis = rows
            .iter()
            .filter(|row| names::<Dpni>(&row.obj_type))
            .map(|row| ObservedDpni {
                id: DpniId::new(row.id),
                label: label_of(&row.label),
                connected_to: census
                    .dpmacs
                    .iter()
                    .find(|dpmac| {
                        dpmac.links.iter().any(|link| {
                            link.state != -1
                                && link.ep2_id == row.id
                                && names::<Dpni>(&link.ep2_type)
                        })
                    })
                    .map(|dpmac| DpmacId::new(dpmac.id)),
                // The dpni detail reads land with the dpni observer plug.
                mac: None,
                netdev: None,
                attributes: BTreeMap::new(),
                cfg_observation: None,
            })
            .collect();
        let dpmacs = census
            .dpmacs
            .iter()
            .filter(|dpmac| {
                rows.iter()
                    .any(|row| row.id == dpmac.id && names::<dpaa2_hal::Dpmac>(&row.obj_type))
            })
            .map(|dpmac| {
                let raw = dpmac.detail.attributes.link_type;
                let link_type = dpmac_link_type(token(&LINK_TYPE_TOKENS, raw, "link type")?)
                    .ok_or_else(|| Error::Parse(format!("dpmac link type {raw}")))?
                    .topo;
                Ok(ObservedDpmac {
                    id: DpmacId::new(dpmac.id),
                    link_type,
                    mac: Some(MacAddr::new(dpmac.detail.mac)),
                })
            })
            .collect::<Result<_, Error>>()?;
        Ok(ObservedTopology { dpnis, dpmacs })
    }

    fn read_inventory(&self) -> Result<Inventory, Error> {
        Err(not_carried("read_inventory"))
    }

    fn observe_dpmac(&self, dpmac: DpmacId) -> Result<DpmacObservation, Error> {
        let observed = portal::observe_dpmac(
            &mut *self.carrier.borrow_mut(),
            self.caps,
            dpmac.into_inner(),
            &COUNTERS_1039,
        )
        .map_err(api_error)?;
        let attributes = observed.attributes;
        let link_token = token(&LINK_TYPE_TOKENS, attributes.link_type, "link type")?;
        let link_type = dpmac_link_type(link_token)
            .and_then(|entry| entry.observed)
            .ok_or_else(|| {
                Error::Parse(format!(
                    "dpmac {dpmac}: link type `{link_token}` outside the typed vocabulary"
                ))
            })?;
        let rows: Vec<(String, u64)> = DPMAC_COUNTERS_1039
            .iter()
            .zip(&observed.counters)
            .map(|(name, &(_, value))| ((*name).to_owned(), value))
            .collect();
        Ok(DpmacObservation {
            eth_if: map_dpmac_eth_if(token(&ETH_IF_TOKENS, attributes.eth_if, "eth_if")?),
            link_type,
            mac: MacAddr::new(observed.mac),
            max_rate: attributes.max_rate,
            counters: classify_dpmac_counters(&rows),
        })
    }

    fn observe_dpseci(
        &self,
        _container: DprcId,
        _dpseci: ObjectRef,
    ) -> Result<DpseciDetail, Error> {
        Err(not_carried("observe_dpseci"))
    }

    fn create_dpni(&self, label: &ConstructName, cfg: &DpniCfg) -> Result<DpniId, Error> {
        // Both refusals land before any frame, so a bad block leaves no orphan.
        let label = Label::try_from(label.as_str())
            .map_err(|refusal| Error::Config(format!("label `{label}`: {refusal}")))?;
        let create = DpniActuator::create(cfg, self.queues)?;
        // The dpni plugs in `connect`, after any `set_mac`, as the restool backend orders it.
        let caps = self.caps;
        self.actuate(self.root, |dprc, carrier| {
            create_labelled::<DpniActuator, _>(dprc, carrier, caps, create, label)
        })
        .map(DpniId::new)
    }

    fn create_dpni_in(
        &self,
        _container: DprcId,
        _cfg: &DpniCfg,
        _label: &ConstructName,
    ) -> Result<DpniId, Error> {
        Err(not_carried("create_dpni_in"))
    }

    fn connect(&self, dpni: DpniId, dpmac: DpmacId) -> Result<(), Error> {
        // Plug, then connect, in the root as the restool backend does: `dprc assign
        // <root> --object=dpni.N --plugged=1` rides the parent's token with the same
        // container as target (`restool/dprc_commands.c`:1432-1438).
        let (caps, root) = (self.caps, self.root);
        self.actuate(root, |dprc, carrier| {
            send(
                dprc,
                carrier,
                caps,
                Assign(root, ObjectType::Dpni, dpni.into_inner(), true),
            )?;
            let end = |object, id| Endpoint {
                object,
                id,
                interface: 0,
            };
            send(
                dprc,
                carrier,
                caps,
                Connect(
                    end(ObjectType::Dpni, dpni.into_inner()),
                    end(ObjectType::Dpmac, dpmac.into_inner()),
                ),
            )
        })
    }

    fn dprc_connect(
        &self,
        _ancestor: DprcId,
        _dpni: DpniId,
        _peer: ObjectRef,
    ) -> Result<(), Error> {
        Err(not_carried("dprc_connect"))
    }

    fn dprc_get_connection(&self, _dpni: DpniId) -> Result<Option<ObjectRef>, Error> {
        Err(not_carried("dprc_get_connection"))
    }

    fn dpni_get_link_state(&self, _dpni: DpniId) -> Result<LinkState, Error> {
        Err(not_carried("dpni_get_link_state"))
    }

    fn set_mac(&self, dpni: DpniId, mac: MacAddr) -> Result<(), Error> {
        let caps = self.caps;
        session::<Dpni, _, _>(
            &mut *self.carrier.borrow_mut(),
            caps,
            dpni.into_inner(),
            |handle, carrier| {
                let attributes = send(handle, carrier, caps, GetAttributes)?;
                DpniActuator::no_mac_filter_guard(attributes)?;
                send(handle, carrier, caps, SetPrimaryMac(mac.octets()))
            },
        )
        .map_err(api_error)
    }

    fn set_label(&self, _dpni: DpniId, _label: &ConstructName) -> Result<(), Error> {
        Err(not_carried("set_label"))
    }

    fn dprc_disconnect(&self, _ancestor: DprcId, _dpni: DpniId) -> Result<(), Error> {
        Err(not_carried("dprc_disconnect"))
    }

    fn destroy(&self, dpni: DpniId) -> Result<(), Error> {
        // restool's order: the driver guard, the existence check, then the parent
        // (`restool/dpni_commands.c`:1955-1975, `get_parent_dprc_id` at :1894).
        DpniActuator::in_use_guard(&self.bus, dpni)?;
        let Some(parent) = self.parent_of::<Dpni>(dpni.into_inner())? else {
            // `find_obj` (`restool/restool.c`:473).
            return Err(Error::RestoolGuard {
                detail: format!("{dpni} does not exist"),
            });
        };
        let caps = self.caps;
        self.actuate(parent, |dprc, carrier| {
            send(dprc, carrier, caps, DestroyDpni(dpni.into_inner()))
        })
    }

    fn observe_containers(&self) -> Result<BTreeMap<DprcId, ObservedContainer>, Error> {
        Err(not_carried("observe_containers"))
    }

    fn observe_container(&self, _id: DprcId) -> Result<Option<ObservedContainer>, Error> {
        Err(not_carried("observe_container"))
    }

    fn dprc_create(
        &self,
        _parent: DprcId,
        _options: dprc::Options,
        _label: &ConstructName,
    ) -> Result<DprcId, Error> {
        Err(not_carried("dprc_create"))
    }

    fn dprc_destroy(&self, _container: DprcId) -> Result<(), Error> {
        Err(not_carried("dprc_destroy"))
    }

    fn dprc_assign(
        &self,
        _container: DprcId,
        _object: ObjectRef,
        _child: Option<DprcId>,
        _plugged: Option<bool>,
    ) -> Result<(), Error> {
        Err(not_carried("dprc_assign"))
    }

    fn dprc_unassign(
        &self,
        _parent: DprcId,
        _child: DprcId,
        _object: ObjectRef,
    ) -> Result<(), Error> {
        Err(not_carried("dprc_unassign"))
    }

    fn dprc_set_label(&self, _container: DprcId, _label: &ConstructName) -> Result<(), Error> {
        Err(not_carried("dprc_set_label"))
    }

    fn dprc_set_locked(&self, _child: DprcId, _locked: bool) -> Result<(), Error> {
        Err(not_carried("dprc_set_locked"))
    }

    fn dpbp_create(
        &self,
        _container: Option<DprcId>,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("dpbp_create"))
    }

    fn dpmcp_create(
        &self,
        _container: Option<DprcId>,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("dpmcp_create"))
    }

    fn dpcon_create(
        &self,
        _container: Option<DprcId>,
        _priorities: Priorities,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("dpcon_create"))
    }

    fn dpio_create(
        &self,
        _container: Option<DprcId>,
        _cfg: DpioCfg,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("dpio_create"))
    }

    fn pool_destroy(&self, _object: &ObjectRef) -> Result<(), Error> {
        Err(not_carried("pool_destroy"))
    }

    fn create_dpseci_in(
        &self,
        _container: Option<DprcId>,
        _cfg: &DpseciCfg,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("create_dpseci_in"))
    }

    fn destroy_dpseci(&self, _container: Option<DprcId>, _dpseci: &ObjectRef) -> Result<(), Error> {
        Err(not_carried("destroy_dpseci"))
    }

    fn observe_dpsw(&self, _container: DprcId, _dpsw: ObjectRef) -> Result<DpswDetail, Error> {
        Err(not_carried("observe_dpsw"))
    }

    fn create_dpsw_in(
        &self,
        _container: Option<DprcId>,
        _cfg: &DpswCfg,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("create_dpsw_in"))
    }

    fn destroy_dpsw(&self, _container: Option<DprcId>, _dpsw: &ObjectRef) -> Result<(), Error> {
        Err(not_carried("destroy_dpsw"))
    }

    fn create_dpdmux_in(
        &self,
        _container: Option<DprcId>,
        _cfg: &DpdmuxCfg,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("create_dpdmux_in"))
    }

    fn destroy_dpdmux(&self, _container: Option<DprcId>, _dpdmux: &ObjectRef) -> Result<(), Error> {
        Err(not_carried("destroy_dpdmux"))
    }

    fn observe_dpdmux(
        &self,
        _container: DprcId,
        _dpdmux: ObjectRef,
    ) -> Result<DpdmuxDetail, Error> {
        Err(not_carried("observe_dpdmux"))
    }

    fn connect_switch_port(
        &self,
        _ancestor: DprcId,
        _dpsw: ObjectRef,
        _ifx: u32,
        _peer: ObjectRef,
    ) -> Result<(), Error> {
        Err(not_carried("connect_switch_port"))
    }

    fn connect_demux_port(
        &self,
        _ancestor: DprcId,
        _dpdmux: ObjectRef,
        _ifx: u32,
        _peer: ObjectRef,
    ) -> Result<(), Error> {
        Err(not_carried("connect_demux_port"))
    }

    fn observe_pool(
        &self,
        _container: Option<DprcId>,
        _family: Family,
    ) -> Result<Vec<ObservedPoolObject>, Error> {
        Err(not_carried("observe_pool"))
    }
}

/// A NUL-padded label field as a construct name; an empty field is no label.
fn label_of(field: &[u8; 16]) -> Option<ConstructName> {
    let text = field.split(|&byte| byte == 0).next().unwrap_or_default();
    (!text.is_empty()).then(|| ConstructName::from(String::from_utf8_lossy(text).as_ref()))
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use dpaa2_hal::Capabilities;

    use super::*;

    const HELD: HeldCapabilities = HeldCapabilities {
        effective: Capabilities::NET_ADMIN,
    };

    /// A carrier that answers from a script of refusals, then with empty status-only frames.
    struct FakeMc {
        refusals: VecDeque<TransportRefusal>,
        carries: usize,
    }

    impl FakeMc {
        fn new(refusals: impl IntoIterator<Item = TransportRefusal>) -> Self {
            Self {
                refusals: refusals.into_iter().collect(),
                carries: 0,
            }
        }
    }

    impl Carrier for FakeMc {
        fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
            self.carries += 1;
            self.refusals
                .pop_front()
                .map_or_else(|| Ok(ResponseFrame::new(0, 0)), Err)
        }
    }

    /// A retrying carrier over `refusals` that does not pause between attempts.
    fn retrying(refusals: impl IntoIterator<Item = TransportRefusal>) -> Retrying<FakeMc> {
        Retrying {
            inner: FakeMc::new(refusals),
            backoff: Duration::ZERO,
        }
    }

    /// Opens and closes one dprc session over `carrier`.
    fn open_close(carrier: &mut Retrying<FakeMc>) -> Result<(), PortalError> {
        session::<Dprc, _, _>(carrier, HELD, 1, |_, _| Ok(()))
    }

    // A busy window that clears in time resends the open, then closes.
    #[test]
    fn busy_twice_then_answered_carries_three_opens() {
        let mut carrier = retrying([TransportRefusal::Busy, TransportRefusal::Busy]);
        assert!(open_close(&mut carrier).is_ok());
        assert_eq!(carrier.inner.carries, 3 + 1);
    }

    // A busy window that never clears surfaces restool's typed give-up.
    #[test]
    fn busy_window_exhaustion_is_portal_busy() {
        let mut backend = PortalMc::new(
            FakeMc::new((0..PORTAL_OPEN_ATTEMPTS).map(|_| TransportRefusal::Busy)),
            HELD,
            1,
            FslMcSysfs::new("dprc.1"),
        );
        backend.carrier.get_mut().inner.backoff = Duration::ZERO;
        let err = backend.observe().expect_err("the busy window never clears");
        assert!(
            matches!(err, Error::PortalBusy { attempts, .. } if attempts == PORTAL_OPEN_ATTEMPTS),
            "{err:?}"
        );
        assert_eq!(backend.carrier().carries, PORTAL_OPEN_ATTEMPTS as usize);
    }

    // The busy refusal maps to the restool-equivalent typed refusal.
    #[test]
    fn busy_refusal_maps_to_portal_busy() {
        let err = api_error(PortalError::Refused(Refusal::Transport(Transport::Busy)));
        assert!(
            matches!(err, Error::PortalBusy { attempts, .. } if attempts == PORTAL_OPEN_ATTEMPTS),
            "{err:?}"
        );
    }

    // An allowlist refusal is decided, so it is never resent.
    #[test]
    fn allowlist_denial_is_not_retried() {
        let mut carrier = retrying([TransportRefusal::WhitelistDenied]);
        assert!(open_close(&mut carrier).is_err());
        assert_eq!(carrier.inner.carries, 1);
    }

    // A busy open resent below the tee forms one pair, so the session's captures
    // name each verb once (ADR-0027, docs/findings/mc-response-surface.md §4.4).
    #[test]
    fn a_busy_retried_open_forms_exactly_one_pair() {
        let mut backend = PortalMc::new(
            FakeMc::new([TransportRefusal::Busy, TransportRefusal::Busy]),
            HELD,
            1,
            FslMcSysfs::new("dprc.1"),
        )
        .with_queues(1);
        backend.carrier.get_mut().inner.backoff = Duration::ZERO;
        backend
            .create_dpni(&ConstructName::from("wan0"), &DpniCfg::defaults())
            .expect("the busy window clears");
        let captures = backend.drain_captures();
        let named: Vec<_> = captures.iter().map(|c| (c.family, c.verb, c.seq)).collect();
        assert_eq!(
            named,
            [
                ("dprc", "open", 0),
                ("dpni", "create", 1),
                ("dprc", "set_obj_label", 2),
                ("dprc", "close", 3),
            ]
        );
        assert_eq!(backend.carrier().carries, 2 + 4);
        assert_eq!(backend.drain_captures(), []);
    }

    // A timed-out command may have run, so it is never resent.
    #[test]
    fn timeout_is_not_retried() {
        let mut carrier = retrying([TransportRefusal::TimedOut]);
        assert!(open_close(&mut carrier).is_err());
        assert_eq!(carrier.inner.carries, 1);
    }

    // A portal-forced create naming raw restool flags is refused typed, the limitation
    // named, and nothing reaches the carrier (mc-portal-backend design D16).
    #[test]
    fn restool_create_flags_refuse_by_name_on_the_portal() {
        let backend = PortalMc::new(FakeMc::new([]), HELD, 1, FslMcSysfs::new("dprc.1"));
        let a = WireControl::actuate(
            &backend,
            &Primitive::Create {
                family: Family::Dpio,
                container: DprcId::ROOT,
                flags: Some(dpaa2_api::contract::RestoolCreateFlags::new(vec![
                    "--channel-mode=DPIO_NO_CHANNEL".to_owned(),
                ])),
            },
        );
        assert!(
            matches!(
                a.outcome,
                Ok(Err(Error::NotCarried {
                    method: "create with restool create flags"
                }))
            ),
            "{:?}",
            a.outcome
        );
        assert_eq!(backend.carrier().carries, 0);
    }
}
