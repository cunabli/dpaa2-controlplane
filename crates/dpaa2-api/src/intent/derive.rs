//! The pure derivation `derive(intent, inventory) -> CompiledPlan` (design
//! D3/D4/D6; ADR-0013 §4).
//!
//! Transcribed from `models/intent/derive.qnt`: intent plus the observed hardware
//! offer become the complete object plan — every object keyed by
//! `(tenant, family, ordinal)`, every derived count carrying its rule, its source
//! construct, and its evidence anchor as a provenance DAG. The numbers live in the
//! ADRs, the family modules, and `companions.qnt`; they are read here by reference,
//! never restated.
//!
//! The plan is built *through* the witness constructors of [`crate::intent::compiled`]
//! ([`Tenant::companion`], [`Tenant::dpni`], [`Tenant::dpseci`], [`Port::terminate`],
//! [`Link::wire`], [`Fabric::dpsw`], [`Fabric::edge`], [`Fabric::wire`]), so the D6 (ADR-0004)
//! relationship locks hold on the compile path exactly as on a hand-built plan: a
//! companion is drawn only through a tenant, a link end is a dpni never a dpmac, and
//! a non-kernel tenant's object can never land in the root dprc.
//!
//! This module assumes an intent the refusals of [`crate::intent::refuse`] have not rejected
//! (the total function's other half): a claimed dpmac is anchored and single-claimant, a
//! hardware fabric is kernel-forwarded, a rate class is seeded. The derivation of a
//! refused intent is *defined* (total, never a panic), not wrong — `refusals` runs
//! `derive` for its feasibility count on any intent.

use std::collections::{BTreeMap, BTreeSet};

use crate::core::family::Family;
use crate::core::inventory::Inventory;
use crate::core::types::{ConstructName, TenantName};
use crate::families::dpdmux::{self, DpdmuxCfg, Method, SteeringOwner};
use crate::families::dpni::{
    DpniCfg, DpniOpt, InterfaceConstruct, NumCgs, NumQueues, Profile, ProfileOutcome,
    derive_profile,
};
use crate::families::dpseci::{DpseciCfg, DpseciOpt, OptionMask};
use crate::intent::compiled::{
    AttachPoint, BindingRegime, CompiledPlan, Container, Measurement, ObjectKey, PlannedObject,
    ProvenanceKey, ProvenanceNode,
};
use crate::intent::{
    Crypto, Dataplane, Fabric, Intent, KERNEL, Link, Member, Port, SharedUplink, Switching, Tenant,
    kernel_tenant,
};

// ---- knobs the gate resolved (design open questions) ----

/// Open question 2 (design.md): whether the kernel's dpio budget is the online-CPU
/// count (ADR-0012) or `max_cores`. The gate picks online CPUs, so this is `false`
/// (`derive.qnt` `KERNEL_BUDGET_IS_DPIO_COUNT`).
const KERNEL_BUDGET_IS_DPIO_COUNT: bool = false;

// The per-family census draws a kernel consumer adds beyond its base companion draw
// (`models/families/dpsw_lifecycle.qnt`, `models/families/dpseci_lifecycle.qnt`; ADR-0012 §3): each dpsw
// draws a dpbp for its control interface and a dpmcp; each dpseci draws a dpmcp.
const DPSW_DRAW_DPBP: i64 = 1;
const DPSW_DRAW_DPMCP: i64 = 1;
const DPSECI_DRAW_DPBP: i64 = 0;
const DPSECI_DRAW_DPMCP: i64 = 1;
// A kernel-steered dpdmux draws one dpmcp (`models/families/dpdmux.qnt` census row).
const DPDMUX_DRAW_DPMCP: i64 = 1;

/// The 16-bit `max_fdb_entries` ceiling (`dpsw.md` `--max-fdb-entries` 0..65535;
/// `derive.qnt` `MAX_FDB_ENTRIES`): a derived `mac_table_size` × `num_ifs` product
/// past it is unbuildable, refused by [`crate::intent::refuse`] `MacTableOverflow`.
pub(crate) const MAX_FDB_ENTRIES: u32 = 65535;

/// The `max_fdbs` field envelope (`dpsw.md` `--max-fdbs`: a u8-shaped field,
/// 0..=255; `derive.qnt` `MAX_FDBS`): one FDB per interface (`max_fdbs == num_ifs`),
/// so a member count past this drives `max_fdbs` out of its field and the switch is
/// unbuildable, refused by [`crate::intent::refuse`] `FabricMemberOverflow`
/// (dpsw-hardening design D2).
pub(crate) const MAX_FDBS: u32 = 255;

/// Workers a single port of the given rate class draws (design D3 (ADR-0002); `derive.qnt`
/// `WORKER_TABLE`/`workersPerPort`): 10G ⇒ 2 (the seed, decomposed from the verified
/// `T = 5 = 1 + 2·2` configuration), 25G ⇒ 5 (declared linear-in-rate, unmeasured,
/// signed off at gate close). A rate class absent here has no worker count, so its
/// tenant's `T` is undefined ([`thread_count`] returns `None`) and [`crate::intent::refuse`]
/// refuses it `UnknownRateClass`.
#[must_use]
pub(crate) fn workers_per_port(rate: i64) -> Option<i64> {
    match rate {
        10_000 => Some(2),
        25_000 => Some(5),
        _ => None,
    }
}

/// `T = 1 main + Σ workers(rate)` over the ports the tenant terminates (design D3 (ADR-0002), the
/// explicit formula; `derive.qnt` `threadCount`). A portless tenant is main-only ⇒
/// `Some(1)`; a port whose rate class has no worker row poisons the whole sum ⇒
/// `None`, which `refuse.qnt` turns into `UnknownRateClass`.
#[must_use]
pub(crate) fn thread_count(ports: &[&Port]) -> Option<i64> {
    let mut t = 1;
    for p in ports {
        t += workers_per_port(p.rate)?;
    }
    Some(t)
}

fn imin(a: i64, b: i64) -> i64 {
    a.min(b)
}

/// Narrows a derived i64 count to the u32 an ordinal/queue field carries; a negative
/// count (only reachable on a refused intent's undefined derivation) reads as 0.
fn u(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(0)
}

/// A priced tenant's dpni create block, derived purely from its consumer
/// (dpni-typestate design D3; `derive.qnt` `dpniCfg`): the profile follows the
/// [`Dataplane`], the sizing's `num_queues` overlays the profile block, and
/// `num_cgs = num_queues + 8` under `CUSTOM_CG` (the deployed heuristic, baseline
/// dpni.md "Intent mapping"); every other field stays the profile's. `UserspaceEvent`
/// never reaches here (compile refuses it, [`crate::intent::refuse`]), so the `Unpriced`
/// arm is total-but-undefined on refused intents and falls back to the kernel block —
/// the same "undefined on refused intents" idiom as the negative-count [`u`].
pub(crate) fn dpni_cfg(dp: Dataplane, num_queues: u32) -> DpniCfg {
    match derive_profile(dp, InterfaceConstruct::PhysicalPort) {
        ProfileOutcome::Derived(p) => {
            let mut cfg = p.cfg();
            // Off-envelope is now fenced by QueueEnvelopeExceeded (refuse.qnt rule 7; bead guu.4a), so it is only a refused intent's undefined derivation ⇒ MC default.
            cfg.num_queues = u16::try_from(num_queues)
                .ok()
                .and_then(|v| NumQueues::new(v).ok())
                .unwrap_or(NumQueues::DEFAULT);
            if p.mask().contains(DpniOpt::CustomCg) {
                cfg.num_cgs = u16::try_from(num_queues.saturating_add(8))
                    .ok()
                    .and_then(|v| NumCgs::new(v).ok())
                    .unwrap_or(NumCgs::DEFAULT);
            }
            cfg
        }
        ProfileOutcome::Unpriced => Profile::Kernel.cfg(),
    }
}

/// A crypto block's dpseci create block, derived purely from its own `flows`
/// (dpseci-typestate design D3/D4; `derive.qnt` `dpseciCfg`). Priorities are the uniform
/// deployed constant `[2; num_queues]` — the verified deployed profile, with no intent
/// knob, because the kernel-vs-2 priority semantics are baseline unknown #4. Options carry
/// `DPSECI_OPT_HAS_CG` only (ADR-0013): deriving `HAS_OPR`/`OPR_SHARED` would bake in bits
/// whose cost is invisible (baseline unknown #6), so exactly one bit is set.
///
/// A block's `flows` is refused outside `1..=DPSECI_MAX_QUEUE_NUM` before derivation runs
/// ([`crate::intent::refuse`], `CryptoFlowsOverDevice`), so a post-refusal count is
/// in-envelope and the all-2 priorities match it by construction — [`DpseciCfg::new`]
/// cannot refuse. The count is clamped into `1..=MAX_QUEUE_NUM` so the derivation stays
/// total on a refused intent's undefined input (the same "undefined on refused intents"
/// idiom as the negative-count [`u`]), and the in-envelope block is then `expect`-ed with
/// that invariant named.
pub(crate) fn dpseci_cfg(num_queues: u32) -> DpseciCfg {
    let queues = usize::try_from(num_queues)
        .unwrap_or(DpseciCfg::MAX_QUEUE_NUM)
        .clamp(1, DpseciCfg::MAX_QUEUE_NUM);
    DpseciCfg::new(
        OptionMask::empty().with_flag(DpseciOpt::HasCg),
        queues,
        vec![2u8; queues],
    )
    .expect(
        "a post-refusal flows count clamped into 1..=16 with matching all-2 priorities is \
         in-envelope by construction (intent::refuse CryptoFlowsOverDevice; \
         dpseci-typestate design D3)",
    )
}

/// Who steers a shared uplink's demux, read off the steering tenant's dataplane
/// (design D5 (dpdmux-typestate); `derive.qnt` `steeringOwnerOf`): the kernel's evb
/// driver or the DPDK flow API. Restool is never an owner, so DPDMUX-I2 holds by
/// construction. `UserspaceEvent` is refused before derivation (`UnpricedDataplane`),
/// so its `DpdkFlow` arm is total-but-undefined, the [`dpni_cfg`] `Unpriced` idiom.
pub(crate) fn steering_owner_of(dp: Dataplane) -> SteeringOwner {
    match dp {
        Dataplane::KernelNetlink => SteeringOwner::KernelEvb,
        Dataplane::UserspacePoll | Dataplane::UserspaceEvent => SteeringOwner::DpdkFlow,
    }
}

/// The method an owner derives, from its DPDMUX-I1 matrix row (`derive.qnt`
/// `muxMethodOf`): kernel evb takes MAC, the method ls-addmux hardcodes (baseline
/// dpdmux.md "Option inventory"); DPDK flow takes CUSTOM, its row's only method.
pub(crate) fn mux_method_of(owner: SteeringOwner) -> Method {
    match owner {
        SteeringOwner::KernelEvb => Method::Mac,
        SteeringOwner::DpdkFlow => Method::Custom,
    }
}

/// A shared uplink's dpdmux create block (design D5 (dpdmux-typestate); `derive.qnt`
/// `dpdmuxCfg`): the family's own block with the owner's method and `num_ifs` = consumer
/// count. Default interface 0, the MC-default table sizes, and `custom_key_size` never
/// sent (DPDMUX-I6) all ride the family block unchanged, never restated here.
pub(crate) fn dpdmux_cfg(dp: Dataplane, num_ifs: u32) -> DpdmuxCfg {
    DpdmuxCfg {
        method: mux_method_of(steering_owner_of(dp)),
        num_ifs,
        ..dpdmux::KERNEL_CFG
    }
}

// ---- fabric member helpers (design D6; ADR-0004; DPAA2 UM §2.2.2 fig. 6) ----

#[must_use]
pub(crate) fn fabric_by_name<'a>(intent: &'a Intent, name: &ConstructName) -> Option<&'a Fabric> {
    intent.fabrics.iter().find(|f| &f.name == name)
}

#[must_use]
pub(crate) fn port_by_name<'a>(intent: &'a Intent, name: &ConstructName) -> Option<&'a Port> {
    intent.ports.iter().find(|p| &p.name == name)
}

fn member_is_port(m: &Member, pn: &ConstructName) -> bool {
    matches!(m, Member::Port(p) if p == pn)
}

fn member_is_fabric(m: &Member, fname: &ConstructName) -> bool {
    matches!(m, Member::Fabric(h) if h == fname)
}

/// The tenant a member resolves to: a tenant member, or a software fabric member's
/// forwarder (its bridging). Ports and hardware fabrics resolve to no tenant.
fn member_tenant(intent: &Intent, m: &Member) -> Option<TenantName> {
    match m {
        Member::Tenant(c) => Some(c.clone()),
        Member::Fabric(h) => match fabric_by_name(intent, h) {
            Some(f) if f.switching == Switching::Software => Some(f.forwarded_by.clone()),
            _ => None,
        },
        Member::Port(_) => None,
    }
}

/// A port is hardware-switched (yields no dpni and no port-edge; its dpmac is a dpsw
/// interface instead) iff some hardware fabric names it.
#[must_use]
pub(crate) fn is_hw_switched_port(intent: &Intent, port_name: &ConstructName) -> bool {
    intent.fabrics.iter().any(|f| {
        f.switching == Switching::Hardware && f.members.iter().any(|m| member_is_port(m, port_name))
    })
}

/// A port is a demux uplink (no dpni and no port-edge; its dpmac is dpdmux.if0
/// instead) iff some shared uplink names it (design D5 (dpdmux-typestate); `derive.qnt` `isMuxUplinkPort`).
#[must_use]
pub(crate) fn is_mux_uplink_port(intent: &Intent, port_name: &ConstructName) -> bool {
    intent.shared_uplinks.iter().any(|u| &u.uplink == port_name)
}

/// The tenant's terminated ports (owned, not switched into a hardware fabric, and not
/// a demux uplink), in
/// NAME order (ADR-0015 decision 5, task 3.3d; `derive.qnt` `terminatedPorts`): the
/// port's dpni ordinal is minted by name, never by `[port.<name>]` table order, so a
/// cosmetic reorder of the tables never re-keys a plan. Every other consumer of this list
/// (thread count, seeded rate classes, port edges, port-edge provenance keyed by port
/// name) is order-free, so the one visible effect of the sort is `portOrigins` — and
/// thus the dpni ordinal — following name order.
///
/// Rust sorts the real strings; `ConstructName`'s derived `Ord` is byte-wise on the
/// name, which agrees with the model's hand-ranked `NAME_RANK` list (`types.qnt`) —
/// this pairing is that rank list's lint (task 3.4).
#[must_use]
pub(crate) fn terminated_ports<'a>(intent: &'a Intent, name: &TenantName) -> Vec<&'a Port> {
    let mut ports: Vec<&Port> = intent
        .ports
        .iter()
        .filter(|p| {
            &p.tenant.resolved() == name
                && !is_hw_switched_port(intent, &p.name)
                && !is_mux_uplink_port(intent, &p.name)
        })
        .collect();
    ports.sort_by(|a, b| a.name.cmp(&b.name));
    ports
}

/// The distinct seeded rate classes a tenant's terminated ports span; a set larger
/// than one is a cross-class mix the worker formula prices but flags as unmeasured
/// (design D3; ADR-0002; `derive.qnt` `seededRateClasses`).
#[must_use]
pub(crate) fn seeded_rate_classes(intent: &Intent, name: &TenantName) -> BTreeSet<i64> {
    terminated_ports(intent, name)
        .iter()
        .filter(|p| workers_per_port(p.rate).is_some())
        .map(|p| p.rate)
        .collect()
}

/// Whether X is attached to hardware fabric `f` through `f`'s own members: a tenant
/// member X, or a software-fabric member owned by X.
fn owner_attached_via_members(intent: &Intent, f: &Fabric, x: &TenantName) -> bool {
    f.members.iter().any(|m| match m {
        Member::Tenant(c) => c == x,
        Member::Fabric(h) => matches!(
            fabric_by_name(intent, h),
            Some(g) if g.switching == Switching::Software && &g.forwarded_by == x
        ),
        Member::Port(_) => false,
    })
}

/// X attaches to hardware fabric `f` iff a member of `f` resolves to X, or a software
/// fabric X owns lists `f` as a member (a chain of switches).
fn attaches_to_hw_fabric(intent: &Intent, x: &TenantName, f: &Fabric) -> bool {
    let via_software_chain = intent.fabrics.iter().any(|g| {
        g.switching == Switching::Software
            && &g.forwarded_by == x
            && g.members.iter().any(|m| member_is_fabric(m, &f.name))
    });
    owner_attached_via_members(intent, f, x) || via_software_chain
}

/// The Hardware fabrics owned by `name`, in fabric-NAME order (ADR-0015 decision 5,
/// task 3.3d; `derive.qnt` `hwOwnedFabrics`): both the dpsw objects and
/// [`dpsw_ordinal_of`] fold this list positionally, so the dpsw ordinal is minted by
/// the fabric's name, not its `[fabric.<name>]` position. (Sorting by `ConstructName`'s
/// byte-wise `Ord` == sorting by name; see [`terminated_ports`] for the rank-list lint.)
fn hw_owned_fabrics<'a>(intent: &'a Intent, name: &TenantName) -> Vec<&'a Fabric> {
    let mut fabrics: Vec<&Fabric> = intent
        .fabrics
        .iter()
        .filter(|f| f.switching == Switching::Hardware && &f.forwarded_by == name)
        .collect();
    fabrics.sort_by(|a, b| a.name.cmp(&b.name));
    fabrics
}

/// The shared uplinks `name` steers, in shared-uplink-NAME order (ADR-0015 decision
/// 5; `derive.qnt` `steeredUplinks`): one dpdmux each, numbered by name like
/// [`hw_owned_fabrics`] numbers a dpsw.
fn steered_uplinks<'a>(intent: &'a Intent, name: &TenantName) -> Vec<&'a SharedUplink> {
    let mut uplinks: Vec<&SharedUplink> = intent
        .shared_uplinks
        .iter()
        .filter(|u| &u.steered_by == name)
        .collect();
    uplinks.sort_by(|a, b| a.name.cmp(&b.name));
    uplinks
}

fn crypto_blocks_of<'a>(intent: &'a Intent, name: &TenantName) -> Vec<&'a Crypto> {
    intent.crypto.iter().filter(|k| &k.tenant == name).collect()
}

// ---- dpni origins (design D6; ADR-0004; object-model.md §2; UM §2.2.2 fig. 6) ----

/// Each dpni source a tenant terminates, in the concatenation order that fixes its
/// ordinal (`derive.qnt` `Origin`/`originList`).
enum Origin {
    Port(Port),
    Link {
        link: Link,
        side: u8,
    },
    Attach(ConstructName),
    WireOwner {
        fabric: ConstructName,
        peer: TenantName,
    },
    WireMember(ConstructName),
    /// A consumer's downlink on a shared uplink's dpdmux, keyed by the shared-uplink
    /// name (design D5 (dpdmux-typestate)).
    Downlink(ConstructName),
}

fn is_port(o: &Origin, pn: &ConstructName) -> bool {
    matches!(o, Origin::Port(p) if &p.name == pn)
}
fn is_link_side(o: &Origin, ln: &ConstructName, sd: u8) -> bool {
    matches!(o, Origin::Link { link, side } if &link.name == ln && *side == sd)
}
fn is_attach(o: &Origin, fname: &ConstructName) -> bool {
    matches!(o, Origin::Attach(n) if n == fname)
}
fn is_wire_owner_of(o: &Origin, g: &ConstructName, peer: &TenantName) -> bool {
    matches!(o, Origin::WireOwner { fabric, peer: p } if fabric == g && p == peer)
}
fn is_wire_member_of(o: &Origin, g: &ConstructName) -> bool {
    matches!(o, Origin::WireMember(n) if n == g)
}
fn is_downlink_of(o: &Origin, u: &ConstructName) -> bool {
    matches!(o, Origin::Downlink(n) if n == u)
}

/// The ordered dpni sources of a tenant: terminated ports, link ends,
/// hardware-fabric attachments, software-fabric wire ends (forwarder then member), then
/// shared-uplink downlinks. The class concatenation order is structural (kept); WITHIN each class the origins
/// are in name order (ADR-0015 decision 5, task 3.3d; `derive.qnt` `originList`), so
/// position + 1 — the dpni ordinal — is a function of names, never of document
/// position. Sorting by the newtype's byte-wise `Ord` == sorting by name (see
/// [`terminated_ports`] for the rank-list lint).
fn origin_list(intent: &Intent, name: &TenantName) -> Vec<Origin> {
    let mut out = Vec::new();
    // terminated ports (6a) — already name-sorted by `terminated_ports`
    for p in terminated_ports(intent, name) {
        out.push(Origin::Port(p.clone()));
    }
    // link ends (6b) in link-NAME order; a self-link keeps side 0 before side 1
    // (structural, per link).
    let mut links: Vec<&Link> = intent.links.iter().collect();
    links.sort_by(|a, b| a.name.cmp(&b.name));
    for l in links {
        if &l.interface_a.resolved() == name {
            out.push(Origin::Link {
                link: l.clone(),
                side: 0,
            });
        }
        if &l.interface_b.resolved() == name {
            out.push(Origin::Link {
                link: l.clone(),
                side: 1,
            });
        }
    }
    // fabrics in fabric-NAME order, shared by the attach and both wire classes below.
    let mut fabrics: Vec<&Fabric> = intent.fabrics.iter().collect();
    fabrics.sort_by(|a, b| a.name.cmp(&b.name));
    // one attach per hardware fabric the tenant attaches to (6c)
    for f in &fabrics {
        if f.switching == Switching::Hardware && attaches_to_hw_fabric(intent, name, f) {
            out.push(Origin::Attach(f.name.clone()));
        }
    }
    // forwarder's end of each software-fabric pseudo-wire (6b): fabrics by name, and within
    // a fabric the peers by name.
    for g in &fabrics {
        if g.switching == Switching::Software && &g.forwarded_by == name {
            let mut peers: Vec<TenantName> = Vec::new();
            for m in &g.members {
                if let Some(c) = member_tenant(intent, m)
                    && c != *name
                {
                    peers.push(c);
                }
            }
            peers.sort();
            for c in peers {
                out.push(Origin::WireOwner {
                    fabric: g.name.clone(),
                    peer: c,
                });
            }
        }
    }
    // member's end of each software fabric the tenant is wired into (6b), fabric-NAME order
    for g in &fabrics {
        if g.switching == Switching::Software
            && &g.forwarded_by != name
            && g.members
                .iter()
                .any(|m| member_tenant(intent, m).as_ref() == Some(name))
        {
            out.push(Origin::WireMember(g.name.clone()));
        }
    }
    // one downlink per shared uplink the tenant consumes, shared-uplink-NAME order
    let mut uplinks: Vec<&SharedUplink> = intent
        .shared_uplinks
        .iter()
        .filter(|u| u.consumers.contains(name))
        .collect();
    uplinks.sort_by(|a, b| a.name.cmp(&b.name));
    for u in uplinks {
        out.push(Origin::Downlink(u.name.clone()));
    }
    out
}

/// 1-based ordinal of the first origin the predicate accepts (0 if none;
/// `derive.qnt` `ordinalWhere`).
fn ordinal_where(list: &[Origin], pred: impl Fn(&Origin) -> bool) -> u32 {
    list.iter()
        .position(pred)
        .map_or(0, |i| u32::try_from(i + 1).unwrap_or(0))
}

pub(crate) fn terminated_port_names(intent: &Intent, name: &TenantName) -> BTreeSet<ConstructName> {
    terminated_ports(intent, name)
        .iter()
        .map(|p| p.name.clone())
        .collect()
}

/// The construct a dpni origin serves — the name carried as the dpni's MC label
/// (ADR-0015 decisions 9+13): a port name, a link name, or the fabric name for an
/// attachment or either wire end, the shared-uplink name for a downlink (`derive.qnt`
/// `dpniConstructs`).
fn origin_construct(o: &Origin) -> ConstructName {
    match o {
        Origin::Port(p) => p.name.clone(),
        Origin::Link { link, .. } => link.name.clone(),
        Origin::Attach(fname) | Origin::WireMember(fname) | Origin::Downlink(fname) => {
            fname.clone()
        }
        Origin::WireOwner { fabric, .. } => fabric.clone(),
    }
}

/// The construct names of a tenant's dpnis (`derive.qnt` `dpniConstructs`).
pub(crate) fn dpni_constructs(intent: &Intent, name: &TenantName) -> BTreeSet<ConstructName> {
    origin_list(intent, name)
        .iter()
        .map(origin_construct)
        .collect()
}

// ---- hardware-fabric interfaces (dpsw.if numbering, 0-based) ----

/// A dpni endpoint by tenant + attaching fabric: that tenant's attach dpni on the
/// fabric's dpsw (`derive.qnt` `attachPoint`).
fn attach_point(intent: &Intent, tenant: &TenantName, fabric_name: &ConstructName) -> AttachPoint {
    let ordinal = ordinal_where(&origin_list(intent, tenant), |o| is_attach(o, fabric_name));
    AttachPoint::object(ObjectKey::new(tenant, Family::Dpni, ordinal), 0)
}

/// The ordered endpoints of a hardware fabric's dpsw interfaces (`derive.qnt`
/// `hwFabricAttachPoints`): members in list order — a member port's dpmac, a member tenant's
/// or member software-fabric-forwarder's attach dpni, hardware-in-hardware skipped
/// (refused at [`crate::intent::refuse`]); then one interface per software fabric listing `f`
/// whose forwarder is not already attached through `f`'s own members.
pub(crate) fn hw_fabric_attach_points(intent: &Intent, f: &Fabric) -> Vec<AttachPoint> {
    let mut ends = Vec::new();
    for m in &f.members {
        match m {
            Member::Port(p) => {
                if let Some(port) = port_by_name(intent, p) {
                    ends.push(AttachPoint::mac(port.dpmac));
                }
            }
            Member::Tenant(c) => ends.push(attach_point(intent, c, &f.name)),
            Member::Fabric(h) => {
                if let Some(g) = fabric_by_name(intent, h)
                    && g.switching == Switching::Software
                {
                    ends.push(attach_point(intent, &g.forwarded_by, &f.name));
                }
            }
        }
    }
    // the chained software fabrics that list `f`, in fabric-NAME order (ADR-0015
    // decision 5, task 3.3d; `derive.qnt` `hwFabricAttachPoints`): this fold produces
    // ordered dpsw interfaces, so a fabric reorder must not renumber them (the
    // member-order interfaces above stay structural).
    let mut chained: Vec<&Fabric> = intent
        .fabrics
        .iter()
        .filter(|g| {
            g.switching == Switching::Software
                && g.members.iter().any(|m| member_is_fabric(m, &f.name))
                && !owner_attached_via_members(intent, f, &g.forwarded_by)
        })
        .collect();
    chained.sort_by(|a, b| a.name.cmp(&b.name));
    for g in chained {
        ends.push(attach_point(intent, &g.forwarded_by, &f.name));
    }
    ends
}

fn dpsw_ordinal_of(intent: &Intent, f: &Fabric) -> u32 {
    hw_owned_fabrics(intent, &f.forwarded_by)
        .iter()
        .position(|g| g.name == f.name)
        .map_or(0, |i| u32::try_from(i + 1).unwrap_or(0))
}

fn dpdmux_ordinal_of(intent: &Intent, u: &SharedUplink) -> u32 {
    steered_uplinks(intent, &u.steered_by)
        .iter()
        .position(|g| g.name == u.name)
        .map_or(0, |i| u32::try_from(i + 1).unwrap_or(0))
}

// ---- per-tenant sizing (design D3/D4/D5; ADR-0002, ADR-0003) ----

/// A derived count and the additive extra that raised it (`derive.qnt` `EffectiveDemand`).
#[derive(Clone)]
struct EffectiveDemand {
    request: i64,
    extra: Option<i64>,
    value: i64,
}

/// The extra count declared for `(tenant, family)`, 0 when none; several extras on
/// one pair sum (`derive.qnt` `extraOf`).
fn extra_of(intent: &Intent, name: &TenantName, fam: Family) -> i64 {
    intent
        .extras
        .iter()
        .filter(|e| &e.tenant == name && e.family == fam)
        .map(|e| e.count)
        .sum()
}

/// The request/extra idiom (design D5; ADR-0003; `derive.qnt` `effective`): a matching
/// per-`(tenant, family)` extra adds its count to the request; else the request
/// stands.
fn effective(intent: &Intent, name: &TenantName, fam: Family, request: i64) -> EffectiveDemand {
    let ev = extra_of(intent, name, fam);
    if ev == 0 {
        EffectiveDemand {
            request,
            extra: None,
            value: request,
        }
    } else {
        EffectiveDemand {
            request,
            extra: Some(ev),
            value: request + ev,
        }
    }
}

/// ADR-0012 prices only `KernelNetlink` and `UserspacePoll`; a `UserspaceEvent` tenant
/// has no companion draw, so the derivation never sizes it — [`crate::intent::refuse`] refuses it
/// `UnpricedDataplane` (`derive.qnt` `hasPricing`).
#[must_use]
pub(crate) fn has_pricing(c: &Tenant) -> bool {
    c.dataplane != Dataplane::UserspaceEvent
}

pub(crate) fn kernel_cores(inv: &Inventory, c: &Tenant) -> i64 {
    if KERNEL_BUDGET_IS_DPIO_COUNT {
        c.max_cores
    } else {
        i64::from(inv.cpus)
    }
}

/// Everything the object, order, provenance and edge builders read for one tenant
/// (`derive.qnt` `Sizing`).
struct Sizing {
    name: TenantName,
    dataplane: Dataplane,
    is_kernel: bool,
    is_root_kernel: bool,
    is_restricted: bool,
    dpnis: i64,
    t: i64,
    cpus: i64,
    num_queues: i64,
    effective_dpio: EffectiveDemand,
    effective_dpbp: EffectiveDemand,
    effective_dpmcp: EffectiveDemand,
    effective_dpcon: EffectiveDemand,
    num_dpseci: i64,
    priority: Option<crate::intent::DpconPriority>,
}

/// Companion draws by reference to ADR-0012 (`companions.qnt`). Poll-mode: dpio 2·T,
/// dpbp 2, dpmcp one per process, dpni transmit queues ≥ T. `KernelNetlink`: dpio one
/// per online CPU, dpbp/dpmcp one per consuming object plus one per dpio, each
/// dpsw/dpseci adding its own family census row; dpcon is one per polled queue
/// (`dpcon.md`). A declared kernel-netlink namespace (name ≠ `kernel`) is
/// child-resident: `draw_cpus = 0`, so it draws zero extra dpio (dpio services are one
/// kernel-global per-CPU list every container shares) while its dpnis still run `cpus`
/// transmit queues and price `cpus` dpcons each (design D6a; `derive.qnt` `sizeTenant`).
///
/// The kernel arm additionally folds each terminated port's kernel-probe draw
/// (pool-objects design D9): dpaa2-eth draws +1 dpbp, +1 dpmcp, and +`num_queues` dpcon
/// per port from the container pool at probe (the per-port provisioning chain retired at
/// pool-objects task 3.6 — the pool is the sole provider). dpio is untouched (per-CPU
/// seats, pool-objects design D4). Each steered dpdmux adds its census dpmcp.
fn size_tenant(intent: &Intent, inv: &Inventory, c: &Tenant) -> Sizing {
    let nm = c.name.clone();
    let is_kernel = c.dataplane == Dataplane::KernelNetlink;
    let is_root_kernel = c.name.is_kernel();
    let is_restricted = matches!(c.isolation, crate::intent::Isolation::Restricted { .. });
    let dpnis = i64::try_from(origin_list(intent, &nm).len()).unwrap_or(0);
    let np = i64::try_from(terminated_ports(intent, &nm).len()).unwrap_or(0);
    let t = thread_count(&terminated_ports(intent, &nm)).unwrap_or(0);
    let cpus = kernel_cores(inv, c);
    let draw_cpus = if is_root_kernel { cpus } else { 0 };
    let num_queues = if is_kernel { cpus } else { t };
    let num_dpsw = i64::try_from(hw_owned_fabrics(intent, &nm).len()).unwrap_or(0);
    let num_dpseci = i64::try_from(crypto_blocks_of(intent, &nm).len()).unwrap_or(0);
    let num_dpdmux = i64::try_from(steered_uplinks(intent, &nm).len()).unwrap_or(0);

    // base companion draw (ADR-0012 companionDraw)
    let (base_dpio, base_dpbp, base_dpmcp) = if is_kernel {
        (draw_cpus, dpnis, draw_cpus + dpnis)
    } else {
        (2 * t, 2, 1)
    };
    let req_dpio = base_dpio;
    let req_dpbp = if is_kernel {
        base_dpbp + np + num_dpsw * DPSW_DRAW_DPBP + num_dpseci * DPSECI_DRAW_DPBP
    } else {
        base_dpbp
    };
    // Each kernel-steered dpdmux's companion dpmcp lands here, in the demux's own
    // container, never the ls-addmux root (DPDMUX-I6); a DPDK claim draws none.
    let req_dpmcp = if is_kernel {
        base_dpmcp
            + np
            + num_dpsw * DPSW_DRAW_DPMCP
            + num_dpseci * DPSECI_DRAW_DPMCP
            + num_dpdmux * DPDMUX_DRAW_DPMCP
    } else {
        base_dpmcp
    };
    let req_dpcon = if is_kernel {
        dpnis * imin(cpus, num_queues) + np * num_queues
    } else {
        dpnis * t
    };

    Sizing {
        name: nm.clone(),
        dataplane: c.dataplane,
        is_kernel,
        is_root_kernel,
        is_restricted,
        dpnis,
        t,
        cpus,
        num_queues,
        effective_dpio: effective(intent, &nm, Family::Dpio, req_dpio),
        effective_dpbp: effective(intent, &nm, Family::Dpbp, req_dpbp),
        effective_dpmcp: effective(intent, &nm, Family::Dpmcp, req_dpmcp),
        effective_dpcon: effective(intent, &nm, Family::Dpcon, req_dpcon),
        num_dpseci,
        priority: c.priority,
    }
}

// ---- effective tenant list (design D6a: the materialised reserved kernel) ----

fn kernel_declared(intent: &Intent) -> bool {
    intent.tenants.iter().any(|c| c.name.is_kernel())
}

fn link_names_kernel(intent: &Intent) -> bool {
    intent
        .links
        .iter()
        .any(|l| l.interface_a.is_kernel() || l.interface_b.is_kernel())
}

/// The tenants the derivation sizes, in tenant-NAME order (ADR-0015 decision 5, task
/// 3.3d; `derive.qnt` `effectiveTenants` + `fullOrder`): the declared ones, plus the
/// reserved kernel materialised when a link names it but the intent never declared it
/// (design D6a). Sorting by `TenantName`'s byte-wise `Ord` == sorting by name, so the
/// emission order — objects and provenance being order-free — follows names, never the
/// declared `Vec` position (see [`terminated_ports`] for the rank-list lint).
///
/// Bead 093.8 (vocabulary-v2 4b.2): the pure core materialises the kernel on the LINK
/// trigger only. A port-only kernel reference — a [`TenantRef::Kernel`] port with no
/// kernel link and no declared kernel — is accepted (D2 (ADR-0002) killed the `TenantAbsent`
/// `"kernel"` wrinkle) but its kernel is materialised by the tools shell's
/// `complete_kernel`, NOT here, so this pure derivation stays link-triggered and
/// input-faithful. The model twin `derive.qnt` `effectiveTenants` carries the same split.
pub(crate) fn effective_tenants(intent: &Intent, inv: &Inventory) -> Vec<Tenant> {
    let mut v = intent.tenants.clone();
    if link_names_kernel(intent) && !kernel_declared(intent) {
        v.push(kernel_tenant(i64::from(inv.cpus)));
    }
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

fn tenant_by_name<'a>(tenants: &'a [Tenant], name: &TenantName) -> Option<&'a Tenant> {
    tenants.iter().find(|t| &t.name == name)
}

// ---- objects and emission order (through the witness constructors;
//      object-model.md §5 step 1) ----
//
// One walk builds both facets: it inserts each `PlannedObject` and, in the same
// step, appends its `ObjectKey` to `order`. Keeping them in a single pass is what
// keeps the emission order in lockstep with the objects it orders — the two can no
// longer be edited out of sync.

fn emit_companions(
    t: &Tenant,
    fam: Family,
    value: i64,
    objects: &mut BTreeSet<PlannedObject>,
    order: &mut Vec<ObjectKey>,
) {
    if value >= 1 {
        for ord in 1..=value {
            objects.insert(t.companion(fam, u(ord)));
            order.push(ObjectKey::new(t.name.clone(), fam, u(ord)));
        }
    }
}

fn build_tenant(
    t: &Tenant,
    s: &Sizing,
    intent: &Intent,
    objects: &mut BTreeSet<PlannedObject>,
    order: &mut Vec<ObjectKey>,
) {
    // A child DPRC for every tenant that owns one (design D6; ADR-0004): an isolated tenant or
    // a public holder; the reserved kernel and a restricted drawer own none.
    if !(s.is_root_kernel || s.is_restricted) {
        objects.insert(t.child_dprc());
        order.push(ObjectKey::new(t.name.clone(), Family::Dprc, 1));
    }
    // Emission-order families: dpio before dpmcp (ADR-0012), then dpbp, dpcon.
    emit_companions(t, Family::Dpio, s.effective_dpio.value, objects, order);
    emit_companions(t, Family::Dpmcp, s.effective_dpmcp.value, objects, order);
    emit_companions(t, Family::Dpbp, s.effective_dpbp.value, objects, order);
    emit_companions(t, Family::Dpcon, s.effective_dpcon.value, objects, order);
    // one dpni per origin, all sharing the tenant's queue count; the origin's
    // construct is the dpni's MC label (ADR-0015 decisions 9+13). Position + 1 is the
    // ordinal (`s.dpnis == origin_list(...).len()` by construction), so the order keys
    // run 1..=s.dpnis exactly as before.
    for (pos, o) in origin_list(intent, &t.name).iter().enumerate() {
        let ord = u32::try_from(pos + 1).unwrap_or(0);
        let (obj, _iface) = t.dpni(ord, u(s.num_queues), origin_construct(o));
        objects.insert(obj);
        order.push(ObjectKey::new(t.name.clone(), Family::Dpni, ord));
    }
    // one dpseci per crypto block, sized by that block's own flows
    for (i, k) in crypto_blocks_of(intent, &t.name).iter().enumerate() {
        let ord = u(i64::try_from(i + 1).unwrap_or(0));
        objects.insert(t.dpseci(ord, u(k.flows)));
        order.push(ObjectKey::new(t.name.clone(), Family::Dpseci, ord));
    }
    // one dpsw per owned hardware fabric, sized by its interface count
    for (i, f) in hw_owned_fabrics(intent, &t.name).iter().enumerate() {
        let ord = u(i64::try_from(i + 1).unwrap_or(0));
        let num_ifs = i64::try_from(hw_fabric_attach_points(intent, f).len()).unwrap_or(0);
        objects.insert(f.dpsw(ord, u(num_ifs)));
        order.push(ObjectKey::new(t.name.clone(), Family::Dpsw, ord));
    }
    // one dpdmux per steered shared uplink, emitted last (`derive.qnt` `dpdmuxObjs`)
    for (i, sh) in steered_uplinks(intent, &t.name).iter().enumerate() {
        let ord = u(i64::try_from(i + 1).unwrap_or(0));
        objects.insert(sh.dpdmux(t, ord));
        order.push(ObjectKey::new(t.name.clone(), Family::Dpdmux, ord));
    }
}

/// dprtc.0, pinned in Root and kernel-owned (`derive.qnt` `dprtcObj`; DPRTC-I1/I2).
/// Built through the kernel's companion witness so it, too, is not a bare literal.
fn dprtc_obj() -> PlannedObject {
    kernel_tenant(0).companion(Family::Dprtc, 1)
}

// ---- provenance nodes (design D6; ADR-0004: value points at what it consumed) ----

fn provkeys(keys: &[(&str, &str, &str)]) -> BTreeSet<ProvenanceKey> {
    keys.iter()
        .map(|(t, r, c)| ProvenanceKey::new(*t, *r, *c))
        .collect()
}

fn dpio_node(s: &Sizing) -> ProvenanceNode {
    let feeder = if s.is_kernel { "cpus" } else { "T" };
    ProvenanceNode {
        rule: "dpio".into(),
        anchor: "ADR-0012 (companions.qnt companionDraw)".to_owned(),
        mark: Measurement::Measured,
        request: s.effective_dpio.request,
        extra: s.effective_dpio.extra,
        value: s.effective_dpio.value,
        inputs: provkeys(&[(s.name.as_str(), feeder, "")]),
        constructs: BTreeSet::new(),
    }
}

fn dpbp_node(s: &Sizing) -> ProvenanceNode {
    ProvenanceNode {
        rule: "dpbp".into(),
        anchor: if s.is_kernel {
            "ADR-0012 (companions.qnt companionDraw); families/dpsw.qnt + dpseci.qnt draw; pool-objects design D9 per-port probe draw"
                .to_owned()
        } else {
            "ADR-0012 (companions.qnt companionDraw)".to_owned()
        },
        mark: Measurement::Measured,
        request: s.effective_dpbp.request,
        extra: s.effective_dpbp.extra,
        value: s.effective_dpbp.value,
        inputs: if s.is_kernel {
            provkeys(&[
                (s.name.as_str(), "dpnis", ""),
                (s.name.as_str(), "ports", ""),
            ])
        } else {
            BTreeSet::new()
        },
        constructs: BTreeSet::new(),
    }
}

/// A kernel tenant's dpmcp node also inputs each steered dpdmux's companion node
/// (`derive.qnt` `dpmcpNode`; `mux_names` are the shared uplinks it steers).
fn dpmcp_node(s: &Sizing, mux_names: &[&ConstructName]) -> ProvenanceNode {
    ProvenanceNode {
        rule: "dpmcp".into(),
        anchor: if s.is_kernel {
            "ADR-0012 (companions.qnt companionDraw); families/dpsw.qnt + dpseci.qnt draw; pool-objects design D9 per-port probe draw"
                .to_owned()
        } else {
            "companions.qnt: one MC portal per process".to_owned()
        },
        mark: Measurement::Measured,
        request: s.effective_dpmcp.request,
        extra: s.effective_dpmcp.extra,
        value: s.effective_dpmcp.value,
        inputs: if s.is_kernel {
            let mut inputs = provkeys(&[
                (s.name.as_str(), "cpus", ""),
                (s.name.as_str(), "dpnis", ""),
                (s.name.as_str(), "ports", ""),
            ]);
            for n in mux_names {
                inputs.insert(ProvenanceKey::new(&s.name, "dpdmux-dpmcp", *n));
            }
            inputs
        } else {
            BTreeSet::new()
        },
        constructs: BTreeSet::new(),
    }
}

fn dpni_queues_node(s: &Sizing) -> ProvenanceNode {
    let feeder = if s.is_kernel { "cpus" } else { "T" };
    ProvenanceNode {
        rule: "dpni-queues".into(),
        anchor: if s.is_kernel {
            "dpni.md line 64/226-236: ls-addni injects nproc; DPCON-I1".to_owned()
        } else {
            "ADR-0012: transmit queues >= T".to_owned()
        },
        mark: Measurement::Measured,
        request: s.num_queues,
        extra: None,
        value: s.num_queues,
        inputs: provkeys(&[(s.name.as_str(), feeder, "")]),
        constructs: BTreeSet::new(),
    }
}

fn dpcon_node(s: &Sizing) -> ProvenanceNode {
    ProvenanceNode {
        rule: "dpcon".into(),
        anchor: if s.is_kernel {
            "dpcon.md DPCON-I1: one dpcon per polled queue; pool-objects design D9 per-port probe draw"
                .to_owned()
        } else {
            "dpcon.md DPCON-I1: one dpcon per polled queue".to_owned()
        },
        mark: Measurement::Measured,
        request: s.effective_dpcon.request,
        extra: s.effective_dpcon.extra,
        value: s.effective_dpcon.value,
        inputs: if s.is_kernel {
            provkeys(&[
                (s.name.as_str(), "dpnis", ""),
                (s.name.as_str(), "dpni-queues", ""),
                (s.name.as_str(), "ports", ""),
            ])
        } else {
            provkeys(&[
                (s.name.as_str(), "dpnis", ""),
                (s.name.as_str(), "dpni-queues", ""),
            ])
        },
        constructs: BTreeSet::new(),
    }
}

fn dpsw_node(intent: &Intent, f: &Fabric) -> ProvenanceNode {
    let ni = i64::try_from(hw_fabric_attach_points(intent, f).len()).unwrap_or(0);
    ProvenanceNode {
        rule: "dpsw".into(),
        anchor: "driver-required: ctrl_if=on flooding=PER_FDB broadcast=PER_FDB max_fdbs=num_ifs (dpsw.md; bind verified V-DPSW-1, flooding/broadcast refusal verified V-DPSW-4 rev 1, ctrl_if/max_fdbs refusals kernel-source-read)".to_owned(),
        mark: Measurement::Measured,
        request: ni,
        extra: None,
        value: ni,
        inputs: BTreeSet::new(),
        constructs: BTreeSet::from([f.name.clone()]),
    }
}

/// One MAC-table sizing node per Hardware fabric, keyed like the dpsw node (same
/// tenant, construct = fabric name) and inputting the dpsw node (`derive.qnt`
/// `macTableNode`). The value is `max_fdb_entries` = `mac_table_size` × `num_ifs`
/// when declared, 1024 when not; the rule name and anchor distinguish the two.
fn mac_table_node(intent: &Intent, tenant: &TenantName, f: &Fabric) -> ProvenanceNode {
    let ni = i64::try_from(hw_fabric_attach_points(intent, f).len()).unwrap_or(0);
    let v = match f.mac_table_size {
        Some(b) => i64::from(b) * ni,
        None => 1024,
    };
    let dpsw_key = BTreeSet::from([ProvenanceKey::new(tenant.clone(), "dpsw", f.name.clone())]);
    let (rule, anchor) = match f.mac_table_size {
        Some(_) => (
            "mac-table",
            "mac_table_size × num_ifs; kernel per-port FDB split (dpsw.md)",
        ),
        None => (
            "mac-table-default",
            "default=1024 (DPAA2UM T101 p.867, p.505); 0-sentinel ambiguous (p.487: 64)",
        ),
    };
    ProvenanceNode {
        rule: rule.into(),
        anchor: anchor.to_owned(),
        mark: Measurement::Measured,
        request: v,
        extra: None,
        value: v,
        inputs: dpsw_key,
        constructs: BTreeSet::from([f.name.clone()]),
    }
}

/// The MAC-table sizing node's rule name: `mac-table` when `mac_table_size` is
/// declared, `mac-table-default` when not (`derive.qnt` `macTableRule`).
fn mac_table_rule(f: &Fabric) -> &'static str {
    match f.mac_table_size {
        Some(_) => "mac-table",
        None => "mac-table-default",
    }
}

// ---- shared-uplink provenance: one node per derived dpdmux value ----
// Every node is keyed (steering tenant, rule, shared-uplink name), so a dry run names
// the rule behind each dpdmux cfg value (design D5 (dpdmux-typestate)).

/// The value rules a dpdmux node inputs, one per cfg value (`derive.qnt` `MUX_VALUE_RULES`).
pub(crate) const MUX_VALUE_RULES: [&str; 8] = [
    "dpdmux-num-ifs",
    "dpdmux-method",
    "dpdmux-default-if",
    "dpdmux-manip",
    "dpdmux-bridge",
    "dpdmux-custom-key-size",
    "dpdmux-max-dmat-entries",
    "dpdmux-max-mc-groups",
];

fn mux_node(
    rule: &str,
    anchor: &str,
    v: i64,
    inputs: BTreeSet<ProvenanceKey>,
    sh: &SharedUplink,
) -> ProvenanceNode {
    ProvenanceNode {
        rule: rule.into(),
        anchor: anchor.to_owned(),
        mark: Measurement::Measured,
        request: v,
        extra: None,
        value: v,
        inputs,
        constructs: BTreeSet::from([sh.name.clone()]),
    }
}

/// The steering tenant's nodes for one shared uplink (`derive.qnt`
/// `addSharedUplinkProv`): the object node, a node per cfg value, the uplink and
/// downlink edge nodes, and the kernel companion node. Valueless pinned facts (method,
/// manip, bridge, `custom_key_size`) carry 0/1: the rule name and anchor are the
/// provenance, the value lives in the cfg.
// One node per rule, a flat transcription of `addSharedUplinkProv`, like `add_tenant_prov`.
#[allow(clippy::too_many_lines)]
fn add_shared_uplink_prov(
    m: &mut BTreeMap<ProvenanceKey, ProvenanceNode>,
    tenant: &TenantName,
    dp: Dataplane,
    sh: &SharedUplink,
) {
    let cfg = dpdmux_cfg(dp, u(i64::try_from(sh.consumers.len()).unwrap_or(0)));
    let key = |rule: &str| ProvenanceKey::new(tenant, rule, &sh.name);
    let mux_key = BTreeSet::from([key("dpdmux")]);
    let method_anchor = match steering_owner_of(dp) {
        SteeringOwner::KernelEvb => {
            "DPDMUX-I1 kernel-evb row: MAC, the method ls-addmux hardcodes (baseline dpdmux.md Option inventory)"
        }
        SteeringOwner::DpdkFlow => {
            "DPDMUX-I1 DPDK-flow row: CUSTOM, the row's only method (baseline dpdmux.md Intent mapping)"
        }
    };
    let mut downlink_inputs = mux_key.clone();
    for c in &sh.consumers {
        downlink_inputs.insert(ProvenanceKey::new(c, "dpnis", ""));
    }
    let nodes = [
        mux_node(
            "dpdmux",
            "design D5 (dpdmux-typestate): one dpdmux per shared uplink, every cfg value derived",
            1,
            MUX_VALUE_RULES.iter().map(|r| key(r)).collect(),
            sh,
        ),
        mux_node(
            "dpdmux-num-ifs",
            "design D5 (dpdmux-typestate): num_ifs = consumer count",
            i64::from(cfg.num_ifs),
            BTreeSet::new(),
            sh,
        ),
        mux_node("dpdmux-method", method_anchor, 0, BTreeSet::new(), sh),
        mux_node(
            "dpdmux-default-if",
            "baseline dpdmux.md Option inventory: default_if 0, the uplink",
            i64::from(cfg.default_if),
            BTreeSet::new(),
            sh,
        ),
        mux_node(
            "dpdmux-manip",
            "baseline dpdmux.md Option inventory: manip NONE, the only parseable value",
            0,
            BTreeSet::new(),
            sh,
        ),
        mux_node(
            "dpdmux-bridge",
            "design D5 (dpdmux-typestate): BRIDGE_EN (VEB) pinned; VEPA waits for a consumer that drives it",
            1,
            BTreeSet::new(),
            sh,
        ),
        mux_node(
            "dpdmux-custom-key-size",
            "DPDMUX-I6: custom_key_size never sent; presence trips the create V5 gate",
            0,
            BTreeSet::new(),
            sh,
        ),
        mux_node(
            "dpdmux-max-dmat-entries",
            "baseline dpdmux.md Option inventory: MC default max_dmat_entries",
            i64::from(cfg.max_dmat_entries),
            BTreeSet::new(),
            sh,
        ),
        mux_node(
            "dpdmux-max-mc-groups",
            "baseline dpdmux.md Option inventory: MC default max_mc_groups",
            i64::from(cfg.max_mc_groups),
            BTreeSet::new(),
            sh,
        ),
        mux_node(
            "dpdmux-uplink",
            "DPDMUX-I8: the uplink dpmac sits at interface 0",
            0,
            mux_key.clone(),
            sh,
        ),
        mux_node(
            "dpdmux-downlink",
            "design D5 (dpdmux-typestate): consumer dpnis at interfaces 1..num_ifs, in consumer order",
            i64::from(cfg.num_ifs),
            downlink_inputs,
            sh,
        ),
    ];
    for n in nodes {
        m.insert(key(n.rule.as_str()), n);
    }
    if dp == Dataplane::KernelNetlink {
        m.insert(
            key("dpdmux-dpmcp"),
            mux_node(
                "dpdmux-dpmcp",
                "DPDMUX-I6: the companion dpmcp sits in the demux's own container, never the ls-addmux root (families/dpdmux.qnt draw)",
                DPDMUX_DRAW_DPMCP,
                mux_key,
                sh,
            ),
        );
    }
}

fn dprtc_node() -> ProvenanceNode {
    ProvenanceNode {
        rule: "dprtc".into(),
        anchor: "DPRTC-I1 singleton, DPRTC-I2 kernel-owned".to_owned(),
        mark: Measurement::Measured,
        request: 1,
        extra: None,
        value: 1,
        inputs: BTreeSet::new(),
        constructs: BTreeSet::new(),
    }
}

fn link_edge_node(l: &Link) -> ProvenanceNode {
    // Each link end is a `TenantRef` (vocabulary-v2 D2); resolve it to the tenant
    // name the dpni-count provenance is keyed by (the Kernel case reads `kernel`).
    let (a, b) = (l.interface_a.resolved(), l.interface_b.resolved());
    ProvenanceNode {
        rule: "link-edge".into(),
        anchor: "object-model.md §2, DPNI-I9 pseudo-wire".to_owned(),
        mark: Measurement::Measured,
        request: 0,
        extra: None,
        value: 0,
        inputs: provkeys(&[(a.as_str(), "dpnis", ""), (b.as_str(), "dpnis", "")]),
        constructs: BTreeSet::from([l.name.clone()]),
    }
}

fn fabric_edge_node(f: &Fabric) -> ProvenanceNode {
    ProvenanceNode {
        rule: "fabric-edge".into(),
        anchor: "DPAA2 User Manual §2.2.2 fig. 6c; dpsw.md".to_owned(),
        mark: Measurement::Measured,
        request: 0,
        extra: None,
        value: 0,
        inputs: [ProvenanceKey::new(&f.forwarded_by, "dpsw", &f.name)]
            .into_iter()
            .collect(),
        constructs: BTreeSet::from([f.name.clone()]),
    }
}

fn fabric_wire_node(intent: &Intent, g: &Fabric) -> ProvenanceNode {
    let mut inputs: BTreeSet<ProvenanceKey> = [ProvenanceKey::new(&g.forwarded_by, "dpnis", "")]
        .into_iter()
        .collect();
    for m in &g.members {
        if let Some(c) = member_tenant(intent, m)
            && c != g.forwarded_by
        {
            inputs.insert(ProvenanceKey::new(&c, "dpnis", ""));
        }
    }
    ProvenanceNode {
        rule: "fabric-wire".into(),
        anchor: "DPAA2 User Manual §2.2.2 fig. 6b; object-model.md §2 DPNI-I9".to_owned(),
        mark: Measurement::Measured,
        request: 0,
        extra: None,
        value: 0,
        inputs,
        constructs: BTreeSet::from([g.name.clone()]),
    }
}

// A flat sequence of provenance-node inserts, one per rule; splitting it would only
// scatter the transcription of `derive.qnt` `addTenantProv` across helpers.
#[allow(clippy::too_many_lines)]
fn add_tenant_prov(intent: &Intent, s: &Sizing, m: &mut BTreeMap<ProvenanceKey, ProvenanceNode>) {
    let nm = &s.name;
    let pn = terminated_port_names(intent, nm);
    let np = i64::try_from(terminated_ports(intent, nm).len()).unwrap_or(0);
    m.insert(
        ProvenanceKey::new(nm, "ports", ""),
        ProvenanceNode {
            rule: "ports".into(),
            anchor: "design D1: declared port constructs".to_owned(),
            mark: Measurement::Measured,
            request: np,
            extra: None,
            value: np,
            inputs: BTreeSet::new(),
            constructs: pn.clone(),
        },
    );
    m.insert(
        ProvenanceKey::new(nm, "dpnis", ""),
        ProvenanceNode {
            rule: "dpnis".into(),
            anchor: "object-model.md §2: one dpni per terminated port, link end, fabric membership"
                .to_owned(),
            mark: Measurement::Measured,
            request: s.dpnis,
            extra: None,
            value: s.dpnis,
            inputs: BTreeSet::new(),
            constructs: dpni_constructs(intent, nm),
        },
    );
    m.insert(ProvenanceKey::new(nm, "dpio", ""), dpio_node(s));
    m.insert(ProvenanceKey::new(nm, "dpbp", ""), dpbp_node(s));
    let mux_names: Vec<&ConstructName> = steered_uplinks(intent, nm)
        .iter()
        .map(|u| &u.name)
        .collect();
    m.insert(
        ProvenanceKey::new(nm, "dpmcp", ""),
        dpmcp_node(s, &mux_names),
    );
    m.insert(
        ProvenanceKey::new(nm, "dpni-queues", ""),
        dpni_queues_node(s),
    );
    // The tenant's derived dpni options (dpni-typestate design D3; `derive.qnt`
    // `addTenantProv`): value is the flag + escape count of the profile mask.
    let opt_cfg = dpni_cfg(s.dataplane, u(s.num_queues));
    let n_opts =
        i64::try_from(opt_cfg.options.flags().len() + opt_cfg.options.escapes().len()).unwrap_or(0);
    m.insert(
        ProvenanceKey::new(nm, "dpni-options", ""),
        ProvenanceNode {
            rule: "dpni-options".into(),
            anchor: if s.is_kernel {
                "dpni-typestate design D3: kernel profile (kernel-netlink) — HAS_KEY_MASKING only, baseline dpni.md Intent mapping".to_owned()
            } else {
                "dpni-typestate design D3: PMD profile (userspace-poll) — consumer-typed, baseline dpni.md Intent mapping".to_owned()
            },
            mark: Measurement::Measured,
            request: n_opts,
            extra: None,
            value: n_opts,
            inputs: provkeys(&[(nm.as_str(), "dpni-queues", "")]),
            constructs: BTreeSet::new(),
        },
    );
    m.insert(ProvenanceKey::new(nm, "dpcon", ""), dpcon_node(s));
    // The stated WQ priority the tenant's dpcon channels ride (dpcon.md DPCON-I3,
    // cross-dprc-links design D9): a `None` adds no node so the derivation stays
    // byte-identical to today; registration and rendering are later tasks (5.3-5.5).
    if let Some(p) = s.priority {
        m.insert(
            ProvenanceKey::new(nm, "dpcon-priority", ""),
            ProvenanceNode {
                rule: "dpcon-priority".into(),
                anchor: "dpcon.md line 38: --num-priorities 1..8 (deployed constant 2); cross-dprc-links design D9".to_owned(),
                mark: Measurement::Measured,
                request: i64::from(p.get()),
                extra: None,
                value: i64::from(p.get()),
                inputs: provkeys(&[(nm.as_str(), "dpcon", "")]),
                constructs: BTreeSet::new(),
            },
        );
    }
    if s.is_kernel {
        m.insert(
            ProvenanceKey::new(nm, "cpus", ""),
            ProvenanceNode {
                rule: "cpus".into(),
                anchor: "ADR-0012: one dpio per online CPU".to_owned(),
                mark: Measurement::Measured,
                request: s.cpus,
                extra: None,
                value: s.cpus,
                inputs: BTreeSet::new(),
                constructs: BTreeSet::new(),
            },
        );
    } else {
        m.insert(
            ProvenanceKey::new(nm, "T", ""),
            ProvenanceNode {
                rule: "T".into(),
                anchor: "design D3: T = 1 + Σ workers over terminated ports; workers-per-port table (10G⇒2, 25G⇒5), unmeasured".to_owned(),
                mark: Measurement::Unmeasured,
                request: s.t,
                extra: None,
                value: s.t,
                inputs: provkeys(&[(nm.as_str(), "ports", "")]),
                constructs: pn.clone(),
            },
        );
    }
    if !(s.is_root_kernel || s.is_restricted) {
        m.insert(
            ProvenanceKey::new(nm, "dprc", ""),
            ProvenanceNode {
                rule: "dprc".into(),
                anchor: "dprc.md: restool-default child options".to_owned(),
                mark: Measurement::Measured,
                request: 1,
                extra: None,
                value: 1,
                inputs: BTreeSet::new(),
                constructs: BTreeSet::from([ConstructName::from(nm.as_str())]),
            },
        );
    }
    if s.num_dpseci > 0 {
        m.insert(
            ProvenanceKey::new(nm, "dpseci", ""),
            ProvenanceNode {
                rule: "dpseci".into(),
                anchor: "dpseci-typestate design D3/D4 (dpseci.md): num_queues = each block's flows; priorities all-2, the verified deployed profile (no intent knob — kernel-vs-2 semantics are baseline unknown #4); options DPSECI_OPT_HAS_CG only per ADR-0013 (HAS_OPR/OPR_SHARED bake in bits whose cost is baseline unknown #6)".to_owned(),
                mark: Measurement::Measured,
                request: s.num_dpseci,
                extra: None,
                value: s.num_dpseci,
                inputs: BTreeSet::new(),
                constructs: BTreeSet::from([ConstructName::from(nm.as_str())]),
            },
        );
    }
    // one dpsw node plus its MAC-table sizing node per owned Hardware fabric
    // (both keyed by the fabric name; `derive.qnt` m5).
    for f in hw_owned_fabrics(intent, nm) {
        m.insert(
            ProvenanceKey::new(nm, "dpsw", &f.name),
            dpsw_node(intent, f),
        );
        m.insert(
            ProvenanceKey::new(nm, mac_table_rule(f), &f.name),
            mac_table_node(intent, nm, f),
        );
    }
    // the shared-uplink nodes per steered dpdmux (keyed by the construct name; `derive.qnt` m6)
    for sh in steered_uplinks(intent, nm) {
        add_shared_uplink_prov(m, nm, s.dataplane, sh);
    }
    for p in terminated_ports(intent, nm) {
        m.insert(
            ProvenanceKey::new(nm, "port-edge", &p.name),
            ProvenanceNode {
                rule: "port-edge".into(),
                anchor: "object-model.md §2: dpni<->dpmac edge".to_owned(),
                mark: Measurement::Measured,
                request: 0,
                extra: None,
                value: 0,
                inputs: provkeys(&[(nm.as_str(), "dpnis", "")]),
                constructs: BTreeSet::from([p.name.clone()]),
            },
        );
    }
}

fn full_prov(
    intent: &Intent,
    priced: &[&Tenant],
    sizing: &BTreeMap<TenantName, Sizing>,
) -> BTreeMap<ProvenanceKey, ProvenanceNode> {
    let mut m = BTreeMap::new();
    m.insert(ProvenanceKey::new(KERNEL, "dprtc", ""), dprtc_node());
    for t in priced {
        if let Some(s) = sizing.get(&t.name) {
            add_tenant_prov(intent, s, &mut m);
        }
    }
    for l in &intent.links {
        m.insert(
            ProvenanceKey::new(l.interface_a.resolved(), "link-edge", &l.name),
            link_edge_node(l),
        );
    }
    for f in &intent.fabrics {
        if f.switching == Switching::Hardware {
            m.insert(
                ProvenanceKey::new(&f.forwarded_by, "fabric-edge", &f.name),
                fabric_edge_node(f),
            );
        } else {
            m.insert(
                ProvenanceKey::new(&f.forwarded_by, "fabric-wire", &f.name),
                fabric_wire_node(intent, f),
            );
        }
    }
    m
}

// ---- edges (through the witness constructors) ----

fn build_edges(
    intent: &Intent,
    ets: &[Tenant],
    sizing: &BTreeMap<TenantName, Sizing>,
    edges: &mut BTreeSet<crate::intent::compiled::Edge>,
) {
    // Port (6a): the tenant's dpni for the port <-> its dpmac.
    for c in &intent.tenants {
        let (Some(s), Some(ct)) = (sizing.get(&c.name), tenant_by_name(ets, &c.name)) else {
            continue;
        };
        for p in terminated_ports(intent, &c.name) {
            let ord = ordinal_where(&origin_list(intent, &c.name), |o| is_port(o, &p.name));
            let (_dpni, edge) = p.terminate(ct, ord, u(s.num_queues));
            edges.insert(edge);
        }
    }
    // Link (6b): the two link-end dpnis; interface_a is the `a` end. Each end is a
    // `TenantRef` (vocabulary-v2 D2); resolve it to the tenant name the sizing,
    // effective-tenant lookup, and origin list are keyed by.
    for l in &intent.links {
        let (a, b) = (l.interface_a.resolved(), l.interface_b.resolved());
        let (Some(sa), Some(ta)) = (sizing.get(&a), tenant_by_name(ets, &a)) else {
            continue;
        };
        let (Some(sb), Some(tb)) = (sizing.get(&b), tenant_by_name(ets, &b)) else {
            continue;
        };
        let ord_left = ordinal_where(&origin_list(intent, &a), |o| is_link_side(o, &l.name, 0));
        let ord_right = ordinal_where(&origin_list(intent, &b), |o| is_link_side(o, &l.name, 1));
        // Only the interfaces are kept (the objects are emitted by `build_tenant`),
        // so the label rides along inertly; it is the link the dpnis serve.
        let (_a, ia) = ta.dpni(ord_left, u(sa.num_queues), l.name.clone());
        let (_b, ib) = tb.dpni(ord_right, u(sb.num_queues), l.name.clone());
        edges.insert(l.wire(ia, ib));
    }
    // Hardware fabric (6c): one edge per dpsw interface, 0-based.
    for f in &intent.fabrics {
        if f.switching != Switching::Hardware {
            continue;
        }
        let dpsw_key = ObjectKey::new(
            f.forwarded_by.clone(),
            Family::Dpsw,
            dpsw_ordinal_of(intent, f),
        );
        for (ifx, endpoint) in hw_fabric_attach_points(intent, f).into_iter().enumerate() {
            edges.insert(f.edge(&dpsw_key, u32::try_from(ifx).unwrap_or(0), endpoint));
        }
    }
    // Software fabric (6b): the forwarder's wire dpni <-> each member tenant's wire dpni.
    for g in &intent.fabrics {
        if g.switching != Switching::Software {
            continue;
        }
        let (Some(so), Some(forwarder)) = (
            sizing.get(&g.forwarded_by),
            tenant_by_name(ets, &g.forwarded_by),
        ) else {
            continue;
        };
        for m in &g.members {
            let Some(c) = member_tenant(intent, m) else {
                continue;
            };
            if c == g.forwarded_by {
                continue;
            }
            let (Some(sc), Some(ct)) = (sizing.get(&c), tenant_by_name(ets, &c)) else {
                continue;
            };
            let ord_owner = ordinal_where(&origin_list(intent, &g.forwarded_by), |o| {
                is_wire_owner_of(o, &g.name, &c)
            });
            let ord_member =
                ordinal_where(&origin_list(intent, &c), |o| is_wire_member_of(o, &g.name));
            // Only the interfaces are kept; the label rides along inertly (the fabric).
            let (_o, owner_if) = forwarder.dpni(ord_owner, u(so.num_queues), g.name.clone());
            let (_mm, member_if) = ct.dpni(ord_member, u(sc.num_queues), g.name.clone());
            edges.insert(g.wire(owner_if, member_if));
        }
    }
    // Shared uplink: dpdmux.if0 <-> the uplink dpmac (DPDMUX-I8), then dpdmux.if1..N <->
    // each consumer's downlink dpni in consumer-list order (`derive.qnt` `edgesForSharedUplink`).
    for sh in &intent.shared_uplinks {
        let mux = ObjectKey::new(
            sh.steered_by.clone(),
            Family::Dpdmux,
            dpdmux_ordinal_of(intent, sh),
        );
        if let Some(p) = port_by_name(intent, &sh.uplink) {
            edges.insert(sh.uplink_edge(&mux, p.dpmac));
        }
        for (i, c) in sh.consumers.iter().enumerate() {
            let (Some(sc), Some(ct)) = (sizing.get(c), tenant_by_name(ets, c)) else {
                continue;
            };
            let ord = ordinal_where(&origin_list(intent, c), |o| is_downlink_of(o, &sh.name));
            // Only the interface is kept; the label rides along inertly (the shared uplink).
            let (_d, downlink) = ct.dpni(ord, u(sc.num_queues), sh.name.clone());
            edges.insert(sh.downlink(&mux, u32::try_from(i + 1).unwrap_or(0), downlink));
        }
    }
}

// ---- the derivation ----

/// The pure derivation (design D3/D4/D6; ADR-0002, ADR-0003, ADR-0004; `derive.qnt` `derive`): intent plus the
/// observed offer become the complete [`CompiledPlan`]. Total by construction — safe
/// to run on any intent, since [`crate::intent::refuse`] runs it for its feasibility count
/// before the refusal set is known.
#[must_use]
pub(crate) fn derive(intent: &Intent, inv: &Inventory) -> CompiledPlan {
    let ets = effective_tenants(intent, inv);
    let priced: Vec<&Tenant> = ets.iter().filter(|t| has_pricing(t)).collect();
    let sizing: BTreeMap<TenantName, Sizing> = priced
        .iter()
        .map(|t| (t.name.clone(), size_tenant(intent, inv, t)))
        .collect();

    let mut objects = BTreeSet::new();
    let mut order = vec![ObjectKey::new(KERNEL, Family::Dprtc, 1)];
    objects.insert(dprtc_obj());
    for t in &priced {
        if let Some(s) = sizing.get(&t.name) {
            build_tenant(t, s, intent, &mut objects, &mut order);
        }
    }

    let mut edges = BTreeSet::new();
    build_edges(intent, &ets, &sizing, &mut edges);

    let provenance = full_prov(intent, &priced, &sizing);

    // Each container-owning tenant's kernel-bind regime from its dataplane (ADR-0013 §283-293; bead
    // dpaa2-controlplane-dbf.19); keyed by the DPRC's owner so a drawer never shadows its holder.
    let child_regimes = ets
        .iter()
        .filter_map(|t| match t.container() {
            Container::Child(name) if name == t.name => {
                Some((t.name.clone(), BindingRegime::of(t.dataplane)))
            }
            _ => None,
        })
        .collect();

    CompiledPlan {
        objects,
        edges,
        order,
        provenance,
        child_regimes,
    }
}

#[cfg(test)]
mod dpcon_priority_tests {
    use super::*;
    use crate::core::model::{DpmacId, MacMode};
    use crate::intent::{DpconPriority, Isolation, Port, TenantRef};
    use crate::testkit::ref_inventory;

    // A userspace-poll consumer terminating one 10G port, so its dpcon node exists
    // (`dpcon_node`) for the priority node to feed from. `priority` rides as given.
    fn intent_with_priority(priority: Option<DpconPriority>) -> Intent {
        Intent {
            tenants: vec![Tenant {
                name: "vpp".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority,
            }],
            ports: vec![Port {
                name: "wan0".into(),
                dpmac: DpmacId::new(7),
                rate: 10_000,
                tenant: TenantRef::from_name("vpp".into()),
                mac: None,
                mac_mode: MacMode::Assert,
                renamed: None,
            }],
            ..Intent::empty()
        }
    }

    #[test]
    fn absent_priority_leaves_the_provenance_map_untouched() {
        // `None` adds no node: the whole provenance DAG is byte-identical to a tenant
        // that never named the field — every in-corpus consumer drives priority 0.
        let base = derive(&intent_with_priority(None), &ref_inventory(16)).provenance;
        let key = ProvenanceKey::new("vpp", "dpcon-priority", "");
        assert!(!base.contains_key(&key), "no node when priority is absent");
    }

    #[test]
    fn stated_priority_adds_exactly_one_node_carrying_its_value() {
        let p = DpconPriority::new(5).expect("5 is in 0..=7");
        let base = derive(&intent_with_priority(None), &ref_inventory(16)).provenance;
        let withp = derive(&intent_with_priority(Some(p)), &ref_inventory(16)).provenance;

        // The only difference is the one dpcon-priority node — everything else is
        // byte-identical (the `None`-identity proof, inverted).
        let key = ProvenanceKey::new("vpp", "dpcon-priority", "");
        let node = withp.get(&key).expect("the stated priority emits one node");
        assert_eq!(node.value, 5);
        assert_eq!(node.request, 5);
        assert_eq!(node.extra, None);
        assert!(node.anchor.contains("dpcon.md line 38"));
        assert!(node.anchor.contains("cross-dprc-links design D9"));
        assert_eq!(
            node.inputs,
            provkeys(&[("vpp", "dpcon", "")]),
            "the priority rides the tenant's dpcon channels",
        );

        let mut expected = base;
        expected.insert(key, node.clone());
        assert_eq!(expected, withp, "Some(p) is None plus exactly the one node");
    }
}

#[cfg(test)]
mod shared_uplink_tests {
    use super::*;
    use crate::core::model::{DpmacId, MacMode};
    use crate::families::dpdmux::operable;
    use crate::intent::compiled::Edge;
    use crate::intent::refuse::compile;
    use crate::intent::{Isolation, TenantRef};
    use crate::testkit::ref_inventory;

    // The `main.qnt` shared-uplink fixtures: a kernel-owned uplink port on dpmac.7 and
    // a poll-mode consumer, the kernel + VPP sharing shape (`dpdmux_lifecycle.qnt` `SHARED2_CFG`).
    fn tenant(name: impl Into<TenantName>, dp: Dataplane) -> Tenant {
        Tenant {
            name: name.into(),
            dataplane: dp,
            max_cores: 8,
            isolation: Isolation::Isolated,
            renamed: None,
            priority: None,
        }
    }

    fn port(name: impl Into<ConstructName>, dpmac: u32, owner: impl Into<TenantName>) -> Port {
        Port {
            name: name.into(),
            dpmac: DpmacId::new(dpmac),
            rate: 10_000,
            tenant: TenantRef::from_name(owner.into()),
            mac: None,
            mac_mode: MacMode::default(),
            renamed: None,
        }
    }

    fn shared(
        name: impl Into<ConstructName>,
        steered_by: impl Into<TenantName>,
        uplink: impl Into<ConstructName>,
        consumers: Vec<TenantName>,
    ) -> SharedUplink {
        SharedUplink {
            name: name.into(),
            steered_by: steered_by.into(),
            uplink: uplink.into(),
            consumers,
            renamed: None,
        }
    }

    fn vpp() -> Tenant {
        tenant("vpp", Dataplane::UserspacePoll)
    }

    // `main.qnt` `sharedUplinkIntent`: one port, one shared uplink `up0` over it.
    fn shared_uplink_intent(
        tenants: Vec<Tenant>,
        uplink_port: Port,
        steered_by: impl Into<TenantName>,
        consumers: Vec<TenantName>,
    ) -> Intent {
        let uplink = uplink_port.name.clone();
        Intent {
            tenants,
            ports: vec![uplink_port],
            shared_uplinks: vec![shared("up0", steered_by, uplink, consumers)],
            ..Intent::empty()
        }
    }

    fn kernel_steered() -> Intent {
        shared_uplink_intent(
            vec![kernel_tenant(16), vpp()],
            port("p7", 7, KERNEL),
            KERNEL,
            vec![KERNEL.into(), "vpp".into()],
        )
    }

    fn dpdk_steered() -> Intent {
        shared_uplink_intent(
            vec![kernel_tenant(16), vpp()],
            port("p7", 7, "vpp"),
            "vpp",
            vec![KERNEL.into(), "vpp".into()],
        )
    }

    // A kernel-netlink namespace steering from its own child container.
    fn child_steered() -> Intent {
        shared_uplink_intent(
            vec![tenant("ns1", Dataplane::KernelNetlink), vpp()],
            port("p7", 7, "ns1"),
            "ns1",
            vec!["ns1".into(), "vpp".into()],
        )
    }

    fn plan_of(intent: &Intent) -> CompiledPlan {
        compile(intent, &ref_inventory(16))
            .expect("the shared-uplink intent compiles")
            .plan
    }

    fn mux_objs(p: &CompiledPlan) -> Vec<&PlannedObject> {
        p.objects
            .iter()
            .filter(|o| o.key().family == Family::Dpdmux)
            .collect()
    }

    fn mux_cfg(o: &PlannedObject) -> DpdmuxCfg {
        match o.attributes() {
            crate::intent::compiled::Attributes::Dpdmux { cfg } => *cfg,
            other => panic!("not a dpdmux: {other:?}"),
        }
    }

    fn count_fam(p: &CompiledPlan, tenant: &str, fam: Family) -> usize {
        p.objects
            .iter()
            .filter(|o| o.key().tenant.as_str() == tenant && o.key().family == fam)
            .count()
    }

    fn edges_at(p: &CompiledPlan, a: &AttachPoint) -> Vec<Edge> {
        p.edges.iter().filter(|e| e.a() == a).cloned().collect()
    }

    /// The spec scenario "A minimal shared-uplink intent compiles" (`main.qnt`
    /// `sharedUplinkMinimalDeriveTest`): one dpdmux with `num_ifs` = 2, the uplink dpmac
    /// at interface 0, the two consumer dpnis at 1 and 2 in consumer order, and a
    /// provenance node per derived value carrying that value.
    #[test]
    fn minimal_shared_uplink_names_every_rule_with_its_value() {
        let p = plan_of(&kernel_steered());
        let mux = ObjectKey::new(KERNEL, Family::Dpdmux, 1);
        let objs = mux_objs(&p);
        assert_eq!(objs.len(), 1);
        assert_eq!(objs[0].key(), &mux);
        assert_eq!(objs[0].container(), &Container::Root);
        assert_eq!(objs[0].label().as_str(), "up0");
        assert_eq!(
            mux_cfg(objs[0]),
            DpdmuxCfg {
                method: Method::Mac,
                num_ifs: 2,
                default_if: 0,
                max_dmat_entries: 64,
                max_mc_groups: 32,
                sends_custom_key_size: false,
            }
        );

        let at = |port| AttachPoint::object(mux.clone(), port);
        let uplink = edges_at(&p, &at(0));
        assert_eq!(uplink.len(), 1);
        assert_eq!(uplink[0].b(), &AttachPoint::mac(DpmacId::new(7)));
        assert_eq!(
            uplink[0].provenance(),
            &ProvenanceKey::new(KERNEL, "dpdmux-uplink", "up0")
        );
        for (ifx, consumer) in [(1, KERNEL), (2, "vpp")] {
            let down = edges_at(&p, &at(ifx));
            assert_eq!(down.len(), 1, "one edge at interface {ifx}");
            assert_eq!(
                down[0].b(),
                &AttachPoint::object(ObjectKey::new(consumer, Family::Dpni, 1), 0)
            );
            assert_eq!(
                down[0].provenance(),
                &ProvenanceKey::new(KERNEL, "dpdmux-downlink", "up0")
            );
        }
        // the uplink port derives no dpni and no port-edge of its own
        let mac7 = AttachPoint::mac(DpmacId::new(7));
        assert_eq!(
            p.edges
                .iter()
                .filter(|e| e.a() == &mac7 || e.b() == &mac7)
                .count(),
            1
        );
        assert_eq!(count_fam(&p, KERNEL, Family::Dpni), 1);

        let values: BTreeMap<&str, i64> = p
            .provenance
            .iter()
            .filter(|(k, _)| k.construct.as_str() == "up0")
            .map(|(k, n)| {
                assert_eq!(k.tenant.as_str(), KERNEL, "keyed by the steering tenant");
                (k.rule.as_str(), n.value)
            })
            .collect();
        assert_eq!(
            values,
            BTreeMap::from([
                ("dpdmux", 1),
                ("dpdmux-num-ifs", 2),
                ("dpdmux-method", 0),
                ("dpdmux-default-if", 0),
                ("dpdmux-manip", 0),
                ("dpdmux-bridge", 1),
                ("dpdmux-custom-key-size", 0),
                ("dpdmux-max-dmat-entries", 64),
                ("dpdmux-max-mc-groups", 32),
                ("dpdmux-uplink", 0),
                ("dpdmux-downlink", 2),
                ("dpdmux-dpmcp", 1),
            ])
        );
        let object_node = &p.provenance[&ProvenanceKey::new(KERNEL, "dpdmux", "up0")];
        assert_eq!(
            object_node.inputs,
            MUX_VALUE_RULES
                .iter()
                .map(|r| ProvenanceKey::new(KERNEL, *r, "up0"))
                .collect(),
            "the object node inputs every value rule"
        );
    }

    /// A kernel-steered demux derives MAC, an owner the DPDMUX-I1 matrix lets operate it
    /// (`main.qnt` `kernelSteeredMethodMacTest`).
    #[test]
    fn kernel_steered_derives_mac() {
        let p = plan_of(&kernel_steered());
        assert_eq!(mux_cfg(mux_objs(&p)[0]).method, Method::Mac);
        assert_eq!(
            steering_owner_of(Dataplane::KernelNetlink),
            SteeringOwner::KernelEvb
        );
        assert!(operable(SteeringOwner::KernelEvb, Method::Mac));
    }

    /// A userspace-steered demux derives CUSTOM, sits in the steering tenant's child
    /// container, and draws no companion dpmcp (`main.qnt` `dpdkSteeredMethodCustomTest`).
    #[test]
    fn dpdk_steered_derives_custom_in_its_child_without_a_companion() {
        let p = plan_of(&dpdk_steered());
        let objs = mux_objs(&p);
        assert_eq!(mux_cfg(objs[0]).method, Method::Custom);
        assert_eq!(objs[0].container(), &Container::Child("vpp".into()));
        assert_eq!(
            steering_owner_of(Dataplane::UserspacePoll),
            SteeringOwner::DpdkFlow
        );
        assert!(operable(SteeringOwner::DpdkFlow, Method::Custom));
        assert!(
            !p.provenance
                .contains_key(&ProvenanceKey::new("vpp", "dpdmux-dpmcp", "up0"))
        );
        assert_eq!(
            count_fam(&p, "vpp", Family::Dpmcp),
            count_fam(&plan_of(&kernel_steered()), "vpp", Family::Dpmcp)
        );
    }

    /// The spec scenario "A child-container shared-uplink keeps its companion local"
    /// (`main.qnt` `companionInSteeringContainerTest`): the demux and its companion dpmcp
    /// land in ns1's child container, never root (DPDMUX-I6); moving the steering to vpp
    /// removes exactly that one dpmcp from ns1.
    #[test]
    fn companion_dpmcp_lands_in_the_steering_container() {
        let p = plan_of(&child_steered());
        let mut moved = child_steered();
        moved.shared_uplinks[0].steered_by = "vpp".into();
        moved.ports = vec![port("p7", 7, "vpp")];
        let unsteered = plan_of(&moved);
        let ns1 = Container::Child("ns1".into());
        assert_eq!(mux_objs(&p)[0].container(), &ns1);
        assert!(
            p.objects
                .iter()
                .filter(|o| o.key().tenant.as_str() == "ns1" && o.key().family == Family::Dpmcp)
                .all(|o| o.container() == &ns1)
        );
        assert_eq!(
            count_fam(&p, "ns1", Family::Dpmcp),
            count_fam(&unsteered, "ns1", Family::Dpmcp) + 1
        );
        let companion = ProvenanceKey::new("ns1", "dpdmux-dpmcp", "up0");
        assert_eq!(p.provenance[&companion].value, 1);
        assert!(
            p.provenance[&ProvenanceKey::new("ns1", "dpmcp", "")]
                .inputs
                .contains(&companion)
        );
    }

    /// A DPDK-claimed demux prices zero extra dpmcp over the same intent without it
    /// (capacity-census delta, DPDMUX-I5).
    #[test]
    fn dpdk_steered_prices_zero_extra_dpmcp() {
        let mut baseline = dpdk_steered();
        baseline.shared_uplinks.clear();
        assert_eq!(
            count_fam(&plan_of(&dpdk_steered()), "vpp", Family::Dpmcp),
            count_fam(&plan_of(&baseline), "vpp", Family::Dpmcp)
        );
    }

    /// `custom_key_size` is never sent (DPDMUX-I6; `main.qnt` `customKeySizeNeverSentTest`).
    #[test]
    fn custom_key_size_is_never_sent() {
        for intent in [kernel_steered(), dpdk_steered(), child_steered()] {
            for o in mux_objs(&plan_of(&intent)) {
                assert!(!mux_cfg(o).sends_custom_key_size);
            }
        }
    }

    /// Adding a shared uplink never renumbers an existing dpni (ADR-0015 decision 5, the
    /// `positionIndependence` analogue): the downlink origin is appended last, so every
    /// dpni of the base plan keeps its key and label, and the downlink takes the next
    /// ordinal.
    #[test]
    fn adding_a_shared_uplink_keeps_existing_dpni_ordinals() {
        let base = Intent {
            tenants: vec![kernel_tenant(16), vpp()],
            ports: vec![port("p7", 7, KERNEL), port("p8", 8, "vpp")],
            links: vec![Link {
                name: "wire".into(),
                interface_a: TenantRef::Named("vpp".into()),
                interface_b: TenantRef::Kernel,
                renamed: None,
            }],
            ..Intent::empty()
        };
        let mut with_mux = base.clone();
        with_mux.ports.push(port("p9", 9, KERNEL));
        with_mux.shared_uplinks = vec![shared(
            "up0",
            KERNEL,
            "p9",
            vec!["vpp".into(), KERNEL.into()],
        )];

        let dpnis = |p: &CompiledPlan| -> BTreeMap<ObjectKey, ConstructName> {
            p.objects
                .iter()
                .filter(|o| o.key().family == Family::Dpni)
                .map(|o| (o.key().clone(), o.label().clone()))
                .collect()
        };
        let before = dpnis(&plan_of(&base));
        let after = dpnis(&plan_of(&with_mux));
        for (k, label) in &before {
            assert_eq!(after.get(k), Some(label), "{k} moved");
        }
        for (t, ord) in [("vpp", 3), (KERNEL, 3)] {
            assert_eq!(
                after
                    .get(&ObjectKey::new(t, Family::Dpni, ord))
                    .map(ConstructName::as_str),
                Some("up0"),
                "{t}'s downlink takes the next ordinal"
            );
        }
        assert_eq!(after.len(), before.len() + 2);
    }
}
